//! `prism.playtest`: a game played from outside, one command at a time.
//!
//! `PRISM_PLAYTEST=<dir>` turns it on. Lines added to `<dir>/in` are carried out in order; each answers with one line in
//! `<dir>/out`: `ok <number> <seconds played> <command> | name=value ...`. Keys and mouse are written as the messages winit writes,
//! so the input map, the focus and every script see a player. The clock moves only while a command runs.
//!
//! The picture goes to an image of 1280 by 720 (`PRISM_PLAYTEST_SIZE=1440x810` for another size) and not to the window, so a run disturbs nobody who works on the same desktop.
use std::collections::{BTreeMap, VecDeque};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bevy::camera::RenderTarget;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{MouseButtonInput, MouseMotion, MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::input::{ButtonState, InputSystems};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::time::TimeUpdateStrategy;
use bevy::ui::{ComputedNode, ComputedStackIndex, RelativeCursorPosition, UiGlobalTransform, UiSystems};
use bevy::window::PrimaryWindow;
use bevy_gobo::{GoboRuntime, HostCtx};

/// Seconds a tapped key stays down.
const TAP: f32 = 0.1;

/// One line of `<dir>/in`.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// The keys and buttons are down for so long.
    Hold(Vec<Press>, f32),
    /// The mouse goes so far (pixels), spread over the seconds.
    Look(Vec2, f32),
    /// Keys down and the mouse moving at once.
    Steer(Vec<Press>, Vec2, f32),
    Wheel(f32),
    /// The pointer stands on this point of the picture (in its 1280 by 720 pixels), for menus; `true` presses the button there.
    Point(Vec2, bool),
    Wait(f32),
    /// A picture: `<dir>/<name>.png`.
    Shot(String),
    /// Runs until the game notes this (or so many seconds went by), with the keys down.
    Until(String, String, f32, Vec<Press>),
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Key(KeyCode),
    Button(MouseButton),
}

/// A key by the name the input map gives it (`W` and `KeyW`, `Space`, `ShiftLeft`, `MouseLeft`).
pub fn press(name: &str) -> Option<Press> {
    use KeyCode::*;
    const LETTERS: [KeyCode; 26] = [KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ];
    const DIGITS: [KeyCode; 10] = [Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9];
    let short = name.strip_prefix("Key").or_else(|| name.strip_prefix("Digit")).unwrap_or(name);
    if let [c] = short.as_bytes() {
        let c = c.to_ascii_uppercase();
        if c.is_ascii_uppercase() {
            return Some(Press::Key(LETTERS[(c - b'A') as usize]));
        }
        if c.is_ascii_digit() {
            return Some(Press::Key(DIGITS[(c - b'0') as usize]));
        }
    }
    Some(match name {
        "Space" => Press::Key(Space),
        "Tab" => Press::Key(Tab),
        "Escape" | "Esc" => Press::Key(Escape),
        "Enter" => Press::Key(Enter),
        "Backspace" => Press::Key(Backspace),
        "ShiftLeft" | "Shift" => Press::Key(ShiftLeft),
        "ControlLeft" | "Ctrl" => Press::Key(ControlLeft),
        "AltLeft" | "Alt" => Press::Key(AltLeft),
        "ArrowUp" => Press::Key(ArrowUp),
        "ArrowDown" => Press::Key(ArrowDown),
        "ArrowLeft" => Press::Key(ArrowLeft),
        "ArrowRight" => Press::Key(ArrowRight),
        "MouseLeft" | "LMB" => Press::Button(MouseButton::Left),
        "MouseRight" | "RMB" => Press::Button(MouseButton::Right),
        "MouseMiddle" | "MMB" => Press::Button(MouseButton::Middle),
        _ => return None,
    })
}

fn presses(names: &str) -> Result<Vec<Press>, String> {
    names.split('+').map(|n| press(n).ok_or_else(|| format!("no key `{n}`"))).collect()
}

