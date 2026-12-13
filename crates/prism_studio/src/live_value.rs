//! Values of the running game (reflection's JSON) as the document's values, and back (PM1).
//!
//! Details draws a running entity with the same controls as a document's, so the game's JSON is
//! turned into a `prism_scene::Value` guided by the component's schema (`Ty`); a type the Studio
//! does not have is read by what the JSON looks like. A control's new value goes back as the JSON
//! the field holds ([`leaf_json`]).

use bevy::math::{EulerRot, Quat};
use prism_scene::Value;
use prism_scene::schema::{Ty, VariantShape};
use serde_json::{Number, Value as Json};

use crate::details_ui::FieldKind;

/// The id prefix of the controls of a running entity: `live:<Entity::to_bits>`.
pub const LIVE_PREFIX: &str = "live:";

/// The entity a control's id names, if it is a running one.
pub fn live_entity(id: &str) -> Option<u64> {
    id.strip_prefix(LIVE_PREFIX)?.parse().ok()
}

/// The control id of a running entity.
pub fn live_id(entity: u64) -> String {
    format!("{LIVE_PREFIX}{entity}")
}

fn num(j: &Json) -> Option<f64> {
    j.as_f64()
}

/// What the JSON looks like, with no schema.
pub fn infer_value(j: &Json) -> Value {
    match j {
        Json::Null => Value::Unit,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => match n.as_i64() {
            Some(i) => Value::Int(i),
            None => Value::Float(n.as_f64().unwrap_or(0.0)),
        },
        Json::String(s) => Value::Str(s.clone()),
        Json::Array(a) => Value::List(a.iter().map(infer_value).collect()),
        Json::Object(o) => Value::Struct(
            None,
            o.iter().map(|(k, v)| (k.clone(), infer_value(v))).collect(),
        ),
    }
}

