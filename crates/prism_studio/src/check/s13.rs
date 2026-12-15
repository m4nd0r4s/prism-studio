//! The scripted check of the **embedded Game view** (S13): the real Studio window plays the real
//! Volley (built with its `studio` feature, `target/debug/volley` of the sibling checkout, or
//! `PRISM_STUDIO_VOLLEY_EXE`) and shows it in the pinned Game tab.
//!
//! What it shows (I3b: the game has **no OS window at all**): the game process owns no window in
//! the window server (`CGWindowList`) and is no Dock app, and its picture is in the Game tab,
//! lit, stream measured (frame rate, delay, how many pictures the Studio missed); a click
//! **captures** input and the keys the Studio gets reach **the game's own `ButtonInput`** (asked
//! over BRP), and **Esc releases** them, a key held at that moment included; the **resolution
//! presets** and *Fit* resize the game's virtual window and its render (asked over BRP: the size
//! and the aspect are the tab's); **Stop** leaves the card and the process is gone. The input latency (a batch sent to
//! the first picture drawn after the game applied it) is measured over a run of key presses.
//!
//! Skipped (one note) without a Volley binary. `PRISM_STUDIO_CHECK_ONLY=embed` runs it alone. It
//! tells a black picture from a drawn one (the game draws offscreen, so a locked screen does not
//! blacken it).

use bevy::input::ButtonState;
use bevy::input::gamepad::{
    GamepadAxis, GamepadButton, GamepadConnection, GamepadConnectionEvent,
    RawGamepadAxisChangedEvent, RawGamepadButtonChangedEvent, RawGamepadEvent,
};
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::window::PrimaryWindow;
use prism_studio_core::embed::EmbedStatus;
use serde_json::{Value, json};

use super::volley::{copy_dir, find};
use super::*;
use crate::game_view::{GameCmd, GamePreset, GameView};

pub(super) fn exe() -> Option<PathBuf> {
    let p = std::env::var_os("PRISM_STUDIO_VOLLEY_EXE")
        .map(PathBuf::from)
        .or_else(|| find().map(|d| d.join("target/debug/volley")))?;
    p.is_file().then_some(p)
}

/// The game's process id, remembered across the steps.
static PID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(super) fn status(w: &World) -> EmbedStatus {
    studio(w)
        .session()
        .map_or(EmbedStatus::Off, |s| s.play().embed().status())
}

fn game_pid(w: &World) -> Option<u32> {
    studio(w).session().and_then(|s| s.play().pid())
}

/// How many windows the window server lists for `pid` (macOS; `None` elsewhere or when it cannot
/// be asked). A game that is embedded owns none.
pub(super) fn os_windows(pid: u32) -> Option<usize> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let script = "ObjC.import('CoreGraphics'); function run(a) { \
        const l = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionAll, 0))); \
        return String(l.filter(w => w.kCGWindowOwnerPID === parseInt(a[0])).length); }";
    let out = std::process::Command::new("osascript")
        .args(["-l", "JavaScript", "-e", script, &pid.to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// Whether macOS thinks the process is a background process (no Dock icon, no menu bar).
pub(super) fn background_only(pid: u32) -> Option<bool> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let asn = std::process::Command::new("lsappinfo")
        .arg("find")
        .arg(format!("pid={pid}"))
        .output()
        .ok()?;
    let asn = String::from_utf8_lossy(&asn.stdout).trim().to_string();
    if asn.is_empty() {
        // not registered with the window server at all: as background as it gets
        return Some(true);
    }
    let kind = std::process::Command::new("lsappinfo")
        .args(["info", "-only", "ApplicationType", &asn])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&kind.stdout).contains("BackgroundOnly"))
}