/// Reads one line.
pub fn parse(line: &str) -> Result<Command, String> {
    let w: Vec<&str> = line.split_whitespace().collect();
    let num = |i: usize, default: Option<f32>| match w.get(i) {
        Some(t) => t.parse::<f32>().ok().filter(|n| n.is_finite()).ok_or_else(|| format!("`{t}` is not a number")),
        None => default.ok_or_else(|| "a number is missing".to_string()),
    };
    let text = |i: usize| w.get(i).copied().ok_or_else(|| "a word is missing".to_string());
    Ok(match *w.first().ok_or("an empty line")? {
        "hold" => Command::Hold(presses(text(1)?)?, num(2, None)?.max(0.0)),
        "tap" => Command::Hold(presses(text(1)?)?, TAP),
        "look" => Command::Look(Vec2::new(num(1, None)?, num(2, None)?), num(3, Some(0.3))?.max(0.0)),
        "steer" => Command::Steer(presses(text(1)?)?, Vec2::new(num(2, None)?, num(3, None)?), num(4, None)?.max(0.0)),
        "wheel" => Command::Wheel(num(1, None)?),
        "point" => Command::Point(Vec2::new(num(1, None)?, num(2, None)?), false),
        "click" => Command::Point(Vec2::new(num(1, None)?, num(2, None)?), true),
        "wait" => Command::Wait(num(1, None)?.max(0.0)),
        "shot" => {
            let name = text(1)?;
            if name.contains(['/', '\\']) || name.starts_with('.') {
                return Err("a name, not a path".into());
            }
            Command::Shot(name.into())
        }
        "until" => Command::Until(text(1)?.into(), text(2)?.into(), num(3, Some(60.0))?, w.get(4).map_or(Ok(vec![]), |k| presses(k))?),
        "quit" => Command::Quit,
        other => return Err(format!("no command `{other}`")),
    })
}

/// The run: the commands that wait, the one that is carried out, and what the game says about itself.
#[derive(Resource, Default)]
pub struct Playtest {
    dir: PathBuf,
    read: u64,
    half: String,
    queue: VecDeque<String>,
    now: Option<(String, Command)>,
    spent: f32,
    step: f32,
    done: usize,
    played: f32,
    image: Option<Handle<Image>>,
    pending: Arc<AtomicUsize>,
    asked: bool,
    notes: BTreeMap<String, String>,
    /// Where the pointer is, and whether its button is down.
    pointer: Option<Vec2>,
    down: bool,
}

impl Playtest {
    fn answer(&mut self, text: &str) {
        self.done += 1;
        let notes: Vec<String> = self.notes.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let line = format!("{text} | {}\n", notes.join(" "));
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.dir.join("out")) {
            let _ = f.write_all(line.as_bytes());
        }
    }
    /// New whole lines of `<dir>/in`.
    fn read_in(&mut self) {
        let Ok(mut f) = std::fs::File::open(self.dir.join("in")) else { return };
        let mut text = String::new();
        if f.seek(SeekFrom::Start(self.read)).is_err() || f.read_to_string(&mut text).is_err() {
            return;
        }
        self.read += text.len() as u64;
        self.half.push_str(&text);
        while let Some(i) = self.half.find('\n') {
            let line: String = self.half.drain(..=i).collect();
            let line = line.trim();
            if !line.is_empty() && !line.starts_with('#') {
                self.queue.push_back(line.to_string());
            }
        }
    }
}

/// What a command does with the input. Written in `PreUpdate`, before Bevy reads the messages.
#[derive(bevy::ecs::system::SystemParam)]
struct Hands<'w> {
    keys: MessageWriter<'w, KeyboardInput>,
    buttons: MessageWriter<'w, MouseButtonInput>,
    motion: MessageWriter<'w, MouseMotion>,
    wheel: MessageWriter<'w, MouseWheel>,
}
impl Hands<'_> {
    fn press(&mut self, all: &[Press], state: ButtonState, window: Entity) {
        for p in all {
            match *p {
                Press::Key(key_code) => {
                    self.keys.write(KeyboardInput { key_code, logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified), state, text: None, repeat: false, window });
                }
                Press::Button(button) => {
                    self.buttons.write(MouseButtonInput { button, state, window });
                }
            }
        }
    }
}

