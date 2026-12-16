//! `prism.minimap`: a runtime package. It adds
//!
//! * [`Minimap`], a component for a node of a UI document: the map is drawn in it,
//! * [`MapPin`], a component for anything in the world that shows on the map,
//! * the Gobo host module `minimap`, and
//! * the resources a game fills: [`MapPicture`] (the ground), [`MapView`] (who is in the middle), [`MapGuide`] (goal and route)
//!   and [`MapDots`] (a crowd).
mod draw;

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_gobo::{GoboRuntime, HostCtx};
use gobo::EntityId;
use gobo::core::schema::Value;

pub use draw::{Canvas, Scene};

/// The node of a UI document where the map is drawn. Give it a size that is a multiple of `texels`.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component, Default)]
pub struct Minimap {
    /// Texels a side.
    pub texels: u32,
    /// Metres from the middle to the rim.
    pub reach: f32,
    /// Show the compass around the map. A game can keep it for those who carry one.
    pub compass: bool,
}

impl Default for Minimap {
    fn default() -> Self {
        Minimap {
            texels: 104,
            reach: 60.0,
            compass: true,
        }
    }
}

#[derive(Reflect, Clone, Copy, Default, Debug, PartialEq, Eq)]
#[reflect(Default)]
pub enum PinLook {
    #[default]
    Person,
    Foe,
    Place,
}

/// Shows its entity on the map.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component, Default)]
pub struct MapPin {
    pub look: PinLook,
    pub shown: bool,
}

impl Default for MapPin {
    fn default() -> Self {
        MapPin {
            look: PinLook::default(),
            shown: true,
        }
    }
}

/// The ground seen from above, a colour for every square of the world. x grows to the right, z down.
#[derive(Resource, Default)]
pub struct MapPicture {
    pub width: u32,
    pub height: u32,
    /// The corner with the smallest x and z, in metres.
    pub corner: Vec2,
    pub texels_per_metre: f32,
    pub colours: Vec<[u8; 3]>,
}

impl MapPicture {
    pub fn at(&self, p: Vec2) -> Option<[u8; 3]> {
        let q = (p - self.corner) * self.texels_per_metre;
        (q.x >= 0.0 && q.y >= 0.0 && q.x < self.width as f32 && q.y < self.height as f32)
            .then(|| self.colours[q.y as usize * self.width as usize + q.x as usize])
    }

    /// Paints a rectangle turned around the vertical axis, as objects turn in the world.
    pub fn rectangle(&mut self, centre: Vec2, size: Vec2, turn: f32, colour: [u8; 3]) {
        let (s, c) = turn.sin_cos();
        let reach = size.length() * 0.5;
        let k = self.texels_per_metre;
        let from = ((centre - reach - self.corner) * k)
            .max(Vec2::ZERO)
            .as_uvec2();
        let to = ((centre + reach - self.corner) * k)
            .max(Vec2::ZERO)
            .as_uvec2()
            + 1;
        for y in from.y..to.y.min(self.height) {
            for x in from.x..to.x.min(self.width) {
                let d = (Vec2::new(x as f32, y as f32) + 0.5) / k + self.corner - centre;
                let inside = Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c).abs();
                if inside.x <= size.x * 0.5 && inside.y <= size.y * 0.5 {
                    self.colours[(y * self.width + x) as usize] = colour;
                }
            }
        }
    }
}

/// Who is in the middle of the map. The game keeps it current.
#[derive(Resource, Default)]
pub struct MapView {
    pub centre: Vec3,
    /// The turn of the camera around the vertical axis, in radians.
    pub turn: f32,
    /// Where the one in the middle faces (0 is +z).
    pub heading: f32,
}

/// Where to go. Scripts set the goal (`minimap::goal`); a game with streets fills the route (x, z), from the middle to the goal.
#[derive(Resource, Default)]
pub struct MapGuide {
    pub goal: Option<Vec3>,
    pub route: Vec<Vec2>,
    /// Where the player does not want to see the way.
    pub hidden: HiddenWays,
}

/// The places that can show the way. The package draws the one on the map; the ground and the edge belong to the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Map,
    Ground,
    Edge,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HiddenWays([bool; 3]);

impl HiddenWays {
    pub fn set(&mut self, way: Way, hidden: bool) {
        self.0[way as usize] = hidden;
    }
}

const TYPES: &str = "/// Where the way to the goal shows: dots on the map, a trail on the ground, a mark at the edge of the screen.\n\
     @module(\"minimap\") enum Way { Map, Ground, Edge }\n";

impl MapGuide {
    pub fn shows(&self, way: Way) -> bool {
        self.goal.is_some() && !self.hidden.0[way as usize]
    }

    /// Points `step` metres apart along the route, the closest to its start first, for at most `reach` metres. They are counted
    /// from the goal, so they stand still on the ground while one walks.
    pub fn trail(&self, step: f32, reach: f32) -> Vec<Vec2> {
        let mut points = Vec::new();
        let (mut left, mut walked) = (step, 0.0);
        for pair in self.route.windows(2).rev() {
            let (from, to) = (pair[1], pair[0]);
            let length = from.distance(to);
            while left <= length {
                points.push((walked + left, from.lerp(to, left / length.max(1e-4))));
                left += step;
            }
            left -= length;
            walked += length;
        }
        points.iter().rev().take_while(|p| walked - p.0 <= reach).map(|p| p.1).collect()
    }

