//! Validation of a data asset's values against the type's schema (S9): the part of "validate on
//! save" that Rust reflection can answer without running code.
//!
//! The values of **one file** are checked (they are sparse: a field the file does not say is the
//! parent's or the type's default, so nothing is *missing*): an unknown field, a value of the wrong
//! shape (a string where a number goes), an enum variant that does not exist, a number outside the
//! field's `#[reflect(@RangeInclusive::<f32>::new(..))]` range. A hand-written `validate` of the
//! type is a Gobo `data` feature and arrives with it.

use crate::data::{Issue, Severity};
use crate::schema::{FieldTy, Ty, VariantShape, VariantTy};
use crate::value::Value;

/// What is wrong in `values`, a sparse value of the type `ty`.
pub fn check(ty: &Ty, values: &Value) -> Vec<Issue> {
    let mut out = Vec::new();
    let mut path = Vec::new();
    walk(ty, values, &mut path, None, &mut out);
    out
}

fn describe(v: &Value) -> String {
    match v {
        Value::Unit => "()".into(),
        Value::Bool(_) => "a boolean".into(),
        Value::Int(_) => "a whole number".into(),
        Value::Float(_) => "a number with a point".into(),
        Value::Str(s) => format!("the text {}", crate::value::quote(s)),
        Value::Char(_) => "a character".into(),
        Value::Option(None) => "None".into(),
        Value::Option(Some(_)) => "Some(..)".into(),
        Value::List(_) => "a list".into(),
        Value::Tuple(None, _) => "a tuple".into(),
        Value::Tuple(Some(n), _) => format!("{n}(..)"),
        Value::Struct(None, _) => "a struct".into(),
        Value::Struct(Some(n), _) => format!("{n}(..)"),
        Value::Map(_) => "a map".into(),
        Value::Ident(n) => n.clone(),
    }
}

fn at(path: &[String]) -> String {
    if path.is_empty() {
        "values".to_string()
    } else {
        path.join(".")
    }
}

fn push(
    out: &mut Vec<Issue>,
    path: &[String],
    code: &'static str,
    severity: Severity,
    message: String,
) {
    out.push(Issue {
        path: path.to_vec(),
        code,
        severity,
        message,
    });
}

fn wrong(out: &mut Vec<Issue>, path: &[String], expected: &str, v: &Value) {
    push(
        out,
        path,
        "data/wrong-type",
        Severity::Error,
        format!("`{}` expects {expected}, found {}", at(path), describe(v)),
    );
}

fn is_number(v: &Value) -> bool {
    matches!(v, Value::Int(_) | Value::Float(_))
}

