//! [`RonDoc`]: a lossless, path-addressed RON document.

use std::fmt;
use std::ops::Range;

use ron::value::RawValue;
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

use crate::lex::{self, balanced_end, container_open, key_end, line_end, line_start, skip_ws};
use crate::path::{Path, Seg};

/// An error of the document layer. After any error the document is exactly as it was.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DocError {
    /// The text does not parse as RON.
    #[error("the text does not parse: {0}")]
    Parse(String),
    /// The path does not exist.
    #[error("no value at `{0}`")]
    NoSuchPath(String),
    /// The edit would have produced text that does not parse; nothing changed.
    #[error("the edit would break the document: {0}")]
    WouldBreak(String),
    /// The value at the path is not a container of the right kind for this edit.
    #[error("`{0}` is not {1}")]
    NotContainer(String, &'static str),
    /// The value to write is not one RON value.
    #[error("not a single RON value: {0}")]
    BadValue(String),
    /// A struct field name that is not an identifier.
    #[error("`{0}` is not a valid field name")]
    BadKey(String),
    /// [`RonDoc::apply_edit`]: the text at the edit's place is no longer what the edit expects.
    #[error("the document changed since this edit was made")]
    Stale,
}

/// What a value is, for the purpose of editing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A number, string, bool, `None`, `Some(..)`, a unit name: replaced as a whole.
    Leaf,
    /// `( a: .., b: .. )`, also `Name( a: .. )`: children by field name.
    Struct,
    /// `{ "k": .. }`: children by key.
    Map,
    /// `[ .., .. ]`: children by position or `id`.
    List,
    /// `( .., .. )`, also `Rgba(..)`: children by position; its length is part of its type, so
    /// only [`RonDoc::set`] edits it (no insert, no remove).
    Tuple,
}

impl Kind {
    /// Whether the value has children.
    pub fn is_container(self) -> bool {
        self != Kind::Leaf
    }
}

/// One child of a container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Child {
    /// A struct field, or a map key (unescaped when it is a string); the position for a list item.
    pub key: String,
    /// Whether the key is a string literal.
    pub string_key: bool,
    /// Where the key is written, quotes included; empty for a list item.
    pub key_span: Range<usize>,
    /// Where the value is (trimmed of whitespace and comments).
    pub span: Range<usize>,
}

/// A container, as the document sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    /// Its kind (never [`Kind::Leaf`]).
    pub kind: Kind,
    /// The offset of its opening delimiter.
    pub open: usize,
    /// The offset of its closing delimiter.
    pub close: usize,
    /// Its children, in file order.
    pub children: Vec<Child>,
}

/// One text change: `old` was at `at` and `new` took its place. It is what every edit returns and
/// what undo is made of: the inverse of an edit is the edit that puts `old` back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    /// Byte offset of the change.
    pub at: usize,
    /// The text that was there.
    pub old: String,
    /// The text that is there now.
    pub new: String,
}

impl Edit {
    /// The edit that undoes this one.
    pub fn invert(&self) -> Edit {
        Edit {
            at: self.at,
            old: self.new.clone(),
            new: self.old.clone(),
        }
    }

    /// Whether it changes nothing.
    pub fn is_noop(&self) -> bool {
        self.old == self.new
    }

    /// The smallest single edit that turns `old` into `new` (common prefix and suffix kept).
    /// This is how a plain-text document records a change as an [`Edit`].
    pub fn between(old: &str, new: &str) -> Edit {
        let prefix = old
            .char_indices()
            .zip(new.chars())
            .take_while(|((_, a), b)| a == b)
            .last()
            .map_or(0, |((i, c), _)| i + c.len_utf8());
        let (o, n) = (&old[prefix..], &new[prefix..]);
        let suffix = o
            .chars()
            .rev()
            .zip(n.chars().rev())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum::<usize>();
        Edit {
            at: prefix,
            old: o[..o.len() - suffix].to_string(),
            new: n[..n.len() - suffix].to_string(),
        }
    }

