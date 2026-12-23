//! `prism.minimap`: a runtime package. It adds
//!
//! * [`Minimap`], a component for a node of a UI document: the map is drawn in it,
//! * [`MapPin`], a component for anything in the world that shows on the map,
//! * the Gobo host module `minimap`, and
//! * the resources a game fills: [`MapPicture`] (the ground), [`MapView`] (who is in the middle), [`MapGuide`] (goal and route)
//!   and [`MapDots`] (a crowd).
mod draw;
mod known;
mod places;
mod sheet;

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::{RelativeCursorPosition, UiGlobalTransform};
use bevy_gobo::{GoboRuntime, HostCtx};
use gobo::EntityId;
use gobo::core::schema::Value;

pub use draw::{Canvas, Scene, ScenePlace, ground_radius, to_world};
pub use known::{Area, CELL, MapKnown};
pub use places::{HEARD, ICONS, MapPlaces, Place, UNKNOWN, VISITED, icon_texels};
pub use sheet::{PIN_HALF, PIN_LIFT, Sheet, SheetPlace, metres_per_texel, sheet_texel, sheet_world};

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
    /// The map follows the pointer: the place under it is `MapPlaces::hovered`, and a game shows its name (a big map).
    pub hover: bool,
    /// A sheet of paper instead of a round map (a big map): a rectangle, the north up, `reach` metres from its middle to its top and bottom, the places as pins.
    pub paper: bool,
    /// Texels high of a paper map (0: as many as wide).
    pub rows: u32,
    /// The middle of a paper map in the world (x, z): a script moves it (`minimap::paper_look`).
    pub at: Vec2,
}

