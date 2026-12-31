//! What the package promises without an engine: the kinds of burst are the ones the shader draws, in its order; what Rust may ask for; what the camera takes.
use std::path::Path;

use bevy::math::Vec3;
use prism_fight_fx::{COUNTS, EMBER, Fx, NAMES, Recipes, Shake, index, interface};

/// `const HIT = 0u;` lines of the shader up to the first shape (`S_DOT`): the name and the number of each kind.
fn shader_kinds() -> Vec<(String, u32)> {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/vfx/fight.wesl")).expect("the shader is in the package");
    let mut kinds = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("const ") else { continue };
        if rest.starts_with("S_") {
            break;
        }
        let (name, value) = rest.split_once(" = ").unwrap();
        kinds.push((name.to_string(), value.trim_end_matches(';').trim_end_matches('u').parse().unwrap()));
    }
    kinds
}

#[test]
fn the_kinds_are_the_ones_of_the_shader_in_its_order() {
    let kinds = shader_kinds();
    assert_eq!(kinds.len(), NAMES.len(), "the shader draws {} kinds, `NAMES` has {}", kinds.len(), NAMES.len());
    for (i, (name, value)) in kinds.iter().enumerate() {
        assert_eq!(*value as usize, i, "{name} is kind {value} in the shader");
        assert_eq!(name.to_lowercase(), NAMES[i].to_lowercase(), "kind {i}");
    }
}

#[test]
fn every_kind_has_particles() {
    assert_eq!(COUNTS.len(), NAMES.len());
    assert!(COUNTS.iter().all(|c| *c >= 1.0), "a kind with no particle is a kind that never shows");
}

#[test]
fn ember_is_the_ember_kind() {
    assert_eq!(NAMES[EMBER as usize], "Ember");
}

#[test]
fn the_interface_lists_every_kind_and_every_call() {
    let text = interface();
    for name in NAMES {
        assert!(text.contains(name), "{name} is not in the interface");
    }
    for call in ["burst", "line", "conjure", "mark", "mark_on", "warn_circle", "warn_lane", "clear_warning", "shake", "blink", "wash", "recipe", "recipe_on", "has_recipe", "hit_stop"] {
        assert!(text.contains(&format!("fn {call}(")), "{call} is not in the interface");
    }
}

#[test]
fn bursts_from_rust_by_name_and_number() {
    let mut fx = Fx::default();
    fx.burst_named("Spark", Vec3::ZERO, Vec3::Y, 1.0, true);
    fx.burst(EMBER, Vec3::ZERO, Vec3::ZERO, 1.0, false);
    assert_eq!(fx.queued(), 2);
    fx.burst_named("Nonesuch", Vec3::ZERO, Vec3::Y, 1.0, false);
    fx.burst(NAMES.len() as u32, Vec3::ZERO, Vec3::Y, 1.0, false);
    assert_eq!(fx.queued(), 2, "a kind that does not exist asks for nothing");
}

#[test]
fn the_camera_takes_what_was_asked_and_it_starts_again() {
    let mut shake = Shake(0.0);
    shake.0 = shake.0.max(0.02);
    shake.0 = shake.0.max(0.05);
    shake.0 = shake.0.max(0.01);
    assert_eq!(shake.take(), 0.05);
    assert_eq!(shake.take(), 0.0);
}

#[test]
fn an_enum_argument_is_read_by_name_or_number() {
    use gobo::core::schema::Value;
    let names = ["Ring", "Wave"];
    assert_eq!(index(&Value::Enum { variant: "Wave".into(), fields: vec![], named: false }, &names), 1);
    assert_eq!(index(&Value::Int(5), &names), 1, "a number is held to the last kind");
    assert_eq!(index(&Value::Bool(true), &names), 0);
}

const RECIPES: &str = r#"{ "recipes": {
    "ring_up": { "layers": [
        { "burst": "Dust", "up": 0.1, "amount": 1.5 },
        { "mark": "Ring", "radius": 2.0, "seconds": 0.5, "colour": [0.8, 0.6, 0.3] },
        { "mark": "Sigil", "radius": 1.0, "length": true },
        { "line": "Tether", "up": 1.2 },
        { "conjure": "Mote", "size": 2.0, "colour": [0.4, 1.0, 0.6] } ], "shake": 0.3, "hit_stop": 0.05 } } }"#;

#[test]
fn a_recipe_plays_its_layers_scaled_and_for_the_time_asked() {
    let mut recipes = Recipes::default();
    assert_eq!(recipes.load_json(RECIPES), Ok(1));
    let mut fx = Fx::default();
    let mut shake = Shake::default();
    assert!(!fx.play(&recipes, &mut shake, "nonesuch", Vec3::ZERO, Vec3::X, None, 1.0, 1.0));
    assert!(fx.play(&recipes, &mut shake, "ring_up", Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0), None, 2.0, 7.0));
    // a burst, a cord of bursts (from 1.2 m up to the point 4 m away: 4.18 m, nine steps, ten bursts), and a tinted one
    assert_eq!(fx.queued(), 1 + 10 + 1);
    assert!((shake.0 - 0.6).abs() < 1e-5, "the shake is the recipe's times the scale");
}

#[test]
fn a_recipe_with_a_wrong_name_or_two_things_in_a_layer_is_refused_with_its_place() {
    let mut recipes = Recipes::default();
    let bad_burst = recipes.load_json(r#"{ "recipes": { "x": { "layers": [ { "burst": "Nonesuch" } ] } } }"#).unwrap_err();
    assert!(bad_burst.contains("x, layer 0") && bad_burst.contains("Nonesuch"), "{bad_burst}");
    let bad_mark = recipes.load_json(r#"{ "recipes": { "y": { "layers": [ { "burst": "Dust" }, { "mark": "Square" } ] } } }"#).unwrap_err();
    assert!(bad_mark.contains("y, layer 1"), "{bad_mark}");
    let two = recipes.load_json(r#"{ "recipes": { "z": { "layers": [ { "burst": "Dust", "mark": "Ring" } ] } } }"#).unwrap_err();
    assert!(two.contains("does one thing"), "{two}");
    assert!(recipes.is_empty(), "a refused file adds nothing");
}
