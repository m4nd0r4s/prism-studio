//! The embedded Game view (S13): what the Studio does with the picture the game streams and with the
//! input a captured view forwards. [`crate::game_ui`] draws the view; this module is its behaviour.
//!
//! Each frame [`drive`] (a) tells the play session what the view *wants* (the picture's size from
//! the resolution preset or, for *Fit*, from the stage once it has stopped changing; no pictures
//! at all while another tab is shown), (b) copies the newest picture of the shared-memory ring into
//! the view's image, (c) fits the picture into the stage and (d) refreshes the stats chip.
//! [`forward`] turns the Studio window's keyboard and mouse messages into `prism.input` events
//! while the view has captured input (`Esc` is never forwarded: it releases).

use std::time::{Duration, Instant};

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::input::ButtonState;
use bevy::input::gamepad::{Gamepad, GamepadConnection, RawGamepadEvent};
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::window::PrimaryWindow;
use prism_slp::frames::PixelFormat;
use prism_slp::input::InputEvent;
use prism_studio_core::embed::{EmbedStatus, EmbedWant};

use crate::commands::StudioCommand;
use crate::model::Studio;

/// The picture's size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GamePreset {
    /// The size of the view, in the Studio's own pixels: the game sees a window of that size.
    #[default]
    Fit,
    /// 1:1: one game pixel per screen pixel (the game sees a window at scale 1), the view's size.
    Native,
    P1280x720,
    P1920x1080,
    P2560x1440,
    P1024x768,
    P800x600,
}

impl GamePreset {
    pub const ALL: [GamePreset; 7] = [
        GamePreset::Fit,
        GamePreset::Native,
        GamePreset::P1280x720,
        GamePreset::P1920x1080,
        GamePreset::P2560x1440,
        GamePreset::P1024x768,
        GamePreset::P800x600,
    ];

    /// The fixed size in pixels (`None`: fit the view).
    pub fn size(self) -> Option<(u32, u32)> {
        match self {
            GamePreset::Fit | GamePreset::Native => None,
            GamePreset::P1280x720 => Some((1280, 720)),
            GamePreset::P1920x1080 => Some((1920, 1080)),
            GamePreset::P2560x1440 => Some((2560, 1440)),
            GamePreset::P1024x768 => Some((1024, 768)),
            GamePreset::P800x600 => Some((800, 600)),
        }
    }

    pub fn label(self) -> String {
        match self.size() {
            None if self == GamePreset::Native => "1:1".into(),
            None => "Fit".into(),
            Some((w, h)) => format!("{w}\u{d7}{h}"),
        }
    }

    pub fn id(self) -> String {
        match self.size() {
            None if self == GamePreset::Native => "1to1".into(),
            None => "fit".into(),
            Some((w, h)) => format!("{w}x{h}"),
        }
    }

    pub fn from_id(id: &str) -> Option<GamePreset> {
        GamePreset::ALL.into_iter().find(|p| p.id() == id)
    }
}

/// What the Game view's toolbar does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameCmd {
    SetPreset(GamePreset),
    /// The stream changed state: build the view again.
    Refresh,
}

/// The stage of the Game view (the picture is fitted into it).
#[derive(Component)]
pub struct GameStage;

/// The picture.
#[derive(Component)]
pub struct GamePicture;

/// The live numbers in the toolbar.
#[derive(Component)]
pub struct GameStatsText;

/// A menu button of the Game toolbar.
#[derive(Component, Clone, Copy)]
pub struct GameMenu;

/// What the view keeps between frames.
#[derive(Resource, Default)]
pub struct GameView {
    /// The picture's image (made on the first frame, replaced when its size changes).
    pub image: Option<Handle<Image>>,
    /// The size of the picture in pixels, and the window scale the game was asked for.
    pub picture: UVec2,
    scale: f32,
    buf: Vec<u8>,
    /// *Fit*: the stage's size and since when it has been that.
    fit: UVec2,
    fit_since: Option<Instant>,
    /// The stage's last known size and scale (kept while the Game tab is not on screen).
    last_stage: Option<(UVec2, f32)>,
    last_want: Option<EmbedWant>,
    last_status: Option<EmbedStatus>,
    stats_at: Option<Instant>,
    /// Input: was it captured last frame, where the cursor was last sent.
    captured: bool,
    cursor: Option<Vec2>,
    /// A picture has been shown since the run started.
    pub have_frame: bool,
    /// The share of the newest picture's pixels that are not black (sampled): 0 is a black frame.
    /// The scripted check reads it (the image itself lives on the GPU only).
    pub lit: f32,
}