    /// Folds `next` (made right after `self`, on the text `self` produced) into `self` when both
    /// touch the same place, so a drag of a slider is one edit. `false` if they do not.
    pub fn absorb(&mut self, next: &Edit) -> bool {
        if next.at == self.at && next.old == self.new {
            self.new = next.new.clone();
            true
        } else {
            false
        }
    }
}

/// One row of the tree view ([`RonDoc::entries`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The step that addresses it from its parent (an `Id` when a list item has one).
    pub seg: Seg,
    /// What to show: the field name, the key, the `id`, or `#3`.
    pub label: String,
    /// What it is.
    pub kind: Kind,
    /// Its text (as written, trimmed). For a container, the whole text, which may be long.
    pub text: String,
    /// Where it is in the document.
    pub span: Range<usize>,
    /// 1-based line of its first character.
    pub line: usize,
}

/// A lossless RON document.
///
/// The text is the document: [`RonDoc::text`] is byte for byte what was parsed plus the edits.
/// `ron` parses it and hands back the span of every value; an edit splices only the span that
/// changes and re-parses the result, so one edit changes one line (an insert adds one, a remove
/// removes one), comments and order survive, and an edit that would break the file is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RonDoc {
    src: String,
    eol: &'static str,
}

fn offset(src: &str, s: &str) -> usize {
    s.as_ptr() as usize - src.as_ptr() as usize
}

/// What `ron` reports about a value, reduced to the spans.
enum Parts<'a> {
    Fields(Vec<&'a RawValue>),
    Items(Vec<&'a RawValue>),
    Empty,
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
                while m.next_key::<IgnoredAny>()?.is_some() {
                    v.push(m.next_value::<&'de RawValue>()?);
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
            fn visit_unit<E>(self) -> Result<Parts<'de>, E> {
                Ok(Parts::Empty)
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
        }
        d.deserialize_any(V)
    }
}

/// Where a path leads: the value's span, and its parent container with the child's index.
type Located = (Range<usize>, Option<(Container, usize)>);

/// A splice of the text, before it is validated.
struct Splice {
    range: Range<usize>,
    text: String,
}

fn parses(text: &str) -> Result<(), String> {
    ron::from_str::<ron::Value>(text)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The string value of the `id` field of the struct that `text` is, read by scanning the top
/// level of it (strings, comments and nested brackets are skipped), or `None` if it is not found
/// that way (the caller then parses the item).
fn quick_id(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let mut i = text.find('(')? + 1;
    let mut depth = 1usize;
    while i < b.len() && depth > 0 {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
            }
            b'(' | b'[' | b'{' => {
                depth += 1;
                i += 1;
            }
            b')' | b']' | b'}' => {
                depth -= 1;
                i += 1;
            }
            c if depth == 1 && (c.is_ascii_alphabetic() || c == b'_') => {
                let start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                if &text[start..i] == "id" {
                    let mut j = i;
                    while j < b.len() && b[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if b.get(j) == Some(&b':') && b.get(j + 1) != Some(&b':') {
                        j += 1;
                        while j < b.len() && b[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        if b.get(j) == Some(&b'"') {
                            let mut k = j + 1;
                            while k < b.len() && b[k] != b'"' {
                                k += if b[k] == b'\\' { 2 } else { 1 };
                            }
                            return lex::unquote(text.get(j..=k)?);
                        }
                        return None;
                    }
                }
            }
            _ => i += 1,
        }
    }
    None
}

/// `value` must be exactly one RON value.
fn check_value(value: &str) -> Result<(), DocError> {
    parses(value).map_err(DocError::BadValue)
}

fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|f| f.is_alphabetic() || f == '_')
        && c.all(|c| c.is_alphanumeric() || c == '_')
}

/// A float as RON text that stays a float (`1.0`, never `1`).
pub fn float(v: f64) -> String {
    let t = format!("{v}");
    if t.contains(['.', 'e', 'E']) || !v.is_finite() {
        t
    } else {
        format!("{t}.0")
    }
}