pub(super) fn alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Where the game thinks its cursor is (physical px), from its own `Window` (BRP).
fn game_cursor(w: &World) -> Option<(f64, f64)> {
    let client = studio(w).session()?.play().client()?;
    let v = client
        .call(
            "world.query",
            json!({"data": {"components": ["bevy_window::window::Window"]},
                   "filter": {"with": ["bevy_window::window::PrimaryWindow"]}}),
            std::time::Duration::from_secs(3),
        )
        .ok()?;
    let c =
        v.pointer("/0/components/bevy_window::window::Window/internal/physical_cursor_position")?;
    Some((c.get(0)?.as_f64()?, c.get(1)?.as_f64()?))
}

/// The game's virtual window as the game itself reports it (BRP): physical size and scale factor.
fn game_window(w: &World) -> Option<(u32, u32, f64)> {
    let client = studio(w).session()?.play().client()?;
    let v = client
        .call(
            "world.query",
            json!({"data": {"components": ["bevy_window::window::Window"]},
                   "filter": {"with": ["bevy_window::window::PrimaryWindow"]}}),
            std::time::Duration::from_secs(3),
        )
        .ok()?;
    let c = v.pointer("/0/components/bevy_window::window::Window/resolution")?;
    let n = |k: &str| c.get(k).and_then(|x| x.as_f64());
    Some((
        n("physical_width")? as u32,
        n("physical_height")? as u32,
        n("scale_factor_override")
            .or_else(|| n("scale_factor"))
            .unwrap_or(1.0),
    ))
}

fn picture(w: &World) -> UVec2 {
    w.resource::<GameView>().picture
}

fn any_text(w: &mut World, needle: &str) -> bool {
    let mut q = w.query::<&Text>();
    q.iter(w).any(|t| t.0.contains(needle))
}

#[derive(Resource)]
struct PadEntity(Entity);

fn name_exists(w: &mut World, id: &str) -> bool {
    let mut q = w.query::<&Name>();
    q.iter(w).any(|n| n.as_str() == id)
}

/// The Studio window gets this key, as the keyboard would send it.
fn key(w: &mut World, code: KeyCode, down: bool) {
    let window = w
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .iter(w)
        .next()
        .expect("the Studio window");
    let d = matches!(code, KeyCode::KeyD);
    w.write_message(KeyboardInput {
        key_code: code,
        logical_key: if d {
            Key::Character("d".into())
        } else {
            Key::Unidentified(NativeKey::Unidentified)
        },
        state: if down {
            ButtonState::Pressed
        } else {
            ButtonState::Released
        },
        text: (d && down).then(|| "d".into()),
        repeat: false,
        window,
    });
}

/// The keys the *game* thinks are held, from its own `ButtonInput<KeyCode>` (BRP).
fn game_pressed(w: &World) -> Option<Vec<String>> {
    let client = studio(w).session()?.play().client()?;
    let v = client
        .call(
            "world.get_resources",
            json!({"resource": "bevy_input::button_input::ButtonInput<bevy_input::keyboard::KeyCode>"}),
            std::time::Duration::from_secs(3),
        )
        .ok()?;
    let pressed = v.pointer("/value/pressed")?.as_array()?;
    Some(
        pressed
            .iter()
            .filter_map(|k| k.as_str().map(str::to_string))
            .collect(),
    )
}

/// The gamepads the *game* has (BRP `world.query` on `Gamepad`): one `Gamepad` component each, as
/// the game's own gamepad systems made it from the events the Studio forwarded.
fn game_pads(w: &World) -> Option<Vec<Value>> {
    let client = studio(w).session()?.play().client()?;
    let v = client
        .call(
            "world.query",
            json!({"data": {"components": ["bevy_input::gamepad::Gamepad"]}}),
            std::time::Duration::from_secs(3),
        )
        .ok()?;
    Some(v.as_array()?.to_vec())
}

