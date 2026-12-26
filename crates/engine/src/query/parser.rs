//! Recursive-descent parser for EasyQuery. The grammar is in docs/QUERY_LANGUAGE.md.

use super::ast::*;
use super::closest;
use super::lexer::{Tok, Token, fail, lex};
use crate::error::{Error, Result};
use crate::value::{MAX_DEPTH, Value, bad_date, parse_date};
use std::collections::{BTreeMap, BTreeSet};

pub type Params = BTreeMap<String, Value>;
pub const MAX_QUERY_CHARS: usize = 20_000;

const VERBS: [&str; 13] = [
    "show", "get", "find", "list", "fetch", "count", "how", "add", "insert", "create", "update",
    "delete", "remove",
];
const CLAUSES: [&str; 9] = [
    "where", "sorted", "sort", "ordered", "order", "limit", "offset", "skip", "first",
];

/// Parses one query. Values for `:name` placeholders come from `params` and are never re-parsed.
pub fn parse(src: &str, params: &Params) -> Result<Statement> {
    if src.chars().count() > MAX_QUERY_CHARS {
        return Err(fail(
            0,
            0,
            format!("The query is longer than {MAX_QUERY_CHARS} characters"),
        ));
    }
    let mut p = Parser {
        t: lex(src)?,
        i: 0,
        params,
        used: BTreeSet::new(),
    };
    let s = p.statement()?;
    if let Some(extra) = params.keys().find(|k| !p.used.contains(*k)) {
        return Err(fail(
            0,
            0,
            format!("The value '{extra}' was sent but :{extra} is not in the query"),
        ));
    }
    Ok(s)
}

struct Parser<'a> {
    t: Vec<Token>,
    i: usize,
    params: &'a Params,
    used: BTreeSet<String>,
}