    /// Metres left along the route, or in a straight line without one.
    pub fn distance(&self, from: Vec3) -> f32 {
        match self.goal {
            Some(_) if self.route.len() > 1 => {
                from.xz().distance(self.route[1])
                    + self.route[1..]
                        .windows(2)
                        .map(|w| w[0].distance(w[1]))
                        .sum::<f32>()
            }
            Some(goal) => from.xz().distance(goal.xz()),
            None => 0.0,
        }
    }
}

/// Points (x, z) that show as small dots without an entity of their own, such as a crowd.
#[derive(Resource, Default)]
pub struct MapDots(pub Vec<Vec2>);

/// Seconds between two drawings.
const PACE: f32 = 1.0 / 30.0;

fn open(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    maps: Query<(Entity, &Minimap), Added<Minimap>>,
) {
    for (entity, map) in &maps {
        let side = map.texels.clamp(16, 512);
        let size = Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        };
        let mut image = Image::new_fill(
            size,
            TextureDimension::D2,
            &[0; 4],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        image.sampler = ImageSampler::nearest();
        commands
            .entity(entity)
            .insert(ImageNode::new(images.add(image)));
    }
}

fn redraw(
    time: Res<Time<Real>>,
    (picture, view, guide, dots): (Res<MapPicture>, Res<MapView>, Res<MapGuide>, Res<MapDots>),
    maps: Query<(&Minimap, &ImageNode)>,
    pins: Query<(&MapPin, &GlobalTransform)>,
    mut images: ResMut<Assets<Image>>,
    mut wait: Local<f32>,
) {
    *wait -= time.delta_secs();
    if *wait > 0.0 || maps.is_empty() {
        return;
    }
    *wait = PACE;
    let pins: Vec<(Vec2, PinLook)> = pins
        .iter()
        .filter(|p| p.0.shown)
        .map(|(pin, at)| (at.translation().xz(), pin.look))
        .collect();
    for (map, node) in &maps {
        let Some(mut image) = images.get_mut(&node.image) else {
            continue;
        };
        let mut canvas = Canvas::new(image.width());
        Scene {
            picture: &picture,
            centre: view.centre.xz(),
            turn: view.turn,
            heading: view.heading,
            reach: map.reach.max(1.0),
            dots: &dots.0,
            pins: &pins,
            goal: guide.goal.map(|g| g.xz()),
            route: if guide.shows(Way::Map) { &guide.route } else { &[] },
            compass: map.compass,
            now: time.elapsed_secs(),
        }
        .draw(&mut canvas);
        image.data = Some(canvas.data);
    }
}

/// The `minimap` module: what scripts can call.
pub struct MinimapApi;
#[gobo::module(name = "minimap", ctx = HostCtx)]
impl MinimapApi {
    /// Marks where to go. Far away, the mark stays on the rim and points there.
    #[gobo(values, sig = "(at: Vec3)")]
    pub fn goal(ctx: &mut HostCtx, at: Value) {
        if let Value::Vec(v) = &at
            && let [x, y, z] = v[..]
        {
            ctx.world().resource_mut::<MapGuide>().goal =
                Some(Vec3::new(x as f32, y as f32, z as f32));
        }
    }
    /// Nowhere to go any more.
    pub fn clear_goal(ctx: &mut HostCtx) {
        let mut guide = ctx.world().resource_mut::<MapGuide>();
        guide.goal = None;
        guide.route.clear();
    }
    /// Metres left to the goal, along the route when there is one. 0 without a goal.
    pub fn distance(ctx: &mut HostCtx) -> f64 {
        let world = ctx.world();
        let from = world.resource::<MapView>().centre;
        world.resource::<MapGuide>().distance(from) as f64
    }
    /// Shows or hides the way on the map, on the ground or at the edge of the screen: a choice for the settings of the game.
    #[gobo(sig = "(way: Way, shown: bool)")]
    pub fn show_way(ctx: &mut HostCtx, way: i64, shown: bool) {
        let way = [Way::Map, Way::Ground, Way::Edge][way.clamp(0, 2) as usize];
        ctx.world().resource_mut::<MapGuide>().hidden.set(way, !shown);
    }
    /// Metres from the middle of the map to its rim.
    pub fn reach(ctx: &mut HostCtx, metres: f64) {
        let world = ctx.world();
        for mut map in world.query::<&mut Minimap>().iter_mut(world) {
            map.reach = metres as f32;
        }
    }
    /// Shows or hides the compass around the map.
    pub fn compass(ctx: &mut HostCtx, shown: bool) {
        let world = ctx.world();
        for mut map in world.query::<&mut Minimap>().iter_mut(world) {
            map.compass = shown;
        }
    }
    /// Shows or hides the pin of an entity that has a `MapPin`.
    pub fn show_pin(ctx: &mut HostCtx, pin: EntityId, shown: bool) {
        if let Some(mut pin) = ctx.world().get_mut::<MapPin>(Entity::from_bits(pin.0)) {
            pin.shown = shown;
        }
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.minimap: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_interface(TYPES);
        scripts.add_module(MinimapApi::module());
        app.register_type::<Minimap>()
            .register_type::<MapPin>()
            .init_resource::<MapPicture>()
            .init_resource::<MapView>()
            .init_resource::<MapGuide>()
            .init_resource::<MapDots>()
            .add_systems(Update, open)
            .add_systems(PostUpdate, redraw.after(TransformSystems::Propagate));
    }
}

/// The text of `scripts/host.goboi`: the interface of `minimap` for the language server.
pub fn interface() -> String {
    format!(
        "// The interface of prism.minimap (made by `cargo test` in crate/): the minimap module.\n{TYPES}{}",
        MinimapApi::module().goboi()
    )
}
