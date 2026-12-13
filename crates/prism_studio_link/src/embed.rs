//! The game's half of the embedded Game view (S13): `prism.frame.subscribe` /
//! `prism.frame.unsubscribe` and `prism.input`.
//!
//! * **Subscribe** (the Studio made a shared-memory ring, `prism_slp::frames`): the game opens it,
//!   resizes its primary window to the size the view asked for (a scale factor override makes the
//!   logical size the preset's), and **conceals the window** (see [`conceal`]). Each frame, at most `fps` times a
//!   second and with at most three captures in flight, a [`Screenshot`] of the window is asked;
//!   when it is read back the pixels (opaque, in the ring's channel order, scaled if the window is
//!   not the size of the ring yet) are written into the ring.
//! * **Input**: the events of `prism.input` wait in a queue the server's thread fills; a `First`
//!   system turns them into Bevy's own messages (`KeyboardInput`, `MouseButtonInput`,
//!   `CursorMoved`, `MouseMotion`, `MouseWheel`, `CursorLeft`) and sets the window's cursor
//!   position, so the game cannot tell them from a real window's. The newest batch's number is
//!   stamped on the frames drawn after it: the Studio's end-to-end latency.
//! * **Unsubscribe** (the pop-out): the window comes back with the size it had.
//!
//! With `PRISM_EMBED=1` in the environment the window is concealed from the first frame (the Studio
//! sets it when the Game view is embedded), so it never flashes.
//!
//! **Why not `Window::visible = false`.** On macOS a hidden window gets no drawables worth the
//! name: a `Screenshot` of it comes back all zeros (the Game tab was black, I1). A window that is
//! *shown* but far off every screen renders and captures normally, and nobody sees it. So on
//! macOS "hidden" means shown at [`OFFSCREEN`], and the position it had is put back on unsubscribe;
//! elsewhere it still means `visible = false`.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyCode, KeyboardInput};
use bevy::input::mouse::{MouseButton, MouseButtonInput, MouseMotion, MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::reflect::FromReflect;
use bevy::reflect::enums::{DynamicEnum, DynamicVariant};
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::window::{CursorLeft, CursorMoved, PrimaryWindow};
use prism_slp::RpcError;
use prism_slp::frames::{FrameMeta, PixelFormat, Ring};
use prism_slp::input::{InputEvent, batch_from_json};
use serde_json::{Value, json};

/// Captures in flight at once (the ring has three slots).
const IN_FLIGHT: u32 = 3;

static QUEUE: Mutex<Vec<InputEvent>> = Mutex::new(Vec::new());
static NEWEST_SEQ: AtomicU64 = AtomicU64::new(0);
static APPLIED_SEQ: AtomicU64 = AtomicU64::new(0);

/// `prism.input`, called on the server's thread: queue the events, answer at once.
pub(crate) fn push_input(params: &Value) -> Result<Value, RpcError> {
    let (seq, events) = batch_from_json(params);
    QUEUE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .extend(events);
    NEWEST_SEQ.fetch_max(seq, Ordering::SeqCst);
    Ok(json!({"ok": true, "seq": seq}))
}

struct SavedWindow {
    width: f32,
    height: f32,
    scale_override: Option<f32>,
    present_mode: bevy::window::PresentMode,
    position: bevy::window::WindowPosition,
}

/// Where a concealed window sits on macOS: shown, but on no screen.
const OFFSCREEN: IVec2 = IVec2::new(-30_000, -30_000);

/// Hides the window from the user's eyes (`hide`) or gives it back. See the module's docs for why
/// macOS does not use `visible = false`. `saved` is the position to come back to.
fn conceal(window: &mut Window, hide: bool, saved: Option<&bevy::window::WindowPosition>) {
    if cfg!(target_os = "macos") {
        window.visible = true;
        if hide {
            window.position = bevy::window::WindowPosition::At(OFFSCREEN);
        } else if let Some(p) = saved {
            // `Automatic` only places a window when it is created: a window that moved needs a place
            window.position = match p {
                bevy::window::WindowPosition::Automatic => {
                    bevy::window::WindowPosition::Centered(bevy::window::MonitorSelection::Primary)
                }
                p => *p,
            };
        }
    } else {
        window.visible = !hide;
    }
}

#[derive(Resource)]
pub(crate) struct Embed {
    ring: Option<Arc<Ring>>,
    fps: u32,
    hidden: bool,
    saved: Option<SavedWindow>,
    frames: Arc<AtomicU64>,
    in_flight: Arc<AtomicU32>,
    next_capture: Instant,
    /// Keys and buttons this stream pressed and has not released.
    held_keys: HashSet<KeyCode>,
    held_buttons: HashSet<String>,
    cursor: Option<Vec2>,
    /// Where the window was before `PRISM_EMBED` concealed it at the start.
    start_position: Option<bevy::window::WindowPosition>,
}

impl Default for Embed {
    fn default() -> Self {
        let now = Instant::now();
        Embed {
            ring: None,
            fps: 60,
            hidden: std::env::var_os("PRISM_EMBED").is_some_and(|v| v != "0"),
            saved: None,
            frames: Arc::default(),
            in_flight: Arc::default(),
            next_capture: now,
            held_keys: HashSet::new(),
            held_buttons: HashSet::new(),
            cursor: None,
            start_position: None,
        }
    }
}

fn now_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0)
}