/// What the game's input map says now, from its `InputLive` resource (BRP): `(action, x, pressed)`.
fn game_actions(w: &World) -> Option<Vec<(String, f64, bool)>> {
    let client = studio(w).session()?.play().client()?;
    let v = client
        .call(
            "world.get_resources",
            json!({"resource": "bevy_gobo::input::InputLive"}),
            std::time::Duration::from_secs(3),
        )
        .ok()?;
    Some(
        v.pointer("/value/actions")?
            .as_array()?
            .iter()
            .filter_map(|a| {
                Some((
                    a.get("name")?.as_str()?.to_string(),
                    a.get("x")?.as_f64()?,
                    a.get("pressed")?.as_bool()?,
                ))
            })
            .collect(),
    )
}

fn action_of(acts: &Option<Vec<(String, f64, bool)>>, n: &str) -> Option<(String, f64, bool)> {
    acts.as_ref()
        .and_then(|a| a.iter().find(|(k, ..)| k == n).cloned())
}

fn percentile(v: &mut [f32], p: f32) -> f32 {
    v.sort_by(|a, b| a.total_cmp(b));
    if v.is_empty() {
        return 0.0;
    }
    v[((v.len() as f32 * p) as usize).min(v.len() - 1)]
}

/// The steps. `tmp` is the check's temporary directory (removed at the end).
pub fn run(p: &mut Prog, shots: &Option<PathBuf>, tmp: &Path) {
    let (Some(src), Some(exe)) = (find(), exe()) else {
        p.act(1, "no Volley build with the studio feature", |_, r| {
            r.ok(
                true,
                "no Volley binary (cargo build --features studio in Volley): S13's scenario is skipped",
            );
        });
        return;
    };
    let dir = tmp.join("embed");
    {
        let dir = dir.clone();
        p.act(2, "S13: open a copy of Volley's content", move |w, _| {
            copy_dir(&src.join("assets"), &dir.join("assets"));
            copy_dir(&src.join("scripts"), &dir.join("scripts"));
            super::volley::copy_manifests(&src, &dir);
            let _ = fs::write(
                dir.join("Cargo.toml"),
                "[package]\nname = \"volley\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            );
            // Play last good build starts the Volley binary that is already built
            let _ = fs::create_dir_all(dir.join(".prism"));
            let _ = fs::write(
                dir.join(".prism/last_good_build.json"),
                json!({"exe": exe, "linked": true, "at": 1}).to_string(),
            );
            // the check expects the game, not its menu (an earlier scenario, K3, clears this)
            unsafe { std::env::set_var("VOLLEY_NO_MENU", "1") };
            w.write_message(StudioCommand::OpenProject(dir.clone()));
        });
    }
    p.until("the project", 60, |w| {
        studio(w).is_open() && page_ready(w, crate::pages::ASSETS)
    });
    p.act(3, "the Game tab, then Play (the built game)", |w, r| {
        r.ok(
            studio(w)
                .session()
                .is_some_and(|s| s.last_good_build().is_some()),
            "the project has a game to play",
        );
        w.write_message(StudioCommand::ShowGame);
    });
    p.act(4, "Play", |w, _| {
        w.write_message(StudioCommand::PlayLastGood);
    });
    p.until("the game streams into the tab", 120, |w| {
        status(w) == EmbedStatus::Streaming && w.resource::<GameView>().showing()
    });
    p.until("the Game tab shows a lit picture", 60, |w| {
        w.resource::<GameView>().lit > 0.01
    });
    p.act(20, "the picture is in the Game tab", |w, r| {
        let pid = game_pid(w);
        r.ok(pid.is_some(), "the game is a process of its own");
        if let Some(n) = pid.and_then(os_windows) {
            r.ok(
                n == 0,
                format!("the game process owns no OS window ({n} in the window server's list)"),
            );
        }
        if let Some(bg) = pid.and_then(background_only) {
            r.ok(bg, "and it is no Dock app (macOS: BackgroundOnly)");
        }
        let lit = w.resource::<GameView>().lit;
        r.ok(
            lit > 0.01,
            format!(
                "the Game tab shows lit frames ({:.1}% of the picture is not black)",
                lit * 100.0
            ),
        );
        r.ok(
            name_exists(w, "studio.game.picture") && !any_text(w, "Running in its own window"),
            "the Game tab shows the picture, not the card",
        );
        let want = studio(w).session().map(|s| s.play().embed().want());
        let pic = picture(w);
        r.ok(
            want.is_some_and(|x| (x.width, x.height) == (pic.x, pic.y)) && pic.x >= 64,
            format!(
                "Fit: the picture is the size of the view ({}×{})",
                pic.x, pic.y
            ),
        );
        r.ok(
            any_text(w, "fps"),
            "the toolbar reads the stream's numbers (fps, delay)",
        );
        let s = studio(w).session().map(|s| s.play().embed().stats());
        r.ok(
            s.as_ref().is_some_and(|s| s.frames >= 1),
            format!("pictures arrive ({:?} read so far)", s.map(|s| s.frames)),
        );
    });
    p.shot(shots, "s13_game");
    // the stream, measured over a few seconds
    p.act(1, "measure the stream", |w, _| {
        studio(w).session().unwrap().play().embed().reset_stats();
    });
    p.act(240, "pictures a second, and their delay", |w, r| {
        let s = studio(w).session().unwrap().play().embed().stats();
        // `fps` is what the Studio reads (its own frame rate caps it: in the whole check, with every
        // earlier scenario's panels alive, a debug Studio on a busy machine draws 10 to 15 frames a
        // second); the game's rate is read plus missed
        let made = if s.frames > 0 {
            s.fps * (s.frames + s.skipped) as f32 / s.frames as f32
        } else {
            0.0
        };
        r.ok(
            s.fps >= 8.0 && made >= 20.0,
            format!(
                "{:.0} pictures a second read, {made:.0} made by the game, {:.1} ms from the game's request to the Studio ({} read, {} missed)",
                s.fps, s.frame_mean_ms, s.frames, s.skipped
            ),
        );
        r.ok(
            s.frame_mean_ms < 120.0,
            "a picture is at most a few frames old when the Studio holds it",
        );
    });
    // input
    p.act(2, "a click captures input", |w, _| {
        w.write_message(StudioCommand::GameCapture(true));
    });
    p.act(12, "the first key", |w, r| {
        r.ok(studio(w).view.game_capture, "input is captured");
        r.ok(
            any_text(w, "Input captured"),
            "the chip says it (Esc releases)",
        );
        studio(w).session().unwrap().play().embed().reset_stats();
        key(w, KeyCode::KeyD, true);
    });
    p.act(25, "the game holds the key", |w, r| {
        let keys = game_pressed(w);
        r.ok(
            keys.as_ref().is_some_and(|k| k.iter().any(|k| k == "KeyD")),
            format!("the key reached the game's own ButtonInput ({keys:?})"),
        );
        key(w, KeyCode::KeyD, false);
    });
    p.act(25, "and lets it go", |w, r| {
        let keys = game_pressed(w);
        r.ok(
            keys.as_ref()
                .is_some_and(|k| !k.iter().any(|k| k == "KeyD")),
            format!("the release reached it too ({keys:?})"),
        );
    });
    // I9: a gamepad of the Studio's machine reaches the game. The events are what the backend
    // (gilrs) writes: a connection, a button, an axis; the Studio forwards them while captured.
    p.act(2, "I9: a gamepad is plugged into the Studio", |w, _| {
        let pad = w.spawn_empty().id();
        w.insert_resource(PadEntity(pad));
        let ev = GamepadConnectionEvent::new(
            pad,
            GamepadConnection::Connected {
                name: "check pad".into(),
                vendor_id: None,
                product_id: None,
            },
        );
        w.write_message(ev.clone());
        w.write_message(RawGamepadEvent::Connection(ev));
    });
    p.act(25, "I9: the game has a gamepad", |w, r| {
        let pads = game_pads(w);
        r.ok(
            pads.as_ref().is_some_and(|p| p.len() == 1),
            format!("one gamepad reached the game ({pads:?})"),
        );
        let pad = w.resource::<PadEntity>().0;
        w.write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
            pad,
            GamepadButton::South,
            1.0,
        )));
        w.write_message(RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(
            pad,
            GamepadAxis::LeftStickX,
            0.75,
        )));
    });
    p.act(
        25,
        "I9: South and the stick are down in the game",
        |w, r| {
            let acts = game_actions(w);
            r.ok(
                action_of(&acts, "fire").is_some_and(|f| f.2)
                    && action_of(&acts, "move").is_some_and(|m| (m.1 - 0.75).abs() < 0.01),
                format!("South fires and the stick moves in the game's own input map ({acts:?})"),
            );
            let pad = w.resource::<PadEntity>().0;
            w.write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
                pad,
                GamepadButton::South,
                0.0,
            )));
            w.write_message(RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(
                pad,
                GamepadAxis::LeftStickX,
                0.0,
            )));
        },
    );
    p.act(25, "I9: and they let go", |w, r| {
        let acts = game_actions(w);
        r.ok(
            action_of(&acts, "fire").is_some_and(|f| !f.2)
                && action_of(&acts, "move").is_some_and(|m| m.1 == 0.0),
            format!("the release reached the game too ({acts:?})"),
        );
        // a stick held when capture ends does not drive the game on: ReleaseAll lets it go
        let pad = w.resource::<PadEntity>().0;
        w.write_message(RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(
            pad,
            GamepadAxis::LeftStickX,
            -0.9,
        )));
    });
    p.act(25, "I9: a held stick", |w, r| {
        let acts = game_actions(w);
        r.ok(
            action_of(&acts, "move").is_some_and(|m| m.1 < -0.8),
            format!("the held stick drives the game ({acts:?})"),
        );
    });
    // the cursor: the game's own window has it where the Studio said (scaled to physical px)
    p.act(2, "the cursor moves in the picture", |w, _| {
        studio(w).session().unwrap().play().embed().send_input(
            prism_slp::input::InputEvent::Move {
                x: 120.0,
                y: 80.0,
                dx: 4.0,
                dy: 2.0,
            },
        );
    });
    p.act(25, "the game's window has the cursor", |w, r| {
        let scale = game_window(w).map_or(1.0, |x| x.2);
        let cursor = game_cursor(w);
        r.ok(
            cursor.is_some_and(|(x, y)| {
                (x - 120.0 * scale).abs() < 1.0 && (y - 80.0 * scale).abs() < 1.0
            }),
            format!("the cursor reached the game's window ({cursor:?}, scale {scale})"),
        );
    });
    // a run of presses for the latency
    for i in 0..14 {
        p.act(7, &format!("press {i}"), move |w, _| {
            key(w, KeyCode::KeyD, i % 2 == 0);
        });
    }
    p.act(20, "input latency", |w, r| {
        let embed = studio(w).session().unwrap().play().embed();
        let mut samples = embed.input_samples();
        let n = samples.len();
        let (median, p95) = (
            percentile(&mut samples, 0.5),
            percentile(&mut samples, 0.95),
        );
        r.ok(
            n >= 8 && median < 250.0,
            format!(
                "input latency over {n} batches: median {median:.0} ms, p95 {p95:.0} ms (to the picture that shows it)"
            ),
        );
        key(w, KeyCode::KeyD, true);
    });
    // Esc releases, and lets go of what was held
    p.act(20, "Esc", |w, r| {
        let held = game_pressed(w);
        r.ok(
            held.as_ref().is_some_and(|k| k.iter().any(|k| k == "KeyD")),
            format!("a key is held in the game ({held:?})"),
        );
        key(w, KeyCode::Escape, true);
    });
    p.act(25, "Esc released the input and the held key", |w, r| {
        r.ok(!studio(w).view.game_capture, "Esc released the capture");
        let keys = game_pressed(w);
        r.ok(
            keys.as_ref().is_some_and(|k| k.is_empty()),
            format!("and the game holds no key any more ({keys:?})"),
        );
        let acts = game_actions(w);
        r.ok(
            action_of(&acts, "move").is_some_and(|m| m.1 == 0.0)
                && game_pads(w).is_some_and(|p| p.is_empty()),
            format!("nor a held stick, and the pad is unplugged ({acts:?})"),
        );
        key(w, KeyCode::Escape, false);
        w.write_message(StudioCommand::Game(GameCmd::SetPreset(
            GamePreset::P800x600,
        )));
    });
    // presets
    p.until("the picture is 800×600", 30, |w| {
        picture(w) == UVec2::new(800, 600)
    });
    p.act(30, "a preset", |w, r| {
        r.ok(any_text(w, "800\u{d7}600"), "the toolbar says 800×600");
        let win = game_window(w);
        r.ok(
            win.is_some_and(|(pw, ph, _)| (pw, ph) == (800, 600)),
            format!("the game's own window says 800×600 ({win:?}): its render has that size"),
        );
        w.write_message(StudioCommand::Game(GameCmd::SetPreset(
            GamePreset::P1280x720,
        )));
    });
    p.until("and 1280×720", 30, |w| picture(w) == UVec2::new(1280, 720));
    p.act(4, "back to Fit", |w, r| {
        let win = game_window(w);
        r.ok(
            win.is_some_and(|(pw, ph, _)| (pw, ph) == (1280, 720)),
            format!("1280×720 reached the game's window ({win:?})"),
        );
        w.write_message(StudioCommand::Game(GameCmd::SetPreset(GamePreset::Fit)));
    });
    p.until("the picture follows the view again", 30, |w| {
        let pic = picture(w);
        pic != UVec2::new(1280, 720) && pic.x > 0
    });
    p.act(30, "Fit again: the render has the view's shape", |w, r| {
        let pic = picture(w);
        let win = game_window(w);
        r.ok(
            win.is_some_and(|(pw, ph, _)| (pw, ph) == (pic.x, pic.y)),
            format!("Fit: the game's window is the picture's size ({win:?} against {pic})"),
        );
        let rect = w
            .query_filtered::<&ComputedNode, With<crate::game_view::GameStage>>()
            .iter(w)
            .next()
            .map(|n| n.size());
        if let Some(stage) = rect {
            let (a, b) = (stage.x / stage.y, pic.x as f32 / pic.y as f32);
            r.ok(
                (a - b).abs() / a < 0.05,
                format!("and its aspect is the view's ({b:.2} against {a:.2})"),
            );
        }
        r.ok(
            name_exists(w, "studio.game.picture"),
            "the picture is in the tab",
        );
        let pid = game_pid(w);
        w.write_message(StudioCommand::Stop);
        PID.store(pid.unwrap_or(0), std::sync::atomic::Ordering::SeqCst);
    });
    p.until("the game has ended", 30, |w| {
        !studio(w)
            .session()
            .is_some_and(|s| s.play().state().has_process())
    });
    p.act(20, "Stop", |w, r| {
        let pid = PID.load(std::sync::atomic::Ordering::SeqCst);
        r.ok(
            pid != 0 && !alive(pid),
            format!("Stop left no process behind (pid {pid})"),
        );
        r.ok(
            any_text(w, "Game stopped") && !name_exists(w, "studio.game.picture"),
            "Stop: the Game tab is the card, no picture",
        );
        r.ok(
            status(w) == EmbedStatus::Off && !w.resource::<GameView>().showing(),
            "the stream is off",
        );
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("back at the hub", 20, |w| !studio(w).is_open());
}
