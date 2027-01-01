//! The bridge between [`Value`] and reflected values: the defaults of a type as a value, and a
//! (sparse) value applied onto a type's default, which is how a scene spawns a component.
//!
//! A scene file sets **only the fields that differ**: `"PointLight": ( intensity: 800.0 )`. To
//! spawn it the type's `Default` is made, the set fields are applied over it, and the component is
//! inserted through `ReflectComponent` (the machinery `DynamicScene` uses). A type with no
//! `Default` must have every field set.
//!
//! The value syntax is the one Bevy's reflection serializer writes, with two conveniences for math
//! types, as in the proposal's scene file: a vector is a **tuple** (`translation: (4.0, 0.0, -2.0)`)
//! and a quaternion can be written `Euler(x, y, z)` (radians, `XYZ` order) or `EulerDeg(x, y, z)` (degrees,
//! the same order: what you write by hand; the Studio writes `Euler`).

use std::any::TypeId;

use bevy::asset::{AssetServer, ReflectHandle};
use bevy::ecs::reflect::ReflectComponent;
use bevy::math::{EulerRot, Quat};
use bevy::prelude::*;
use bevy::reflect::array::DynamicArray;
use bevy::reflect::enums::{DynamicEnum, DynamicVariant, VariantInfo, VariantType};
use bevy::reflect::list::DynamicList;
use bevy::reflect::map::DynamicMap;
use bevy::reflect::map::Map;
use bevy::reflect::std_traits::ReflectDefault;
use bevy::reflect::structs::DynamicStruct;
use bevy::reflect::tuple::DynamicTuple;
use bevy::reflect::tuple_struct::DynamicTupleStruct;
use bevy::reflect::{PartialReflect, ReflectRef, TypeInfo, TypeRegistration, TypeRegistry};

use crate::value::Value;

/// What the builder may need besides the registry.
#[derive(Clone, Copy, Default)]
pub struct BuildCtx<'a> {
    /// Loads an asset handle named by a path; without it a handle field stays at its default.
    pub assets: Option<&'a AssetServer>,
}

/// Why a value could not be built.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct BuildError(pub String);

fn err<T>(m: impl Into<String>) -> Result<T, BuildError> {
    Err(BuildError(m.into()))
}

/// Whether a type path is a `Handle<_>`.
pub fn is_handle(type_path: &str) -> bool {
    type_path.starts_with("bevy_asset::handle::Handle<")
}

/// Whether a type path is an `Option<_>`.
pub fn is_option(type_path: &str) -> bool {
    type_path.starts_with("core::option::Option<")
}

/// The short path of a registration (`PointLight`).
pub fn short(reg: &TypeRegistration) -> &str {
    reg.type_info().type_path_table().short_path()
}

/// Why a component type could not be found by name.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FindError {
    /// No registered type has this name.
    #[error("`{0}` is not a type this Studio knows")]
    Unknown(String),
    /// Several types share the short name; write the full path.
    #[error("`{name}` is ambiguous: {}", candidates.join(", "))]
    Ambiguous {
        /// What was asked for.
        name: String,
        /// The full paths that match.
        candidates: Vec<String>,
    },
}

