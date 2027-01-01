//! The waves on the CPU: the twin of `waves()` in `assets/materials/sea.wesl`. Change both.
use bevy::math::{Vec2, Vec3};

fn swell(p: Vec2, t: f32, wind: Vec2, turn: f32, len: f32, amp: f32) -> Vec3 {
    let (sn, cs) = turn.sin_cos();
    let dir = Vec2::new(cs * wind.x - sn * wind.y, sn * wind.x + cs * wind.y);
    let k = std::f32::consts::TAU / len;
    let phase = k * dir.dot(p) - (9.81 * k).sqrt() * t;
    let s = 0.5 + 0.5 * phase.sin();
    let slope = amp * 2.0 * s * phase.cos() * k;
    Vec3::new(amp * (2.0 * s * s - 0.75), slope * dir.x, slope * dir.y)
}

/// `(height, d/dx, d/dz)` of the swell at `p` (x, z) and time `t`, for a wave height of 1; `wind` is a unit vector.
pub fn waves(p: Vec2, t: f32, wind: Vec2) -> Vec3 {
    let sets = 0.8 + 0.3 * (p.x * 0.031 + t * 0.11).sin() * (p.y * 0.027 - t * 0.09).sin();
    (swell(p, t, wind, 0.0, 31.0, 0.45)
        + swell(p, t, wind, 0.28, 19.0, 0.27)
        + swell(p, t, wind, -0.4, 11.0, 0.16)
        + swell(p, t, wind, 0.7, 6.5, 0.085)
        + swell(p, t, wind, -0.95, 3.8, 0.035))
        * sets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unit_sea_stays_near_a_metre() {
        for i in 0..4000 {
            let f = i as f32;
            let h = waves(Vec2::new(f * 1.7, f * -0.9), f * 0.13, Vec2::X).x;
            assert!((-1.2..=1.6).contains(&h), "{h}");
        }
    }

    /// The shader is not run here: this reads the numbers of its `swell` calls and compares them.
    #[test]
    fn the_shader_has_the_same_swells() {
        let pick = |text: &str| -> Vec<String> {
            text.lines()
                .filter(|l| l.contains("swell(p, t,"))
                .map(|l| l.split("swell(p, t,").nth(1).unwrap().split(')').next().unwrap().split_once(',').unwrap().1.replace(' ', ""))
                .collect()
        };
        let gpu = pick(include_str!("../../assets/materials/sea.wesl"));
        let source = include_str!("waves.rs");
        let cpu = pick(source.split("#[cfg(test)]").next().unwrap());
        assert_eq!(gpu.len(), 5);
        assert_eq!(gpu, cpu);
    }
}
