//! Runs statements: picks an access path, filters, sorts, and keeps indexes in step with records.

use crate::btree::{self, ValueRef};
use crate::catalog::{
    self, Collection, CollectionDef, DefaultValue, FieldDef, FieldType, MAX_FIELDS,
};
use crate::encode::{self, from_bytes, index_key, to_bytes};
use crate::error::{Error, ErrorCode, Result};
use crate::pager::{PageId, Pages, PagesMut};
use crate::query::ast::*;
use crate::value::{Value, bad_date, check_field_name, now_ms, parse_date};
use parking_lot::Mutex;
use std::cmp::Ordering;
use std::ops::{Bound, ControlFlow};
use std::time::Instant;

pub const MAX_RECORD: usize = 4 * 1024 * 1024;
pub const MAX_ID: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub struct Rows {
    pub records: Vec<Value>,
    /// More matches exist beyond the limit.
    pub has_more: bool,
    /// How the engine found the records, in plain words.
    pub plan: String,
    /// Records read to produce the answer.
    pub scanned: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Records(Rows),
    Count(u64),
    Added(Vec<Value>),
    Updated(Vec<Value>),
    Deleted(Vec<String>),
}

/// Limits applied to reads.
#[derive(Clone, Copy)]
pub struct Limits {
    pub max_rows: usize,
    pub deadline: Option<Instant>,
}

/// 26 characters: a millisecond clock then 80 random bits, so ids sort by creation time.
pub fn new_id() -> Result<String> {
    static LAST: Mutex<u128> = Mutex::new(0);
    let mut r = [0u8; 16];
    getrandom::fill(&mut r)
        .map_err(|e| Error::new(ErrorCode::Io, format!("No system randomness: {e}")))?;
    let random = u128::from_le_bytes(r) >> 48;
    let fresh = (now_ms().max(0) as u128) << 80 | random;
    // Within one millisecond, or if the clock steps back, continue from the last id with a random
    // step. Records added by one process keep their order, and ids never outrun the clock.
    let mut n = {
        let mut last = LAST.lock();
        *last = if fresh >> 80 > *last >> 80 {
            fresh
        } else {
            *last + 1 + (random >> 40)
        };
        *last
    };
    let mut out = [0u8; 26];
    for c in out.iter_mut().rev() {
        *c = b"0123456789abcdefghjkmnpqrstvwxyz"[(n & 31) as usize];
        n >>= 5;
    }
    Ok(String::from_utf8(out.to_vec()).unwrap())
}

// ---------------------------------------------------------------- filters

/// Matches literals to the schema, so `joined is after "2026-01-01"` compares dates.
fn bind(c: &Collection, e: &mut Expr) -> Result<()> {
    match e {
        Expr::And(v) | Expr::Or(v) => v.iter_mut().try_for_each(|e| bind(c, e)),
        Expr::Not(e) => bind(c, e),
        Expr::Compare { path, op, value } => {
            use CompareOp::*;
            if matches!(op, Contains | StartsWith | EndsWith) {
                if *op != Contains && !matches!(value, Value::String(_)) {
                    return Err(Error::new(
                        ErrorCode::Query,
                        "'starts with' and 'ends with' need text",
                    ));
                }
                return Ok(());
            }
            let kind = match path.as_slice() {
                [f] if f == "id" => FieldType::String,
                [f] => c.field(f).map_or(FieldType::Any, |f| f.kind),
                _ => FieldType::Any,
            };
            let check = |v: &mut Value| {
                if let (FieldType::Date, Value::String(s)) = (kind, &*v) {
                    *v = Value::Date(parse_date(s).ok_or_else(|| Error {
                        code: ErrorCode::Query,
                        ..bad_date(s)
                    })?);
                }
                if kind == FieldType::Any || *v == Value::Null || v.type_name() == kind.as_str() {
                    return Ok(());
                }
                let e = Error::new(
                    ErrorCode::Query,
                    format!(
                        "'{}' is a {} field, but it is compared with a {}",
                        path.join("."),
                        kind.as_str(),
                        v.type_name()
                    ),
                );
                Err(match (kind, &*v) {
                    (FieldType::Number, Value::String(s)) if s.parse::<f64>().is_ok() => {
                        e.hint(format!("Remove the quotes: {s}"))
                    }
                    (FieldType::String, Value::Number(n)) => e.hint(format!("Add quotes: \"{n}\"")),
                    _ => e,
                })
            };
            match (op, value) {
                (OneOf, Value::Array(items)) => items.iter_mut().try_for_each(check),
                (_, v) => check(v),
            }
        }
    }
}

