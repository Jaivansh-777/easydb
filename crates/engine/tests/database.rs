//! Records, schemas, indexes, transactions and backups through the public API.
mod common;
use common::*;
use easydb_engine::query::json as structured;
use easydb_engine::*;
use proptest::prelude::*;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};

fn seeded(dir: &tempfile::TempDir) -> Database {
    let db = open(dir);
    db.create_collection(&def(json!({"name": "customers", "fields": [
        {"name": "name", "type": "string", "required": true},
        {"name": "email", "type": "string", "unique": true},
        {"name": "age", "type": "number", "indexed": true},
        {"name": "joined", "type": "date"},
        {"name": "status", "type": "string", "default": "new"},
    ]})))
    .unwrap();
    q(
        &db,
        "add customer with name \"Rahul\", email \"r@x.in\", age 30, joined \"2026-01-10\"",
    );
    q(
        &db,
        "add customer with name \"Asha\", email \"a@x.in\", age 22, joined \"2026-03-05\", address {city: \"Sirsa\"}",
    );
    q(
        &db,
        "add customer with name \"Meena\", email \"m@x.in\", age 41, tags [\"vip\", \"gym\"]",
    );
    db
}

#[test]
fn reading() {
    let dir = tempfile::tempdir().unwrap();
    let db = seeded(&dir);
    for (text, expected) in [
        ("show all customers", vec!["Rahul", "Asha", "Meena"]),
        (
            "show customers sorted by name",
            vec!["Asha", "Meena", "Rahul"],
        ),
        (
            "show customers sorted by age descending",
            vec!["Meena", "Rahul", "Asha"],
        ),
        (
            "show customers sorted by age limit 1 offset 1",
            vec!["Rahul"],
        ),
        ("show the last 2 customers", vec!["Meena", "Asha"]),
        (
            "find customers where age is greater than 22",
            vec!["Rahul", "Meena"],
        ),
        (
            "find customers where age is between 22 and 30 sorted by age",
            vec!["Asha", "Rahul"],
        ),
        ("find customers where age is not 22", vec!["Rahul", "Meena"]),
        ("find customers where not age > 22", vec!["Asha"]),
        (
            "find customers where joined is after \"2026-02-01\"",
            vec!["Asha"],
        ),
        ("find customers where joined is empty", vec!["Meena"]),
        (
            "find customers where address.city is \"Sirsa\"",
            vec!["Asha"],
        ),
        ("find customers where tags contains \"vip\"", vec!["Meena"]),
        (
            "find customers where name contains \"A\"",
            vec!["Rahul", "Asha", "Meena"],
        ),
        (
            "find customers where name starts with \"ra\" or name ends with \"NA\"",
            vec!["Rahul", "Meena"],
        ),
        (
            "find customers where email is one of (\"a@x.in\", \"zzz\")",
            vec!["Asha"],
        ),
        (
            "find Customer where status is \"new\" and age < 40",
            vec!["Rahul", "Asha"],
        ),
    ] {
        assert_eq!(names(&q(&db, text)), expected, "{text}");
    }
    assert_eq!(q(&db, "count customers where age > 25"), json!(2));
    assert_eq!(q(&db, "how many customers are there"), json!(3));
    let picked = q(
        &db,
        "show name and address.city from customers where name is \"Asha\"",
    );
    assert_eq!(picked[0]["address"], json!({"city": "Sirsa"}));
    assert!(picked[0].get("age").is_none() && picked[0].get("id").is_some());
}