/// The JSON of a component (or a field) as a document value of type `ty`.
pub fn json_to_value(j: &Json, ty: &Ty) -> Value {
    match ty {
        Ty::Bool => j.as_bool().map_or_else(|| infer_value(j), Value::Bool),
        Ty::Int { .. } => j
            .as_i64()
            .or_else(|| j.as_f64().map(|f| f as i64))
            .map_or_else(|| infer_value(j), Value::Int),
        Ty::Float => num(j).map_or_else(|| infer_value(j), Value::Float),
        Ty::Str => j
            .as_str()
            .map_or_else(|| infer_value(j), |s| Value::Str(s.into())),
        Ty::Char => j
            .as_str()
            .and_then(|s| s.chars().next())
            .map_or_else(|| infer_value(j), Value::Char),
        Ty::Unit => Value::Unit,
        Ty::Vector { integer, .. } => {
            let items: Vec<&Json> = match j {
                Json::Array(a) => a.iter().collect(),
                Json::Object(o) => ["x", "y", "z", "w"]
                    .iter()
                    .filter_map(|k| o.get(*k))
                    .collect(),
                _ => return infer_value(j),
            };
            Value::Tuple(
                None,
                items
                    .into_iter()
                    .map(|x| match (integer, num(x)) {
                        (true, Some(f)) => Value::Int(f as i64),
                        (_, Some(f)) => Value::Float(f),
                        _ => Value::Float(0.0),
                    })
                    .collect(),
            )
        }
        Ty::Rotation => {
            let q: Vec<f64> = match j {
                Json::Array(a) => a.iter().filter_map(num).collect(),
                Json::Object(o) => ["x", "y", "z", "w"]
                    .iter()
                    .filter_map(|k| o.get(*k).and_then(num))
                    .collect(),
                _ => Vec::new(),
            };
            if let [x, y, z, w] = q[..] {
                let q = Quat::from_xyzw(x as f32, y as f32, z as f32, w as f32).normalize();
                let (a, b, c) = q.to_euler(EulerRot::XYZ);
                Value::Tuple(
                    Some("Euler".into()),
                    // `+ 0.0`: a negative zero would read "-0.0" in the panel
                    [a, b, c]
                        .iter()
                        .map(|v| Value::Float((*v + 0.0) as f64))
                        .collect(),
                )
            } else {
                infer_value(j)
            }
        }
        // `{"Srgba": {"red": …}}`: the document's `Srgba({red: …})`
        Ty::Color => match j.as_object().and_then(|o| o.iter().next()) {
            Some((space, body)) => Value::Tuple(Some(space.clone()), vec![infer_value(body)]),
            None => infer_value(j),
        },
        Ty::Struct { fields, .. } => match j.as_object() {
            Some(o) => Value::Struct(
                None,
                fields
                    .iter()
                    .filter_map(|f| Some((f.name.clone(), json_to_value(o.get(&f.name)?, &f.ty))))
                    .collect(),
            ),
            None => infer_value(j),
        },
        Ty::Tuple { items, .. } => match (j, items.len()) {
            (Json::Array(a), _) => Value::Tuple(
                None,
                a.iter()
                    .zip(items.iter())
                    .map(|(x, t)| json_to_value(x, t))
                    .collect(),
            ),
            // serde writes a newtype as its inner value
            (_, 1) => Value::Tuple(None, vec![json_to_value(j, &items[0])]),
            _ => infer_value(j),
        },
        Ty::Enum { variants, .. } => match j {
            Json::String(s) => Value::Ident(s.clone()),
            Json::Object(o) => match o.iter().next() {
                Some((name, body)) => {
                    let shape = variants.iter().find(|v| &v.name == name).map(|v| &v.shape);
                    match (shape, body) {
                        (Some(VariantShape::Struct(fs)), Json::Object(b)) => Value::Struct(
                            Some(name.clone()),
                            fs.iter()
                                .filter_map(|f| {
                                    Some((f.name.clone(), json_to_value(b.get(&f.name)?, &f.ty)))
                                })
                                .collect(),
                        ),
                        (Some(VariantShape::Tuple(ts)), Json::Array(b)) => Value::Tuple(
                            Some(name.clone()),
                            b.iter()
                                .zip(ts.iter())
                                .map(|(x, t)| json_to_value(x, t))
                                .collect(),
                        ),
                        (Some(VariantShape::Tuple(ts)), b) if ts.len() == 1 => {
                            Value::Tuple(Some(name.clone()), vec![json_to_value(b, &ts[0])])
                        }
                        _ => Value::Tuple(Some(name.clone()), vec![infer_value(body)]),
                    }
                }
                None => Value::Unit,
            },
            _ => infer_value(j),
        },
        Ty::Option(inner) => match j {
            Json::Null => Value::Option(None),
            _ => Value::Option(Some(Box::new(json_to_value(j, inner)))),
        },
        Ty::List(t) | Ty::Array(t, _) => match j {
            Json::Array(a) => Value::List(a.iter().map(|x| json_to_value(x, t)).collect()),
            _ => infer_value(j),
        },
        Ty::Map(_, v) => match j {
            Json::Object(o) => Value::Map(
                o.iter()
                    .map(|(k, x)| (Value::Str(k.clone()), json_to_value(x, v)))
                    .collect(),
            ),
            _ => infer_value(j),
        },
        Ty::Handle { .. } | Ty::Entity | Ty::Opaque { .. } | Ty::Recursive { .. } => infer_value(j),
    }
}

fn number(v: f64, integer: bool) -> Json {
    if integer {
        Json::Number(Number::from(v.round() as i64))
    } else {
        Number::from_f64(v).map_or(Json::Null, Json::Number)
    }
}