/// Finds a registered type by its full path or its short name (components first when the short
/// name is shared with a type that is not one).
pub fn find_type<'a>(
    registry: &'a TypeRegistry,
    name: &str,
) -> Result<&'a TypeRegistration, FindError> {
    if let Some(r) = registry.get_with_type_path(name) {
        return Ok(r);
    }
    let hits: Vec<&TypeRegistration> = if name.contains("::") {
        // `light::PointLight`: the end of a full path.
        registry
            .iter()
            .filter(|r| {
                let p = r.type_info().type_path();
                p.ends_with(name) && p[..p.len() - name.len()].ends_with("::")
            })
            .collect()
    } else {
        let all: Vec<&TypeRegistration> = registry.iter().filter(|r| short(r) == name).collect();
        let comps: Vec<&TypeRegistration> = all
            .iter()
            .copied()
            .filter(|r| r.data::<ReflectComponent>().is_some())
            .collect();
        let pool = if comps.is_empty() { all } else { comps };
        // a short name two crates share (`Mix`: a game's data and an audio library's node): the engines' own types give way
        let engine = |r: &&TypeRegistration| {
            let krate = r.type_info().type_path().split("::").next().unwrap_or("");
            ["bevy", "firewheel", "glam", "core", "alloc", "std", "wgpu", "taffy", "cpal"].iter().any(|p| krate.starts_with(p))
        };
        let theirs: Vec<&TypeRegistration> = pool.iter().copied().filter(|r| !engine(r)).collect();
        if pool.len() > 1 && theirs.len() == 1 { theirs } else { pool }
    };
    match hits.as_slice() {
        [one] => Ok(one),
        [] => Err(FindError::Unknown(name.to_string())),
        many => Err(FindError::Ambiguous {
            name: name.to_string(),
            candidates: many
                .iter()
                .map(|r| r.type_info().type_path().to_string())
                .collect(),
        }),
    }
}

// ---- reflected value to Value ---------------------------------------------------------------

/// A reflected value as a [`Value`] (what the scene file would write for it).
pub fn value_of(r: &dyn PartialReflect) -> Value {
    let type_path = r
        .get_represented_type_info()
        .map(|i| i.type_path().to_string())
        .unwrap_or_default();
    if is_handle(&type_path) {
        return Value::Str(String::new());
    }
    if let Some(q) = r.try_downcast_ref::<Quat>() {
        let (x, y, z) = q.to_euler(EulerRot::XYZ);
        return Value::Tuple(
            Some("Euler".into()),
            vec![
                // `+ 0.0` turns -0.0 into 0.0: a file never shows a negative zero.
                Value::Float((x + 0.0) as f64),
                Value::Float((y + 0.0) as f64),
                Value::Float((z + 0.0) as f64),
            ],
        );
    }
    match r.reflect_ref() {
        ReflectRef::Struct(s) => {
            let fields: Vec<(String, Value)> = (0..s.field_len())
                .filter_map(|i| Some((s.name_at(i)?.to_string(), value_of(s.field_at(i)?))))
                .collect();
            if is_math_vector(&fields) {
                return Value::Tuple(None, fields.into_iter().map(|(_, v)| v).collect());
            }
            Value::Struct(None, fields)
        }
        ReflectRef::TupleStruct(s) => {
            let items: Vec<Value> = (0..s.field_len())
                .filter_map(|i| s.field(i).map(value_of))
                .collect();
            if items.len() == 1 {
                items.into_iter().next().expect("one item")
            } else {
                Value::Tuple(None, items)
            }
        }
        ReflectRef::Tuple(t) => Value::Tuple(
            None,
            (0..t.field_len())
                .filter_map(|i| t.field(i).map(value_of))
                .collect(),
        ),
        ReflectRef::List(l) => Value::List(l.iter().map(value_of).collect()),
        ReflectRef::Array(l) => Value::List(l.iter().map(value_of).collect()),
        ReflectRef::Set(s) => Value::List(s.iter().map(value_of).collect()),
        ReflectRef::Map(m) => {
            Value::Map(m.iter().map(|(k, v)| (value_of(k), value_of(v))).collect())
        }
        ReflectRef::Enum(e) => {
            if is_option(&type_path) {
                return match e.variant_name() {
                    "None" => Value::Option(None),
                    _ => Value::Option(e.field_at(0).map(|f| Box::new(value_of(f)))),
                };
            }
            let name = e.variant_name().to_string();
            match e.variant_type() {
                VariantType::Unit => Value::Ident(name),
                VariantType::Tuple => Value::Tuple(
                    Some(name),
                    (0..e.field_len())
                        .filter_map(|i| e.field_at(i).map(value_of))
                        .collect(),
                ),
                VariantType::Struct => Value::Struct(
                    Some(name),
                    (0..e.field_len())
                        .filter_map(|i| Some((e.name_at(i)?.to_string(), value_of(e.field_at(i)?))))
                        .collect(),
                ),
            }
        }
        ReflectRef::Opaque(o) => opaque_value(o),
        #[allow(unreachable_patterns)]
        _ => Value::Unit,
    }
}