#[test]
fn writing() {
    let dir = tempfile::tempdir().unwrap();
    let db = seeded(&dir);
    let r = q(
        &db,
        "update customers where name is \"Asha\" set age to 23 and address.city to \"Hisar\"",
    );
    assert_eq!(
        (&r[0]["age"], &r[0]["address"]["city"]),
        (&json!(23), &json!("Hisar"))
    );
    assert_eq!(q(&db, "count customers where age is 22"), json!(0));
    assert_eq!(q(&db, "count customers where age is 23"), json!(1));
    // An update that moves records forward in the index it reads must touch each one once.
    q(&db, "update customers where age is above 0 set age to 100");
    assert_eq!(q(&db, "count customers where age is 100"), json!(3));
    assert_eq!(
        q(&db, "delete customers where name is \"Rahul\"")
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(q(&db, "count customers"), json!(2));
    q(&db, "delete all customers");
    assert_eq!(q(&db, "show customers"), json!([]));
    db.check().unwrap();
}

#[test]
fn adding_to_a_new_collection_creates_it() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir);
    q(&db, "add enquiry with name \"A\"");
    assert_eq!(db.collections().unwrap()[0].name, "enquiries");
    assert_eq!(names(&q(&db, "show enquiry")), ["A"]);
    // A failed add leaves nothing behind.
    assert!(try_q(&db, "add gym with id 5").is_err());
    assert_eq!(db.collections().unwrap().len(), 1);
    let (code, message) = err(try_q(&db, "show enquires"));
    assert_eq!(code, "COLLECTION_NOT_FOUND");
    assert!(message.contains("enquiries"), "{message}");
}

#[test]
fn schema_rules() {
    let dir = tempfile::tempdir().unwrap();
    let db = seeded(&dir);
    for (text, code, part) in [
        (
            "add customer with email \"b@x.in\"",
            "VALIDATION_ERROR",
            "'name' is required",
        ),
        (
            "add customer with name 5",
            "VALIDATION_ERROR",
            "must be a string",
        ),
        (
            "add customer with name \"B\", age \"30\"",
            "VALIDATION_ERROR",
            "must be a number",
        ),
        (
            "add customer with name \"B\", joined \"soon\"",
            "VALIDATION_ERROR",
            "not a date",
        ),
        (
            "add customer with name \"B\", email \"a@x.in\"",
            "UNIQUE_VIOLATION",
            "already has email",
        ),
        (
            "update customers where name is \"Rahul\" set email to \"a@x.in\"",
            "UNIQUE_VIOLATION",
            "a@x.in",
        ),
        (
            "update all customers set email to \"same@x.in\"",
            "UNIQUE_VIOLATION",
            "same@x.in",
        ),
        (
            "update customers where name is \"Rahul\" set name to null",
            "VALIDATION_ERROR",
            "required",
        ),
        (
            "update customers where name is \"Rahul\" set id to \"9\"",
            "VALIDATION_ERROR",
            "cannot be changed",
        ),
        (
            "show customers where age is \"30\"",
            "QUERY_ERROR",
            "Remove the quotes",
        ),
    ] {
        let (c, m) = err(try_q(&db, text));
        assert_eq!(c, code, "{text}: {m}");
        assert!(m.contains(part), "{text}: {m}");
    }
    // Several records may leave a unique field empty.
    q(&db, "add customer with name \"B\"");
    q(&db, "add customer with name \"C\"");
    // Changing a record without touching its unique value is fine.
    q(
        &db,
        "update customers where name is \"Rahul\" set email to \"r@x.in\" and age to 31",
    );
    assert_eq!(q(&db, "count customers"), json!(5));
    db.check().unwrap();
}

