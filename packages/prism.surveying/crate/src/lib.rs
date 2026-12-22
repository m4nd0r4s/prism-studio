//! `prism.surveying`: the arithmetic of a plane table. A bearing is degrees clockwise from north, north being towards -z and east towards +x (`bearing`, `direction`). Two stations that sight the
//! same mark draw two lines, and the mark lies where they cross (`fix`); the stations are as far apart as the paces counted between them say (`paced`), which is out by a share that grows with the
//! slope and the bends of the way and shrinks with practice; a needle lies near iron (`needle_lie`), and a board sits crooked on its legs by a few degrees (`board_skew`). What a fix is out by is
//! told in metres (`error`) and in words (`precision_word`).
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};

/// Degrees clockwise from north (towards -z) of the way from the origin to (dx, dz), 0 to 360.
pub fn bearing(dx: f32, dz: f32) -> f32 {
    dx.atan2(-dz).to_degrees().rem_euclid(360.0)
}

/// The unit way of a bearing: (x, z).
pub fn direction(bearing: f32) -> (f32, f32) {
    let a = bearing.to_radians();
    (a.sin(), -a.cos())
}

/// Where two lines meet: from (x1, z1) along bearing a1, from (x2, z2) along bearing a2. `None` when they are parallel (within half a degree) or the lines meet behind a station.
pub fn fix(x1: f32, z1: f32, a1: f32, x2: f32, z2: f32, a2: f32) -> Option<(f32, f32)> {
    let (d1x, d1z) = direction(a1);
    let (d2x, d2z) = direction(a2);
    let cross = d1x * d2z - d1z * d2x;
    if cross.abs() < 0.0087 {
        return None;
    }
    let (rx, rz) = (x2 - x1, z2 - z1);
    let t = (rx * d2z - rz * d2x) / cross;
    let u = (rx * d1z - rz * d1x) / cross;
    (t > 0.0 && u > 0.0).then_some((x1 + d1x * t, z1 + d1z * t))
}

fn jitter(seed: i64, k: i64) -> f32 {
    let mut x = (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (k as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    (x & 0xFFFF) as f32 / 65535.0 * 2.0 - 1.0
}

/// The distance a hand that counts paces believes it walked: the true distance times a share that is 3% plus half the slope (rise over run), plus a few percent of how the pace wanders, less
/// with practice (`steady`, 0 to 1). Always a little long uphill and a little short on the flat: paces are shorter on a slope.
pub fn paced(distance: f32, slope: f32, steady: f32, seed: i64) -> f32 {
    let share = (0.03 + 0.5 * slope.abs()) * (1.0 - steady.clamp(0.0, 0.9)) + jitter(seed, 9) * 0.025 * (1.0 - steady.clamp(0.0, 0.9));
    distance * (1.0 + share)
}

/// How many degrees a needle lies at `metres` from the nearest iron (a smithy, a vein of red iron): up to 14 close by, nothing beyond 90 m. The sign is the seed's.
pub fn needle_lie(metres: f32, seed: i64) -> f32 {
    let strength = (1.0 - metres.max(0.0) / 90.0).clamp(0.0, 1.0);
    14.0 * strength * if jitter(seed, 3) < 0.0 { -1.0 } else { 1.0 }
}

/// How crooked a board sits on its legs (degrees, from -18 to 18).
pub fn board_skew(seed: i64) -> f32 {
    jitter(seed, 5) * 18.0
}

/// The distance in metres between a fix and the truth.
pub fn error(fx: f32, fz: f32, tx: f32, tz: f32) -> f32 {
    ((fx - tx).powi(2) + (fz - tz).powi(2)).sqrt()
}

/// A word for how far out a fix is.
pub fn precision_word(metres: f32) -> &'static str {
    match metres {
        m if m < 4.0 => "exact",
        m if m < 10.0 => "close",
        m if m < 25.0 => "rough",
        m if m < 60.0 => "doubtful",
        _ => "wrong",
    }
}

pub struct SurveyingApi;

#[gobo::module(name = "surveying", ctx = HostCtx)]
impl SurveyingApi {
    /// Degrees clockwise from north (towards -z) of the way (dx, dz), 0 to 360.
    pub fn bearing(_ctx: &mut HostCtx, dx: f64, dz: f64) -> f64 {
        f64::from(bearing(dx as f32, dz as f32))
    }
    /// Where the lines of two stations meet, `x,z` in metres, or empty when they do not (parallel, or behind a station): the station (x, z) and the bearing of each.
    pub fn fix(_ctx: &mut HostCtx, x1: f64, z1: f64, a1: f64, x2: f64, z2: f64, a2: f64) -> String {
        fix(x1 as f32, z1 as f32, a1 as f32, x2 as f32, z2 as f32, a2 as f32).map_or(String::new(), |(x, z)| format!("{x:.2},{z:.2}"))
    }
    /// The distance a hand that counts paces believes it walked: the true distance, the slope (rise over run), how practised the hand is (0 to 1) and a seed.
    pub fn paced(_ctx: &mut HostCtx, distance: f64, slope: f64, steady: f64, seed: i64) -> f64 {
        f64::from(paced(distance as f32, slope as f32, steady as f32, seed))
    }
    /// How many degrees a needle lies at this many metres from iron (the sign is the seed's).
    pub fn needle_lie(_ctx: &mut HostCtx, metres: f64, seed: i64) -> f64 {
        f64::from(needle_lie(metres as f32, seed))
    }
    /// How crooked a board sits on its legs, in degrees.
    pub fn board_skew(_ctx: &mut HostCtx, seed: i64) -> f64 {
        f64::from(board_skew(seed))
    }
    /// The distance in metres between a fix and the truth.
    pub fn error(_ctx: &mut HostCtx, fx: f64, fz: f64, tx: f64, tz: f64) -> f64 {
        f64::from(error(fx as f32, fz as f32, tx as f32, tz as f32))
    }
    /// A word for how far out a fix is: exact, close, rough, doubtful, wrong.
    pub fn precision_word(_ctx: &mut HostCtx, metres: f64) -> String {
        precision_word(metres as f32).to_string()
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.surveying: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(SurveyingApi::module());
    }
}

/// The text of `scripts/host.goboi`: the interface of `surveying` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.surveying (made by `cargo test` in crate/): the surveying module.\n{}", SurveyingApi::module().goboi())
}
