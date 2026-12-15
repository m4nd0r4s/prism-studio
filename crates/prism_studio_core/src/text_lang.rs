//! Lexical highlighting of the Studio's text files (I4): RON (every `.ron` of a project), TOML
//! (`Prism.toml`, `Cargo.toml`), JSON (`.prism/schema/*.json`) and Markdown. The tokens speak the
//! vocabulary of [`crate::script::TokenClass`] and are coloured by the one theme table
//! ([`crate::highlight::color`]); every non-whitespace byte is in a token.
//!
//! RON gets the most: names of structs and enums, field keys, strings, numbers, `true`/`false`,
//! `Some`/`None`, comments, the quoted component keys of a scene (`"ship::Ship"`) as types, and
//! asset paths inside strings (`"prefabs/ship.prefab.ron"`) as links that open on Cmd+click
//! ([`link_at`]).

use crate::editor::Lang;
use crate::script::{ScriptToken, TokenClass as C};

/// The tokens of `text` for `lang` (none for a language this module does not know).
pub fn tokens(lang: Lang, text: &str) -> Vec<ScriptToken> {
    match lang {
        Lang::Ron => ron_like(text, false),
        Lang::Json => ron_like(text, true),
        Lang::Toml => toml(text),
        Lang::Markdown => markdown(text),
        _ => Vec::new(),
    }
}

/// Whether the text inside a string looks like a path to a file: no spaces, and a dot then a
/// letters-only extension at the end (`prefabs/ship.prefab.ron`, `ship.png`).
pub fn is_asset_path(s: &str) -> bool {
    if s.len() < 3 || s.contains(char::is_whitespace) || s.contains("::") || s.contains("://") {
        return false;
    }
    let Some((stem, ext)) = s.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && (2..=8).contains(&ext.len())
        && ext.chars().all(|c| c.is_ascii_alphabetic())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c))
}

/// The path of the link token at byte `off`, without its quotes.
pub fn link_at(text: &str, toks: &[ScriptToken], off: usize) -> Option<String> {
    let t = toks
        .iter()
        .find(|t| t.class == C::Link && t.start <= off && off < t.end)?;
    let s = &text[t.start..t.end];
    let s = s.strip_prefix('"').unwrap_or(s);
    let s = s.strip_suffix('"').unwrap_or(s);
    Some(s.to_string())
}

/// Whether a quoted key names a component type: `Camera3d`, `ship::Ship`.
fn is_type_path(s: &str) -> bool {
    let mut parts = s.split("::").peekable();
    while let Some(p) = parts.next() {
        let mut ch = p.chars();
        let Some(first) = ch.next() else { return false };
        if !(first.is_alphabetic() || first == '_') || !ch.all(|c| c.is_alphanumeric() || c == '_')
        {
            return false;
        }
        if parts.peek().is_none() && !first.is_uppercase() {
            return false;
        }
    }
    true
}

struct Out<'a> {
    text: &'a str,
    toks: Vec<ScriptToken>,
}

impl<'a> Out<'a> {
    fn new(text: &'a str) -> Self {
        Out {
            text,
            toks: Vec::new(),
        }
    }
    fn push(&mut self, start: usize, end: usize, class: C) {
        if end > start {
            self.toks.push(ScriptToken { start, end, class });
        }
    }
    /// A quoted string `start..end` (quotes included): the text in `class`, its escapes apart.
    fn string(&mut self, start: usize, end: usize, class: C) {
        let b = self.text.as_bytes();
        let mut from = start;
        let mut i = start;
        while i < end {
            if b[i] == b'\\' && i + 1 < end {
                self.push(from, i, class);
                let mut e = i + 2;
                if matches!(b[i + 1], b'u' | b'x') {
                    if e < end && b[e] == b'{' {
                        while e < end && b[e] != b'}' {
                            e += 1;
                        }
                        e = (e + 1).min(end);
                    } else {
                        while e < end && e < i + 6 && b[e].is_ascii_hexdigit() {
                            e += 1;
                        }
                    }
                }
                // (a char boundary: step to the next one)
                while e < end && !self.text.is_char_boundary(e) {
                    e += 1;
                }
                self.push(i, e, C::StringEscape);
                i = e;
                from = e;
            } else {
                i += 1;
            }
        }
        self.push(from, end, class);
    }
}

