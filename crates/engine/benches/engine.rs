//! Measures the engine on this machine: cargo bench -p easydb-engine --bench engine
//!
//! Every commit waits for the disk. Settings, all optional:
//!   EASYDB_BENCH_SIZES  record counts, default 1000,10000,100000. Add 1000000 for the long run
//!   EASYDB_BENCH_DIR    where to put the files, default is the current folder
//! docs/BENCHMARKS.md explains the method and has results.
use easydb_engine::query::parser::Params;
use easydb_engine::*;
use serde_json::json;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const THREADS: usize = 8;

fn record(i: usize) -> Value {
    let city = ["Sirsa", "Hisar", "Fatehabad", "Rohtak"][i % 4];
    Value::from_json(&json!({
        "id": format!("c{i:08}"), "name": format!("Customer {i}"), "email": format!("c{i}@example.com"),
        "city": city, "age": 18 + i % 60, "active": i.is_multiple_of(3),
        "note": "A regular customer who usually visits on weekends."
    }))
    .unwrap()
}

fn row(name: &str, ops: usize, times: &mut [Duration], total: Duration) {
    times.sort_unstable();
    // Nearest rank: with few calls the high percentiles are simply the slowest call.
    let at = |p: usize| times[(times.len() * p).div_ceil(100).max(1) - 1].as_secs_f64() * 1e3;
    println!(
        "| {name} | {} | {:.0} | {:.3} | {:.3} | {:.3} |",
        times.len(),
        ops as f64 / total.as_secs_f64(),
        at(50),
        at(95),
        at(99)
    );
}

fn timed(f: impl FnOnce()) -> Duration {
    let begin = Instant::now();
    f();
    begin.elapsed()
}

/// Calls `f` up to `calls` times, but stops after 5 seconds once there are 20 results.
fn measure(name: &str, calls: usize, per_call: usize, mut f: impl FnMut(usize)) {
    let begin = Instant::now();
    let mut times = vec![];
    while times.len() < calls && (times.len() < 20 || begin.elapsed() < Duration::from_secs(5)) {
        let i = times.len();
        times.push(timed(|| f(i)));
    }
    let ops = times.len() * per_call;
    row(name, ops, &mut times, begin.elapsed());
}

fn measure_threads(name: &str, calls: usize, f: impl Fn(usize) + Sync) {
    let begin = Instant::now();
    let work =
        |t: usize| -> Vec<Duration> { (0..calls).map(|i| timed(|| f(t * calls + i))).collect() };
    let work = &work;
    let mut times: Vec<Duration> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..THREADS).map(|t| s.spawn(move || work(t))).collect();
        threads
            .into_iter()
            .flat_map(|t| t.join().unwrap())
            .collect()
    });
    let ops = times.len();
    row(name, ops, &mut times, begin.elapsed());
}

/// Asks Linux to forget the cached pages of a file. Returns whether it is known to have worked.
fn drop_from_os_cache(file: &Path) -> bool {
    let dd = Command::new("dd")
        .arg(format!("if={}", file.display()))
        .args(["iflag=nocache", "count=0", "status=none"])
        .status();
    let left = Command::new("fincore")
        .args(["--bytes", "--noheadings", "--output", "RES"])
        .arg(file)
        .output();
    dd.is_ok_and(|s| s.success())
        && left.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / 1e6
}

