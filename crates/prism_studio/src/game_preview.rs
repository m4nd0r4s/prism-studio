//! The Game tab while no game runs (UX1c): the open scene seen through **its own camera**.
//!
//! The scene's cameras live in the Edit World, switched off by the spawn (they would draw into the
//! Studio's window). While the Game tab is on screen and nothing runs, [`drive`] switches **one** of
//! them on and gives it a render target of its own: its projection, field of view, order and the
//! post effects on it are the game's, and the picture follows scene edits and camera moves because
//! it is the same world the Scene tab draws. It sees the game layer only, so no grid, gizmo, icon or
//! outline is in it. The picture is a *contain* fit of the chosen resolution into the stage, like
//! the running game's ([`crate::game_view`]).
//!
//! ```text
//! Edit World                                        Game tab (stopped)
//!   scene camera ("Camera") --RenderTarget::Image--> [ Preview | Camera ▾ | 1280×720 ▾    Play ]
//!   scene camera 2 (off)                             │      the picture (contain)          │
//! ```
//!
//! * **Cost**: the stage exists only while the tab shows; without it every scene camera is off and
//!   nothing is drawn ([`GamePreview::draws`] stops counting).
//! * **Cameras**: the lowest `order` is the main one; with more than one a menu picks (the choice is
//!   kept for the session). With none the view says so and offers *Add camera*, which is a scene
//!   edit like any other (one undo step). With no scene open it offers to open the main scene.
//! * Play takes the tab over (the view is built for the running game then) and Stop returns here.

use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureFormat, TextureUsages};
use bevy::ui::ComputedNode;
use bevy::window::RequestRedraw;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{ButtonKind, MenuChosen, MenuEntry, MenuItem, Tooltip};
use prism_scene::spawn::SceneEntityId;
use prism_studio_core::play::PlayState;

use crate::commands::StudioCommand;
use crate::game_view::{GameCmd, GameMenu, GamePreset};
use crate::model::Studio;
use crate::ownership::EditorAssets;
use crate::scene_model::{Preset, SceneCmd};
use crate::{game_ui, play_ui, ui};

/// The stage of the preview (it exists only while the Game tab shows it).
#[derive(Component)]
pub struct GamePreviewStage;

/// A part of the preview's view, which [`sync_ui`] shows or hides.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewPart {
    /// The picture.
    Picture,
    /// The bar at the top left: the label, the camera and the resolution.
    Bar,
    /// The camera's menu button (several cameras only).
    CamMenu,
    /// The camera's name as plain text (one camera only).
    CamName,
    /// The empty state of a scene without a camera.
    NoCamera,
    /// The empty state of no scene open.
    NoScene,
}

/// The text of the camera's name.
#[derive(Component)]
pub struct PreviewCamLabel;

/// The camera menu's button.
#[derive(Component)]
pub struct PreviewCamButton;

/// What the preview shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewMode {
    /// Not on screen: every scene camera is off.
    #[default]
    Hidden,
    /// No scene is open.
    NoScene,
    /// The scene has no camera.
    NoCamera,
    /// The scene through its camera.
    Picture,
}

/// A camera of the open scene.
#[derive(Clone, Debug, PartialEq)]
pub struct CamInfo {
    /// The scene entity id.
    pub id: String,
    /// The name shown in the hierarchy.
    pub name: String,
    /// `Camera::order`: the lowest is the main one.
    pub order: isize,
}

type Key = (Option<(String, u64)>, u64, UVec2, Option<String>);

/// What the preview keeps between frames.
#[derive(Resource, Default)]
pub struct GamePreview {
    /// The image the chosen camera draws into (made at start, resized to the stage).
    pub image: Option<Handle<Image>>,
    /// The camera the user chose (`None`: the main one).
    pub camera: Option<String>,
    /// The cameras of the open scene, main first.
    pub cameras: Vec<CamInfo>,
    /// The scene entity id of the camera being drawn.
    pub drawn_by: Option<String>,
    /// What the view shows now.
    pub mode: PreviewMode,
    /// The picture's size in pixels.
    pub size: UVec2,
    /// How many frames a camera was on for the preview (the scripted check: it must not grow while
    /// the tab is hidden).
    pub draws: u64,
    /// Frames still to ask for after something changed (a draw needs one frame after a spawn).
    wake: u8,
    key: Option<Key>,
}