#[test]
fn schema_changes_apply_to_existing_records() {
    let dir = tempfile::tempdir().unwrap();
    let db = seeded(&dir);
    let field = |j| FieldDef::from_json(&j).unwrap();
    db.set_field("customers", &field(json!({"name": "plan", "type": "string", "required": true, "default": "basic", "indexed": true}))).unwrap();
    assert_eq!(q(&db, "count customers where plan is \"basic\""), json!(3));

    let e = db
        .set_field(
            "customers",
            &field(json!({"name": "city", "required": true})),
        )
        .unwrap_err();
    assert!(e.message.contains("required"));
    let e = db
        .set_field(
            "customers",
            &field(json!({"name": "plan", "type": "string", "unique": true})),
        )
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Unique);
    // The failed changes left the old index in place.
    assert_eq!(q(&db, "count customers where plan is \"basic\""), json!(3));
    db.check().unwrap();

    assert!(
        db.set_strict("customers", true).is_err(),
        "address and tags are not in the schema"
    );
    db.remove_field("customers", "plan").unwrap();
    db.drop_collection("customers").unwrap();
    assert!(db.collections().unwrap().is_empty());
    let r = db.check().unwrap();
    assert_eq!(
        r.pages,
        r.free_pages + 2,
        "dropping a collection returns all of its pages"
    );

    db.create_collection(&def(
        json!({"name": "s", "strict": true, "fields": [{"name": "title"}]}),
    ))
    .unwrap();
    let (_, m) = err(try_q(&db, "add s with titel \"x\""));
    assert!(m.contains("'title'"), "{m}");
    assert_eq!(
        db.create_collection(&def(json!({"name": "S"})))
            .unwrap_err()
            .code,
        ErrorCode::CollectionExists
    );
    for bad in ["", "1a", "a b", "../x", "a.b"] {
        assert!(
            db.create_collection(&CollectionDef::new(bad)).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn transactions_are_all_or_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = seeded(&dir);
    let op = |j| structured::operation(&j).unwrap();
    let r = db.transaction(|t| {
        t.execute(&op(json!({"op": "add", "collection": "customers", "record": {"name": "New"}})))?;
        t.execute(&op(json!({"op": "delete", "collection": "customers", "where": {"field": "name", "op": "is", "value": "Asha"}})))?;
        let Outcome::Count(n) = t.execute(&Statement::Count { collection: "customers".into(), filter: None })? else { panic!() };
        assert_eq!(n, 3, "a transaction sees its own changes");
        t.execute(&op(json!({"op": "add", "collection": "customers", "record": {"name": "Dup", "email": "r@x.in"}})))
    });
    assert_eq!(r.unwrap_err().code, ErrorCode::Unique);
    let ignored = db.transaction(|t| {
        let _ = t.execute(&op(json!({"op": "update", "collection": "customers", "all": true, "set": {"email": "same"}})));
        Ok(())
    });
    assert_eq!(
        ignored.unwrap_err().code,
        ErrorCode::Unique,
        "an ignored failure must not commit half a step"
    );
    assert_eq!(names(&q(&db, "show customers")), ["Rahul", "Asha", "Meena"]);
    assert_eq!(q(&db, "count customers where email is \"same\""), json!(0));
    db.check().unwrap();
}

#[test]
fn concurrent_transfers_keep_the_total() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir);
    for i in 0..4 {
        q(&db, &format!("add account with id \"{i}\" and balance 100"));
    }
    let balance = |o: Outcome| {
        let Outcome::Records(r) = o else { panic!() };
        r.records
            .iter()
            .map(|r| r.get("balance").unwrap().to_json().as_i64().unwrap())
            .sum::<i64>()
    };
    let read = |id: &str| {
        Statement::Get(GetQuery {
            collection: "accounts".into(),
            filter: Some(Expr::by_id(id)),
            ..Default::default()
        })
    };
    let write = |id: &str, n: i64| Statement::Update {
        collection: "accounts".into(),
        filter: Some(Expr::by_id(id)),
        set: vec![(vec!["balance".into()], Value::Number(n as f64))],
        unset: vec![],
    };
    let done = AtomicBool::new(false);
    std::thread::scope(|s| {
        let reader = s.spawn(|| {
            let mut seen = 0;
            while !done.load(Ordering::Relaxed) {
                assert_eq!(
                    balance(db.execute(&read_all()).unwrap()),
                    400,
                    "a reader saw half of a transfer"
                );
                seen += 1;
            }
            seen
        });
        let writers: Vec<_> = (0..4usize)
            .map(|w| {
                let (db, read, write, balance) = (&db, &read, &write, &balance);
                s.spawn(move || {
                    for i in 0..100usize {
                        let (a, b) = ((w + i) % 4, (w + i + 1 + i % 3) % 4);
                        if a == b {
                            continue;
                        }
                        let (a, b) = (a.to_string(), b.to_string());
                        db.transaction(|t| {
                            let (x, y) = (
                                balance(t.execute(&read(&a))?),
                                balance(t.execute(&read(&b))?),
                            );
                            t.execute(&write(&a, x - 1))?;
                            t.execute(&write(&b, y + 1))
                        })
                        .unwrap();
                    }
                })
            })
            .collect();
        writers.into_iter().for_each(|w| w.join().unwrap());
        done.store(true, Ordering::Relaxed);
        assert!(reader.join().unwrap() > 0);
    });
    assert_eq!(balance(db.execute(&read_all()).unwrap()), 400);
    db.check().unwrap();
}

