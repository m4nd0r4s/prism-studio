//! [`Value`]: a component's value as plain data, and the parser and printer of its RON form.
//!
//! This is the shape of what Bevy's reflection-based RON writes for a component (a struct as
//! `(a: 1, b: 2)`, a tuple as `(1, 2)`, an enum variant as `Name` or `Name(..)`, `Some(x)`, `None`,
//! lists, maps), as a tree the SDM can hold, compare and show without a type registry. Spans are not
//! kept: the document (the text) is the truth, a value is read from it and written back as a
//! snippet that the lossless document splices in.

use std::fmt::Write as _;

/// A value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `()`: the empty struct, the unit type, or "everything default".
    Unit,
    /// `true`, `false`.
    Bool(bool),
    /// A whole number.
    Int(i64),
    /// A number with a point or an exponent.
    Float(f64),
    /// A string.
    Str(String),
    /// A character.
    Char(char),
    /// `None`, `Some(x)`.
    Option(Option<Box<Value>>),
    /// `[a, b]`.
    List(Vec<Value>),
    /// `(a, b)`, or a tuple variant or tuple struct `Name(a, b)`.
    Tuple(Option<String>, Vec<Value>),
    /// `(a: 1, b: 2)`, or a struct variant or named struct `Name(a: 1)`.
    Struct(Option<String>, Vec<(String, Value)>),
    /// `{k: v}`.
    Map(Vec<(Value, Value)>),
    /// A bare name: a unit enum variant (`Hidden`, `Level`).
    Ident(String),
}

/// A parse error with its place in the text.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{line}:{col}: {message}")]
pub struct ParseError {
    /// What is wrong.
    pub message: String,
    /// 1-based line.
    pub line: usize,
    /// 1-based column.
    pub col: usize,
}

impl Value {
    /// A string.
    pub fn str(s: impl Into<String>) -> Value {
        Value::Str(s.into())
    }