impl RonDoc {
    /// Reads `src`, which must be valid RON (a leading `#![enable(..)]` is fine).
    pub fn parse(src: &str) -> Result<Self, DocError> {
        parses(src).map_err(DocError::Parse)?;
        let eol = if src.contains("\r\n") { "\r\n" } else { "\n" };
        Ok(Self {
            src: src.to_string(),
            eol,
        })
    }

    /// The text, byte for byte.
    pub fn text(&self) -> &str {
        &self.src
    }

    /// 1-based line of a byte offset.
    pub fn line_of(&self, offset: usize) -> usize {
        self.src[..offset.min(self.src.len())].matches('\n').count() + 1
    }

    /// Replaces the whole text (a reload from disk). `Err` and no change if it does not parse.
    pub fn replace_all(&mut self, src: &str) -> Result<Edit, DocError> {
        let sp = Splice {
            range: 0..self.src.len(),
            text: src.to_string(),
        };
        let e = self.apply(sp)?;
        self.eol = if src.contains("\r\n") { "\r\n" } else { "\n" };
        Ok(e)
    }

    /// Applies an [`Edit`] (to redo, or to undo with [`Edit::invert`]). `Stale` if the text at its
    /// place is not what it expects.
    pub fn apply_edit(&mut self, edit: &Edit) -> Result<Edit, DocError> {
        let end = edit.at + edit.old.len();
        if self.src.get(edit.at..end) != Some(edit.old.as_str()) {
            return Err(DocError::Stale);
        }
        self.apply(Splice {
            range: edit.at..end,
            text: edit.new.clone(),
        })
    }

    fn apply(&mut self, sp: Splice) -> Result<Edit, DocError> {
        let old = self.src[sp.range.clone()].to_string();
        let mut next = self.src.clone();
        next.replace_range(sp.range.clone(), &sp.text);
        parses(&next).map_err(DocError::WouldBreak)?;
        self.src = next;
        Ok(Edit {
            at: sp.range.start,
            old,
            new: sp.text,
        })
    }

    // ---- reading ----

    fn root_span(&self) -> Range<usize> {
        let s = &self.src;
        let mut a = skip_ws(s, 0, false);
        // `#![enable(implicit_some)]` and friends come before the value.
        while s[a..].starts_with("#!") {
            let Some(open) = s[a..].find('[') else { break };
            a = skip_ws(s, balanced_end(s, a + open), false);
        }
        match RawValue::from_ron(&s[a..]) {
            Ok(raw) => {
                let t = raw.trim().get_ron();
                let start = offset(s, t);
                start..start + t.len()
            }
            Err(_) => a..s.len(),
        }
    }

    /// The container whose value is at `span`, or `None` if it is a leaf.
    pub fn container_at(&self, span: &Range<usize>) -> Option<Container> {
        let s = self.src.as_str();
        let slice = &s[span.clone()];
        let rel = container_open(slice)?;
        let open = span.start + rel;
        let close = span.end - 1;
        let raw = RawValue::from_ron(slice).ok()?;
        // `into_rust` re-parses `slice`, which is a sub-slice of `self.src`, so the slices it
        // hands back are too and offsets are valid.
        let parts: Parts = raw.into_rust().ok()?;
        let delim = s.as_bytes()[open];
        let (kind, vals) = match parts {
            Parts::Leaf => return None,
            Parts::Empty => (
                if delim == b'{' {
                    Kind::Map
                } else {
                    Kind::Struct
                },
                vec![],
            ),
            Parts::Fields(v) => (
                if delim == b'{' {
                    Kind::Map
                } else {
                    Kind::Struct
                },
                v,
            ),
            // `( )` reads as an empty tuple; as nothing says which, it is the more useful empty struct.
            Parts::Items(v) if v.is_empty() && delim == b'(' => (Kind::Struct, v),
            Parts::Items(v) => (
                if delim == b'[' {
                    Kind::List
                } else {
                    Kind::Tuple
                },
                v,
            ),
        };
        let keyed = matches!(kind, Kind::Struct | Kind::Map);
        let mut prev_end = open + 1;
        let mut children = Vec::with_capacity(vals.len());
        for (i, val) in vals.into_iter().enumerate() {
            let t = val.trim().get_ron();
            let vs = offset(s, t);
            let span = vs..vs + t.len();
            if keyed {
                // The key sits between the previous value (and its comma) and this value.
                let mut ks = skip_ws(s, prev_end, false);
                if s.as_bytes().get(ks) == Some(&b',') {
                    ks = skip_ws(s, ks + 1, false);
                }
                let ke = key_end(s, ks).min(span.start);
                let raw_key = &s[ks..ke];
                let unq = lex::unquote(raw_key);
                children.push(Child {
                    key: unq.clone().unwrap_or_else(|| raw_key.to_string()),
                    string_key: unq.is_some(),
                    key_span: ks..ke,
                    span: span.clone(),
                });
            } else {
                children.push(Child {
                    key: i.to_string(),
                    string_key: false,
                    key_span: 0..0,
                    span: span.clone(),
                });
            }
            prev_end = span.end;
        }
        Some(Container {
            kind,
            open,
            close,
            children,
        })
    }

