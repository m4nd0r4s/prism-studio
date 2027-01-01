//! `prism.sprites`: 2D sprites for Prism games. It adds
//!
//! * the asset `.sheet.ron` ([`sheet::SpriteSheet`]): clips cut from strip or grid images, frame
//!   events, a pivot — so any sprite pack is described as data;
//! * the reflected components (Add Component, Properties, scenes and prefabs):
//!   [`Flipbook`] (plays a sheet on the entity's `Sprite`), [`PixelCamera`] (a 2D camera that shows
//!   a fixed pixel area, scaled without blur), [`Pixelated`] (nearest filtering for a plain
//!   `Sprite`), [`Parallax`] (a layer that follows the camera by a factor);
//! * the Gobo host module `sprite` (`play`, `restart`, `fired`, `finished`, `set_flip`, `tint`,
//!   `flash`, …), and
//! * [`PrismPackagePlugin`], the plugin the game's generated `prism_packages` crate adds.
pub mod sheet;

use bevy::camera::ScalingMode;
use bevy::image::{ImageLoaderSettings, ImageSampler};
use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy_gobo::{GoboAppExt, GoboRuntime, HostCtx, ScriptSet};
use gobo::EntityId;
use sheet::{Playhead, SpriteSheet, SpriteSheetLoader};
use std::collections::HashMap;

/// Plays a clip of a `.sheet.ron` on this entity's `Sprite` (added when missing).
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct Flipbook {
    /// The `.sheet.ron`, from the asset root.
    pub sheet: String,
    /// The clip playing.
    pub clip: String,
    /// 1 = the sheet's speed.
    pub speed: f32,
    /// Mirror left-right (a character that faces right in the sheet faces left).
    pub flip_x: bool,
    pub paused: bool,
}

impl Default for Flipbook {
    fn default() -> Self {
        Flipbook { sheet: String::new(), clip: "idle".into(), speed: 1.0, flip_x: false, paused: false }
    }
}

/// A 2D camera that always shows at least `width` x `height` world units (pixels of the art).
/// Put it on a `Camera2d`.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct PixelCamera {
    pub width: f32,
    pub height: f32,
}

impl Default for PixelCamera {
    fn default() -> Self {
        PixelCamera { width: 320.0, height: 180.0 }
    }
}

/// Nearest filtering for this entity's `Sprite` image (pixel art stays sharp). Flipbook images are
/// always nearest.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct Pixelated {
    pub nearest: bool,
}

impl Default for Pixelated {
    fn default() -> Self {
        Pixelated { nearest: true }
    }
}

/// A background layer: it moves `factor` of the camera's motion (0 = part of the world, 1 = stuck
/// to the camera, 0.5 = far away).
#[derive(Component, Reflect, Clone, Debug, Default, PartialEq)]
#[reflect(Component, Default)]
pub struct Parallax {
    pub factor: f32,
}

/// The playing state of a `Flipbook` (not saved in scenes).
#[derive(Component, Default)]
struct FlipState {
    sheet_path: String,
    sheet: Handle<SpriteSheet>,
    clip: String,
    head: Playhead,
    restart: bool,
    /// events raised on the last tick, read by `sprite::fired`
    fired: Vec<String>,
    tint: Option<Color>,
    flash: Option<(Color, f32, f32)>,
}

#[derive(Component)]
struct ParallaxBase(Vec3);

/// One atlas layout per (cell, image size), shared.
#[derive(Resource, Default)]
struct Layouts(HashMap<(UVec2, UVec2), Handle<TextureAtlasLayout>>);

/// Images loaded for sheets, nearest-filtered.
#[derive(Resource, Default)]
struct Images(HashMap<String, Handle<Image>>);

fn image_for(images: &mut Images, assets: &AssetServer, path: &str) -> Handle<Image> {
    images
        .0
        .entry(path.to_string())
        .or_insert_with(|| {
            assets
                .load_builder()
                .with_settings(|s: &mut ImageLoaderSettings| s.sampler = ImageSampler::nearest())
                .load(path.to_string())
        })
        .clone()
}

