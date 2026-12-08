//! The little lexing the document needs and `ron` does not give: whitespace and comments, where a
//! key is, where a line starts. Everything works on byte offsets into the document text.

/// End of the line of `pos` (the index of the `\n`, or the end of the text).
pub(crate) fn line_end(s: &str, pos: usize) -> usize {
    s[pos..].find('\n').map_or(s.len(), |i| pos + i)
}

/// Start of the line of `pos`.
pub(crate) fn line_start(s: &str, pos: usize) -> usize {
    s[..pos].rfind('\n').map_or(0, |i| i + 1)
}

/// The end of the block comment that starts at `pos` (`/*` nests in RON).
fn block_comment_end(s: &str, pos: usize) -> usize {
    let b = s.as_bytes();
    let (mut i, mut depth) = (pos, 0usize);
    while i < b.len() {
        if b[i..].starts_with(b"/*") {
            depth += 1;
            i += 2;
        } else if b[i..].starts_with(b"*/") {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    s.len()
}

/// Skips whitespace and comments from `pos`. With `same_line` it does not cross a `\n` and stops
/// at a `//` comment (which runs to the end of the line).
pub(crate) fn skip_ws(s: &str, mut pos: usize, same_line: bool) -> usize {
    let b = s.as_bytes();
    loop {
        while pos < b.len() && b[pos].is_ascii_whitespace() && !(same_line && b[pos] == b'\n') {
            pos += 1;
        }
        if s[pos..].starts_with("/*") {
            pos = block_comment_end(s, pos);
        } else if s[pos..].starts_with("//") {
            if same_line {
                return pos;
            }
            pos = line_end(s, pos);
        } else {
            return pos;
        }
    }
}

/// The end of the string literal (`"..."` with escapes, a raw string `r#"..."#`, or a byte string)
/// that starts at `pos`, or `None` if `pos` does not start one.
fn string_end(s: &str, pos: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = pos;
    if b.get(i) == Some(&b'b') {
        i += 1;
    }
    if b.get(i) == Some(&b'r') {
        let hashes = b[i + 1..].iter().take_while(|c| **c == b'#').count();
        if b.get(i + 1 + hashes) != Some(&b'"') {
            return None;
        }
        let close = format!("\"{}", "#".repeat(hashes));
        let body = i + hashes + 2;
        return Some(
            s[body..]
                .find(&close)
                .map_or(s.len(), |k| body + k + close.len()),
        );
    }
    if b.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    Some(s.len())
}

/// The end of the char literal at `pos` (`'a'`, `'\n'`), or `None`.
fn char_end(s: &str, pos: usize) -> Option<usize> {
    let b = s.as_bytes();
    if b.get(pos) != Some(&b'\'') {
        return None;
    }
    let mut i = pos + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'\'' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

/// The end of the balanced `(..)`, `[..]` or `{..}` that opens at `open`, skipping strings, chars
/// and comments.
pub(crate) fn balanced_end(s: &str, open: usize) -> usize {
    let b = s.as_bytes();
    let (mut depth, mut i) = (0usize, open);
    while i < b.len() {
        if let Some(e) = string_end(s, i).or_else(|| char_end(s, i)) {
            i = e;
            continue;
        }
        if s[i..].starts_with("//") || s[i..].starts_with("/*") {
            i = skip_ws(s, i, false);
            continue;
        }
        match b[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    s.len()
}

fn ident_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// If the value text starts a container (`(`, `[`, `{`, or a name then `(`: `Rgba(..)`), the
/// offset of its delimiter. `Some(..)` is deliberately not one: it is a value, replaced whole.
pub(crate) fn container_open(value: &str) -> Option<usize> {
    let b = value.as_bytes();
    match b.first()? {
        b'(' | b'[' | b'{' => Some(0),
        c if c.is_ascii_alphabetic() || *c == b'_' => {
            let mut i = 0;
            while i < b.len() && ident_char(b[i]) {
                i += 1;
            }
            if &value[..i] == "Some" {
                return None;
            }
            let j = skip_ws(value, i, false);
            (b.get(j) == Some(&b'(')).then_some(j)
        }
        _ => None,
    }
}

/// The end of the key that starts at `pos`: a string (escapes, raw), a char, a bracketed group, or
/// a run of identifier or number characters (`Name(..)` keys included).
pub(crate) fn key_end(s: &str, pos: usize) -> usize {
    if let Some(e) = string_end(s, pos).or_else(|| char_end(s, pos)) {
        return e;
    }
    let b = s.as_bytes();
    let mut i = pos;
    loop {
        match b.get(i) {
            Some(b'(' | b'[' | b'{') => i = balanced_end(s, i),
            Some(c)
                if !c.is_ascii_whitespace() && !matches!(c, b':' | b',' | b')' | b']' | b'}') =>
            {
                if s[i..].starts_with("//") || s[i..].starts_with("/*") {
                    return i;
                }
                i += s[i..].chars().next().map_or(1, char::len_utf8);
            }
            _ => return i,
        }
    }
}

/// Reads a string literal's value (`"a\"b"` is `a"b`); `None` if the text is not a string.
pub(crate) fn unquote(text: &str) -> Option<String> {
    let t = text.trim();
    let starts = t.starts_with('"') || t.starts_with("r\"") || t.starts_with("r#");
    if !starts {
        return None;
    }
    ron::from_str::<String>(t).ok()
}

/// `s` as a RON string literal.
pub(crate) fn quote(s: &str) -> String {
    ron::to_string(s).unwrap_or_else(|_| format!("\"{s}\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_nested_comments() {
        let s = "  /* a /* b */ c */ // x\n  v";
        assert_eq!(&s[skip_ws(s, 0, false)..], "v");
        assert_eq!(&s[skip_ws(s, 0, true)..], "// x\n  v");
    }

    #[test]
    fn finds_keys() {
        let s = r#""a\"b": 1"#;
        assert_eq!(&s[..key_end(s, 0)], r#""a\"b""#);
        let s = "Foo(1, 2): 3";
        assert_eq!(&s[..key_end(s, 0)], "Foo(1, 2)");
        let s = "name /* c */ : 3";
        assert_eq!(&s[..key_end(s, 0)], "name");
        let s = "-12: 3";
        assert_eq!(&s[..key_end(s, 0)], "-12");
        let s = "r#\"x\"y\"#: 3";
        assert_eq!(&s[..key_end(s, 0)], "r#\"x\"y\"#");
    }

    #[test]
    fn container_opens() {
        assert_eq!(container_open("( a: 1 )"), Some(0));
        assert_eq!(container_open("Rgba(1, 2)"), Some(4));
        assert_eq!(container_open("Some(1)"), None);
        assert_eq!(container_open("None"), None);
        assert_eq!(container_open("1.0"), None);
        assert_eq!(container_open("\"x\""), None);
        assert_eq!(container_open("r\"x\""), None);
    }

    #[test]
    fn quoting() {
        assert_eq!(unquote(&quote("a\"b\\c")).unwrap(), "a\"b\\c");
        assert_eq!(unquote("12"), None);
    }
}
