//! Spike (e): a lossless, path-addressed editor for RON documents (`.scene.ron`).
//!
//! The technique is `prism_asset::ron_doc`'s: let `ron` parse the text and hand back the **spans**
//! of every value (`RawValue` slices borrowed from the input), then splice only the slice that
//! changed and re-parse the result; if it no longer parses nothing changes. `ron_doc` itself is
//! specific to the two-level `.mat.ron` (a `Section` enum, `MatDoc`), so this module generalises it
//! to any depth: a **path** of segments walks structs (`field`), maps (`"key"`) and lists (`[id]`,
//! addressing a struct item by the value of its `id` field, or `#n` by index).
//!
//! Insert and remove follow `ron_doc`'s layout rules (indentation of the sibling, comma
//! handling, the whole line removed with its trailing comment).
use std::fmt;
use std::ops::Range;

use ron::value::RawValue;
use serde::de::{Deserializer, MapAccess, SeqAccess, Visitor};

/// One step of a path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seg {
    /// A struct field or a map key (a string key is written without quotes here).
    Key(String),
    /// A list item whose struct has `id: "<this>"`.
    Id(String),
    /// A list item by position.
    Index(usize),
}

impl Seg {
    /// `Key`.
    pub fn k(s: &str) -> Self {
        Seg::Key(s.into())
    }
    /// `Id`.
    pub fn id(s: &str) -> Self {
        Seg::Id(s.into())
    }
}

/// An error of the document layer.
#[derive(Debug)]
pub enum DocError {
    /// The text does not parse.
    Parse(String),
    /// The path does not exist.
    NoSuchPath(String),
    /// The edit would have produced text that does not parse; nothing changed.
    WouldBreak(String),
    /// The value at the path is not a container.
    NotContainer(String),
}

impl fmt::Display for DocError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

/// What a value is, for the purpose of editing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A number, string, bool, `Name(..)`, a tuple: replaced as a whole.
    Leaf,
    /// `( a: .., b: .. )`
    Struct,
    /// `{ "k": .. }`
    Map,
    /// `[ .., .. ]`
    List,
}

/// One child of a container: the key text (for a list, the `id` or the index), the span of the key
/// (a list has none) and the span of the value.
#[derive(Clone, Debug)]
pub struct Child {
    /// Key as written, without quotes.
    pub key: String,
    /// Where the key is (including its quotes for a string key); empty for a list item.
    pub key_span: Range<usize>,
    /// Where the value is (trimmed).
    pub span: Range<usize>,
}

/// A lossless RON document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RonDoc {
    src: String,
}

fn offset(src: &str, s: &str) -> usize {
    s.as_ptr() as usize - src.as_ptr() as usize
}

/// `RawValue` slices of the entries of a struct or a map, or the items of a list.
enum Parts<'a> {
    Fields(Vec<(&'a str, &'a RawValue)>),
    Items(Vec<&'a RawValue>),
    Leaf,
}

impl<'de> serde::Deserialize<'de> for Parts<'de> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Parts<'de>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("any value")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Parts<'de>, A::Error> {
                let mut v = Vec::new();
                while let Some((k, val)) = m.next_entry::<&'de str, &'de RawValue>()? {
                    v.push((k, val));
                }
                Ok(Parts::Fields(v))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut s: A) -> Result<Parts<'de>, A::Error> {
                let mut v = Vec::new();
                while let Some(x) = s.next_element::<&'de RawValue>()? {
                    v.push(x);
                }
                Ok(Parts::Items(v))
            }
            fn visit_bool<E>(self, _: bool) -> Result<Parts<'de>, E> {
                Ok(Parts::Leaf)
            }
            fn visit_i64<E>(self, _: i64) -> Result<Parts<'de>, E> {
                Ok(Parts::Leaf)
            }
            fn visit_u64<E>(self, _: u64) -> Result<Parts<'de>, E> {
                Ok(Parts::Leaf)
            }
            fn visit_f64<E>(self, _: f64) -> Result<Parts<'de>, E> {
                Ok(Parts::Leaf)
            }
            fn visit_str<E>(self, _: &str) -> Result<Parts<'de>, E> {
                Ok(Parts::Leaf)
            }
            fn visit_borrowed_str<E>(self, _: &'de str) -> Result<Parts<'de>, E> {
                Ok(Parts::Leaf)
            }
            fn visit_unit<E>(self) -> Result<Parts<'de>, E> {
                Ok(Parts::Leaf)
            }
        }
        d.deserialize_any(V)
    }
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