fn flip_attach(mut commands: Commands, assets: Res<AssetServer>, q: Query<(Entity, &Flipbook, Option<&FlipState>, Has<Sprite>), Changed<Flipbook>>) {
    for (e, book, state, has_sprite) in &q {
        if state.is_none_or(|s| s.sheet_path != book.sheet) {
            let mut fresh = FlipState { sheet_path: book.sheet.clone(), clip: book.clip.clone(), ..default() };
            if !book.sheet.is_empty() {
                fresh.sheet = assets.load(book.sheet.clone());
            }
            if let Some(old) = state {
                fresh.tint = old.tint;
            }
            commands.entity(e).try_insert(fresh);
        }
        if !has_sprite {
            commands.entity(e).try_insert(Sprite::default());
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn flip_tick(
    time: Res<Time>,
    assets: Res<AssetServer>,
    sheets: Res<Assets<SpriteSheet>>,
    image_assets: Res<Assets<Image>>,
    mut atlas_layouts: ResMut<Assets<TextureAtlasLayout>>,
    mut layouts: ResMut<Layouts>,
    mut images: ResMut<Images>,
    mut warned: Local<std::collections::HashSet<(String, String)>>,
    mut q: Query<(Entity, &Flipbook, &mut FlipState, &mut Sprite, Option<&mut Anchor>)>,
    mut commands: Commands,
) {
    let dt = time.delta_secs();
    for (e, book, mut st, mut sprite, anchor) in &mut q {
        st.fired.clear();
        let Some(sheet) = sheets.get(&st.sheet) else { continue };
        if st.clip != book.clip || st.restart {
            st.clip = book.clip.clone();
            st.head = Playhead::default();
            st.restart = false;
        }
        let Some(clip) = sheet.clip(&st.clip) else {
            if warned.insert((book.sheet.clone(), st.clip.clone())) {
                warn!("prism.sprites: `{}` has no clip `{}`", book.sheet, st.clip);
            }
            continue;
        };
        let image = image_for(&mut images, &assets, &clip.image);
        let Some(size) = image_assets.get(&image).map(|i| i.size()) else { continue };
        let cols = (size.x / clip.cell.x).max(1);
        let rows = (size.y / clip.cell.y).max(1);
        let frames = if clip.frames == 0 { cols * rows } else { clip.frames.min(cols * rows) };
        let layout = layouts
            .0
            .entry((clip.cell, size))
            .or_insert_with(|| atlas_layouts.add(TextureAtlasLayout::from_grid(clip.cell, cols, rows, None, None)))
            .clone();
        if !book.paused {
            let entered = st.head.advance(dt * book.speed.max(0.0), clip.fps, frames, clip.looped);
            for f in entered {
                for (at, name) in &clip.events {
                    if *at == f {
                        st.fired.push(name.clone());
                    }
                }
            }
        }
        if sprite.image != image {
            sprite.image = image;
        }
        sprite.texture_atlas = Some(TextureAtlas { layout, index: st.head.frame as usize });
        sprite.flip_x = book.flip_x;
        // tint, and a flash fading out over it
        let base = st.tint.unwrap_or(Color::WHITE);
        let mut color = base;
        if let Some((flash, left, total)) = st.flash {
            let k = if total > 0.0 { (left / total).clamp(0.0, 1.0) } else { 0.0 };
            color = base.mix(&flash, k);
            let left = left - dt;
            st.flash = (left > 0.0).then_some((flash, left, total));
        }
        sprite.color = color;
        let want = Anchor(if book.flip_x { Vec2::new(-sheet.anchor.x, sheet.anchor.y) } else { sheet.anchor });
        match anchor {
            Some(mut a) => {
                if *a != want {
                    *a = want;
                }
            }
            None => {
                commands.entity(e).try_insert(want);
            }
        }
    }
}

fn pixel_camera(mut q: Query<(&PixelCamera, &mut Projection), Changed<PixelCamera>>) {
    for (pc, mut proj) in &mut q {
        if let Projection::Orthographic(o) = proj.as_mut() {
            o.scaling_mode = ScalingMode::AutoMin { min_width: pc.width.max(1.0), min_height: pc.height.max(1.0) };
        }
    }
}

fn pixelated(mut images: ResMut<Assets<Image>>, q: Query<(&Pixelated, &Sprite)>, mut done: Local<std::collections::HashSet<AssetId<Image>>>) {
    for (p, sprite) in &q {
        if !p.nearest || done.contains(&sprite.image.id()) {
            continue;
        }
        if let Some(mut img) = images.get_mut(&sprite.image) {
            img.sampler = ImageSampler::nearest();
            done.insert(sprite.image.id());
        }
    }
}

fn parallax(
    mut commands: Commands,
    cams: Query<&Transform, (With<Camera2d>, Without<Parallax>)>,
    mut q: Query<(Entity, &Parallax, &mut Transform, Option<&ParallaxBase>)>,
) {
    let Some(cam) = cams.iter().next() else { return };
    for (e, p, mut t, base) in &mut q {
        match base {
            None => {
                commands.entity(e).try_insert(ParallaxBase(t.translation));
            }
            Some(b) => {
                t.translation.x = b.0.x + cam.translation.x * p.factor;
                t.translation.y = b.0.y + cam.translation.y * p.factor;
            }
        }
    }
}

fn with_state<R>(ctx: &mut HostCtx, e: EntityId, f: impl FnOnce(&mut Flipbook, Option<&mut FlipState>) -> R) -> Option<R> {
    let mut em = ctx.world().get_entity_mut(Entity::from_bits(e.0)).ok()?;
    let mut book = em.get::<Flipbook>()?.clone();
    let before = book.clone();
    let r = {
        let mut st = em.get_mut::<FlipState>();
        f(&mut book, st.as_deref_mut())
    };
    if book != before {
        *em.get_mut::<Flipbook>()? = book;
    }
    Some(r)
}

/// The `sprite` module: what scripts can call. An entity without a `Flipbook` is ignored (getters give a neutral value),
/// except by `tint`, which colours a plain `Sprite` too.
pub struct Api;
#[gobo::module(name = "sprite", ctx = HostCtx)]
impl Api {
    /// Play `clip` of the entity's sheet; nothing changes if it is already playing (use `restart` to start it again).
    pub fn play(ctx: &mut HostCtx, e: EntityId, clip: String) {
        with_state(ctx, e, |b, _| b.clip = clip);
    }
    /// Play `clip` from its first frame, even if it is playing.
    pub fn restart(ctx: &mut HostCtx, e: EntityId, clip: String) {
        with_state(ctx, e, |b, st| {
            b.clip = clip;
            if let Some(st) = st {
                st.restart = true;
                st.fired.clear();
            }
        });
    }
    /// The clip playing ("" without a Flipbook).
    pub fn clip(ctx: &mut HostCtx, e: EntityId) -> String {
        with_state(ctx, e, |b, _| b.clip.clone()).unwrap_or_default()
    }
    /// The frame of the clip shown (0-based).
    pub fn frame(ctx: &mut HostCtx, e: EntityId) -> i64 {
        with_state(ctx, e, |_, st| st.map_or(0, |s| s.head.frame as i64)).unwrap_or(0)
    }
    /// A one-shot clip has reached its last frame (false for a looping clip, or right after `play`/`restart`).
    pub fn finished(ctx: &mut HostCtx, e: EntityId) -> bool {
        with_state(ctx, e, |b, st| st.is_some_and(|s| s.clip == b.clip && !s.restart && s.head.done)).unwrap_or(false)
    }
    /// The frame event `name` (from the sheet's `events`) was raised on the last frame.
    pub fn fired(ctx: &mut HostCtx, e: EntityId, name: String) -> bool {
        with_state(ctx, e, |_, st| st.is_some_and(|s| s.fired.iter().any(|f| *f == name))).unwrap_or(false)
    }
    /// Mirror the sprite left-right.
    pub fn set_flip(ctx: &mut HostCtx, e: EntityId, flip: bool) {
        with_state(ctx, e, |b, _| b.flip_x = flip);
    }
    /// Is the sprite mirrored?
    pub fn flipped(ctx: &mut HostCtx, e: EntityId) -> bool {
        with_state(ctx, e, |b, _| b.flip_x).unwrap_or(false)
    }
    /// Play faster (2) or slower (0.5); 1 is the sheet's speed.
    pub fn set_speed(ctx: &mut HostCtx, e: EntityId, speed: f64) {
        with_state(ctx, e, |b, _| b.speed = speed as f32);
    }
    /// Hold the current frame (true) or go on (false).
    pub fn set_paused(ctx: &mut HostCtx, e: EntityId, paused: bool) {
        with_state(ctx, e, |b, _| b.paused = paused);
    }
    /// Use another `.sheet.ron` (the clip keeps its name).
    pub fn set_sheet(ctx: &mut HostCtx, e: EntityId, sheet: String) {
        with_state(ctx, e, |b, _| b.sheet = sheet);
    }
    /// Multiply the sprite by a colour (1, 1, 1, 1 = as drawn): a variant of a character, a ghost (alpha), …
    /// On a plain `Sprite` (no `Flipbook`: a building, a prop) it sets the sprite's colour.
    pub fn tint(ctx: &mut HostCtx, e: EntityId, r: f64, g: f64, b: f64, a: f64) {
        let color = Color::srgba(r as f32, g as f32, b as f32, a as f32);
        let done = with_state(ctx, e, |_, st| {
            if let Some(st) = st {
                st.tint = Some(color);
            }
        });
        if done.is_none()
            && let Ok(mut em) = ctx.world().get_entity_mut(Entity::from_bits(e.0))
            && let Some(mut sprite) = em.get_mut::<Sprite>()
        {
            sprite.color = color;
        }
    }
    /// Turn the sprite toward a colour and fade back over `seconds` (a hit). Components above 1 are allowed: `flash(e, 4.0, 4.0, 4.0, 0.12)` burns the sprite out to white.
    pub fn flash(ctx: &mut HostCtx, e: EntityId, r: f64, g: f64, b: f64, seconds: f64) {
        with_state(ctx, e, |_, st| {
            if let Some(st) = st {
                let s = seconds.max(0.0) as f32;
                st.flash = Some((Color::srgb(r as f32, g as f32, b as f32), s, s));
            }
        });
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.sprites: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        // Flipbook's `sheet` and `clip` cross as `Str` (`str::get(f.clip)`, `f.clip = str::of("walk")`);
        // the `sprite` module stays the easy way to drive it.
        app.register_gobo_reflected::<Flipbook>();
        app.register_gobo_reflected::<PixelCamera>();
        app.register_gobo_reflected::<Pixelated>();
        app.register_gobo_reflected::<Parallax>();
        app.init_asset::<SpriteSheet>()
            .init_asset_loader::<SpriteSheetLoader>()
            .init_resource::<Layouts>()
            .init_resource::<Images>()
            .add_systems(
                Update,
                ((flip_attach, flip_tick).chain(), pixel_camera, pixelated, parallax).after(ScriptSet::Update),
            );
    }
}

/// The text of `scripts/host.goboi`: the interface of the components and the `sprite` module for the language server.
pub fn interface() -> String {
    let mut app = App::new();
    app.register_type::<Flipbook>();
    app.register_type::<PixelCamera>();
    app.register_type::<Pixelated>();
    app.register_type::<Parallax>();
    let registry = app.world().resource::<AppTypeRegistry>().read();
    let mut out = String::from("// The interface of prism.sprites (made by `cargo test` in crate/): its components and the sprite module.\n// Flipbook's `sheet` and `clip` are `Str` (bevy_gobo's interned host string): `str::get(f.clip)`, `f.clip = str::of(\"walk\")`.\n");
    for id in [
        std::any::TypeId::of::<Flipbook>(),
        std::any::TypeId::of::<PixelCamera>(),
        std::any::TypeId::of::<Pixelated>(),
        std::any::TypeId::of::<Parallax>(),
    ] {
        out.push_str(&bevy_gobo::ReflectCodec::goboi_of(&registry, id).expect("the component crosses into Gobo"));
    }
    out.push_str(&Api::module().goboi());
    out
}

#[cfg(test)]
mod despawn_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// A scene change can despawn an entity between the frame's parallax pass and the moment its commands apply: the
    /// first-frame `ParallaxBase` must not panic then (it did, `Entity despawned` in command `insert`).
    #[test]
    fn parallax_on_an_entity_despawned_before_the_commands_apply_does_not_panic() {
        let mut world = World::new();
        world.spawn((Camera2d, Transform::default()));
        let e = world.spawn((Parallax { factor: 0.5 }, Transform::default())).id();
        let mut sys = IntoSystem::into_system(parallax);
        sys.initialize(&mut world);
        sys.run_without_applying_deferred((), &mut world).unwrap();
        world.despawn(e);
        sys.apply_deferred(&mut world);
        // and it still works on a live one
        let live = world.spawn((Parallax { factor: 0.5 }, Transform::default())).id();
        world.run_system_once(parallax).unwrap();
        assert!(world.get::<ParallaxBase>(live).is_some());
    }
}
