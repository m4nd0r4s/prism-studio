//! `prism.watercolour`: a game that looks painted. It adds
//!
//! * [`Wash`], for the camera: the picture becomes watercolour by day and charcoal by night;
//! * [`WashBeam`], for a search light: its beam and its pool of light are painted at night;
//! * [`WashAnchor`], for something that moves close to the camera: the paint moves with it;
//! * the Gobo host module `wash` (`set_night`, `night`, `set_strength`).
//!
//! The surface shader and the older effects of the package are plain assets.
use bevy::core_pipeline::prepass::{DepthPrepass, NormalPrepass};
use bevy::prelude::*;
use bevy_gobo::{GoboAppExt, GoboRuntime, HostCtx};
use bevy_prism::prelude::*;
use gobo::EntityId;

/// Paints what the camera sees. The camera gets the depth and normal prepasses it needs, and no MSAA.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
#[require(DepthPrepass, NormalPrepass, Msaa::Off)]
pub struct Wash {
    /// 0 is watercolour, 1 is charcoal; between them the soot comes in from one side.
    pub night: f32,
    /// How much of the effect is on: 0 is the plain picture.
    pub strength: f32,
    pub paper: Color,
    /// The sky, which the effect paints where the scene has nothing.
    pub horizon: Color,
    pub zenith: Color,
    /// 0 a clear sky, 1 an overcast one.
    pub clouds: f32,
    /// How quickly things fade into the horizon (per metre).
    pub haze: f32,
    /// Height of a flat water that is not in the depth prepass (`prism.sea`); very low for none.
    pub water: f32,
    /// Saturation of the washes.
    pub colour: f32,
    /// How flat the washes are: 0 keeps the shading, 1 has six tones.
    pub steps: f32,
    /// How unsteady the hand is.
    pub wobble: f32,
    /// How much a colour runs into the next.
    pub bleed: f32,
    /// Pigment that gathers at the rim of a wash.
    pub rims: f32,
    /// Pigment in the grain of the paper.
    pub granulation: f32,
    /// Blooms and tide marks.
    pub stains: f32,
    /// Paper left white beside a line.
    pub gaps: f32,
    /// The pencil by day, the chalk by night.
    pub pencil: f32,
    /// The white border of the sheet.
    pub border: f32,
    /// How bright moonlight counts in the charcoal.
    pub moon_gain: f32,
    /// How bright something must be at night to be in oil paint.
    pub lamp: f32,
    /// New lines this many times a second, 0 for lines that keep still.
    pub boil: f32,
    /// How far the soot has come in from the border of the sheet: 0 not at all, 1 to a small hole in the middle (fear, a faint, the end of a scene).
    pub closing: f32,
}

impl Default for Wash {
    fn default() -> Self {
        Self {
            night: 0.0,
            strength: 1.0,
            paper: Color::srgb(0.965, 0.945, 0.895),
            horizon: Color::srgb(0.86, 0.88, 0.84),
            zenith: Color::srgb(0.42, 0.62, 0.74),
            clouds: 0.5,
            haze: 0.0010,
            water: -1.0e6,
            colour: 1.25,
            steps: 0.65,
            wobble: 1.0,
            bleed: 1.0,
            rims: 1.0,
            granulation: 1.0,
            stains: 1.0,
            gaps: 1.0,
            pencil: 0.6,
            border: 1.0,
            moon_gain: 6.0,
            lamp: 0.16,
            boil: 0.0,
            closing: 0.0,
        }
    }
}

/// The paint of what is within `radius` of this entity moves and turns with it. For the one thing that moves
/// near the camera (the player's boat, a car); without it the stains of the world slide over it.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
#[require(Transform)]
pub struct WashAnchor {
    pub radius: f32,
}

impl Default for WashAnchor {
    fn default() -> Self {
        Self { radius: 5.0 }
    }
}

/// A search light, a head lamp, a lighthouse: the paint of the night shows its beam in the air and a pool of colour where it
/// falls, on water too. It shines along -Z of this entity, usually a `SpotLight` with about the same angle, which lights the things
/// themselves. One beam is painted: the strongest.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
#[require(Transform)]
pub struct WashBeam {
    /// Metres to where it ends or meets something (a script can cast a ray).
    pub length: f32,
    /// Radians from the middle to the edge.
    pub spread: f32,
    /// How wide it is where it begins, in metres.
    pub mouth: f32,
    /// How much it shows in the air, 0 to 1.
    pub air: f32,
    /// How much it shows on what it falls on, 0 to 1.
    pub pool: f32,
    pub color: Color,
}

impl Default for WashBeam {
    fn default() -> Self {
        Self { length: 120.0, spread: 0.2, mouth: 0.2, air: 0.6, pool: 1.0, color: Color::srgb(1.0, 0.80, 0.42) }
    }
}