fn walk(
    ty: &Ty,
    v: &Value,
    path: &mut Vec<String>,
    range: Option<(f64, f64)>,
    out: &mut Vec<Issue>,
) {
    match ty {
        Ty::Bool => {
            if !matches!(v, Value::Bool(_)) {
                wrong(out, path, "true or false", v);
            }
        }
        Ty::Int { signed } => match v {
            Value::Int(n) => {
                if !signed && *n < 0 {
                    push(
                        out,
                        path,
                        "data/out-of-range",
                        Severity::Error,
                        format!("`{}` cannot be negative ({n})", at(path)),
                    );
                } else {
                    in_range(out, path, *n as f64, range);
                }
            }
            other => wrong(out, path, "a whole number", other),
        },
        Ty::Float => match v {
            Value::Int(n) => in_range(out, path, *n as f64, range),
            Value::Float(x) => in_range(out, path, *x, range),
            other => wrong(out, path, "a number", other),
        },
        Ty::Str | Ty::Handle { .. } => {
            if !matches!(v, Value::Str(_)) {
                let what = if matches!(ty, Ty::Handle { .. }) {
                    "an asset path (text)"
                } else {
                    "text"
                };
                wrong(out, path, what, v);
            }
        }
        Ty::Char => {
            if !matches!(v, Value::Char(_)) {
                wrong(out, path, "a character", v);
            }
        }
        Ty::Unit => {
            if !matches!(v, Value::Unit) {
                wrong(out, path, "()", v);
            }
        }
        Ty::Vector { n, .. } => match v {
            Value::Tuple(_, items) if items.len() == *n && items.iter().all(is_number) => {}
            other => wrong(out, path, &format!("{n} numbers, `(x, y, ..)`"), other),
        },
        Ty::Rotation => match v {
            Value::Tuple(_, items) if items.len() == 3 || items.len() == 4 => {}
            other => wrong(
                out,
                path,
                "`Euler(x, y, z)` (radians) or `EulerDeg(x, y, z)` (degrees)",
                other,
            ),
        },
        // A colour is written in several forms (`Srgba(..)`, `Rgba(..)`, `LinearRgba(..)`): the
        // schema does not tell them apart, so any struct or tuple is accepted.
        Ty::Color => {
            if !matches!(v, Value::Struct(..) | Value::Tuple(..)) {
                wrong(out, path, "a colour such as `Srgba((red: .., ..))`", v);
            }
        }
        Ty::Struct { fields, .. } => match v {
            Value::Unit => {}
            Value::Struct(_, given) => check_fields(fields, given, path, out),
            other => wrong(out, path, "a struct `( field: value )`", other),
        },
        Ty::Tuple { items, .. } => match v {
            Value::Tuple(_, given) if given.len() == items.len() => {
                for (i, (t, g)) in items.iter().zip(given).enumerate() {
                    path.push(i.to_string());
                    walk(t, g, path, None, out);
                    path.pop();
                }
            }
            // A newtype is written as what it wraps.
            other if items.len() == 1 => walk(&items[0], other, path, range, out),
            other => wrong(out, path, &format!("{} items", items.len()), other),
        },
        Ty::Enum { variants, .. } => check_enum(variants, v, path, out),
        Ty::Option(inner) => match v {
            Value::Option(None) => {}
            Value::Option(Some(x)) => walk(inner, x, path, range, out),
            other => wrong(out, path, "`Some(..)` or `None`", other),
        },
        Ty::List(item) => match v {
            Value::List(items) => {
                for x in items {
                    walk(item, x, path, None, out);
                }
            }
            other => wrong(out, path, "a list `[..]`", other),
        },
        Ty::Array(item, n) => match v {
            Value::List(items) if items.len() == *n => {
                for x in items {
                    walk(item, x, path, None, out);
                }
            }
            Value::List(items) => push(
                out,
                path,
                "data/wrong-type",
                Severity::Error,
                format!(
                    "`{}` is a list of exactly {n}, found {}",
                    at(path),
                    items.len()
                ),
            ),
            other => wrong(out, path, &format!("a list of {n}"), other),
        },
        Ty::Map(_, val) => match v {
            Value::Map(entries) => {
                for (_, x) in entries {
                    walk(val, x, path, None, out);
                }
            }
            other => wrong(out, path, "a map `{ key: value }`", other),
        },
        // Nothing is known about these: left as written.
        Ty::Entity | Ty::Opaque { .. } | Ty::Recursive { .. } => {}
    }
}

fn in_range(out: &mut Vec<Issue>, path: &[String], x: f64, range: Option<(f64, f64)>) {
    if let Some((lo, hi)) = range
        && (x < lo || x > hi)
    {
        push(
            out,
            path,
            "data/out-of-range",
            Severity::Warning,
            format!("`{}` is {x}, outside its range {lo} to {hi}", at(path)),
        );
    }
}

fn check_fields(
    fields: &[FieldTy],
    given: &[(String, Value)],
    path: &mut Vec<String>,
    out: &mut Vec<Issue>,
) {
    for (name, val) in given {
        path.push(name.clone());
        match fields.iter().find(|f| f.name == *name) {
            Some(f) => walk(&f.ty, val, path, f.range, out),
            None => {
                let known: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
                push(
                    out,
                    path,
                    "data/unknown-field",
                    Severity::Error,
                    format!(
                        "`{}` is not a field (the fields are {})",
                        path.join("."),
                        known.join(", ")
                    ),
                );
            }
        }
        path.pop();
    }
}

