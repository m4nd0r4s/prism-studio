//! The patch algebra (proposal §1.4): addresses, patches, exposed parameters.
//!
//! A **patch** is a map from an **address** to an operation: `set` replaces the value at an
//! address, `unset` (a key deleted from the file) goes back to the parent's value, `add` makes an
//! entity the parent does not have, `remove` is a tombstone for an entity or a component the parent
//! has. This module is the data and the value-level work (setting a field inside a [`Value`]); the
//! chain walk is [`crate::resolve`]. Nothing here knows the file: [`crate::format`] reads and
//! prints it, so the SDM stays format-independent.
//!
//! # Addresses
//!
//! ```text
//!   crystal:CrystalLook.tint        entity `crystal`, component `CrystalLook`, field `tint`
//!   door.hinge:Hinge.angle          entity `hinge` inside the instance `door` (nested prefab)
//!   root:Transform.translation      the root of the prefab (what `at:` is sugar for)
//!   crystal:Glow                    a whole component (added when the parent has none)
//!   sparkles                        an entity (a `removed` entry)
//!   $tint                           an exposed parameter of the prefab
//!   :.damage                        the asset itself (an empty entity path): a data asset's field
//! ```

use std::fmt;

use crate::sdm::{SceneEntity, same_type};
use crate::value::Value;

/// The name of the root of a prefab in an address.
pub const ROOT: &str = "root";

/// What an address points at.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Address {
    /// `$name`: an exposed parameter.
    Param(String),
    /// `entity.path:Component.field.path`.
    Path {
        /// The ids from the prefab's root space down: the outer ones are nested instances.
        entity: Vec<String>,
        /// The component (a type path, short or full); `None` addresses the entity itself.
        component: Option<String>,
        /// The fields inside the component.
        field: Vec<String>,
    },
}

/// Why an address does not parse.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("`{text}` is not an address: {why}")]
pub struct AddressError {
    /// The text.
    pub text: String,
    /// What is wrong.
    pub why: &'static str,
}

impl Address {
    /// An address of a field of a component of an entity.
    pub fn field(entity: &[String], component: &str, field: &[String]) -> Address {
        Address::Path {
            entity: entity.to_vec(),
            component: Some(component.to_string()),
            field: field.to_vec(),
        }
    }

    /// An address of a whole component.
    pub fn component(entity: &[String], component: &str) -> Address {
        Address::field(entity, component, &[])
    }

    /// An address of a field of the asset itself (an empty entity path and component): what a data
    /// asset's `values:` and its `parent:` chain are written in (`:.damage`).
    pub fn asset_field(field: &[String]) -> Address {
        Address::Path {
            entity: Vec::new(),
            component: Some(String::new()),
            field: field.to_vec(),
        }
    }

    /// Whether the address is of the asset itself (`:.damage`), not of an entity in a scene.
    pub fn is_asset(&self) -> bool {
        matches!(self, Address::Path { entity, component: Some(c), .. } if entity.is_empty() && c.is_empty())
    }

    /// An address of an entity.
    pub fn entity(entity: &[String]) -> Address {
        Address::Path {
            entity: entity.to_vec(),
            component: None,
            field: Vec::new(),
        }
    }

    /// Reads `text`.
    pub fn parse(text: &str) -> Result<Address, AddressError> {
        let bad = |why| AddressError {
            text: text.to_string(),
            why,
        };
        if let Some(name) = text.strip_prefix('$') {
            if name.is_empty() {
                return Err(bad("a parameter has no name"));
            }
            return Ok(Address::Param(name.to_string()));
        }
        let (ent, rest) = match split_colon(text) {
            Some((a, b)) => (a, Some(b)),
            None => (text, None),
        };
        if ent.is_empty() && text.starts_with(':') {
            // `:.damage`: a field of the asset itself.
            let fields: Vec<String> = text[1..]
                .strip_prefix('.')
                .map(|r| r.split('.').map(str::to_string).collect())
                .unwrap_or_default();
            if text.len() > 1 && !text[1..].starts_with('.') {
                return Err(bad("an asset address is `:.field`"));
            }
            if fields.iter().any(String::is_empty) {
                return Err(bad("an empty field name"));
            }
            return Ok(Address::asset_field(&fields));
        }
        if ent.is_empty() {
            return Err(bad("no entity"));
        }
        let entity: Vec<String> = ent.split('.').map(str::to_string).collect();
        if entity.iter().any(String::is_empty) {
            return Err(bad("an empty entity id"));
        }
        let (component, field) = match rest {
            None => (None, Vec::new()),
            Some(r) => {
                let mut it = r.split('.');
                let comp = it.next().unwrap_or("");
                if comp.is_empty() {
                    return Err(bad("no component after `:`"));
                }
                let field: Vec<String> = it.map(str::to_string).collect();
                if field.iter().any(String::is_empty) {
                    return Err(bad("an empty field name"));
                }
                (Some(comp.to_string()), field)
            }
        };
        Ok(Address::Path {
            entity,
            component,
            field,
        })
    }