impl GamePreview {
    /// The name shown for a camera: its own, with its id when another camera has the same name.
    pub fn display_name(&self, c: &CamInfo) -> String {
        if self.cameras.iter().filter(|o| o.name == c.name).count() > 1 {
            format!("{} ({})", c.name, c.id)
        } else {
            c.name.clone()
        }
    }

    /// The camera that draws: the user's choice if it still exists, else the main one.
    pub fn chosen(&self) -> Option<&CamInfo> {
        self.camera
            .as_ref()
            .and_then(|c| self.cameras.iter().find(|i| &i.id == c))
            .or_else(|| self.cameras.first())
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<GamePreview>()
        .add_observer(on_cam_button)
        .add_observer(on_cam_chosen)
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (drive, sync_ui).chain().after(crate::scene_ui::sync),
        );
}

fn setup(
    mut preview: ResMut<GamePreview>,
    mut images: ResMut<Assets<Image>>,
    mut editor: ResMut<EditorAssets>,
) {
    let mut img = Image::new_target_texture(640, 360, TextureFormat::Rgba8UnormSrgb, None);
    img.asset_usage = bevy::asset::RenderAssetUsages::default();
    img.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    preview.image = Some(editor.add(&mut images, img));
    preview.size = UVec2::new(640, 360);
}

/// Whether the Game tab shows the preview for this state: no game process (a build in progress or a
/// failure keeps it, with a chip that says so).
pub fn wants_preview(state: &PlayState) -> bool {
    !state.has_process()
}

/// The size of the picture for a stage of `stage` physical pixels: the resolution's shape fitted
/// into it (*Fit* and *1:1* take the stage), even numbers, between 16 and 4096.
pub fn picture_size(preset: GamePreset, stage: UVec2) -> UVec2 {
    let fit = |w: f32, h: f32| {
        let k = (stage.x as f32 / w).min(stage.y as f32 / h);
        UVec2::new(
            ((w * k).round() as u32).clamp(16, 4096) & !1,
            ((h * k).round() as u32).clamp(16, 4096) & !1,
        )
    };
    match preset.size() {
        Some((w, h)) => fit(w as f32, h as f32),
        None => UVec2::new(stage.x.clamp(16, 4096) & !1, stage.y.clamp(16, 4096) & !1),
    }
}

// ---- the camera ------------------------------------------------------------------------------

