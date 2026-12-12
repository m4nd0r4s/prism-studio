//! Data assets (Studio session S9, proposal §1.7): a typed, inheritable bag of configuration.
//!
//! ```ron
//! // assets/data/weapons/ember_staff.data.ron
//! (
//!     version: 1,
//!     type: "WeaponStats",                         // a reflected Rust type
//!     parent: "data/weapons/staff_base.data.ron",  // optional: inherits what this file does not say
//!     values: ( damage: 14.0, cooldown: 0.8 ),     // sparse: only what differs from the parent
//! )
//! ```
//!
//! A data asset is the **same patch** an instance carries (§1.4): `values` is a sparse struct whose
//! fields are addressed `:.damage` (an [`Address`] with an empty entity path: "the asset itself"),
//! each link of the `parent:` chain is a [`Layer`] and [`source_of`](crate::resolve::source_of)
//! tells a field *Overridden* (this file sets it), *Inherited* (an ancestor does) or *Default* (the
//! type's own default). Nothing here needs a type registry, so it ships in games: the schema
//! (`schema`, `validate`, behind the `bevy` feature) only adds controls and checks.
//!
//! What cannot be applied is **kept in the file and reported** ([`DataProblem`]), as for scenes: a
//! parent that is gone, a loop, a parent of another type.

use std::collections::HashMap;
use std::sync::Arc;

use crate::patch::Address;
use crate::resolve::{Layer, Src};
use crate::sdm::same_type;
use crate::value::{ParseError, Value, quote};

/// The format version this code writes and reads.
pub const VERSION: u32 = 1;

/// A data asset, as the file says it (before the parent is taken into account).
#[derive(Clone, Debug, PartialEq)]
pub struct DataAsset {
    /// The format version.
    pub version: u32,
    /// The type it is a value of (`WeaponStats`, short or full path). `None` for a child that
    /// leaves it to its parent.
    pub ty: Option<String>,
    /// The asset it inherits from (an asset path).
    pub parent: Option<String>,
    /// What it sets: a sparse struct (`()` is "nothing").
    pub values: Value,
    /// Fields of the file this reader does not know (kept, reported).
    pub unknown: Vec<String>,
}

impl DataAsset {
    /// The fields it sets, as addresses (`:.damage`), each leaf of the sparse struct once.
    pub fn sets(&self) -> Vec<Address> {
        let mut out = Vec::new();
        leaves(&self.values, &mut Vec::new(), &mut out);
        out
    }
}

/// The paths of the leaves of a sparse struct (a struct inside is walked, anything else is a leaf).
fn leaves(v: &Value, at: &mut Vec<String>, out: &mut Vec<Address>) {
    match v {
        Value::Struct(_, fields) if !fields.is_empty() => {
            for (k, f) in fields {
                at.push(k.clone());
                leaves(f, at, out);
                at.pop();
            }
        }
        _ if at.is_empty() => {}
        _ => out.push(Address::asset_field(at)),
    }
}

/// Why a data asset could not be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DataError {
    /// The text is not valid RON.
    #[error("{0}")]
    Syntax(ParseError),
    /// It is RON, but not a data asset.
    #[error("not a data asset: {0}")]
    Shape(String),
}

/// Reads a data asset from the text of a `.data.ron` file.
pub fn read(text: &str) -> Result<DataAsset, DataError> {
    let root = Value::parse(text).map_err(DataError::Syntax)?;
    let Value::Struct(_, fields) = &root else {
        return Err(DataError::Shape("the file is not a struct".into()));
    };
    let mut asset = DataAsset {
        version: VERSION,
        ty: None,
        parent: None,
        values: Value::Unit,
        unknown: Vec::new(),
    };
    for (k, v) in fields {
        match k.as_str() {
            "version" => match v {
                Value::Int(n) if *n >= 0 => asset.version = *n as u32,
                _ => return Err(DataError::Shape("`version` is not a number".into())),
            },
            "type" => match v.as_str() {
                Some(t) if !t.trim().is_empty() => asset.ty = Some(t.to_string()),
                _ => return Err(DataError::Shape("`type` is not a type name".into())),
            },
            "parent" => match v.as_str() {
                Some(p) => asset.parent = Some(p.to_string()),
                None => return Err(DataError::Shape("`parent` is not an asset path".into())),
            },
            "values" => match v {
                Value::Unit | Value::Struct(..) => asset.values = v.clone(),
                _ => {
                    return Err(DataError::Shape(
                        "`values` is not a struct (`( field: value )`)".into(),
                    ));
                }
            },
            other => asset.unknown.push(other.to_string()),
        }
    }
    Ok(asset)
}

