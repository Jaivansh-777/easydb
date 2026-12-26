//! The structured query form used by the SDK and the HTTP API.

use super::ast::*;
use crate::error::{Error, ErrorCode, Result};
use crate::value::{MAX_DEPTH, Value};
use serde_json::{Map, Value as Json};

fn bad(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::BadRequest, message)
}

fn object<'a>(j: &'a Json, allowed: &[&str], what: &str) -> Result<&'a Map<String, Json>> {
    let o = j
        .as_object()
        .ok_or_else(|| bad(format!("{what} must be an object")))?;
    match o.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(bad(format!("Unknown setting '{k}' in {what}"))
            .hint(format!("Allowed: {}", allowed.join(", ")))),
        None => Ok(o),
    }
}

pub fn path(text: &str) -> Result<Path> {
    let p: Path = text.split('.').map(str::to_string).collect();
    if p.iter().any(String::is_empty) || p.len() > MAX_DEPTH {
        return Err(bad(format!("'{text}' is not a field name")));
    }
    Ok(p)
}

fn text<'a>(j: Option<&'a Json>, what: &str) -> Result<&'a str> {
    j.and_then(Json::as_str)
        .ok_or_else(|| bad(format!("{what} must be text")))
}

pub fn compare_op(name: &str) -> Result<(CompareOp, bool)> {
    use CompareOp::*;
    Ok(match name {
        "is" | "=" | "==" => (Is, false),
        "is not" | "!=" => (IsNot, false),
        "is greater than" | "greater than" | ">" => (Greater, false),
        "is at least" | "at least" | ">=" => (AtLeast, false),
        "is less than" | "less than" | "<" => (Less, false),
        "is at most" | "at most" | "<=" => (AtMost, false),
        "contains" => (Contains, false),
        "does not contain" => (Contains, true),
        "starts with" => (StartsWith, false),
        "ends with" => (EndsWith, false),
        "is one of" | "one of" | "in" => (OneOf, false),
        "is not one of" | "not in" => (OneOf, true),
        _ => {
            return Err(bad(format!("Unknown comparison '{name}'"))
                .hint("Use is, is not, >, >=, <, <=, contains, does not contain, starts with, ends with, is one of"));
        }
    })
}

/// Accepts one condition, a list of conditions joined with "and", or `{and|or: [...]}` / `{not: ...}`.
pub fn filter(j: &Json) -> Result<Option<Expr>> {
    match j {
        Json::Null => Ok(None),
        Json::Array(a) if a.is_empty() => Ok(None),
        _ => expr(j, 0).map(Some),
    }
}

fn expr(j: &Json, depth: usize) -> Result<Expr> {
    if depth > MAX_DEPTH {
        return Err(bad("The filter is nested too deeply"));
    }
    let list = |j: &Json| -> Result<Vec<Expr>> {
        match j.as_array() {
            Some(a) if !a.is_empty() => a.iter().map(|x| expr(x, depth + 1)).collect(),
            _ => Err(bad("and / or need a list with at least one condition")),
        }
    };
    if j.is_array() {
        return Ok(Expr::And(list(j)?));
    }
    let o = object(
        j,
        &["field", "op", "value", "and", "or", "not"],
        "a condition",
    )?;
    if let (1, Some((k, v))) = (o.len(), o.iter().next()) {
        match k.as_str() {
            "and" => return Ok(Expr::And(list(v)?)),
            "or" => return Ok(Expr::Or(list(v)?)),
            "not" => return Ok(Expr::Not(Box::new(expr(v, depth + 1)?))),
            _ => {}
        }
    }
    if o.len() != 3 || !o.contains_key("field") || !o.contains_key("value") {
        return Err(bad("A condition needs exactly field, op and value"));
    }
    let (op, negate) = compare_op(text(o.get("op"), "op")?)?;
    let value = Value::from_json(&o["value"])?;
    if op == CompareOp::OneOf && !matches!(value, Value::Array(_)) {
        return Err(bad("'is one of' needs a list of values"));
    }
    let e = Expr::Compare {
        path: path(text(o.get("field"), "field")?)?,
        op,
        value,
    };
    Ok(if negate { Expr::Not(Box::new(e)) } else { e })
}

