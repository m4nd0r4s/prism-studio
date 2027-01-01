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
    assert_eq!(told, [Mark::Swing, Mark::Hit, Mark::End]);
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

/// The whoosh of a blow follows the clip: every clip that has a `Hit` has a `Swing` a little before it (`SWING_LEAD` seconds, or the start), at any speed.
#[test]
fn every_blow_has_a_swing_before_its_hit() {
    let lib = library();
    let mut n = 0;
    for clip in &lib.clips {
        let Some(hit) = clip.marks.iter().find(|(m, _)| *m == Mark::Hit).map(|(_, at)| *at) else { continue };
        let swing = clip.marks.iter().find(|(m, _)| *m == Mark::Swing).map(|(_, at)| *at).unwrap_or_else(|| panic!("{} has a Hit and no Swing", clip.name));
        let lead = (hit - swing) * clip.length;
        assert!(swing <= hit && lead <= prism_motion::SWING_LEAD + 1e-4, "{}: the swing is {lead:.3} s before the hit", clip.name);
        assert!(lead >= prism_motion::SWING_LEAD - 1e-3 || swing == 0.0, "{}: {lead:.3} s", clip.name);
        n += 1;
    }
    assert!(n >= 8, "the library has the blows: {n}");
}

#[test]
fn the_swing_comes_before_the_hit_at_any_speed_and_the_gap_scales() {
    for speed in [0.7f32, 1.0, 1.9] {
        let mut motion = body();
        motion.play(clip("Sword_Attack"), Layer::UpperBody, speed);
        let (mut t, mut at) = (0.0f32, vec![]);
        for _ in 0..240 {
            motion.step(1.0 / 120.0, 0.0, 1.0, |_, mark| at.push((mark, t)));
            t += 1.0 / 120.0;
        }
        let swing = at.iter().find(|(m, _)| *m == Mark::Swing).unwrap().1;
        let hit = at.iter().find(|(m, _)| *m == Mark::Hit).unwrap().1;
        let want = prism_motion::SWING_LEAD / speed;
        assert!(((hit - swing) - want).abs() < 0.02, "speed {speed}: swing {swing:.3}, hit {hit:.3}, a gap of {:.3} (want {want:.3})", hit - swing);
    }
}

#[test]
fn who_sits_stays_seated_while_the_arms_talk() {
    let mut motion = body();
    motion.set_idle(clip("Sitting_Idle_Loop"), 0.0);
    let hips = |m: &mut Motion| (0..60).map(|_| m.step(1.0 / 60.0, 0.0, 1.0, |_, _| ()).hips.y).last().unwrap();
    let down = hips(&mut motion);
    motion.play(clip("Idle_Talking_Loop"), Layer::UpperBody, 1.0);
    assert!(down < -0.3 && (hips(&mut motion) - down).abs() < 0.05);
}
