//! Paths: how an edit says which value it means.

use std::fmt;
use std::ops::Deref;
use std::str::FromStr;

/// One step of a [`Path`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Seg {
    /// A struct field or a map key. A string key is written without its quotes and unescaped
    /// (`"crystal:Pulse.period"` is `Key("crystal:Pulse.period")`); any other key is its text.
    Key(String),
    /// A list item that is a struct with `id: "<this>"`.
    Id(String),
    /// A list item (or tuple element) by position.
    Index(usize),
}

impl Seg {
    /// `Key`.
    pub fn key(s: impl Into<String>) -> Self {
        Seg::Key(s.into())
    }
    /// `Id`.
    pub fn id(s: impl Into<String>) -> Self {
        Seg::Id(s.into())
    }
}

impl fmt::Display for Seg {
    /// The text form of a step (see [`Path`]).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn esc(s: &str) -> String {
            s.replace('~', "~0").replace('/', "~1")
        }
        match self {
            Seg::Key(k) if k.starts_with(['@', '#', '=']) => write!(f, "={}", esc(k)),
            Seg::Key(k) => f.write_str(&esc(k)),
            Seg::Id(i) => write!(f, "@{}", esc(i)),
            Seg::Index(n) => write!(f, "#{n}"),
        }
    }
}

/// A sequence of [`Seg`]s from the root of the document.
///
/// The text form is a slash-separated pointer: `entities/@sun/components/DirectionalLight/illuminance`.
/// `@sun` is a list item by `id`, `#3` a list item by position, `=@odd` a key that begins with
/// `@`, `#` or `=` (the `=` is dropped), and `~1` and `~0` stand for `/` and `~` inside a step. A
/// leading `/` is allowed; the empty text is the root.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Path(Vec<Seg>);

impl Path {
    /// The root.
    pub fn root() -> Self {
        Self::default()
    }

    /// `self` with one more step.
    pub fn join(&self, seg: Seg) -> Path {
        let mut v = self.0.clone();
        v.push(seg);
        Path(v)
    }

    /// The path without its last step (`None` for the root).
    pub fn parent(&self) -> Option<Path> {
        (!self.0.is_empty()).then(|| Path(self.0[..self.0.len() - 1].to_vec()))
    }

    /// The steps.
    pub fn segs(&self) -> &[Seg] {
        &self.0
    }
}

impl Deref for Path {
    type Target = [Seg];
    fn deref(&self) -> &[Seg] {
        &self.0
    }
}

impl From<Vec<Seg>> for Path {
    fn from(v: Vec<Seg>) -> Self {
        Path(v)
    }
}

impl FromIterator<Seg> for Path {
    fn from_iter<I: IntoIterator<Item = Seg>>(i: I) -> Self {
        Path(i.into_iter().collect())
    }
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, s) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str("/")?;
            }
            write!(f, "{s}")?;
        }
        Ok(())
    }
}

/// A path text that does not read.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("bad path `{0}`: {1}")]
pub struct PathError(pub String, pub &'static str);

impl FromStr for Path {
    type Err = PathError;

    fn from_str(s: &str) -> Result<Self, PathError> {
        let s = s.strip_prefix('/').unwrap_or(s);
        if s.is_empty() {
            return Ok(Path::root());
        }
        let unesc = |t: &str| t.replace("~1", "/").replace("~0", "~");
        let mut out = Vec::new();
        for part in s.split('/') {
            if part.is_empty() {
                return Err(PathError(s.into(), "an empty step"));
            }
            let seg = if let Some(rest) = part.strip_prefix('=') {
                Seg::Key(unesc(rest))
            } else if let Some(rest) = part.strip_prefix('@') {
                Seg::Id(unesc(rest))
            } else if let Some(rest) = part.strip_prefix('#') {
                Seg::Index(
                    rest.parse()
                        .map_err(|_| PathError(s.into(), "`#` needs a number"))?,
                )
            } else {
                Seg::Key(unesc(part))
            };
            out.push(seg);
        }
        Ok(Path(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_form_round_trips() {
        for text in [
            "",
            "name",
            "entities/@door_hall/overrides/leaf:Door.open_angle",
            "list/#12/x",
            "a~1b/c~0d",
            "=@odd/==x/=#y",
        ] {
            let p: Path = text.parse().unwrap();
            assert_eq!(p.to_string(), text, "{text}");
        }
        assert_eq!("/a/b".parse::<Path>().unwrap().to_string(), "a/b");
    }

    #[test]
    fn bad_paths_are_errors() {
        assert!("a//b".parse::<Path>().is_err());
        assert!("#x".parse::<Path>().is_err());
    }

    #[test]
    fn join_and_parent() {
        let p: Path = "a/b".parse().unwrap();
        assert_eq!(p.join(Seg::Index(2)).to_string(), "a/b/#2");
        assert_eq!(p.parent().unwrap().to_string(), "a");
        assert!(Path::root().parent().is_none());
    }
}
