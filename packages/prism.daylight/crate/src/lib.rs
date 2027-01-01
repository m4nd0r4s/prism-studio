//! `prism.daylight`: a day that passes. It adds
//!
//! * [`DayClock`], on the scene's one directional light: the sun by day, the moon by night;
//! * [`NightLamp`], on a point or spot light: it comes on at dusk;
//! * [`NightOnly`], for what is seen at night only (a lit window, a beam);
//! * the Gobo host module `day` (`hour`, `set_hour`, `night`, `set_rate`).
use bevy::light::GlobalAmbientLight;
use bevy::prelude::*;
use bevy_gobo::{GoboAppExt, GoboRuntime, HostCtx, ScriptSet};

/// The clock of the scene, on its directional light. It turns the light, sets its strength and colour, and sets
/// the ambient light of the world (a camera with an `AmbientLight` of its own keeps that one).
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
#[require(Transform)]
pub struct DayClock {
    /// 0 to 24.
    pub hour: f32,
    /// Hours that pass in a second; 0 stops the clock.
    pub rate: f32,
    /// When the sun is down, and when it is up again.
    pub dusk: f32,
    pub dawn: f32,
    /// How many hours dusk and dawn last (they start at `dusk` and `dawn`).
    pub twilight: f32,
    /// Where the noon sun stands, in degrees (0 is -Z, 90 is +X), and how high.
    pub noon_from: f32,
    pub noon_height: f32,
    /// The same for the moon at midnight.
    pub moon_from: f32,
    pub moon_height: f32,
    /// In lux.
    pub sun: f32,
    pub moon: f32,
    pub ambient_day: f32,
    pub ambient_night: f32,
}

impl Default for DayClock {
    fn default() -> Self {
        Self {
            hour: 10.0,
            rate: 0.02,
            dusk: 18.0,
            dawn: 5.0,
            twilight: 1.5,
            noon_from: 150.0,
            noon_height: 52.0,
            moon_from: 20.0,
            moon_height: 24.0,
            sun: 9000.0,
            moon: 220.0,
            ambient_day: 700.0,
            ambient_night: 12.0,
        }
    }
}

impl DayClock {
    /// 0 by day, 1 by night, between them at dusk and dawn.
    pub fn night(&self) -> f32 {
        let len = self.twilight.max(0.001);
        if self.hour >= self.dusk {
            ((self.hour - self.dusk) / len).min(1.0)
        } else {
            1.0 - ((self.hour - self.dawn) / len).clamp(0.0, 1.0)
        }
    }
}

/// A light that burns at night. The package writes the intensity of the `PointLight` or `SpotLight` beside it.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct NightLamp {
    /// In lumens, when it is night.
    pub intensity: f32,
    /// How unsteady the flame is, 0 to 1.
    pub flicker: f32,
    /// When in the dusk it comes on, 0 to 1.
    pub from: f32,
}

impl Default for NightLamp {
    fn default() -> Self {
        Self { intensity: 200_000.0, flicker: 0.1, from: 0.25 }
    }
}

/// Seen when `night` is past `from`.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
#[require(Visibility)]
pub struct NightOnly {
    pub from: f32,
}

impl Default for NightOnly {
    fn default() -> Self {
        Self { from: 0.3 }
    }
}

/// Points the light down from a place in the sky: `from` in degrees (0 is -Z, 90 is +X), `height` over the horizon.
fn aim(from: f32, height: f32) -> Quat {
    let (a, h) = (from.to_radians(), height.to_radians());
    let to = Vec3::new(a.sin() * h.cos(), h.sin(), -a.cos() * h.cos());
    Transform::from_translation(to).looking_at(Vec3::ZERO, Vec3::Y).rotation
}

fn run_clock(time: Res<Time>, mut clocks: Query<(&mut DayClock, &mut Transform, Option<&mut DirectionalLight>)>, ambient: Option<ResMut<GlobalAmbientLight>>) {
    let Some((mut c, mut tf, light)) = clocks.iter_mut().next() else { return };
    if c.rate != 0.0 {
        c.hour = (c.hour + c.rate * time.delta_secs()).rem_euclid(24.0);
    }
    let night = c.night();
    // the sun goes in the first half of the twilight, the moon comes in the second
    let (sun, moon) = ((1.0 - night * 2.0).clamp(0.0, 1.0), (night * 2.0 - 1.0).clamp(0.0, 1.0));
    let (from, height, lux, color) = if night < 0.5 {
        let f = ((c.hour - c.dawn - c.twilight * 0.5) / (c.dusk - c.dawn).max(0.1)).clamp(0.0, 1.0);
        let up = (f * std::f32::consts::PI).sin();
        let warm = (1.0 - up).powi(2);
        let color = Vec3::new(1.0, 0.96, 0.88).lerp(Vec3::new(1.0, 0.58, 0.30), warm);
        (c.noon_from + (f - 0.5) * 130.0, (up * c.noon_height).max(5.0), c.sun * (0.35 + 0.65 * up) * sun, color)
    } else {
        let long = 24.0 - c.dusk + c.dawn;
        let f = ((c.hour - c.dusk).rem_euclid(24.0) / long.max(0.1)).clamp(0.0, 1.0);
        (c.moon_from + (f - 0.5) * 50.0, c.moon_height, c.moon * moon, Vec3::new(0.86, 0.90, 1.0))
    };
    tf.rotation = aim(from, height);
    if let Some(mut l) = light {
        l.illuminance = lux;
        l.color = Color::srgb(color.x, color.y, color.z);
    }
    if let Some(mut a) = ambient {
        a.brightness = c.ambient_day + (c.ambient_night - c.ambient_day) * night;
        a.color = Color::srgb(0.80, 0.88, 1.0);
    }
}