/// `prism.frame.subscribe { name?, width, height, scale?, fps?, hide? }` on the main thread.
pub(crate) fn subscribe(world: &mut World, params: &Value) -> Result<Value, RpcError> {
    let u = |k: &str| params.get(k).and_then(Value::as_u64);
    let new_ring = match params.get("name").and_then(Value::as_str) {
        Some(name) => Some(Arc::new(Ring::open(name).map_err(|e| {
            RpcError::new(-32010, format!("cannot open the frame ring {name}: {e}"))
        })?)),
        None => None,
    };
    let scale = params
        .get("scale")
        .and_then(Value::as_f64)
        .map(|s| s as f32)
        .filter(|s| *s >= 0.25)
        .unwrap_or(1.0);
    let (width, height) = match (&new_ring, u("width"), u("height")) {
        (Some(r), _, _) => (r.width(), r.height()),
        (None, Some(w), Some(h)) => (w as u32, h as u32),
        _ => (0, 0),
    };
    no_nap();
    let hide = params.get("hide").and_then(Value::as_bool).unwrap_or(true);
    let mut embed = world.remove_resource::<Embed>().unwrap_or_default();
    if let Some(r) = new_ring {
        embed.ring = Some(r);
    }
    if let Some(fps) = u("fps") {
        embed.fps = fps as u32;
    }
    embed.hidden = hide;
    embed.next_capture = Instant::now();
    let mut q = world.query_filtered::<&mut Window, With<PrimaryWindow>>();
    let ok = if let Ok(mut window) = q.single_mut(world) {
        if embed.saved.is_none() {
            embed.saved = Some(SavedWindow {
                width: window.resolution.width(),
                height: window.resolution.height(),
                scale_override: window.resolution.scale_factor_override(),
                present_mode: window.present_mode,
                position: embed.start_position.take().unwrap_or(window.position),
            });
        }
        if width > 0 && height > 0 {
            window.resolution.set_scale_factor_override(Some(scale));
            window
                .resolution
                .set(width as f32 / scale, height as f32 / scale);
        }
        conceal(&mut window, hide, embed.saved.as_ref().map(|s| &s.position));
        if !hide {
            window.focused = true;
        }
        // a hidden window has no screen to wait for: a vsynced swap chain would only block the game
        if hide {
            window.present_mode = bevy::window::PresentMode::AutoNoVsync;
        } else if let Some(s) = &embed.saved {
            window.present_mode = s.present_mode;
        }
        true
    } else {
        false
    };
    let format = embed.ring.as_ref().map(|r| r.format());
    world.insert_resource(embed);
    if !ok {
        return Err(RpcError::new(-32011, "the game has no primary window"));
    }
    Ok(json!({
        "ok": true, "width": width, "height": height,
        "format": format.map(|f| format!("{f:?}")),
        "visible": !hide,
    }))
}