    /// The field `name` of a struct value.
    pub fn field(&self, name: &str) -> Option<&Value> {
        match self {
            Value::Struct(_, f) => f.iter().find(|(k, _)| k == name).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The text of a string value.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    /// A number as `f64` (whole or not).
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }

    /// A bool.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// The items of a list or tuple.
    pub fn items(&self) -> Option<&[Value]> {
        match self {
            Value::List(v) | Value::Tuple(_, v) => Some(v),
            _ => None,
        }
    }

    /// The value at a field path (`["a", "b", "0"]`: struct fields, tuple and list positions, map
    /// string keys).
    pub fn at<S: AsRef<str>>(&self, path: &[S]) -> Option<&Value> {
        let Some((first, rest)) = path.split_first() else {
            return Some(self);
        };
        let key = first.as_ref();
        let next = match self {
            Value::Struct(_, f) => f.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            Value::Tuple(_, v) | Value::List(v) => key.parse::<usize>().ok().and_then(|i| v.get(i)),
            Value::Map(m) => m
                .iter()
                .find(|(k, _)| k.as_str() == Some(key))
                .map(|(_, v)| v),
            Value::Option(Some(v)) => return v.at(path),
            _ => None,
        }?;
        next.at(rest)
    }

    /// Reads one value from `text` (trailing text other than whitespace and comments is an error).
    pub fn parse(text: &str) -> Result<Value, ParseError> {
        let mut p = Parser {
            s: text.as_bytes(),
            src: text,
            i: 0,
        };
        // `#![enable(..)]` is a header, not a value.
        p.skip_ws();
        if p.s[p.i..].starts_with(b"#![") {
            while p.i < p.s.len() && p.s[p.i] != b'\n' {
                p.i += 1;
            }
        }
        let v = p.value(0)?;
        p.skip_ws();
        if p.i < p.s.len() {
            return Err(p.err("unexpected text after the value"));
        }
        Ok(v)
    }

    /// The value as RON on **one line**, the way the Studio writes a value into a file.
    pub fn to_ron(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    /// The value as RON, broken over lines when it is longer than `width`, nested `indent` deep.
    pub fn to_ron_pretty(&self, indent: usize, width: usize) -> String {
        let flat = self.to_ron();
        if flat.len() + indent <= width || !self.has_children() {
            return flat;
        }
        let pad = " ".repeat(indent + 4);
        let close = " ".repeat(indent);
        let mut out = String::new();
        let (open, closer): (String, &str) = match self {
            Value::Struct(name, _) | Value::Tuple(name, _) => {
                (format!("{}(", name.as_deref().unwrap_or("")), ")")
            }
            Value::List(_) => ("[".into(), "]"),
            Value::Map(_) => ("{".into(), "}"),
            Value::Option(Some(_)) => ("Some(".into(), ")"),
            _ => return flat,
        };
        out.push_str(&open);
        out.push('\n');
        match self {
            Value::Struct(_, f) => {
                for (k, v) in f {
                    let _ = writeln!(out, "{pad}{k}: {},", v.to_ron_pretty(indent + 4, width));
                }
            }
            Value::Tuple(_, v) | Value::List(v) => {
                for x in v {
                    let _ = writeln!(out, "{pad}{},", x.to_ron_pretty(indent + 4, width));
                }
            }
            Value::Map(m) => {
                for (k, v) in m {
                    let _ = writeln!(
                        out,
                        "{pad}{}: {},",
                        k.to_ron(),
                        v.to_ron_pretty(indent + 4, width)
                    );
                }
            }
            Value::Option(Some(v)) => {
                let _ = writeln!(out, "{pad}{},", v.to_ron_pretty(indent + 4, width));
            }
            _ => {}
        }
        out.push_str(&close);
        out.push_str(closer);
        out
    }

    fn has_children(&self) -> bool {
        match self {
            Value::Struct(_, f) => !f.is_empty(),
            Value::Tuple(_, v) | Value::List(v) => !v.is_empty(),
            Value::Map(m) => !m.is_empty(),
            Value::Option(Some(_)) => true,
            _ => false,
        }
    }

    fn write(&self, out: &mut String) {
        match self {
            Value::Unit => out.push_str("()"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Int(i) => {
                let _ = write!(out, "{i}");
            }
            Value::Float(f) => out.push_str(&prism_doc::float(*f)),
            Value::Str(s) => out.push_str(&quote(s)),
            Value::Char(c) => {
                let _ = write!(out, "{c:?}");
            }
            Value::Option(None) => out.push_str("None"),
            Value::Option(Some(v)) => {
                out.push_str("Some(");
                v.write(out);
                out.push(')');
            }
            Value::List(v) => {
                out.push('[');
                join(out, v.iter(), |o, x| x.write(o));
                out.push(']');
            }
            Value::Tuple(name, v) => {
                out.push_str(name.as_deref().unwrap_or(""));
                out.push('(');
                join(out, v.iter(), |o, x| x.write(o));
                out.push(')');
            }
            Value::Struct(name, f) => {
                out.push_str(name.as_deref().unwrap_or(""));
                out.push('(');
                join(out, f.iter(), |o, (k, v)| {
                    o.push_str(k);
                    o.push_str(": ");
                    v.write(o);
                });
                out.push(')');
            }
            Value::Map(m) => {
                out.push('{');
                join(out, m.iter(), |o, (k, v)| {
                    k.write(o);
                    o.push_str(": ");
                    v.write(o);
                });
                out.push('}');
            }
            Value::Ident(s) => out.push_str(s),
        }
    }
}

fn join<T>(out: &mut String, items: impl Iterator<Item = T>, mut f: impl FnMut(&mut String, T)) {
    for (i, x) in items.enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        f(out, x);
    }
}

/// A string as a RON literal.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

struct Parser<'a> {
    s: &'a [u8],
    src: &'a str,
    i: usize,
}

const MAX_DEPTH: usize = 64;

impl Parser<'_> {
    fn err(&self, message: impl Into<String>) -> ParseError {
        let before = &self.src[..self.i.min(self.src.len())];
        let line = before.matches('\n').count() + 1;
        let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
        ParseError {
            message: message.into(),
            line,
            col,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn skip_ws(&mut self) {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\r' | b'\n') => self.i += 1,
                Some(b'/') if self.s.get(self.i + 1) == Some(&b'/') => {
                    while self.peek().is_some_and(|c| c != b'\n') {
                        self.i += 1;
                    }
                }
                Some(b'/') if self.s.get(self.i + 1) == Some(&b'*') => {
                    let mut depth = 0;
                    while self.i < self.s.len() {
                        if self.s[self.i..].starts_with(b"/*") {
                            depth += 1;
                            self.i += 2;
                        } else if self.s[self.i..].starts_with(b"*/") {
                            depth -= 1;
                            self.i += 2;
                            if depth == 0 {
                                break;
                            }
                        } else {
                            self.i += 1;
                        }
                    }
                }
                _ => return,
            }
        }
    }