/// What a control of `kind` writes, as the JSON the field holds in the game. `None`: that kind of
/// field cannot be written live (a variant, an `Option`, a colour, raw text).
pub fn leaf_json(kind: &FieldKind, v: &Value) -> Option<Json> {
    match (kind, v) {
        (FieldKind::Number { integer }, Value::Int(i)) => Some(number(*i as f64, *integer)),
        (FieldKind::Number { integer }, Value::Float(f)) => Some(number(*f, *integer)),
        (FieldKind::Bool, Value::Bool(b)) => Some(Json::Bool(*b)),
        (FieldKind::Str | FieldKind::Asset, Value::Str(s)) => Some(Json::String(s.clone())),
        // a running entity: its bits (a scene entity has none in the game, so it is not written)
        (FieldKind::Entity, Value::Int(bits)) => Some(Json::Number(Number::from(*bits))),
        (FieldKind::Vector(_), Value::Tuple(_, items)) => Some(Json::Array(
            items
                .iter()
                .map(|i| match i {
                    Value::Int(n) => Json::Number(Number::from(*n)),
                    other => number(other.as_f64().unwrap_or(0.0), false),
                })
                .collect(),
        )),
        (FieldKind::Rotation, Value::Tuple(_, items)) => {
            let e: Vec<f32> = items
                .iter()
                .map(|i| i.as_f64().unwrap_or(0.0) as f32)
                .collect();
            let [x, y, z] = e[..] else { return None };
            let q = Quat::from_euler(EulerRot::XYZ, x, y, z);
            Some(Json::Array(
                [q.x, q.y, q.z, q.w]
                    .iter()
                    .map(|c| number(*c as f64, false))
                    .collect(),
            ))
        }
        _ => None,
    }
}

/// A field path of the controls (`["translation"]`) as BRP writes it (`.translation`).
pub fn brp_path(path: &[String]) -> String {
    path.iter().map(|p| format!(".{p}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_scene::schema::FieldTy;
    use serde_json::json;

    fn field(name: &str, ty: Ty) -> FieldTy {
        FieldTy {
            name: name.into(),
            ty,
            docs: None,
            range: None,
        }
    }

    #[test]
    fn a_transform_in_the_games_json_reads_as_a_document_value() {
        let ty = Ty::Struct {
            path: "Transform".into(),
            fields: vec![
                field(
                    "translation",
                    Ty::Vector {
                        n: 3,
                        integer: false,
                    },
                ),
                field("rotation", Ty::Rotation),
            ],
        };
        let v = json_to_value(
            &json!({"translation": [1.0, 2.0, 3.0], "rotation": [0.0, 0.0, 0.0, 1.0]}),
            &ty,
        );
        assert_eq!(
            v.field("translation")
                .and_then(Value::items)
                .map(<[Value]>::len),
            Some(3)
        );
        assert_eq!(
            v.field("rotation").unwrap().to_ron(),
            "Euler(0.0, 0.0, 0.0)"
        );
    }

    #[test]
    fn a_type_the_studio_lacks_is_read_by_its_shape() {
        let v = infer_value(&json!({"current": 80.0, "max": 100, "dead": false}));
        assert_eq!(v.field("max"), Some(&Value::Int(100)));
        assert_eq!(v.field("dead"), Some(&Value::Bool(false)));
    }

    #[test]
    fn a_control_writes_the_json_the_field_holds() {
        let w = leaf_json(
            &FieldKind::Vector(3),
            &Value::Tuple(
                None,
                vec![Value::Float(1.5), Value::Float(0.0), Value::Float(2.0)],
            ),
        );
        assert_eq!(w, Some(json!([1.5, 0.0, 2.0])));
        let q = leaf_json(
            &FieldKind::Rotation,
            &Value::Tuple(
                Some("Euler".into()),
                vec![Value::Float(0.0), Value::Float(0.0), Value::Float(0.0)],
            ),
        );
        assert_eq!(q, Some(json!([0.0, 0.0, 0.0, 1.0])));
        // a reference field writes live: an asset path as a string, a running entity as its bits
        assert_eq!(
            leaf_json(&FieldKind::Asset, &Value::Str("a/b.png".into())),
            Some(json!("a/b.png"))
        );
        assert_eq!(
            leaf_json(&FieldKind::Entity, &Value::Int(42)),
            Some(json!(42))
        );
        assert_eq!(leaf_json(&FieldKind::Raw, &Value::Unit), None);
        assert_eq!(brp_path(&["a".into(), "b".into()]), ".a.b");
        assert_eq!(live_entity(&live_id(77)), Some(77));
    }
}
