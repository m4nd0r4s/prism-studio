//! `prism.buildings`: buildings you can tell apart from above.
//!
//! A building type is two things written as data (the game's `assets/data/buildings.json`, see `book`):
//!
//! * a **shell**, the look of the region (stone in the cold, mud in the dry, stilts in the wet, timber in the forest): its colours (`$stone`, `$roof`...) and the pieces every
//!   special building of the place gets (a landing, lanterns at the door...);
//! * a **kit**, the identity of the trade: a feature on the roof, one accent colour, a big sign with the trade's symbol that turns to face the camera, props in the yard,
//!   smoke or steam at the hours the trade works, a lamp that burns at night.
//!
//! The game puts a [`Building`] on each house of the city (the scene does it) with a `kind` (`smithy`, `bakery`...); a kind with a kit is dressed once its house mesh is loaded, a kind
//! with none stays a plain house. The numbers of a kit are written against the building's measures and the height of its own roof (`roof(x, z)`), so one kit sits on roofs of any shape.
//! A new type is a new kit in the JSON: no code.
//!
//! The crate does not know the game's surface: every part it spawns has a [`KitPart`], and the game gives it its material (`solid`: the surface that is cut away between the player
//! and the camera; not solid: the one that is not). The game also tells the crate where the camera and the player are ([`BuildingEye`], [`BuildingFocus`]) and what time it is
//! ([`BuildingClock`]).
use std::collections::HashMap;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};

pub mod bake;
pub mod book;
pub mod expr;

pub use book::{Book, Kit, Look, Shape, When};

use bake::{Mesher, RoofMap, place, vertex_colour};
use book::{Plan, Shell};

/// A house of the city: the scene says what it is (`kind` is empty for a plain home) and how big.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component, Default)]
pub struct Building {
    pub number: i32,
    /// tavern, temple, bakery.. (empty: a home)
    pub kind: String,
    pub width: f32,
    pub depth: f32,
    pub height: f32,
}

/// The book of shells and kits the game loaded.
#[derive(Resource, Default)]
pub struct BuildingBook(pub Book);

/// The region of the world the city is in (it picks the shell).
#[derive(Resource, Default)]
pub struct BuildingRegion(pub String);

/// The hour of the day and how far into the night the light is (0 day, 1 night): what `when` reads.
#[derive(Resource)]
pub struct BuildingClock {
    pub hour: f32,
    pub night: f32,
}

impl Default for BuildingClock {
    fn default() -> Self {
        BuildingClock { hour: 10.0, night: 0.0 }
    }
}

/// Where the player is: smoke and lamps are only made near it.
#[derive(Resource, Default)]
pub struct BuildingFocus(pub Vec3);

/// The camera that signs turn to face.
#[derive(Component)]
pub struct BuildingEye;

/// What the crate has made, for tests and for scripts.
#[derive(Resource, Default, Debug)]
pub struct Dressing {
    pub buildings: usize,
    pub parts: usize,
    pub signs: usize,
    pub emitters: usize,
    pub lamps: usize,
    pub puffs: usize,
}

/// A house that has been looked at (dressed, or left plain).
#[derive(Component)]
pub struct Dressed;

/// A solid of a kit: the game gives it a surface.
#[derive(Component)]
pub struct KitPart {
    /// Cut away between the player and the camera, like the house it is on.
    pub solid: bool,
}

#[derive(Component)]
struct Gate(When);

#[derive(Component)]
struct KitSign;

#[derive(Component)]
struct Emitter {
    spec: book::Smoke,
    mesh: Handle<Mesh>,
    carry: f32,
}

#[derive(Component)]
struct KitLamp {
    power: f32,
    when: When,
    flicker: f32,
    seed: f32,
}

#[derive(Component)]
struct Puff {
    age: f32,
    life: f32,
    size: f32,
    velocity: Vec3,
}

/// Puffs alive at once, all over the city.
const MAX_PUFFS: usize = 360;
/// Metres from the player within which smoke is made and lamps burn.
const SMOKE_REACH: f32 = 95.0;
const LAMP_REACH: f32 = 70.0;
/// Houses dressed in one frame.
const PER_FRAME: usize = 24;