/// Switches the right scene camera on for the preview, every other one off, and keeps the picture
/// the size of the stage. Runs every frame but does nothing while the stage is not on screen
/// (beyond making sure no camera is left on).
pub fn drive(world: &mut World) {
    let stage = world
        .query_filtered::<&ComputedNode, With<GamePreviewStage>>()
        .iter(world)
        .next()
        .map(|n| n.size().round().as_uvec2());
    let Some(stage) = stage.filter(|s| s.x >= 16 && s.y >= 16) else {
        // not on screen: nothing draws
        switch_off(world, None);
        let mut p = world.resource_mut::<GamePreview>();
        if p.mode != PreviewMode::Hidden {
            p.mode = PreviewMode::Hidden;
            p.drawn_by = None;
            p.key = None;
        }
        return;
    };
    let (current, scene_ready, preset, doc_key, spawn_gen, order) = {
        let s = world.resource::<Studio>();
        let scene = s.scene.scene.as_ref();
        let order: Vec<(String, String)> = scene
            .map(|sc| {
                sc.entities
                    .iter()
                    .map(|e| (e.id.clone(), e.name.clone()))
                    .collect()
            })
            .unwrap_or_default();
        (
            s.scene.current.clone(),
            scene.is_some() && s.scene.spawned_at.is_some(),
            s.view.game_preset,
            s.scene.spawned_at.clone(),
            s.scene.spawn_gen,
            order,
        )
    };
    if current.is_none() {
        switch_off(world, None);
        let mut p = world.resource_mut::<GamePreview>();
        p.mode = PreviewMode::NoScene;
        p.cameras.clear();
        p.drawn_by = None;
        return;
    }
    if !scene_ready {
        // the scene is being read or spawned: keep what is on screen
        return;
    }
    // the cameras of the scene, main first
    let mut found: Vec<(CamInfo, usize, Entity)> = Vec::new();
    {
        let mut q = world.query::<(Entity, &SceneEntityId, &Camera)>();
        for (e, id, cam) in q.iter(world) {
            let at = order
                .iter()
                .position(|(i, _)| i == &id.0)
                .unwrap_or(usize::MAX);
            let name = order
                .get(at)
                .map(|(_, n)| n.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| id.0.clone());
            found.push((
                CamInfo {
                    id: id.0.clone(),
                    name,
                    order: cam.order,
                },
                at,
                e,
            ));
        }
    }
    found.sort_by_key(|(c, at, _)| (c.order, *at));
    let cams: Vec<CamInfo> = found.iter().map(|(c, ..)| c.clone()).collect();
    let (chosen, image, size) = {
        let mut p = world.resource_mut::<GamePreview>();
        if p.cameras != cams {
            p.cameras = cams;
        }
        let chosen = p.chosen().map(|c| c.id.clone());
        (chosen, p.image.clone(), picture_size(preset, stage))
    };
    let Some(chosen) = chosen else {
        switch_off(world, None);
        let mut p = world.resource_mut::<GamePreview>();
        p.mode = PreviewMode::NoCamera;
        p.drawn_by = None;
        return;
    };
    let Some(image) = image else { return };
    let Some(entity) = found
        .iter()
        .find(|(c, ..)| c.id == chosen)
        .map(|(.., e)| *e)
    else {
        return;
    };
    // the picture is the stage's size
    {
        let mut images = world.resource_mut::<Assets<Image>>();
        if let Some(mut img) = images.get_mut(&image)
            && img.size() != size
        {
            img.resize(Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            });
        }
    }
    // this camera on, drawing into the picture; every other scene camera off
    switch_off(world, Some(entity));
    let aimed = matches!(
        world.get::<RenderTarget>(entity),
        Some(RenderTarget::Image(t)) if t.handle == image
    );
    if !aimed {
        world
            .entity_mut(entity)
            .insert(RenderTarget::Image(ImageRenderTarget {
                handle: image.clone(),
                scale_factor: 1.0,
            }));
    }
    if let Some(mut cam) = world.get_mut::<Camera>(entity)
        && !cam.is_active
    {
        cam.is_active = true;
    }
    let key = (doc_key, spawn_gen, size, Some(chosen.clone()));
    let mut p = world.resource_mut::<GamePreview>();
    p.mode = PreviewMode::Picture;
    p.drawn_by = Some(chosen);
    p.size = size;
    p.draws += 1;
    if p.key.as_ref() != Some(&key) {
        p.key = Some(key);
        p.wake = 6;
    }
    // the Studio draws on demand: a few frames after anything changed, so the first picture is
    // really drawn (pipelines compile, the spawn lands)
    if p.wake > 0 {
        p.wake -= 1;
        world.write_message(RequestRedraw);
    }
}

/// Every scene camera off, but `keep`.
fn switch_off(world: &mut World, keep: Option<Entity>) {
    let on: Vec<Entity> = world
        .query_filtered::<(Entity, &Camera), With<SceneEntityId>>()
        .iter(world)
        .filter(|(e, cam)| cam.is_active && Some(*e) != keep)
        .map(|(e, _)| e)
        .collect();
    for e in on {
        if let Some(mut cam) = world.get_mut::<Camera>(e) {
            cam.is_active = false;
        }
    }
}

// ---- the view --------------------------------------------------------------------------------