/// End of the line of `pos`.
fn line_end(s: &str, pos: usize) -> usize {
    s[pos..].find('\n').map_or(s.len(), |i| pos + i)
}

/// Start of the line of `pos`.
fn line_start(s: &str, pos: usize) -> usize {
    s[..pos].rfind('\n').map_or(0, |i| i + 1)
}

/// Skips whitespace and comments from `pos` (without crossing `\n` if `same_line`).
fn skip_ws(s: &str, mut pos: usize, same_line: bool) -> usize {
    let b = s.as_bytes();
    loop {
        while pos < b.len() && b[pos].is_ascii_whitespace() && !(same_line && b[pos] == b'\n') {
            pos += 1;
        }
        if s[pos..].starts_with("/*") {
            pos = s[pos + 2..].find("*/").map_or(s.len(), |i| pos + 2 + i + 2);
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

struct Splice {
    range: Range<usize>,
    text: String,
}

impl RonDoc {
    /// Reads `src` (it must be valid RON).
    pub fn parse(src: &str) -> Result<Self, DocError> {
        ron::from_str::<ron::Value>(src).map_err(|e| DocError::Parse(e.to_string()))?;
        Ok(Self { src: src.to_string() })
    }

    /// The text, byte for byte.
    pub fn text(&self) -> &str {
        &self.src
    }

    fn root_span(&self) -> Range<usize> {
        let s = &self.src;
        let a = skip_ws(s, 0, false);
        let raw: &RawValue = RawValue::from_ron(&s[a..]).map(|r| r).unwrap_or_else(|_| unreachable!());
        let start = offset(s, raw.get_ron());
        start..start + raw.get_ron().len()
    }

    /// The children of the value at `span` (and what it is).
    pub fn children(&self, span: &Range<usize>) -> Result<(Kind, Vec<Child>), DocError> {
        let s = self.src.as_str();
        let slice = &s[span.clone()];
        let raw = RawValue::from_ron(slice).map_err(|e| DocError::Parse(e.to_string()))?;
        let first = slice.trim_start().as_bytes().first().copied();
        // Named tuples and enum variants (`Rgba(..)`, `Euler(..)`) are leaves.
        if !matches!(first, Some(b'(' | b'{' | b'[')) {
            return Ok((Kind::Leaf, vec![]));
        }
        let parts: Parts = raw.into_rust().map_err(|e| DocError::Parse(e.to_string()))?;
        // `into_rust` re-parses the slice, so its borrowed slices point into `slice`, which is a
        // sub-slice of `self.src`: offsets stay valid.
        let abs = |r: &RawValue| {
            let t = r.trim().get_ron();
            let st = offset(s, t);
            st..st + t.len()
        };
        let _ = abs;
        Ok(match parts {
            Parts::Leaf => (Kind::Leaf, vec![]),
            Parts::Fields(v) => {
                let kind = if first == Some(b'{') { Kind::Map } else { Kind::Struct };
                let ch = v
                    .into_iter()
                    .map(|(k, val)| {
                        // `ron` hands back the key borrowed from the input: an identifier for a
                        // struct field, the string's contents (without quotes) for a map key.
                        let mut ks = offset(s, k);
                        let mut ke = ks + k.len();
                        if kind == Kind::Map && s.as_bytes().get(ks.wrapping_sub(1)) == Some(&b'"') {
                            ks -= 1;
                            ke += 1;
                        }
                        let vt = val.trim().get_ron();
                        let vs = offset(s, vt);
                        Child { key: k.to_string(), key_span: ks..ke, span: vs..vs + vt.len() }
                    })
                    .collect();
                (kind, ch)
            }
            Parts::Items(v) => {
                let ch = v
                    .into_iter()
                    .enumerate()
                    .map(|(i, val)| {
                        let vt = val.trim().get_ron();
                        let vs = offset(s, vt);
                        Child { key: i.to_string(), key_span: 0..0, span: vs..vs + vt.len() }
                    })
                    .collect();
                (Kind::List, ch)
            }
        })
    }

    /// The `id: "..."` of a struct item, if it has one.
    fn item_id(&self, span: &Range<usize>) -> Option<String> {
        let (k, ch) = self.children(span).ok()?;
        if k != Kind::Struct {
            return None;
        }
        ch.iter().find(|c| c.key == "id").map(|c| unquote(&self.src[c.span.clone()]))
    }

    /// Walks `path` from the root; returns the span of the value and its parent's span.
    pub fn locate(&self, path: &[Seg]) -> Result<(Range<usize>, Range<usize>), DocError> {
        let mut parent = self.root_span();
        let mut cur = parent.clone();
        for (n, seg) in path.iter().enumerate() {
            let (kind, ch) = self.children(&cur)?;
            let found = match (seg, &kind) {
                (Seg::Key(k), Kind::Struct | Kind::Map) => ch.iter().find(|c| &c.key == k),
                (Seg::Index(i), Kind::List) => ch.get(*i),
                (Seg::Id(id), Kind::List) => {
                    ch.iter().find(|c| self.item_id(&c.span).as_deref() == Some(id))
                }
                _ => None,
            };
            let Some(c) = found else {
                return Err(DocError::NoSuchPath(format!("{:?} at step {n}", path)));
            };
            parent = cur;
            cur = c.span.clone();
        }
        Ok((cur, parent))
    }

    /// The text of the value at `path`.
    pub fn get(&self, path: &[Seg]) -> Option<&str> {
        self.locate(path).ok().map(|(s, _)| &self.src[s])
    }

    fn apply(&mut self, sp: Splice) -> Result<(), DocError> {
        let mut next = self.src.clone();
        next.replace_range(sp.range, &sp.text);
        ron::from_str::<ron::Value>(&next).map_err(|e| DocError::WouldBreak(e.to_string()))?;
        self.src = next;
        Ok(())
    }

    /// Replaces the value at `path` (which must exist) by `value_ron`.
    pub fn set(&mut self, path: &[Seg], value_ron: &str) -> Result<(), DocError> {
        let (span, _) = self.locate(path)?;
        self.apply(Splice { range: span, text: value_ron.to_string() })
    }

    /// Sets `key` in the struct or map at `container`: replaces it, or adds a line.
    pub fn set_entry(&mut self, container: &[Seg], key: &str, value_ron: &str) -> Result<(), DocError> {
        let (cspan, _) = self.locate(container)?;
        let (kind, ch) = self.children(&cspan)?;
        if !matches!(kind, Kind::Struct | Kind::Map) {
            return Err(DocError::NotContainer(format!("{container:?}")));
        }
        if let Some(c) = ch.iter().find(|c| c.key == key) {
            return self.apply(Splice { range: c.span.clone(), text: value_ron.to_string() });
        }
        let key_text = if kind == Kind::Map { format!("\"{key}\"") } else { key.to_string() };
        let sp = insert_entry(&self.src, &cspan, &ch, &format!("{key_text}: "), value_ron);
        self.apply(sp)
    }

    /// Appends `value_ron` to the list at `container`.
    pub fn push_item(&mut self, container: &[Seg], value_ron: &str) -> Result<(), DocError> {
        let (cspan, _) = self.locate(container)?;
        let (kind, ch) = self.children(&cspan)?;
        if kind != Kind::List {
            return Err(DocError::NotContainer(format!("{container:?}")));
        }
        let sp = insert_entry(&self.src, &cspan, &ch, "", value_ron);
        self.apply(sp)
    }

    /// Removes the struct field, map entry or list item at `path`.
    pub fn remove(&mut self, path: &[Seg]) -> Result<(), DocError> {
        let (span, parent) = self.locate(path)?;
        let (kind, ch) = self.children(&parent)?;
        let c = ch.iter().find(|c| c.span == span).expect("located child");
        let start = if kind == Kind::List { span.start } else { c.key_span.start };
        let range = remove_entry(&self.src, start, span.end);
        self.apply(Splice { range, text: String::new() })
    }
}

/// Where and how to insert `prefix + value` as the last child of the container at `cspan`.
/// The layout rules are `ron_doc::insert_entry`'s.
fn insert_entry(s: &str, cspan: &Range<usize>, ch: &[Child], prefix: &str, value: &str) -> Splice {
    let open = cspan.start;
    let close = cspan.end - 1;
    let entry = format!("{prefix}{value}");
    let Some(last) = ch.last() else {
        let inner = &s[open + 1..close];
        if inner.contains('\n') {
            let ls = line_start(s, open);
            let base: String = s[ls..open].chars().take_while(|c| c.is_whitespace()).collect();
            return Splice { range: open + 1..open + 1, text: format!("\n{base}    {entry},") };
        }
        return Splice { range: open + 1..close, text: format!(" {entry} ") };
    };
    let first_start = if last.key_span.is_empty() { last.span.start } else { last.key_span.start };
    let after_value = last.span.end;
    let p = skip_ws(s, after_value, true);
    let has_comma = s.as_bytes().get(p) == Some(&b',');
    let multiline = s[open..first_start].contains('\n');
    if multiline {
        let ls = line_start(s, first_start);
        let indent: String = s[ls..first_start].chars().take_while(|c| c.is_whitespace()).collect();
        // The sibling shares its line with something before it (`( id: .. ,` on one line): indent
        // like the line.
        let end = line_end(s, after_value).min(close);
        if end == close && !s[after_value..close].contains('\n') {
            let comma = if has_comma { "" } else { "," };
            return Splice { range: after_value..after_value, text: format!("{comma}\n{indent}{entry},") };
        }
        let mut text = String::new();
        let mut range = end..end;
        if !has_comma {
            text.push(',');
            range = after_value..after_value;
            text.push_str(&s[after_value..end]);
            range.end = end;
        }
        text.push_str(&format!("\n{indent}{entry},"));
        Splice { range, text }
    } else if has_comma {
        Splice { range: p + 1..p + 1, text: format!(" {entry},") }
    } else {
        Splice { range: after_value..after_value, text: format!(", {entry}") }
    }
}

/// The slice to remove to delete a child that starts at `start` and whose value ends at `end`.
fn remove_entry(s: &str, start: usize, end: usize) -> Range<usize> {
    let ls = line_start(s, start);
    let own_line = s[ls..start].trim().is_empty();
    let p = skip_ws(s, end, true);
    let mut e = if s.as_bytes().get(p) == Some(&b',') { p + 1 } else { end };
    if own_line {
        let le = line_end(s, e);
        let rest = s[e..le].trim();
        if rest.is_empty() || rest.starts_with("//") {
            e = (le + 1).min(s.len());
            return ls..e;
        }
    }
    e = skip_ws(s, e, true);
    start..e
}

/// Number of lines that differ between `a` and `b` (by a longest-common-subsequence diff, so an
/// inserted line counts once).
pub fn diff_lines(a: &str, b: &str) -> (usize, usize) {
    let (la, lb): (Vec<_>, Vec<_>) = (a.lines().collect(), b.lines().collect());
    let n = la.len();
    let m = lb.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if la[i] == lb[j] { dp[i + 1][j + 1] + 1 } else { dp[i + 1][j].max(dp[i][j + 1]) };
        }
    }
    let common = dp[0][0];
    (n - common, m - common) // (removed, added)
}