fn next_non_ws(b: &[u8], mut i: usize) -> Option<u8> {
    while i < b.len() && (b[i] as char).is_ascii_whitespace() {
        i += 1;
    }
    b.get(i).copied()
}

fn ident_end(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] >= 0x80) {
        i += 1;
    }
    i
}

fn number_end(b: &[u8], start: usize) -> usize {
    let mut i = start;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        i += 1;
    }
    if i + 1 < b.len() && b[i] == b'0' && matches!(b[i + 1], b'x' | b'o' | b'b') {
        i += 2;
        while i < b.len() && (b[i].is_ascii_hexdigit() || b[i] == b'_') {
            i += 1;
        }
        return i;
    }
    while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'_') {
        i += 1;
    }
    if i + 1 < b.len() && b[i] == b'.' && b[i + 1].is_ascii_digit() {
        i += 1;
        while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'_') {
            i += 1;
        }
    } else if i < b.len() && b[i] == b'.' && i + 1 >= b.len() {
        i += 1;
    }
    if i < b.len() && matches!(b[i], b'e' | b'E') {
        let mut j = i + 1;
        if j < b.len() && matches!(b[j], b'+' | b'-') {
            j += 1;
        }
        if j < b.len() && b[j].is_ascii_digit() {
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            i = j;
        }
    }
    // a suffix (`1.0f32`, `5u8`)
    if i < b.len() && (b[i] == b'f' || b[i] == b'u' || b[i] == b'i') {
        let j = ident_end(b, i);
        if b[i + 1..j].iter().all(u8::is_ascii_digit) {
            i = j;
        }
    }
    i
}

/// The end of a block comment `/* ... */` (nested) starting at `i`.
fn block_comment_end(b: &[u8], mut i: usize) -> usize {
    let mut depth = 0;
    while i < b.len() {
        if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            depth += 1;
            i += 2;
        } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    b.len()
}

fn line_end(b: &[u8], i: usize) -> usize {
    b[i..]
        .iter()
        .position(|c| *c == b'\n')
        .map_or(b.len(), |p| i + p)
}

/// A double-quoted string from `i` (the quote) to just after its closing quote.
fn dq_end(b: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b'"' => return j + 1,
            _ => j += 1,
        }
    }
    b.len()
}

/// RON, and JSON (a dialect without names, comments or links).
fn ron_like(text: &str, json: bool) -> Vec<ScriptToken> {
    let b = text.as_bytes();
    let mut o = Out::new(text);
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            let e = line_end(b, i);
            let class = if b.get(i + 2) == Some(&b'/') && b.get(i + 3) != Some(&b'/') {
                C::DocComment
            } else {
                C::Comment
            };
            o.push(i, e, class);
            i = e;
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let e = block_comment_end(b, i);
            o.push(i, e, C::Comment);
            i = e;
        } else if c == b'#' && !json {
            // `#![enable(implicit_some)]`
            let e = line_end(b, i);
            o.push(i, e, C::Decorator);
            i = e;
        } else if c == b'"' {
            let e = dq_end(b, i);
            let inner = &text[i + 1..e.saturating_sub(1).max(i + 1)];
            let key = next_non_ws(b, e) == Some(b':');
            let class = if key {
                if !json && is_type_path(inner) {
                    C::Type
                } else {
                    C::Property
                }
            } else if !json && is_asset_path(inner) {
                C::Link
            } else {
                C::String
            };
            if class == C::Link {
                // a link is one token, so the click finds the whole path
                o.push(i, e, C::Link);
            } else {
                o.string(i, e, class);
            }
            i = e;
        } else if c == b'r' && !json && matches!(b.get(i + 1), Some(b'"') | Some(b'#')) {
            // a raw string r#"..."#
            let mut j = i + 1;
            let mut hashes = 0;
            while b.get(j) == Some(&b'#') {
                hashes += 1;
                j += 1;
            }
            if b.get(j) == Some(&b'"') {
                let close: String = std::iter::once('"')
                    .chain(std::iter::repeat_n('#', hashes))
                    .collect();
                let e = text[j + 1..]
                    .find(&close)
                    .map_or(b.len(), |p| j + 1 + p + close.len());
                o.push(i, e, C::String);
                i = e;
            } else {
                let e = ident_end(b, i);
                o.push(i, e, C::Ident);
                i = e;
            }
        } else if c == b'\'' && !json {
            // a char literal
            let mut j = i + 1;
            if b.get(j) == Some(&b'\\') {
                j += 2;
            } else if let Some(ch) = text[j..].chars().next() {
                j += ch.len_utf8();
            }
            if b.get(j) == Some(&b'\'') {
                o.push(i, j + 1, C::String);
                i = j + 1;
            } else {
                o.push(i, i + 1, C::Punctuation);
                i += 1;
            }
        } else if c.is_ascii_digit()
            || ((c == b'-' || c == b'+') && b.get(i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            let e = number_end(b, i).max(i + 1);
            o.push(i, e, C::Number);
            i = e;
        } else if c.is_ascii_alphabetic() || c == b'_' || c >= 0x80 {
            let e = ident_end(b, i);
            let w = &text[i..e];
            let after = b.get(e).copied();
            let class = match w {
                "true" | "false" => C::Constant,
                "null" if json => C::Constant,
                "inf" | "NaN" if !json => C::Number,
                "Some" | "None" if !json => C::Keyword,
                _ if json => C::Ident,
                _ if next_non_ws(b, e) == Some(b':') && b.get(e + 1) != Some(&b':') => C::Property,
                _ if after == Some(b'(') || after == Some(b'{') => C::Type,
                _ if w.chars().next().is_some_and(char::is_uppercase) => C::EnumMember,
                _ => C::Ident,
            };
            o.push(i, e, class);
            i = e;
        } else {
            let len = text[i..].chars().next().map_or(1, char::len_utf8);
            let class = if matches!(
                c,
                b'=' | b'+' | b'-' | b'*' | b'<' | b'>' | b'|' | b'&' | b'!'
            ) {
                C::Operator
            } else {
                C::Punctuation
            };
            o.push(i, i + len, class);
            i += len;
        }
    }
    o.toks
}

