//! What the package promises without an engine: the kinds of burst are the ones the shader draws, in its order; what Rust may ask for; what the camera takes.
use std::path::Path;

use bevy::math::Vec3;
use prism_fight_fx::{COUNTS, EMBER, Fx, NAMES, Shake, index, interface};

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
    for call in ["burst", "line", "conjure", "mark", "mark_on", "warn_circle", "warn_lane", "clear_warning", "shake", "blink", "wash", "hit_stop"] {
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