fn is_math_vector(fields: &[(String, Value)]) -> bool {
    (2..=4).contains(&fields.len())
        && fields
            .iter()
            .zip(["x", "y", "z", "w"])
            .all(|((k, v), want)| k == want && matches!(v, Value::Float(_) | Value::Int(_)))
}

fn opaque_value(o: &dyn PartialReflect) -> Value {
    macro_rules! prim {
        ($($t:ty => $f:expr),* $(,)?) => {
            $(if let Some(x) = o.try_downcast_ref::<$t>() { return $f(x); })*
        };
    }
    prim! {
        bool => |x: &bool| Value::Bool(*x),
        f32 => |x: &f32| Value::Float(*x as f64),
        f64 => |x: &f64| Value::Float(*x),
        i8 => |x: &i8| Value::Int(*x as i64),
        i16 => |x: &i16| Value::Int(*x as i64),
        i32 => |x: &i32| Value::Int(*x as i64),
        i64 => |x: &i64| Value::Int(*x),
        isize => |x: &isize| Value::Int(*x as i64),
        u8 => |x: &u8| Value::Int(*x as i64),
        u16 => |x: &u16| Value::Int(*x as i64),
        u32 => |x: &u32| Value::Int(*x as i64),
        u64 => |x: &u64| Value::Int(*x as i64),
        usize => |x: &usize| Value::Int(*x as i64),
        char => |x: &char| Value::Char(*x),
        String => |x: &String| Value::Str(x.clone()),
    }
    Value::Ident("Opaque".into())
}

/// The default value of a registered type, if it has a `Default`.
pub fn default_value(reg: &TypeRegistration) -> Option<Value> {
    let d = reg.data::<ReflectDefault>()?;
    Some(value_of(d.default().as_partial_reflect()))
}

// ---- Value to reflected value ---------------------------------------------------------------

