#![allow(dead_code)]
use easydb_engine::query::parser::Params;
use easydb_engine::*;
use serde_json::{Value as Json, json};

pub fn fast() -> Options {
    Options {
        sync: false,
        checkpoint_pages: 40,
        ..Options::default()
    }
}

pub fn open(dir: &tempfile::TempDir) -> Database {
    Database::open_with(dir.path(), fast()).unwrap()
}

/// Runs EasyQuery and returns plain JSON.
pub fn q(db: &Database, text: &str) -> Json {
    try_q(db, text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

pub fn try_q(db: &Database, text: &str) -> Result<Json> {
    let list = |v: Vec<Value>| Json::Array(v.iter().map(Value::to_json).collect());
    Ok(match db.query(text, &Params::new())? {
        Outcome::Records(r) => list(r.records),
        Outcome::Count(n) => json!(n),
        Outcome::Added(r) | Outcome::Updated(r) => list(r),
        Outcome::Deleted(ids) => json!(ids),
    })
}

pub fn names(j: &Json) -> Vec<&str> {
    j.as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect()
}

pub fn def(j: Json) -> CollectionDef {
    CollectionDef::from_json(&j).unwrap()
}

pub fn err(r: Result<Json>) -> (&'static str, String) {
    let e = r.expect_err("this should fail");
    (e.code.as_str(), e.to_string())
}
