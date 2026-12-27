//! The value model: what a field can hold, how values compare, and JSON conversion.

use crate::error::{Error, Result};
use serde_json::{Map, Number, Value as Json};
use std::cmp::Ordering;

pub const MAX_DEPTH: usize = 32;
/// Largest whole number an f64 holds exactly (2^53 - 1).
const MAX_SAFE_INT: f64 = 9_007_199_254_740_991.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    /// Milliseconds since 1970-01-01T00:00:00Z.
    Date(i64),
    String(String),
    Array(Vec<Value>),
    /// Field order is kept as written.
    Object(Vec<(String, Value)>),
}

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            Value::Date(_) => "date",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(o) => o.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    /// Looks up a dotted path such as `address.city`.
    pub fn path(&self, path: &[String]) -> Option<&Value> {
        path.iter().try_fold(self, |v, k| v.get(k))
    }

    pub fn set(&mut self, key: &str, value: Value) {
        if let Value::Object(o) = self {
            match o.iter_mut().find(|(k, _)| k == key) {
                Some(slot) => slot.1 = value,
                None => o.push((key.to_string(), value)),
            }
        }
    }

    pub fn set_path(&mut self, path: &[String], value: Value) -> Result<()> {
        let (first, rest) = path
            .split_first()
            .ok_or_else(|| Error::invalid("Empty field name"))?;
        let Value::Object(_) = self else {
            return Err(Error::invalid(format!(
                "Cannot set '{first}' because the value around it is a {}, not an object",
                self.type_name()
            )));
        };
        if rest.is_empty() {
            self.set(first, value);
            return Ok(());
        }
        if matches!(self.get(first), None | Some(Value::Null)) {
            self.set(first, Value::Object(vec![]));
        }
        let Value::Object(o) = self else {
            unreachable!()
        };
        o.iter_mut()
            .find(|(k, _)| k == first)
            .unwrap()
            .1
            .set_path(rest, value)
    }

    pub fn unset_path(&mut self, path: &[String]) {
        let (Some((first, rest)), Value::Object(o)) = (path.split_first(), self) else {
            return;
        };
        if rest.is_empty() {
            o.retain(|(k, _)| k != first);
        } else if let Some((_, v)) = o.iter_mut().find(|(k, _)| k == first) {
            v.unset_path(rest);
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Value::Null => 0,
            Value::Bool(_) => 1,
            Value::Number(_) => 2,
            Value::Date(_) => 3,
            Value::String(_) => 4,
            Value::Array(_) => 5,
            Value::Object(_) => 6,
        }
    }

    /// Total order used for sorting: null, booleans, numbers, dates, strings, arrays, objects.
    pub fn total_cmp(&self, other: &Value) -> Ordering {
        match (self, other) {
            (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
            (Value::Number(a), Value::Number(b)) => a.total_cmp(b),
            (Value::Date(a), Value::Date(b)) => a.cmp(b),
            (Value::String(a), Value::String(b)) => a.cmp(b),
            (Value::Array(a), Value::Array(b)) => a
                .iter()
                .zip(b)
                .map(|(x, y)| x.total_cmp(y))
                .find(|o| o.is_ne())
                .unwrap_or(a.len().cmp(&b.len())),
            (Value::Object(a), Value::Object(b)) => a
                .iter()
                .zip(b)
                .map(|((k, x), (l, y))| k.cmp(l).then_with(|| x.total_cmp(y)))
                .find(|o| o.is_ne())
                .unwrap_or(a.len().cmp(&b.len())),
            _ => self.rank().cmp(&other.rank()),
        }
    }

    /// Refuses what could be saved but not read back: too deep, unusable names, or not a number.
    /// Parts can each be fine and still break a limit together, so whole records are checked.
    pub(crate) fn check_shape(&self, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(too_deep());
        }
        match self {
            Value::Number(n) if !n.is_finite() => Err(Error::invalid(format!(
                "{n} is not a number EasyDB can store"
            ))),
            Value::Array(a) => a.iter().try_for_each(|v| v.check_shape(depth + 1)),
            Value::Object(o) => o.iter().try_for_each(|(k, v)| {
                check_field_name(k)?;
                v.check_shape(depth + 1)
            }),
            _ => Ok(()),
        }
    }

    /// Converts JSON into a value. `{"$date": "2026-01-31"}` becomes a date.
    pub fn from_json(json: &Json) -> Result<Value> {
        Self::from_json_at(json, 0)
    }

    fn from_json_at(json: &Json, depth: usize) -> Result<Value> {
        if depth > MAX_DEPTH {
            return Err(too_deep());
        }
        Ok(match json {
            Json::Null => Value::Null,
            Json::Bool(b) => Value::Bool(*b),
            Json::Number(n) => {
                let f = n.as_f64().filter(|f| f.is_finite());
                let f = f.ok_or_else(|| {
                    Error::invalid(format!("{n} is not a number EasyDB can store"))
                })?;
                Value::Number(checked_number(f)?)
            }
            Json::String(s) => Value::String(s.clone()),
            Json::Array(a) => Value::Array(
                a.iter()
                    .map(|v| Self::from_json_at(v, depth + 1))
                    .collect::<Result<_>>()?,
            ),
            Json::Object(o) => {
                if o.len() == 1
                    && let Some(d) = o.get("$date")
                {
                    let text = d
                        .as_str()
                        .ok_or_else(|| Error::invalid("$date needs text like \"2026-01-31\""))?;
                    return parse_date(text)
                        .map(Value::Date)
                        .ok_or_else(|| bad_date(text));
                }
                let mut out = Vec::with_capacity(o.len());
                for (k, v) in o {
                    check_field_name(k)?;
                    out.push((k.clone(), Self::from_json_at(v, depth + 1)?));
                }
                Value::Object(out)
            }
        })
    }

    /// Dates come out as ISO 8601 text in UTC.
    pub fn to_json(&self) -> Json {
        self.write_json(false)
    }

    /// Dates come out as `{"$date": "..."}`, so they can be told apart from text.
    pub fn to_typed_json(&self) -> Json {
        self.write_json(true)
    }

    fn write_json(&self, typed: bool) -> Json {
        match self {
            Value::Date(ms) if typed => serde_json::json!({ "$date": format_date(*ms) }),
            Value::Null => Json::Null,
            Value::Bool(b) => Json::Bool(*b),
            Value::Number(n) if n.fract() == 0.0 && n.abs() <= MAX_SAFE_INT => {
                Json::from(*n as i64)
            }
            Value::Number(n) => Number::from_f64(*n).map_or(Json::Null, Json::Number),
            Value::Date(ms) => Json::String(format_date(*ms)),
            Value::String(s) => Json::String(s.clone()),
            Value::Array(a) => Json::Array(a.iter().map(|v| v.write_json(typed)).collect()),
            Value::Object(o) => Json::Object(
                o.iter()
                    .map(|(k, v)| (k.clone(), v.write_json(typed)))
                    .collect::<Map<_, _>>(),
            ),
        }
    }
}