/// TOML: tables, keys, the value forms, comments.
fn toml(text: &str) -> Vec<ScriptToken> {
    let b = text.as_bytes();
    let mut o = Out::new(text);
    let mut i = 0;
    // `[` / `{` open at this point: `true` for an inline table
    let mut stack: Vec<bool> = Vec::new();
    let mut key_next = true;
    let key_end = |i: usize| -> usize {
        // a bare or quoted key (dotted keys are several)
        if b[i] == b'"' {
            dq_end(b, i)
        } else if b[i] == b'\'' {
            b[i + 1..]
                .iter()
                .position(|c| *c == b'\'')
                .map_or(b.len(), |p| i + p + 2)
        } else {
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'-') {
                j += 1;
            }
            j.max(i + 1)
        }
    };
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            i += 1;
            if stack.is_empty() {
                key_next = true;
            }
        } else if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'#' {
            let e = line_end(b, i);
            o.push(i, e, C::Comment);
            i = e;
        } else if key_next && stack.is_empty() && c == b'[' {
            // a table header: [a.b] or [[a.b]]
            let dbl = b.get(i + 1) == Some(&b'[');
            let open = if dbl { 2 } else { 1 };
            o.push(i, i + open, C::Punctuation);
            i += open;
            while i < b.len() && b[i] != b']' && b[i] != b'\n' {
                if b[i].is_ascii_whitespace() {
                    i += 1;
                } else if b[i] == b'.' {
                    o.push(i, i + 1, C::Punctuation);
                    i += 1;
                } else {
                    let e = key_end(i);
                    if b[i] == b'"' || b[i] == b'\'' {
                        o.string(i, e, C::Namespace);
                    } else {
                        o.push(i, e, C::Namespace);
                    }
                    i = e;
                }
            }
            let close = if dbl { 2 } else { 1 };
            let e = (i + close).min(b.len());
            if i < b.len() && b[i] == b']' {
                o.push(i, e, C::Punctuation);
                i = e;
            }
            key_next = false;
        } else if key_next
            && (c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c == b'"' || c == b'\'')
        {
            let e = key_end(i);
            if c == b'"' || c == b'\'' {
                o.string(i, e, C::Property);
            } else {
                o.push(i, e, C::Property);
            }
            i = e;
            if b.get(i) == Some(&b'.') {
                o.push(i, i + 1, C::Punctuation);
                i += 1;
            } else {
                // the `=` follows (after spaces)
                let mut j = i;
                while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
                    j += 1;
                }
                if b.get(j) == Some(&b'.') {
                    o.push(j, j + 1, C::Punctuation);
                    i = j + 1;
                } else if b.get(j) == Some(&b'=') {
                    o.push(j, j + 1, C::Operator);
                    i = j + 1;
                    key_next = false;
                }
            }
        } else if c == b'"' || c == b'\'' {
            let triple = &text[i..(i + 3).min(text.len())];
            let e = if triple == "\"\"\"" || triple == "'''" {
                text[i + 3..]
                    .find(triple)
                    .map_or(b.len(), |p| i + 3 + p + 3)
            } else if c == b'"' {
                dq_end(b, i)
            } else {
                b[i + 1..]
                    .iter()
                    .position(|d| *d == b'\'' || *d == b'\n')
                    .map_or(b.len(), |p| i + p + 2)
            };
            let e = e.min(b.len());
            if c == b'"' {
                o.string(i, e, C::String);
            } else {
                o.push(i, e, C::String);
            }
            i = e;
        } else if c == b'[' || c == b'{' {
            stack.push(c == b'{');
            o.push(i, i + 1, C::Punctuation);
            i += 1;
            if c == b'{' {
                key_next = true;
            }
        } else if c == b']' || c == b'}' {
            stack.pop();
            o.push(i, i + 1, C::Punctuation);
            i += 1;
            key_next = false;
        } else if c == b',' {
            o.push(i, i + 1, C::Punctuation);
            i += 1;
            key_next = stack.last() == Some(&true);
        } else if c.is_ascii_digit()
            || ((c == b'-' || c == b'+') && b.get(i + 1).is_some_and(|d| d.is_ascii_alphanumeric()))
        {
            // numbers, dates, times, `inf`, `nan`
            let mut e = i + 1;
            while e < b.len()
                && (b[e].is_ascii_alphanumeric()
                    || matches!(b[e], b'_' | b'.' | b':' | b'-' | b'+'))
            {
                e += 1;
            }
            o.push(i, e, C::Number);
            i = e;
        } else if c.is_ascii_alphabetic() {
            let e = ident_end(b, i);
            let class = match &text[i..e] {
                "true" | "false" => C::Constant,
                "inf" | "nan" => C::Number,
                _ => C::Ident,
            };
            o.push(i, e, class);
            i = e;
        } else {
            let len = text[i..].chars().next().map_or(1, char::len_utf8);
            let class = if c == b'=' {
                C::Operator
            } else {
                C::Punctuation
            };
            o.push(i, i + len, class);
            i += len;
        }
    }
    o.toks
}