impl Default for Minimap {
    fn default() -> Self {
        Minimap {
            texels: 104,
            reach: 60.0,
            compass: true,
            hover: false,
            paper: false,
            rows: 0,
            at: Vec2::ZERO,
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
        let high = if map.paper && map.rows > 0 { map.rows.clamp(16, 512) } else { side };
        let size = Extent3d {
            width: side,
            height: high,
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
        if map.hover {
            commands.entity(entity).insert(RelativeCursorPosition::default());
        }
    }
}

fn redraw(
    time: Res<Time<Real>>,
    (picture, view, guide, dots, places, known): (Res<MapPicture>, Res<MapView>, Res<MapGuide>, Res<MapDots>, Res<MapPlaces>, Res<MapKnown>),
    maps: Query<(&Minimap, &ImageNode, &ComputedNode)>,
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
    let shown: Vec<ScenePlace> = places
        .list
        .iter()
        .enumerate()
        .filter(|(_, p)| p.state != UNKNOWN)
        .map(|(i, p)| ScenePlace { at: p.at, kind: &p.kind, state: p.state, hovered: places.hovered == Some(i) })
        .collect();
    for (map, node, computed) in &maps {
        // a map that is not on the screen (hidden, no room) is not drawn
        if computed.size().x < 1.0 {
            continue;
        }
        let Some(mut image) = images.get_mut(&node.image) else {
            continue;
        };
        if map.paper {
            let mut canvas = Canvas::rect(image.width(), image.height());
            let sheet_places: Vec<SheetPlace> = places
                .list
                .iter()
                .enumerate()
                .filter(|(_, p)| p.state != UNKNOWN)
                .map(|(i, p)| SheetPlace {
                    at: p.at,
                    kind: &p.kind,
                    state: p.state,
                    hovered: places.hovered == Some(i),
                    selected: places.selected == Some(i),
                    asked: guide.goal.is_some_and(|g| g.xz().distance(p.at) < 8.0),
                    circle: p.circle,
                })
                .collect();
            let sheet = Sheet {
                picture: &picture,
                eye: view.centre.xz(),
                look: map.at,
                reach: map.reach.max(1.0),
                heading: view.heading,
                places: &sheet_places,
                goal: guide.goal.map(|g| g.xz()),
                route: if guide.shows(Way::Map) { &guide.route } else { &[] },
                now: time.elapsed_secs(),
            };
            sheet.draw(&mut canvas, if known.fog { Some(&known) } else { None });
            image.data = Some(canvas.data);
            continue;
        }
        let mut canvas = Canvas::new(image.width());
        let scene = Scene {
            picture: &picture,
            centre: view.centre.xz(),
            turn: view.turn,
            heading: view.heading,
            reach: map.reach.max(1.0),
            dots: &dots.0,
            pins: &pins,
            places: &shown,
            goal: guide.goal.map(|g| g.xz()),
            route: if guide.shows(Way::Map) { &guide.route } else { &[] },
            compass: map.compass,
            now: time.elapsed_secs(),
        };
        if known.fog {
            scene.draw_known(&mut canvas, &known);
        } else {
            scene.draw(&mut canvas);
        }
        image.data = Some(canvas.data);
    }
}

/// Where the pointer is on the maps that follow it, when there is no mouse (a test, a gamepad cursor): from (-0.5, -0.5) the top left of the map to (0.5, 0.5) the bottom right.
#[derive(Resource, Default)]
pub struct MapPointer(pub Option<Vec2>, pub Option<String>);

/// The place under the pointer on a map with `hover`: the closest known one within a few texels. `MapPlaces::hover_at` is where its icon is on the screen.
fn hover(
    view: Res<MapView>,
    pointer: Res<MapPointer>,
    maps: Query<(&Minimap, &RelativeCursorPosition, &ComputedNode, &UiGlobalTransform)>,
    mut places: ResMut<MapPlaces>,
) {
    let mut found = None;
    let mut anchor = Vec2::ZERO;
    for (map, cursor, computed, transform) in &maps {
        if !map.hover || computed.size().x < 1.0 {
            continue;
        }
        let side = map.texels.clamp(16, 512) as f32;
        if map.paper {
            let size = Vec2::new(side, if map.rows > 0 { map.rows.clamp(16, 512) as f32 } else { side });
            let plate = |p: &Place| sheet_texel(p.at, size, map.at, map.reach.max(1.0)) - Vec2::new(0.0, PIN_LIFT);
            let over = pointer.1.as_ref().and_then(|id| places.find(id)).map(|i| (plate(&places.list[i]) - size * 0.5) / size);
            let at = match (over, pointer.0) {
                (Some(p), _) | (None, Some(p)) => Some(p),
                (None, None) if cursor.cursor_over => cursor.normalized,
                (None, None) => None,
            };
            let Some(at) = at else { continue };
            let texel = size * 0.5 + at * size;
            let grab = PIN_HALF as f32 + 2.0;
            found = places
                .list
                .iter()
                .enumerate()
                .filter(|(_, p)| p.state != UNKNOWN && plate(p).distance(texel) <= grab)
                .min_by(|a, b| plate(a.1).distance_squared(texel).total_cmp(&plate(b.1).distance_squared(texel)))
                .map(|(i, _)| i);
            if let Some(i) = found {
                anchor = (transform.translation + (plate(&places.list[i]) - size * 0.5) * (computed.size() / size)) * computed.inverse_scale_factor();
            }
            continue;
        }
        let radius = ground_radius(side, map.compass);
        let reach = map.reach.max(1.0);
        // the pointer of a test can sit on a place by its id
        let over = pointer.1.as_ref().and_then(|id| places.find(id)).map(|i| {
            let (s, c) = view.turn.sin_cos();
            let d = (places.list[i].at - view.centre.xz()) * (radius / reach);
            Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c) / side
        });
        let at = match (over, pointer.0) {
            (Some(p), _) | (None, Some(p)) => Some(p),
            (None, None) if cursor.cursor_over => cursor.normalized,
            (None, None) => None,
        };
        let Some(at) = at else { continue };
        let world = to_world(at * side, radius, reach, view.turn, view.centre.xz());
        let grab = 5.0 * (side / 130.0).round().max(1.0) * reach / radius;
        found = places
            .list
            .iter()
            .enumerate()
            .filter(|(_, p)| p.state != UNKNOWN && p.at.distance(world) <= grab)
            .min_by(|a, b| a.1.at.distance_squared(world).total_cmp(&b.1.at.distance_squared(world)))
            .map(|(i, _)| i);
        if let Some(i) = found {
            let (s, c) = view.turn.sin_cos();
            let d = (places.list[i].at - view.centre.xz()) * (radius / reach);
            let texels = Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c);
            // the icon on the screen, in logical pixels from the top left of the window
            anchor = (transform.translation + texels * (computed.size() / side)) * computed.inverse_scale_factor();
        }
    }
    if places.hovered != found {
        places.hovered = found;
    }
    if found.is_some() && places.hover_at != anchor {
        places.hover_at = anchor;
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
    /// Adds a place of the world: an id, the name to show, what it is (`smithy`, `bakery`, `tavern`, `market`, `archive`, `temple`, `healing`, `guard`, `master`, or any other word for a flag; it is also its icon), where it is, and how close counts as a visit. It stays off the map until it is heard of or visited.
    #[gobo(values, sig = "(id: string, name: string, kind: string, at: Vec3, reach: float)")]
    pub fn place_add(ctx: &mut HostCtx, id: Value, name: Value, kind: Value, at: Value, reach: Value) {
        let reach = match reach {
            Value::Float(r) => r as f32,
            Value::Int(r) => r as f32,
            _ => 8.0,
        };
        if let (Value::Str(id), Value::Str(name), Value::Str(kind), Value::Vec(v)) = (&id, &name, &kind, &at)
            && let [x, _, z] = v[..]
        {
            ctx.world().resource_mut::<MapPlaces>().add(id, name, kind, Vec2::new(x as f32, z as f32), reach);
        }
    }
    /// Somebody told of this place: it shows faded until it is visited. True when that was news.
    pub fn place_hear(ctx: &mut HostCtx, id: String) -> bool {
        ctx.world().resource_mut::<MapPlaces>().hear(&id)
    }
    /// The player was there: it shows in colour. True when that was news (walking up to a place does this by itself).
    pub fn place_visit(ctx: &mut HostCtx, id: String) -> bool {
        ctx.world().resource_mut::<MapPlaces>().visit(&id)
    }
    /// How well a place is known: 0 not at all, 1 heard of, 2 visited.
    pub fn place_state(ctx: &mut HostCtx, id: String) -> i64 {
        ctx.world().resource::<MapPlaces>().state(&id) as i64
    }
    /// The id of the closest place of a kind to a point, or empty when there is none.
    #[gobo(values, sig = "(kind: string, to: Vec3) -> string")]
    pub fn place_nearest(ctx: &mut HostCtx, kind: Value, to: Value) -> Value {
        let (Value::Str(kind), Value::Vec(v)) = (&kind, &to) else { return Value::Str(String::new()) };
        let [x, _, z] = v[..] else { return Value::Str(String::new()) };
        let id = ctx.world().resource::<MapPlaces>().nearest(kind, Vec2::new(x as f32, z as f32)).map(|p| p.id.clone());
        Value::Str(id.unwrap_or_default())
    }
    /// Where a place is (y 0), or where the middle of the map is when there is no such place.
    #[gobo(values, sig = "(id: string) -> Vec3")]
    pub fn place_at(ctx: &mut HostCtx, id: Value) -> Value {
        let world = ctx.world();
        let centre = world.resource::<MapView>().centre;
        let places = world.resource::<MapPlaces>();
        let at = match id {
            Value::Str(id) => places.find(&id).map(|i| places.list[i].at),
            _ => None,
        };
        let at = at.map_or(centre, |p| Vec3::new(p.x, 0.0, p.y));
        Value::Vec(vec![f64::from(at.x), f64::from(at.y), f64::from(at.z)])
    }
    /// The name of a place, or empty.
    pub fn place_name(ctx: &mut HostCtx, id: String) -> String {
        let places = ctx.world().resource::<MapPlaces>();
        places.find(&id).map(|i| places.list[i].name.clone()).unwrap_or_default()
    }
    /// What is known of the places, as text for the save (`smithy.3=2,bakery.1=1`).
    pub fn places_save(ctx: &mut HostCtx) -> String {
        ctx.world().resource::<MapPlaces>().save()
    }
    /// Takes text that `places_save` wrote (before or after the places are added).
    pub fn places_load(ctx: &mut HostCtx, text: String) {
        ctx.world().resource_mut::<MapPlaces>().load(&text);
    }
    /// Goes up whenever what is known changes: save when it does.
    pub fn places_version(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<MapPlaces>().version as i64
    }
    /// Forgets every place.
    pub fn places_clear(ctx: &mut HostCtx) {
        ctx.world().resource_mut::<MapPlaces>().clear();
    }
    /// The name of the place under the pointer on a map with `hover`, or empty.
    pub fn hover_name(ctx: &mut HostCtx) -> String {
        let places = ctx.world().resource::<MapPlaces>();
        places.hovered.map(|i| places.list[i].name.clone()).unwrap_or_default()
    }
    /// How well the place under the pointer is known (0 when none): 1 heard of, 2 visited.
    pub fn hover_state(ctx: &mut HostCtx) -> i64 {
        let places = ctx.world().resource::<MapPlaces>();
        places.hovered.map_or(0, |i| places.list[i].state as i64)
    }
    /// Puts the pointer on the maps with `hover` where a mouse is not (-0.5 to 0.5 across the map, y down): a test, or a gamepad cursor.
    pub fn pointer_at(ctx: &mut HostCtx, x: f64, y: f64) {
        ctx.world().resource_mut::<MapPointer>().0 = Some(Vec2::new(x as f32, y as f32));
    }
    /// Puts that pointer on the icon of a place, by its id (a test that wants to see a name on hover).
    pub fn pointer_over(ctx: &mut HostCtx, id: String) {
        ctx.world().resource_mut::<MapPointer>().1 = Some(id);
    }
    /// The mouse leads again.
    pub fn pointer_clear(ctx: &mut HostCtx) {
        let mut pointer = ctx.world().resource_mut::<MapPointer>();
        pointer.0 = None;
        pointer.1 = None;
    }
    /// Where the icon of the place under the pointer is on the screen, in logical pixels from the top left of the window.
    #[gobo(values, sig = "() -> Vec2")]
    pub fn hover_at(ctx: &mut HostCtx) -> Value {
        let at = ctx.world().resource::<MapPlaces>().hover_at;
        Value::Vec(vec![at.x as f64, at.y as f64])
    }
    /// The map starts blank: the ground shows only where the player sees (`eye`), has seen before, or a sheet draws it (`fix_area`). Off, all the ground shows.
    pub fn fog(ctx: &mut HostCtx, on: bool) {
        ctx.world().resource_mut::<MapKnown>().fog = on;
    }
    /// Metres the player sees round them (25 by default).
    pub fn eye(ctx: &mut HostCtx, metres: f64) {
        ctx.world().resource_mut::<MapKnown>().eye = (metres as f32).clamp(1.0, 2000.0);
    }
    /// Metres the player sees round them now.
    pub fn eye_reach(ctx: &mut HostCtx) -> f64 {
        f64::from(ctx.world().resource::<MapKnown>().eye)
    }
    /// The player looks from where they stand: every square within `metres` is learned for good. Returns how many were new.
    pub fn see(ctx: &mut HostCtx, metres: f64) -> i64 {
        let world = ctx.world();
        let centre = world.resource::<MapView>().centre.xz();
        world.resource_mut::<MapKnown>().see(centre, metres as f32) as i64
    }
    /// The player has seen what lies within `metres` of a point (a lookout, a walk by cart). Returns how many squares were new.
    #[gobo(values, sig = "(at: Vec3, metres: float) -> int")]
    pub fn see_at(ctx: &mut HostCtx, at: Value, metres: Value) -> Value {
        let metres = match metres {
            Value::Float(m) => m as f32,
            Value::Int(m) => m as f32,
            _ => 0.0,
        };
        let new = match &at {
            Value::Vec(v) if v.len() == 3 => ctx.world().resource_mut::<MapKnown>().see(Vec2::new(v[0] as f32, v[2] as f32), metres),
            _ => 0,
        };
        Value::Int(new as i64)
    }
    /// Squares of the ground the player has seen (8 m a side).
    pub fn known_count(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<MapKnown>().count() as i64
    }
    /// What the player has seen, as text for the save (a few KB at most). `known_load` brings it back, before or after the ground exists.
    pub fn known_save(ctx: &mut HostCtx) -> String {
        ctx.world().resource::<MapKnown>().save()
    }
    pub fn known_load(ctx: &mut HostCtx, text: String) {
        ctx.world().resource_mut::<MapKnown>().load(&text);
    }
    /// Goes up whenever a square is learned: save when it does.
    pub fn known_version(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<MapKnown>().version as i64
    }
    /// Forgets everything seen (a new character).
    pub fn known_clear(ctx: &mut HostCtx) {
        ctx.world().resource_mut::<MapKnown>().forget();
    }
    /// What the map shows at a point: 0 paper, 1 ground the player sees or has seen, 2 ground a sheet draws (it may be shifted by its error). Without fog, always 1.
    #[gobo(values, sig = "(at: Vec3) -> int")]
    pub fn ground_at(ctx: &mut HostCtx, at: Value) -> Value {
        let world = ctx.world();
        let from = world.resource::<MapView>().centre.xz();
        let known = world.resource::<MapKnown>();
        let shown = match &at {
            Value::Vec(v) if v.len() == 3 => {
                let p = Vec2::new(v[0] as f32, v[2] as f32);
                if !known.fog {
                    1
                } else {
                    match known.sees(p, from) {
                        None => 0,
                        Some(shift) if shift == Vec2::ZERO => 1,
                        Some(_) => 2,
                    }
                }
            }
            _ => 0,
        };
        Value::Int(shown)
    }
    /// A sheet draws the ground round a place: a disc of `radius` metres round `centre`, shifted by `shift` (the error of whoever drew it). The same id again replaces it.
    #[gobo(values, sig = "(id: string, centre: Vec3, radius: float, shift: Vec3)")]
    pub fn fix_area(ctx: &mut HostCtx, id: Value, centre: Value, radius: Value, shift: Value) {
        let radius = match radius {
            Value::Float(r) => r as f32,
            Value::Int(r) => r as f32,
            _ => 0.0,
        };
        if let (Value::Str(id), Value::Vec(c), Value::Vec(s)) = (&id, &centre, &shift)
            && c.len() == 3
            && s.len() == 3
        {
            ctx.world().resource_mut::<MapKnown>().fix_area(id, Vec2::new(c[0] as f32, c[2] as f32), radius, Vec2::new(s[0] as f32, s[2] as f32));
        }
    }
    /// The sheet no longer draws the ground round this place.
    pub fn fix_drop(ctx: &mut HostCtx, id: String) {
        ctx.world().resource_mut::<MapKnown>().drop_area(&id);
    }
    /// No sheet draws any ground.
    pub fn fix_clear(ctx: &mut HostCtx) {
        ctx.world().resource_mut::<MapKnown>().clear_areas();
    }
    /// How many places a sheet draws now.
    pub fn fix_count(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<MapKnown>().areas().len() as i64
    }
    /// Moves a paper map (a `Minimap` with `paper`): the point of the world in its middle, and the metres from its middle to its top and bottom (the zoom).
    pub fn paper_look(ctx: &mut HostCtx, x: f64, z: f64, reach: f64) {
        let world = ctx.world();
        for mut map in world.query::<&mut Minimap>().iter_mut(world) {
            if map.paper {
                map.at = Vec2::new(x as f32, z as f32);
                map.reach = (reach as f32).clamp(10.0, 4000.0);
            }
        }
    }
    /// Half the side of the ground the map was drawn from, in metres (0 before it exists): how far a paper map may be pushed.
    pub fn world_half(ctx: &mut HostCtx) -> f64 {
        let picture = ctx.world().resource::<MapPicture>();
        if picture.texels_per_metre > 0.0 { f64::from(picture.width as f32 / picture.texels_per_metre * 0.5) } else { 0.0 }
    }
    /// How many places the map holds, known or not (for a list: `place_id(i)` names them in the order they were added).
    pub fn place_count(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<MapPlaces>().list.len() as i64
    }
    /// The id of the i-th place, or empty.
    pub fn place_id(ctx: &mut HostCtx, i: i64) -> String {
        let places = ctx.world().resource::<MapPlaces>();
        usize::try_from(i).ok().and_then(|i| places.list.get(i)).map(|p| p.id.clone()).unwrap_or_default()
    }
    /// What a place is (`smithy`, `secret`...), or empty.
    pub fn place_kind(ctx: &mut HostCtx, id: String) -> String {
        let places = ctx.world().resource::<MapPlaces>();
        places.find(&id).map(|i| places.list[i].kind.clone()).unwrap_or_default()
    }
    /// The circle a rumour draws round a place on a paper map, in metres: 0 for none.
    pub fn place_circle(ctx: &mut HostCtx, id: String) -> f64 {
        let places = ctx.world().resource::<MapPlaces>();
        places.find(&id).map_or(0.0, |i| f64::from(places.list[i].circle))
    }
    pub fn place_circle_set(ctx: &mut HostCtx, id: String, metres: f64) {
        let mut places = ctx.world().resource_mut::<MapPlaces>();
        if let Some(i) = places.find(&id) {
            places.list[i].circle = metres.max(0.0) as f32;
        }
    }
    /// A paper map frames this place (the one picked from a list). False when there is no such place.
    pub fn place_select(ctx: &mut HostCtx, id: String) -> bool {
        let mut places = ctx.world().resource_mut::<MapPlaces>();
        let found = places.find(&id);
        places.selected = found;
        found.is_some()
    }
    pub fn place_select_clear(ctx: &mut HostCtx) {
        ctx.world().resource_mut::<MapPlaces>().selected = None;
    }
    /// The id of the place under the pointer on a map with `hover`, or empty.
    pub fn hover_id(ctx: &mut HostCtx) -> String {
        let places = ctx.world().resource::<MapPlaces>();
        places.hovered.map(|i| places.list[i].id.clone()).unwrap_or_default()
    }
    /// Where the plate of a place's pin is on the screen (logical pixels from the top left of the window); (-1, -1) when no paper map shows it.
    #[gobo(values, sig = "(id: string) -> Vec2")]
    pub fn place_screen(ctx: &mut HostCtx, id: Value) -> Value {
        let none = Value::Vec(vec![-1.0, -1.0]);
        let Value::Str(id) = id else { return none };
        let world = ctx.world();
        let Some(spot) = world.resource::<MapPlaces>().find(&id).map(|i| world.resource::<MapPlaces>().list[i].at) else { return none };
        let mut maps = world.query::<(&Minimap, &ComputedNode, &UiGlobalTransform)>();
        for (map, computed, transform) in maps.iter(world) {
            if !map.paper || computed.size().x < 1.0 {
                continue;
            }
            let side = map.texels.clamp(16, 512) as f32;
            let size = Vec2::new(side, if map.rows > 0 { map.rows.clamp(16, 512) as f32 } else { side });
            let plate = sheet_texel(spot, size, map.at, map.reach.max(1.0)) - Vec2::new(0.0, PIN_LIFT);
            let at = (transform.translation + (plate - size * 0.5) * (computed.size() / size)) * computed.inverse_scale_factor();
            return Value::Vec(vec![f64::from(at.x), f64::from(at.y)]);
        }
        none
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
            .init_resource::<MapPlaces>()
            .init_resource::<MapKnown>()
            .init_resource::<MapPointer>()
            .add_systems(Update, (open, places::visit_near, known::fit_to_picture, known::look_round).chain())
            .add_systems(PostUpdate, (hover, redraw).chain().after(TransformSystems::Propagate));
    }
}

/// The text of `scripts/host.goboi`: the interface of `minimap` for the language server.
pub fn interface() -> String {
    format!(
        "// The interface of prism.minimap (made by `cargo test` in crate/): the minimap module.\n{TYPES}{}",
        MinimapApi::module().goboi()
    )
}