    fn item_id(&self, span: &Range<usize>) -> Option<String> {
        // Almost always the `id` is among the first fields: read it without parsing the item (a
        // list of two thousand entities is searched by id on every edit).
        if let Some(id) = quick_id(&self.src[span.clone()]) {
            return Some(id);
        }
        let c = self.container_at(span)?;
        if c.kind != Kind::Struct {
            return None;
        }
        let id = c.children.iter().find(|c| c.key == "id")?;
        let t = &self.src[id.span.clone()];
        Some(lex::unquote(t).unwrap_or_else(|| t.to_string()))
    }

    /// Applies `edits` in order as one change: every one must still find the text it was made on,
    /// and the result is parsed **once**. Undoing or redoing a step of a thousand edits is one
    /// parse, not a thousand. Nothing changes if any edit is stale or the result does not parse.
    pub fn apply_edits(&mut self, edits: &[Edit]) -> Result<(), DocError> {
        let mut next = self.src.clone();
        for e in edits {
            let end = e.at + e.old.len();
            if next.get(e.at..end) != Some(e.old.as_str()) {
                return Err(DocError::Stale);
            }
            next.replace_range(e.at..end, &e.new);
        }
        parses(&next).map_err(DocError::WouldBreak)?;
        self.src = next;
        Ok(())
    }

    fn find_child(&self, c: &Container, seg: &Seg) -> Option<usize> {
        match (seg, c.kind) {
            (Seg::Key(k), Kind::Struct | Kind::Map) => c.children.iter().position(|c| &c.key == k),
            (Seg::Index(i), Kind::List | Kind::Tuple) => (*i < c.children.len()).then_some(*i),
            (Seg::Id(id), Kind::List) => c
                .children
                .iter()
                .position(|ch| self.item_id(&ch.span).as_deref() == Some(id.as_str())),
            _ => None,
        }
    }

    /// Walks `path` from the root: the span of the value, and its parent container with the
    /// child's index in it (`None` for the root).
    fn locate(&self, path: &[Seg]) -> Result<Located, DocError> {
        let mut cur = self.root_span();
        let mut parent = None;
        for (n, seg) in path.iter().enumerate() {
            let missing = || DocError::NoSuchPath(Path::from(path[..=n].to_vec()).to_string());
            let c = self.container_at(&cur).ok_or_else(missing)?;
            let i = self.find_child(&c, seg).ok_or_else(missing)?;
            cur = c.children[i].span.clone();
            parent = Some((c, i));
        }
        Ok((cur, parent))
    }

    /// The text of the value at `path`, as written.
    pub fn get(&self, path: &[Seg]) -> Option<&str> {
        self.locate(path).ok().map(|(s, _)| &self.src[s])
    }

    /// The value at `path` read as a `T` (a number, a string, a tuple, ...).
    pub fn get_as<T: serde::de::DeserializeOwned>(&self, path: &[Seg]) -> Option<T> {
        ron::from_str(self.get(path)?).ok()
    }

