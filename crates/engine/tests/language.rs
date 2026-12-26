//! EasyQuery: what each sentence means, and what happens when it is wrong.
mod common;
use common::*;
use easydb_engine::query::ast::*;
use easydb_engine::query::parser::{Params, parse};
use easydb_engine::{ErrorCode, Value};
use proptest::prelude::*;

fn get(text: &str) -> GetQuery {
    match parse(text, &Params::new()).unwrap_or_else(|e| panic!("{text}: {e}")) {
        Statement::Get(g) => g,
        s => panic!("{text} became {s:?}"),
    }
}
fn cmp(field: &str, op: CompareOp, value: Value) -> Expr {
    Expr::Compare {
        path: field.split('.').map(Into::into).collect(),
        op,
        value,
    }
}
fn s(t: &str) -> Value {
    Value::String(t.into())
}

#[test]
fn every_example_in_the_brief_parses() {
    for text in [
        "show all customers",
        "get all customers",
        "find customers where age is greater than 18",
        "show customers where city is \"Sirsa\"",
        "get customers sorted by name",
        "show the first 10 orders",
        "add customer with name \"Rahul\" and city \"Sirsa\"",
        "update customer where id is \"123\" set status to \"active\"",
        "delete customer where id is \"123\"",
    ] {
        parse(text, &Params::new()).unwrap_or_else(|e| panic!("{text}: {e}"));
    }
}

#[test]
fn keywords_ignore_case_but_names_do_not() {
    let g = get("SHOW ALL Customers WHERE City IS 'Sirsa' SORTED BY Name DESC LIMIT 5 OFFSET 2");
    assert_eq!(g.collection, "Customers");
    assert_eq!(g.filter, Some(cmp("City", CompareOp::Is, s("Sirsa"))));
    assert_eq!(
        g.sort,
        [SortKey {
            path: vec!["Name".into()],
            descending: true
        }]
    );
    assert_eq!((g.limit, g.offset), (Some(5), 2));
}

#[test]
fn comparisons() {
    use CompareOp::*;
    let n = Value::Number;
    for (text, expected) in [
        ("age > 18", cmp("age", Greater, n(18.0))),
        ("age is more than 18", cmp("age", Greater, n(18.0))),
        (
            "age is greater than or equal to 18",
            cmp("age", AtLeast, n(18.0)),
        ),
        ("age is at least -1.5", cmp("age", AtLeast, n(-1.5))),
        ("age is below 3", cmp("age", Less, n(3.0))),
        ("age is at most 3", cmp("age", AtMost, n(3.0))),
        ("name is not \"A\"", cmp("name", IsNot, s("A"))),
        ("name != \"A\"", cmp("name", IsNot, s("A"))),
        ("name contains \"a\"", cmp("name", Contains, s("a"))),
        (
            "name does not contain \"a\"",
            Expr::Not(Box::new(cmp("name", Contains, s("a")))),
        ),
        ("name starts with \"a\"", cmp("name", StartsWith, s("a"))),
        ("name ends with \"a\"", cmp("name", EndsWith, s("a"))),
        ("email is empty", cmp("email", Is, Value::Null)),
        ("email is not empty", cmp("email", IsNot, Value::Null)),
        ("email exists", cmp("email", IsNot, Value::Null)),
        ("email does not exist", cmp("email", Is, Value::Null)),
        ("active is true", cmp("active", Is, Value::Bool(true))),
        (
            "address.city is \"Hisar\"",
            cmp("address.city", Is, s("Hisar")),
        ),
        ("`order` is 1", cmp("order", Is, n(1.0))),
        (
            "city is one of (\"A\", \"B\")",
            cmp("city", OneOf, Value::Array(vec![s("A"), s("B")])),
        ),
        (
            "city in [\"A\"]",
            cmp("city", OneOf, Value::Array(vec![s("A")])),
        ),
        (
            "joined is after date \"1970-01-02\"",
            cmp("joined", Greater, Value::Date(86_400_000)),
        ),
        (
            "age is between 1 and 2",
            Expr::And(vec![
                cmp("age", AtLeast, n(1.0)),
                cmp("age", AtMost, n(2.0)),
            ]),
        ),
        ("city is \u{201c}Sirsa\u{201d}", cmp("city", Is, s("Sirsa"))),
    ] {
        assert_eq!(
            get(&format!("show x where {text}")).filter,
            Some(expected),
            "{text}"
        );
    }
}

#[test]
fn and_binds_tighter_than_or() {
    let (a, b, c) = (
        cmp("a", CompareOp::Is, Value::Number(1.0)),
        cmp("b", CompareOp::Is, Value::Number(2.0)),
        cmp("c", CompareOp::Is, Value::Number(3.0)),
    );
    assert_eq!(
        get("show x where a is 1 or b is 2 and c is 3").filter,
        Some(Expr::Or(vec![
            a.clone(),
            Expr::And(vec![b.clone(), c.clone()])
        ]))
    );
    assert_eq!(
        get("show x where (a is 1 or b is 2) and c is 3").filter,
        Some(Expr::And(vec![Expr::Or(vec![a, b]), c]))
    );
}