impl Parser<'_> {
    fn peek(&self) -> &Tok {
        &self.t[self.i].tok
    }
    fn next(&mut self) -> Tok {
        let t = self.t[self.i].tok.clone();
        if self.i + 1 < self.t.len() {
            self.i += 1;
        }
        t
    }
    fn is(&self, words: &[&str]) -> bool {
        matches!(self.peek(), Tok::Word(w) if words.iter().any(|x| w.eq_ignore_ascii_case(x)))
    }
    fn eat(&mut self, words: &[&str]) -> bool {
        let hit = self.is(words);
        if hit {
            self.next();
        }
        hit
    }
    /// Consumes a run of words only when all of them match.
    fn eat_all(&mut self, words: &[&str]) -> bool {
        let start = self.i;
        if words.iter().all(|w| self.eat(&[w])) {
            return true;
        }
        self.i = start;
        false
    }
    fn eat_sym(&mut self, s: &str) -> bool {
        let hit = matches!(self.peek(), Tok::Sym(x) if *x == s);
        if hit {
            self.next();
        }
        hit
    }
    fn fail(&self, message: impl Into<String>) -> Error {
        let t = &self.t[self.i];
        fail(t.at, t.len, message)
    }
    fn found(&self) -> String {
        match self.peek() {
            Tok::Word(w) | Tok::Name(w) => format!("'{w}'"),
            Tok::Text(s) => format!("\"{s}\""),
            Tok::Number(n) => format!("{n}"),
            Tok::Param(p) => format!(":{p}"),
            Tok::Sym(s) => format!("'{s}'"),
            Tok::End => "the end of the query".into(),
        }
    }

    fn statement(&mut self) -> Result<Statement> {
        self.eat(&["please"]);
        let s = if self.eat(&["show", "get", "find", "list", "fetch"]) {
            self.get()?
        } else if self.eat(&["count"]) || self.eat_all(&["how", "many"]) {
            self.eat(&["the"]);
            self.eat(&["all"]);
            let collection = self.collection()?;
            self.eat_all(&["are", "there"]);
            let filter = self.filter()?;
            Statement::Count { collection, filter }
        } else if self.eat(&["add", "insert", "create"]) {
            self.add()?
        } else if self.eat(&["update"]) {
            self.update()?
        } else if self.eat(&["delete", "remove"]) {
            self.delete()?
        } else {
            let e = match self.peek() {
                Tok::End => self.fail("The query is empty"),
                _ => self.fail(format!("A query cannot start with {}", self.found())),
            };
            return Err(match self.peek() {
                Tok::Word(w) if w.eq_ignore_ascii_case("select") => {
                    e.hint("EasyQuery is not SQL. Try: show all customers")
                }
                Tok::Word(w) => match closest(w, VERBS.into_iter()) {
                    Some(v) => e.hint(format!("Did you mean '{v}'?")),
                    None => e.hint("Start with show, count, add, update or delete"),
                },
                _ => e.hint("Try: show all customers"),
            });
        };
        if *self.peek() != Tok::End {
            let e = self.fail(format!("Did not expect {} here", self.found()));
            return Err(match self.peek() {
                Tok::Word(w) if w.eq_ignore_ascii_case("with") => {
                    e.hint("Use 'where' to filter, for example: where city is \"Sirsa\"")
                }
                Tok::Word(w) => match closest(w, CLAUSES.into_iter()) {
                    Some(c) => e.hint(format!("Did you mean '{c}'?")),
                    None => e.hint(
                        "After the collection you can write where, sorted by, limit or offset",
                    ),
                },
                _ => e,
            });
        }
        Ok(s)
    }

    /// `order` is a common collection name, so clause words only count when used as clauses.
    fn clause_at(&self, i: usize) -> bool {
        let word = |i: usize, words: &[&str]| matches!(self.t.get(i).map(|t| &t.tok), Some(Tok::Word(w)) if words.iter().any(|x| w.eq_ignore_ascii_case(x)));
        word(i, &["where"])
            || (word(i, &["sort", "sorted", "order", "ordered"]) && word(i + 1, &["by"]))
            || (word(i, &["limit", "offset", "skip"])
                && matches!(
                    self.t.get(i + 1).map(|t| &t.tok),
                    Some(Tok::Number(_) | Tok::Param(_))
                ))
    }

    fn collection(&mut self) -> Result<String> {
        match self.peek().clone() {
            Tok::Word(w) if !self.clause_at(self.i) => {
                self.next();
                Ok(w)
            }
            Tok::Name(w) => {
                self.next();
                Ok(w)
            }
            Tok::Text(s) => Err(self
                .fail("A collection name does not need quotes")
                .hint(format!("Write {s} without quotes"))),
            _ => Err(self
                .fail(format!(
                    "Expected a collection name but found {}",
                    self.found()
                ))
                .hint("For example: show all customers")),
        }
    }

    fn whole(&mut self, what: &str) -> Result<usize> {
        let v = match self.peek().clone() {
            Tok::Number(n) => Value::Number(n),
            Tok::Param(_) => {
                let at = self.i;
                let v = self.value(0)?;
                self.i = at;
                v
            }
            _ => {
                return Err(self.fail(format!(
                    "Expected a number after '{what}' but found {}",
                    self.found()
                )));
            }
        };
        match v {
            Value::Number(n) if n >= 0.0 && n.fract() == 0.0 && n <= 1e9 => {
                self.next();
                Ok(n as usize)
            }
            _ => Err(self.fail(format!("'{what}' needs a whole number, zero or more"))),
        }
    }

    fn get(&mut self) -> Result<Statement> {
        let mut q = GetQuery::default();
        self.eat(&["me"]);
        self.eat(&["the"]);
        self.eat(&["all", "every"]);
        self.eat(&["the"]);
        // `first 10 orders`, or `first order` for one. In `show first` and `show first from x`
        // the same word is a name.
        let how_many = |p: &mut Self, what| match p.t.get(p.i + 1).map(|t| &t.tok) {
            Some(Tok::Number(_) | Tok::Param(_)) => {
                p.next();
                p.whole(what).map(Some)
            }
            Some(Tok::Name(_)) => {
                p.next();
                Ok(Some(1))
            }
            Some(Tok::Word(w))
                if !["from", "of", "and"].contains(&w.to_lowercase().as_str())
                    && !p.clause_at(p.i + 1) =>
            {
                p.next();
                Ok(Some(1))
            }
            _ => Ok(None),
        };
        if self.is(&["first", "top"]) {
            q.limit = how_many(self, "first")?;
        } else if self.is(&["last", "latest", "newest"])
            && let Some(n) = how_many(self, "last")?
        {
            q.limit = Some(n);
            q.sort = vec![SortKey {
                path: vec!["id".into()],
                descending: true,
            }];
        }
        // `show name and city from customers` picks fields. Without `from` this was a collection.
        let start = self.i;
        let mut fields = vec![];
        while let Ok(path) = self.path() {
            fields.push(path);
            if !(self.eat_sym(",") || self.eat(&["and"])) {
                break;
            }
        }
        if !fields.is_empty() && self.eat(&["from", "of"]) {
            q.select = fields;
            self.eat(&["the"]);
            self.eat(&["all", "every"]);
        } else {
            self.i = start;
        }
        q.collection = self.collection()?;

        let (mut had_sort, mut had_offset) = (false, false);
        loop {
            let at = self.i;
            let twice = |p: &mut Self, what| {
                p.i = at;
                Err(p.fail(format!("'{what}' appears twice")))
            };
            if self.is(&["where"]) {
                if q.filter.is_some() {
                    return Err(self
                        .fail("'where' appears twice")
                        .hint("Join conditions with and / or"));
                }
                q.filter = self.filter()?;
            } else if self.eat(&["sorted", "sort", "ordered", "order"]) {
                if had_sort || !q.sort.is_empty() {
                    return twice(self, "sort");
                }
                had_sort = true;
                if !self.eat(&["by"]) {
                    return Err(self
                        .fail(format!("Expected 'by' but found {}", self.found()))
                        .hint("For example: sorted by name"));
                }
                loop {
                    let path = self.path()?;
                    let descending = self.eat(&["descending", "desc"]);
                    if !descending {
                        self.eat(&["ascending", "asc"]);
                    }
                    q.sort.push(SortKey { path, descending });
                    if !(self.eat_sym(",") || self.eat_all(&["then", "by"]) || self.eat(&["then"]))
                    {
                        break;
                    }
                }
            } else if self.eat(&["limit"]) {
                if q.limit.is_some() {
                    return twice(self, "limit");
                }
                self.eat(&["to"]);
                q.limit = Some(self.whole("limit")?);
            } else if self.eat(&["offset", "skip"]) {
                if had_offset {
                    return twice(self, "offset");
                }
                had_offset = true;
                q.offset = self.whole("offset")?;
            } else {
                return Ok(Statement::Get(q));
            }
        }
    }

    fn add(&mut self) -> Result<Statement> {
        self.eat(&["a", "an", "new"]);
        self.eat(&["new"]);
        let collection = self.collection()?;
        if matches!(self.peek(), Tok::Sym("{")) {
            let record = self.value(0)?;
            return Ok(Statement::Add {
                collection,
                records: vec![record],
            });
        }
        if !self.eat(&["with"]) {
            return Err(self
                .fail(format!("Expected 'with' but found {}", self.found()))
                .hint(format!(
                    "For example: add {collection} with name \"Rahul\" and city \"Sirsa\""
                )));
        }
        let mut record = Value::Object(vec![]);
        for (path, value) in self.assignments()? {
            record.set_path(&path, value)?;
        }
        Ok(Statement::Add {
            collection,
            records: vec![record],
        })
    }

    fn assignments(&mut self) -> Result<Vec<(Path, Value)>> {
        let mut out: Vec<(Path, Value)> = vec![];
        loop {
            let at = self.i;
            let path = self.path()?;
            if out.iter().any(|(p, _)| *p == path) {
                self.i = at;
                return Err(self.fail(format!("'{}' is given twice", path.join("."))));
            }
            // `name "Rahul"` needs no joining word.
            let _ = self.eat_sym("=") || self.eat_sym(":") || self.eat(&["to", "is", "as"]);
            out.push((path, self.value(0)?));
            if self.eat_sym(",") {
                self.eat(&["and"]);
            } else if !self.eat(&["and"]) {
                return Ok(out);
            }
            self.eat(&["set"]);
        }
    }

    fn update(&mut self) -> Result<Statement> {
        self.eat(&["the"]);
        let all = self.eat(&["all", "every"]);
        let collection = self.collection()?;
        let mut filter = self.filter()?;
        if !self.eat(&["set"]) {
            return Err(self
                .fail(format!("Expected 'set' but found {}", self.found()))
                .hint(format!(
                    "For example: update {collection} where id is \"123\" set status to \"active\""
                )));
        }
        let set = self.assignments()?;
        if filter.is_none() {
            filter = self.filter()?;
        }
        if filter.is_none() && !all {
            return Err(fail(
                0,
                0,
                format!("This would change every record in {collection}"),
            )
            .hint(format!(
                "Add a 'where', or write 'update all {collection} set ...' if you mean it"
            )));
        }
        Ok(Statement::Update {
            collection,
            filter,
            set,
            unset: vec![],
        })
    }

    fn delete(&mut self) -> Result<Statement> {
        self.eat(&["the"]);
        let all = self.eat(&["all", "every"]);
        let collection = self.collection()?;
        let filter = self.filter()?;
        if filter.is_none() && !all && *self.peek() == Tok::End {
            return Err(fail(
                0,
                0,
                format!("This would delete every record in {collection}"),
            )
            .hint(format!(
                "Add a 'where', or write 'delete all {collection}' if you mean it"
            )));
        }
        Ok(Statement::Delete { collection, filter })
    }

    fn filter(&mut self) -> Result<Option<Expr>> {
        if self.eat(&["where"]) {
            self.or(0).map(Some)
        } else {
            Ok(None)
        }
    }

    fn or(&mut self, depth: usize) -> Result<Expr> {
        if depth > MAX_DEPTH {
            return Err(self.fail("The conditions are nested too deeply"));
        }
        let mut parts = vec![self.and(depth)?];
        while self.eat(&["or"]) {
            parts.push(self.and(depth)?);
        }
        Ok(if parts.len() == 1 {
            parts.pop().unwrap()
        } else {
            Expr::Or(parts)
        })
    }

    fn and(&mut self, depth: usize) -> Result<Expr> {
        let mut parts = vec![self.condition(depth)?];
        while self.eat(&["and"]) {
            parts.push(self.condition(depth)?);
        }
        Ok(if parts.len() == 1 {
            parts.pop().unwrap()
        } else {
            Expr::And(parts)
        })
    }

    fn condition(&mut self, depth: usize) -> Result<Expr> {
        if self.eat(&["not"]) {
            if depth > MAX_DEPTH {
                return Err(self.fail("The conditions are nested too deeply"));
            }
            return Ok(Expr::Not(Box::new(self.condition(depth + 1)?)));
        }
        if self.eat_sym("(") {
            let e = self.or(depth + 1)?;
            if !self.eat_sym(")") {
                return Err(self.fail(format!("Expected ')' but found {}", self.found())));
            }
            return Ok(e);
        }
        let path = self.path()?;
        self.comparison(path)
    }

    fn comparison(&mut self, path: Path) -> Result<Expr> {
        use CompareOp::*;
        for (sym, op) in [
            ("=", Is),
            ("==", Is),
            ("!=", IsNot),
            ("<>", IsNot),
            (">=", AtLeast),
            ("<=", AtMost),
            (">", Greater),
            ("<", Less),
        ] {
            if self.eat_sym(sym) {
                return Ok(Expr::Compare {
                    path,
                    op,
                    value: self.value(0)?,
                });
            }
        }
        if self.eat(&["exists"]) {
            return Ok(Expr::Compare {
                path,
                op: IsNot,
                value: Value::Null,
            });
        }
        let not = self.eat_all(&["does", "not"]) || self.eat(&["doesnt"]);
        for (words, op) in [
            (
                &["contains", "contain", "includes", "include"][..],
                Contains,
            ),
            (&["starts", "start", "begins", "begin"], StartsWith),
            (&["ends", "end"], EndsWith),
            (&["equals", "equal"], Is),
        ] {
            if self.eat(words) {
                self.eat(&["with", "to"]);
                let e = Expr::Compare {
                    path,
                    op,
                    value: self.value(0)?,
                };
                return Ok(if not { Expr::Not(Box::new(e)) } else { e });
            }
        }
        if not {
            if self.eat(&["exist"]) {
                return Ok(Expr::Compare {
                    path,
                    op: Is,
                    value: Value::Null,
                });
            }
            return Err(self.fail(format!(
                "Expected contain, start with, end with or equal but found {}",
                self.found()
            )));
        }

        let had_is = self.eat(&["is", "are", "was"]);
        let not = had_is && self.eat(&["not"]);
        let wrap = |e: Expr| if not { Expr::Not(Box::new(e)) } else { e };
        let cmp = |path: &Path, op, value| Expr::Compare {
            path: path.clone(),
            op,
            value,
        };

        for (words, strict, loose) in [
            (
                &["greater", "more", "bigger", "higher", "larger"][..],
                Greater,
                AtLeast,
            ),
            (&["less", "fewer", "smaller", "lower"], Less, AtMost),
        ] {
            if self.eat(words) {
                if !self.eat(&["than"]) {
                    return Err(self.fail(format!("Expected 'than' but found {}", self.found())));
                }
                let op = if self.eat_all(&["or", "equal", "to"]) {
                    loose
                } else {
                    strict
                };
                return Ok(wrap(cmp(&path, op, self.value(0)?)));
            }
        }
        for (words, op) in [
            (&["at", "least"][..], AtLeast),
            (&["at", "most"], AtMost),
            (&["above"], Greater),
            (&["over"], Greater),
            (&["after"], Greater),
            (&["below"], Less),
            (&["under"], Less),
            (&["before"], Less),
        ] {
            if self.eat_all(words) {
                return Ok(wrap(cmp(&path, op, self.value(0)?)));
            }
        }
        if self.eat(&["between"]) {
            let low = self.value(0)?;
            if !self.eat(&["and"]) {
                return Err(self
                    .fail(format!("Expected 'and' but found {}", self.found()))
                    .hint("For example: age is between 18 and 30"));
            }
            let high = self.value(0)?;
            return Ok(wrap(Expr::And(vec![
                cmp(&path, AtLeast, low),
                cmp(&path, AtMost, high),
            ])));
        }
        if self.eat_all(&["one", "of"]) || self.eat(&["in"]) {
            return Ok(wrap(cmp(&path, OneOf, self.options()?)));
        }
        if !had_is {
            let e = self.fail(format!(
                "Expected a comparison after '{}' but found {}",
                path.join("."),
                self.found()
            ));
            return Err(match self.peek() {
                Tok::Word(w) if w.eq_ignore_ascii_case("like") => {
                    e.hint("Use contains, starts with or ends with")
                }
                Tok::Word(w) => match closest(
                    w,
                    [
                        "contains", "starts", "ends", "equals", "between", "greater", "above",
                        "below",
                    ]
                    .into_iter(),
                ) {
                    Some(c) => e.hint(format!("Did you mean '{c}'?")),
                    None => {
                        e.hint("For example: is \"Sirsa\", is greater than 18, contains \"ra\"")
                    }
                },
                _ => e.hint("For example: is \"Sirsa\", is greater than 18, contains \"ra\""),
            });
        }
        let op = if not { IsNot } else { Is };
        if self.eat(&["empty", "missing"]) {
            return Ok(cmp(&path, op, Value::Null));
        }
        self.eat_all(&["equal", "to"]);
        Ok(cmp(&path, op, self.value(0)?))
    }

    /// `[a, b]`, `(a, b)`, `a, b` or a placeholder holding a list.
    fn options(&mut self) -> Result<Value> {
        let at = self.i;
        let close = self.eat_sym("(");
        if !close && matches!(self.peek(), Tok::Sym("[") | Tok::Param(_)) {
            let v = self.value(0)?;
            if !matches!(v, Value::Array(_)) {
                self.i = at;
                return Err(self
                    .fail("Expected a list of values")
                    .hint("For example: city is one of (\"Sirsa\", \"Hisar\")"));
            }
            return Ok(v);
        }
        let mut items = vec![self.value(0)?];
        while self.eat_sym(",") {
            items.push(self.value(0)?);
        }
        if close && !self.eat_sym(")") {
            return Err(self.fail(format!("Expected ')' but found {}", self.found())));
        }
        Ok(Value::Array(items))
    }

    fn path(&mut self) -> Result<Path> {
        let mut out = vec![];
        loop {
            match self.peek().clone() {
                Tok::Word(w) | Tok::Name(w) => out.push(w),
                Tok::Text(s) => {
                    return Err(self
                        .fail(format!("Expected a field name but found \"{s}\""))
                        .hint(format!("Write field names without quotes: {s}")));
                }
                _ => {
                    return Err(
                        self.fail(format!("Expected a field name but found {}", self.found()))
                    );
                }
            }
            self.next();
            if out.len() > MAX_DEPTH {
                return Err(self.fail("This field path is too deep"));
            }
            if !self.eat_sym(".") {
                return Ok(out);
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value> {
        if depth > MAX_DEPTH {
            return Err(self.fail("This value is nested too deeply"));
        }
        let at = self.i;
        let v = match self.next() {
            Tok::Text(s) => Value::String(s),
            Tok::Number(n) => Value::Number(n),
            Tok::Param(name) => match self.params.get(&name) {
                Some(v) => {
                    self.used.insert(name);
                    v.clone()
                }
                None => {
                    self.i = at;
                    return Err(self.fail(format!("No value was given for :{name}")));
                }
            },
            Tok::Sym("[") => {
                let mut items = vec![];
                while !self.eat_sym("]") {
                    if !items.is_empty() && !self.eat_sym(",") {
                        return Err(
                            self.fail(format!("Expected ',' or ']' but found {}", self.found()))
                        );
                    }
                    items.push(self.value(depth + 1)?);
                }
                Value::Array(items)
            }
            Tok::Sym("{") => {
                let mut o = Value::Object(vec![]);
                let mut first = true;
                while !self.eat_sym("}") {
                    if !first && !self.eat_sym(",") {
                        return Err(
                            self.fail(format!("Expected ',' or '}}' but found {}", self.found()))
                        );
                    }
                    first = false;
                    let key = match self.next() {
                        Tok::Word(k) | Tok::Name(k) | Tok::Text(k) => k,
                        _ => {
                            self.i -= 1;
                            return Err(self.fail(format!(
                                "Expected a field name but found {}",
                                self.found()
                            )));
                        }
                    };
                    crate::value::check_field_name(&key)?;
                    // `active:true` reads as a placeholder token, so accept it as a colon and a word.
                    if let Tok::Param(w) = self.peek().clone() {
                        self.t[self.i].tok = Tok::Word(w);
                    } else if !self.eat_sym(":") {
                        return Err(self.fail(format!("Expected ':' but found {}", self.found())));
                    }
                    o.set(&key, self.value(depth + 1)?);
                }
                o
            }
            Tok::Word(w) => match w.to_lowercase().as_str() {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                "null" | "nothing" => Value::Null,
                "date" if matches!(self.peek(), Tok::Text(_)) => {
                    let Tok::Text(s) = self.peek().clone() else {
                        unreachable!()
                    };
                    let d = parse_date(&s).ok_or_else(|| {
                        let mut e = self.fail("");
                        let b = bad_date(&s);
                        e.message = b.message;
                        e.hint = b.hint;
                        e
                    })?;
                    self.next();
                    Value::Date(d)
                }
                _ => {
                    self.i = at;
                    return Err(self
                        .fail(format!("Expected a value but found '{w}'"))
                        .hint(format!("Put text in quotes: \"{w}\"")));
                }
            },
            _ => {
                self.i = at;
                return Err(self
                    .fail(format!("Expected a value but found {}", self.found()))
                    .hint("Values look like \"text\", 42, true, null or date \"2026-01-31\""));
            }
        };
        Ok(v)
    }
}