    /// Whether there is a value at `path`.
    pub fn contains(&self, path: &[Seg]) -> bool {
        self.locate(path).is_ok()
    }

    /// What the value at `path` is.
    pub fn kind_at(&self, path: &[Seg]) -> Result<Kind, DocError> {
        let (span, _) = self.locate(path)?;
        Ok(self.container_at(&span).map_or(Kind::Leaf, |c| c.kind))
    }

    /// The 1-based line where the value at `path` starts.
    pub fn line_at(&self, path: &[Seg]) -> Option<usize> {
        self.locate(path).ok().map(|(s, _)| self.line_of(s.start))
    }

    /// The rows under `path`, for a tree view: what the container is and each child with the
    /// step that addresses it. A leaf has none.
    pub fn entries(&self, path: &[Seg]) -> Result<(Kind, Vec<Entry>), DocError> {
        let (span, _) = self.locate(path)?;
        let Some(c) = self.container_at(&span) else {
            return Ok((Kind::Leaf, vec![]));
        };
        let rows = c
            .children
            .iter()
            .enumerate()
            .map(|(i, ch)| {
                let (seg, label) = match c.kind {
                    Kind::Struct | Kind::Map => (Seg::Key(ch.key.clone()), ch.key.clone()),
                    _ => match (c.kind == Kind::List)
                        .then(|| self.item_id(&ch.span))
                        .flatten()
                    {
                        Some(id) => (Seg::Id(id.clone()), id),
                        None => (Seg::Index(i), format!("#{i}")),
                    },
                };
                let child = self.container_at(&ch.span);
                Entry {
                    seg,
                    label,
                    kind: child.map_or(Kind::Leaf, |c| c.kind),
                    text: self.src[ch.span.clone()].to_string(),
                    span: ch.span.clone(),
                    line: self.line_of(ch.span.start),
                }
            })
            .collect();
        Ok((c.kind, rows))
    }

    // ---- editing ----

    /// Replaces the value at `path` (which must exist) by `value_ron`: one value, as RON text.
    pub fn set(&mut self, path: &[Seg], value_ron: &str) -> Result<Edit, DocError> {
        check_value(value_ron)?;
        let (span, _) = self.locate(path)?;
        self.apply(Splice {
            range: span,
            text: value_ron.to_string(),
        })
    }

    /// [`RonDoc::set`] with a serializable value.
    pub fn set_value<T: serde::Serialize>(
        &mut self,
        path: &[Seg],
        value: &T,
    ) -> Result<Edit, DocError> {
        let text = ron::to_string(value).map_err(|e| DocError::BadValue(e.to_string()))?;
        self.set(path, &text)
    }

    fn container_for_insert(
        &self,
        container: &[Seg],
        what: &'static str,
    ) -> Result<Container, DocError> {
        let (span, _) = self.locate(container)?;
        self.container_at(&span)
            .ok_or_else(|| DocError::NotContainer(Path::from(container.to_vec()).to_string(), what))
    }

    /// Sets `key` in the struct or map at `container`: replaces its value, or adds a line at the
    /// end. In a map the key is written as a string; in a struct it must be an identifier.
    pub fn set_entry(
        &mut self,
        container: &[Seg],
        key: &str,
        value_ron: &str,
    ) -> Result<Edit, DocError> {
        let c = self.container_for_insert(container, "a struct or a map")?;
        let key_ron = match c.kind {
            Kind::Struct => {
                if !is_ident(key) {
                    return Err(DocError::BadKey(key.into()));
                }
                key.to_string()
            }
            Kind::Map => lex::quote(key),
            _ => {
                return Err(DocError::NotContainer(
                    Path::from(container.to_vec()).to_string(),
                    "a struct or a map",
                ));
            }
        };
        self.set_entry_ron(container, &key_ron, key, value_ron)
    }