fn too_deep() -> Error {
    Error::invalid(format!("Data is nested more than {MAX_DEPTH} levels deep"))
}

/// Rejects whole numbers that would silently lose digits, and turns -0 into 0.
pub(crate) fn checked_number(f: f64) -> Result<f64> {
    if f.fract() == 0.0 && f.abs() > MAX_SAFE_INT && f.abs() < 1e21 {
        return Err(Error::invalid(format!("{f} is too large to store exactly"))
            .hint("Save long numbers such as IDs or phone numbers as text"));
    }
    Ok(if f == 0.0 { 0.0 } else { f })
}

pub(crate) fn check_field_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 128 {
        return Err(Error::invalid("Field names must be 1 to 128 bytes long"));
    }
    if name.contains('.') || name.starts_with('$') || name.chars().any(char::is_control) {
        return Err(
            Error::invalid(format!("'{name}' is not a valid field name"))
                .hint("Field names cannot contain dots or start with $"),
        );
    }
    Ok(())
}

pub(crate) fn bad_date(text: &str) -> Error {
    Error::invalid(format!("\"{text}\" is not a date EasyDB understands"))
        .hint("Use a form like 2026-01-31 or 2026-01-31T18:30:00Z")
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        yoe + era * 400 + i64::from(m <= 2),
        m,
        doy - (153 * mp + 2) / 5 + 1,
    )
}