#[derive(PostProcessMaterial, Component, Clone)]
#[post(shader = "packages/prism_watercolour/post/wash.wesl", stage = AfterTonemap, order = 0, name = "wash_post", reads(depth, normal))]
pub struct WashPost {
    #[param]
    paper: LinearRgba,
    #[param]
    horizon: LinearRgba,
    #[param]
    zenith: LinearRgba,
    /// Direction to the brightest directional light: the sun, or the moon.
    #[param]
    sun: Vec4,
    /// `xyz` the anchor, `w` its radius.
    #[param]
    anchor: Vec4,
    #[param]
    anchor_turn: Vec4,
    /// `xyz` where the beam begins, `w` its length.
    #[param]
    beam: Vec4,
    /// `xyz` where it shines, `w` its spread.
    #[param]
    beam_to: Vec4,
    /// `rgb`, and how much it shows in the air.
    #[param]
    beam_color: Vec4,
    /// Its mouth, and how much it shows on things.
    #[param]
    beam_more: Vec4,
    #[param]
    night: f32,
    #[param]
    strength: f32,
    #[param]
    clouds: f32,
    #[param]
    haze: f32,
    #[param]
    water: f32,
    #[param]
    colour: f32,
    #[param]
    steps: f32,
    #[param]
    wobble: f32,
    #[param]
    bleed: f32,
    #[param]
    rims: f32,
    #[param]
    granulation: f32,
    #[param]
    stains: f32,
    #[param]
    gaps: f32,
    #[param]
    pencil: f32,
    #[param]
    border: f32,
    #[param]
    moon_gain: f32,
    #[param]
    lamp: f32,
    #[param]
    boil: f32,
    #[param]
    closing: f32,
}

/// The shader mixes paint as it looks, not as light: colours go to it in display values.
fn shown(c: Color) -> LinearRgba {
    let s = c.to_srgba();
    LinearRgba::new(s.red, s.green, s.blue, 1.0)
}

#[allow(clippy::type_complexity)]
fn sync(
    mut commands: Commands,
    mut cameras: Query<(Entity, &Wash, Option<&mut WashPost>)>,
    bare: Query<Entity, (With<WashPost>, Without<Wash>)>,
    lights: Query<(&DirectionalLight, &GlobalTransform)>,
    anchors: Query<(&WashAnchor, &GlobalTransform)>,
    beams: Query<(&WashBeam, &GlobalTransform, Option<&InheritedVisibility>)>,
) {
    for e in &bare {
        commands.entity(e).remove::<WashPost>();
    }
    let sun = lights
        .iter()
        .max_by(|a, b| a.0.illuminance.total_cmp(&b.0.illuminance))
        .map_or(Vec3::Y, |(_, t)| t.back().as_vec3());
    let (anchor, turn) = anchors.iter().next().map_or((Vec4::ZERO, Quat::IDENTITY), |(a, t)| {
        let (_, r, p) = t.to_scale_rotation_translation();
        (p.extend(a.radius), r)
    });
    let beam = beams
        .iter()
        .filter(|(b, _, seen)| b.length > 0.0 && seen.is_none_or(|v| v.get()))
        .max_by(|a, b| (a.0.air + a.0.pool).total_cmp(&(b.0.air + b.0.pool)));
    let (beam, beam_to, beam_color, beam_more) = beam.map_or((Vec4::ZERO, Vec4::NEG_Z, Vec4::ZERO, Vec4::ZERO), |(b, t, _)| {
        let c = b.color.to_srgba();
        (
            t.translation().extend(b.length),
            t.forward().as_vec3().extend(b.spread.clamp(0.01, 1.2)),
            Vec4::new(c.red, c.green, c.blue, b.air),
            Vec4::new(b.mouth.max(0.01), b.pool, 0.0, 0.0),
        )
    });
    for (e, w, post) in &mut cameras {
        let next = WashPost {
            paper: shown(w.paper),
            horizon: shown(w.horizon),
            zenith: shown(w.zenith),
            sun: sun.extend(0.0),
            anchor,
            anchor_turn: Vec4::from(turn),
            beam,
            beam_to,
            beam_color,
            beam_more,
            night: w.night.clamp(0.0, 1.0),
            strength: w.strength.clamp(0.0, 1.0),
            clouds: w.clouds,
            haze: w.haze,
            water: w.water,
            colour: w.colour,
            steps: w.steps,
            wobble: w.wobble,
            bleed: w.bleed,
            rims: w.rims,
            granulation: w.granulation,
            stains: w.stains,
            gaps: w.gaps,
            pencil: w.pencil,
            border: w.border,
            moon_gain: w.moon_gain,
            lamp: w.lamp,
            boil: w.boil,
            closing: w.closing.clamp(0.0, 1.0),
        };
        match post {
            Some(mut p) => *p = next,
            None => {
                commands.entity(e).insert(next);
            }
        }
    }
}

