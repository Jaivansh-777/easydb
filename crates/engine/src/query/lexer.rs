use crate::error::{Error, ErrorCode, Result};

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    /// A bare word. May be a keyword, a collection or a field.
    Word(String),
    /// A name in backticks, never a keyword.
    Name(String),
    Text(String),
    Number(f64),
    Param(String),
    Sym(&'static str),
    End,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub tok: Tok,
    /// Character offset and length, for error messages.
    pub at: usize,
    pub len: usize,
}

pub fn fail(at: usize, len: usize, message: impl Into<String>) -> Error {
    let mut e = Error::new(ErrorCode::Query, message);
    e.span = Some((at, len));
    e
}

const SYMBOLS: [&str; 17] = [
    "!=", "<>", ">=", "<=", "==", "=", ">", "<", "(", ")", "[", "]", "{", "}", ",", ":", ".",
];

pub fn lex(src: &str) -> Result<Vec<Token>> {
    let c: Vec<char> = src.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
    while i < c.len() {
        let start = i;
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        let tok = match ch {
            // Curly quotes appear when text is pasted from documents and phones.
            '"' | '\'' | '`' | '\u{201c}' | '\u{201d}' | '\u{2018}' | '\u{2019}' => {
                let closes = |x: char| match ch {
                    '\u{201c}' | '\u{201d}' => matches!(x, '\u{201c}' | '\u{201d}'),
                    '\u{2018}' | '\u{2019}' => matches!(x, '\u{2018}' | '\u{2019}'),
                    _ => x == ch,
                };
                let mut s = String::new();
                i += 1;
                loop {
                    match c.get(i) {
                        None => {
                            return Err(fail(
                                start,
                                c.len() - start,
                                "This text has no closing quote",
                            )
                            .hint("Add a matching quote at the end of the text"));
                        }
                        Some(&x) if closes(x) => break,
                        Some('\\') => {
                            i += 1;
                            match c.get(i) {
                                Some('n') => s.push('\n'),
                                Some('t') => s.push('\t'),
                                Some(&x) if x == '\\' || x == '"' || x == '\'' || x == '`' => {
                                    s.push(x)
                                }
                                _ => {
                                    return Err(fail(i - 1, 2, "Unknown escape in text")
                                        .hint("Use \\\\ for a backslash, or \\\" \\' \\n \\t"));
                                }
                            }
                        }
                        Some(&x) => s.push(x),
                    }
                    i += 1;
                }
                i += 1;
                if ch == '`' {
                    Tok::Name(s)
                } else {
                    Tok::Text(s)
                }
            }
            ':' if c.get(i + 1).is_some_and(|x| x.is_alphabetic() || *x == '_') => {
                i += 1;
                while i < c.len() && is_word(c[i]) {
                    i += 1;
                }
                Tok::Param(c[start + 1..i].iter().collect())
            }
            _ if ch.is_ascii_digit()
                || (ch == '-' && c.get(i + 1).is_some_and(char::is_ascii_digit)) =>
            {
                i += 1;
                while i < c.len()
                    && (is_word(c[i])
                        || (c[i] == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit))
                        || (matches!(c[i], '+' | '-') && matches!(c[i - 1], 'e' | 'E')))
                {
                    i += 1;
                }
                let s: String = c[start..i].iter().collect();
                let n = s
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| {
                        fail(start, i - start, format!("'{s}' is not a number"))
                            .hint(format!("If it is text, put it in quotes: \"{s}\""))
                    })?;
                Tok::Number(crate::value::checked_number(n).map_err(|mut e| {
                    e.code = ErrorCode::Query;
                    e.span = Some((start, i - start));
                    e
                })?)
            }
            _ if is_word(ch) => {
                // A hyphen inside a word belongs to it, so `blog-posts` is one name.
                while i < c.len()
                    && (is_word(c[i]) || (c[i] == '-' && c.get(i + 1).is_some_and(|x| is_word(*x))))
                {
                    i += 1;
                }
                Tok::Word(c[start..i].iter().collect())
            }
            _ => {
                let rest: String = c[i..c.len().min(i + 2)].iter().collect();
                let sym = SYMBOLS
                    .into_iter()
                    .find(|s| rest.starts_with(s))
                    .ok_or_else(|| {
                        let e = fail(start, 1, format!("Unexpected character '{ch}'"));
                        if ch == ';' {
                            e.hint("Write one query at a time, without a semicolon")
                        } else {
                            e
                        }
                    })?;
                i += sym.len();
                Tok::Sym(sym)
            }
        };
        out.push(Token {
            tok,
            at: start,
            len: i - start,
        });
    }
    out.push(Token {
        tok: Tok::End,
        at: c.len(),
        len: 0,
    });
    Ok(out)
}
