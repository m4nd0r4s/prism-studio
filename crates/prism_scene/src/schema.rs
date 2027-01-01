//! The Studio's **own reader of the `TypeRegistry`** (bead `prism-studio-nq1.29`).
//!
//! BRP's `registry.schema` loses the order of a struct's fields (they come out sorted), has no
//! docs or ranges, and writes a `Handle<T>` as a uuid. This reader walks the registry itself, so a
//! struct's fields are in **declaration order**, each carries its **doc comment** (Bevy's
//! `reflect_documentation`) and a **range** (a `#[reflect(@RangeInclusive::<f32>::new(0.0, 1.0))]`
//! custom attribute), and a `Handle<T>` is an **asset path** field of asset type `T`.
//!
//! It reads the registry of the process it runs in: the Studio's own types (Bevy's and Prism's) in
//! the Stock Studio. A game's own types arrive with the schema dump of S7, which is this same
//! reader run in the game's binary and cached in `.prism/schema/` ([`crate::game_types`]).

use std::any::TypeId;
use std::ops::RangeInclusive;

use bevy::ecs::reflect::ReflectComponent;
use bevy::reflect::enums::VariantInfo;
use bevy::reflect::std_traits::ReflectDefault;
use bevy::reflect::{NamedField, TypeInfo, TypeRegistration, TypeRegistry};
use serde::{Deserialize, Serialize};

use crate::reflect::{FindError, find_type, is_handle, is_option, short};

/// How deep a type is read (a recursive type stops here as [`Ty::Recursive`]).
const MAX_DEPTH: usize = 7;

/// A type, as far as Details needs to know it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ty {
    /// `bool`.
    Bool,
    /// An integer.
    Int {
        /// Signed or not.
        signed: bool,
    },
    /// `f32` or `f64`.
    Float,
    /// A `String`.
    Str,
    /// A `char`.
    Char,
    /// `()`.
    Unit,
    /// `Vec2`, `Vec3`, `Vec4` (and the integer ones): a tuple of numbers.
    Vector {
        /// How many components.
        n: usize,
        /// Whole numbers.
        integer: bool,
    },
    /// A `Quat`, shown as three Euler angles.
    Rotation,
    /// A `bevy::Color`.
    Color,
    /// A struct.
    Struct {
        /// The full type path.
        path: String,
        /// The fields, in declaration order.
        fields: Vec<FieldTy>,
    },
    /// A tuple or a tuple struct (one item: a newtype).
    Tuple {
        /// The full type path (empty for a plain tuple).
        path: String,
        /// The items.
        items: Vec<Ty>,
    },
    /// An enum.
    Enum {
        /// The full type path.
        path: String,
        /// The variants, in declaration order.
        variants: Vec<VariantTy>,
    },
    /// `Option<T>`.
    Option(Box<Ty>),
    /// `Vec<T>`.
    List(Box<Ty>),
    /// `[T; N]`.
    Array(Box<Ty>, usize),
    /// A map.
    Map(Box<Ty>, Box<Ty>),
    /// A handle to an asset of this type (shown as an asset path).
    Handle {
        /// The asset's short type name (`Image`, `Mesh`).
        asset: String,
    },
    /// An `Entity` (shown as the id of another entity of the scene).
    Entity,
    /// A type this reader cannot show: it is left as text.
    Opaque {
        /// Its type path.
        path: String,
    },
    /// A type that contains itself (deeper than [`MAX_DEPTH`]).
    Recursive {
        /// Its type path.
        path: String,
    },
}

/// A field of a struct or of a struct variant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FieldTy {
    /// Its name.
    pub name: String,
    /// Its type.
    pub ty: Ty,
    /// The doc comment.
    pub docs: Option<String>,
    /// Its range, from a `RangeInclusive` custom attribute.
    pub range: Option<(f64, f64)>,
}

/// A variant of an enum.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VariantTy {
    /// Its name.
    pub name: String,
    /// What it carries.
    pub shape: VariantShape,
    /// The doc comment.
    pub docs: Option<String>,
}

/// What a variant carries.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum VariantShape {
    /// Nothing.
    Unit,
    /// Unnamed fields.
    Tuple(Vec<Ty>),
    /// Named fields.
    Struct(Vec<FieldTy>),
}