/// `prism.frame.unsubscribe`: the window is the game's own again.
pub(crate) fn unsubscribe(world: &mut World) -> Result<Value, RpcError> {
    let mut embed = world.remove_resource::<Embed>().unwrap_or_default();
    embed.ring = None;
    embed.hidden = false;
    let saved = embed.saved.take();
    let mut q = world.query_filtered::<&mut Window, With<PrimaryWindow>>();
    if let Ok(mut window) = q.single_mut(world) {
        if let Some(s) = saved {
            window
                .resolution
                .set_scale_factor_override(s.scale_override);
            window.resolution.set(s.width, s.height);
            window.present_mode = s.present_mode;
            conceal(&mut window, false, Some(&s.position));
        } else {
            // never subscribed: only the start-up concealment is to be undone
            conceal(&mut window, false, embed.start_position.as_ref());
        }
    }
    world.insert_resource(embed);
    Ok(json!({"ok": true, "visible": true}))
}

/// `PRISM_EMBED=1`: the window never shows until the Studio lets go of it.
pub(crate) fn hide_at_start(app: &mut App) {
    if std::env::var_os("PRISM_EMBED").is_some_and(|v| v != "0") {
        let world = app.world_mut();
        let mut q = world.query_filtered::<&mut Window, With<PrimaryWindow>>();
        let mut first = None;
        for mut w in q.iter_mut(world) {
            first.get_or_insert(w.position);
            conceal(&mut w, true, None);
        }
        if let Some(mut embed) = world.get_resource_mut::<Embed>() {
            embed.start_position = first;
        }
    }
}

/// Asks for pictures.
pub(crate) fn capture(
    mut commands: Commands,
    embed: Option<ResMut<Embed>>,
    windows: Query<(), With<PrimaryWindow>>,
) {
    let Some(mut embed) = embed else { return };
    if windows.is_empty() {
        return;
    }
    let Some(ring) = embed.ring.clone() else {
        return;
    };
    if embed.fps == 0
        || embed.in_flight.load(Ordering::SeqCst) >= IN_FLIGHT
        || Instant::now() < embed.next_capture
    {
        return;
    }
    embed.next_capture = Instant::now() + Duration::from_secs_f64(1.0 / embed.fps as f64 * 0.9);
    let frame = embed.frames.fetch_add(1, Ordering::SeqCst) + 1;
    let meta = FrameMeta {
        frame,
        captured_us: now_us(),
        input_seq: APPLIED_SEQ.load(Ordering::SeqCst),
    };
    let in_flight = embed.in_flight.clone();
    in_flight.fetch_add(1, Ordering::SeqCst);
    commands.spawn(Screenshot::primary_window()).observe(
        move |captured: On<ScreenshotCaptured>| {
            let image = &captured.image;
            if let Some(data) = image.data.as_deref() {
                let format = match image.texture_descriptor.format {
                    TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => {
                        Some(PixelFormat::Rgba8)
                    }
                    TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb => {
                        Some(PixelFormat::Bgra8)
                    }
                    _ => None,
                };
                if let Some(from) = format {
                    write_frame(&ring, data, image.width(), image.height(), from, meta);
                }
            }
            in_flight.fetch_sub(1, Ordering::SeqCst);
        },
    );
}