/// A new data asset of type `ty` that says nothing yet.
pub fn template(ty: &str) -> String {
    format!(
        "// A data asset: the values of the type `{ty}`. Only what differs from its defaults is written.\n\
         (\n    version: {VERSION},\n    type: {},\n    values: (),\n)\n",
        quote(ty)
    )
}

/// A new data asset that inherits `parent` and says nothing yet (every value is the parent's).
pub fn child_template(ty: &str, parent: &str) -> String {
    format!(
        "// A data asset of `{ty}` that inherits `parent`: it writes only what it changes.\n\
         (\n    version: {VERSION},\n    type: {},\n    parent: {},\n    values: (),\n)\n",
        quote(ty),
        quote(parent)
    )
}

// ---- reading the chain ------------------------------------------------------------------------

/// Where data assets come from (the project's files, the Studio's open documents, a test).
pub trait DataLoader {
    /// The data asset at an asset path, or why it cannot be had.
    fn load(&self, path: &str) -> Result<Arc<DataAsset>, String>;
}

/// Data assets in memory (tests, benches).
#[derive(Default)]
pub struct MemDataLoader {
    assets: HashMap<String, Result<Arc<DataAsset>, String>>,
}

impl MemDataLoader {
    /// An empty loader.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an asset read from text; text that does not read is kept as the reason.
    pub fn add(&mut self, path: &str, text: &str) -> &mut Self {
        let r = read(text).map(Arc::new).map_err(|e| e.to_string());
        self.assets.insert(path.to_string(), r);
        self
    }
}

impl DataLoader for MemDataLoader {
    fn load(&self, path: &str) -> Result<Arc<DataAsset>, String> {
        self.assets
            .get(path)
            .cloned()
            .unwrap_or_else(|| Err(format!("{path} is not in the project")))
    }
}

/// What went wrong with a data asset. Nothing is lost: the file keeps what it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataProblem {
    /// Neither the asset nor any ancestor says which type it is.
    NoType,
    /// The parent is not there or does not read.
    ParentMissing {
        /// The path the file names.
        parent: String,
        /// Why.
        why: String,
        /// The file that names it (`None`: the asset itself).
        in_file: Option<String>,
    },
    /// The parents loop back.
    Cycle {
        /// The paths, from the asset to the one that closes the loop.
        chain: Vec<String>,
    },
    /// A file of the chain says another type than the one below it.
    TypeMismatch {
        /// The file (`None`: the asset itself).
        file: Option<String>,
        /// The type the chain has so far.
        expected: String,
        /// The type this file says.
        found: String,
    },
    /// A field of the file that is not part of the format.
    UnknownField {
        /// The file (`None`: the asset itself).
        file: Option<String>,
        /// The field.
        field: String,
    },
}

impl std::fmt::Display for DataProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DataProblem::NoType => write!(f, "no `type:` (neither here nor in a parent)"),
            DataProblem::ParentMissing {
                parent,
                why,
                in_file,
            } => match in_file {
                None => write!(f, "the parent `{parent}` cannot be used: {why}"),
                Some(file) => write!(
                    f,
                    "{file} inherits from `{parent}`, which cannot be used: {why}"
                ),
            },
            DataProblem::Cycle { chain } => {
                write!(f, "the parents loop: {}", chain.join(" \u{2192} "))
            }
            DataProblem::TypeMismatch {
                file,
                expected,
                found,
            } => match file {
                Some(file) => write!(
                    f,
                    "{file} is a `{found}`, but what it inherits from is a `{expected}`"
                ),
                None => write!(
                    f,
                    "this is a `{found}`, but its parent is a `{expected}`: a child has its parent's type"
                ),
            },
            DataProblem::UnknownField { file, field } => match file {
                Some(file) => write!(f, "{file} has an unknown field `{field}`"),
                None => write!(
                    f,
                    "unknown field `{field}` (the format has version, type, parent, values)"
                ),
            },
        }
    }
}

/// A data asset with its chain resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    /// The type of the asset: the base-most that says one.
    pub ty: Option<String>,
    /// The ancestors' paths, base-most first (the asset's own path is not in it).
    pub chain: Vec<String>,
    /// What each link sets, base-most first; the asset itself is last, as [`Src::Top`]. These are
    /// the layers [`source_of`](crate::resolve::source_of) reads.
    pub layers: Vec<Layer>,
    /// The merged values: what the game reads.
    pub value: Value,
    /// What went wrong.
    pub problems: Vec<DataProblem>,
    /// Every file the resolution read (the ancestors), so a change to one resolves again.
    pub deps: Vec<String>,
}

