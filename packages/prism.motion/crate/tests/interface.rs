//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use bevy::prelude::*;
use prism_motion::{Layer, Mark, Motion, Rig, bone, clip, library};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_motion::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface");
}

#[test]
fn every_clip_has_a_name_of_its_own_in_scripts() {
    let names: BTreeSet<String> = library().clips.iter().map(|c| c.script_name()).collect();
    assert_eq!(names.len(), library().clips.len());
    assert!(names.contains("SwordRegularA") && names.contains("Walk"));
}

fn body() -> Motion {
    let joints = std::array::from_fn(|i| Vec3::new(i as f32 * 0.01, 1.0 - i as f32 * 0.02, i as f32 * 0.003));
    Motion::new(Arc::new(Rig::new(joints, [prism_motion::Hold::Hand(Quat::IDENTITY); 2], library())))
}

#[test]
fn a_strike_lands_once_and_ends_once_while_the_legs_walk() {
    let mut motion = body();
    motion.speed = 2.0;
    motion.play(clip("Sword_Attack"), Layer::UpperBody, 1.0);
    let (mut told, mut legs_apart) = (vec![], 0.0f32);
    for _ in 0..180 {
        let frame = motion.step(1.0 / 60.0, 0.0, 1.0, |_, mark| told.push(mark));
        legs_apart = legs_apart.max(frame.turn[bone::LEG_L].angle_between(frame.turn[bone::LEG_R]));
    }
    assert_eq!(told, [Mark::Hit, Mark::End]);
    assert!(legs_apart > 0.5 && motion.action().is_none());
}

#[test]
fn both_feet_tell_their_steps() {
    let mut motion = body();
    (motion.speed, motion.steps) = (1.0, true);
    let mut told = vec![];
    for _ in 0..600 {
        motion.step(1.0 / 60.0, 0.0, 1.0, |_, mark| told.push(mark));
    }
    assert!(told.len() >= 8 && told.windows(2).all(|w| w[0] != w[1]), "{told:?}");
}

#[test]
fn what_is_held_stays() {
    let mut motion = body();
    motion.hold(clip("Death01"), Layer::Full, 1.0);
    for _ in 0..600 {
        motion.step(1.0 / 60.0, 0.0, 1.0, |_, _| {});
    }
    assert_eq!(motion.action(), Some((clip("Death01"), 1.0)));
    motion.stop();
    for _ in 0..60 {
        motion.step(1.0 / 60.0, 0.0, 1.0, |_, _| {});
    }
    assert_eq!(motion.action(), None);
}