/// Copies `src` into the ring: opaque, in the ring's channel order, nearest-neighbour scaled when
/// the window is not (yet) the ring's size.
fn write_frame(ring: &Ring, src: &[u8], sw: u32, sh: u32, from: PixelFormat, meta: FrameMeta) {
    if sw == 0 || sh == 0 || src.len() < sw as usize * sh as usize * 4 {
        return;
    }
    let (dw, dh) = (ring.width(), ring.height());
    let swap = from != ring.format();
    let px = |d: &mut [u8; 4], p: &[u8; 4]| {
        *d = if swap {
            [p[2], p[1], p[0], 255]
        } else {
            [p[0], p[1], p[2], 255]
        };
    };
    let mut out = vec![0u8; ring.frame_len()];
    let (out_px, _) = out.as_chunks_mut::<4>();
    let (src_px, _) = src.as_chunks::<4>();
    for y in 0..dh as usize {
        let sy = (y as u64 * sh as u64 / dh as u64) as usize;
        let row = &mut out_px[y * dw as usize..(y + 1) * dw as usize];
        if sw == dw {
            let s = &src_px[sy * sw as usize..(sy + 1) * sw as usize];
            for (d, p) in row.iter_mut().zip(s) {
                px(d, p);
            }
        } else {
            for (x, d) in row.iter_mut().enumerate() {
                let sx = (x as u64 * sw as u64 / dw as u64) as usize;
                px(d, &src_px[sy * sw as usize + sx]);
            }
        }
    }
    ring.write(&out, meta);
}

fn key_code(name: &str) -> Option<KeyCode> {
    KeyCode::from_reflect(&DynamicEnum::new(name, DynamicVariant::Unit))
}

fn logical_key(named: &str, text: Option<&str>) -> Key {
    if !named.is_empty()
        && let Some(k) = Key::from_reflect(&DynamicEnum::new(named, DynamicVariant::Unit))
    {
        return k;
    }
    match text {
        Some(t) if !t.is_empty() => Key::Character(t.into()),
        _ => Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
    }
}

fn mouse_button(name: &str) -> Option<MouseButton> {
    Some(match name {
        "Left" => MouseButton::Left,
        "Right" => MouseButton::Right,
        "Middle" => MouseButton::Middle,
        "Back" => MouseButton::Back,
        "Forward" => MouseButton::Forward,
        other => MouseButton::Other(
            other
                .strip_prefix("Other(")?
                .strip_suffix(')')?
                .parse()
                .ok()?,
        ),
    })
}

fn state(down: bool) -> ButtonState {
    if down {
        ButtonState::Pressed
    } else {
        ButtonState::Released
    }
}

/// Turns the queued events into Bevy's input messages (before `PreUpdate`'s input systems).
pub(crate) fn apply_input(world: &mut World) {
    let events: Vec<InputEvent> =
        std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()));
    let newest = NEWEST_SEQ.load(Ordering::SeqCst);
    if events.is_empty() {
        APPLIED_SEQ.store(newest, Ordering::SeqCst);
        return;
    }
    let Some(window) = world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .iter(world)
        .next()
    else {
        return;
    };
    let scale = world
        .get::<Window>(window)
        .map(|w| w.resolution.scale_factor())
        .unwrap_or(1.0);
    let mut embed = world.remove_resource::<Embed>().unwrap_or_default();
    for ev in events {
        match ev {
            InputEvent::Key {
                code,
                logical,
                text,
                down,
                repeat,
            } => {
                let Some(key_code) = key_code(&code) else {
                    continue;
                };
                if down {
                    embed.held_keys.insert(key_code);
                } else {
                    embed.held_keys.remove(&key_code);
                }
                write_message(
                    world,
                    KeyboardInput {
                        logical_key: logical_key(&logical, text.as_deref()),
                        text: text
                            .filter(|t| down && !t.is_empty())
                            .map(|t| t.as_str().into()),
                        key_code,
                        state: state(down),
                        repeat,
                        window,
                    },
                );
            }
            InputEvent::Button { button, down } => {
                let Some(b) = mouse_button(&button) else {
                    continue;
                };
                if down {
                    embed.held_buttons.insert(button);
                } else {
                    embed.held_buttons.remove(&button);
                }
                write_message(
                    world,
                    MouseButtonInput {
                        button: b,
                        state: state(down),
                        window,
                    },
                );
            }
            InputEvent::Move { x, y, dx, dy } => {
                let position = Vec2::new(x, y);
                let delta = embed.cursor.map(|_| Vec2::new(dx, dy));
                embed.cursor = Some(position);
                if let Some(mut w) = world.get_mut::<Window>(window) {
                    w.set_physical_cursor_position(Some(position.as_dvec2() * scale as f64));
                }
                write_message(
                    world,
                    CursorMoved {
                        window,
                        position,
                        delta,
                    },
                );
                write_message(
                    world,
                    MouseMotion {
                        delta: Vec2::new(dx, dy),
                    },
                );
            }
            InputEvent::Wheel { x, y, lines } => write_message(
                world,
                MouseWheel {
                    unit: if lines {
                        MouseScrollUnit::Line
                    } else {
                        MouseScrollUnit::Pixel
                    },
                    x,
                    y,
                    window,
                    phase: bevy::input::touch::TouchPhase::Moved,
                },
            ),
            InputEvent::Leave => {
                embed.cursor = None;
                if let Some(mut w) = world.get_mut::<Window>(window) {
                    w.set_physical_cursor_position(None);
                }
                write_message(world, CursorLeft { window });
            }
            InputEvent::ReleaseAll => release_all(world, &mut embed, window),
        }
    }
    world.insert_resource(embed);
    APPLIED_SEQ.store(newest, Ordering::SeqCst);
}

