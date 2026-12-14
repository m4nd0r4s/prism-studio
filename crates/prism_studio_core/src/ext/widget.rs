//! The `ui` module of an extension (K2): the builders of Gobo's UI module (G3), producing a
//! **widget tree** the Studio draws in a panel.
//!
//! The functions and their signatures are the game's (`ui::column(props, kids)`, `ui::button(label,
//! props)`, ...): a script that builds a panel here builds the same tree for a game. `Widget` is a
//! handle (`{ h: int }`) into the arena of the call; the tree is taken out when the panel's build
//! function returns it. Props are `key: value` pairs separated by `;` (`gap: 8; padding: 12`).

use std::collections::BTreeMap;

/// What a widget is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Panel,
    Column,
    Row,
    Scroll,
    Text,
    Image,
    Button,
    Slider,
    Toggle,
    Progress,
    List,
    TextInput,
}

/// A node of a built tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Widget {
    pub kind: Kind,
    /// The text: a label, the content, an image path.
    pub text: String,
    /// `key: value` props.
    pub props: BTreeMap<String, String>,
    pub kids: Vec<Widget>,
}

impl Widget {
    /// A prop.
    pub fn prop(&self, k: &str) -> Option<&str> {
        self.props.get(k).map(String::as_str)
    }

    /// A numeric prop.
    pub fn num(&self, k: &str) -> Option<f32> {
        self.prop(k).and_then(|v| v.trim().parse().ok())
    }

    /// The widget's id (`id` prop), or `""`.
    pub fn id(&self) -> &str {
        self.prop("id").unwrap_or("")
    }

    /// Every widget of the tree, parents first.
    pub fn walk<'a>(&'a self, out: &mut Vec<&'a Widget>) {
        out.push(self);
        for k in &self.kids {
            k.walk(out);
        }
    }

    /// The widget with this `id`.
    pub fn find(&self, id: &str) -> Option<&Widget> {
        if self.id() == id && !id.is_empty() {
            return Some(self);
        }
        self.kids.iter().find_map(|k| k.find(id))
    }

    /// A short fingerprint of the tree's shape and text, to tell when a panel must be rebuilt.
    pub fn fingerprint(&self) -> u64 {
        use std::hash::{DefaultHasher, Hasher};
        let mut h = DefaultHasher::new();
        self.hash_into(&mut h);
        h.finish()
    }

    /// Like [`fingerprint`](Self::fingerprint) but blind to the value a slider, a switch or a text
    /// field shows: those keep their own value while the user edits them, so a change of nothing
    /// but that value must not rebuild the panel under their hand.
    pub fn structure_fingerprint(&self) -> u64 {
        use std::hash::{DefaultHasher, Hasher};
        let mut h = DefaultHasher::new();
        self.hash_with(&mut h, false);
        h.finish()
    }

    fn hash_into(&self, h: &mut impl std::hash::Hasher) {
        self.hash_with(h, true);
    }

    fn hash_with(&self, h: &mut impl std::hash::Hasher, values: bool) {
        use std::hash::Hash;
        self.kind.hash(h);
        self.text.hash(h);
        let input = matches!(self.kind, Kind::Slider | Kind::Toggle | Kind::TextInput);
        for (k, v) in &self.props {
            if !values && input && matches!(k.as_str(), "value" | "on") {
                continue;
            }
            k.hash(h);
            v.hash(h);
        }
        for k in &self.kids {
            k.hash_with(h, values);
        }
    }
}

/// Parses `key: value; key: value`. A value may hold `:` (a colour is `#aabbcc`); only the first
/// `:` of a pair splits it.
pub fn parse_props(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for pair in text.split(';') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        match pair.split_once(':') {
            Some((k, v)) => {
                out.insert(k.trim().to_string(), v.trim().to_string());
            }
            None => {
                out.insert(pair.to_string(), "true".to_string());
            }
        }
    }
    out
}

