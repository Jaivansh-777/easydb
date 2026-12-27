//! Defects found while reviewing the code for release. Each test failed before its fix.
mod common;
use common::*;
use easydb_engine::query::json as structured;
use easydb_engine::*;
use serde_json::{Value as Json, json};

const PAGE: usize = 8192;

fn nested(levels: usize) -> Json {
    (0..levels).fold(json!(1), |v, _| json!([v]))
}

/// A long path and a deep value were each allowed, but together they made a record that could be
/// saved and never read again. One such record also broke every scan of its collection.
#[test]
fn a_deep_update_cannot_make_a_record_unreadable() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir);
    q(&db, "add item with id \"a\" and n 1");
    let path = vec!["x"; 32].join(".");
    for levels in [1, 2, 3, 10, 32] {
        let (set, unset) =
            structured::patch(Some(&json!({ path.as_str(): nested(levels) })), None).unwrap();
        let _ = db.execute(&Statement::Update {
            collection: "items".into(),
            filter: Some(Expr::by_id("a")),
            set,
            unset,
        });
        assert_eq!(
            q(&db, "count items where n is 1"),
            json!(1),
            "{levels} levels"
        );
        db.check().unwrap();
    }
}

/// The same limit, reached through a default value, made the whole catalog unreadable.
#[test]
fn a_deep_default_cannot_break_the_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir);
    for levels in [30, 31, 32] {
        let name = format!("c{levels}");
        let def = json!({"name": name, "fields": [{"name": "f", "default": nested(levels)}]});
        if let Ok(def) = CollectionDef::from_json(&def) {
            db.create_collection(&def).unwrap();
            db.collections().unwrap();
            q(&db, &format!("add {name} with n 1"));
            assert_eq!(q(&db, &format!("count {name}")), json!(1));
        }
    }
}

#[test]
fn an_update_cannot_create_names_that_an_add_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir);
    q(&db, "add item with id \"x\" and n 1");
    for key in ["a.$date", "$a", "a.b\nc"] {
        let (set, unset) = structured::patch(Some(&json!({ key: "x" })), None).unwrap();
        let update = Statement::Update {
            collection: "items".into(),
            filter: None,
            set,
            unset,
        };
        assert!(db.execute(&update).is_err(), "{key}");
    }
}

/// Ids carried a clock that ran ahead by one millisecond per record. After a fast import and a
/// restart, new records sorted before old ones.
#[test]
fn ids_do_not_run_ahead_of_the_clock() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open_with(
        dir.path(),
        Options {
            sync: false,
            ..Options::default()
        },
    )
    .unwrap();
    db.create_collection(&CollectionDef::new("items")).unwrap();
    let records = vec![Value::Object(vec![]); 20_000];
    let Outcome::Added(all) = db
        .execute(&Statement::Add {
            collection: "items".into(),
            records,
        })
        .unwrap()
    else {
        panic!()
    };
    let ids: Vec<&str> = all
        .iter()
        .map(|r| r.get("id").unwrap().as_str().unwrap())
        .collect();
    assert!(
        ids.windows(2).all(|w| w[0] < w[1]),
        "ids must keep the order of adding"
    );
    let digits = b"0123456789abcdefghjkmnpqrstvwxyz";
    let ms = ids.last().unwrap().bytes().take(10).fold(0u64, |n, c| {
        n * 32 + digits.iter().position(|d| *d == c).unwrap() as u64
    });
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    assert!(ms <= now, "the newest id is {} ms in the future", ms - now);
}

/// `unique` without `indexed` was accepted from Rust code and then never enforced.
#[test]
fn unique_is_enforced_even_without_the_indexed_flag() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir);
    let mut f = FieldDef::new("email", FieldType::String);
    f.unique = true;
    db.create_collection(&CollectionDef::new("a").field(f.clone()))
        .unwrap();
    db.create_collection(&CollectionDef::new("b")).unwrap();
    db.set_field("b", &f).unwrap();
    for c in ["a", "b"] {
        let add = Statement::Add {
            collection: c.into(),
            records: vec![Value::from_json(&json!({"email": "x"})).unwrap()],
        };
        db.execute(&add).unwrap();
        assert!(
            db.execute(&add).is_err_and(|e| e.code == ErrorCode::Unique),
            "{c}"
        );
    }
    assert!(
        db.set_field("b", &FieldDef::new("id", FieldType::String))
            .is_err()
    );
}

fn copy_db(from: &std::path::Path) -> tempfile::TempDir {
    let to = tempfile::tempdir().unwrap();
    for f in ["data.edb", "wal.log"] {
        std::fs::copy(from.join(f), to.path().join(f)).unwrap();
    }
    to
}