fn release_all(world: &mut World, embed: &mut Embed, window: Entity) {
    for key_code in std::mem::take(&mut embed.held_keys) {
        write_message(
            world,
            KeyboardInput {
                logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
                text: None,
                key_code,
                state: ButtonState::Released,
                repeat: false,
                window,
            },
        );
    }
    for name in std::mem::take(&mut embed.held_buttons) {
        if let Some(button) = mouse_button(&name) {
            write_message(
                world,
                MouseButtonInput {
                    button,
                    state: ButtonState::Released,
                    window,
                },
            );
        }
    }
}

fn write_message<M: Message>(world: &mut World, m: M) {
    if let Some(mut messages) = world.get_resource_mut::<Messages<M>>() {
        messages.write(m);
    }
}

/// Tells macOS this process is doing user-initiated, latency-sensitive work (once): a game whose
/// window is hidden is the kind of process App Nap throttles (late timers).
#[cfg(target_os = "macos")]
fn no_nap() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical,
            &NSString::from_str("Prism Studio is showing this game"),
        );
        std::mem::forget(activity);
    });
}

#[cfg(not(target_os = "macos"))]
fn no_nap() {}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_made_opaque_swizzled_and_scaled_into_the_ring() {
        let name = prism_slp::frames::new_name();
        let mut studio = Ring::create(&name, 2, 2, PixelFormat::Bgra8).unwrap();
        let game = Ring::open(&name).unwrap();
        studio.unlink();
        // a 1x1 RGBA picture with a transparent pixel fills the 2x2 BGRA ring opaque
        write_frame(
            &game,
            &[10, 20, 30, 0],
            1,
            1,
            PixelFormat::Rgba8,
            FrameMeta {
                frame: 1,
                captured_us: 5,
                input_seq: 2,
            },
        );
        let mut got = Vec::new();
        let meta = studio.read_latest(0, &mut got).unwrap();
        assert_eq!((meta.frame, meta.captured_us, meta.input_seq), (1, 5, 2));
        assert_eq!(got, [30, 20, 10, 255].repeat(4));
    }

    #[test]
    fn keys_and_buttons_are_found_by_name() {
        assert_eq!(key_code("KeyA"), Some(KeyCode::KeyA));
        assert_eq!(key_code("ArrowLeft"), Some(KeyCode::ArrowLeft));
        assert_eq!(key_code("NoSuchKey"), None);
        assert_eq!(mouse_button("Left"), Some(MouseButton::Left));
        assert_eq!(mouse_button("Other(7)"), Some(MouseButton::Other(7)));
        assert_eq!(mouse_button("Nope"), None);
        assert_eq!(logical_key("Enter", None), Key::Enter);
        assert_eq!(logical_key("", Some("a")), Key::Character("a".into()));
    }
}