    /// The entity path (empty for a parameter).
    pub fn entity_path(&self) -> &[String] {
        match self {
            Address::Path { entity, .. } => entity,
            Address::Param(_) => &[],
        }
    }

    /// The component's type, if the address has one.
    pub fn component_name(&self) -> Option<&str> {
        match self {
            Address::Path { component, .. } => component.as_deref(),
            Address::Param(_) => None,
        }
    }

    /// The field path (empty for a whole component).
    pub fn field_path(&self) -> &[String] {
        match self {
            Address::Path { field, .. } => field,
            Address::Param(_) => &[],
        }
    }

    /// Whether the address points inside the root's `Transform` (what `at:` writes).
    pub fn is_placement(&self) -> bool {
        matches!(self, Address::Path { entity, component: Some(c), .. }
            if entity.len() == 1 && entity[0] == ROOT && same_type(c, "Transform"))
    }

    /// The address one level up: the component's address of a field.
    pub fn component_of(&self) -> Address {
        match self {
            Address::Path {
                entity, component, ..
            } => Address::Path {
                entity: entity.clone(),
                component: component.clone(),
                field: Vec::new(),
            },
            p => p.clone(),
        }
    }

    /// Whether `self` is `other` or something inside it (`a:C.x.y` is inside `a:C.x`, `a:C`, `a`).
    /// Component names match short against full.
    pub fn is_within(&self, other: &Address) -> bool {
        match (self, other) {
            (Address::Param(a), Address::Param(b)) => a == b,
            (
                Address::Path {
                    entity: ea,
                    component: ca,
                    field: fa,
                },
                Address::Path {
                    entity: eb,
                    component: cb,
                    field: fb,
                },
            ) => {
                if ea != eb {
                    return false;
                }
                match (ca, cb) {
                    (_, None) => true,
                    (None, Some(_)) => false,
                    (Some(ca), Some(cb)) => same_type(ca, cb) && fa.starts_with(fb),
                }
            }
            _ => false,
        }
    }

    /// Whether the two addresses name the same place (a component's short and full path match).
    pub fn same_place(&self, other: &Address) -> bool {
        self.is_within(other) && other.is_within(self)
    }

    /// The same address with `prefix` put in front of the entity path (an address inside a nested
    /// instance, seen from the outside).
    pub fn under(&self, prefix: &[String]) -> Address {
        match self {
            Address::Path {
                entity,
                component,
                field,
            } => Address::Path {
                entity: prefix.iter().chain(entity).cloned().collect(),
                component: component.clone(),
                field: field.clone(),
            },
            p => p.clone(),
        }
    }
}

/// Splits at the first `:` that is not part of `::`.
fn split_colon(s: &str) -> Option<(&str, &str)> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b':' {
            if b.get(i + 1) == Some(&b':') {
                i += 2;
                continue;
            }
            return Some((&s[..i], &s[i + 1..]));
        }
        i += 1;
    }
    None
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Address::Param(n) => write!(f, "${n}"),
            Address::Path {
                entity,
                component,
                field,
            } => {
                write!(f, "{}", entity.join("."))?;
                if let Some(c) = component {
                    write!(f, ":{c}")?;
                    for p in field {
                        write!(f, ".{p}")?;
                    }
                }
                Ok(())
            }
        }
    }
}

/// An exposed parameter of a prefab (§1.8): a named, typed, documented front panel bound to one or
/// more fields inside.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    /// The name (`tint`), addressed `$tint`.
    pub name: String,
    /// The type as the file names it (`Color`, `Float`).
    pub ty: String,
    /// A line for the Details panel.
    pub doc: Option<String>,
    /// A range for a number.
    pub range: Option<(f64, f64)>,
    /// A unit (`s`, `deg`).
    pub unit: Option<String>,
    /// The fields it sets.
    pub binds: Vec<Address>,
}

