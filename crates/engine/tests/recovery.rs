//! Crash safety: interrupted writes, damaged files, and a process killed mid-write.
mod common;
use common::*;
use easydb_engine::*;
use serde_json::json;
use std::path::Path;

/// Copies the files as they are on disk while the database is still open, which is exactly
/// what a sudden stop leaves behind.
fn snapshot(from: &Path) -> tempfile::TempDir {
    let to = tempfile::tempdir().unwrap();
    for f in ["data.edb", "wal.log"] {
        std::fs::copy(from.join(f), to.path().join(f)).unwrap();
    }
    to
}

fn big_wal() -> Options {
    Options {
        sync: false,
        checkpoint_pages: 100_000,
        ..Options::default()
    }
}

#[test]
fn data_survives_a_clean_restart() {
    let dir = tempfile::tempdir().unwrap();
    for round in 0..5 {
        let db = open(&dir);
        assert_eq!(
            db.collections().unwrap().first().map_or(0, |c| c.records),
            round * 50
        );
        for i in 0..50 {
            q(&db, &format!("add item with n {i}"));
        }
        db.check().unwrap();
    }
}

#[test]
fn any_cut_in_the_log_recovers_a_whole_number_of_commits() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open_with(dir.path(), big_wal()).unwrap();
    let mut ends = vec![];
    for i in 0..12 {
        q(&db, &format!("add item with n {i}"));
        ends.push(db.stats().unwrap().wal_bytes);
    }
    let full = *ends.last().unwrap();
    let mut cuts: Vec<u64> = (20..=full).step_by(3001).collect();
    cuts.extend(ends.iter().flat_map(|e| [e - 1, *e, (e + 1).min(full)]));
    for cut in cuts {
        let copy = snapshot(dir.path());
        std::fs::OpenOptions::new()
            .write(true)
            .open(copy.path().join("wal.log"))
            .unwrap()
            .set_len(cut)
            .unwrap();
        let db = open(&copy);
        let expected = ends.iter().filter(|e| **e <= cut).count() as u64;
        let found = db.collections().unwrap().first().map_or(0, |c| c.records);
        assert_eq!(found, expected, "log cut at {cut}");
        db.check().unwrap();
        // And the recovered database keeps working.
        q(&db, "add item with n 99");
        drop(db);
        assert_eq!(q(&open(&copy), "count items"), json!(expected + 1));
    }
}

#[test]
fn a_half_written_checkpoint_is_repaired() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open_with(dir.path(), big_wal()).unwrap();
    for i in 0..200 {
        q(&db, &format!("add item with n {i}"));
    }
    let copy = snapshot(dir.path());
    // The data file is torn: pages the checkpoint was writing hold garbage.
    let f = copy.path().join("data.edb");
    let mut bytes = std::fs::read(&f).unwrap();
    bytes.resize(bytes.len() + 5 * 8192 + 100, 0xAB);
    bytes[8192..12000].fill(0xCD);
    bytes[100..4000].fill(0xEE);
    std::fs::write(&f, bytes).unwrap();
    let db = open(&copy);
    assert_eq!(q(&db, "count items"), json!(200));
    db.check().unwrap();
}

#[test]
fn damage_is_reported_not_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open_with(dir.path(), big_wal()).unwrap();
    q(&db, "add item with n 1");
    let first_end = db.stats().unwrap().wal_bytes;
    q(&db, "add item with n 2");

    // A flipped bit in an old commit with a good commit after it is damage, not a torn write.
    let copy = snapshot(dir.path());
    let f = copy.path().join("wal.log");
    let mut b = std::fs::read(&f).unwrap();
    b[first_end as usize - 100] ^= 1;
    std::fs::write(&f, b).unwrap();
    assert!(Database::open(copy.path()).is_err_and(|e| e.code == ErrorCode::Corrupt));

    // A flipped bit in the data file is found when the page is read.
    db.checkpoint().unwrap();
    let copy = snapshot(dir.path());
    let f = copy.path().join("data.edb");
    let mut b = std::fs::read(&f).unwrap();
    let at = b.len() - 50;
    b[at] ^= 1;
    std::fs::write(&f, b).unwrap();
    let db2 = Database::open(copy.path()).unwrap();
    assert_eq!(db2.check().unwrap_err().code, ErrorCode::Corrupt);

    let empty = tempfile::tempdir().unwrap();
    std::fs::write(empty.path().join("data.edb"), b"not a database").unwrap();
    assert!(Database::open(empty.path()).is_err());
}

/// Not a test by itself: the process that `a_killed_process_loses_no_confirmed_write` kills.
#[test]
fn child_writer() {
    let Ok(dir) = std::env::var("EASYDB_CRASH_DIR") else {
        return;
    };
    // Small checkpoints, so kills also land in the middle of them.
    let db = Database::open_with(
        &dir,
        Options {
            checkpoint_pages: 20,
            ..Options::default()
        },
    )
    .unwrap();
    let start = db.collections().unwrap().first().map_or(0, |c| c.records);
    let mut out = std::io::stderr();
    #[allow(clippy::infinite_iter, clippy::for_unbounded_range)]
    for i in start.. {
        // Two records per commit: both or neither must survive.
        db.transaction(|t| {
            for half in ["a", "b"] {
                let r = Value::from_json(
                    &json!({"id": format!("{i:06}{half}"), "pad": "x".repeat(300)}),
                )?;
                t.execute_creating(&Statement::Add {
                    collection: "logs".into(),
                    records: vec![r],
                })?;
            }
            Ok(())
        })
        .unwrap();
        use std::io::Write;
        writeln!(out, "saved {i:06}").unwrap();
    }
}

#[test]
fn a_killed_process_loses_no_confirmed_write() {
    use std::io::{BufRead, BufReader};
    let dir = tempfile::tempdir().unwrap();
    let mut confirmed: Vec<String> = vec![];
    for round in 0..12u64 {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["child_writer", "--exact", "--nocapture"])
            .env("EASYDB_CRASH_DIR", dir.path())
            .stderr(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stderr.take().unwrap()).lines();
        let mut lines = lines.map_while(|l| l.ok());
        let stop_after = 5 + round as usize * 7 % 40;
        let mut mine: Vec<String> = lines
            .by_ref()
            .filter_map(|l| l.strip_prefix("saved ").map(Into::into))
            .take(stop_after)
            .collect();
        std::thread::sleep(std::time::Duration::from_micros(round * 700));
        child.kill().unwrap(); // SIGKILL: no cleanup code runs
        child.wait().unwrap();
        mine.extend(lines.filter_map(|l| {
            l.strip_prefix("saved ")
                .filter(|s| s.len() == 6)
                .map(Into::into)
        }));
        assert!(mine.len() >= stop_after, "the child stopped early");
        confirmed.extend(mine);

        let db = Database::open(dir.path()).unwrap();
        db.check().unwrap();
        for id in &confirmed {
            for half in ["a", "b"] {
                assert_eq!(
                    q(&db, &format!("count logs where id is \"{id}{half}\"")),
                    json!(1),
                    "lost {id}{half}"
                );
            }
        }
        assert_eq!(
            db.collection("logs").unwrap().records % 2,
            0,
            "half of a commit survived"
        );
    }
}