/// The value (0 to 1) of a time of the day.
pub fn gate(book: &Book, clock: &BuildingClock, when: When) -> f32 {
    let within = |[from, to]: [f32; 2]| if from <= to { clock.hour >= from && clock.hour < to } else { clock.hour >= from || clock.hour < to };
    match when {
        When::Always => 1.0,
        When::Day => 1.0 - clock.night,
        When::Night => clock.night,
        When::Morning => within(book.hours.morning) as u8 as f32,
        When::Working => within(book.hours.working) as u8 as f32,
    }
}

fn magenta() -> [u8; 3] {
    [255, 0, 255]
}

struct Colours<'a> {
    book: &'a Book,
    shell: &'a Shell,
    accent: &'a str,
}

impl Colours<'_> {
    fn get(&self, text: &str) -> [u8; 3] {
        self.book.colour(text, self.shell, self.accent).unwrap_or_else(|| {
            warn!("prism.buildings: `{text}` is not a colour");
            magenta()
        })
    }
}

fn vec3(n: &[expr::Num; 3], plan: &Plan) -> Vec3 {
    let f = |i: usize| {
        n[i].eval(plan).unwrap_or_else(|e| {
            warn!("prism.buildings: {e}");
            0.0
        })
    };
    Vec3::new(f(0), f(1), f(2))
}

/// The solids of a shell and a kit on a building, in groups by the hours they are there for (and whether they cast a shadow).
fn bake_parts(book: &Book, shell: &Shell, kit: &Kit, plan: &Plan) -> Vec<(When, bool, Mesher)> {
    let colours = Colours { book, shell, accent: &kit.accent };
    let mut groups: HashMap<(When, bool), Mesher> = HashMap::new();
    let pieces = if kit.shell { shell.pieces.iter().chain(kit.pieces.iter()) } else { [].iter().chain(kit.pieces.iter()) };
    for piece in pieces {
        let (at, size) = (vec3(&piece.at, plan), vec3(&piece.size, plan));
        let colour = vertex_colour(colours.get(&piece.colour), piece.look);
        let mesher = groups.entry((piece.when, piece.look == Look::Plain)).or_default();
        for mirror in if piece.mirror { vec![false, true] } else { vec![false] } {
            mesher.solid(piece.shape, piece.sides, &place(at, size, piece.rot, mirror), colour);
        }
    }
    let mut out: Vec<_> = groups.into_iter().map(|((when, shadow), m)| (when, shadow, m)).collect();
    out.sort_by_key(|g| (g.0, g.1));
    out
}

/// The sign: a frame, a board in the accent and the symbol made of small blocks, facing +z.
fn bake_sign(book: &Book, shell: &Shell, kit: &Kit, sign: &book::Sign, size: f32) -> Mesher {
    let colours = Colours { book, shell, accent: &kit.accent };
    let plain = |rgb: [u8; 3]| vertex_colour(rgb, Look::Plain);
    let mut m = Mesher::default();
    let board = if sign.board.is_empty() { "$accent" } else { sign.board.as_str() };
    let frame = plain(colours.get("$wood"));
    let t = size * 0.09;
    m.solid(Shape::Box, 0, &place(Vec3::new(0.0, 0.0, 0.0), Vec3::new(size, size, 0.1), [0.0; 3], false), plain(colours.get(board)));
    for (x, y, w, h) in [(0.0, size / 2.0 - t / 2.0, size + t, t), (0.0, -size / 2.0 + t / 2.0, size + t, t), (size / 2.0 - t / 2.0, 0.0, t, size), (-size / 2.0 + t / 2.0, 0.0, t, size)] {
        m.solid(Shape::Box, 0, &place(Vec3::new(x, y, 0.02), Vec3::new(w, h, 0.16), [0.0; 3], false), frame);
    }
    if let Some(symbol) = book.symbols.get(&sign.symbol) {
        let rows = symbol.grid.len().max(1);
        let cols = symbol.grid.iter().map(|r| r.chars().count()).max().unwrap_or(1).max(1);
        let cell = size * 0.74 / rows.max(cols) as f32;
        let (x0, y0) = (-(cols as f32) * cell / 2.0, (rows as f32) * cell / 2.0);
        for (j, row) in symbol.grid.iter().enumerate() {
            for (i, ch) in row.chars().enumerate() {
                let Some(key) = (ch != '.').then(|| symbol.key.get(&ch.to_string())).flatten() else { continue };
                let at = Vec3::new(x0 + (i as f32 + 0.5) * cell, y0 - (j as f32 + 0.5) * cell, 0.09);
                m.solid(Shape::Box, 0, &place(at, Vec3::new(cell, cell, 0.08), [0.0; 3], false), plain(colours.get(key)));
            }
        }
    }
    m
}

