//! What use and weather do to a piece. A piece has two bars: **integrity** (points; at zero it breaks) and **edge** or **finish** (0 to 1; at zero it is dull or rough).
//! A blow, a block and the rain take from them here; a whetstone gives the edge back and mending gives the integrity back (the cap it keeps is the repair's own).
//!
//! The numbers are per event: a blow of a plain weapon on a hide costs about one point and a fortieth of the edge; bone and armour cost more.

/// What one event takes from the two bars: points of integrity, and a share (0 to 1) of the edge or finish.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cost {
    pub integrity: f32,
    pub edge: f32,
}

/// The share of the edge a plain blow on a target as hard as the weapon takes (a cutting weapon; a blunt one loses a third of it).
pub const EDGE_PER_BLOW: f32 = 0.025;
/// Finish lost per minute by a thing with corrosion 10 left wet in the open (0.15 is fifteen in a hundred).
pub const RUST_PER_MINUTE: f32 = 0.15;
/// The share of its integrity a thing loses per minute once its finish is gone and it is still wet and corroding (it eats through).
pub const ROT_PER_MINUTE: f32 = 0.004;
/// What perishable things lose per minute is `SPOIL_PER_MINUTE` times the corrosion to the power 1.5: bread (6) is gone in about fifty minutes, raw meat (10) in about twenty-five,
/// a cured hide (1.7) in five or six hours, a bound book (0.9) in a day of play.
pub const SPOIL_PER_MINUTE: f32 = 0.0013;
/// The share of its integrity a blade gives up each time the whetstone takes metal off it.
pub const GRIND_LOSS: f32 = 0.006;

/// A blow of the weapon that landed on a target. `weapon` and `target` are hardness (0 to 10): a hard target (bone 6, plate 8, stone 10) wears more, a soft one (flesh, hide) less.
/// A heavy blow wears twice the integrity and half as much more of the edge. `edged` is a cutting or piercing head; a blunt one (mace, hammer) keeps its edge.
pub fn blow(weapon: f32, target: f32, heavy: bool, edged: bool) -> Cost {
    let harder = (target / weapon.max(0.5)).clamp(0.05, 3.0);
    let heavy_by = if heavy { 1.5 } else { 1.0 };
    let integrity = (if heavy { 2.0 } else { 1.0 }) * (1.0 + 0.18 * (target - 3.0).max(0.0));
    let edge = EDGE_PER_BLOW * harder.powf(1.5) * heavy_by * if edged { 1.0 } else { 0.33 };
    Cost { integrity, edge: edge.max(0.002) }
}

/// A blow stopped with the weapon or the shield. `damage` is what it would have done: the integrity takes it (a heavy blow breaks things), the edge a little.
pub fn block(damage: f32) -> Cost {
    Cost { integrity: 1.0 + damage.max(0.0) / 12.0, edge: 0.004 }
}

/// A blow taken on a piece of armour or clothing: its integrity wears more with a harder blow, its finish a little.
pub fn worn(damage: f32) -> Cost {
    Cost { integrity: 1.0 + damage.max(0.0) / 8.0, edge: 0.01 + damage.max(0.0) / 400.0 }
}

/// The share of the edge or finish that rust takes in `minutes` of wet (`wet` 0 to 1: rain or swamp) for a thing with this corrosion (0 to 10);
/// `exposure` is how open it lies (a blade in the pack is 0.4, on the ground 1.5).
pub fn rust(corrosion: f32, wet: f32, exposure: f32, minutes: f32) -> f32 {
    RUST_PER_MINUTE * (corrosion / 10.0) * wet.clamp(0.0, 1.0) * exposure * minutes
}

/// The share of its integrity that a thing with no finish left loses in `minutes` of wet.
pub fn rot(corrosion: f32, wet: f32, exposure: f32, minutes: f32) -> f32 {
    if corrosion < 3.0 {
        return 0.0;
    }
    ROT_PER_MINUTE * (corrosion / 10.0) * wet.clamp(0.0, 1.0) * exposure * minutes
}

/// The share of itself a perishable thing loses per minute (food, hides, paper, slime).
pub fn spoil(corrosion: f32) -> f32 {
    corrosion.max(0.0).powf(1.5) * SPOIL_PER_MINUTE
}

/// How much of its blow a weapon with this edge (0 to 1) keeps: a dull blade cuts at three quarters.
pub fn edge_power(edge: f32) -> f32 {
    0.75 + 0.25 * edge.clamp(0.0, 1.0)
}

/// The word for an edge or a finish: "keen", "good", "dull", "ruined" (or for a finish "bright", "good", "rough", "pitted").
pub fn edge_word(edge: f32, edged: bool) -> &'static str {
    match (edge, edged) {
        (e, true) if e >= 0.85 => "keen",
        (e, true) if e >= 0.5 => "good",
        (e, true) if e >= 0.2 => "dull",
        (_, true) => "ruined",
        (e, false) if e >= 0.85 => "bright",
        (e, false) if e >= 0.5 => "good",
        (e, false) if e >= 0.2 => "rough",
        (_, false) => "pitted",
    }
}