impl Resolved {
    /// The addresses of every field some link sets, the asset's own first.
    pub fn effective_addresses(&self) -> Vec<Address> {
        let mut all: Vec<Address> = Vec::new();
        for l in self.layers.iter().rev() {
            leaves(&l.value, &mut Vec::new(), &mut all);
        }
        let mut out: Vec<Address> = Vec::new();
        for a in all {
            if !out.contains(&a) {
                out.push(a);
            }
        }
        out
    }

    /// The path of the nearest ancestor that sets `path`, when the asset itself does not.
    pub fn inherited_from(&self, path: &[String]) -> Option<&str> {
        match crate::resolve::source_of(&self.layers, path) {
            crate::resolve::Source::Inherited(p) => {
                self.chain.iter().find(|c| **c == p).map(String::as_str)
            }
            _ => None,
        }
    }
}

/// Puts `over` on top of `base`: a struct inside a struct is merged field by field, anything else
/// (a number, a list, a map, an enum) is replaced whole.
pub fn merge(base: &mut Value, over: &Value) {
    match (base, over) {
        (_, Value::Unit) => {}
        (Value::Struct(_, bf), Value::Struct(_, of)) => {
            for (k, v) in of {
                match bf.iter_mut().find(|(bk, _)| bk == k) {
                    Some((_, b)) => merge(b, v),
                    None => bf.push((k.clone(), v.clone())),
                }
            }
        }
        (b, o) => *b = o.clone(),
    }
}

/// Resolves the asset at `host_path` (which the loader may not have: `host` is what the caller
/// holds, saved or not) through its `parent:` chain.
pub fn resolve(host: &DataAsset, host_path: &str, loader: &dyn DataLoader) -> Resolved {
    let mut problems = Vec::new();
    for f in &host.unknown {
        problems.push(DataProblem::UnknownField {
            file: None,
            field: f.clone(),
        });
    }
    // Walk up: the nearest ancestor first.
    let mut ancestors: Vec<(String, Arc<DataAsset>)> = Vec::new();
    let mut seen = vec![host_path.to_string()];
    let mut next = host.parent.clone();
    let mut named_by: Option<String> = None;
    while let Some(p) = next.take() {
        if seen.contains(&p) {
            let mut chain = seen.clone();
            chain.push(p);
            problems.push(DataProblem::Cycle { chain });
            break;
        }
        match loader.load(&p) {
            Ok(a) => {
                seen.push(p.clone());
                next = a.parent.clone();
                named_by = Some(p.clone());
                ancestors.push((p, a));
            }
            Err(why) => {
                problems.push(DataProblem::ParentMissing {
                    parent: p,
                    why,
                    in_file: named_by.clone(),
                });
                break;
            }
        }
        if ancestors.len() > 64 {
            break;
        }
    }
    ancestors.reverse();
    let mut ty: Option<String> = None;
    let mut layers = Vec::new();
    let mut value = Value::Unit;
    let mut chain = Vec::new();
    for (path, a) in &ancestors {
        for f in &a.unknown {
            problems.push(DataProblem::UnknownField {
                file: Some(path.clone()),
                field: f.clone(),
            });
        }
        check_type(&mut ty, a.ty.as_deref(), Some(path), &mut problems);
        layers.push(Layer {
            src: Src::File(path.clone()),
            value: a.values.clone(),
        });
        merge(&mut value, &a.values);
        chain.push(path.clone());
    }
    check_type(&mut ty, host.ty.as_deref(), None, &mut problems);
    layers.push(Layer {
        src: Src::Top,
        value: host.values.clone(),
    });
    merge(&mut value, &host.values);
    if ty.is_none() {
        problems.push(DataProblem::NoType);
    }
    Resolved {
        ty,
        deps: chain.clone(),
        chain,
        layers,
        value,
        problems,
    }
}

fn check_type(
    ty: &mut Option<String>,
    found: Option<&str>,
    file: Option<&String>,
    problems: &mut Vec<DataProblem>,
) {
    let Some(found) = found else { return };
    match ty {
        None => *ty = Some(found.to_string()),
        Some(have) if !same_type(have, found) => problems.push(DataProblem::TypeMismatch {
            file: file.cloned(),
            expected: have.clone(),
            found: found.to_string(),
        }),
        Some(_) => {}
    }
}