/// A colour: `#rrggbb`, `#rrggbbaa`, or a name. Returns sRGB components 0..=1.
pub fn parse_color(text: &str) -> Option<[f32; 4]> {
    let t = text.trim();
    if let Some(hex) = t.strip_prefix('#') {
        let n = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
        return match hex.len() {
            6 => Some([
                f32::from(n(0)?) / 255.0,
                f32::from(n(2)?) / 255.0,
                f32::from(n(4)?) / 255.0,
                1.0,
            ]),
            8 => Some([
                f32::from(n(0)?) / 255.0,
                f32::from(n(2)?) / 255.0,
                f32::from(n(4)?) / 255.0,
                f32::from(n(6)?) / 255.0,
            ]),
            _ => None,
        };
    }
    Some(match t {
        "white" => [1.0, 1.0, 1.0, 1.0],
        "black" => [0.0, 0.0, 0.0, 1.0],
        "red" => [1.0, 0.25, 0.25, 1.0],
        "green" => [0.3, 0.9, 0.4, 1.0],
        "blue" => [0.3, 0.55, 1.0, 1.0],
        "yellow" => [1.0, 0.85, 0.25, 1.0],
        "orange" => [1.0, 0.6, 0.2, 1.0],
        "cyan" => [0.3, 0.9, 0.95, 1.0],
        "magenta" => [0.95, 0.35, 0.9, 1.0],
        "gray" | "grey" => [0.6, 0.6, 0.6, 1.0],
        _ => return None,
    })
}

/// The arena the builders of one call write into.
#[derive(Debug, Default)]
pub struct Arena {
    nodes: Vec<Widget>,
    /// The children of each node, by handle (a builder gets handles, the tree is made at the end).
    kids: Vec<Vec<i64>>,
}

impl Arena {
    /// Empties the arena (a new build).
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.kids.clear();
    }

    /// Adds a node; returns its handle.
    pub fn add(
        &mut self,
        kind: Kind,
        text: &str,
        props: &str,
        kids: &[i64],
    ) -> Result<i64, String> {
        for k in kids {
            if *k < 0 || *k as usize >= self.nodes.len() {
                return Err(format!("{k} is not a widget of this build"));
            }
        }
        if self.nodes.len() > 20_000 {
            return Err("a panel may have at most 20000 widgets".into());
        }
        self.nodes.push(Widget {
            kind,
            text: text.to_string(),
            props: parse_props(props),
            kids: Vec::new(),
        });
        self.kids.push(kids.to_vec());
        Ok(self.nodes.len() as i64 - 1)
    }

    /// The tree rooted at `h`.
    pub fn tree(&self, h: i64) -> Option<Widget> {
        let n = self.nodes.get(usize::try_from(h).ok()?)?;
        let mut w = n.clone();
        w.kids = self.kids[h as usize]
            .iter()
            .filter_map(|k| self.tree(*k))
            .collect();
        Some(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn props_split_on_the_first_colon_and_colours_parse() {
        let p = parse_props("gap: 8; background: #112233; id: a:b ;flag");
        assert_eq!(p["gap"], "8");
        assert_eq!(p["background"], "#112233");
        assert_eq!(p["id"], "a:b");
        assert_eq!(p["flag"], "true");
        assert_eq!(parse_color("#ff0000"), Some([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(parse_color("nope"), None);
    }

    #[test]
    fn a_tree_is_built_from_handles() {
        let mut a = Arena::default();
        let t = a.add(Kind::Text, "hi", "", &[]).unwrap();
        let b = a
            .add(Kind::Button, "Go", "id: go; on_click: run", &[])
            .unwrap();
        let root = a.add(Kind::Column, "", "gap: 4", &[t, b]).unwrap();
        let w = a.tree(root).unwrap();
        assert_eq!(w.kids.len(), 2);
        assert_eq!(w.find("go").unwrap().prop("on_click"), Some("run"));
        assert!(a.add(Kind::Row, "", "", &[99]).is_err());
        assert_eq!(w.fingerprint(), a.tree(root).unwrap().fingerprint());
    }
}