fn play(mut test: ResMut<Playtest>, mut hands: Hands, window: Query<Entity, With<PrimaryWindow>>, mut commands: Commands, mut exit: MessageWriter<AppExit>) {
    let Ok(window) = window.single() else { return };
    let dt = test.step;
    test.played += dt;
    if test.now.is_none() {
        test.read_in();
        let Some(line) = test.queue.pop_front() else {
            std::thread::sleep(Duration::from_millis(8));
            return;
        };
        match parse(&line) {
            Err(e) => {
                let text = format!("error {line}: {e}");
                test.answer(&text);
                return;
            }
            Ok(command) => {
                test.spent = 0.0;
                test.asked = false;
                match &command {
                    Command::Hold(p, _) | Command::Steer(p, ..) | Command::Until(_, _, _, p) => hands.press(p, ButtonState::Pressed, window),
                    Command::Wheel(y) => {
                        hands.wheel.write(MouseWheel { unit: MouseScrollUnit::Line, x: 0.0, y: *y, window, phase: TouchPhase::Moved });
                    }
                    _ => {}
                }
                test.now = Some((line, command));
            }
        }
    } else {
        test.spent += dt;
    }
    let (line, command) = test.now.clone().expect("the command that runs");
    let spent = test.spent;
    let mut waits = false;
    let over = match &command {
        Command::Hold(_, t) | Command::Wait(t) => spent >= *t,
        Command::Wheel(_) => spent > 0.0,
        Command::Point(at, press) => {
            // there for a moment first, so that what is under it lights up
            test.pointer = Some(*at);
            test.down = *press && (0.1..0.2).contains(&spent);
            spent >= 0.3
        }
        Command::Look(by, t) | Command::Steer(_, by, t) => {
            let over = spent >= *t;
            // the first frame has no step behind it, so the whole way is cut in the frames that follow
            if !over {
                hands.motion.write(MouseMotion { delta: *by * (STEP / t.max(STEP)).min(1.0) });
            } else if *t <= 0.0 {
                hands.motion.write(MouseMotion { delta: *by });
            }
            over
        }
        Command::Until(name, value, limit, _) => spent >= *limit || (spent > 0.0 && test.notes.get(name).is_some_and(|v| v == value)),
        Command::Shot(name) => {
            waits = true;
            if !test.asked {
                test.asked = true;
                let (path, pending) = (test.dir.join(format!("{name}.png")), test.pending.clone());
                pending.store(1, Ordering::SeqCst);
                let shot = test.image.clone().map_or_else(Screenshot::primary_window, Screenshot::image);
                commands.spawn(shot).observe(move |got: On<ScreenshotCaptured>| {
                    match got.image.clone().try_into_dynamic() {
                        Ok(p) => {
                            if let Err(e) = p.to_rgb8().save(&path) {
                                error!("playtest: {}: {e}", path.display());
                            }
                        }
                        Err(e) => error!("playtest: {e}"),
                    }
                    pending.store(0, Ordering::SeqCst);
                });
                false
            } else {
                test.pending.load(Ordering::SeqCst) == 0
            }
        }
        Command::Quit => true,
    };
    test.step = if waits || over { 0.0 } else { STEP };
    if over {
        if let Command::Hold(p, _) | Command::Steer(p, ..) | Command::Until(_, _, _, p) = &command {
            hands.press(p, ButtonState::Released, window);
        }
        let text = format!("ok {} {:.1}s {line}", test.done + 1, test.played);
        test.answer(&text);
        test.now = None;
        if command == Command::Quit {
            exit.write(AppExit::Success);
        }
    }
}

/// The step of the clock while a command runs.
const STEP: f32 = 1.0 / 30.0;