    fn expect(&mut self, c: u8) -> Result<(), ParseError> {
        self.skip_ws();
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(self.err(format!("expected `{}`", c as char)))
        }
    }

    /// An identifier, possibly a type path (`bevy::Foo`).
    fn ident(&mut self) -> Option<String> {
        let start = self.i;
        let first = self.src[self.i..].chars().next()?;
        if !(first.is_alphabetic() || first == '_') {
            return None;
        }
        let rest = &self.src[self.i..];
        let mut end = rest.len();
        let bytes = rest.as_bytes();
        for (off, c) in rest.char_indices() {
            let path_colon = c == ':'
                && (bytes.get(off + 1) == Some(&b':') || (off > 0 && bytes[off - 1] == b':'));
            if !(c.is_alphanumeric() || c == '_' || path_colon) {
                end = off;
                break;
            }
        }
        self.i = start + end;
        Some(self.src[start..self.i].to_string())
    }

    fn value(&mut self, depth: usize) -> Result<Value, ParseError> {
        if depth > MAX_DEPTH {
            return Err(self.err("too deeply nested"));
        }
        self.skip_ws();
        let Some(c) = self.peek() else {
            return Err(self.err("a value is missing"));
        };
        match c {
            b'"' => self.string().map(Value::Str),
            b'r' if matches!(self.s.get(self.i + 1), Some(b'"' | b'#')) => self.raw_string(),
            b'\'' => self.char_lit(),
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_ws();
                    if self.peek() == Some(b']') {
                        self.i += 1;
                        return Ok(Value::List(items));
                    }
                    items.push(self.value(depth + 1)?);
                    self.skip_ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {}
                        _ => return Err(self.err("expected `,` or `]`")),
                    }
                }
            }
            b'{' => {
                self.i += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_ws();
                    if self.peek() == Some(b'}') {
                        self.i += 1;
                        return Ok(Value::Map(items));
                    }
                    let k = self.value(depth + 1)?;
                    self.expect(b':')?;
                    let v = self.value(depth + 1)?;
                    items.push((k, v));
                    self.skip_ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {}
                        _ => return Err(self.err("expected `,` or `}`")),
                    }
                }
            }
            b'(' => self.group(None, depth),
            b'-' | b'+' | b'.' | b'0'..=b'9' => self.number(),
            _ => {
                let Some(name) = self.ident() else {
                    return Err(self.err("not a value"));
                };
                match name.as_str() {
                    "true" => return Ok(Value::Bool(true)),
                    "false" => return Ok(Value::Bool(false)),
                    "None" => return Ok(Value::Option(None)),
                    "inf" => return Ok(Value::Float(f64::INFINITY)),
                    "NaN" => return Ok(Value::Float(f64::NAN)),
                    _ => {}
                }
                self.skip_ws();
                if self.peek() == Some(b'(') {
                    if name == "Some" {
                        self.i += 1;
                        let v = self.value(depth + 1)?;
                        self.skip_ws();
                        if self.peek() == Some(b',') {
                            self.i += 1;
                        }
                        self.expect(b')')?;
                        return Ok(Value::Option(Some(Box::new(v))));
                    }
                    self.group(Some(name), depth)
                } else {
                    Ok(Value::Ident(name))
                }
            }
        }
    }

    /// `(...)`: unit, a struct (`a: 1`) or a tuple (`1, 2`), with an optional name before.
    fn group(&mut self, name: Option<String>, depth: usize) -> Result<Value, ParseError> {
        self.expect(b'(')?;
        self.skip_ws();
        if self.peek() == Some(b')') {
            self.i += 1;
            return Ok(match name {
                None => Value::Unit,
                Some(n) => Value::Tuple(Some(n), Vec::new()),
            });
        }
        // A struct starts with `ident:` (and not `ident::`).
        let save = self.i;
        let is_struct = self.ident().is_some_and(|_| {
            self.skip_ws();
            self.peek() == Some(b':')
        });
        self.i = save;
        if is_struct {
            let mut fields = Vec::new();
            loop {
                self.skip_ws();
                if self.peek() == Some(b')') {
                    self.i += 1;
                    return Ok(Value::Struct(name, fields));
                }
                let Some(key) = self.ident() else {
                    return Err(self.err("expected a field name"));
                };
                self.expect(b':')?;
                let v = self.value(depth + 1)?;
                fields.push((key, v));
                self.skip_ws();
                match self.peek() {
                    Some(b',') => self.i += 1,
                    Some(b')') => {}
                    _ => return Err(self.err("expected `,` or `)`")),
                }
            }
        }
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(b')') {
                self.i += 1;
                return Ok(Value::Tuple(name, items));
            }
            items.push(self.value(depth + 1)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b')') => {}
                _ => return Err(self.err("expected `,` or `)`")),
            }
        }
    }

    fn number(&mut self) -> Result<Value, ParseError> {
        let start = self.i;
        if matches!(self.peek(), Some(b'-' | b'+')) {
            self.i += 1;
        }
        if self.s[self.i..].starts_with(b"inf") {
            self.i += 3;
            return Ok(Value::Float(if self.s[start] == b'-' {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            }));
        }
        if self.s[self.i..].starts_with(b"NaN") {
            self.i += 3;
            return Ok(Value::Float(f64::NAN));
        }
        let mut float = false;
        while let Some(c) = self.peek() {
            match c {
                b'0'..=b'9' | b'_' => self.i += 1,
                b'.' => {
                    float = true;
                    self.i += 1;
                }
                b'e' | b'E' => {
                    float = true;
                    self.i += 1;
                    if matches!(self.peek(), Some(b'-' | b'+')) {
                        self.i += 1;
                    }
                }
                _ => break,
            }
        }
        let text: String = self.src[start..self.i]
            .chars()
            .filter(|c| *c != '_')
            .collect();
        if float {
            text.parse::<f64>()
                .map(Value::Float)
                .map_err(|_| self.err(format!("`{text}` is not a number")))
        } else {
            text.parse::<i64>()
                .map(Value::Int)
                .or_else(|_| text.parse::<f64>().map(Value::Float))
                .map_err(|_| self.err(format!("`{text}` is not a number")))
        }
    }

    fn string(&mut self) -> Result<String, ParseError> {
        self.i += 1; // the opening quote
        let mut out = String::new();
        loop {
            let Some(c) = self.src[self.i..].chars().next() else {
                return Err(self.err("a string is not closed"));
            };
            self.i += c.len_utf8();
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let Some(e) = self.src[self.i..].chars().next() else {
                        return Err(self.err("a string is not closed"));
                    };
                    self.i += e.len_utf8();
                    match e {
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        '0' => out.push('\0'),
                        '\\' => out.push('\\'),
                        '"' => out.push('"'),
                        '\'' => out.push('\''),
                        'u' => {
                            let end = self.src[self.i..]
                                .find('}')
                                .ok_or_else(|| self.err("a \\u{..} escape is not closed"))?;
                            let hex = self.src[self.i..self.i + end].trim_start_matches('{');
                            let ch = u32::from_str_radix(hex, 16)
                                .ok()
                                .and_then(char::from_u32)
                                .ok_or_else(|| self.err("not a character"))?;
                            out.push(ch);
                            self.i += end + 1;
                        }
                        _ => return Err(self.err(format!("unknown escape `\\{e}`"))),
                    }
                }
                c => out.push(c),
            }
        }
    }

    fn raw_string(&mut self) -> Result<Value, ParseError> {
        self.i += 1; // r
        let mut hashes = 0;
        while self.peek() == Some(b'#') {
            hashes += 1;
            self.i += 1;
        }
        if self.peek() != Some(b'"') {
            return Err(self.err("a raw string needs a quote"));
        }
        self.i += 1;
        let close = format!("\"{}", "#".repeat(hashes));
        let end = self.src[self.i..]
            .find(&close)
            .ok_or_else(|| self.err("a raw string is not closed"))?;
        let s = self.src[self.i..self.i + end].to_string();
        self.i += end + close.len();
        Ok(Value::Str(s))
    }

    fn char_lit(&mut self) -> Result<Value, ParseError> {
        self.i += 1;
        let Some(c) = self.src[self.i..].chars().next() else {
            return Err(self.err("a character is missing"));
        };
        let c = if c == '\\' {
            self.i += 1;
            let e = self.src[self.i..].chars().next().unwrap_or('\\');
            match e {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                other => other,
            }
        } else {
            c
        };
        self.i += c.len_utf8();
        if self.peek() != Some(b'\'') {
            return Err(self.err("a character is not closed"));
        }
        self.i += 1;
        Ok(Value::Char(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Value {
        Value::parse(s).unwrap()
    }

    #[test]
    fn every_shape_parses() {
        assert_eq!(p("()"), Value::Unit);
        assert_eq!(p("true"), Value::Bool(true));
        assert_eq!(p("-3"), Value::Int(-3));
        assert_eq!(p("1_000"), Value::Int(1000));
        assert_eq!(p("0.5"), Value::Float(0.5));
        assert_eq!(p("1e3"), Value::Float(1000.0));
        assert_eq!(p("\"a\\\"b\""), Value::str("a\"b"));
        assert_eq!(p("None"), Value::Option(None));
        assert_eq!(p("Some(2)"), Value::Option(Some(Box::new(Value::Int(2)))));
        assert_eq!(p("Hidden"), Value::Ident("Hidden".into()));
        assert_eq!(
            p("(1.0, 2.0)"),
            Value::Tuple(None, vec![Value::Float(1.0), Value::Float(2.0)])
        );
        assert_eq!(
            p("Euler(0.1, 0.2, 0.3)"),
            Value::Tuple(
                Some("Euler".into()),
                vec![Value::Float(0.1), Value::Float(0.2), Value::Float(0.3)]
            )
        );
        assert_eq!(
            p("( a: 1, b: \"x\", )"),
            Value::Struct(
                None,
                vec![("a".into(), Value::Int(1)), ("b".into(), Value::str("x"))]
            )
        );
        assert_eq!(
            p("{ \"k\": 1 }"),
            Value::Map(vec![(Value::str("k"), Value::Int(1))])
        );
        assert_eq!(
            p("[1, 2,]"),
            Value::List(vec![Value::Int(1), Value::Int(2)])
        );
        assert_eq!(
            p("Rgba(red: 1.0)"),
            Value::Struct(Some("Rgba".into()), vec![("red".into(), Value::Float(1.0))])
        );
    }

    #[test]
    fn comments_are_skipped_everywhere() {
        let v = p("// top\n( /* c */ a: 1, // t\n  b: /* x */ 2 )");
        assert_eq!(v.field("a"), Some(&Value::Int(1)));
        assert_eq!(v.field("b"), Some(&Value::Int(2)));
    }

    #[test]
    fn print_then_parse_is_the_identity() {
        let v = Value::Struct(
            None,
            vec![
                (
                    "translation".into(),
                    Value::Tuple(
                        None,
                        vec![Value::Float(4.0), Value::Float(0.0), Value::Float(-2.0)],
                    ),
                ),
                ("name".into(), Value::str("a \"quote\"\nline")),
                (
                    "opt".into(),
                    Value::Option(Some(Box::new(Value::Ident("Hidden".into())))),
                ),
                (
                    "map".into(),
                    Value::Map(vec![(Value::str("k"), Value::List(vec![Value::Int(1)]))]),
                ),
                ("empty".into(), Value::Unit),
            ],
        );
        assert_eq!(Value::parse(&v.to_ron()).unwrap(), v);
        assert_eq!(Value::parse(&v.to_ron_pretty(8, 20)).unwrap(), v);
        assert_eq!(Value::Float(2.0).to_ron(), "2.0");
    }

    #[test]
    fn pretty_breaks_only_what_is_long() {
        let v = Value::Struct(None, vec![("a".into(), Value::Int(1))]);
        assert_eq!(v.to_ron_pretty(0, 80), "(a: 1)");
        let long = Value::Struct(
            None,
            (0..6)
                .map(|i| (format!("field_number_{i}"), Value::Float(i as f64)))
                .collect(),
        );
        let text = long.to_ron_pretty(4, 40);
        assert!(text.contains('\n'));
        assert!(text.ends_with("    )"));
    }

    #[test]
    fn errors_say_where() {
        let e = Value::parse("(\n  a: 1,\n  b: ,\n)").unwrap_err();
        assert_eq!((e.line, e.col), (3, 6), "{e}");
        assert!(Value::parse("(1, 2").is_err());
        assert!(Value::parse("1 2").is_err());
        assert!(Value::parse("\"open").is_err());
    }

    #[test]
    fn paths_walk_into_values() {
        let v = p("( a: ( b: (1.0, 2.0) ), m: { \"k\": 3 } )");
        assert_eq!(v.at(&["a", "b", "1"]), Some(&Value::Float(2.0)));
        assert_eq!(v.at(&["m", "k"]), Some(&Value::Int(3)));
        assert_eq!(v.at(&["a", "zzz"]), None);
    }

    #[test]
    fn deep_nesting_is_refused_not_a_stack_overflow() {
        let text = "(".repeat(500) + &")".repeat(500);
        assert!(Value::parse(&text).is_err());
    }
}