fn light_lamps(time: Res<Time>, clocks: Query<&DayClock>, mut lamps: Query<(Entity, &NightLamp, Option<&mut PointLight>, Option<&mut SpotLight>)>, mut only: Query<(&NightOnly, &mut Visibility)>) {
    let Some(night) = clocks.iter().next().map(DayClock::night) else { return };
    let t = time.elapsed_secs();
    for (e, lamp, point, spot) in &mut lamps {
        let on = ((night - lamp.from) / 0.15).clamp(0.0, 1.0);
        let own = (e.to_bits() % 97) as f32;
        let shake = (t * 9.1 + own).sin() * 0.5 + (t * 23.7 + own * 3.0).sin() * 0.3 + (t * 3.3 + own).sin() * 0.2;
        let v = lamp.intensity * on * (1.0 + 0.35 * lamp.flicker * shake);
        if let Some(mut l) = point {
            l.intensity = v;
        }
        if let Some(mut l) = spot {
            l.intensity = v;
        }
    }
    for (o, mut v) in &mut only {
        v.set_if_neq(if night > o.from { Visibility::Inherited } else { Visibility::Hidden });
    }
}

/// The `day` module: what scripts can call.
pub struct Api;
#[gobo::module(name = "day", ctx = HostCtx)]
impl Api {
    /// The hour of the scene's `DayClock`, 0 to 24 (12 without one).
    pub fn hour(ctx: &mut HostCtx) -> f64 {
        let world = ctx.world();
        world.query::<&DayClock>().iter(world).next().map_or(12.0, |c| c.hour as f64)
    }
    /// Sets the clock.
    pub fn set_hour(ctx: &mut HostCtx, hour: f64) {
        let world = ctx.world();
        for mut c in world.query::<&mut DayClock>().iter_mut(world) {
            c.hour = (hour as f32).rem_euclid(24.0);
        }
    }
    /// Hours that pass in a second; 0 stops the clock.
    pub fn set_rate(ctx: &mut HostCtx, rate: f64) {
        let world = ctx.world();
        for mut c in world.query::<&mut DayClock>().iter_mut(world) {
            c.rate = rate as f32;
        }
    }
    /// 0 by day, 1 by night, between them at dusk and dawn.
    pub fn night(ctx: &mut HostCtx) -> f64 {
        let world = ctx.world();
        world.query::<&DayClock>().iter(world).next().map_or(0.0, |c| c.night() as f64)
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.daylight: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.register_gobo_reflected::<DayClock>();
        app.register_gobo_reflected::<NightLamp>();
        app.register_gobo_reflected::<NightOnly>();
        app.add_systems(Update, (run_clock, light_lamps).chain().after(ScriptSet::Update));
    }
}

/// The text of `scripts/host.goboi`: the interface of the components and of `day` for the language server.
pub fn interface() -> String {
    let mut app = App::new();
    app.register_type::<DayClock>().register_type::<NightLamp>().register_type::<NightOnly>();
    let registry = app.world().resource::<AppTypeRegistry>().read();
    let of = |id| bevy_gobo::ReflectCodec::goboi_of(&registry, id).expect("crosses into Gobo");
    format!(
        "// The interface of prism.daylight (made by `cargo test` in crate/): its components and the day module.\n{}{}{}{}",
        of(std::any::TypeId::of::<DayClock>()),
        of(std::any::TypeId::of::<NightLamp>()),
        of(std::any::TypeId::of::<NightOnly>()),
        Api::module().goboi()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_night_comes_and_goes() {
        let at = |hour| DayClock { hour, ..default() }.night();
        assert_eq!((at(12.0), at(17.9), at(22.0), at(3.0), at(8.0)), (0.0, 0.0, 1.0, 1.0, 0.0));
        assert!((at(18.75) - 0.5).abs() < 1e-3 && (at(5.75) - 0.5).abs() < 1e-3);
    }

    #[test]
    fn the_light_comes_down_from_where_it_is_said() {
        let d = aim(90.0, 45.0) * Vec3::NEG_Z;
        assert!((d - Vec3::new(-1.0, -1.0, 0.0).normalize()).length() < 1e-4, "{d}");
    }
}
