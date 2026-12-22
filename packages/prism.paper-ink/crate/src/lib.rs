//! `prism.paper-ink`: what a hand puts on paper and what the paper keeps. Two skills, the hand (the letters) and the art (the drawings and the decorations), each from 0 to 1, grow with use
//! (`train`: slowly, and slower the better they are), and practising the hand gives a little of the art (`spill`), never the other way. A text that leaves the hand it was written by (given, sold,
//! copied) keeps only a share of what it said (`legible_share`): the worse the hand, the older the paper and the more copies of copies, the less; the parts that are lost are told by `lost_parts` and
//! blotted out of a text by `blot`. A page is worth more when it is well written and well drawn (`value_factor`). The skills are an attribute plus a proficiency, as the others are (`effect`).
use bevy_gobo::{GoboRuntime, HostCtx};
use bevy::prelude::*;

/// Every skill starts here.
pub const START: f32 = 0.2;

/// What a skill amounts to: part of the attribute (0 to 1 of what a body can have) and the larger part the proficiency.
pub fn effect(attribute: f32, proficiency: f32) -> f32 {
    (attribute.clamp(0.0, 1.0) * 0.35 + proficiency.clamp(0.0, 1.0) * 0.65).clamp(0.0, 1.0)
}

/// The skill after an effort (0 to 1: a line, a page): a hard step when it is low, a long one near the top.
pub fn train(skill: f32, effort: f32) -> f32 {
    let skill = skill.clamp(0.0, 1.0);
    (skill + effort.max(0.0) * 0.05 * (1.0 - skill).powf(1.5)).min(1.0)
}

/// The art after the hand was trained from `before` to `after`: a quarter of what the hand gained goes to the art, and it never takes anything from the hand.
pub fn spill(art: f32, before: f32, after: f32) -> f32 {
    (art + (after - before).max(0.0) * 0.25).clamp(0.0, 1.0)
}

/// The share of a text that stays legible after it left the hand that wrote it: `generation` is how many hands have copied it since (0 the writer's own page), `age_days` how long it has been
/// kept. The writer's own page is always whole.
pub fn legible_share(hand: f32, generation: i32, age_days: f32) -> f32 {
    if generation <= 0 && age_days <= 0.0 {
        return 1.0;
    }
    let hand = hand.clamp(0.0, 1.0);
    let leaving = if generation == 0 { 1.0 } else { 0.55 + 0.45 * hand };
    let copying = (0.84 + 0.14 * hand).powi(generation.max(0));
    let fading = (1.0 - age_days.max(0.0) * 0.004 * (1.0 - 0.5 * hand)).clamp(0.2, 1.0);
    (leaving * copying * fading).clamp(0.0, 1.0)
}

fn mix(seed: i64, k: i64) -> f32 {
    let mut x = (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (k as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    (x & 0xFFFF) as f32 / 65535.0
}

/// Which of `total` parts (words, places, lines) are lost when only `share` of them stays legible: the indices, in order. The same seed loses the same parts.
pub fn lost(total: usize, share: f32, seed: i64) -> Vec<usize> {
    (0..total).filter(|k| mix(seed, *k as i64) >= share.clamp(0.0, 1.0)).collect()
}

/// A text with the lost words blotted out (as many `~` as the word had letters).
pub fn blot_text(text: &str, share: f32, seed: i64) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    let gone = lost(words.len(), share, seed);
    words.iter().enumerate().map(|(k, w)| if gone.contains(&k) { "~".repeat(w.chars().count().max(1)) } else { w.to_string() }).collect::<Vec<_>>().join(" ")
}

/// What a page is worth: about 0.8 for a starting hand and art, from 0.5 for a hand that cannot write to 2.2 for a masterly hand and art.
pub fn value_factor(hand: f32, art: f32) -> f32 {
    0.5 + hand.clamp(0.0, 1.0) + art.clamp(0.0, 1.0) * 0.7
}

/// A word for a hand or an art.
pub fn grade(skill: f32) -> &'static str {
    match skill {
        s if s < 0.25 => "scrawled",
        s if s < 0.45 => "plain",
        s if s < 0.65 => "neat",
        s if s < 0.85 => "fine",
        _ => "masterly",
    }
}

pub struct PaperinkApi;

#[gobo::module(name = "paperink", ctx = HostCtx)]
impl PaperinkApi {
    /// An attribute and a proficiency make a skill: 35% of the one, 65% of the other, both from 0 to 1.
    pub fn effect(_ctx: &mut HostCtx, attribute: f64, proficiency: f64) -> f64 {
        f64::from(effect(attribute as f32, proficiency as f32))
    }
    /// The skill after an effort (0 to 1: a line, a page); slower the better the skill is.
    pub fn train(_ctx: &mut HostCtx, skill: f64, effort: f64) -> f64 {
        f64::from(train(skill as f32, effort as f32))
    }
    /// The art after the hand went from `before` to `after`: a quarter of the gain, never the other way round.
    pub fn spill(_ctx: &mut HostCtx, art: f64, before: f64, after: f64) -> f64 {
        f64::from(spill(art as f32, before as f32, after as f32))
    }
    /// The share (0 to 1) of a text that stays legible once it left the hand that wrote it: the hand (0 to 1), how many copies since (0 for the writer's own page), the days it was kept.
    pub fn legible_share(_ctx: &mut HostCtx, hand: f64, generation: i64, age_days: f64) -> f64 {
        f64::from(legible_share(hand as f32, generation as i32, age_days as f32))
    }
    /// Which of `total` parts are lost when only `share` stays legible: the indices joined with commas (the same seed loses the same ones).
    pub fn lost_parts(_ctx: &mut HostCtx, total: i64, share: f64, seed: i64) -> String {
        lost(total.max(0) as usize, share as f32, seed).iter().map(|k| k.to_string()).collect::<Vec<_>>().join(",")
    }
    /// Is the part `index` of the text lost?
    pub fn is_lost(_ctx: &mut HostCtx, index: i64, share: f64, seed: i64) -> bool {
        mix(seed, index) >= (share as f32).clamp(0.0, 1.0)
    }
    /// A text with the words that are lost blotted out with tildes.
    pub fn blot(_ctx: &mut HostCtx, text: String, share: f64, seed: i64) -> String {
        blot_text(&text, share as f32, seed)
    }
    /// What a page is worth against a plain one (1.0): the hand and the art, each from 0 to 1.
    pub fn value_factor(_ctx: &mut HostCtx, hand: f64, art: f64) -> f64 {
        f64::from(value_factor(hand as f32, art as f32))
    }
    /// A word for a hand or an art: scrawled, plain, neat, fine, masterly.
    pub fn grade(_ctx: &mut HostCtx, skill: f64) -> String {
        grade(skill as f32).to_string()
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.paper-ink: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(PaperinkApi::module());
    }
}

/// The text of `scripts/host.goboi`: the interface of `paperink` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.paper-ink (made by `cargo test` in crate/): the paperink module.\n{}", PaperinkApi::module().goboi())
}