/// The `wash` module: what scripts can call.
pub struct Api;
#[gobo::module(name = "wash", ctx = HostCtx)]
impl Api {
    /// 0 is the watercolour of the day, 1 the charcoal of the night, between them the dusk.
    pub fn set_night(ctx: &mut HostCtx, night: f64) {
        let world = ctx.world();
        for mut w in world.query::<&mut Wash>().iter_mut(world) {
            w.night = night.clamp(0.0, 1.0) as f32;
        }
    }
    /// The `night` of the painted camera (0 without one).
    pub fn night(ctx: &mut HostCtx) -> f64 {
        let world = ctx.world();
        world.query::<&Wash>().iter(world).next().map_or(0.0, |w| w.night as f64)
    }
    /// How far the `WashBeam` of `light` goes: to what it falls on.
    pub fn set_beam_length(ctx: &mut HostCtx, light: EntityId, length: f64) {
        if let Some(mut b) = ctx.world().get_mut::<WashBeam>(Entity::from_bits(light.0)) {
            b.length = length as f32;
        }
    }
    /// How wide the `WashBeam` of `light` opens, in radians from the middle to the edge: a lamp that is focused. The `SpotLight`
    /// beside it, if there is one, opens as much.
    pub fn set_beam_spread(ctx: &mut HostCtx, light: EntityId, spread: f64) {
        let e = Entity::from_bits(light.0);
        let spread = (spread as f32).clamp(0.01, 1.2);
        if let Some(mut b) = ctx.world().get_mut::<WashBeam>(e) {
            b.spread = spread;
        }
        if let Some(mut l) = ctx.world().get_mut::<SpotLight>(e) {
            l.outer_angle = spread * 1.28;
            l.inner_angle = spread * 0.8;
        }
    }
    /// The colour of the `WashBeam` of `light` (0 to 1 each), and of the `SpotLight` beside it; `air` is how much of the beam shows
    /// in the air.
    pub fn set_beam_color(ctx: &mut HostCtx, light: EntityId, red: f64, green: f64, blue: f64, air: f64) {
        let e = Entity::from_bits(light.0);
        let color = Color::srgb(red as f32, green as f32, blue as f32);
        if let Some(mut b) = ctx.world().get_mut::<WashBeam>(e) {
            b.color = color;
            b.air = (air as f32).clamp(0.0, 1.0);
        }
        if let Some(mut l) = ctx.world().get_mut::<SpotLight>(e) {
            l.color = color;
        }
    }
    /// How far soot comes in from the border of the sheet, 0 to 1: the eyes narrow with fear, or a scene ends.
    pub fn set_closing(ctx: &mut HostCtx, closing: f64) {
        let world = ctx.world();
        for mut w in world.query::<&mut Wash>().iter_mut(world) {
            w.closing = closing.clamp(0.0, 1.0) as f32;
        }
    }
    /// The lines are drawn again this many times a second (0: they keep still): an unsteady hand.
    pub fn set_boil(ctx: &mut HostCtx, times: f64) {
        let world = ctx.world();
        for mut w in world.query::<&mut Wash>().iter_mut(world) {
            w.boil = times.clamp(0.0, 24.0) as f32;
        }
    }
    /// How much of the effect is on, 0 to 1.
    pub fn set_strength(ctx: &mut HostCtx, strength: f64) {
        let world = ctx.world();
        for mut w in world.query::<&mut Wash>().iter_mut(world) {
            w.strength = strength.clamp(0.0, 1.0) as f32;
        }
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.watercolour: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        // its colours do not cross into Gobo yet: scenes and the Studio see it, scripts use the module
        app.register_type::<Wash>();
        app.register_gobo_reflected::<WashAnchor>();
        app.register_type::<WashBeam>();
        // a headless app (tests, tools) has no renderer
        if app.is_plugin_added::<bevy::pbr::PbrPlugin>() {
            app.add_post_process_material::<WashPost>();
            app.add_systems(PostUpdate, sync.after(TransformSystems::Propagate));
        }
    }
}

/// The text of `scripts/host.goboi`: the interface of the components and of `wash` for the language server.
pub fn interface() -> String {
    let mut app = App::new();
    app.register_type::<WashAnchor>();
    let registry = app.world().resource::<AppTypeRegistry>().read();
    let of = |id| bevy_gobo::ReflectCodec::goboi_of(&registry, id).expect("crosses into Gobo");
    format!(
        "// The interface of prism.watercolour (made by `cargo test` in crate/): its components and the wash module.\n{}{}",
        of(std::any::TypeId::of::<WashAnchor>()),
        Api::module().goboi()
    )
}