/// Parses `YYYY-MM-DD` or an ISO 8601 date and time. A time without a zone is read as UTC.
pub fn parse_date(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    let num = |from: usize, to: usize| -> Option<i64> {
        let s = b.get(from..to)?;
        s.iter()
            .all(u8::is_ascii_digit)
            .then(|| s.iter().fold(0, |n, c| n * 10 + i64::from(c - b'0')))
    };
    let (y, m, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    if b[4] != b'-' || b[7] != b'-' || !(1..=12).contains(&m) || d < 1 {
        return None;
    }
    let days = days_from_civil(y, m, d);
    if civil_from_days(days) != (y, m, d) {
        return None; // e.g. 30 February
    }
    let mut ms = days * 86_400_000;
    if b.len() == 10 {
        return Some(ms);
    }
    let (h, mi) = (num(11, 13)?, num(14, 16)?);
    if !matches!(b[10], b'T' | b't' | b' ') || b[13] != b':' || h > 23 || mi > 59 {
        return None;
    }
    ms += h * 3_600_000 + mi * 60_000;
    let mut i = 16;
    if b.get(i) == Some(&b':') {
        let s = num(17, 19)?;
        if s > 59 {
            return None;
        }
        ms += s * 1000;
        i = 19;
        if b.get(i) == Some(&b'.') {
            let start = i + 1;
            i = start;
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            if i == start {
                return None;
            }
            for (k, scale) in [100, 10, 1].into_iter().enumerate() {
                if start + k < i {
                    ms += i64::from(b[start + k] - b'0') * scale;
                }
            }
        }
    }
    match &b[i..] {
        [] | [b'Z'] | [b'z'] => Some(ms),
        [sign @ (b'+' | b'-'), rest @ ..] if rest.len() == 5 && rest[2] == b':' => {
            let (oh, om) = (num(i + 1, i + 3)?, num(i + 4, i + 6)?);
            if oh > 23 || om > 59 {
                return None;
            }
            let off = (oh * 60 + om) * 60_000;
            Some(if *sign == b'+' { ms - off } else { ms + off })
        }
        _ => None,
    }
}

pub fn format_date(ms: i64) -> String {
    let (days, t) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        t / 3_600_000,
        t / 60_000 % 60,
        t / 1000 % 60,
        t % 1000
    )
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        assert_eq!(parse_date("1970-01-01"), Some(0));
        assert_eq!(
            parse_date("2000-02-29T12:30:45.123Z"),
            Some(951_827_445_123)
        );
        assert_eq!(
            parse_date("2026-01-31T05:30:00+05:30"),
            parse_date("2026-01-31")
        );
        for t in [
            "2026-02-30",
            "2026-13-01",
            "26-01-01",
            "2026-01-01T25:00",
            "2026-01-01T10:00:00.",
            "2026/01/01",
            "",
            "é026-01-01",
        ] {
            assert_eq!(parse_date(t), None, "{t}");
        }
        for ms in [
            0,
            -1,
            951_827_445_123,
            -62_135_596_800_000,
            253_402_300_799_999,
        ] {
            assert_eq!(parse_date(&format_date(ms)), Some(ms));
        }
    }

    #[test]
    fn typed_json_round_trips_dates() {
        let v = Value::Array(vec![Value::Date(5), Value::String("1970-01-01".into())]);
        assert_eq!(Value::from_json(&v.to_typed_json()).unwrap(), v);
    }

    #[test]
    fn numbers_that_lose_digits_are_refused() {
        assert!(Value::from_json(&serde_json::json!(9_007_199_254_740_993_i64)).is_err());
        assert_eq!(
            Value::from_json(&serde_json::json!(42)).unwrap().to_json(),
            serde_json::json!(42)
        );
        assert_eq!(
            Value::from_json(&serde_json::json!(1.5)).unwrap().to_json(),
            serde_json::json!(1.5)
        );
    }
}