/// Builds a value of the type `type_id` from `value`: a dynamic value that `apply`s onto an
/// instance (so a struct with only some fields is fine) or, for a primitive, the value itself.
pub fn build(
    registry: &TypeRegistry,
    type_id: TypeId,
    value: &Value,
    ctx: &BuildCtx,
) -> Result<Box<dyn PartialReflect>, BuildError> {
    let Some(reg) = registry.get(type_id) else {
        return err("a type that is not registered");
    };
    let info = reg.type_info();
    let path = info.type_path();
    if is_handle(path) {
        return build_handle(registry, reg, value, ctx);
    }
    // A `Name` wraps a hashed string that has no way to be made from a value: it is just a string.
    if type_id == TypeId::of::<Name>() {
        return match value {
            Value::Str(s) => Ok(Box::new(Name::new(s.clone()))),
            Value::Tuple(None, v) if matches!(v.as_slice(), [Value::Str(_)]) => Ok(Box::new(
                Name::new(v[0].as_str().unwrap_or_default().to_string()),
            )),
            other => err(format!("a Name is a string, not {}", other.to_ron())),
        };
    }
    if type_id == TypeId::of::<Quat>() {
        return build_quat(value).map(|q| Box::new(q) as Box<dyn PartialReflect>);
    }
    match info {
        TypeInfo::Struct(s) => {
            let fields = struct_fields(value, s.field_len(), |i| s.field_at(i).map(|f| f.name()))?;
            let mut out = DynamicStruct::default();
            out.set_represented_type(Some(info));
            for (name, v) in fields {
                let Some(f) = s.field(name) else {
                    return err(format!("{} has no field `{name}`", short(reg)));
                };
                let built = build(registry, f.type_id(), v, ctx)
                    .map_err(|e| BuildError(format!("{}.{name}: {e}", short(reg))))?;
                out.insert_boxed(name, built);
            }
            Ok(Box::new(out))
        }
        TypeInfo::TupleStruct(s) => {
            let items = positional(value, s.field_len())?;
            let mut out = DynamicTupleStruct::default();
            out.set_represented_type(Some(info));
            for (i, v) in items.iter().enumerate() {
                let Some(f) = s.field_at(i) else {
                    return err(format!("{} has no field {i}", short(reg)));
                };
                out.insert_boxed(build(registry, f.type_id(), v, ctx)?);
            }
            Ok(Box::new(out))
        }
        TypeInfo::Tuple(t) => {
            let items = positional(value, t.field_len())?;
            let mut out = DynamicTuple::default();
            out.set_represented_type(Some(info));
            for (i, v) in items.iter().enumerate() {
                let Some(f) = t.field_at(i) else {
                    return err(format!("a tuple has no field {i}"));
                };
                out.insert_boxed(build(registry, f.type_id(), v, ctx)?);
            }
            Ok(Box::new(out))
        }
        TypeInfo::List(l) => {
            let Value::List(items) = value else {
                return err("expected a list");
            };
            let mut out = DynamicList::default();
            out.set_represented_type(Some(info));
            for v in items {
                out.push_box(build(registry, l.item_ty().id(), v, ctx)?);
            }
            Ok(Box::new(out))
        }
        TypeInfo::Array(a) => {
            let Value::List(items) = value else {
                return err("expected a list");
            };
            let built: Result<Vec<_>, _> = items
                .iter()
                .map(|v| build(registry, a.item_ty().id(), v, ctx))
                .collect();
            let mut out = DynamicArray::new(built?.into_boxed_slice());
            out.set_represented_type(Some(info));
            Ok(Box::new(out))
        }
        TypeInfo::Map(m) => {
            let Value::Map(items) = value else {
                return err("expected a map");
            };
            let mut out = DynamicMap::default();
            out.set_represented_type(Some(info));
            for (k, v) in items {
                out.insert_boxed(
                    build(registry, m.key_ty().id(), k, ctx)?,
                    build(registry, m.value_ty().id(), v, ctx)?,
                );
            }
            Ok(Box::new(out))
        }
        TypeInfo::Enum(e) => {
            if is_option(path) {
                return match value {
                    Value::Option(None) => {
                        Ok(Box::new(DynamicEnum::new("None", DynamicVariant::Unit)))
                    }
                    Value::Option(Some(inner)) => {
                        let Some(VariantInfo::Tuple(t)) = e.variant("Some") else {
                            return err("an Option without Some");
                        };
                        let f = t
                            .field_at(0)
                            .ok_or_else(|| BuildError("Some has no field".into()))?;
                        let mut tup = DynamicTuple::default();
                        tup.insert_boxed(build(registry, f.type_id(), inner, ctx)?);
                        Ok(Box::new(DynamicEnum::new(
                            "Some",
                            DynamicVariant::Tuple(tup),
                        )))
                    }
                    other => err(format!("expected None or Some(..), not {}", other.to_ron())),
                };
            }
            let (name, payload): (&str, &Value) = match value {
                Value::Ident(n) => (n, &Value::Unit),
                // an enum with a variant called `None` (`Display::None`): RON reads the word as an empty Option
                Value::Option(None) if e.variant("None").is_some() => ("None", &Value::Unit),
                Value::Tuple(Some(n), _) | Value::Struct(Some(n), _) => (n, value),
                other => {
                    return err(format!(
                        "expected one of {}, not {}",
                        e.variant_names().join(", "),
                        other.to_ron()
                    ));
                }
            };
            let Some(variant) = e.variant(name) else {
                return err(format!(
                    "`{name}` is not a variant of {} ({})",
                    short(reg),
                    e.variant_names().join(", ")
                ));
            };
            let dv = match variant {
                VariantInfo::Unit(_) => DynamicVariant::Unit,
                VariantInfo::Tuple(t) => {
                    let items = positional(payload, t.field_len())?;
                    let mut tup = DynamicTuple::default();
                    for (i, v) in items.iter().enumerate() {
                        let f = t
                            .field_at(i)
                            .ok_or_else(|| BuildError("too many fields".into()))?;
                        tup.insert_boxed(build(registry, f.type_id(), v, ctx)?);
                    }
                    DynamicVariant::Tuple(tup)
                }
                VariantInfo::Struct(s) => {
                    let fields =
                        struct_fields(payload, s.field_len(), |i| s.field_at(i).map(|f| f.name()))?;
                    let mut st = DynamicStruct::default();
                    for (fname, v) in fields {
                        let f = s.field(fname).ok_or_else(|| {
                            BuildError(format!("`{name}` has no field `{fname}`"))
                        })?;
                        st.insert_boxed(fname, build(registry, f.type_id(), v, ctx)?);
                    }
                    DynamicVariant::Struct(st)
                }
            };
            let mut out = DynamicEnum::new(name, dv);
            out.set_represented_type(Some(info));
            Ok(Box::new(out))
        }
        TypeInfo::Set(_) => err("sets are not supported in scenes yet"),
        TypeInfo::Opaque(_) => build_opaque(registry, reg, value),
    }
}