    /// [`RonDoc::set_entry`] for a **struct** field that is new: when the struct's last field
    /// shares its line with the closing `)`, the new field goes on a line of its own *above* that
    /// last field, so one line is added and no other line changes (appending would move the `)`
    /// and rewrite the line above). Field order in a struct has no meaning. A map, a field that
    /// exists, and every other layout go through [`RonDoc::set_entry`].
    ///
    /// `block` is the same value laid out over several lines (the lines after the first are
    /// indented relative to the field); it is used only when the field gets a line of its own.
    pub fn set_entry_tidy(
        &mut self,
        container: &[Seg],
        key: &str,
        value_ron: &str,
        block: Option<&str>,
    ) -> Result<Edit, DocError> {
        check_value(value_ron)?;
        let c = self.container_for_insert(container, "a struct or a map")?;
        if c.kind == Kind::Struct
            && is_ident(key)
            && !c.children.iter().any(|ch| ch.key == key)
            && let Some(sp) =
                insert_above_last(&self.src, self.eol, &c, key, block.unwrap_or(value_ron))
        {
            check_value(block.unwrap_or(value_ron))?;
            return self.apply(sp);
        }
        self.set_entry(container, key, value_ron)
    }

    /// [`RonDoc::set_entry`] for a map with a key that is not a string: `key_ron` is the key as
    /// RON text (`3`, `Foo(1)`), `name` what [`Child::key`] reads for it (the same text).
    pub fn set_entry_ron(
        &mut self,
        container: &[Seg],
        key_ron: &str,
        name: &str,
        value_ron: &str,
    ) -> Result<Edit, DocError> {
        check_value(value_ron)?;
        let c = self.container_for_insert(container, "a struct or a map")?;
        if !matches!(c.kind, Kind::Struct | Kind::Map) {
            return Err(DocError::NotContainer(
                Path::from(container.to_vec()).to_string(),
                "a struct or a map",
            ));
        }
        if let Some(ch) = c.children.iter().find(|ch| ch.key == name) {
            return self.apply(Splice {
                range: ch.span.clone(),
                text: value_ron.to_string(),
            });
        }
        let sp = insert_at_end(&self.src, self.eol, &c, &format!("{key_ron}: "), value_ron);
        self.apply(sp)
    }

    /// Appends `value_ron` to the list at `container`.
    pub fn push_item(&mut self, container: &[Seg], value_ron: &str) -> Result<Edit, DocError> {
        check_value(value_ron)?;
        let c = self.container_for_insert(container, "a list")?;
        if c.kind != Kind::List {
            return Err(DocError::NotContainer(
                Path::from(container.to_vec()).to_string(),
                "a list",
            ));
        }
        let sp = insert_at_end(&self.src, self.eol, &c, "", value_ron);
        self.apply(sp)
    }

    /// Inserts `value_ron` before item `index` of the list at `container` (at the end if `index`
    /// is past it).
    pub fn insert_item(
        &mut self,
        container: &[Seg],
        index: usize,
        value_ron: &str,
    ) -> Result<Edit, DocError> {
        check_value(value_ron)?;
        let c = self.container_for_insert(container, "a list")?;
        if c.kind != Kind::List {
            return Err(DocError::NotContainer(
                Path::from(container.to_vec()).to_string(),
                "a list",
            ));
        }
        let Some(before) = c.children.get(index) else {
            let sp = insert_at_end(&self.src, self.eol, &c, "", value_ron);
            return self.apply(sp);
        };
        let s = &self.src;
        let start = before.span.start;
        let ls = line_start(s, start);
        let sp = if s[ls..start].trim().is_empty() {
            // The item has its own line: the new one goes above it, with the same indent.
            Splice {
                range: ls..ls,
                text: format!("{}{value_ron},{}", &s[ls..start], self.eol),
            }
        } else {
            Splice {
                range: start..start,
                text: format!("{value_ron}, "),
            }
        };
        self.apply(sp)
    }