/// data.edb and wal.log belong together. Mixing them used to combine two databases silently.
#[test]
fn a_log_from_another_moment_or_database_is_refused() {
    let opts = Options {
        checkpoint_pages: 100_000,
        ..Options::default()
    };
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open_with(dir.path(), opts).unwrap();
    let old = copy_db(dir.path());
    (0..5).for_each(|i| drop(q(&db, &format!("add item with n {i}"))));
    let early_log = copy_db(dir.path());
    db.checkpoint().unwrap();
    (0..5).for_each(|i| drop(q(&db, &format!("add item with n {i}"))));

    // An old data file under a log that starts later: the commits in between are missing.
    let mixed = copy_db(dir.path());
    std::fs::copy(old.path().join("data.edb"), mixed.path().join("data.edb")).unwrap();
    assert!(Database::open(mixed.path()).is_err_and(|e| e.code == ErrorCode::Corrupt));

    // A newer data file under an old log: replaying it would undo confirmed commits.
    db.checkpoint().unwrap();
    let mixed = copy_db(dir.path());
    std::fs::copy(
        early_log.path().join("wal.log"),
        mixed.path().join("wal.log"),
    )
    .unwrap();
    assert!(Database::open(mixed.path()).is_err_and(|e| e.code == ErrorCode::Corrupt));
}

fn seal(page: &mut [u8]) {
    let crc = crc32fast::hash(&page[4..]);
    page[..4].copy_from_slice(&crc.to_le_bytes());
}

/// A backup file can come from anywhere, and its checksums prove nothing about who wrote it.
#[test]
fn a_crafted_backup_is_refused_without_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir);
    q(&db, "add item with id \"keep\" and n 1");
    let long = Value::from_json(&json!({"text": "x".repeat(20_000)})).unwrap();
    db.execute(&Statement::Add {
        collection: "items".into(),
        records: vec![long],
    })
    .unwrap();
    let good = dir.path().join("good.easydb");
    db.backup(&good).unwrap();
    let bytes = std::fs::read(&good).unwrap();
    let file = dir.path().join("bad.easydb");
    let refused = |b: &[u8], what: &str| {
        std::fs::write(&file, b).unwrap();
        assert!(db.restore(&file).is_err(), "{what} was accepted");
        assert_eq!(q(&db, "count items"), json!(2), "{what}");
    };

    // Every byte of every page's structure, set to extreme values, with a valid checksum.
    for page in 0..bytes.len() / PAGE {
        for at in (4..64).chain([PAGE - 1]) {
            for v in [0u8, 1, 0x7f, 0xff] {
                let mut b = bytes.clone();
                let p = &mut b[page * PAGE..(page + 1) * PAGE];
                if p[at] == v {
                    continue;
                }
                p[at] = v;
                seal(p);
                std::fs::write(&file, &b).unwrap();
                // Some bytes are padding or data, so a restore may succeed. It must never crash,
                // and what it accepts must pass a full check.
                if db.restore(&file).is_ok() {
                    db.check().unwrap();
                    let _ = db.execute(&Statement::Get(GetQuery {
                        collection: "items".into(),
                        ..Default::default()
                    }));
                    db.restore(&good).unwrap();
                }
            }
        }
    }

    // A tree that is one long chain would overflow the stack of a careless checker.
    let pages = 60_000u32;
    let mut b = vec![0u8; pages as usize * PAGE];
    b[..PAGE].copy_from_slice(&bytes[..PAGE]);
    b[28..32].copy_from_slice(&pages.to_le_bytes());
    b[32..40].fill(0);
    seal(&mut b[..PAGE]);
    for id in 1..pages {
        let p = &mut b[id as usize * PAGE..(id as usize + 1) * PAGE];
        p[4] = if id + 1 == pages { 1 } else { 2 };
        p[8..12].copy_from_slice(&if id + 1 == pages { 0 } else { id + 1 }.to_le_bytes());
        seal(p);
    }
    refused(&b, "a chain of pages");
    refused(&bytes[..bytes.len() - 1], "a cut file");
}

#[test]
fn missing_parts_of_a_database_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir);
    (0..50).for_each(|i| drop(q(&db, &format!("add item with n {i}"))));
    let other = tempfile::tempdir().unwrap();
    q(&open(&other), "add item with n 1");
    db.checkpoint().unwrap();
    let corrupt = |d: &tempfile::TempDir, what: &str| {
        let e = Database::open(d.path()).map(|_| ()).expect_err(what);
        assert_eq!(e.code, ErrorCode::Corrupt, "{what}: {e}");
    };

    let copy = copy_db(dir.path());
    std::fs::remove_file(copy.path().join("wal.log")).unwrap();
    corrupt(&copy, "a missing log");

    let copy = copy_db(dir.path());
    std::fs::copy(other.path().join("wal.log"), copy.path().join("wal.log")).unwrap();
    corrupt(&copy, "the log of another database");

    let copy = copy_db(dir.path());
    let data = std::fs::OpenOptions::new()
        .write(true)
        .open(copy.path().join("data.edb"))
        .unwrap();
    data.set_len(data.metadata().unwrap().len() - PAGE as u64)
        .unwrap();
    corrupt(&copy, "a data file that was cut short");

    // A backup has no log, so it opens on its own when it is used as data.edb.
    let copy = tempfile::tempdir().unwrap();
    db.backup(copy.path().join("data.edb")).unwrap();
    assert_eq!(q(&open(&copy), "count items"), json!(50));
    q(&open(&copy), "add item with n 51");
    assert_eq!(q(&open(&copy), "count items"), json!(51));
}