fn dress(
    mut commands: Commands,
    book: Res<BuildingBook>,
    region: Res<BuildingRegion>,
    clock: Res<BuildingClock>,
    houses: Query<(Entity, &Building, Option<&Mesh3d>), Without<Dressed>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut stats: ResMut<Dressing>,
) {
    let book = &book.0;
    if book.kits.is_empty() {
        return;
    }
    let shell = book.shells.get(book.shell_of(&region.0)).or_else(|| book.shells.get(&book.default_shell));
    let Some(shell) = shell else { return };
    let mut done = 0;
    for (entity, building, own) in &houses {
        if done >= PER_FRAME {
            break;
        }
        let Some(kit) = (!building.kind.is_empty()).then(|| book.kit(&building.kind)).flatten() else {
            commands.entity(entity).insert(Dressed);
            continue;
        };
        // the roof of this very house: wait for its mesh to be loaded
        let roofs = match own {
            Some(handle) => match meshes.get(&handle.0) {
                Some(mesh) => Some(RoofMap::of(mesh)),
                None => continue,
            },
            None => None,
        };
        done += 1;
        let top = roofs.as_ref().map_or(building.height, |r| r.top);
        let fallback = top * 0.6;
        let roof = |x: f32, z: f32| roofs.as_ref().and_then(|r| r.height(x, z)).unwrap_or(fallback);
        let plan = Plan { w: building.width, d: building.depth, h: building.height, top, roof: &roof };
        commands.entity(entity).insert(Dressed);
        stats.buildings += 1;
        let mut made = Vec::new();
        for (when, shadow, mesher) in bake_parts(book, shell, &kit, &plan) {
            if mesher.is_empty() {
                continue;
            }
            let visible = gate(book, &clock, when) > 0.5;
            let mut part = commands.spawn((
                Name::new(format!("{} kit", building.kind)),
                KitPart { solid: true },
                Gate(when),
                Mesh3d(meshes.add(mesher.into_mesh())),
                Transform::default(),
                if visible { Visibility::Inherited } else { Visibility::Hidden },
                ChildOf(entity),
            ));
            if !shadow {
                part.insert(NotShadowCaster);
            }
            made.push(part.id());
        }
        stats.parts += made.len();
        if let Some(sign) = &kit.sign {
            let size = sign.size.eval(&plan).unwrap_or(2.0);
            let mesher = bake_sign(book, shell, &kit, sign, size);
            commands.spawn((
                Name::new(format!("{} sign", building.kind)),
                KitPart { solid: false },
                KitSign,
                NotShadowCaster,
                Mesh3d(meshes.add(mesher.into_mesh())),
                Transform::from_translation(vec3(&sign.at, &plan)),
                Visibility::Inherited,
                ChildOf(entity),
            ));
            stats.signs += 1;
        }
        let colours = Colours { book, shell, accent: &kit.accent };
        for spec in &kit.smoke {
            let mut puff = Mesher::default();
            puff.solid(Shape::Ball, 6, &place(Vec3::ZERO, Vec3::ONE, [0.0; 3], false), vertex_colour(colours.get(&spec.colour), spec.look));
            commands.spawn((
                Name::new(format!("{} smoke", building.kind)),
                Emitter { spec: spec.clone(), mesh: meshes.add(puff.into_mesh()), carry: 0.0 },
                Transform::from_translation(vec3(&spec.at, &plan)),
                Visibility::Inherited,
                ChildOf(entity),
            ));
            stats.emitters += 1;
        }
        for (i, lamp) in kit.lamps.iter().chain(shell.lamps.iter()).enumerate() {
            let [r, g, b] = colours.get(&lamp.colour);
            commands.spawn((
                Name::new(format!("{} lamp", building.kind)),
                KitLamp { power: lamp.power, when: lamp.when, flicker: lamp.flicker, seed: building.number as f32 * 1.7 + i as f32 * 3.1 },
                PointLight { color: Color::srgb_u8(r, g, b), intensity: 0.0, range: lamp.range, shadow_maps_enabled: false, ..default() },
                Transform::from_translation(vec3(&lamp.at, &plan)),
                Visibility::Hidden,
                ChildOf(entity),
            ));
            stats.lamps += 1;
        }
    }
}