fn check_enum(variants: &[VariantTy], v: &Value, path: &mut Vec<String>, out: &mut Vec<Issue>) {
    let name = match v {
        Value::Ident(n) | Value::Tuple(Some(n), _) | Value::Struct(Some(n), _) => n.as_str(),
        other => {
            wrong(out, path, "one of its variants", other);
            return;
        }
    };
    let Some(variant) = variants.iter().find(|x| x.name == name) else {
        let names: Vec<&str> = variants.iter().map(|x| x.name.as_str()).collect();
        push(
            out,
            path,
            "data/unknown-variant",
            Severity::Error,
            format!(
                "`{}` has no variant `{name}` (the variants are {})",
                at(path),
                names.join(", ")
            ),
        );
        return;
    };
    match (&variant.shape, v) {
        (VariantShape::Unit, Value::Ident(_)) => {}
        (VariantShape::Tuple(items), Value::Tuple(_, given)) if items.len() == given.len() => {
            for (t, g) in items.iter().zip(given) {
                walk(t, g, path, None, out);
            }
        }
        (VariantShape::Struct(fields), Value::Struct(_, given)) => {
            check_fields(fields, given, path, out)
        }
        (shape, _) => {
            let want = match shape {
                VariantShape::Unit => format!("`{name}` on its own"),
                VariantShape::Tuple(items) => format!("`{name}(..)` with {} values", items.len()),
                VariantShape::Struct(_) => format!("`{name}(field: ..)`"),
            };
            wrong(out, path, &want, v);
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::prelude::{Handle, Image, Reflect, ReflectDefault, Vec3};
    use bevy::reflect::TypeRegistry;

    use super::*;
    use crate::schema::component;

    /// A data type with a range, an enum, an option, a handle and a nested struct.
    #[derive(Reflect, Default)]
    #[reflect(Default)]
    #[allow(dead_code)]
    struct WeaponStats {
        /// Hit points taken.
        #[reflect(@std::ops::RangeInclusive::<f32>::new(0.0, 100.0))]
        damage: f32,
        count: u8,
        name: String,
        mode: FireMode,
        icon: Handle<Image>,
        drop: Drop,
        reach: Option<f32>,
        offset: Vec3,
        tags: Vec<String>,
    }

    #[derive(Reflect, Default)]
    #[allow(dead_code)]
    struct Drop {
        chance: f32,
    }

    #[derive(Reflect, Default)]
    #[allow(dead_code)]
    enum FireMode {
        #[default]
        Single,
        Burst(u8),
        Spread {
            width: f32,
        },
    }

    fn ty() -> Ty {
        let mut r = TypeRegistry::default();
        r.register::<WeaponStats>();
        r.register::<Drop>();
        r.register::<FireMode>();
        r.register::<Handle<Image>>();
        r.register::<Option<f32>>();
        r.register::<Vec3>();
        r.register::<Vec<String>>();
        component(&r, "WeaponStats").unwrap().1
    }

    fn issues(text: &str) -> Vec<(String, &'static str, Severity)> {
        check(&ty(), &Value::parse(text).unwrap())
            .into_iter()
            .map(|i| (i.path.join("."), i.code, i.severity))
            .collect()
    }

    #[test]
    fn good_values_say_nothing() {
        assert!(issues("()").is_empty());
        assert!(
            issues(
                r#"(damage: 14.0, count: 3, name: "ember", mode: Burst(3), icon: "t/a.png",
                   drop: (chance: 0.5), reach: Some(2.0), offset: (0.0, 1.0, 0.0), tags: ["a"])"#
            )
            .is_empty()
        );
        assert!(
            issues("(damage: 14, mode: Spread(width: 2.0), reach: None)").is_empty(),
            "a whole number is fine for a float, a struct variant takes its fields"
        );
    }

    #[test]
    fn unknown_fields_wrong_shapes_variants_and_ranges_are_found() {
        let got = issues(
            r#"(damge: 1.0, damage: "lots", count: -1, mode: Laser, drop: (chance: 1, bad: 2),
                reach: 2.0, offset: (1.0, 2.0), icon: 3)"#,
        );
        let has = |p: &str, c: &str| got.iter().any(|(gp, gc, _)| gp == p && *gc == c);
        assert!(has("damge", "data/unknown-field"), "{got:?}");
        assert!(has("damage", "data/wrong-type"), "{got:?}");
        assert!(has("count", "data/out-of-range"), "{got:?}");
        assert!(has("mode", "data/unknown-variant"), "{got:?}");
        assert!(has("drop.bad", "data/unknown-field"), "{got:?}");
        assert!(has("reach", "data/wrong-type"), "{got:?}");
        assert!(has("offset", "data/wrong-type"), "{got:?}");
        assert!(has("icon", "data/wrong-type"), "{got:?}");
        assert!(!has("drop.chance", "data/wrong-type"));
    }

    #[test]
    fn a_range_is_a_warning_and_its_message_names_it() {
        let issues = check(&ty(), &Value::parse("(damage: 140.0)").unwrap());
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].severity, Severity::Warning);
        assert!(
            issues[0].message.contains("0 to 100"),
            "{}",
            issues[0].message
        );
        assert_eq!(issues[0].path, ["damage"]);
    }

    #[test]
    fn a_variant_of_the_wrong_shape_is_named() {
        let got = check(&ty(), &Value::parse("(mode: Burst)").unwrap());
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].message.contains("Burst(..)"), "{}", got[0].message);
        let got = check(&ty(), &Value::parse("(mode: Single(1))").unwrap());
        assert_eq!(got.len(), 1);
    }
}