fn read_all() -> Statement {
    Statement::Get(GetQuery {
        collection: "accounts".into(),
        ..Default::default()
    })
}

#[test]
fn pages_of_results() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir);
    for i in 0..25 {
        q(&db, &format!("add item with n {i}"));
    }
    let mut query = GetQuery {
        collection: "items".into(),
        limit: Some(10),
        ..Default::default()
    };
    let mut seen = vec![];
    loop {
        let rows = db.get(&query).unwrap();
        seen.extend(
            rows.records
                .iter()
                .map(|r| r.get("n").unwrap().to_json().as_i64().unwrap()),
        );
        query.after = rows
            .records
            .last()
            .unwrap()
            .get("id")
            .unwrap()
            .as_str()
            .map(Into::into);
        if !rows.has_more {
            break;
        }
    }
    assert_eq!(seen, (0..25).collect::<Vec<_>>());
    let rows = db
        .get(&GetQuery {
            limit: Some(1),
            ..query.clone()
        })
        .unwrap();
    assert!(rows.records.is_empty() && !rows.has_more);
}

#[test]
fn backup_and_restore() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("copy.easydb");
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let db = seeded(&a);
    let before = q(&db, "show customers");
    db.backup(&file).unwrap();
    q(&db, "delete all customers");
    assert_eq!(db.restore(&file).unwrap().records, 3);
    assert_eq!(q(&db, "show customers"), before);

    let other = open(&b);
    q(&other, "add thing with a 1");
    // Damage anywhere is noticed, and the current data survives.
    let good = std::fs::read(&file).unwrap();
    for at in [20, 40, 8192 + 100, good.len() - 5] {
        let mut bad = good.clone();
        bad[at] ^= 1;
        std::fs::write(&file, &bad).unwrap();
        assert!(
            other.restore(&file).is_err(),
            "damage at byte {at} was missed"
        );
    }
    std::fs::write(&file, &good[..good.len() - 8192]).unwrap();
    assert!(other.restore(&file).is_err());
    assert_eq!(q(&other, "count things"), json!(1));

    std::fs::write(&file, &good).unwrap();
    other.restore(&file).unwrap();
    drop(other);
    let other = open(&b);
    assert_eq!(q(&other, "show customers"), before);
    other.check().unwrap();
}

#[test]
fn limits() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir);
    let add = |record| {
        db.execute(&Statement::Add {
            collection: "c".into(),
            records: vec![record],
        })
    };
    db.create_collection(&def(
        json!({"name": "c", "fields": [{"name": "k", "indexed": true}]}),
    ))
    .unwrap();
    let text = |n| Value::String("x".repeat(n));
    let rec = |k: &str, v| Value::Object(vec![(k.into(), v)]);
    add(rec("big", text(3 << 20))).unwrap();
    assert_eq!(
        add(rec("big", text(5 << 20))).unwrap_err().code,
        ErrorCode::TooLarge
    );
    assert_eq!(
        add(rec("k", text(2000))).unwrap_err().code,
        ErrorCode::Validation
    );
    assert_eq!(
        add(rec("k", Value::Array(vec![]))).unwrap_err().code,
        ErrorCode::Validation
    );
    assert_eq!(
        add(rec("a.b", Value::Null)).unwrap_err().code,
        ErrorCode::Validation
    );
    assert!(Database::open_with(dir.path(), fast()).is_err_and(|e| e.code == ErrorCode::Locked));
    db.check().unwrap();
}

fn small_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        (0..6i32).prop_map(|n| Value::Number(n.into())),
        "[ab]{0,2}".prop_map(Value::String),
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
    ]
}