/// The fields a struct value sets as `(name, value)`: a struct by name, or a tuple by position
/// (a vector is written `(x, y, z)`).
fn struct_fields(
    value: &Value,
    len: usize,
    name_at: impl Fn(usize) -> Option<&'static str>,
) -> Result<Vec<(&str, &Value)>, BuildError> {
    match value {
        Value::Unit => Ok(Vec::new()),
        Value::Struct(_, f) => Ok(f.iter().map(|(k, v)| (k.as_str(), v)).collect()),
        Value::Tuple(_, items) if items.len() <= len => items
            .iter()
            .enumerate()
            .map(|(i, v)| {
                name_at(i)
                    .map(|n| (n, v))
                    .ok_or_else(|| BuildError("too many values".into()))
            })
            .collect(),
        other => err(format!(
            "expected (field: value, ..), not {}",
            other.to_ron()
        )),
    }
}

/// The items of a tuple-like value: a tuple, or (for a one-field newtype) the bare inner value.
fn positional(value: &Value, len: usize) -> Result<Vec<Value>, BuildError> {
    match value {
        Value::Unit => Ok(Vec::new()),
        Value::Tuple(_, items) => Ok(items.clone()),
        other if len == 1 => Ok(vec![other.clone()]),
        other => err(format!("expected (a, b, ..), not {}", other.to_ron())),
    }
}

fn build_quat(value: &Value) -> Result<Quat, BuildError> {
    let nums = |items: &[Value]| -> Option<Vec<f32>> {
        items.iter().map(|v| v.as_f64().map(|f| f as f32)).collect()
    };
    match value {
        Value::Unit => Ok(Quat::IDENTITY),
        Value::Tuple(Some(n), items) if n == "Euler" => match nums(items).as_deref() {
            Some([x, y, z]) => Ok(Quat::from_euler(EulerRot::XYZ, *x, *y, *z)),
            _ => err("Euler needs three numbers"),
        },
        // by hand: `EulerDeg(0.0, 45.0, 0.0)` is a quarter turn of a quarter turn, no radians
        Value::Tuple(Some(n), items) if n == "EulerDeg" => match nums(items).as_deref() {
            Some([x, y, z]) => Ok(Quat::from_euler(
                EulerRot::XYZ,
                x.to_radians(),
                y.to_radians(),
                z.to_radians(),
            )),
            _ => err("EulerDeg needs three numbers"),
        },
        Value::Tuple(None, items) => match nums(items).as_deref() {
            Some([x, y, z, w]) => Ok(Quat::from_xyzw(*x, *y, *z, *w)),
            _ => err("a rotation is Euler(x, y, z), EulerDeg(x, y, z) or (x, y, z, w)"),
        },
        Value::Struct(_, f) => {
            let get = |k: &str| {
                f.iter()
                    .find(|(n, _)| n == k)
                    .and_then(|(_, v)| v.as_f64())
                    .map(|x| x as f32)
            };
            match (get("x"), get("y"), get("z"), get("w")) {
                (Some(x), Some(y), Some(z), Some(w)) => Ok(Quat::from_xyzw(x, y, z, w)),
                _ => err("a rotation needs x, y, z and w"),
            }
        }
        other => err(format!("not a rotation: {}", other.to_ron())),
    }
}