/// The next frame moves the clock only for a command. (The first frames load the game at the same pace.)
fn clock(test: Res<Playtest>, mut strategy: ResMut<TimeUpdateStrategy>) {
    *strategy = TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(test.step));
}

/// What a pointer in the window would do to the interface: Bevy reads it only for cameras that draw to a window.
#[allow(deprecated)]
fn pointer(test: Res<Playtest>, mut was: Local<bool>, mut nodes: Query<(Entity, &ComputedNode, &ComputedStackIndex, &UiGlobalTransform, &InheritedVisibility, &mut Interaction, Option<&mut RelativeCursorPosition>)>) {
    let Some(at) = test.pointer else { return };
    let inside = |n: &ComputedNode, t: &UiGlobalTransform| n.contains_point(*t, at);
    let top = nodes.iter().filter(|(_, n, _, t, seen, ..)| seen.get() && inside(n, t)).max_by_key(|(_, _, z, ..)| z.0).map(|(e, ..)| e);
    let clicks = test.down && !*was;
    *was = test.down;
    for (e, n, _, t, _, mut i, cursor) in &mut nodes {
        let want = if Some(e) != top {
            Interaction::None
        } else if clicks || (test.down && *i == Interaction::Pressed) {
            Interaction::Pressed
        } else {
            Interaction::Hovered
        };
        if *i != want {
            *i = want;
        }
        if let Some(mut c) = cursor {
            *c = RelativeCursorPosition { cursor_over: Some(e) == top, normalized: n.normalize_point(*t, at) };
        }
    }
}

fn stage(mut test: ResMut<Playtest>, mut images: ResMut<Assets<Image>>) {
    let size = std::env::var("PRISM_PLAYTEST_SIZE").ok().and_then(|t| size(&t)).unwrap_or((1280, 720));
    test.image = Some(images.add(Image::new_target_texture(size.0, size.1, TextureFormat::Rgba8UnormSrgb, None)));
}
/// `1440x810`.
fn size(text: &str) -> Option<(u32, u32)> {
    let (w, h) = text.split_once('x')?;
    Some((w.trim().parse().ok().filter(|n| (16..=8192).contains(n))?, h.trim().parse().ok().filter(|n| (16..=8192).contains(n))?))
}
#[allow(clippy::type_complexity)]
fn camera(mut commands: Commands, test: Res<Playtest>, cameras: Query<Entity, Or<(Added<Camera3d>, Added<Camera2d>)>>) {
    let Some(image) = test.image.clone() else { return };
    for e in &cameras {
        commands.entity(e).insert((RenderTarget::Image(image.clone().into()), IsDefaultUiCamera));
    }
}

/// A place that is no number (a division by nothing in a spring, a direction of no length): a mesh is gone, and a light there blackens
/// the whole picture. The first names are noted once, as `broken=Lantern@12.3s`.
fn broken(mut test: ResMut<Playtest>, places: Query<(Entity, Option<&Name>, &GlobalTransform), Changed<GlobalTransform>>) {
    if test.notes.contains_key("broken") {
        return;
    }
    let names: Vec<String> =
        places.iter().filter(|(_, _, t)| !t.affine().is_finite()).take(6).map(|(e, n, _)| n.map_or_else(|| e.to_string(), |n| n.replace(char::is_whitespace, "_"))).collect();
    if !names.is_empty() {
        let text = format!("{}@{:.1}s", names.join(","), test.played);
        warn!("prism.playtest: a place is not a number: {text}");
        test.notes.insert("broken".into(), text);
    }
}

/// Whether this process is played from outside.
pub fn is_on() -> bool {
    std::env::var_os("PRISM_PLAYTEST").is_some_and(|d| !d.is_empty())
}