fn whole(o: &Map<String, Json>, key: &str) -> Result<Option<usize>> {
    match o.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .filter(|n| *n <= 1_000_000_000)
            .map(|n| Some(n as usize))
            .ok_or_else(|| bad(format!("{key} must be a whole number, zero or more"))),
    }
}

pub fn get(collection: &str, j: &Json) -> Result<GetQuery> {
    let o = object(
        j,
        &["where", "sort", "select", "limit", "offset", "after"],
        "the query",
    )?;
    let empty = vec![];
    let list = |key: &str| -> Result<&Vec<Json>> {
        match o.get(key) {
            None | Some(Json::Null) => Ok(&empty),
            Some(Json::Array(a)) => Ok(a),
            _ => Err(bad(format!("{key} must be a list"))),
        }
    };
    let sort = list("sort")?.iter().map(|s| {
        let s = object(s, &["field", "direction"], "a sort")?;
        let descending = match s.get("direction").map(|d| d.as_str().unwrap_or("?")) {
            None | Some("asc") => false,
            Some("desc") => true,
            Some(_) => return Err(bad("Sort direction must be asc or desc")),
        };
        Ok(SortKey {
            path: path(text(s.get("field"), "A sort field")?)?,
            descending,
        })
    });
    Ok(GetQuery {
        collection: collection.into(),
        select: list("select")?
            .iter()
            .map(|s| path(text(Some(s), "A selected field")?))
            .collect::<Result<_>>()?,
        filter: o.get("where").map_or(Ok(None), filter)?,
        sort: sort.collect::<Result<_>>()?,
        limit: whole(o, "limit")?,
        offset: whole(o, "offset")?.unwrap_or(0),
        after: match o.get("after") {
            None | Some(Json::Null) => None,
            v => Some(text(v, "after")?.to_string()),
        },
    })
}

/// Fields to set, and fields to remove.
pub type Changes = (Vec<(Path, Value)>, Vec<Path>);

/// A patch such as `{"status": "active", "address.city": "Hisar"}`. Dots reach into objects.
pub fn patch(set: Option<&Json>, unset: Option<&Json>) -> Result<Changes> {
    let set = match set {
        None => vec![],
        Some(Json::Object(o)) => o
            .iter()
            .map(|(k, v)| Ok((path(k)?, Value::from_json(v)?)))
            .collect::<Result<_>>()?,
        Some(_) => return Err(bad("The changes must be an object")),
    };
    let unset = match unset {
        None => vec![],
        Some(Json::Array(a)) => a
            .iter()
            .map(|s| path(text(Some(s), "A field to remove")?))
            .collect::<Result<_>>()?,
        Some(_) => return Err(bad("'unset' must be a list of field names")),
    };
    if set.is_empty() && unset.is_empty() {
        return Err(bad("There is nothing to change"));
    }
    Ok((set, unset))
}

/// One step of an atomic batch.
pub fn operation(j: &Json) -> Result<Statement> {
    let op = text(j.get("op"), "op")?;
    let allowed: &[&str] = match op {
        "add" => &["op", "collection", "record"],
        "update" => &["op", "collection", "id", "where", "all", "set", "unset"],
        "delete" => &["op", "collection", "id", "where", "all"],
        _ => return Err(bad(format!("Unknown operation '{op}'")).hint("Use add, update or delete")),
    };
    let o = object(j, allowed, "the operation")?;
    let collection = text(o.get("collection"), "collection")?.to_string();
    if op == "add" {
        let record = Value::from_json(o.get("record").ok_or_else(|| bad("add needs a record"))?)?;
        return Ok(Statement::Add {
            collection,
            records: vec![record],
        });
    }
    let filter = match (o.get("id"), o.get("where")) {
        (Some(_), Some(_)) => return Err(bad("Use either id or where, not both")),
        (Some(id), None) => Some(Expr::by_id(text(Some(id), "id")?)),
        (None, Some(w)) => filter(w)?,
        (None, None) => None,
    };
    if filter.is_none() && o.get("all") != Some(&Json::Bool(true)) {
        return Err(bad(format!("This would {op} every record"))
            .hint("Add an id or a where, or send all: true"));
    }
    Ok(if op == "update" {
        let (set, unset) = patch(o.get("set"), o.get("unset"))?;
        Statement::Update {
            collection,
            filter,
            set,
            unset,
        }
    } else {
        Statement::Delete { collection, filter }
    })
}
