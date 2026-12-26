//! Measures the engine on this machine: cargo bench -p easydb-engine
//! Uses real fsync unless a line says otherwise. Set EASYDB_BENCH_DIR to choose the disk.
use easydb_engine::query::parser::Params;
use easydb_engine::*;
use std::time::{Duration, Instant};

const N: usize = 100_000;

fn record(i: usize) -> Value {
    let city = ["Sirsa", "Hisar", "Fatehabad", "Rohtak"][i % 4];
    Value::from_json(&serde_json::json!({
        "id": format!("c{i:07}"), "name": format!("Customer {i}"), "email": format!("c{i}@example.com"),
        "city": city, "age": 18 + i % 60, "active": i.is_multiple_of(3), "note": "A regular customer who usually visits on weekends."
    }))
    .unwrap()
}

fn row(name: &str, count: usize, times: &mut [Duration], total: Duration) {
    times.sort_unstable();
    let at = |p: usize| times[(times.len() * p / 100).min(times.len() - 1)].as_secs_f64() * 1e3;
    println!(
        "| {name} | {count} | {:.0} | {:.3} | {:.3} |",
        count as f64 / total.as_secs_f64(),
        at(50),
        at(99)
    );
}

/// Runs `f` on several threads, `each` times per thread. `per` is how many operations one call does.
fn measure(name: &str, threads: usize, each: usize, per: usize, f: impl Fn(usize) + Sync) {
    let begin = Instant::now();
    let mut times: Vec<Duration> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|t| {
                let f = &f;
                s.spawn(move || {
                    let one = |i| {
                        let b = Instant::now();
                        f(t * each + i);
                        b.elapsed()
                    };
                    (0..each).map(one).collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    row(name, threads * each * per, &mut times, begin.elapsed());
}

fn main() {
    let base = std::env::var_os("EASYDB_BENCH_DIR")
        .map_or_else(|| std::env::current_dir().unwrap(), Into::into);
    let dir = tempfile::Builder::new()
        .prefix("easydb-bench-")
        .tempdir_in(base)
        .unwrap();
    let db = Database::open(dir.path()).unwrap();
    db.create_collection(
        &CollectionDef::from_json(&serde_json::json!({"name": "customers", "fields": [
            {"name": "email", "type": "string", "unique": true}, {"name": "age", "type": "number", "indexed": true}]}))
        .unwrap(),
    )
    .unwrap();
    // Spreads reads over the whole collection in a repeatable order.
    let pick = |i: usize| (i * 7919) % N;
    let add = |records| {
        db.execute(&Statement::Add {
            collection: "customers".into(),
            records,
        })
        .unwrap()
    };
    let q = |text: String| db.query(&text, &Params::new()).unwrap();
    let rows = |o: Outcome| {
        if let Outcome::Records(r) = o {
            r.records.len()
        } else {
            panic!()
        }
    };

    println!(
        "| Operation | Operations | Per second | p50 ms | p99 ms |\n| --- | ---: | ---: | ---: | ---: |"
    );
    measure("Insert, 1000 records per commit", 1, N / 1000, 1000, |b| {
        add((b * 1000..(b + 1) * 1000).map(record).collect());
    });
    measure("Insert, 1 record per commit", 1, 1000, 1, |i| {
        add(vec![record(N + i)]);
    });
    measure("Insert, 1 record per commit, 8 threads", 8, 125, 1, |i| {
        add(vec![record(N + 1000 + i)]);
    });
    let by_id = |i: usize| GetQuery {
        collection: "customers".into(),
        filter: Some(Expr::by_id(&format!("c{:07}", pick(i)))),
        ..Default::default()
    };
    measure("Read by id", 1, 50_000, 1, |i| {
        assert_eq!(db.get(&by_id(i)).unwrap().records.len(), 1)
    });
    measure("Read by id, 8 threads", 8, 25_000, 1, |i| {
        assert_eq!(db.get(&by_id(i)).unwrap().records.len(), 1)
    });
    measure("Unique index lookup through EasyQuery", 1, 20_000, 1, |i| {
        assert_eq!(
            rows(q(format!(
                "show customers where email is \"c{}@example.com\"",
                pick(i)
            ))),
            1
        );
    });
    measure("Same lookup without an index (full scan)", 1, 10, 1, |i| {
        assert_eq!(
            rows(q(format!(
                "show customers where name is \"Customer {}\"",
                pick(i)
            ))),
            1
        );
    });
    measure("First 20 by indexed field", 1, 5000, 1, |_| {
        assert_eq!(rows(q("show customers sorted by age limit 20".into())), 20)
    });
    measure("Update by id, 1 per commit", 1, 1000, 1, |i| {
        q(format!(
            "update customers where id is \"c{:07}\" set city to \"Delhi\"",
            pick(i)
        ));
    });
    measure("Delete by id, 1 per commit", 1, 1000, 1, |i| {
        q(format!("delete customers where id is \"c{:07}\"", N + i));
    });
    measure("Full integrity check", 1, 1, 1, |_| {
        db.check().unwrap();
    });
    let s = db.stats().unwrap();
    drop(db);
    let begin = Instant::now();
    let db = Database::open(dir.path()).unwrap();
    println!(
        "\nRecords: {}. Data file: {:.1} MB. Reopen: {:.1} ms.",
        db.stats().unwrap().records,
        s.data_bytes as f64 / 1e6,
        begin.elapsed().as_secs_f64() * 1e3
    );
}