/// The `playtest` module: what scripts can call. In a normal run it does nothing.
pub struct Api;
#[gobo::module(name = "playtest", ctx = HostCtx)]
impl Api {
    /// Whether this run is played from outside.
    pub fn on(ctx: &mut HostCtx) -> bool {
        ctx.world().contains_resource::<Playtest>()
    }
    /// What the game says about itself: every answer has it (`name=text`), and `until name text` waits for it.
    pub fn note(ctx: &mut HostCtx, name: String, text: String) {
        if let Some(mut t) = ctx.world().get_resource_mut::<Playtest>() {
            t.notes.insert(name, text.replace(char::is_whitespace, "_"));
        }
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;
impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.playtest: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        if let Some(dir) = std::env::var_os("PRISM_PLAYTEST").filter(|d| !d.is_empty()) {
            start(app, dir.into());
            app.add_systems(Startup, stage).add_systems(PreUpdate, (camera, pointer.after(UiSystems::Focus)));
        }
    }
}
fn start(app: &mut App, dir: PathBuf) {
    if let Err(e) = std::fs::create_dir_all(&dir) {
        error!("prism.playtest: {}: {e}", dir.display());
        return;
    }
    info!("prism.playtest: played from {}", dir.display());
    app.insert_resource(Playtest { dir, ..default() }).init_resource::<TimeUpdateStrategy>();
    app.add_systems(PreUpdate, play.before(InputSystems)).add_systems(Last, (broken, clock));
}

/// The text of `scripts/host.goboi`: the interface of `playtest` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.playtest (made by `cargo test` in crate/): the playtest module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::InputPlugin;
    use bevy::input::mouse::AccumulatedMouseMotion;

    #[test]
    fn lines_are_read() {
        assert_eq!(parse("hold W+Shift 2"), Ok(Command::Hold(vec![Press::Key(KeyCode::KeyW), Press::Key(KeyCode::ShiftLeft)], 2.0)));
        assert_eq!(parse("tap 1"), Ok(Command::Hold(vec![Press::Key(KeyCode::Digit1)], TAP)));
        assert_eq!(parse("look 10 -4"), Ok(Command::Look(Vec2::new(10.0, -4.0), 0.3)));
        assert_eq!(parse("until stage Roped 20 W"), Ok(Command::Until("stage".into(), "Roped".into(), 20.0, vec![Press::Key(KeyCode::KeyW)])));
        assert_eq!(parse("click 640 360"), Ok(Command::Point(Vec2::new(640.0, 360.0), true)));
        assert!(parse("hold Hyper 2").is_err() && parse("shot ../x").is_err() && parse("wait soon").is_err() && parse("jump").is_err());
    }

    #[test]
    fn a_size_is_read() {
        assert_eq!(size("1440x810"), Some((1440, 810)));
        assert_eq!((size("1440"), size("0x10"), size("ax9")), (None, None, None));
    }

    #[test]
    fn keys_go_down_and_up_and_the_clock_stands_between() {
        let dir = std::env::temp_dir().join(format!("prism_playtest_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("out"), "");
        std::fs::write(dir.join("in"), "hold W 1\nlook 90 0 0.5\n").unwrap();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, InputPlugin));
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        start(&mut app, dir.clone());
        let (mut held, mut moved) = (0.0, 0.0);
        for _ in 0..90 {
            app.update();
            let w = app.world();
            if w.resource::<ButtonInput<KeyCode>>().pressed(KeyCode::KeyW) {
                held += w.resource::<Time>().delta_secs();
            }
            moved += w.resource::<AccumulatedMouseMotion>().delta.x;
        }
        assert!((held - 1.0).abs() < 0.07, "{held}");
        assert!((moved - 90.0).abs() < 7.0, "{moved}");
        let (before, out) = (app.world().resource::<Time>().elapsed_secs(), std::fs::read_to_string(dir.join("out")).unwrap());
        app.update();
        assert_eq!(app.world().resource::<Time>().elapsed_secs(), before);
        assert_eq!(out.lines().count(), 2, "{out}");
        let _ = std::fs::remove_file(dir.join("in"));
        let _ = std::fs::remove_file(dir.join("out"));
    }
}
