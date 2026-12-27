//! Simulated power cuts and disk errors.
//!
//! The recorder sees every write, length change and sync that the engine asks for. A power cut is
//! then replayed: everything before the last sync of a file is kept, and each 512-byte sector
//! written after it is kept or lost at random. This is a model of a disk, not a real power cut:
//! it trusts that a sync does what it promises and does not cover directory entries.
mod common;
use common::*;
use easydb_engine::*;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone)]
enum Op {
    Write(&'static str, u64, Vec<u8>),
    SetLen(&'static str, u64),
    Sync(&'static str),
}

thread_local! {
    static OPS: RefCell<Vec<Op>> = const { RefCell::new(vec![]) };
    static FAIL_AT: Cell<Option<usize>> = const { Cell::new(None) };
}

/// The engine changes files on the thread that commits, so one test never sees another's writes.
fn hook(op: &DiskOp<'_>) -> std::io::Result<()> {
    OPS.with_borrow_mut(|ops| {
        if FAIL_AT.get().is_some_and(|n| ops.len() >= n) {
            return Err(std::io::Error::other("simulated disk error"));
        }
        ops.push(match *op {
            DiskOp::Write { file, at, bytes } => Op::Write(file, at, bytes.to_vec()),
            DiskOp::SetLen { file, len } => Op::SetLen(file, len),
            DiskOp::Sync { file } => Op::Sync(file),
        });
        Ok(())
    })
}

fn options() -> Options {
    Options {
        checkpoint_pages: 12,
        disk_hook: Some(hook),
        ..Options::default()
    }
}

type Files = HashMap<&'static str, Vec<u8>>;

fn load(dir: &Path) -> Files {
    ["data.edb", "wal.log"]
        .map(|f| (f, std::fs::read(dir.join(f)).unwrap()))
        .into()
}

fn save(files: &Files) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (name, bytes) in files {
        std::fs::write(dir.path().join(name), bytes).unwrap();
    }
    dir
}

fn put(file: &mut Vec<u8>, at: usize, bytes: &[u8]) {
    if file.len() < at + bytes.len() {
        file.resize(at + bytes.len(), 0);
    }
    file[at..at + bytes.len()].copy_from_slice(bytes);
}

/// xorshift, so a failure can be repeated from its seed.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// What a disk may hold after losing power just before `ops[cut]`. `keep` is the chance in
/// percent that something not yet synced survived.
fn power_cut(base: &Files, ops: &[Op], cut: usize, keep: u64, rng: &mut Rng) -> Files {
    let mut files = base.clone();
    for (i, op) in ops[..cut].iter().enumerate() {
        let synced = |name| {
            ops[i..cut]
                .iter()
                .any(|o| matches!(o, Op::Sync(f) if *f == name))
        };
        match op {
            Op::Write(name, at, bytes) => {
                let sure = synced(*name);
                let file = files.get_mut(name).unwrap();
                let mut from = 0;
                while from < bytes.len() {
                    let to = bytes.len().min(from + 512 - (*at as usize + from) % 512);
                    if sure || rng.below(100) < keep {
                        put(file, *at as usize + from, &bytes[from..to]);
                    }
                    from = to;
                }
            }
            Op::SetLen(name, len) => {
                if synced(*name) || rng.below(100) < keep {
                    files.get_mut(name).unwrap().resize(*len as usize, 0);
                }
            }
            Op::Sync(_) => {}
        }
    }
    files
}

/// Two records per commit, an index, large values, updates and deletes.
fn step(db: &Database, i: u64) -> Result<()> {
    db.transaction(|t| {
        for half in ["a", "b"] {
            let pad = "x".repeat(if i.is_multiple_of(5) { 9000 } else { 200 });
            let r = json!({"id": format!("{i:04}{half}"), "n": i, "pad": pad});
            t.execute(&Statement::Add {
                collection: "logs".into(),
                records: vec![Value::from_json(&r)?],
            })?;
        }
        if i >= 3 {
            for half in ["a", "b"] {
                t.execute(&Statement::Delete {
                    collection: "logs".into(),
                    filter: Some(Expr::by_id(&format!("{:04}{half}", i - 3))),
                })?;
            }
        }
        Ok(())
    })
}

/// After `n` steps exactly the last three pairs exist.
fn assert_steps(db: &Database, allowed: std::ops::RangeInclusive<u64>, what: &str) {
    db.check().unwrap_or_else(|e| panic!("{what}: {e}"));
    let ids: Vec<String> = q(db, "show logs")
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect();
    let state = |n: u64| -> Vec<String> {
        (n.saturating_sub(3)..n)
            .flat_map(|i| [format!("{i:04}a"), format!("{i:04}b")])
            .collect()
    };
    assert!(
        allowed.clone().any(|n| state(n) == ids),
        "{what}: expected the state after {allowed:?} commits but found {ids:?}"
    );
}

fn prepare() -> (tempfile::TempDir, Files) {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path()).unwrap();
    db.create_collection(&def(
        json!({"name": "logs", "fields": [{"name": "n", "type": "number", "indexed": true}]}),
    ))
    .unwrap();
    db.checkpoint().unwrap();
    drop(db);
    let files = load(dir.path());
    (dir, files)
}

#[test]
fn a_simulated_power_cut_loses_no_confirmed_commit() {
    let (dir, base) = prepare();
    OPS.take();
    let db = Database::open_with(dir.path(), options()).unwrap();
    let mut confirmed_at = vec![];
    for i in 0..40 {
        step(&db, i).unwrap();
        confirmed_at.push(OPS.with_borrow(Vec::len));
    }
    let checkpoints = db.stats().unwrap().checkpoints;
    assert!(
        checkpoints >= 3,
        "only {checkpoints} checkpoints were covered"
    );
    drop(db);
    let ops = OPS.take();
    let mut images = 0;
    for cut in 0..=ops.len() {
        let done = confirmed_at.iter().filter(|n| **n <= cut).count() as u64;
        for (round, keep) in [0, 100, 50, 50, 50, 90, 10].into_iter().enumerate() {
            let what = format!("cut before step {cut}, round {round}");
            let mut rng = Rng(1 + cut as u64 * 100 + round as u64);
            let image = power_cut(&base, &ops, cut, keep, &mut rng);
            let copy = save(&image);
            OPS.take();
            let db = Database::open_with(copy.path(), options())
                .unwrap_or_else(|e| panic!("{what}: {e}"));
            assert_steps(&db, done..=done + 1, &what);
            drop(db);
            images += 1;
            // Lose power again in the middle of recovery.
            let again = OPS.take();
            let second = rng.below(again.len() as u64 + 1) as usize;
            let copy = save(&power_cut(&image, &again, second, 50, &mut rng));
            let db = Database::open(copy.path())
                .unwrap_or_else(|e| panic!("{what}, then {second}: {e}"));
            assert_steps(&db, done..=done + 1, &what);
            images += 1;
        }
    }
    println!("{images} disk images from {} disk operations", ops.len());
}

#[test]
fn a_disk_error_at_any_step_stops_writes_and_loses_nothing() {
    for fail_at in 0.. {
        let (dir, _) = prepare();
        OPS.take();
        FAIL_AT.set(Some(fail_at));
        let mut done = 0;
        let mut failed = false;
        if let Ok(db) = Database::open_with(dir.path(), options()) {
            for i in 0..12 {
                match step(&db, i) {
                    Ok(()) => {
                        assert!(!failed, "a write was accepted after a disk error");
                        done += 1;
                    }
                    Err(e) => {
                        assert!(
                            matches!(e.code, ErrorCode::Io | ErrorCode::WritesStopped),
                            "{e}"
                        );
                        failed = true;
                    }
                }
            }
            // Reads still work and never show the change that failed.
            assert_steps(&db, done..=done, &format!("error at {fail_at}, still open"));
            assert!(!failed || db.stats().unwrap().writes_stopped);
        }
        let reached = OPS.with_borrow(Vec::len) >= fail_at;
        FAIL_AT.set(None);
        let db = Database::open(dir.path()).unwrap();
        // The commit that reported an error may or may not have reached the disk.
        assert_steps(
            &db,
            done..=done + 1,
            &format!("error at {fail_at}, reopened"),
        );
        if !reached || done == 12 {
            assert!(fail_at > 30, "the workload has too few disk operations");
            break;
        }
    }
}