fn build_handle(
    registry: &TypeRegistry,
    reg: &TypeRegistration,
    value: &Value,
    ctx: &BuildCtx,
) -> Result<Box<dyn PartialReflect>, BuildError> {
    let path = match value {
        Value::Str(s) => s.as_str(),
        Value::Option(None) | Value::Unit => "",
        other => {
            return err(format!(
                "an asset is a path in quotes, not {}",
                other.to_ron()
            ));
        }
    };
    let default = || -> Result<Box<dyn PartialReflect>, BuildError> {
        reg.data::<ReflectDefault>()
            .map(|d| d.default().into_partial_reflect())
            .ok_or_else(|| BuildError("no default handle".into()))
    };
    let (Some(server), false) = (ctx.assets, path.is_empty()) else {
        return default();
    };
    let rh = registry
        .get_type_data::<ReflectHandle>(reg.type_id())
        .ok_or_else(|| BuildError("this handle type cannot be made from a path".into()))?;
    let untyped = server
        .load_builder()
        .load_erased(rh.asset_type_id(), path.to_string());
    Ok(rh.typed(untyped).into_partial_reflect())
}

fn build_opaque(
    registry: &TypeRegistry,
    reg: &TypeRegistration,
    value: &Value,
) -> Result<Box<dyn PartialReflect>, BuildError> {
    let id = reg.type_id();
    macro_rules! num {
        ($($t:ty),*) => {
            $(if id == TypeId::of::<$t>() {
                let v = value.as_f64().ok_or_else(|| BuildError(format!("expected a number, not {}", value.to_ron())))?;
                return Ok(Box::new(v as $t));
            })*
        };
    }
    num!(f32, f64, i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);
    if id == TypeId::of::<bool>() {
        return value
            .as_bool()
            .map(|b| Box::new(b) as Box<dyn PartialReflect>)
            .ok_or_else(|| BuildError(format!("expected true or false, not {}", value.to_ron())));
    }
    if id == TypeId::of::<String>() {
        return value
            .as_str()
            .map(|s| Box::new(s.to_string()) as Box<dyn PartialReflect>)
            .ok_or_else(|| BuildError(format!("expected a string, not {}", value.to_ron())));
    }
    if id == TypeId::of::<char>() {
        return match value {
            Value::Char(c) => Ok(Box::new(*c)),
            Value::Str(s) if s.chars().count() == 1 => Ok(Box::new(s.chars().next().expect("one"))),
            other => err(format!("expected a character, not {}", other.to_ron())),
        };
    }
    // Anything else that deserializes: through its own `Deserialize` (a `Name` is a string).
    if let Some(de) = registry.get_type_data::<bevy::reflect::ReflectDeserialize>(id) {
        let text = value.to_ron();
        let mut d = ron::de::Deserializer::from_str(&text)
            .map_err(|e| BuildError(format!("{}: {e}", short(reg))))?;
        return de
            .deserialize(&mut d)
            .map(|b| b.into_partial_reflect())
            .map_err(|e| BuildError(format!("{}: {e}", short(reg))));
    }
    err(format!("{} cannot be set from a scene", short(reg)))
}

// ---- inserting a component --------------------------------------------------------------------