/// Whether making `host_path` inherit from `parent` would close a loop: `parent` reaches
/// `host_path` through its own parents.
pub fn would_cycle(host_path: &str, parent: &str, loader: &dyn DataLoader) -> bool {
    let mut seen = vec![host_path.to_string()];
    let mut next = Some(parent.to_string());
    while let Some(p) = next.take() {
        if seen.contains(&p) {
            return true;
        }
        seen.push(p.clone());
        next = loader.load(&p).ok().and_then(|a| a.parent.clone());
        if seen.len() > 128 {
            return true;
        }
    }
    false
}

// ---- validation ------------------------------------------------------------------------------

/// How serious an [`Issue`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Worth knowing.
    Info,
    /// Suspicious: the game still loads it.
    Warning,
    /// The game cannot load it as it is.
    Error,
}

/// One thing the schema finds wrong in the values of one file.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    /// Where, as the struct fields from `values` down (a list item or a map key stops the path).
    pub path: Vec<String>,
    /// A stable id of the kind (`data/unknown-field`).
    pub code: &'static str,
    /// How serious.
    pub severity: Severity,
    /// What is wrong, one line.
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = r#"// base
(
    version: 1,
    type: "WeaponStats",
    values: ( damage: 10.0, cooldown: 1.0, drop: ( chance: 0.1, count: 2 ), tags: ["a"] ),
)
"#;
    const CHILD: &str = r#"(
    type: "WeaponStats",
    parent: "data/base.data.ron",
    values: ( damage: 14.0, drop: ( chance: 0.5 ) ),
)
"#;

    fn p(s: &str) -> Vec<String> {
        s.split('.').map(str::to_string).collect()
    }

    fn loader() -> MemDataLoader {
        let mut l = MemDataLoader::new();
        l.add("data/base.data.ron", BASE);
        l.add("data/child.data.ron", CHILD);
        l
    }

    #[test]
    fn a_file_reads_and_the_template_round_trips() {
        let a = read(BASE).unwrap();
        assert_eq!(a.ty.as_deref(), Some("WeaponStats"));
        assert_eq!(a.parent, None);
        assert_eq!(a.values.field("damage"), Some(&Value::Float(10.0)));
        let t = read(&template("game::WeaponStats")).unwrap();
        assert_eq!(t.ty.as_deref(), Some("game::WeaponStats"));
        assert_eq!(t.values, Value::Unit);
        let c = read(&child_template("WeaponStats", "data/base.data.ron")).unwrap();
        assert_eq!(c.parent.as_deref(), Some("data/base.data.ron"));
        assert!(matches!(read("(values: 3)"), Err(DataError::Shape(_))));
        assert!(matches!(read("(values: ("), Err(DataError::Syntax(_))));
        assert!(matches!(read("[1]"), Err(DataError::Shape(_))));
    }

    #[test]
    fn a_child_merges_over_its_parent_field_by_field() {
        let l = loader();
        let child = read(CHILD).unwrap();
        let r = resolve(&child, "data/child.data.ron", &l);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        assert_eq!(r.chain, ["data/base.data.ron"]);
        assert_eq!(r.ty.as_deref(), Some("WeaponStats"));
        let v = &r.value;
        assert_eq!(v.at(&p("damage")), Some(&Value::Float(14.0)));
        assert_eq!(v.at(&p("cooldown")), Some(&Value::Float(1.0)));
        assert_eq!(v.at(&p("drop.chance")), Some(&Value::Float(0.5)));
        assert_eq!(v.at(&p("drop.count")), Some(&Value::Int(2)));
        assert_eq!(r.layers.len(), 2);
    }

    #[test]
    fn every_field_has_a_source_from_the_same_layers_an_instance_uses() {
        use crate::resolve::{Source, below_top, source_of};
        let l = loader();
        let r = resolve(&read(CHILD).unwrap(), "data/child.data.ron", &l);
        assert_eq!(source_of(&r.layers, &p("damage")), Source::Overridden);
        assert_eq!(source_of(&r.layers, &p("drop.chance")), Source::Overridden);
        assert_eq!(
            source_of(&r.layers, &p("cooldown")),
            Source::Inherited("data/base.data.ron".into())
        );
        assert_eq!(
            source_of(&r.layers, &p("drop.count")),
            Source::Inherited("data/base.data.ron".into())
        );
        assert_eq!(source_of(&r.layers, &p("nothing")), Source::Default);
        // a revert gives the parent's value
        assert_eq!(below_top(&r.layers, &p("damage")), Some(Value::Float(10.0)));
        assert_eq!(r.inherited_from(&p("cooldown")), Some("data/base.data.ron"));
        assert_eq!(r.inherited_from(&p("damage")), None);
        // the addresses are the proposal's `:.field`
        let own = read(CHILD).unwrap().sets();
        assert_eq!(
            own.iter().map(ToString::to_string).collect::<Vec<_>>(),
            [":.damage", ":.drop.chance"]
        );
        assert_eq!(r.effective_addresses().len(), 5);
    }

    #[test]
    fn three_levels_and_a_list_that_is_replaced_whole() {
        let mut l = loader();
        l.add(
            "data/grand.data.ron",
            "(parent: \"data/child.data.ron\", values: ( tags: [\"b\", \"c\"], drop: (count: 9) ))",
        );
        let g = l.load("data/grand.data.ron").unwrap();
        let r = resolve(&g, "data/grand.data.ron", &l);
        assert_eq!(r.chain, ["data/base.data.ron", "data/child.data.ron"]);
        assert_eq!(r.value.at(&p("damage")), Some(&Value::Float(14.0)));
        assert_eq!(r.value.at(&p("drop.count")), Some(&Value::Int(9)));
        assert_eq!(r.value.at(&p("drop.chance")), Some(&Value::Float(0.5)));
        assert_eq!(
            r.value.at(&p("tags")),
            Some(&Value::List(vec![Value::str("b"), Value::str("c")]))
        );
        assert_eq!(
            r.ty.as_deref(),
            Some("WeaponStats"),
            "a child may leave the type out"
        );
        assert!(r.problems.is_empty());
    }

    #[test]
    fn problems_are_kept_and_reported_never_dropped() {
        let mut l = loader();
        l.add(
            "data/lone.data.ron",
            "(parent: \"data/gone.data.ron\", values: (x: 1))",
        );
        l.add(
            "data/a.data.ron",
            "(type: \"T\", parent: \"data/b.data.ron\")",
        );
        l.add(
            "data/b.data.ron",
            "(type: \"T\", parent: \"data/a.data.ron\")",
        );
        l.add(
            "data/other.data.ron",
            "(type: \"Other\", parent: \"data/base.data.ron\", wat: 1)",
        );
        let lone = l.load("data/lone.data.ron").unwrap();
        let r = resolve(&lone, "data/lone.data.ron", &l);
        assert!(
            matches!(&r.problems[0], DataProblem::ParentMissing { parent, in_file: None, .. } if parent == "data/gone.data.ron")
        );
        assert!(r.problems.contains(&DataProblem::NoType));
        assert_eq!(
            r.value.field("x"),
            Some(&Value::Int(1)),
            "its own values still resolve"
        );
        let a = l.load("data/a.data.ron").unwrap();
        let r = resolve(&a, "data/a.data.ron", &l);
        assert!(
            matches!(&r.problems[0], DataProblem::Cycle { chain } if chain == &["data/a.data.ron", "data/b.data.ron", "data/a.data.ron"])
        );
        let other = l.load("data/other.data.ron").unwrap();
        let r = resolve(&other, "data/other.data.ron", &l);
        assert!(r.problems.iter().any(|p| matches!(p, DataProblem::TypeMismatch { file: None, expected, found } if expected == "WeaponStats" && found == "Other")));
        assert!(
            r.problems
                .iter()
                .any(|p| matches!(p, DataProblem::UnknownField { field, .. } if field == "wat"))
        );
        assert!(!r.problems[0].to_string().is_empty());
    }

    #[test]
    fn a_loop_is_found_before_it_is_made() {
        let l = loader();
        assert!(would_cycle("data/base.data.ron", "data/child.data.ron", &l));
        assert!(would_cycle("data/base.data.ron", "data/base.data.ron", &l));
        assert!(!would_cycle(
            "data/child.data.ron",
            "data/base.data.ron",
            &l
        ));
    }

    #[test]
    fn merging_is_by_field_and_replaces_everything_else() {
        let mut b = Value::parse("(a: 1, s: (x: 1, y: 2), l: [1, 2], e: Fixed(1.0))").unwrap();
        merge(
            &mut b,
            &Value::parse("(s: (y: 5, z: 6), l: [9], e: Off)").unwrap(),
        );
        assert_eq!(b.to_ron(), "(a: 1, s: (x: 1, y: 5, z: 6), l: [9], e: Off)");
        let mut u = Value::Unit;
        merge(&mut u, &Value::parse("(a: 1)").unwrap());
        assert_eq!(u.to_ron(), "(a: 1)");
        merge(&mut u, &Value::Unit);
        assert_eq!(u.to_ron(), "(a: 1)");
    }
}