/// Shows the pieces that belong to this hour.
fn gates(book: Res<BuildingBook>, clock: Res<BuildingClock>, mut parts: Query<(&Gate, &mut Visibility)>) {
    if !clock.is_changed() && !book.is_changed() {
        return;
    }
    for (gate_of, mut visibility) in &mut parts {
        let wanted = if gate(&book.0, &clock, gate_of.0) > 0.5 { Visibility::Inherited } else { Visibility::Hidden };
        visibility.set_if_neq(wanted);
    }
}

/// Signs turn to face the camera, whichever way it is turned.
fn signs(eye: Query<&GlobalTransform, With<BuildingEye>>, globals: Query<&GlobalTransform, Without<KitSign>>, mut signs: Query<(&mut Transform, &ChildOf), With<KitSign>>) {
    let Some(eye) = eye.iter().next() else { return };
    let (_, wanted, _) = eye.to_scale_rotation_translation();
    for (mut transform, parent) in &mut signs {
        let Ok(parent) = globals.get(parent.parent()) else { continue };
        let (_, rotation, _) = parent.to_scale_rotation_translation();
        let local = rotation.inverse() * wanted;
        if transform.rotation.angle_between(local) > 0.002 {
            transform.rotation = local;
        }
    }
}

fn hash(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    (*seed & 0xffff) as f32 / 65535.0
}

/// Chimneys smoke and ovens steam at the hours of the trade, near the player.
fn smoke(
    time: Res<Time>,
    book: Res<BuildingBook>,
    clock: Res<BuildingClock>,
    focus: Res<BuildingFocus>,
    mut commands: Commands,
    mut emitters: Query<(&mut Emitter, &GlobalTransform)>,
    alive: Query<(), With<Puff>>,
    mut seed: Local<u32>,
) {
    if *seed == 0 {
        *seed = 0x9e37_79b9;
    }
    let dt = time.delta_secs().min(0.1);
    let mut count = alive.iter().count();
    for (mut emitter, at) in &mut emitters {
        let at = at.translation();
        if at.distance(focus.0) > SMOKE_REACH || gate(&book.0, &clock, emitter.spec.when) < 0.5 {
            continue;
        }
        emitter.carry += dt * emitter.spec.rate;
        while emitter.carry >= 1.0 {
            emitter.carry -= 1.0;
            if count >= MAX_PUFFS {
                emitter.carry = 0.0;
                break;
            }
            count += 1;
            let jitter = Vec3::new(hash(&mut seed) - 0.5, 0.0, hash(&mut seed) - 0.5) * emitter.spec.size * 0.35;
            let life = emitter.spec.life * (0.85 + 0.3 * hash(&mut seed));
            let drift = Vec3::new(0.35 + 0.25 * hash(&mut seed), 0.0, 0.12 * (hash(&mut seed) - 0.5));
            commands.spawn((
                Name::new("Smoke puff"),
                Puff { age: 0.0, life, size: emitter.spec.size * (0.8 + 0.4 * hash(&mut seed)), velocity: Vec3::Y * emitter.spec.rise + drift },
                KitPart { solid: false },
                NotShadowCaster,
                Mesh3d(emitter.mesh.clone()),
                Transform::from_translation(at + jitter).with_scale(Vec3::splat(0.01)),
                Visibility::Inherited,
            ));
        }
    }
}