/// Shows and hides the parts of the view by [`GamePreview::mode`], names the camera, and fits the
/// picture into the stage.
#[allow(clippy::too_many_arguments)]
pub fn sync_ui(
    preview: Res<GamePreview>,
    stage: Query<&ComputedNode, With<GamePreviewStage>>,
    mut nodes: Query<(&PreviewPart, &mut Node)>,
    mut images: Query<(&PreviewPart, &mut ImageNode)>,
    mut vis: Query<(&PreviewPart, &mut Visibility)>,
    mut texts: Query<&mut Text>,
    label: Query<Entity, With<PreviewCamLabel>>,
    button: Query<Entity, With<PreviewCamButton>>,
    kids: Query<&Children>,
) {
    let Ok(stage) = stage.single() else { return };
    let mode = preview.mode;
    let multi = preview.cameras.len() > 1;
    let show = |part: PreviewPart| match part {
        PreviewPart::Picture | PreviewPart::Bar => mode == PreviewMode::Picture,
        PreviewPart::CamMenu => mode == PreviewMode::Picture && multi,
        PreviewPart::CamName => mode == PreviewMode::Picture && !multi,
        PreviewPart::NoCamera => mode == PreviewMode::NoCamera,
        PreviewPart::NoScene => mode == PreviewMode::NoScene,
    };
    for (part, mut node) in &mut nodes {
        let want = if show(*part) {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != want {
            node.display = want;
        }
        if *part == PreviewPart::Picture && show(*part) {
            // contain: the picture's shape inside the stage, nothing cropped
            let (st, inv) = (stage.size(), stage.inverse_scale_factor());
            let p = preview.size.as_vec2();
            let k = (st.x / p.x.max(1.0)).min(st.y / p.y.max(1.0));
            if k.is_finite() && k > 0.0 {
                let (w, h) = (Val::Px(p.x * k * inv), Val::Px(p.y * k * inv));
                if node.width != w || node.height != h {
                    node.width = w;
                    node.height = h;
                }
            }
        }
    }
    for (part, mut v) in &mut vis {
        if *part == PreviewPart::Picture {
            let want = if mode == PreviewMode::Picture {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *v != want {
                *v = want;
            }
        }
    }
    for (part, mut img) in &mut images {
        if *part == PreviewPart::Picture
            && let Some(h) = &preview.image
            && img.image != *h
        {
            img.image = h.clone();
        }
    }
    if let Some(c) = preview.chosen() {
        let name = preview.display_name(c);
        // the plain name (one camera) and the menu button's own text (several)
        let mut to_set: Vec<Entity> = label.iter().collect();
        for b in &button {
            to_set.extend(kids.iter_descendants(b).filter(|e| texts.contains(*e)));
        }
        for e in to_set {
            if let Ok(mut t) = texts.get_mut(e)
                && t.0 != name
                && !t
                    .0
                    .chars()
                    .next()
                    .is_some_and(|c| ('\u{e000}'..='\u{f8ff}').contains(&c))
            {
                t.0 = name.clone();
            }
        }
    }
}

/// The view built into the Game tab's stage while no game runs.
pub fn build(c: &mut Commands, theme: &PrismTheme, stage: Entity, studio: &Studio) {
    let Some(s) = studio.session() else { return };
    let state = s.play().state();
    c.entity(stage).insert(GamePreviewStage);
    // the picture: its image, size and visibility are [`sync_ui`]'s
    c.spawn((
        PreviewPart::Picture,
        ImageNode::default(),
        Node {
            width: Val::Px(0.0),
            height: Val::Px(0.0),
            flex_shrink: 0.0,
            display: Display::None,
            ..default()
        },
        BackgroundColor(Color::NONE),
        Visibility::Hidden,
        bevy_prism::inspector::widgets::kit::common::inert(),
        ui::tid("studio.game.preview"),
        Name::new("studio.game.preview"),
        ChildOf(stage),
    ));
    // top left: what this is, which camera, which resolution
    let bar = c
        .spawn((
            PreviewPart::Bar,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(10.0),
                top: Val::Px(10.0),
                padding: UiRect::all(Val::Px(3.0)),
                align_items: AlignItems::Center,
                column_gap: Val::Px(4.0),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED).with_alpha(0.92)),
            ui::tid("studio.game.preview.bar"),
            ChildOf(stage),
        ))
        .id();
    let pill = c
        .spawn((
            Node {
                height: Val::Px(22.0),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(0.0)),
                align_items: AlignItems::Center,
                column_gap: Val::Px(5.0),
                border_radius: BorderRadius::all(Val::Px(11.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::ACCENT_TOOLS).with_alpha(0.22)),
            Tooltip::new("Not the running game: the open scene through its camera".to_string()),
            ui::tid("studio.game.preview.label"),
            ChildOf(bar),
        ))
        .id();
    ui::icon(c, theme, pill, Icon::Eye, 12.0, token::ACCENT_TOOLS);
    ui::label(
        c,
        theme,
        pill,
        TextRole::CaptionStrong,
        token::TEXT_PRIMARY,
        "Preview",
    );
    // the camera: a menu with several, its name with one
    let name = c
        .spawn((
            PreviewPart::CamName,
            Node {
                margin: UiRect::horizontal(Val::Px(6.0)),
                display: Display::None,
                ..default()
            },
            ui::tid("studio.game.preview.camera_name"),
            ChildOf(bar),
        ))
        .id();
    let l = ui::label(
        c,
        theme,
        name,
        TextRole::Caption,
        token::TEXT_SECONDARY,
        "Camera",
    );
    c.entity(l).insert(PreviewCamLabel);
    let cam = ui::button(
        c,
        theme,
        bar,
        "studio.game.preview.camera",
        "Camera",
        Some(Icon::ChevronsUpDown),
        None,
        ButtonKind::Ghost,
        StudioCommand::Game(GameCmd::Refresh),
        true,
    );
    c.entity(cam).remove::<ui::StudioButton>().insert((
        PreviewPart::CamMenu,
        PreviewCamButton,
        Tooltip::new("Camera: which of the scene's cameras the preview shows".to_string()),
    ));
    let res = ui::button(
        c,
        theme,
        bar,
        "studio.game.resolution",
        &studio.view.game_preset.label(),
        Some(Icon::ChevronsUpDown),
        None,
        ButtonKind::Ghost,
        StudioCommand::Game(GameCmd::Refresh),
        true,
    );
    c.entity(res).remove::<ui::StudioButton>().insert((
        GameMenu,
        Tooltip::new("Resolution: the shape of the picture, as in the running game".to_string()),
    ));
    // top right: the state and Play (the card's buttons, so nothing is lost)
    let right = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(10.0),
                top: Val::Px(10.0),
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                ..default()
            },
            ui::tid("studio.game.preview.actions"),
            ChildOf(stage),
        ))
        .id();
    if !matches!(state, PlayState::Idle) {
        let embed = s.play().embed().status();
        let (title, line) = game_ui::card_text(state, None, &embed);
        let (glyph, tone) = play_ui::chip_look(state);
        let chip = ui::chip(c, theme, right, glyph, &title, tone);
        c.entity(chip)
            .insert((Tooltip::new(line), ui::tid("studio.game.preview.state")));
    }
    play_ui::play_buttons(c, theme, right, state, "studio.game");
    // the empty states
    let main_scene = crate::dock::main_scene_of(studio);
    let no_scene = empty_state(
        c,
        theme,
        stage,
        PreviewPart::NoScene,
        "studio.game.noscene",
        "No scene is open",
        if main_scene.is_some() {
            "The Game tab previews the open scene through its camera."
        } else {
            "Open a scene from the Assets panel to preview it here."
        },
    );
    if let Some(rel) = main_scene {
        ui::button(
            c,
            theme,
            no_scene,
            "studio.game.open_main",
            "Open the main scene",
            Some(Icon::File),
            None,
            ButtonKind::Primary,
            StudioCommand::OpenDocument { rel, line: None },
            true,
        );
    }
    let no_camera = empty_state(
        c,
        theme,
        stage,
        PreviewPart::NoCamera,
        "studio.game.nocamera",
        "This scene has no camera",
        "Add one to see the scene as the game will.",
    );
    ui::button(
        c,
        theme,
        no_camera,
        "studio.game.add_camera",
        "Add camera",
        Some(Icon::Plus),
        None,
        ButtonKind::Primary,
        StudioCommand::Scene(SceneCmd::Create {
            preset: Preset::Camera,
            parent: None,
        }),
        studio.scene.scene.is_some(),
    );
}