/// The patch an instance, a variant or a nested instance carries.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Patch {
    /// `set`: in file order (a later one wins).
    pub sets: Vec<(Address, Value)>,
    /// `add`: entities that the parent does not have (`parent: "root"` is the prefab's root).
    pub added: Vec<SceneEntity>,
    /// `remove`: tombstones for entities and components.
    pub removed: Vec<Address>,
}

impl Patch {
    /// How many lines of the file it is (a set, an added entity, a tombstone each).
    pub fn len(&self) -> usize {
        self.sets.len() + self.added.len() + self.removed.len()
    }

    /// Whether it changes nothing.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The value this patch sets at exactly this place (the last one if written twice).
    pub fn get(&self, addr: &Address) -> Option<&Value> {
        self.sets
            .iter()
            .rev()
            .find(|(a, _)| a.same_place(addr))
            .map(|(_, v)| v)
    }
}

// ---- values --------------------------------------------------------------------------------

/// Why a value could not be changed at a path.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct SetError(pub String);

/// Sets the field at `path` inside `value` to `new`, adding the struct fields that are missing. A
/// `()` ("all defaults") becomes a struct; a component that is a bare string is the shorthand of
/// `(asset: "...")` (a material or a mesh handle) and becomes one when a field is set inside it.
pub fn set_at(value: &mut Value, path: &[String], new: Value) -> Result<(), SetError> {
    let Some((first, rest)) = path.split_first() else {
        *value = new;
        return Ok(());
    };
    if let Value::Option(Some(inner)) = value {
        return set_at(inner, path, new);
    }
    if matches!(value, Value::Unit) {
        *value = Value::Struct(None, Vec::new());
    }
    if let Value::Str(s) = value {
        *value = Value::Struct(None, vec![("asset".into(), Value::Str(std::mem::take(s)))]);
    }
    match value {
        Value::Struct(_, fields) => {
            if let Some((_, v)) = fields.iter_mut().find(|(k, _)| k == first) {
                return set_at(v, rest, new);
            }
            let mut v = Value::Unit;
            set_at(&mut v, rest, new)?;
            fields.push((first.clone(), v));
            Ok(())
        }
        Value::Tuple(_, items) | Value::List(items) => {
            let i: usize = first
                .parse()
                .map_err(|_| SetError(format!("`{first}` is not a position")))?;
            match items.get_mut(i) {
                Some(v) => set_at(v, rest, new),
                None => Err(SetError(format!("there is no item {i}"))),
            }
        }
        Value::Map(entries) => {
            if let Some((_, v)) = entries.iter_mut().find(|(k, _)| k.as_str() == Some(first)) {
                return set_at(v, rest, new);
            }
            let mut v = Value::Unit;
            set_at(&mut v, rest, new)?;
            entries.push((Value::Str(first.clone()), v));
            Ok(())
        }
        other => Err(SetError(format!(
            "`{first}` is not a field of {}",
            other.to_ron()
        ))),
    }
}