fn puffs(time: Res<Time>, mut commands: Commands, mut stats: ResMut<Dressing>, mut puffs: Query<(Entity, &mut Puff, &mut Transform)>) {
    let dt = time.delta_secs().min(0.1);
    let mut alive = 0;
    for (entity, mut puff, mut transform) in &mut puffs {
        puff.age += dt;
        if puff.age >= puff.life {
            commands.entity(entity).despawn();
            continue;
        }
        alive += 1;
        let t = puff.age / puff.life;
        // swells while it climbs, then thins out
        let k = if t < 0.45 { 0.3 + 1.55 * t } else { (1.0 - (t - 0.45) / 0.55).max(0.0) };
        transform.translation += puff.velocity * dt;
        transform.scale = Vec3::splat((puff.size * k).max(0.01));
    }
    stats.puffs = alive;
}

/// Lamps burn at their hours, near the player, and flicker.
fn lamps(time: Res<Time>, book: Res<BuildingBook>, clock: Res<BuildingClock>, focus: Res<BuildingFocus>, mut lamps: Query<(&KitLamp, &mut PointLight, &mut Visibility, &GlobalTransform)>) {
    let now = time.elapsed_secs();
    for (lamp, mut light, mut visibility, at) in &mut lamps {
        let on = gate(&book.0, &clock, lamp.when);
        if on < 0.02 || at.translation().distance(focus.0) > LAMP_REACH {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        visibility.set_if_neq(Visibility::Inherited);
        let flicker = 1.0 + lamp.flicker * (0.6 * (now * 11.0 + lamp.seed).sin() + 0.4 * (now * 5.3 + lamp.seed * 2.0).sin());
        light.intensity = lamp.power * on * flicker;
    }
}

/// The `buildings` Gobo module.
pub struct BuildingsApi;
#[gobo::module(name = "buildings", ctx = HostCtx)]
impl BuildingsApi {
    /// The kinds of building that have a kit.
    pub fn kinds(ctx: &mut HostCtx) -> Vec<String> {
        ctx.world().resource::<BuildingBook>().0.kits.keys().cloned().collect()
    }
    /// Does this kind of building have a kit?
    pub fn has(ctx: &mut HostCtx, kind: String) -> bool {
        ctx.world().resource::<BuildingBook>().0.kits.contains_key(&kind)
    }
    /// The accent colour of a trade's kit as a hex text (`c8583a`), or empty.
    pub fn accent(ctx: &mut HostCtx, kind: String) -> String {
        let book = &ctx.world().resource::<BuildingBook>().0;
        let (Some(kit), Some(shell)) = (book.kit(&kind), book.shells.get(&book.default_shell)) else { return String::new() };
        book.colour(&kit.accent, shell, &kit.accent).map(|c| format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2])).unwrap_or_default()
    }
    /// The name of the symbol on a trade's sign, or empty.
    pub fn symbol(ctx: &mut HostCtx, kind: String) -> String {
        ctx.world().resource::<BuildingBook>().0.kit(&kind).and_then(|k| k.sign).map(|s| s.symbol).unwrap_or_default()
    }
    /// The shell a region of the world wears.
    pub fn shell_of(ctx: &mut HostCtx, region: String) -> String {
        ctx.world().resource::<BuildingBook>().0.shell_of(&region).to_string()
    }
    /// The region the city is in.
    pub fn region(ctx: &mut HostCtx) -> String {
        ctx.world().resource::<BuildingRegion>().0.clone()
    }
    /// How many buildings were dressed with a kit.
    pub fn dressed(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Dressing>().buildings as i64
    }
    /// How many solids, signs, smoke sources and lamps were made.
    pub fn parts(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Dressing>().parts as i64
    }
    pub fn signs(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Dressing>().signs as i64
    }
    pub fn emitters(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Dressing>().emitters as i64
    }
    pub fn lamps(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Dressing>().lamps as i64
    }
    /// Puffs of smoke alive now.
    pub fn puffs(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Dressing>().puffs as i64
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.buildings: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(BuildingsApi::module());
        app.register_type::<Building>()
            .init_resource::<BuildingBook>()
            .init_resource::<BuildingRegion>()
            .init_resource::<BuildingClock>()
            .init_resource::<BuildingFocus>()
            .init_resource::<Dressing>()
            .add_systems(Update, (dress, gates, signs, smoke, puffs, lamps).chain());
    }
}

/// The text of `scripts/host.goboi`: the interface of `buildings` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.buildings (made by `cargo test` in crate/): the buildings module.\n{}", BuildingsApi::module().goboi())
}