fn small_filter() -> impl Strategy<Value = Expr> {
    use CompareOp::*;
    let ops = prop::sample::select(vec![Is, IsNot, Greater, AtLeast, Less, AtMost, Contains]);
    (ops, small_value(), prop::sample::select(vec!["k", "n"]))
        .prop_map(|(op, value, f)| Expr::Compare {
            path: vec![f.into()],
            op,
            value,
        })
        .prop_recursive(3, 8, 3, |e| {
            prop_oneof![
                prop::collection::vec(e.clone(), 1..3).prop_map(Expr::And),
                prop::collection::vec(e.clone(), 1..3).prop_map(Expr::Or),
                e.prop_map(|e| Expr::Not(Box::new(e))),
            ]
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(60))]
    /// An index may only change speed. The same queries on an indexed and an unindexed
    /// collection must return the same records in the same order.
    #[test]
    fn indexes_never_change_answers(
        rows in prop::collection::vec((small_value(), small_value()), 0..40),
        changes in prop::collection::vec((small_filter(), small_value(), any::<bool>()), 0..4),
        queries in prop::collection::vec((small_filter(), 0..4u8, prop::option::of(0..10usize), 0..3usize), 1..12),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir);
        for name in ["plain", "fast"] {
            let on = name == "fast";
            db.create_collection(&def(json!({"name": name, "fields": [{"name": "k", "indexed": on}, {"name": "n", "indexed": on}]}))).unwrap();
            for (i, (k, n)) in rows.iter().enumerate() {
                let r = Value::Object(vec![("id".into(), Value::String(format!("{i:03}"))), ("k".into(), k.clone()), ("n".into(), n.clone())]);
                db.execute(&Statement::Add { collection: name.into(), records: vec![r] }).unwrap();
            }
            for (f, v, delete) in &changes {
                let (collection, filter) = (name.to_string(), Some(f.clone()));
                db.execute(&if *delete { Statement::Delete { collection, filter } }
                    else { Statement::Update { collection, filter, set: vec![(vec!["k".into()], v.clone())], unset: vec![] } }).unwrap();
            }
        }
        for (filter, sort, limit, offset) in queries {
            let sort = match sort {
                0 => vec![],
                1 => vec![SortKey { path: vec!["k".into()], descending: false }],
                2 => vec![SortKey { path: vec!["k".into()], descending: true }],
                _ => vec![SortKey { path: vec!["n".into()], descending: true }, SortKey { path: vec!["k".into()], descending: false }],
            };
            let run = |c: &str| {
                let r = db.get(&GetQuery { collection: c.into(), filter: Some(filter.clone()), sort: sort.clone(), limit, offset, ..Default::default() }).unwrap();
                (r.records, r.has_more)
            };
            prop_assert_eq!(run("plain"), run("fast"));
        }
        db.check().unwrap();
    }
}

/// Many writers race for the same unique values and the same ids: exactly one wins each.
#[test]
fn concurrent_writers_cannot_create_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir);
    db.create_collection(&def(
        json!({"name": "users", "fields": [{"name": "email", "type": "string", "unique": true}]}),
    ))
    .unwrap();
    let start = std::sync::Barrier::new(8);
    let wins: usize = std::thread::scope(|s| {
        let threads: Vec<_> = (0..8)
            .map(|t| {
                let (db, start) = (&db, &start);
                s.spawn(move || {
                    start.wait();
                    let mut won = 0;
                    for i in 0..60 {
                        // Odd rounds race for the email, even rounds for the id.
                        let (id, email) = if i % 2 == 1 {
                            (format!("{t}-{i}"), format!("{i}@x"))
                        } else {
                            (format!("same-{i}"), format!("{t}-{i}@x"))
                        };
                        let r = Value::from_json(&json!({"id": id, "email": email})).unwrap();
                        match db.execute(&Statement::Add {
                            collection: "users".into(),
                            records: vec![r],
                        }) {
                            Ok(_) => won += 1,
                            Err(e) => assert_eq!(e.code, ErrorCode::Unique),
                        }
                    }
                    won
                })
            })
            .collect();
        threads.into_iter().map(|t| t.join().unwrap()).sum()
    });
    assert_eq!(wins, 60);
    assert_eq!(db.collection("users").unwrap().records, 60);
    db.check().unwrap();
}