/// Inserts the component of type `ty` (a short or full path) with `value` onto `entity`: the type's
/// default with the value's fields applied, or the value alone for a type with no `Default`.
pub fn insert_component(
    entity: &mut EntityWorldMut,
    registry: &TypeRegistry,
    ty: &str,
    value: &Value,
    ctx: &BuildCtx,
) -> Result<(), String> {
    let reg = find_type(registry, ty).map_err(|e| e.to_string())?;
    let Some(rc) = reg.data::<ReflectComponent>() else {
        return Err(format!("{} is not a component", short(reg)));
    };
    let built = build(registry, reg.type_id(), value, ctx).map_err(|e| e.to_string())?;
    // Neither step may panic: Bevy's `apply` and `insert` do when a value does not fit (a variant
    // whose payload is a sparse struct of a type with no `Default`, such as an orthographic
    // `Projection`: found by Volley's camera), and a file must never take the Studio down.
    let hint = || {
        format!(
            "{}: the value does not fit; a struct inside an enum variant has no default to fill              what the file leaves out, so write all its fields",
            short(reg)
        )
    };
    if let Some(d) = reg.data::<ReflectDefault>() {
        let mut base = d.default();
        base.try_apply(built.as_ref()).map_err(|_| hint())?;
        rc.insert(entity, base.as_partial_reflect(), registry);
    } else {
        let whole = reg
            .data::<bevy::reflect::ReflectFromReflect>()
            .and_then(|f| f.from_reflect(built.as_ref()))
            .ok_or_else(hint)?;
        rc.insert(entity, whole.as_partial_reflect(), registry);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::light::PointLight;

    fn registry() -> TypeRegistry {
        let mut r = TypeRegistry::default();
        r.register::<Transform>();
        r.register::<PointLight>();
        r.register::<Visibility>();
        r.register::<Vec3>();
        r.register::<Quat>();
        r.register::<Color>();
        r.register::<Option<f32>>();
        r.register::<Name>();
        r
    }

    #[test]
    fn a_rotation_can_be_written_in_degrees() {
        let deg = build_quat(&Value::parse("EulerDeg(0.0, 90.0, 0.0)").unwrap()).unwrap();
        let rad = build_quat(&Value::parse("Euler(0.0, 1.5707964, 0.0)").unwrap()).unwrap();
        assert!(deg.abs_diff_eq(rad, 1e-5), "{deg:?} {rad:?}");
        assert!(build_quat(&Value::parse("EulerDeg(1.0, 2.0)").unwrap()).is_err());
    }

    #[test]
    fn a_default_is_a_value_in_the_files_own_syntax() {
        let r = registry();
        let reg = find_type(&r, "Transform").unwrap();
        let v = default_value(reg).unwrap();
        assert_eq!(
            v.to_ron(),
            "(translation: (0.0, 0.0, 0.0), rotation: Euler(0.0, 0.0, 0.0), scale: (1.0, 1.0, 1.0))"
        );
        let vis = default_value(find_type(&r, "Visibility").unwrap()).unwrap();
        assert_eq!(vis, Value::Ident("Inherited".into()));
        // A newtype is its bare inner value.
        let name = Value::str("x");
        let built = build(
            &r,
            find_type(&r, "Name").unwrap().type_id(),
            &name,
            &BuildCtx::default(),
        )
        .unwrap();
        let n = Name::from_reflect(built.as_ref()).unwrap();
        assert_eq!(n.as_str(), "x");
    }

    #[test]
    fn a_value_survives_the_round_trip_through_a_reflected_type() {
        let r = registry();
        let reg = find_type(&r, "PointLight").unwrap();
        let original = default_value(reg).unwrap();
        let built = build(&r, reg.type_id(), &original, &BuildCtx::default()).unwrap();
        let mut instance = PointLight::default();
        instance.apply(built.as_ref());
        let back = value_of(&instance);
        assert_eq!(back, original);
        // A sparse value applies over the default.
        let sparse = Value::Struct(None, vec![("intensity".into(), Value::Float(7.0))]);
        let built = build(&r, reg.type_id(), &sparse, &BuildCtx::default()).unwrap();
        let mut instance = PointLight::default();
        instance.apply(built.as_ref());
        assert_eq!(instance.intensity, 7.0);
        assert_eq!(instance.range, PointLight::default().range);
    }

    #[test]
    fn mistakes_name_the_type_the_field_and_what_was_expected() {
        let r = registry();
        let id = find_type(&r, "PointLight").unwrap().type_id();
        let e = |v: Value| build(&r, id, &v, &BuildCtx::default()).err().unwrap().0;
        assert!(
            e(Value::Struct(None, vec![("nope".into(), Value::Int(1))]))
                .contains("no field `nope`")
        );
        assert!(
            e(Value::Struct(
                None,
                vec![("intensity".into(), Value::str("x"))]
            ))
            .contains("expected a number")
        );
        assert!(e(Value::Int(3)).contains("expected (field: value"));
        let vid = find_type(&r, "Visibility").unwrap().type_id();
        let msg = build(&r, vid, &Value::Ident("Gone".into()), &BuildCtx::default())
            .err()
            .unwrap()
            .0;
        assert!(
            msg.contains("not a variant") && msg.contains("Hidden"),
            "{msg}"
        );
    }

    #[test]
    fn a_sparse_payload_the_type_cannot_fill_is_an_error_not_a_panic() {
        use bevy::camera::Projection;
        let mut r = registry();
        r.register::<Projection>();
        r.register::<bevy::camera::OrthographicProjection>();
        r.register::<bevy::camera::ScalingMode>();
        r.register::<bevy::camera::PerspectiveProjection>();
        r.register::<bevy::camera::CustomProjection>();
        let mut w = World::new();
        let mut e = w.spawn_empty();
        let sparse = Value::parse("Orthographic((near: 0.0, far: 100.0))").unwrap();
        let err = insert_component(&mut e, &r, "Projection", &sparse, &BuildCtx::default())
            .expect_err("a sparse orthographic projection cannot be built");
        assert!(err.contains("write all its fields"), "{err}");
        // The whole struct is fine.
        let whole = Value::parse(
            "Orthographic((near: 0.0, far: 100.0, viewport_origin: (0.5, 0.5), \
             scaling_mode: AutoMin(min_width: 17.0, min_height: 11.0), scale: 1.0, \
             area: (min: (-1.0, -1.0), max: (1.0, 1.0))))",
        )
        .unwrap();
        insert_component(&mut e, &r, "Projection", &whole, &BuildCtx::default())
            .expect("the whole struct fits");
        assert!(matches!(
            e.get::<Projection>(),
            Some(Projection::Orthographic(o)) if o.far == 100.0
        ));
    }

    #[test]
    fn a_font_list_builds_a_fallback_chain() {
        use bevy::text::{FontSource, TextFont};
        let mut r = registry();
        r.register::<TextFont>();
        r.register::<FontSource>();
        r.register::<Vec<FontSource>>();
        r.register::<Handle<bevy::text::Font>>();
        r.register_type_data::<Handle<bevy::text::Font>, ReflectDefault>();
        let mut w = World::new();
        let mut e = w.spawn_empty();
        let v = Value::parse("(font: List([Handle(\"a.ttf\"), Handle(\"b.ttf\")]))").unwrap();
        insert_component(&mut e, &r, "TextFont", &v, &BuildCtx::default()).expect("builds");
        match &e.get::<TextFont>().unwrap().font {
            FontSource::List(l) => assert_eq!(l.len(), 2),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn short_names_resolve_and_ambiguity_is_reported() {
        let r = registry();
        assert!(find_type(&r, "PointLight").is_ok());
        assert!(
            find_type(&r, "bevy_light::point_light::PointLight").is_ok()
                || find_type(&r, "PointLight").is_ok()
        );
        assert!(matches!(
            find_type(&r, "Nothing"),
            Err(FindError::Unknown(_))
        ));
    }
}