fn empty_state(
    c: &mut Commands,
    theme: &PrismTheme,
    stage: Entity,
    part: PreviewPart,
    id: &'static str,
    title: &str,
    line: &str,
) -> Entity {
    let card = c
        .spawn((
            part,
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(10.0),
                max_width: Val::Px(420.0),
                padding: UiRect::all(Val::Px(24.0)),
                display: Display::None,
                ..default()
            },
            ui::tid(id),
            Name::new(id),
            ChildOf(stage),
        ))
        .id();
    ui::icon(c, theme, card, Icon::Eye, 28.0, token::TEXT_TERTIARY);
    ui::label(
        c,
        theme,
        card,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        title,
    );
    let text = ui::label(
        c,
        theme,
        card,
        TextRole::Caption,
        token::TEXT_SECONDARY,
        line,
    );
    c.entity(text).insert(TextLayout {
        justify: Justify::Center,
        linebreak: LineBreak::WordBoundary,
    });
    card
}

// ---- the camera menu -------------------------------------------------------------------------

fn on_cam_button(
    ev: On<bevy::ui_widgets::Activate>,
    buttons: Query<(), With<PreviewCamButton>>,
    mut commands: Commands,
) {
    if buttons.get(ev.entity).is_err() {
        return;
    }
    let target = ev.entity;
    commands.queue(move |w: &mut World| {
        let items = camera_items(w.resource::<GamePreview>());
        crate::details_ui::open_below(w, target, items, false);
    });
}