/// Markdown: headings, emphasis, code, links, lists, quotes, tables; prose stays plain.
fn markdown(text: &str) -> Vec<ScriptToken> {
    let mut o = Out::new(text);
    let mut fence: Option<String> = None;
    let mut off = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let start = off;
        off += line.len();
        let t = body.trim_start();
        let lead = body.len() - t.len();
        if let Some(f) = &fence {
            o.push(start + lead, start + body.len(), C::Code);
            if t.starts_with(f.as_str()) {
                fence = None;
            }
            continue;
        }
        if t.is_empty() {
            continue;
        }
        if t.starts_with("```") || t.starts_with("~~~") {
            let ch = &t[..3];
            fence = Some(ch.to_string());
            o.push(start + lead, start + lead + 3, C::Code);
            let info = t[3..].trim();
            if !info.is_empty() {
                let at = start + lead + 3 + (t[3..].len() - t[3..].trim_start().len());
                o.push(at, at + info.len(), C::Namespace);
            }
            continue;
        }
        if t.starts_with('#') {
            let n = t.chars().take_while(|c| *c == '#').count();
            if n <= 6 && t[n..].starts_with(' ') {
                o.push(start + lead, start + body.len(), C::Heading);
                continue;
            }
        }
        if t.len() >= 3
            && t.chars().all(|c| matches!(c, '-' | '*' | '_' | ' '))
            && t.chars().filter(|c| *c != ' ').count() >= 3
        {
            o.push(start + lead, start + body.len(), C::Operator);
            continue;
        }
        let mut at = start + lead;
        let mut rest = t;
        // quotes and list markers
        while let Some(r) = rest.strip_prefix('>') {
            o.push(at, at + 1, C::Operator);
            at += 1;
            let sp = r.len() - r.trim_start().len();
            at += sp;
            rest = r.trim_start();
        }
        let marker = {
            let digits = rest.chars().take_while(char::is_ascii_digit).count();
            if digits > 0 && (rest[digits..].starts_with(". ") || rest[digits..].starts_with(") "))
            {
                Some(digits + 1)
            } else if rest.starts_with("- ") || rest.starts_with("* ") || rest.starts_with("+ ") {
                Some(1)
            } else {
                None
            }
        };
        if let Some(m) = marker {
            o.push(at, at + m, C::Operator);
            let r = &rest[m..];
            at += m + (r.len() - r.trim_start().len());
            rest = r.trim_start();
        }
        inline(&mut o, at, rest);
    }
    o.toks
}