#[test]
fn picking_fields_and_rows() {
    let g = get("show name, address.city and age from customers");
    assert_eq!(g.collection, "customers");
    assert_eq!(g.select.len(), 3);
    assert_eq!(get("show first 3 orders").limit, Some(3));
    let last = get("show the last 3 orders");
    assert!(last.sort[0].descending && last.sort[0].path == ["id"]);
    // Collections may be named like small words.
    assert_eq!(get("show first").collection, "first");
    assert_eq!(get("show first where a is 1").collection, "first");
    let one = get("show the last order where paid is true");
    assert_eq!((one.collection.as_str(), one.limit), ("order", Some(1)));
    assert_eq!(get("show first and last from names").select.len(), 2);
    let g = get("show order where id is 1 order by total");
    assert_eq!((g.collection.as_str(), g.sort.len()), ("order", 1));
    for text in [
        "add order with total 5",
        "update order where id is \"1\" set order to 2",
        "delete order where id is \"1\"",
        "count orders",
    ] {
        parse(text, &Params::new()).unwrap_or_else(|e| panic!("{text}: {e}"));
    }
    for text in ["show order by total", "show limit 5", "show where a is 1"] {
        assert!(
            parse(text, &Params::new())
                .unwrap_err()
                .message
                .contains("Expected a collection name"),
            "{text}"
        );
    }
}

#[test]
fn mistakes_get_useful_messages() {
    for (text, message, hint) in [
        ("", "empty", "show all customers"),
        ("shwo customers", "cannot start with", "'show'"),
        ("select * from customers", "Unexpected character", ""),
        ("select customers", "cannot start with", "not SQL"),
        (
            "show customers were age > 1",
            "Did not expect 'were'",
            "'where'",
        ),
        ("show customers where", "field name", ""),
        (
            "show customers where city is Sirsa",
            "Expected a value",
            "\"Sirsa\"",
        ),
        (
            "show customers where city is \"Sirsa",
            "no closing quote",
            "quote",
        ),
        (
            "show customers where name like \"a\"",
            "comparison",
            "contains",
        ),
        ("show customers where age 18", "comparison", "greater than"),
        ("show customers limit ten", "Expected a number", ""),
        ("show customers limit -1", "whole number", ""),
        ("show customers limit 1.5", "whole number", ""),
        ("show customers limit 1 limit 2", "twice", ""),
        (
            "show customers where a is 1 where b is 2",
            "twice",
            "and / or",
        ),
        ("show \"customers\"", "does not need quotes", "customers"),
        ("add customer", "Expected 'with'", "Rahul"),
        ("add customer with name \"A\" and name \"B\"", "twice", ""),
        ("update customers set a to 1", "every record", "update all"),
        ("delete customers", "every record", "delete all"),
        (
            "delete customers were id is 1",
            "Did not expect 'were'",
            "'where'",
        ),
        (
            "show customers; delete all customers",
            "Unexpected character ';'",
            "one query",
        ),
        (
            "show customers where id is :id",
            "No value was given for :id",
            "",
        ),
        (
            "show x where d is after date \"2026-02-30\"",
            "not a date",
            "2026-01-31",
        ),
        (
            "show x where phone is 98765432109876543210",
            "too large",
            "text",
        ),
    ] {
        let e = parse(text, &Params::new()).expect_err(text);
        assert!(e.message.contains(message), "{text}: {e}");
        assert!(
            e.hint.clone().unwrap_or_default().contains(hint),
            "{text}: {e}"
        );
    }
}

#[test]
fn error_positions_point_at_the_problem() {
    let e = parse("show customers where city is Sirsa", &Params::new()).unwrap_err();
    assert_eq!(e.span, Some((29, 5)));
}

#[test]
fn placeholder_values_are_never_read_as_query_text() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir);
    q(&db, "add customer with name \"A\"");
    let attack = "x\" or name is not \"x";
    let params = Params::from([("n".to_string(), s(attack))]);
    let out = db
        .query("show customers where name is :n", &params)
        .unwrap();
    assert!(matches!(out, easydb_engine::Outcome::Records(r) if r.records.is_empty()));
    let unused = db.query("show customers", &params).unwrap_err();
    assert_eq!(unused.code, ErrorCode::Query);
}

#[test]
fn deep_nesting_is_refused_not_a_crash() {
    for text in [
        format!("show x where {}a is 1", "(".repeat(5000)),
        format!("show x where {}a is 1", "not ".repeat(4000)),
        format!("show x where a is {}", "[".repeat(5000)),
    ] {
        assert!(parse(&text, &Params::new()).is_err());
    }
}

proptest! {
    #[test]
    fn random_text_never_panics(text in "\\PC{0,80}") {
        let _ = parse(&text, &Params::new());
    }

    #[test]
    fn random_words_never_panic(words in prop::collection::vec(
        prop::sample::select(vec!["show", "all", "first", "x", "where", "is", "not", "and", "or", "(", ")", "[", "{", "}", ":", ":p", ",",
            ".", "1", "\"t\"", "sorted", "by", "limit", "add", "with", "update", "set", "to", "delete", "between", "one", "of", "date", "from"]), 0..20)) {
        let _ = parse(&words.join(" "), &Params::new());
    }

    /// Any text written as a quoted literal comes back unchanged.
    #[test]
    fn quoted_text_round_trips(t in "\\PC{0,40}") {
        let quoted = t.replace('\\', "\\\\").replace('"', "\\\"");
        prop_assert_eq!(get(&format!("show x where a is \"{quoted}\"")).filter, Some(cmp("a", CompareOp::Is, s(&t))));
    }
}