fn has(text: &str, needle: &str, op: CompareOp) -> bool {
    let (t, n) = (text.to_lowercase(), needle.to_lowercase());
    match op {
        CompareOp::StartsWith => t.starts_with(&n),
        CompareOp::EndsWith => t.ends_with(&n),
        _ => t.contains(&n),
    }
}

fn matches(e: &Expr, r: &Value) -> bool {
    match e {
        Expr::And(v) => v.iter().all(|e| matches(e, r)),
        Expr::Or(v) => v.iter().any(|e| matches(e, r)),
        Expr::Not(e) => !matches(e, r),
        Expr::Compare { path, op, value } => {
            let got = r.path(path).unwrap_or(&Value::Null);
            // Different types never compare as larger or smaller.
            let order = || {
                (got.type_name() == value.type_name() && *got != Value::Null)
                    .then(|| got.total_cmp(value))
            };
            match op {
                CompareOp::Is => got == value,
                CompareOp::IsNot => got != value,
                CompareOp::Greater => order() == Some(Ordering::Greater),
                CompareOp::AtLeast => order().is_some_and(Ordering::is_ge),
                CompareOp::Less => order() == Some(Ordering::Less),
                CompareOp::AtMost => order().is_some_and(Ordering::is_le),
                CompareOp::OneOf => matches!(value, Value::Array(a) if a.contains(got)),
                CompareOp::Contains | CompareOp::StartsWith | CompareOp::EndsWith => {
                    match (got, value) {
                        (Value::String(t), Value::String(n)) => has(t, n, *op),
                        (Value::Array(a), v) if *op == CompareOp::Contains => a.contains(v),
                        _ => false,
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- access paths

#[derive(Debug)]
enum Access {
    Id(String),
    Scan,
    Index {
        field: String,
        root: PageId,
        lo: Bound<Vec<u8>>,
        hi: Bound<Vec<u8>>,
        equal: bool,
    },
}

/// Conditions that must all hold: the filter itself, or the parts of a top-level "and".
fn required(e: &Expr) -> &[Expr] {
    match e {
        Expr::And(v) => v,
        e => std::slice::from_ref(e),
    }
}

/// A key above every entry for `key`: record ids are UTF-8 and never contain 0xff.
fn above(mut key: Vec<u8>) -> Vec<u8> {
    key.push(0xff);
    key
}

fn choose(c: &Collection, filter: Option<&Expr>) -> Access {
    let parts = filter.map_or(&[][..], required);
    if let Some(id) = parts.iter().find_map(Expr::exact_id) {
        return Access::Id(id.into());
    }
    let mut best: Option<(u8, Access)> = None;
    for (field, root) in &c.indexes {
        let (mut lo, mut hi) = (Bound::Unbounded::<Vec<u8>>, Bound::Unbounded::<Vec<u8>>);
        let (mut equal, mut sides) = (false, [false, false]);
        for part in parts {
            // `between` parses as a nested "and".
            for part in required(part) {
                let Expr::Compare { path, op, value } = part else {
                    continue;
                };
                if path.len() != 1 || path[0] != *field || equal {
                    continue;
                }
                let Some(key) = index_key(value) else {
                    continue;
                };
                let tag = key[0];
                let raise = |lo: &mut Bound<Vec<u8>>, k: Vec<u8>| {
                    if !matches!(lo, Bound::Included(old) if *old >= k) {
                        *lo = Bound::Included(k);
                    }
                };
                let lower = |hi: &mut Bound<Vec<u8>>, k: Vec<u8>| {
                    if !matches!(hi, Bound::Excluded(old) if *old <= k) {
                        *hi = Bound::Excluded(k);
                    }
                };
                match op {
                    CompareOp::Is => {
                        lo = Bound::Included(key.clone());
                        hi = Bound::Excluded(above(key));
                        equal = true;
                    }
                    CompareOp::Greater | CompareOp::AtLeast => {
                        raise(
                            &mut lo,
                            if *op == CompareOp::Greater {
                                above(key)
                            } else {
                                key
                            },
                        );
                        lower(&mut hi, vec![tag + 1]);
                        sides[0] = true;
                    }
                    CompareOp::Less | CompareOp::AtMost => {
                        lower(
                            &mut hi,
                            if *op == CompareOp::AtMost {
                                above(key)
                            } else {
                                key
                            },
                        );
                        raise(&mut lo, vec![tag]);
                        sides[1] = true;
                    }
                    _ => {}
                }
            }
        }
        let unique = c.field(field).is_some_and(|f| f.unique);
        let score = match (equal, sides) {
            (true, _) => 4 + u8::from(unique),
            (_, [true, true]) => 2,
            (_, [false, false]) => continue,
            _ => 1,
        };
        if best.as_ref().is_none_or(|b| b.0 < score) {
            best = Some((
                score,
                Access::Index {
                    field: field.clone(),
                    root: *root,
                    lo,
                    hi,
                    equal,
                },
            ));
        }
    }
    best.map_or(Access::Scan, |b| b.1)
}

fn as_ref(b: &Bound<Vec<u8>>) -> Bound<&[u8]> {
    match b {
        Bound::Included(v) => Bound::Included(v),
        Bound::Excluded(v) => Bound::Excluded(v),
        Bound::Unbounded => Bound::Unbounded,
    }
}

/// Every indexed value is a scalar, so the record id starts right after a self-delimiting key.
pub fn id_in_index_key(k: &[u8]) -> Result<&[u8]> {
    let at = match k.first() {
        Some(&encode::TAG_NULL) => 1,
        Some(&encode::TAG_BOOL) => 2,
        Some(&(encode::TAG_NUMBER | encode::TAG_DATE)) => 9,
        Some(&encode::TAG_STRING) => {
            let mut i = 1;
            loop {
                match (k.get(i), k.get(i + 1)) {
                    (Some(0), Some(0)) => break i + 2,
                    (Some(0), Some(0xff)) => i += 2,
                    (Some(_), _) => i += 1,
                    _ => return Err(Error::corrupt("An index entry is damaged")),
                }
            }
        }
        _ => return Err(Error::corrupt("An index entry is damaged")),
    };
    k.get(at..)
        .ok_or_else(|| Error::corrupt("An index entry is damaged"))
}

type Visit<'a> = &'a mut dyn FnMut(Value) -> Result<ControlFlow<()>>;

fn walk(
    p: &impl Pages,
    c: &Collection,
    access: &Access,
    after: Option<&str>,
    reverse: bool,
    visit: Visit<'_>,
) -> Result<()> {
    match access {
        Access::Id(id) => {
            if id.len() <= MAX_ID
                && let Some(b) = btree::get(p, c.root, id.as_bytes())?
            {
                let _ = visit(from_bytes(&b)?)?;
            }
        }
        Access::Scan => {
            let lo = after.map_or(Bound::Unbounded, |a| Bound::Excluded(a.as_bytes()));
            btree::scan(
                p,
                c.root,
                lo,
                Bound::Unbounded,
                reverse,
                &mut |_, v: ValueRef<'_>| visit(from_bytes(&v.load(p)?)?),
            )?;
        }
        Access::Index { root, lo, hi, .. } => {
            btree::scan(p, *root, as_ref(lo), as_ref(hi), reverse, &mut |k, _| {
                let id = id_in_index_key(k)?;
                let b = btree::get(p, c.root, id)?
                    .ok_or_else(|| Error::corrupt("An index points to a missing record"))?;
                visit(from_bytes(&b)?)
            })?;
        }
    }
    Ok(())
}

fn id_of(r: &Value) -> &str {
    r.get("id").and_then(Value::as_str).unwrap_or("")
}

fn tick(scanned: &mut u64, l: &Limits) -> Result<()> {
    *scanned += 1;
    if scanned.is_multiple_of(256) && l.deadline.is_some_and(|d| Instant::now() > d) {
        return Err(Error::new(
            ErrorCode::Timeout,
            "The query took too long and was stopped",
        )
        .hint("Add a limit, or index the field you filter by"));
    }
    Ok(())
}

pub fn get(p: &impl Pages, q: &GetQuery, l: &Limits) -> Result<Rows> {
    let c = catalog::require(p, &q.collection)?;
    let mut filter = q.filter.clone();
    if let Some(f) = &mut filter {
        bind(&c, f)?;
    }
    if q.after.is_some() && !q.sort.is_empty() {
        return Err(
            Error::new(ErrorCode::BadRequest, "'after' only works without a sort")
                .hint("Use offset with sorted queries"),
        );
    }
    let limit = q.limit.unwrap_or(l.max_rows).min(l.max_rows);
    let mut access = choose(&c, filter.as_ref());

    let single = match q.sort.as_slice() {
        [k] if k.path.len() == 1 => Some((k.path[0].as_str(), k.descending)),
        _ => None,
    };
    // Reading a sorted index beats sorting everything when only a few rows are wanted.
    if let (Access::Scan, Some((f, _)), Some(_)) = (&access, single, q.limit)
        && let Some(root) = c.index(f)
    {
        access = Access::Index {
            field: f.into(),
            root,
            lo: Bound::Unbounded,
            hi: Bound::Unbounded,
            equal: false,
        };
    }
    let by_id = matches!(
        access,
        Access::Id(_) | Access::Scan | Access::Index { equal: true, .. }
    );
    let ordered = match (single, &access) {
        (None, _) if q.sort.is_empty() => by_id,
        (Some(("id", _)), _) => by_id,
        (Some((f, _)), Access::Index { field, .. }) => f == field,
        (_, Access::Id(_)) => true,
        _ => false,
    };
    let reverse = ordered && single.is_some_and(|s| s.1);

    let wanted = q.offset.saturating_add(limit).saturating_add(1);
    let (mut out, mut scanned, mut skipped) = (vec![], 0, 0);
    walk(p, &c, &access, q.after.as_deref(), reverse, &mut |r| {
        tick(&mut scanned, l)?;
        if q.after.as_deref().is_some_and(|a| id_of(&r) <= a)
            || filter.as_ref().is_some_and(|f| !matches(f, &r))
        {
            return Ok(ControlFlow::Continue(()));
        }
        if ordered && skipped < q.offset {
            skipped += 1;
        } else {
            out.push(r);
        }
        Ok(if ordered && skipped + out.len() >= wanted {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        })
    })?;
    if !ordered {
        let null = Value::Null;
        // Records with equal sort values follow id order, in the direction of the last sort.
        let ids_down = q.sort.last().is_some_and(|k| k.descending);
        out.sort_by(|a, b| {
            let keys = q.sort.iter().map(|k| {
                let o = a
                    .path(&k.path)
                    .unwrap_or(&null)
                    .total_cmp(b.path(&k.path).unwrap_or(&null));
                if k.descending { o.reverse() } else { o }
            });
            keys.into_iter().find(|o| o.is_ne()).unwrap_or_else(|| {
                let o = id_of(a).cmp(id_of(b));
                if ids_down { o.reverse() } else { o }
            })
        });
        out.drain(..q.offset.min(out.len()));
    }
    let has_more = out.len() > limit;
    out.truncate(limit);
    if !q.select.is_empty() {
        for r in &mut out {
            *r = project(r, &q.select)?;
        }
    }
    Ok(Rows {
        records: out,
        has_more,
        plan: describe(&access),
        scanned,
    })
}

fn describe(a: &Access) -> String {
    match a {
        Access::Id(_) => "Looked up by id".into(),
        Access::Scan => "Read the whole collection".into(),
        Access::Index {
            field, equal: true, ..
        } => format!("Used the index on {field}"),
        Access::Index { field, .. } => format!("Used a range of the index on {field}"),
    }
}

/// The id always stays, so a result can be updated or deleted.
fn project(r: &Value, select: &[Path]) -> Result<Value> {
    let mut out = Value::Object(vec![(
        "id".into(),
        r.get("id").cloned().unwrap_or(Value::Null),
    )]);
    for path in select {
        if let Some(v) = r.path(path) {
            out.set_path(path, v.clone())?;
        }
    }
    Ok(out)
}

pub fn count(p: &impl Pages, collection: &str, filter: Option<&Expr>, l: &Limits) -> Result<u64> {
    let c = catalog::require(p, collection)?;
    let Some(mut f) = filter.cloned() else {
        return Ok(c.info.records);
    };
    bind(&c, &mut f)?;
    let (mut n, mut scanned) = (0, 0);
    walk(p, &c, &choose(&c, Some(&f)), None, false, &mut |r| {
        tick(&mut scanned, l)?;
        n += u64::from(matches(&f, &r));
        Ok(ControlFlow::Continue(()))
    })?;
    Ok(n)
}

// ---------------------------------------------------------------- writes

fn entry(field: &FieldDef, r: &Value) -> Vec<u8> {
    let mut k = index_key(r.get(&field.name).unwrap_or(&Value::Null))
        .expect("indexed values are checked to be scalars");
    k.extend(id_of(r).as_bytes());
    k
}

fn check_unique(p: &impl Pages, field: &FieldDef, root: PageId, r: &Value) -> Result<()> {
    let v = r.get(&field.name).unwrap_or(&Value::Null);
    if !field.unique || *v == Value::Null {
        return Ok(());
    }
    let key = index_key(v).expect("indexed values are checked to be scalars");
    let me = id_of(r).as_bytes();
    let hi = above(key.clone());
    let clash = btree::scan(
        p,
        root,
        Bound::Included(&key),
        Bound::Excluded(&hi),
        false,
        &mut |k, _| {
            Ok(if id_in_index_key(k)? == me {
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            })
        },
    )?;
    if clash {
        let shown = match v {
            Value::String(s) => format!("\"{s}\""),
            v => v.to_json().to_string(),
        };
        return Err(Error::new(
            ErrorCode::Unique,
            format!("Another record already has {} {shown}", field.name),
        )
        .hint(format!("'{}' must be unique", field.name)));
    }
    Ok(())
}

/// Applies the schema: conversions, required fields, strict mode and size.
pub fn conform(c: &Collection, r: Value) -> Result<Value> {
    let Value::Object(fields) = r else {
        return Err(Error::invalid(format!(
            "A record must be an object with fields, but got a {}",
            r.type_name()
        )));
    };
    if fields.len() > MAX_FIELDS {
        return Err(Error::invalid(format!(
            "A record can have at most {MAX_FIELDS} fields"
        )));
    }
    let mut out = Vec::with_capacity(fields.len());
    for (k, v) in fields {
        let v = match c.field(&k) {
            Some(f) => f.accept(v)?,
            None if k == "id" => v,
            None => {
                check_field_name(&k)?;
                if c.info.strict {
                    let e = Error::invalid(format!("'{}' has no field called '{k}'", c.info.name));
                    return Err(
                        match crate::query::closest(
                            &k,
                            c.info.fields.iter().map(|f| f.name.as_str()),
                        ) {
                            Some(n) => e.hint(format!("Did you mean '{n}'?")),
                            None => e.hint("This collection only accepts fields from its schema"),
                        },
                    );
                }
                v
            }
        };
        out.push((k, v));
    }
    let r = Value::Object(out);
    for f in &c.info.fields {
        if f.required && matches!(r.get(&f.name), None | Some(Value::Null)) {
            return Err(Error::invalid(format!("'{}' is required", f.name)));
        }
    }
    Ok(r)
}

fn store(p: &mut impl PagesMut, c: &Collection, r: &Value) -> Result<()> {
    r.check_shape(0)?;
    let b = to_bytes(r);
    if b.len() > MAX_RECORD {
        return Err(Error::new(
            ErrorCode::TooLarge,
            format!("A record can be at most {} MB", MAX_RECORD >> 20),
        )
        .hint("Keep files on disk or in file storage, and save their address in the record"));
    }
    btree::put(p, c.root, id_of(r).as_bytes(), &b)
}

fn index_fields(c: &Collection) -> Vec<(&FieldDef, PageId)> {
    c.indexes
        .iter()
        .filter_map(|(f, r)| Some((c.field(f)?, *r)))
        .collect()
}

fn insert(p: &mut impl PagesMut, c: &mut Collection, record: Value) -> Result<Value> {
    let Value::Object(mut fields) = record else {
        return Err(Error::invalid(format!(
            "A record must be an object with fields, but got a {}",
            record.type_name()
        )));
    };
    let id = match fields
        .iter()
        .position(|(k, _)| k == "id")
        .map(|i| fields.remove(i).1)
    {
        None | Some(Value::Null) => new_id()?,
        Some(Value::String(s))
            if !s.is_empty() && s.len() <= MAX_ID && !s.chars().any(char::is_control) =>
        {
            s
        }
        Some(_) => {
            return Err(
                Error::invalid(format!("'id' must be text between 1 and {MAX_ID} bytes"))
                    .hint("Leave it out to get one automatically"),
            );
        }
    };
    fields.insert(0, ("id".into(), Value::String(id.clone())));
    let mut r = Value::Object(fields);
    for f in &c.info.fields {
        if r.get(&f.name).is_none()
            && let Some(d) = &f.default
        {
            r.set(
                &f.name,
                match d {
                    DefaultValue::Now => Value::Date(now_ms()),
                    DefaultValue::Value(v) => v.clone(),
                },
            );
        }
    }
    let r = conform(c, r)?;
    if btree::get(p, c.root, id.as_bytes())?.is_some() {
        return Err(Error::new(
            ErrorCode::Unique,
            format!("A record with id \"{id}\" already exists"),
        ));
    }
    for (f, root) in index_fields(c) {
        check_unique(p, f, root, &r)?;
        btree::put(p, root, &entry(f, &r), &[])?;
    }
    store(p, c, &r)?;
    c.info.records += 1;
    Ok(r)
}

fn replace(p: &mut impl PagesMut, c: &Collection, old: &Value, new: Value) -> Result<Value> {
    let new = conform(c, new)?;
    for (f, root) in index_fields(c) {
        let (a, b) = (entry(f, old), entry(f, &new));
        if a != b {
            check_unique(p, f, root, &new)?;
            btree::remove(p, root, &a)?;
            btree::put(p, root, &b, &[])?;
        }
    }
    store(p, c, &new)?;
    Ok(new)
}

/// Finds every match first, so changes cannot affect which records are visited.
fn select_all(p: &impl Pages, c: &Collection, filter: Option<&Expr>) -> Result<Vec<Value>> {
    let mut filter = filter.cloned();
    if let Some(f) = &mut filter {
        bind(c, f)?;
    }
    let mut found = vec![];
    walk(p, c, &choose(c, filter.as_ref()), None, false, &mut |r| {
        if filter.as_ref().is_none_or(|f| matches(f, &r)) {
            found.push(r);
        }
        Ok(ControlFlow::Continue(()))
    })?;
    Ok(found)
}

pub fn write(p: &mut impl PagesMut, s: &Statement) -> Result<Outcome> {
    match s {
        Statement::Add {
            collection,
            records,
        } => {
            let mut c = catalog::require(p, collection)?;
            let added = records
                .iter()
                .map(|r| insert(p, &mut c, r.clone()))
                .collect::<Result<_>>()?;
            c.save(p)?;
            Ok(Outcome::Added(added))
        }
        Statement::Update {
            collection,
            filter,
            set,
            unset,
        } => {
            let c = catalog::require(p, collection)?;
            let touches_id = |path: &Path| path[0] == "id";
            if set.iter().any(|(k, _)| touches_id(k)) || unset.iter().any(touches_id) {
                return Err(Error::invalid("A record's id cannot be changed"));
            }
            let mut out = vec![];
            for old in select_all(p, &c, filter.as_ref())? {
                let mut new = old.clone();
                for (path, v) in set {
                    new.set_path(path, v.clone())?;
                }
                unset.iter().for_each(|path| new.unset_path(path));
                out.push(replace(p, &c, &old, new)?);
            }
            Ok(Outcome::Updated(out))
        }
        Statement::Delete { collection, filter } => {
            let mut c = catalog::require(p, collection)?;
            let found = select_all(p, &c, filter.as_ref())?;
            for r in &found {
                for (f, root) in index_fields(&c) {
                    btree::remove(p, root, &entry(f, r))?;
                }
                btree::remove(p, c.root, id_of(r).as_bytes())?;
            }
            c.info.records -= found.len() as u64;
            c.save(p)?;
            Ok(Outcome::Deleted(
                found.iter().map(|r| id_of(r).to_string()).collect(),
            ))
        }
        Statement::Get(_) | Statement::Count { .. } => unreachable!("reads do not come here"),
    }
}

// ---------------------------------------------------------------- schema changes

/// Adds or changes a field. Existing records must fit; missing values take the default.
pub fn set_field(p: &mut impl PagesMut, collection: &str, field: &FieldDef) -> Result<Collection> {
    let field = &field.clone().checked()?;
    let mut c = catalog::require(p, collection)?;
    match c.info.fields.iter().position(|f| f.name == field.name) {
        Some(i) => c.info.fields[i] = field.clone(),
        None if c.info.fields.len() >= MAX_FIELDS => {
            return Err(Error::invalid(format!(
                "A schema can have at most {MAX_FIELDS} fields"
            )));
        }
        None => c.info.fields.push(field.clone()),
    }
    if let Some(i) = c.indexes.iter().position(|(f, _)| *f == field.name) {
        btree::destroy(p, c.indexes.remove(i).1)?;
    }
    let root = if field.indexed {
        Some(btree::create(p)?)
    } else {
        None
    };
    for old in select_all(p, &c, None)? {
        let mut new = old.clone();
        if field.required
            && matches!(old.get(&field.name), None | Some(Value::Null))
            && let Some(d) = &field.default
        {
            new.set(
                &field.name,
                match d {
                    DefaultValue::Now => Value::Date(now_ms()),
                    DefaultValue::Value(v) => v.clone(),
                },
            );
        }
        let new = conform(&c, new).map_err(|e| {
            e.hint(format!(
                "Fix record {} first, then change the schema",
                id_of(&old)
            ))
        })?;
        if let Some(root) = root {
            check_unique(p, field, root, &new)?;
            btree::put(p, root, &entry(field, &new), &[])?;
        }
        if new != old {
            store(p, &c, &new)?;
        }
    }
    c.indexes.extend(root.map(|r| (field.name.clone(), r)));
    c.save(p)?;
    Ok(c)
}

/// Removes a field from the schema. Its values stay in the records.
pub fn remove_field(p: &mut impl PagesMut, collection: &str, field: &str) -> Result<Collection> {
    let mut c = catalog::require(p, collection)?;
    if c.info.strict {
        return Err(Error::invalid(
            "Turn off strict mode before removing a field",
        ));
    }
    let i = c
        .info
        .fields
        .iter()
        .position(|f| f.name == field)
        .ok_or_else(|| Error::invalid(format!("'{field}' is not in the schema")))?;
    c.info.fields.remove(i);
    if let Some(i) = c.indexes.iter().position(|(f, _)| f == field) {
        btree::destroy(p, c.indexes.remove(i).1)?;
    }
    c.save(p)?;
    Ok(c)
}

pub fn set_strict(p: &mut impl PagesMut, collection: &str, strict: bool) -> Result<Collection> {
    let mut c = catalog::require(p, collection)?;
    c.info.strict = strict;
    if strict {
        for r in select_all(p, &c, None)? {
            let id = id_of(&r).to_string();
            conform(&c, r).map_err(|e| e.hint(format!("Record {id} does not fit the schema")))?;
        }
    }
    c.save(p)?;
    Ok(c)
}

/// EasyQuery names are forgiving, and adding to a new collection creates it.
pub fn settle_name(p: &impl Pages, s: &mut Statement) -> Result<()> {
    if let Some(name) = catalog::resolve(p, s.collection())? {
        *s.collection_mut() = name;
    } else if let Statement::Add { collection, .. } = s {
        *collection = catalog::plural(collection);
    }
    Ok(())
}

pub fn create_if_missing(p: &mut impl PagesMut, s: &Statement) -> Result<()> {
    if let Statement::Add { collection, .. } = s
        && catalog::find(p, collection)?.is_none()
    {
        catalog::create(p, &CollectionDef::new(collection))?;
    }
    Ok(())
}