    /// Removes several children of **one** container (`children` are steps from `container`) with
    /// one parse and one validation, where [`RonDoc::remove`] in a loop parses the whole text each
    /// time. Returns the edits in the order they were applied (from the end of the text to the start,
    /// so each one's position is still right): applying their inverses in reverse order undoes
    /// them.
    pub fn remove_many(
        &mut self,
        container: &[Seg],
        children: &[Seg],
    ) -> Result<Vec<Edit>, DocError> {
        let (span, _) = self.locate(container)?;
        let missing = |p: &[Seg]| DocError::NoSuchPath(Path::from(p.to_vec()).to_string());
        let c = self.container_at(&span).ok_or_else(|| missing(container))?;
        if c.kind == Kind::Tuple {
            return Err(DocError::NotContainer(
                Path::from(container.to_vec()).to_string(),
                "a struct, a map or a list",
            ));
        }
        let mut ranges: Vec<Range<usize>> = Vec::with_capacity(children.len());
        for seg in children {
            let i = self.find_child(&c, seg).ok_or_else(|| {
                let mut p = container.to_vec();
                p.push(seg.clone());
                missing(&p)
            })?;
            let ch = &c.children[i];
            let start = if ch.key_span.is_empty() {
                ch.span.start
            } else {
                ch.key_span.start
            };
            ranges.push(remove_range(&self.src, start, ch.span.end));
        }
        ranges.sort_by_key(|r| std::cmp::Reverse(r.start));
        ranges.dedup();
        let mut next = self.src.clone();
        let mut edits = Vec::with_capacity(ranges.len());
        for r in &ranges {
            edits.push(Edit {
                at: r.start,
                old: next[r.clone()].to_string(),
                new: String::new(),
            });
            next.replace_range(r.clone(), "");
        }
        parses(&next).map_err(DocError::WouldBreak)?;
        self.src = next;
        Ok(edits)
    }

    /// Removes the struct field, map entry or list item at `path`: its line goes with it, and its
    /// trailing comment. (A comment on the lines above it stays.)
    pub fn remove(&mut self, path: &[Seg]) -> Result<Edit, DocError> {
        let (span, parent) = self.locate(path)?;
        let Some((c, i)) = parent else {
            return Err(DocError::NotContainer("the root".into(), "removable"));
        };
        if c.kind == Kind::Tuple {
            return Err(DocError::NotContainer(
                Path::from(path[..path.len() - 1].to_vec()).to_string(),
                "a struct, a map or a list",
            ));
        }
        let ch = &c.children[i];
        let start = if ch.key_span.is_empty() {
            span.start
        } else {
            ch.key_span.start
        };
        let mut range = remove_range(&self.src, start, span.end);
        // The last field of a struct written on a line, with no comma of its own: the comma after
        // the field before it goes too, and the space before the closing delimiter stays, so
        // taking back what was added gives the text it had.
        if i > 0 && i + 1 == c.children.len() {
            let p = skip_ws(&self.src, span.end, true);
            let prev = &c.children[i - 1];
            let between = &self.src[prev.span.end..start];
            if self.src.as_bytes().get(p) != Some(&b',')
                && between.trim() == ","
                && !between.contains('\n')
            {
                range = prev.span.end..span.end;
            }
        }
        self.apply(Splice {
            range,
            text: String::new(),
        })
    }
}

/// The end of the line of `pos`, before a `\r`.
fn line_end_trim(s: &str, pos: usize) -> usize {
    let e = line_end(s, pos);
    if e > pos && s.as_bytes()[e - 1] == b'\r' {
        e - 1
    } else {
        e
    }
}