/// The camera menu: the scene's cameras, the one drawn ticked, then the main camera's rule.
pub fn camera_items(p: &GamePreview) -> Vec<MenuItem> {
    let on = p.chosen().map(|c| c.id.clone());
    let mut v: Vec<MenuItem> = p
        .cameras
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let label = if i == 0 {
                format!("{} (main)", p.display_name(c))
            } else {
                p.display_name(c)
            };
            let e = MenuEntry::new(format!("cam:{}", c.id), label);
            MenuItem::from(if Some(&c.id) == on.as_ref() {
                e.icon(Icon::Check)
            } else {
                e
            })
        })
        .collect();
    v.push(MenuItem::Separator);
    v.push(MenuEntry::new("cam:auto", "Always the main camera").into());
    v
}

fn on_cam_chosen(
    ev: On<MenuChosen>,
    buttons: Query<(), With<PreviewCamButton>>,
    mut preview: ResMut<GamePreview>,
) {
    if buttons.get(ev.entity).is_err() {
        return;
    }
    match ev.id.strip_prefix("cam:") {
        Some("auto") => preview.camera = None,
        Some(id) => preview.camera = Some(id.to_string()),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_has_the_shape_of_the_resolution_inside_the_stage() {
        let stage = UVec2::new(1600, 900);
        // fit and 1:1 take the stage
        assert_eq!(picture_size(GamePreset::Fit, stage), UVec2::new(1600, 900));
        assert_eq!(
            picture_size(GamePreset::Native, stage),
            UVec2::new(1600, 900)
        );
        // 4:3 in a 16:9 stage: the height is the limit
        assert_eq!(
            picture_size(GamePreset::P800x600, stage),
            UVec2::new(1200, 900)
        );
        // a bigger resolution is not drawn bigger than the stage
        let big = picture_size(GamePreset::P2560x1440, stage);
        assert!(big.x <= stage.x && big.y <= stage.y);
        assert_eq!(big.x * 9, big.y * 16);
        // never degenerate, never huge
        assert_eq!(
            picture_size(GamePreset::Fit, UVec2::new(4, 4)),
            UVec2::new(16, 16)
        );
        assert_eq!(
            picture_size(GamePreset::Fit, UVec2::new(9000, 5000)),
            UVec2::new(4096, 4096)
        );
    }

    #[test]
    fn the_choice_falls_back_to_the_main_camera_when_it_is_gone() {
        let cam = |id: &str| CamInfo {
            id: id.into(),
            name: id.into(),
            order: 0,
        };
        let mut p = GamePreview {
            cameras: vec![cam("main"), cam("other")],
            camera: Some("other".into()),
            ..default()
        };
        assert_eq!(p.chosen().unwrap().id, "other");
        p.camera = Some("deleted".into());
        assert_eq!(p.chosen().unwrap().id, "main");
        p.cameras.clear();
        assert!(p.chosen().is_none());
    }

    #[test]
    fn the_menu_ticks_the_camera_drawn() {
        let cam = |id: &str| CamInfo {
            id: id.into(),
            name: id.into(),
            order: 0,
        };
        let p = GamePreview {
            cameras: vec![cam("main"), cam("other")],
            camera: Some("other".into()),
            ..default()
        };
        let items = camera_items(&p);
        let checked: Vec<&str> = items
            .iter()
            .filter_map(|i| match i {
                MenuItem::Entry(e) if e.icon == Some(Icon::Check) => Some(&*e.id),
                _ => None,
            })
            .collect();
        assert_eq!(checked, ["cam:other"]);
        assert_eq!(items.len(), 4);
    }
}
