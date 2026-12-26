//! Binary encodings: compact records, and index keys whose byte order equals value order.

use crate::error::{Error, Result};
use crate::value::Value;

fn put_len(out: &mut Vec<u8>, mut n: usize) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

pub fn encode(v: &Value, out: &mut Vec<u8>) {
    let text = |out: &mut Vec<u8>, s: &str| {
        put_len(out, s.len());
        out.extend_from_slice(s.as_bytes());
    };
    match v {
        Value::Null => out.push(0),
        Value::Bool(false) => out.push(1),
        Value::Bool(true) => out.push(2),
        Value::Number(n) => {
            out.push(3);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Value::Date(d) => {
            out.push(4);
            out.extend_from_slice(&d.to_le_bytes());
        }
        Value::String(s) => {
            out.push(5);
            text(out, s);
        }
        Value::Array(a) => {
            out.push(6);
            put_len(out, a.len());
            a.iter().for_each(|v| encode(v, out));
        }
        Value::Object(o) => {
            out.push(7);
            put_len(out, o.len());
            for (k, v) in o {
                text(out, k);
                encode(v, out);
            }
        }
    }
}

pub fn to_bytes(v: &Value) -> Vec<u8> {
    let mut out = Vec::with_capacity(128);
    encode(v, &mut out);
    out
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn len(&mut self) -> Option<usize> {
        let (mut n, mut shift) = (0usize, 0);
        loop {
            let b = self.take(1)?[0];
            n |= usize::from(b & 0x7f) << shift;
            if b < 0x80 {
                return Some(n);
            }
            shift += 7;
            if shift > 28 {
                return None;
            }
        }
    }
    fn text(&mut self) -> Option<String> {
        let n = self.len()?;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > crate::value::MAX_DEPTH + 2 {
            return None;
        }
        Some(match self.take(1)?[0] {
            0 => Value::Null,
            1 => Value::Bool(false),
            2 => Value::Bool(true),
            3 => Value::Number(f64::from_le_bytes(self.take(8)?.try_into().ok()?)),
            4 => Value::Date(i64::from_le_bytes(self.take(8)?.try_into().ok()?)),
            5 => Value::String(self.text()?),
            6 => {
                let n = self.len()?;
                let mut a = Vec::with_capacity(n.min(1024));
                for _ in 0..n {
                    a.push(self.value(depth + 1)?);
                }
                Value::Array(a)
            }
            7 => {
                let n = self.len()?;
                let mut o = Vec::with_capacity(n.min(1024));
                for _ in 0..n {
                    o.push((self.text()?, self.value(depth + 1)?));
                }
                Value::Object(o)
            }
            _ => return None,
        })
    }
}

pub fn from_bytes(b: &[u8]) -> Result<Value> {
    let mut r = Reader(b);
    match r.value(0) {
        Some(v) if r.0.is_empty() => Ok(v),
        _ => Err(Error::corrupt("A stored record could not be decoded")),
    }
}

pub const TAG_NULL: u8 = 1;
pub const TAG_BOOL: u8 = 2;
pub const TAG_NUMBER: u8 = 3;
pub const TAG_DATE: u8 = 4;
pub const TAG_STRING: u8 = 5;
/// Longest index key prefix, leaving room for a record id inside the B+ tree key limit.
pub const MAX_INDEX_VALUE: usize = 768;

/// Order-preserving and prefix-free, so a record id can follow it. Lists and objects have none.
pub fn index_key(v: &Value) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(16);
    match v {
        Value::Null => out.push(TAG_NULL),
        Value::Bool(b) => out.extend([TAG_BOOL, u8::from(*b)]),
        Value::Number(n) => {
            let bits = n.to_bits();
            let bits = if bits >> 63 == 1 {
                !bits
            } else {
                bits | 1 << 63
            };
            out.push(TAG_NUMBER);
            out.extend(bits.to_be_bytes());
        }
        Value::Date(d) => {
            out.push(TAG_DATE);
            out.extend(((*d as u64) ^ (1 << 63)).to_be_bytes());
        }
        Value::String(s) => {
            out.push(TAG_STRING);
            for &b in s.as_bytes() {
                out.push(b);
                if b == 0 {
                    out.push(0xff);
                }
            }
            out.extend([0, 0]);
        }
        Value::Array(_) | Value::Object(_) => return None,
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn scalar() -> impl Strategy<Value = Value> {
        prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::Bool),
            (-1e15..1e15f64).prop_map(Value::Number),
            (-1000i32..1000).prop_map(|n| Value::Number(n.into())),
            any::<i64>().prop_map(Value::Date),
            "[\\x00-\\x02a-c\u{e9}]{0,6}".prop_map(Value::String),
        ]
    }
    fn any_value() -> impl Strategy<Value = Value> {
        scalar().prop_recursive(4, 32, 5, |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..5).prop_map(Value::Array),
                prop::collection::vec(("[a-z]{1,5}", inner), 0..5).prop_map(Value::Object),
            ]
        })
    }

    proptest! {
        #[test]
        fn records_round_trip(v in any_value()) {
            prop_assert_eq!(from_bytes(&to_bytes(&v)).unwrap(), v);
        }

        #[test]
        fn index_keys_sort_like_values(a in scalar(), b in scalar()) {
            let (ka, kb) = (index_key(&a).unwrap(), index_key(&b).unwrap());
            prop_assert_eq!(ka.cmp(&kb), a.total_cmp(&b));
            if ka != kb {
                prop_assert!(!kb.starts_with(&ka));
            }
        }

        #[test]
        fn random_bytes_never_panic(b in prop::collection::vec(any::<u8>(), 0..200)) {
            let _ = from_bytes(&b);
        }
    }
}
