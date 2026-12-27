//! Collections, their schemas and their indexes.

use crate::btree;
use crate::encode::{MAX_INDEX_VALUE, from_bytes, index_key, to_bytes};
use crate::error::{Error, ErrorCode, Result};
use crate::pager::{CATALOG_ROOT, PageId, Pages, PagesMut};
use crate::value::{Value, bad_date, check_field_name, now_ms, parse_date};
use serde_json::{Map, Value as Json, json};
use std::ops::{Bound, ControlFlow};

pub const MAX_FIELDS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldType {
    Any,
    String,
    Number,
    Boolean,
    Date,
    Array,
    Object,
}

impl FieldType {
    pub fn as_str(self) -> &'static str {
        match self {
            FieldType::Any => "any",
            FieldType::String => "string",
            FieldType::Number => "number",
            FieldType::Boolean => "boolean",
            FieldType::Date => "date",
            FieldType::Array => "array",
            FieldType::Object => "object",
        }
    }
    pub fn parse(s: &str) -> Result<FieldType> {
        use FieldType::*;
        [Any, String, Number, Boolean, Date, Array, Object]
            .into_iter()
            .find(|t| t.as_str() == s)
            .ok_or_else(|| {
                Error::invalid(format!("'{s}' is not a field type"))
                    .hint("Use any, string, number, boolean, date, array or object")
            })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DefaultValue {
    Value(Value),
    /// The time the record is added. Only for date fields.
    Now,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldDef {
    pub name: String,
    pub kind: FieldType,
    pub required: bool,
    pub unique: bool,
    pub indexed: bool,
    pub default: Option<DefaultValue>,
}

fn flag(o: &Map<String, Json>, key: &str) -> Result<bool> {
    match o.get(key) {
        None => Ok(false),
        Some(Json::Bool(b)) => Ok(*b),
        Some(_) => Err(Error::invalid(format!("'{key}' must be true or false"))),
    }
}

fn only_keys(o: &Map<String, Json>, allowed: &[&str], what: &str) -> Result<()> {
    match o.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(Error::invalid(format!("Unknown {what} setting '{k}'"))
            .hint(format!("Allowed: {}", allowed.join(", ")))),
        None => Ok(()),
    }
}

impl FieldDef {
    pub fn new(name: &str, kind: FieldType) -> Self {
        FieldDef {
            name: name.into(),
            kind,
            required: false,
            unique: false,
            indexed: false,
            default: None,
        }
    }

    pub fn from_json(j: &Json) -> Result<FieldDef> {
        let o = j
            .as_object()
            .ok_or_else(|| Error::invalid("A field must be an object with a name"))?;
        only_keys(
            o,
            &["name", "type", "required", "unique", "indexed", "default"],
            "field",
        )?;
        let name = o
            .get("name")
            .and_then(Json::as_str)
            .ok_or_else(|| Error::invalid("A field needs a name"))?;
        let kind = match o.get("type") {
            None => FieldType::Any,
            Some(t) => FieldType::parse(t.as_str().unwrap_or("?"))?,
        };
        let mut def = FieldDef {
            name: name.to_string(),
            kind,
            required: flag(o, "required")?,
            unique: flag(o, "unique")?,
            indexed: flag(o, "indexed")?,
            default: None,
        };
        def.default = match o.get("default") {
            None | Some(Json::Null) => None,
            Some(Json::String(s)) if kind == FieldType::Date && s == "now" => {
                Some(DefaultValue::Now)
            }
            Some(v) => Some(DefaultValue::Value(Value::from_json(v)?)),
        };
        def.checked()
    }

    /// Applies every rule about field definitions. Definitions can come from JSON or from Rust.
    pub(crate) fn checked(mut self) -> Result<FieldDef> {
        check_field_name(&self.name)?;
        if self.name == "id" {
            return Err(Error::invalid(
                "Every record already has an 'id' field, so it cannot be defined",
            ));
        }
        self.indexed |= self.unique;
        if self.indexed && matches!(self.kind, FieldType::Array | FieldType::Object) {
            return Err(Error::invalid(format!(
                "'{}' is a {} field, which cannot be indexed or unique",
                self.name,
                self.kind.as_str()
            )));
        }
        self.default = match self.default.take() {
            Some(DefaultValue::Now) if self.kind != FieldType::Date => {
                return Err(Error::invalid(format!(
                    "'{}' is not a date field, so its default cannot be now",
                    self.name
                )));
            }
            Some(DefaultValue::Value(v)) => {
                // The default sits one level down in each record.
                v.check_shape(1)?;
                Some(DefaultValue::Value(self.accept(v)?))
            }
            other => other,
        };
        Ok(self)
    }

    pub fn to_json(&self) -> Json {
        json!({
            "name": self.name,
            "type": self.kind.as_str(),
            "required": self.required,
            "unique": self.unique,
            "indexed": self.indexed,
            "default": match &self.default {
                None => Json::Null,
                Some(DefaultValue::Now) => json!("now"),
                Some(DefaultValue::Value(v)) => v.to_json(),
            },
        })
    }

    /// Checks a value against this field. Text in a date field is converted to a date.
    pub fn accept(&self, v: Value) -> Result<Value> {
        let v = match (self.kind, v) {
            (_, Value::Null) => return Ok(Value::Null),
            (FieldType::Date, Value::String(s)) => {
                Value::Date(parse_date(&s).ok_or_else(|| bad_date(&s))?)
            }
            (_, v) => v,
        };
        if self.kind != FieldType::Any && v.type_name() != self.kind.as_str() {
            return Err(Error::invalid(format!(
                "'{}' must be a {}, but got a {}",
                self.name,
                self.kind.as_str(),
                v.type_name()
            )));
        }
        if self.indexed {
            let key = index_key(&v).ok_or_else(|| {
                Error::invalid(format!(
                    "'{}' is indexed, so it cannot hold a {}",
                    self.name,
                    v.type_name()
                ))
            })?;
            if key.len() > MAX_INDEX_VALUE {
                return Err(Error::invalid(format!(
                    "'{}' is indexed, so its text must be under {MAX_INDEX_VALUE} bytes",
                    self.name
                )));
            }
        }
        Ok(v)
    }
}

/// What a user supplies to create a collection.
#[derive(Debug, Clone, Default)]
pub struct CollectionDef {
    pub name: String,
    pub fields: Vec<FieldDef>,
    /// Refuse fields that are not in the schema.
    pub strict: bool,
}

impl CollectionDef {
    pub fn new(name: &str) -> Self {
        CollectionDef {
            name: name.into(),
            ..Default::default()
        }
    }
    pub fn field(mut self, f: FieldDef) -> Self {
        self.fields.push(f);
        self
    }
    pub fn from_json(j: &Json) -> Result<Self> {
        let o = j
            .as_object()
            .ok_or_else(|| Error::invalid("Send an object with a collection name"))?;
        only_keys(o, &["name", "fields", "strict"], "collection")?;
        let name = o
            .get("name")
            .and_then(Json::as_str)
            .ok_or_else(|| Error::invalid("A collection needs a name"))?;
        let fields = match o.get("fields") {
            None => vec![],
            Some(Json::Array(a)) => a.iter().map(FieldDef::from_json).collect::<Result<_>>()?,
            Some(_) => return Err(Error::invalid("'fields' must be a list")),
        };
        Ok(CollectionDef {
            name: name.into(),
            fields,
            strict: flag(o, "strict")?,
        })
    }
}

/// What callers see about a collection.
#[derive(Debug, Clone)]
pub struct CollectionInfo {
    pub name: String,
    pub fields: Vec<FieldDef>,
    pub strict: bool,
    pub records: u64,
    pub created_at: i64,
}

impl CollectionInfo {
    pub fn to_json(&self) -> Json {
        json!({
            "name": self.name,
            "records": self.records,
            "strict": self.strict,
            "createdAt": Value::Date(self.created_at).to_json(),
            "fields": self.fields.iter().map(FieldDef::to_json).collect::<Vec<_>>(),
        })
    }
}

/// Stored form: schema plus tree roots.
#[derive(Debug, Clone)]
pub struct Collection {
    pub info: CollectionInfo,
    pub root: PageId,
    pub indexes: Vec<(String, PageId)>,
}

impl Collection {
    pub fn field(&self, name: &str) -> Option<&FieldDef> {
        self.info.fields.iter().find(|f| f.name == name)
    }
    pub fn index(&self, field: &str) -> Option<PageId> {
        self.indexes.iter().find(|(f, _)| f == field).map(|i| i.1)
    }

    fn to_value(&self) -> Value {
        let n = |v: u64| Value::Number(v as f64);
        let fields = self.info.fields.iter().map(|f| {
            let (now, default) = match &f.default {
                Some(DefaultValue::Now) => (true, Value::Null),
                Some(DefaultValue::Value(v)) => (false, v.clone()),
                None => (false, Value::Null),
            };
            Value::Array(vec![
                Value::String(f.name.clone()),
                Value::String(f.kind.as_str().into()),
                Value::Bool(f.required),
                Value::Bool(f.unique),
                Value::Bool(f.indexed),
                Value::Bool(now),
                default,
            ])
        });
        let indexes = self
            .indexes
            .iter()
            .map(|(f, r)| Value::Array(vec![Value::String(f.clone()), n((*r).into())]));
        Value::Array(vec![
            Value::String(self.info.name.clone()),
            n(self.root.into()),
            n(self.info.records),
            Value::Date(self.info.created_at),
            Value::Bool(self.info.strict),
            Value::Array(fields.collect()),
            Value::Array(indexes.collect()),
        ])
    }

    fn from_value(v: Value) -> Option<Collection> {
        let Value::Array(a) = v else { return None };
        let [
            Value::String(name),
            Value::Number(root),
            Value::Number(records),
            Value::Date(created),
            Value::Bool(strict),
            Value::Array(fields),
            Value::Array(indexes),
        ] = <[Value; 7]>::try_from(a).ok()?
        else {
            return None;
        };
        let fields = fields.into_iter().map(|f| {
            let Value::Array(f) = f else { return None };
            let [
                Value::String(name),
                Value::String(kind),
                Value::Bool(required),
                Value::Bool(unique),
                Value::Bool(indexed),
                Value::Bool(now),
                default,
            ] = <[Value; 7]>::try_from(f).ok()?
            else {
                return None;
            };
            let default = match (now, default) {
                (true, _) => Some(DefaultValue::Now),
                (false, Value::Null) => None,
                (false, v) => Some(DefaultValue::Value(v)),
            };
            Some(FieldDef {
                name,
                kind: FieldType::parse(&kind).ok()?,
                required,
                unique,
                indexed,
                default,
            })
        });
        let indexes = indexes.into_iter().map(|i| {
            let Value::Array(i) = i else { return None };
            let [Value::String(f), Value::Number(r)] = <[Value; 2]>::try_from(i).ok()? else {
                return None;
            };
            Some((f, r as PageId))
        });
        Some(Collection {
            info: CollectionInfo {
                name,
                fields: fields.collect::<Option<_>>()?,
                strict,
                records: records as u64,
                created_at: created,
            },
            root: root as PageId,
            indexes: indexes.collect::<Option<_>>()?,
        })
    }

    pub fn save(&self, p: &mut impl PagesMut) -> Result<()> {
        btree::put(
            p,
            CATALOG_ROOT,
            self.info.name.as_bytes(),
            &to_bytes(&self.to_value()),
        )
    }
}

/// Checks that a stored description follows the same rules as a new one.
pub fn check(c: &Collection) -> Result<()> {
    let bad = |why: String| {
        Error::corrupt(format!(
            "The description of '{}' is damaged: {why}",
            c.info.name
        ))
    };
    check_name(&c.info.name).map_err(|e| bad(e.message))?;
    let mut indexed = vec![];
    for (i, f) in c.info.fields.iter().enumerate() {
        if c.info.fields[..i].iter().any(|g| g.name == f.name) {
            return Err(bad(format!("the field '{}' is listed twice", f.name)));
        }
        let same = f.clone().checked().map_err(|e| bad(e.message))?;
        if same != *f {
            return Err(bad(format!("the field '{}' is not valid", f.name)));
        }
        if f.indexed {
            indexed.push(&f.name);
        }
    }
    let mut stored: Vec<_> = c.indexes.iter().map(|(f, _)| f).collect();
    stored.sort();
    indexed.sort();
    if stored != indexed {
        return Err(bad("its indexes do not match its fields".into()));
    }
    Ok(())
}

pub fn list(p: &impl Pages) -> Result<Vec<Collection>> {
    let mut out = vec![];
    btree::scan(
        p,
        CATALOG_ROOT,
        Bound::Unbounded,
        Bound::Unbounded,
        false,
        &mut |key, v| {
            let c = Collection::from_value(from_bytes(&v.load(p)?)?)
                .filter(|c| c.info.name.as_bytes() == key);
            out.push(c.ok_or_else(|| Error::corrupt("A collection description is damaged"))?);
            Ok(ControlFlow::Continue(()))
        },
    )?;
    Ok(out)
}

pub fn find(p: &impl Pages, name: &str) -> Result<Option<Collection>> {
    // Names longer than a key cannot exist and must not be looked up.
    if name.len() > 64 {
        return Ok(None);
    }
    match btree::get(p, CATALOG_ROOT, name.as_bytes())? {
        None => Ok(None),
        Some(b) => Collection::from_value(from_bytes(&b)?)
            .map(Some)
            .ok_or_else(|| Error::corrupt(format!("The description of '{name}' is damaged"))),
    }
}

pub fn require(p: &impl Pages, name: &str) -> Result<Collection> {
    if let Some(c) = find(p, name)? {
        return Ok(c);
    }
    let names: Vec<_> = list(p)?.into_iter().map(|c| c.info.name).collect();
    let e = Error::new(
        ErrorCode::CollectionNotFound,
        format!("There is no collection called '{name}'"),
    );
    Err(
        match crate::query::closest(name, names.iter().map(String::as_str)) {
            Some(n) => e.hint(format!("Did you mean '{n}'?")),
            None if names.is_empty() => e.hint("The database has no collections yet"),
            None => e.hint(format!("Collections: {}", names.join(", "))),
        },
    )
}

/// Finds the stored name for a word used in EasyQuery: `customer` and `Customers` reach `customers`.
pub fn resolve(p: &impl Pages, word: &str) -> Result<Option<String>> {
    if let Some(c) = find(p, word)? {
        return Ok(Some(c.info.name));
    }
    let names: Vec<_> = list(p)?.into_iter().map(|c| c.info.name).collect();
    let w = word.to_lowercase();
    let mut forms = vec![w.clone(), plural(&w)];
    forms.extend(w.strip_suffix("ies").map(|s| format!("{s}y")));
    forms.extend(w.strip_suffix("es").map(str::to_string));
    forms.extend(w.strip_suffix('s').map(str::to_string));
    Ok(forms
        .iter()
        .find_map(|f| names.iter().find(|n| n.to_lowercase() == *f).cloned()))
}

pub fn plural(word: &str) -> String {
    let ends = |s: &[&str]| s.iter().any(|e| word.ends_with(e));
    if ends(&["s", "S"]) {
        word.to_string()
    } else if ends(&["x", "ch", "sh"]) {
        format!("{word}es")
    } else if word.ends_with('y') && !ends(&["ay", "ey", "oy", "uy"]) {
        format!("{}ies", &word[..word.len() - 1])
    } else {
        format!("{word}s")
    }
}

pub fn check_name(name: &str) -> Result<()> {
    let ok = name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if ok {
        return Ok(());
    }
    Err(
        Error::invalid(format!("'{name}' is not a valid collection name"))
            .hint("Start with a letter, then use letters, numbers, - or _ (64 characters at most)"),
    )
}

pub fn create(p: &mut impl PagesMut, def: &CollectionDef) -> Result<Collection> {
    check_name(&def.name)?;
    if let Some(c) = list(p)?
        .into_iter()
        .find(|c| c.info.name.eq_ignore_ascii_case(&def.name))
    {
        return Err(Error::new(
            ErrorCode::CollectionExists,
            format!("A collection called '{}' already exists", c.info.name),
        ));
    }
    if def.fields.len() > MAX_FIELDS {
        return Err(Error::invalid(format!(
            "A schema can have at most {MAX_FIELDS} fields"
        )));
    }
    let fields = def.fields.iter().cloned().map(FieldDef::checked);
    let fields = fields.collect::<Result<Vec<_>>>()?;
    let mut indexes = vec![];
    for (i, f) in fields.iter().enumerate() {
        if fields[..i].iter().any(|g| g.name == f.name) {
            return Err(Error::invalid(format!(
                "The field '{}' is listed twice",
                f.name
            )));
        }
        if f.indexed {
            indexes.push((f.name.clone(), btree::create(p)?));
        }
    }
    let c = Collection {
        info: CollectionInfo {
            name: def.name.clone(),
            fields,
            strict: def.strict,
            records: 0,
            created_at: now_ms(),
        },
        root: btree::create(p)?,
        indexes,
    };
    c.save(p)?;
    Ok(c)
}

pub fn drop(p: &mut impl PagesMut, name: &str) -> Result<()> {
    let c = require(p, name)?;
    btree::destroy(p, c.root)?;
    for (_, r) in &c.indexes {
        btree::destroy(p, *r)?;
    }
    btree::remove(p, CATALOG_ROOT, name.as_bytes())?;
    Ok(())
}