/// For a multi-line struct whose last field starts its own line and shares it with the closing
/// delimiter: the splice that puts `entry` on a new line above that field.
fn insert_above_last(s: &str, eol: &str, c: &Container, key: &str, value: &str) -> Option<Splice> {
    let last = c.children.last()?;
    let first_start = if last.key_span.is_empty() {
        last.span.start
    } else {
        last.key_span.start
    };
    if !s[c.open..first_start].contains('\n') {
        return None;
    }
    let ls = line_start(s, first_start);
    let indent = &s[ls..first_start];
    if !indent.trim().is_empty() {
        return None; // the last field does not begin its own line
    }
    let end = line_end_trim(s, last.span.end).min(c.close);
    if !(end == c.close && !s[last.span.end..c.close].contains('\n')) {
        return None; // appending is already one line
    }
    // The lines of a multi-line value after the first follow the field's own indent.
    let mut entry = format!("{indent}{key}: ");
    for (n, line) in value.lines().enumerate() {
        if n > 0 {
            entry.push_str(eol);
            entry.push_str(indent);
        }
        entry.push_str(line);
    }
    Some(Splice {
        range: ls..ls,
        text: format!("{entry},{eol}"),
    })
}

/// Where and how to add `prefix + value` as the last child of `c`.
fn insert_at_end(s: &str, eol: &str, c: &Container, prefix: &str, value: &str) -> Splice {
    let (open, close) = (c.open, c.close);
    let entry = format!("{prefix}{value}");
    let Some(last) = c.children.last() else {
        let inner = &s[open + 1..close];
        if inner.contains('\n') {
            let ls = line_start(s, open);
            let base: String = s[ls..open]
                .chars()
                .take_while(|c| c.is_whitespace())
                .collect();
            return Splice {
                range: open + 1..open + 1,
                text: format!("{eol}{base}    {entry},"),
            };
        }
        return Splice {
            range: open + 1..close,
            text: format!(" {entry} "),
        };
    };
    let first_start = if last.key_span.is_empty() {
        last.span.start
    } else {
        last.key_span.start
    };
    let after_value = last.span.end;
    let p = skip_ws(s, after_value, true);
    let has_comma = s.as_bytes().get(p) == Some(&b',');
    let multiline = s[open..first_start].contains('\n');
    if multiline {
        let ls = line_start(s, first_start);
        let indent: String = s[ls..first_start]
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect();
        let end = line_end_trim(s, after_value).min(close);
        if end == close && !s[after_value..close].contains('\n') {
            // The last child shares its line with the closing delimiter: break the line.
            let at = if has_comma { p + 1 } else { after_value };
            let comma = if has_comma { "" } else { "," };
            return Splice {
                range: at..at,
                text: format!("{comma}{eol}{indent}{entry},"),
            };
        }
        if has_comma {
            Splice {
                range: end..end,
                text: format!("{eol}{indent}{entry},"),
            }
        } else {
            // `last` has no comma: add it, keep a trailing comment where it is, then the new line.
            Splice {
                range: after_value..end,
                text: format!(",{}{eol}{indent}{entry},", &s[after_value..end]),
            }
        }
    } else if has_comma {
        Splice {
            range: p + 1..p + 1,
            text: format!(" {entry},"),
        }
    } else {
        Splice {
            range: after_value..after_value,
            text: format!(", {entry}"),
        }
    }
}

/// The range to cut to delete a child that starts at `start` and whose value ends at `end`.
fn remove_range(s: &str, start: usize, end: usize) -> Range<usize> {
    let ls = line_start(s, start);
    let own_line = s[ls..start].trim().is_empty();
    let p = skip_ws(s, end, true);
    let mut e = if s.as_bytes().get(p) == Some(&b',') {
        p + 1
    } else {
        end
    };
    if own_line {
        let le = line_end(s, e);
        let rest = s[e..le].trim();
        if rest.is_empty() || rest.starts_with("//") {
            return ls..(le + 1).min(s.len());
        }
    }
    e = skip_ws(s, e, true);
    start..e
}

/// How many lines differ between `a` and `b`: `(removed, added)`, by a longest-common-subsequence
/// diff, so an inserted line counts once and a changed line counts as one of each.
pub fn diff_lines(a: &str, b: &str) -> (usize, usize) {
    let (la, lb): (Vec<_>, Vec<_>) = (a.lines().collect(), b.lines().collect());
    let (n, m) = (la.len(), lb.len());
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if la[i] == lb[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    (n - dp[0][0], m - dp[0][0])
}