/// Removes the field at `path` (a struct field or a map entry); `false` if it was not there.
pub fn remove_at(value: &mut Value, path: &[String]) -> bool {
    let Some((first, rest)) = path.split_first() else {
        return false;
    };
    if let Value::Option(Some(inner)) = value {
        return remove_at(inner, path);
    }
    match value {
        Value::Struct(_, fields) => {
            let Some(i) = fields.iter().position(|(k, _)| k == first) else {
                return false;
            };
            if rest.is_empty() {
                fields.remove(i);
                true
            } else {
                remove_at(&mut fields[i].1, rest)
            }
        }
        Value::Map(entries) => {
            let Some(i) = entries.iter().position(|(k, _)| k.as_str() == Some(first)) else {
                return false;
            };
            if rest.is_empty() {
                entries.remove(i);
                true
            } else {
                remove_at(&mut entries[i].1, rest)
            }
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Address {
        Address::parse(s).unwrap()
    }

    #[test]
    fn addresses_parse_and_print_the_proposals_forms() {
        for text in [
            "crystal:CrystalLook.tint",
            "door.hinge:Hinge.angle",
            "root:Transform.translation",
            "crystal:Glow",
            "sparkles",
            "$tint",
            "crystal:bevy_light::PointLight.color",
            ":.damage",
            ":.drop.chance",
            ":",
        ] {
            assert_eq!(a(text).to_string(), text, "{text}");
        }
        let p = a("crystal.lens:bevy_light::PointLight.shadow.depth");
        assert_eq!(p.entity_path(), ["crystal", "lens"]);
        assert_eq!(p.component_name(), Some("bevy_light::PointLight"));
        assert_eq!(p.field_path(), ["shadow", "depth"]);
        assert!(Address::parse("").is_err());
        assert!(Address::parse("a:").is_err());
        assert!(Address::parse("a..b:C").is_err());
        assert!(Address::parse("$").is_err());
        assert!(a(":.drop.chance").is_asset() && !a("a:C.x").is_asset());
        assert_eq!(a(":.drop.chance").field_path(), ["drop", "chance"]);
        assert!(a(":.drop.chance").is_within(&a(":.drop")) && a(":.drop").is_within(&a(":")));
        assert!(Address::parse(":damage").is_err() && Address::parse(":.").is_err());
        assert!(a("root:Transform.rotation").is_placement());
        assert!(!a("root:Light.x").is_placement() && !a("a:Transform.x").is_placement());
    }

    #[test]
    fn within_means_inside_and_component_names_match_short_and_full() {
        assert!(a("a:C.x.y").is_within(&a("a:C.x")));
        assert!(a("a:C.x").is_within(&a("a:C")));
        assert!(a("a:C").is_within(&a("a")));
        assert!(!a("a:C").is_within(&a("a:C.x")));
        assert!(!a("a:C").is_within(&a("b")));
        assert!(a("a:x::C.f").is_within(&a("a:C")));
        assert!(a("a:x::C.f").same_place(&a("a:C.f")));
        assert!(!a("a:D.f").same_place(&a("a:C.f")));
        assert!(a("$t").same_place(&a("$t")) && !a("$t").same_place(&a("$u")));
        assert_eq!(
            a("lens:C.f").under(&["crystal".into()]),
            a("crystal.lens:C.f")
        );
    }

    fn st(fields: &[(&str, Value)]) -> Value {
        Value::Struct(
            None,
            fields
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        )
    }

    fn p(s: &str) -> Vec<String> {
        s.split('.').map(str::to_string).collect()
    }

    #[test]
    fn set_at_replaces_and_adds_with_the_struct_around() {
        let mut v = st(&[("a", Value::Int(1))]);
        set_at(&mut v, &p("a"), Value::Int(2)).unwrap();
        set_at(&mut v, &p("b.c"), Value::Float(0.5)).unwrap();
        assert_eq!(v.to_ron(), "(a: 2, b: (c: 0.5))");
        // `()` is all defaults: it becomes the struct.
        let mut u = Value::Unit;
        set_at(&mut u, &p("x"), Value::Bool(true)).unwrap();
        assert_eq!(u.to_ron(), "(x: true)");
        // Whole value.
        set_at(&mut u, &[], Value::Int(3)).unwrap();
        assert_eq!(u, Value::Int(3));
        // A tuple position.
        let mut t = Value::Tuple(None, vec![Value::Float(1.0), Value::Float(2.0)]);
        set_at(&mut t, &p("1"), Value::Float(9.0)).unwrap();
        assert_eq!(t.to_ron(), "(1.0, 9.0)");
        assert!(set_at(&mut t, &p("5"), Value::Unit).is_err());
        assert!(set_at(&mut t, &p("x"), Value::Unit).is_err());
        // A scalar has no fields.
        let mut s = st(&[("a", Value::Int(1))]);
        assert!(set_at(&mut s, &p("a.b"), Value::Int(1)).is_err());
    }

    #[test]
    fn a_bare_string_component_is_the_shorthand_of_an_asset() {
        let mut m = Value::str("materials/crystal.mat.ron");
        set_at(&mut m, &p("instance.wetness"), Value::Float(0.35)).unwrap();
        assert_eq!(
            m.to_ron(),
            "(asset: \"materials/crystal.mat.ron\", instance: (wetness: 0.35))"
        );
    }

    #[test]
    fn remove_at_takes_a_field_out() {
        let mut v = st(&[("a", st(&[("b", Value::Int(1)), ("c", Value::Int(2))]))]);
        assert!(remove_at(&mut v, &p("a.b")));
        assert_eq!(v.to_ron(), "(a: (c: 2))");
        assert!(!remove_at(&mut v, &p("a.zzz")));
        assert!(!remove_at(&mut v, &[]));
    }
}
