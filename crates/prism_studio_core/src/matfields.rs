//! What a material file says about its fields, for the instance override (proposal §1.4.1): which
//! fields are **per-instance** (a dynamic material's `instances: ( wetness: 0.0 )`, free: the
//! entity's own value in the material's per-entity array, so the draw still batches) and which are
//! plain `params:` (a different value needs its own material). A child material (`parent:`)
//! inherits both sections from its parent.
//!
//! A typed (Rust) material declares `#[instance]` in its Rust type, which this reader cannot see
//! (a Prism ask, see docs/studio.md): its fields are all reported as `params`.

use prism_scene::Value;

/// The fields of a material and where they come from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaterialFields {
    /// `params:` with their values, the child's over the parent's.
    pub params: Vec<(String, Value)>,
    /// `instances:` with their defaults: per-entity values, free per instance.
    pub instances: Vec<(String, Value)>,
    /// The material and its parents, root-most first.
    pub chain: Vec<String>,
    /// The root of the chain is a typed material (`type: "..."`): its `#[instance]` fields are not
    /// visible here.
    pub typed: bool,
}

impl MaterialFields {
    /// Whether `field` is per-instance.
    pub fn is_instance(&self, field: &str) -> bool {
        self.instances.iter().any(|(k, _)| k == field)
    }
}

/// Reads the material at `asset` (and its `parent:` chain) through `read`, which gives the text of
/// an asset path.
pub fn material_fields(
    asset: &str,
    read: &dyn Fn(&str) -> Option<String>,
) -> Option<MaterialFields> {
    let mut chain: Vec<(String, Value)> = Vec::new();
    let mut at = asset.to_string();
    while chain.len() < 8 && !chain.iter().any(|(p, _)| *p == at) {
        let v = Value::parse(&read(&at)?).ok()?;
        let parent = v.field("parent").and_then(Value::as_str).map(String::from);
        chain.push((at.clone(), v));
        match parent {
            Some(p) => at = p,
            None => break,
        }
    }
    chain.reverse();
    let mut out = MaterialFields::default();
    for (path, v) in &chain {
        out.chain.push(path.clone());
        out.typed |= v.field("type").is_some();
        for (section, dst) in [
            ("params", &mut out.params),
            ("instances", &mut out.instances),
        ] {
            if let Some(Value::Struct(_, fields)) = v.field(section) {
                for (k, val) in fields {
                    match dst.iter_mut().find(|(n, _)| n == k) {
                        Some(slot) => slot.1 = val.clone(),
                        None => dst.push((k.clone(), val.clone())),
                    }
                }
            }
        }
    }
    Some(out)
}

/// The text of a child material of `parent` (what **Make unique** writes): it inherits everything
/// and changes nothing yet.
pub fn child_material_text(parent: &str, why: &str) -> String {
    format!(
        "// Made unique for {why}: it inherits {parent} and only says what differs.\n( parent: {}, params: () )\n",
        prism_scene::value::quote(parent)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instances_and_params_come_through_the_parent_chain() {
        let files = |p: &str| {
            match p {
            "m/base.mat.ron" => Some(
                "( shader: \"m/base.wesl\", params: ( roughness: 0.5, moss: 0.1 ), instances: ( wetness: 0.0 ) )"
                    .to_string(),
            ),
            "m/child.mat.ron" => Some(
                "// c\n( parent: \"m/base.mat.ron\", params: ( moss: 0.9 ), instances: ( shade: (1.0, 1.0, 1.0, 1.0) ) )".to_string(),
            ),
            _ => None,
        }
        };
        let f = material_fields("m/child.mat.ron", &files).unwrap();
        assert_eq!(f.chain, ["m/base.mat.ron", "m/child.mat.ron"]);
        assert!(f.is_instance("wetness") && f.is_instance("shade") && !f.is_instance("moss"));
        assert_eq!(
            f.params.iter().find(|(k, _)| k == "moss").unwrap().1,
            Value::Float(0.9)
        );
        assert!(!f.typed);
        assert!(material_fields("m/missing.mat.ron", &files).is_none());
        let typed =
            |_: &str| Some("( type: \"standard\", params: ( roughness: 0.4 ) )".to_string());
        assert!(material_fields("x", &typed).unwrap().typed);
        // A loop does not hang.
        let looped = |_: &str| Some("( parent: \"a\" )".to_string());
        assert!(material_fields("a", &looped).is_some());
    }

    #[test]
    fn a_made_unique_child_reads_as_a_material() {
        let text = child_material_text("materials/crystal.mat.ron", "pedestal_a/crystal");
        let v = Value::parse(&text).unwrap();
        assert_eq!(
            v.field("parent").and_then(Value::as_str),
            Some("materials/crystal.mat.ron")
        );
    }
}