fn run(n: usize, base: &Path) {
    let dir = tempfile::Builder::new()
        .prefix("easydb-bench-")
        .tempdir_in(base)
        .unwrap();
    let mut db = Database::open(dir.path()).unwrap();
    db.create_collection(
        &CollectionDef::from_json(&json!({"name": "customers", "fields": [
            {"name": "email", "type": "string", "unique": true},
            {"name": "age", "type": "number", "indexed": true}]}))
        .unwrap(),
    )
    .unwrap();
    // Spreads calls over the whole collection in a repeatable order.
    let pick = |i: usize| (i * 7919 + 13) % n;
    let id = |i: usize| format!("c{i:08}");
    fn add(db: &Database, records: Vec<Value>) {
        db.execute(&Statement::Add {
            collection: "customers".into(),
            records,
        })
        .unwrap();
    }
    fn q(db: &Database, text: &str) -> Outcome {
        db.query(text, &Params::new()).unwrap()
    }
    fn found(o: Outcome) -> usize {
        let Outcome::Records(r) = o else { panic!() };
        r.records.len()
    }
    let read = |db: &Database, i: usize| {
        let q = GetQuery {
            collection: "customers".into(),
            filter: Some(Expr::by_id(&id(pick(i)))),
            ..Default::default()
        };
        assert_eq!(db.get(&q).unwrap().records.len(), 1);
    };
    let update = |i: usize| Statement::Update {
        collection: "customers".into(),
        filter: Some(Expr::by_id(&id(pick(i)))),
        set: vec![(vec!["city".into()], Value::String(format!("Delhi {i}")))],
        unset: vec![],
    };
    let used = |db: &Database| {
        let s = db.stats().unwrap();
        s.data_bytes - s.free_bytes
    };

    println!("\n### {n} records\n");
    println!("| Operation | Calls | Per second | p50 ms | p95 ms | p99 ms |");
    println!("| --- | ---: | ---: | ---: | ---: | ---: |");
    let group = n.min(1000);
    let loading = Instant::now();
    let mut times: Vec<_> = (0..n / group)
        .map(|b| {
            let records = (b * group..(b + 1) * group).map(record).collect();
            timed(|| add(&db, records))
        })
        .collect();
    row("Insert, 1000 per commit", n, &mut times, loading.elapsed());
    measure("Insert, 1 per commit", 500, 1, |i| {
        add(&db, vec![record(n + i)])
    });
    measure_threads("Insert, 1 per commit, 8 threads", 60, |i| {
        add(&db, vec![record(n + 500 + i)])
    });

    measure("Read by id, warm", 20_000, 1, |i| read(&db, i));
    measure_threads("Read by id, warm, 8 threads", 10_000, |i| read(&db, i));
    let email = |i: usize| format!("show customers where email is \"c{}@example.com\"", pick(i));
    measure("Unique index lookup, warm", 20_000, 1, |i| {
        assert_eq!(found(q(&db, &email(i))), 1)
    });
    measure(
        "Same lookup by a field without index (full scan)",
        100,
        1,
        |i| {
            let text = format!("show customers where name is \"Customer {}\"", pick(i));
            assert_eq!(found(q(&db, &text)), 1);
        },
    );
    measure("First 20 sorted by an indexed field", 5000, 1, |_| {
        assert_eq!(found(q(&db, "show customers sorted by age limit 20")), 20);
    });
    measure("Update by id, 1 per commit", 500, 1, |i| {
        drop(db.execute(&update(i)).unwrap())
    });
    measure("Update by id, 1000 per commit", 20, group, |b| {
        db.transaction(|t| {
            (0..group).try_for_each(|i| t.execute(&update(b * group + i)).map(drop))
        })
        .unwrap();
    });

    // One writer that never pauses, while seven threads read.
    let stop = AtomicBool::new(false);
    let mut writes = vec![];
    let begin = Instant::now();
    let mut reads: Vec<Duration> = std::thread::scope(|s| {
        let readers: Vec<_> = (1..THREADS)
            .map(|t| {
                let (db, stop) = (&db, &stop);
                s.spawn(move || {
                    let mut out = vec![];
                    while !stop.load(Ordering::Relaxed) {
                        out.push(timed(|| read(db, t * 100_003 + out.len())));
                    }
                    out
                })
            })
            .collect();
        for i in 0..500 {
            writes.push(timed(|| drop(db.execute(&update(i)).unwrap())));
        }
        stop.store(true, Ordering::Relaxed);
        readers
            .into_iter()
            .flat_map(|r| r.join().unwrap())
            .collect()
    });
    let total = begin.elapsed();
    let ops = reads.len();
    row("Mixed: reads by id from 7 threads", ops, &mut reads, total);
    row(
        "Mixed: updates from 1 thread meanwhile",
        500,
        &mut writes,
        total,
    );

    measure("Delete by id, 1 per commit", 500, 1, |i| {
        drop(q(
            &db,
            &format!("delete customers where id is \"{}\"", id(n + i)),
        ));
    });

    // Cold: the engine's cache is empty and the file is out of the operating system's cache.
    db.checkpoint().unwrap();
    let data = dir.path().join("data.edb");
    drop(db);
    let cold = drop_from_os_cache(&data);
    db = Database::open(dir.path()).unwrap();
    let name = if cold {
        "cold"
    } else {
        "empty engine cache only"
    };
    measure(&format!("Read by id, {name}"), 500.min(n / 4), 1, |i| {
        read(&db, i)
    });
    drop(db);
    let cold = drop_from_os_cache(&data);
    db = Database::open(dir.path()).unwrap();
    let scan = timed(|| {
        assert_eq!(
            found(q(&db, "show customers where name is \"Customer 7\"")),
            1
        )
    });
    println!(
        "\nFirst full scan, {}: {:.1} ms.",
        if cold {
            "cold"
        } else {
            "empty engine cache only"
        },
        scan.as_secs_f64() * 1e3
    );

    let records = db.stats().unwrap().records;
    let size = used(&db);
    println!(
        "Size on disk with two indexes: {:.1} MB for {records} records, {} bytes each.",
        mb(size),
        size / records
    );
    let mut name = FieldDef::new("name", FieldType::String);
    name.indexed = true;
    let build = timed(|| drop(db.set_field("customers", &name).unwrap()));
    let index = used(&db) - size;
    println!(
        "Adding an index on `name`: {:.1} ms. It takes {:.1} MB, {} bytes per record.",
        build.as_secs_f64() * 1e3,
        mb(index),
        index / records
    );

    let check = timed(|| assert!(db.check().is_ok()));
    println!("Full integrity check: {:.1} ms.", check.as_secs_f64() * 1e3);
    let copy = dir.path().join("copy.easydb");
    let backup = timed(|| db.backup(&copy).unwrap());
    println!("Backup: {:.1} ms.", backup.as_secs_f64() * 1e3);

    // Fill the log almost to the point where a checkpoint empties it, then take the files as they
    // are. This is what a killed process leaves behind.
    db.checkpoint().unwrap();
    let before = db.stats().unwrap().checkpoints;
    let mut i = 0;
    let mut crashed = None;
    while db.stats().unwrap().checkpoints == before && i < 1500 {
        if i % 100 == 0 || db.stats().unwrap().wal_bytes > 28 << 20 {
            let to = tempfile::Builder::new()
                .prefix("easydb-bench-")
                .tempdir_in(base)
                .unwrap();
            for f in ["data.edb", "wal.log"] {
                std::fs::copy(dir.path().join(f), to.path().join(f)).unwrap();
            }
            crashed = Some(to);
            if db.stats().unwrap().wal_bytes > 28 << 20 {
                break;
            }
        }
        db.execute(&update(i)).unwrap();
        i += 1;
    }
    let crashed = crashed.unwrap();
    let log = std::fs::metadata(crashed.path().join("wal.log"))
        .unwrap()
        .len();
    let begin = Instant::now();
    let again = Database::open(crashed.path()).unwrap();
    let recovery = begin.elapsed();
    println!(
        "Recovery after a crash: {:.1} ms for a log of {:.1} MB with {} commits.",
        recovery.as_secs_f64() * 1e3,
        mb(log),
        again.stats().unwrap().recovered
    );
    drop(db);
    let reopen = timed(|| drop(Database::open(dir.path()).unwrap()));
    println!(
        "Open after a normal stop: {:.1} ms.",
        reopen.as_secs_f64() * 1e3
    );
}

fn main() {
    let sizes = std::env::var("EASYDB_BENCH_SIZES").unwrap_or("1000,10000,100000".into());
    let base = std::env::var_os("EASYDB_BENCH_DIR")
        .map_or_else(|| std::env::current_dir().unwrap(), Into::into);
    if cfg!(debug_assertions) {
        println!("This is a debug build, so the numbers mean nothing.");
    }
    for n in sizes.split(',') {
        run(
            n.trim().parse().expect("EASYDB_BENCH_SIZES needs numbers"),
            &base,
        );
    }
}