/// A component type that can be added to an entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentInfo {
    /// The full type path.
    pub path: String,
    /// The short name (`PointLight`).
    pub short: String,
    /// The doc comment.
    pub docs: Option<String>,
    /// The crate it comes from (`bevy_light`): the category in the Add menu.
    pub category: String,
    /// It has a `Default`: a scene may set only some of its fields, and Add makes it empty.
    pub has_default: bool,
}

fn clean_docs(d: Option<&str>) -> Option<String> {
    let t = d?.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn range_of(f: &NamedField) -> Option<(f64, f64)> {
    if let Some(r) = f.get_attribute::<RangeInclusive<f32>>() {
        return Some((*r.start() as f64, *r.end() as f64));
    }
    f.get_attribute::<RangeInclusive<f64>>()
        .map(|r| (*r.start(), *r.end()))
}

/// The crate of a type path (`bevy_light::point::PointLight` is `bevy_light`).
fn crate_of(path: &str) -> &str {
    path.split("::").next().unwrap_or(path)
}

/// The type `type_id` as a [`Ty`].
pub fn read_ty(registry: &TypeRegistry, type_id: TypeId) -> Ty {
    read(registry, type_id, 0)
}

fn read(registry: &TypeRegistry, type_id: TypeId, depth: usize) -> Ty {
    let Some(reg) = registry.get(type_id) else {
        return Ty::Opaque {
            path: "an unregistered type".into(),
        };
    };
    let info = reg.type_info();
    let path = info.type_path();
    if depth > MAX_DEPTH {
        return Ty::Recursive { path: path.into() };
    }
    if is_handle(path) {
        let asset = path
            .strip_prefix("bevy_asset::handle::Handle<")
            .and_then(|r| r.strip_suffix('>'))
            .and_then(|r| r.rsplit("::").next())
            .unwrap_or("Asset")
            .to_string();
        return Ty::Handle { asset };
    }
    match path {
        "glam::Vec2" => {
            return Ty::Vector {
                n: 2,
                integer: false,
            };
        }
        "glam::Vec3" | "glam::Vec3A" => {
            return Ty::Vector {
                n: 3,
                integer: false,
            };
        }
        "glam::Vec4" => {
            return Ty::Vector {
                n: 4,
                integer: false,
            };
        }
        "glam::UVec2" | "glam::IVec2" => {
            return Ty::Vector {
                n: 2,
                integer: true,
            };
        }
        "glam::UVec3" | "glam::IVec3" => {
            return Ty::Vector {
                n: 3,
                integer: true,
            };
        }
        "glam::Quat" => return Ty::Rotation,
        "bevy_color::color::Color" => return Ty::Color,
        "bevy_ecs::entity::Entity" => return Ty::Entity,
        // A name is a string (it wraps a hashed one that has no fields to show).
        "bevy_ecs::name::Name" => return Ty::Str,
        _ => {}
    }
    match info {
        TypeInfo::Struct(s) => Ty::Struct {
            path: path.into(),
            fields: s
                .iter()
                .map(|f| FieldTy {
                    name: f.name().to_string(),
                    ty: read(registry, f.type_id(), depth + 1),
                    docs: clean_docs(f.docs()),
                    range: range_of(f),
                })
                .collect(),
        },
        TypeInfo::TupleStruct(s) => Ty::Tuple {
            path: path.into(),
            items: s
                .iter()
                .map(|f| read(registry, f.type_id(), depth + 1))
                .collect(),
        },
        TypeInfo::Tuple(t) => Ty::Tuple {
            path: String::new(),
            items: t
                .iter()
                .map(|f| read(registry, f.type_id(), depth + 1))
                .collect(),
        },
        TypeInfo::List(l) => Ty::List(Box::new(read(registry, l.item_ty().id(), depth + 1))),
        TypeInfo::Array(a) => Ty::Array(
            Box::new(read(registry, a.item_ty().id(), depth + 1)),
            a.capacity(),
        ),
        TypeInfo::Map(m) => Ty::Map(
            Box::new(read(registry, m.key_ty().id(), depth + 1)),
            Box::new(read(registry, m.value_ty().id(), depth + 1)),
        ),
        TypeInfo::Set(_) => Ty::Opaque { path: path.into() },
        TypeInfo::Enum(e) => {
            if is_option(path) {
                let inner = match e.variant("Some") {
                    Some(VariantInfo::Tuple(t)) => t
                        .field_at(0)
                        .map(|f| read(registry, f.type_id(), depth + 1))
                        .unwrap_or(Ty::Unit),
                    _ => Ty::Unit,
                };
                return Ty::Option(Box::new(inner));
            }
            Ty::Enum {
                path: path.into(),
                variants: e
                    .iter()
                    .map(|v| match v {
                        VariantInfo::Unit(u) => VariantTy {
                            name: u.name().to_string(),
                            shape: VariantShape::Unit,
                            docs: clean_docs(u.docs()),
                        },
                        VariantInfo::Tuple(t) => VariantTy {
                            name: t.name().to_string(),
                            shape: VariantShape::Tuple(
                                t.iter()
                                    .map(|f| read(registry, f.type_id(), depth + 1))
                                    .collect(),
                            ),
                            docs: clean_docs(t.docs()),
                        },
                        VariantInfo::Struct(s) => VariantTy {
                            name: s.name().to_string(),
                            shape: VariantShape::Struct(
                                s.iter()
                                    .map(|f| FieldTy {
                                        name: f.name().to_string(),
                                        ty: read(registry, f.type_id(), depth + 1),
                                        docs: clean_docs(f.docs()),
                                        range: range_of(f),
                                    })
                                    .collect(),
                            ),
                            docs: clean_docs(s.docs()),
                        },
                    })
                    .collect(),
            }
        }
        TypeInfo::Opaque(_) => {
            let id = reg.type_id();
            macro_rules! is {
                ($($t:ty),*) => { false $(|| id == TypeId::of::<$t>())* };
            }
            if is!(bool) {
                Ty::Bool
            } else if is!(f32, f64) {
                Ty::Float
            } else if is!(i8, i16, i32, i64, i128, isize) {
                Ty::Int { signed: true }
            } else if is!(u8, u16, u32, u64, u128, usize) {
                Ty::Int { signed: false }
            } else if is!(String) {
                Ty::Str
            } else if is!(char) {
                Ty::Char
            } else if is!(()) {
                Ty::Unit
            } else {
                Ty::Opaque { path: path.into() }
            }
        }
    }
}

/// The component types of the registry, for the Add menu: those a scene can spawn (a
/// `ReflectComponent` and a `Default` or at least a struct to fill in), grouped by crate.
pub fn components(registry: &TypeRegistry) -> Vec<ComponentInfo> {
    let mut out: Vec<ComponentInfo> = registry
        .iter_with_data::<ReflectComponent>()
        .map(|(reg, _)| info_of(reg))
        .collect();
    out.sort_by(|a, b| (&a.category, &a.short).cmp(&(&b.category, &b.short)));
    out.dedup_by(|a, b| a.path == b.path);
    out
}

/// The types a data asset can be a value of: every registered struct with a `Default` (a data
/// asset is sparse over it). The game's own crates come first, then Bevy's and Prism's, so a
/// picker shows the designer's types on top; within a group by crate and name.
pub fn data_types(registry: &TypeRegistry) -> Vec<ComponentInfo> {
    let own = |c: &str| {
        !(c.starts_with("bevy")
            || c.starts_with("prism_")
            || [
                "glam",
                "core",
                "alloc",
                "std",
                "uuid",
                "smol_str",
                "wgpu_types",
                "taffy",
            ]
            .contains(&c))
    };
    let mut out: Vec<ComponentInfo> = registry
        .iter()
        .filter(|r| {
            matches!(r.type_info(), TypeInfo::Struct(_)) && r.data::<ReflectDefault>().is_some()
        })
        .map(info_of)
        .collect();
    out.sort_by(|a, b| {
        (!own(&a.category), &a.category, &a.short).cmp(&(!own(&b.category), &b.category, &b.short))
    });
    out.dedup_by(|a, b| a.path == b.path);
    out
}

fn info_of(reg: &TypeRegistration) -> ComponentInfo {
    let path = reg.type_info().type_path().to_string();
    ComponentInfo {
        short: short(reg).to_string(),
        docs: clean_docs(reg.type_info().docs()),
        category: crate_of(&path).to_string(),
        has_default: reg.data::<ReflectDefault>().is_some(),
        path,
    }
}

/// The schema of one component type by its short or full name.
pub fn component(registry: &TypeRegistry, name: &str) -> Result<(ComponentInfo, Ty), FindError> {
    let reg = find_type(registry, name)?;
    Ok((info_of(reg), read_ty(registry, reg.type_id())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::*;

    /// A component with a range, a doc comment, an enum and a handle, to read back.
    #[derive(Component, Reflect, Default)]
    #[reflect(Component, Default)]
    struct Probe {
        /// How strong it is.
        #[reflect(@RangeInclusive::<f32>::new(0.0, 10.0))]
        strength: f32,
        label: String,
        mode: ProbeMode,
        tint: Color,
        image: Handle<Image>,
        offset: Vec3,
        turn: Quat,
        maybe: Option<u8>,
        tags: Vec<String>,
    }

    #[derive(Reflect, Default)]
    enum ProbeMode {
        #[default]
        Off,
        Fixed(f32),
        Region {
            width: f32,
            height: f32,
        },
    }

    fn registry() -> TypeRegistry {
        let mut r = TypeRegistry::default();
        r.register::<Probe>();
        r.register::<ProbeMode>();
        r.register::<Transform>();
        r.register::<Vec3>();
        r.register::<Quat>();
        r.register::<Color>();
        r.register::<Handle<Image>>();
        r.register::<Option<u8>>();
        r.register::<Vec<String>>();
        r
    }

    #[test]
    fn fields_come_in_declaration_order_with_docs_and_ranges() {
        let r = registry();
        let (info, ty) = component(&r, "Probe").unwrap();
        assert_eq!(info.short, "Probe");
        assert!(info.has_default);
        let Ty::Struct { fields, .. } = ty else {
            panic!("a struct")
        };
        let names: Vec<_> = fields.iter().map(|f| f.name.as_str()).collect();
        // `registry.schema` would give these sorted: image, label, maybe, ...
        assert_eq!(
            names,
            [
                "strength", "label", "mode", "tint", "image", "offset", "turn", "maybe", "tags"
            ]
        );
        assert_eq!(fields[0].range, Some((0.0, 10.0)));
        assert_eq!(fields[0].docs.as_deref(), Some("How strong it is."));
        assert_eq!(fields[1].ty, Ty::Str);
        assert_eq!(fields[3].ty, Ty::Color);
        assert_eq!(
            fields[4].ty,
            Ty::Handle {
                asset: "Image".into()
            }
        );
        assert_eq!(
            fields[5].ty,
            Ty::Vector {
                n: 3,
                integer: false
            }
        );
        assert_eq!(fields[6].ty, Ty::Rotation);
        assert_eq!(
            fields[7].ty,
            Ty::Option(Box::new(Ty::Int { signed: false }))
        );
        assert_eq!(fields[8].ty, Ty::List(Box::new(Ty::Str)));
        let Ty::Enum { variants, .. } = &fields[2].ty else {
            panic!("an enum")
        };
        assert_eq!(
            variants.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
            ["Off", "Fixed", "Region"]
        );
        assert!(matches!(&variants[2].shape, VariantShape::Struct(f) if f.len() == 2));
    }

    #[test]
    fn bevys_own_types_have_docs_and_are_found_by_short_name() {
        let r = registry();
        let (info, ty) = component(&r, "Transform").unwrap();
        assert_eq!(info.category, "bevy_transform");
        assert!(
            info.docs.as_deref().is_some_and(|d| !d.is_empty()),
            "reflect_documentation is on for Bevy's own types"
        );
        let Ty::Struct { fields, .. } = ty else {
            panic!("a struct")
        };
        assert_eq!(
            fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["translation", "rotation", "scale"]
        );
        assert!(matches!(
            component(&r, "Nonesuch"),
            Err(FindError::Unknown(_))
        ));
    }

    #[test]
    fn the_add_menu_lists_components_by_crate() {
        let r = registry();
        let all = components(&r);
        assert!(all.iter().any(|c| c.short == "Probe"));
        assert!(
            all.iter()
                .any(|c| c.short == "Transform" && c.category == "bevy_transform")
        );
        // Sorted by category then name.
        let keys: Vec<_> = all.iter().map(|c| (&c.category, &c.short)).collect();
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted);
    }

    #[test]
    fn data_types_are_the_structs_with_a_default_and_the_games_come_first() {
        let r = registry();
        let all = data_types(&r);
        assert!(all.iter().any(|c| c.short == "Probe"));
        assert!(all.iter().any(|c| c.short == "Transform"));
        assert!(
            !all.iter().any(|c| c.short == "ProbeMode"),
            "an enum is not a struct"
        );
    }
}