impl GameView {
    /// Whether a picture is on screen.
    pub fn showing(&self) -> bool {
        self.have_frame
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<GameView>()
        .add_observer(on_menu_button)
        .add_observer(on_menu_chosen)
        .add_systems(Update, (drive, forward).chain());
    // `PRISM_STUDIO_FPS_LOG=1`: once a second, to stderr, how the Studio itself draws while it
    // plays (I9: the numbers of the embedded-Play comparison)
    if std::env::var_os("PRISM_STUDIO_FPS_LOG").is_some_and(|v| v != "0") {
        app.init_resource::<StudioFpsLog>()
            .add_systems(Last, studio_fps_log);
    }
}

#[derive(Resource, Default)]
struct StudioFpsLog {
    ms: Vec<f32>,
    since: Option<Instant>,
}

fn studio_fps_log(
    time: Res<Time<bevy::time::Real>>,
    studio: Res<Studio>,
    mut log: ResMut<StudioFpsLog>,
) {
    log.ms.push(time.delta_secs() * 1000.0);
    let since = *log.since.get_or_insert_with(Instant::now);
    if since.elapsed() < Duration::from_secs(1) {
        return;
    }
    let secs = since.elapsed().as_secs_f32();
    let mut v = std::mem::take(&mut log.ms);
    log.since = Some(Instant::now());
    v.sort_by(|a, b| a.total_cmp(b));
    let at = |p: f32| v[((v.len() as f32 * p) as usize).min(v.len() - 1)];
    let (display, delay, input, game) = studio
        .session()
        .filter(|s| s.play().state().has_process())
        .map(|s| {
            let st = s.play().embed().stats();
            let g = s.play().profile().map(|p| (p.fps, p.p95_ms));
            (st.fps, st.frame_mean_ms, st.input_mean_ms, g)
        })
        .unwrap_or_default();
    eprintln!(
        "[studio-fps] studio {:.1} fps (frame p50 {:.1} p95 {:.1} max {:.1} ms); display {display:.0} pictures/s, delay {delay:.1} ms, input {} ms; game {}",
        v.len() as f32 / secs,
        at(0.5),
        at(0.95),
        v.last().copied().unwrap_or(0.0),
        input.map_or("-".into(), |i| format!("{i:.0}")),
        game.map_or("-".into(), |(f, p)| format!("{f:.0} fps p95 {p:.1} ms")),
    );
}

// ---- the menu ----------------------------------------------------------------------------------

fn on_menu_button(
    ev: On<bevy::ui_widgets::Activate>,
    buttons: Query<(), With<GameMenu>>,
    mut commands: Commands,
) {
    if buttons.get(ev.entity).is_err() {
        return;
    }
    let target = ev.entity;
    commands.queue(move |w: &mut World| {
        let current = w.resource::<Studio>().view.game_preset;
        let items = resolution_items(current);
        crate::details_ui::open_below(w, target, items, false);
    });
}

/// The resolution menu: a tick marks the preset in use.
pub fn resolution_items(current: GamePreset) -> Vec<bevy_prism::inspector::widgets::kit::MenuItem> {
    use bevy_prism::inspector::fonts::Icon;
    use bevy_prism::inspector::widgets::kit::{MenuEntry, MenuItem};
    let mut v = Vec::new();
    for p in GamePreset::ALL {
        let label = if p == GamePreset::Fit {
            "Fit the view".to_string()
        } else if p == GamePreset::Native {
            "1:1 (one game pixel per screen pixel)".to_string()
        } else {
            p.label()
        };
        let e = MenuEntry::new(p.id(), label);
        v.push(if p == current { e.icon(Icon::Check) } else { e }.into());
        if p == GamePreset::Native {
            v.push(MenuItem::Separator);
        }
    }
    v
}

fn on_menu_chosen(
    ev: On<bevy_prism::inspector::widgets::kit::MenuChosen>,
    buttons: Query<(), With<GameMenu>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if buttons.get(ev.entity).is_err() {
        return;
    }
    if let Some(p) = GamePreset::from_id(&ev.id) {
        out.write(StudioCommand::Game(GameCmd::SetPreset(p)));
    }
}

// ---- the picture -------------------------------------------------------------------------------

/// The size the picture should have for the stage: the preset's, or the stage's own once it has
/// kept the same size for a quarter of a second (a resize is a new ring and a new window size).
fn wanted_size(
    preset: GamePreset,
    view: &mut GameView,
    stage: Option<(UVec2, f32)>,
) -> (UVec2, f32) {
    if let Some((w, h)) = preset.size() {
        return (UVec2::new(w, h), 1.0);
    }
    // the view's size is remembered: the Game tab may not be on screen when Play starts, and the
    // first picture should already have the stage's shape (never a 16:9 default that is stretched
    // or letterboxed once the tab shows)
    if let Some(known) = stage.filter(|(s, _)| s.x >= 64 && s.y >= 64) {
        view.last_stage = Some(known);
    }
    let Some((size, scale)) = stage
        .filter(|(s, _)| s.x >= 64 && s.y >= 64)
        .or(view.last_stage)
    else {
        return if view.picture.x > 0 {
            (view.picture, view.scale.max(1.0))
        } else {
            (UVec2::new(1280, 720), 1.0)
        };
    };
    let scale = if preset == GamePreset::Native {
        1.0
    } else {
        scale
    };
    if view.fit != size {
        view.fit = size;
        view.fit_since = Some(Instant::now());
    }
    let settled = view
        .fit_since
        .is_none_or(|t| t.elapsed() >= Duration::from_millis(250));
    if view.picture.x == 0 || settled {
        (size, scale)
    } else {
        (view.picture, view.scale.max(1.0))
    }
}

#[allow(clippy::too_many_arguments)]
/// The rate the game draws and streams at: what the display refreshes at (60 on a 60 Hz one, 120 on
/// a ProMotion one), 60 when it cannot be told. A game at 60 behind a 120 Hz Studio looked half as
/// smooth as the same game in its own window.
pub fn stream_fps(
    monitors: &Query<(&bevy::window::Monitor, Has<bevy::window::PrimaryMonitor>)>,
) -> u32 {
    let hz = monitors
        .iter()
        .filter(|(_, primary)| *primary)
        .chain(monitors.iter().filter(|(_, primary)| !*primary))
        .find_map(|(m, _)| m.refresh_rate_millihertz)
        .map_or(60, |mhz| (mhz as f32 / 1000.0).round() as u32);
    hz.clamp(30, 120)
}

#[allow(clippy::too_many_arguments)]
fn drive(
    studio: Res<Studio>,
    mut view: ResMut<GameView>,
    mut images: ResMut<Assets<Image>>,
    stage: Query<&ComputedNode, With<GameStage>>,
    mut picture: Query<(&mut Node, &mut Visibility, &mut ImageNode), With<GamePicture>>,
    mut stats: Query<&mut Text, With<GameStatsText>>,
    mut out: MessageWriter<StudioCommand>,
    mut redraw: MessageWriter<bevy::window::RequestRedraw>,
    monitors: Query<(&bevy::window::Monitor, Has<bevy::window::PrimaryMonitor>)>,
) {
    let Some(s) = studio.session() else { return };
    let play = s.play();
    let play_optimized = s.play_optimized();
    let embed = play.embed();
    if !play.state().has_process() {
        if view.have_frame || view.last_status.is_some() {
            view.have_frame = false;
            view.last_status = None;
            view.last_want = None;
            view.captured = false;
            view.cursor = None;
        }
        return;
    }
    let status = embed.status();
    if view.last_status.as_ref() != Some(&status) {
        view.last_status = Some(status.clone());
        out.write(StudioCommand::Game(GameCmd::Refresh));
    }
    // 1. what the view wants
    let on_screen = studio.view.game;
    let stage_px = stage.iter().next().map(|n| {
        (
            n.size().round().as_uvec2(),
            1.0 / n.inverse_scale_factor().max(1e-6),
        )
    });
    let (size, scale) = wanted_size(studio.view.game_preset, &mut view, stage_px);
    let want = EmbedWant {
        width: size.x,
        height: size.y,
        scale,
        fps: if on_screen { stream_fps(&monitors) } else { 0 },
        embedded: true,
    };
    if view.last_want != Some(want) {
        view.last_want = Some(want);
        embed.set_want(want);
    }
    if status != EmbedStatus::Streaming {
        return;
    }
    // 2. the newest picture
    let mut buf = std::mem::take(&mut view.buf);
    if let Some(info) = embed.poll_frame(&mut buf) {
        let format = match info.format {
            PixelFormat::Bgra8 => TextureFormat::Bgra8UnormSrgb,
            PixelFormat::Rgba8 => TextureFormat::Rgba8UnormSrgb,
        };
        let px = UVec2::new(info.width, info.height);
        view.lit = lit_share(&buf);
        let mut image = Image::new(
            Extent3d {
                width: info.width,
                height: info.height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            std::mem::take(&mut buf),
            format,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::linear();
        match &view.image {
            Some(h) => {
                let _ = images.insert(h, image);
            }
            None => view.image = Some(images.add(image)),
        }
        view.picture = px;
        view.scale = scale;
        view.have_frame = true;
        redraw.write(bevy::window::RequestRedraw);
    }
    view.buf = buf;
    // 3. fit the picture into the stage (contain: nothing is cropped, the aspect is kept)
    if view.have_frame
        && let Some(stage) = stage.iter().next()
        && let Ok((mut node, mut vis, mut img)) = picture.single_mut()
        && let Some(handle) = &view.image
    {
        if img.image != *handle {
            img.image = handle.clone();
        }
        let (st, inv) = (stage.size(), stage.inverse_scale_factor());
        let p = view.picture.as_vec2();
        let k = (st.x / p.x).min(st.y / p.y);
        if k.is_finite() && k > 0.0 {
            let (w, h) = (Val::Px(p.x * k * inv), Val::Px(p.y * k * inv));
            if node.width != w || node.height != h {
                node.width = w;
                node.height = h;
            }
            if *vis != Visibility::Inherited {
                *vis = Visibility::Inherited;
            }
        }
    }
    // 4. the numbers
    if view
        .stats_at
        .is_none_or(|t| t.elapsed() >= Duration::from_millis(250))
        && let Ok(mut text) = stats.single_mut()
    {
        view.stats_at = Some(Instant::now());
        let st = embed.stats();
        let game_fps = play.profile().map(|p| p.fps);
        let line = stats_line(
            game_fps,
            st.fps,
            st.frame_mean_ms,
            st.input_mean_ms,
            view.picture,
        );
        let line = if play_optimized {
            format!("release \u{b7} {line}")
        } else {
            line
        };
        if text.0 != line {
            text.0 = line;
        }
    }
}

/// The share of the (sampled) pixels of a BGRA or RGBA picture that are not black.
fn lit_share(buf: &[u8]) -> f32 {
    let (mut n, mut lit) = (0usize, 0usize);
    for px in buf.as_chunks::<4>().0.iter().step_by(37) {
        n += 1;
        lit += usize::from(px[0] > 6 || px[1] > 6 || px[2] > 6);
    }
    if n == 0 { 0.0 } else { lit as f32 / n as f32 }
}

/// `1280×720 · 59 fps · 8 ms · input 21 ms`.
///
/// `game` is how often the game draws a frame (its own profiler sample), `view` how many of its
/// pictures the Studio shows a second; they are two numbers because they can differ: a game at 120
/// fps seen through a view that shows 60 looks half as smooth (I9).
pub fn stats_line(
    game_fps: Option<f32>,
    fps: f32,
    frame_ms: f32,
    input_ms: Option<f32>,
    picture: UVec2,
) -> String {
    let mut s = format!("{}\u{d7}{}", picture.x, picture.y);
    if let Some(g) = game_fps {
        s.push_str(&format!(" \u{b7} game {g:.0} fps"));
    }
    s.push_str(&format!(
        " \u{b7} view {fps:.0} fps \u{b7} {frame_ms:.0} ms"
    ));
    if let Some(i) = input_ms {
        s.push_str(&format!(" \u{b7} input {i:.0} ms"));
    }
    s
}

// ---- the input ---------------------------------------------------------------------------------

/// The cursor in the game's logical pixels, if it is inside the picture.
fn cursor_in_picture(
    window: &Window,
    picture: &Query<(&ComputedNode, &UiGlobalTransform), With<GamePicture>>,
    view: &GameView,
) -> Option<Vec2> {
    let cursor = window.cursor_position()?;
    let (node, gt) = picture.single().ok()?;
    let local = crate::viewport::to_image_px(
        cursor,
        gt.translation,
        node.size(),
        node.inverse_scale_factor(),
    );
    let size = node.size();
    if size.x < 1.0 || size.y < 1.0 || local.x < 0.0 || local.y < 0.0 {
        return None;
    }
    if local.x >= size.x || local.y >= size.y {
        return None;
    }
    let game = local / size * view.picture.as_vec2();
    Some(game / view.scale.max(0.25))
}

/// The number the game knows a Studio pad by.
fn pad_id(e: Entity) -> u32 {
    e.index_u32()
}

/// What a gamepad event of the Studio's own backend (gilrs, or a test) says to the game: the raw
/// event, so the game applies its own dead zones and thresholds. `None` for a button or axis the
/// game's names have no word for (`Other(3)`).
pub fn pad_input(ev: &RawGamepadEvent) -> Option<InputEvent> {
    Some(match ev {
        RawGamepadEvent::Connection(c) => match &c.connection {
            GamepadConnection::Connected { name, .. } => InputEvent::PadConnect {
                id: pad_id(c.gamepad),
                name: name.clone(),
            },
            GamepadConnection::Disconnected => InputEvent::PadDisconnect {
                id: pad_id(c.gamepad),
            },
        },
        RawGamepadEvent::Button(b) => InputEvent::PadButton {
            id: pad_id(b.gamepad),
            button: pad_name(&b.button)?,
            value: b.value,
        },
        RawGamepadEvent::Axis(a) => InputEvent::PadAxis {
            id: pad_id(a.gamepad),
            axis: pad_name(&a.axis)?,
            value: a.value,
        },
    })
}

fn pad_name(x: &impl std::fmt::Debug) -> Option<String> {
    let n = format!("{x:?}");
    (!n.starts_with("Other")).then_some(n)
}

#[allow(clippy::too_many_arguments)]
fn forward(
    studio: Res<Studio>,
    mut view: ResMut<GameView>,
    window: Query<&Window, With<PrimaryWindow>>,
    picture: Query<(&ComputedNode, &UiGlobalTransform), With<GamePicture>>,
    mut keys: MessageReader<KeyboardInput>,
    mut buttons: MessageReader<MouseButtonInput>,
    mut wheel: MessageReader<MouseWheel>,
    mut pad_events: MessageReader<RawGamepadEvent>,
    pads: Query<(Entity, Option<&Name>), With<Gamepad>>,
) {
    let captured = studio.view.game_capture && studio.view.game;
    let Some(s) = studio.session() else { return };
    let embed = s.play().embed();
    if !captured {
        if view.captured {
            // let go of everything the game was holding
            embed.send_input(InputEvent::ReleaseAll);
            embed.send_input(InputEvent::Leave);
            view.captured = false;
            view.cursor = None;
        }
        return;
    }
    if !view.captured {
        // the click that captured is not the game's
        view.captured = true;
        keys.clear();
        buttons.clear();
        wheel.clear();
        pad_events.clear();
        // the pads that are plugged in now are the game's from here on
        for (e, name) in &pads {
            embed.send_input(InputEvent::PadConnect {
                id: pad_id(e),
                name: name.map(|n| n.to_string()).unwrap_or_default(),
            });
        }
        return;
    }
    for ev in pad_events.read() {
        if let Some(ev) = pad_input(ev) {
            embed.send_input(ev);
        }
    }
    let Ok(window) = window.single() else { return };
    let pos = cursor_in_picture(window, &picture, &view);
    for ev in keys.read() {
        if ev.key_code == KeyCode::Escape {
            continue;
        }
        embed.send_input(InputEvent::Key {
            code: format!("{:?}", ev.key_code),
            logical: match &ev.logical_key {
                Key::Character(_) | Key::Dead(_) | Key::Unidentified(_) => String::new(),
                named => format!("{named:?}"),
            },
            text: ev.text.as_ref().map(|t| t.to_string()),
            down: ev.state == ButtonState::Pressed,
            repeat: ev.repeat,
        });
    }
    match (pos, view.cursor) {
        (Some(p), last) => {
            if last != Some(p) {
                let d = last.map_or(Vec2::ZERO, |l| p - l);
                embed.send_input(InputEvent::Move {
                    x: p.x,
                    y: p.y,
                    dx: d.x,
                    dy: d.y,
                });
                view.cursor = Some(p);
            }
        }
        (None, Some(_)) => {
            embed.send_input(InputEvent::Leave);
            view.cursor = None;
        }
        (None, None) => {}
    }
    for ev in buttons.read() {
        let down = ev.state == ButtonState::Pressed;
        // a press outside the picture is not the game's; a release always is
        if down && pos.is_none() {
            continue;
        }
        embed.send_input(InputEvent::Button {
            button: format!("{:?}", ev.button),
            down,
        });
    }
    for ev in wheel.read() {
        if pos.is_some() {
            embed.send_input(InputEvent::Wheel {
                x: ev.x,
                y: ev.y,
                lines: ev.unit == MouseScrollUnit::Line,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_have_ids_labels_and_sizes() {
        assert_eq!(GamePreset::default(), GamePreset::Fit);
        assert_eq!(GamePreset::P1280x720.size(), Some((1280, 720)));
        assert_eq!(GamePreset::P1920x1080.label(), "1920\u{d7}1080");
        for p in GamePreset::ALL {
            assert_eq!(GamePreset::from_id(&p.id()), Some(p));
        }
        assert_eq!(GamePreset::from_id("nope"), None);
    }

    #[test]
    fn fit_waits_for_the_stage_to_settle() {
        let mut v = GameView::default();
        // no stage: the default size
        assert_eq!(
            wanted_size(GamePreset::Fit, &mut v, None),
            (UVec2::new(1280, 720), 1.0)
        );
        // the first stage size is taken at once
        let (s, k) = wanted_size(GamePreset::Fit, &mut v, Some((UVec2::new(900, 500), 2.0)));
        assert_eq!((s, k), (UVec2::new(900, 500), 2.0));
        v.picture = s;
        v.scale = k;
        // while it is being resized the old size stays
        let (s, _) = wanted_size(GamePreset::Fit, &mut v, Some((UVec2::new(910, 500), 2.0)));
        assert_eq!(s, UVec2::new(900, 500));
        // a fixed preset ignores the stage
        assert_eq!(
            wanted_size(
                GamePreset::P800x600,
                &mut v,
                Some((UVec2::new(10, 10), 2.0))
            ),
            (UVec2::new(800, 600), 1.0)
        );
    }

    #[test]
    fn the_stats_line_reads_in_one_breath() {
        assert_eq!(
            stats_line(Some(120.3), 59.4, 7.6, Some(20.5), UVec2::new(1280, 720)),
            "1280\u{d7}720 \u{b7} game 120 fps \u{b7} view 59 fps \u{b7} 8 ms \u{b7} input 20 ms"
        );
        assert_eq!(
            stats_line(None, 30.0, 1.0, None, UVec2::new(800, 600)),
            "800\u{d7}600 \u{b7} view 30 fps \u{b7} 1 ms"
        );
    }

    #[test]
    fn a_backend_gamepad_event_becomes_the_link_s() {
        use bevy::input::gamepad::{
            GamepadAxis, GamepadButton, GamepadConnectionEvent, RawGamepadAxisChangedEvent,
            RawGamepadButtonChangedEvent,
        };
        let e = Entity::from_raw_u32(9).unwrap();
        let id = pad_id(e);
        assert_eq!(
            pad_input(&RawGamepadEvent::Connection(GamepadConnectionEvent::new(
                e,
                GamepadConnection::Connected {
                    name: "pad".into(),
                    vendor_id: None,
                    product_id: None
                }
            ))),
            Some(InputEvent::PadConnect {
                id,
                name: "pad".into()
            })
        );
        assert_eq!(
            pad_input(&RawGamepadEvent::Connection(GamepadConnectionEvent::new(
                e,
                GamepadConnection::Disconnected
            ))),
            Some(InputEvent::PadDisconnect { id })
        );
        assert_eq!(
            pad_input(&RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
                e,
                GamepadButton::DPadUp,
                1.0
            ))),
            Some(InputEvent::PadButton {
                id,
                button: "DPadUp".into(),
                value: 1.0
            })
        );
        assert_eq!(
            pad_input(&RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(
                e,
                GamepadAxis::RightStickY,
                -0.5
            ))),
            Some(InputEvent::PadAxis {
                id,
                axis: "RightStickY".into(),
                value: -0.5
            })
        );
        assert_eq!(
            pad_input(&RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
                e,
                GamepadButton::Other(5),
                1.0
            ))),
            None,
            "a button the game has no name for is not sent"
        );
    }
}