/// The inline spans of one line of Markdown starting at byte `base` of the text.
fn inline(o: &mut Out, base: usize, s: &str) {
    let b = s.as_bytes();
    let mut i = 0;
    let mut word = 0usize;
    let flush = |o: &mut Out, word: usize, i: usize| {
        if i > word {
            o.push(base + word, base + i, C::Ident);
        }
    };
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            flush(o, word, i);
            i += 1;
            word = i;
        } else if c == b'`' {
            flush(o, word, i);
            let n = b[i..].iter().take_while(|d| **d == b'`').count();
            let close = "`".repeat(n);
            let e = s[i + n..].find(&close).map_or(b.len(), |p| i + n + p + n);
            o.push(base + i, base + e, C::Code);
            i = e;
            word = i;
        } else if (c == b'*' || c == b'_')
            && i + 1 < b.len()
            && !b[i + 1].is_ascii_whitespace()
            && (i == 0 || !b[i - 1].is_ascii_alphanumeric())
        {
            let n = if b.get(i + 1) == Some(&c) { 2 } else { 1 };
            let close = std::str::from_utf8(&b[i..i + n]).unwrap_or("*").to_string();
            let Some(p) = s[i + n..].find(&close) else {
                i += 1;
                continue;
            };
            if p == 0 {
                i += 1;
                continue;
            }
            flush(o, word, i);
            let e = i + n + p + n;
            o.push(base + i, base + e, C::Emphasis);
            i = e;
            word = i;
        } else if c == b'[' {
            // [text](url)
            let Some(close) = s[i..].find("](") else {
                i += 1;
                continue;
            };
            let text_end = i + close;
            let url_start = text_end + 2;
            let Some(u) = s[url_start..].find(')') else {
                i += 1;
                continue;
            };
            flush(o, word, i);
            o.push(base + i, base + i + 1, C::Punctuation);
            o.push(base + i + 1, base + text_end, C::Link);
            o.push(base + text_end, base + text_end + 2, C::Punctuation);
            o.push(base + url_start, base + url_start + u, C::Link);
            o.push(
                base + url_start + u,
                base + url_start + u + 1,
                C::Punctuation,
            );
            i = url_start + u + 1;
            word = i;
        } else if c == b'!' && b.get(i + 1) == Some(&b'[') {
            flush(o, word, i);
            o.push(base + i, base + i + 1, C::Operator);
            i += 1;
            word = i;
        } else if c == b'<' {
            let Some(e) = s[i..].find('>') else {
                i += 1;
                continue;
            };
            flush(o, word, i);
            let inner = &s[i + 1..i + e];
            let class = if inner.starts_with("http") || inner.starts_with("mailto:") {
                C::Link
            } else if inner.starts_with("!--") {
                C::Comment
            } else {
                C::Decorator
            };
            o.push(base + i, base + i + e + 1, class);
            i += e + 1;
            word = i;
        } else if (s[i..].starts_with("http://") || s[i..].starts_with("https://"))
            && (i == 0 || !b[i - 1].is_ascii_alphanumeric())
        {
            flush(o, word, i);
            let e = s[i..]
                .find(|ch: char| ch.is_whitespace() || ch == ')' || ch == '>')
                .map_or(b.len(), |p| i + p);
            o.push(base + i, base + e, C::Link);
            i = e;
            word = i;
        } else if c == b'|' {
            flush(o, word, i);
            o.push(base + i, base + i + 1, C::Punctuation);
            i += 1;
            word = i;
        } else {
            i += 1;
        }
    }
    flush(o, word, b.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes(lang: Lang, text: &str) -> Vec<(&str, C)> {
        tokens(lang, text)
            .into_iter()
            .map(|t| (&text[t.start..t.end], t.class))
            .collect()
    }

    fn of(v: &[(&str, C)], s: &str) -> C {
        v.iter()
            .find(|(t, _)| *t == s)
            .unwrap_or_else(|| panic!("{s:?} in {v:?}"))
            .1
    }

    /// Every non-whitespace byte is in a token, and none is `Other` (and, for the data formats,
    /// none is a bare identifier: everything in them is something).
    fn assert_covered(lang: Lang, text: &str, idents_ok: bool) {
        let toks = tokens(lang, text);
        let mut covered = vec![false; text.len()];
        for t in &toks {
            assert!(t.start < t.end && t.end <= text.len());
            for c in &mut covered[t.start..t.end] {
                *c = true;
            }
            assert_ne!(t.class, C::Other, "{:?}", &text[t.start..t.end]);
            if !idents_ok {
                assert_ne!(
                    t.class,
                    C::Ident,
                    "a bare word {:?} is uncoloured",
                    &text[t.start..t.end]
                );
            }
        }
        for (i, ch) in text.char_indices() {
            if !ch.is_whitespace() {
                assert!(
                    covered[i],
                    "byte {i} ({ch:?}) is in no token: {:?}",
                    &text[i.saturating_sub(20)..(i + 20).min(text.len())]
                );
            }
        }
    }

    #[test]
    fn ron_names_keys_values_and_comments_have_their_own_classes() {
        let t = "// a scene\n(\n  name: \"Arena\",\n  role: Level,\n  at: Some((0.5, -2)),\n  none: None,\n  on: true,\n  c: Rgba(1.0, 0.0, 0.0, 1.0),\n)\n";
        let v = classes(Lang::Ron, t);
        assert_eq!(of(&v, "// a scene"), C::Comment);
        assert_eq!(of(&v, "name"), C::Property);
        assert_eq!(of(&v, "\"Arena\""), C::String);
        assert_eq!(of(&v, "Level"), C::EnumMember);
        assert_eq!(of(&v, "Some"), C::Keyword);
        assert_eq!(of(&v, "None"), C::Keyword);
        assert_eq!(of(&v, "0.5"), C::Number);
        assert_eq!(of(&v, "-2"), C::Number);
        assert_eq!(of(&v, "true"), C::Constant);
        assert_eq!(of(&v, "Rgba"), C::Type);
        assert_eq!(of(&v, "("), C::Punctuation);
    }

    #[test]
    fn ron_component_keys_are_types_and_asset_paths_are_links() {
        let t = "( components: { \"ship::Ship\": (), \"Camera3d\": (), \"id\": 1 }, prefab: \"prefabs/ship.prefab.ron\", name: \"a b.ron\", p: \"x\" )";
        let toks = tokens(Lang::Ron, t);
        let v = classes(Lang::Ron, t);
        assert_eq!(of(&v, "\"ship::Ship\""), C::Type);
        assert_eq!(of(&v, "\"Camera3d\""), C::Type);
        assert_eq!(of(&v, "\"id\""), C::Property);
        assert_eq!(of(&v, "\"prefabs/ship.prefab.ron\""), C::Link);
        assert_eq!(of(&v, "\"a b.ron\""), C::String);
        assert_eq!(of(&v, "\"x\""), C::String);
        let at = t.find("ship.prefab").unwrap() + 2;
        assert_eq!(
            link_at(t, &toks, at).as_deref(),
            Some("prefabs/ship.prefab.ron")
        );
        assert_eq!(link_at(t, &toks, 3), None);
    }

    #[test]
    fn ron_strings_split_their_escapes_and_block_comments_nest() {
        let t = "( s: \"a\\nb\", /* x /* y */ z */ n: 1 )";
        let v = classes(Lang::Ron, t);
        assert_eq!(of(&v, "\\n"), C::StringEscape);
        assert_eq!(of(&v, "/* x /* y */ z */"), C::Comment);
    }

    #[test]
    fn asset_paths_need_a_file_extension_and_no_spaces() {
        assert!(is_asset_path("prefabs/ship.prefab.ron"));
        assert!(is_asset_path("ship.png"));
        assert!(!is_asset_path("Arena"));
        assert!(!is_asset_path("1.0"));
        assert!(!is_asset_path("a b.ron"));
        assert!(!is_asset_path("ship::Ship"));
        assert!(!is_asset_path("https://x.org/a.html"));
    }

    #[test]
    fn json_keys_strings_numbers_and_constants() {
        let t = "{\n  \"a\": [1, -2.5e3, true, null],\n  \"b\": \"x\"\n}\n";
        let v = classes(Lang::Json, t);
        assert_eq!(of(&v, "\"a\""), C::Property);
        assert_eq!(of(&v, "\"x\""), C::String);
        assert_eq!(of(&v, "1"), C::Number);
        assert_eq!(of(&v, "-2.5e3"), C::Number);
        assert_eq!(of(&v, "true"), C::Constant);
        assert_eq!(of(&v, "null"), C::Constant);
    }

    #[test]
    fn toml_tables_keys_values_and_inline_tables() {
        let t = "# c\n[a.b]\nname = \"x\" # n\nn = 2_000\nok = true\nl = [\"a\", 1]\nt = { k = 1, j = \"v\" }\n[[x]]\nd = 1979-05-27T07:32:00Z\n";
        let v = classes(Lang::Toml, t);
        assert_eq!(of(&v, "# c"), C::Comment);
        assert_eq!(of(&v, "a"), C::Namespace);
        assert_eq!(of(&v, "b"), C::Namespace);
        assert_eq!(of(&v, "name"), C::Property);
        assert_eq!(of(&v, "\"x\""), C::String);
        assert_eq!(of(&v, "2_000"), C::Number);
        assert_eq!(of(&v, "true"), C::Constant);
        assert_eq!(of(&v, "k"), C::Property);
        assert_eq!(of(&v, "j"), C::Property);
        assert_eq!(of(&v, "1979-05-27T07:32:00Z"), C::Number);
        assert_eq!(of(&v, "="), C::Operator);
    }

    #[test]
    fn markdown_headings_emphasis_code_and_links() {
        let t = "# Title\n\nSome **bold** and `code` and [a link](docs/a.md).\n\n- item\n> quote\n\n```rust\nlet x = 1;\n```\n";
        let v = classes(Lang::Markdown, t);
        assert_eq!(of(&v, "# Title"), C::Heading);
        assert_eq!(of(&v, "**bold**"), C::Emphasis);
        assert_eq!(of(&v, "`code`"), C::Code);
        assert_eq!(of(&v, "a link"), C::Link);
        assert_eq!(of(&v, "docs/a.md"), C::Link);
        assert_eq!(of(&v, "-"), C::Operator);
        assert_eq!(of(&v, ">"), C::Operator);
        assert_eq!(of(&v, "let x = 1;"), C::Code);
        assert_eq!(of(&v, "rust"), C::Namespace);
    }

    #[test]
    fn one_sample_of_each_file_type_has_no_uncoloured_token() {
        assert_covered(
            Lang::Ron,
            include_str!("../tests/fixtures/arena.scene.ron"),
            false,
        );
        assert_covered(
            Lang::Ron,
            include_str!("../tests/fixtures/shard.mat.ron"),
            false,
        );
        assert_covered(
            Lang::Toml,
            include_str!("../tests/fixtures/Prism.toml"),
            false,
        );
        assert_covered(
            Lang::Json,
            include_str!("../tests/fixtures/game.json"),
            false,
        );
        // prose is plain by choice; everything else in Markdown is classified
        assert_covered(
            Lang::Markdown,
            include_str!("../tests/fixtures/README.md"),
            true,
        );
    }

    #[test]
    fn a_scene_has_its_components_as_types_and_its_prefabs_as_links() {
        let t = include_str!("../tests/fixtures/arena.scene.ron");
        let v = classes(Lang::Ron, t);
        assert!(
            v.iter()
                .any(|(s, c)| *c == C::Type && *s == "\"Transform\"")
        );
        assert!(v.iter().any(|(s, c)| *c == C::Type && s.contains("::")));
        assert!(
            v.iter()
                .any(|(s, c)| *c == C::Link && s.contains("prefabs/")),
            "{:?}",
            v.iter().filter(|(_, c)| *c == C::Link).collect::<Vec<_>>()
        );
    }
}
