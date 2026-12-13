//! The scripted check of the **embedded Game view** (S13): the real Studio window plays the real
//! Volley (built with its `studio` feature, `target/debug/volley` of the sibling checkout, or
//! `PRISM_STUDIO_VOLLEY_EXE`) and shows it in the pinned Game tab.
//!
//! What it shows: the game's own window is **hidden** (the game says so) and its picture is in the
//! Game tab, stream measured (frame rate, delay, how many pictures the Studio missed); a click
//! **captures** input and the keys the Studio gets reach **the game's own `ButtonInput`** (asked
//! over BRP), and **Esc releases** them, a key held at that moment included; the **resolution
//! presets** resize the game's window and the picture; **Pop out** gives the game its window back
//! and **Bring back** hides it again; **Stop** leaves the card. The input latency (a batch sent to
//! the first picture drawn after the game applied it) is measured over a run of key presses.
//!
//! Skipped (one note) without a Volley binary. `PRISM_STUDIO_CHECK_ONLY=embed` runs it alone. It
//! cannot tell a black picture from a drawn one: a window capture is black while the Mac's screen
//! is locked.

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::window::PrimaryWindow;
use prism_studio_core::embed::EmbedStatus;
use serde_json::json;

use super::volley::{copy_dir, find};
use super::*;
use crate::game_view::{GameCmd, GamePreset, GameView};

fn exe() -> Option<PathBuf> {
    let p = std::env::var_os("PRISM_STUDIO_VOLLEY_EXE")
        .map(PathBuf::from)
        .or_else(|| find().map(|d| d.join("target/debug/volley")))?;
    p.is_file().then_some(p)
}

fn status(w: &World) -> EmbedStatus {
    studio(w)
        .session()
        .map_or(EmbedStatus::Off, |s| s.play().embed().status())
}

fn hidden(w: &World) -> Option<bool> {
    studio(w)
        .session()
        .and_then(|s| s.play().embed().window_hidden())
}

fn picture(w: &World) -> UVec2 {
    w.resource::<GameView>().picture
}

fn any_text(w: &mut World, needle: &str) -> bool {
    let mut q = w.query::<&Text>();
    q.iter(w).any(|t| t.0.contains(needle))
}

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
            let _ = fs::copy(src.join("Prism.toml"), dir.join("Prism.toml"));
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
    p.act(20, "the picture is in the Game tab", |w, r| {
        r.ok(
            hidden(w) == Some(true),
            "the game says its own window is hidden",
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
        r.ok(hidden(w) == Some(true), "the game's window is still hidden");
        w.write_message(StudioCommand::Game(GameCmd::SetPreset(
            GamePreset::P1280x720,
        )));
    });
    p.until("and 1280×720", 30, |w| picture(w) == UVec2::new(1280, 720));
    p.act(4, "back to Fit", |w, r| {
        r.ok(true, "the presets resize the game's window and the picture");
        w.write_message(StudioCommand::Game(GameCmd::SetPreset(GamePreset::Fit)));
    });
    p.until("the picture follows the view again", 30, |w| {
        let pic = picture(w);
        pic != UVec2::new(1280, 720) && pic.x > 0
    });
    // pop out
    p.act(4, "Pop out", |w, _| {
        w.write_message(StudioCommand::Game(GameCmd::PopOut(true)));
    });
    p.until("the game has its window back", 30, |w| {
        hidden(w) == Some(false) && status(w) == EmbedStatus::Off
    });
    p.act(20, "the card says so", |w, r| {
        r.ok(
            any_text(w, "Running in its own window") && any_text(w, "Bring back"),
            "the Game tab is the card, with Bring back",
        );
        w.write_message(StudioCommand::Game(GameCmd::PopOut(false)));
    });
    p.until("embedded again", 60, |w| {
        hidden(w) == Some(true) && status(w) == EmbedStatus::Streaming
    });
    p.act(40, "Bring back", |w, r| {
        r.ok(
            name_exists(w, "studio.game.picture"),
            "the picture is back in the tab and the window is hidden again",
        );
        w.write_message(StudioCommand::Stop);
    });
    p.until("the game has ended", 30, |w| {
        !studio(w)
            .session()
            .is_some_and(|s| s.play().state().has_process())
    });
    p.act(20, "Stop", |w, r| {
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
