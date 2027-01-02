//! `prism.touch`: play with fingers. Sticks and buttons on the screen drive the **actions** of the
//! game's input map ([`GoboInput::inject`]), so the scripts that read `input::vec2(Action::Move)`
//! do not know whether a key, a pad or a finger moves. The Gobo host module `touch`:
//!
//! * `stick(action, side)`: a stick on the `"left"` or `"right"` half of the screen; it appears
//!   where the finger comes down;
//! * `button(action, label, x, y)`: a round button, `x` and `y` from the edges (negative: from the
//!   right, from the bottom);
//! * `clear()`: no controls (a menu, a film);
//! * `is_used()`: the player's last input was a finger;
//! * `safe_left()`, `safe_right()`, `safe_top()`, `safe_bottom()`: how much of each edge a camera hole
//!   or a round corner takes;
//! * `keep_clear(node)`: a widget of the interface whose content stays out of that by itself;
//! * `set_mouse(on)`: a finger that is on no control works as the mouse (on from the start).
//!
//! The controls are hidden until the first touch, so one build is right for a computer too. A
//! finger that comes down on a button of the interface belongs to the interface.
use std::collections::HashMap;

use bevy::input::ButtonInput;
use bevy::input::mouse::MouseButton;
use bevy::input::touch::{TouchInput, TouchPhase};
use bevy::prelude::*;
#[allow(deprecated)] // what the UI documents' buttons carry until Bevy drops it
use bevy::ui::DeprecatedInteraction;
use bevy::ui::{ComputedNode, FocusPolicy, UiGlobalTransform};
use bevy::window::{AppLifecycle, PrimaryWindow};
use bevy_gobo::{GoboInput, GoboRuntime, HostCtx, InputActionSet};

/// How far a stick goes, in logical pixels.
const REACH: f32 = 62.0;
/// A stick moved less than this part of [`REACH`] is still at rest.
const REST: f32 = 0.14;
/// The width of a button.
const BUTTON: f32 = 84.0;
/// A finger takes a button this much outside of its edge.
const SLACK: f32 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Stick(Side),
    /// The label, and the place from the edges (negative: from the right or the bottom).
    Button(String, Vec2),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    pub action: String,
    pub kind: Kind,
}

/// What a finger on the screen does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Job {
    /// Drives a control: its index, and where the finger came down.
    Control(usize, Vec2),
    Mouse,
    /// The interface has it.
    None,
}

#[derive(Clone, Copy, Debug)]
struct Finger {
    job: Job,
    at: Vec2,
    /// It left the screen: the control is let go after the scripts have seen it pressed.
    gone: bool,
}

/// The controls on the screen and the fingers on them.
#[derive(Resource, Debug)]
pub struct Touch {
    pub controls: Vec<Control>,
    pub mouse: bool,
    /// The last input was a finger.
    pub used: bool,
    /// Left, top, right, bottom, in logical pixels.
    pub safe: Vec4,
    fingers: HashMap<u64, Finger>,
    /// Actions that are driven now and have to be given back.
    driven: Vec<String>,
    mouse_down: bool,
}

impl Default for Touch {
    fn default() -> Self {
        Self {
            controls: Vec::new(),
            mouse: true,
            used: false,
            safe: Vec4::ZERO,
            fingers: HashMap::new(),
            driven: Vec::new(),
            mouse_down: false,
        }
    }
}

impl Touch {
    /// Adds a control, or puts the one of the same action and sort at its new place.
    pub fn set(&mut self, c: Control) {
        let same = |k: &Kind| std::mem::discriminant(k) == std::mem::discriminant(&c.kind);
        match self.controls.iter_mut().find(|o| o.action == c.action && same(&o.kind)) {
            Some(old) => *old = c,
            None => self.controls.push(c),
        }
    }

    pub fn clear(&mut self) {
        self.controls.clear();
        for f in self.fingers.values_mut() {
            if matches!(f.job, Job::Control(..)) {
                f.job = Job::None;
            }
        }
    }

    /// The middle of a button in a window of this size.
    fn place(&self, at: Vec2, window: Vec2) -> Vec2 {
        let edge = |v: f32, size: f32, before: f32, after: f32| if v < 0.0 { size + v - after } else { v + before };
        Vec2::new(edge(at.x, window.x, self.safe.x, self.safe.z), edge(at.y, window.y, self.safe.y, self.safe.w))
    }

    fn job(&self, at: Vec2, window: Vec2) -> Job {
        let held = |i: usize| self.fingers.values().any(|f| !f.gone && matches!(f.job, Job::Control(j, _) if j == i));
        let button = self.controls.iter().position(|c| match &c.kind {
            Kind::Button(_, p) => self.place(*p, window).distance(at) <= BUTTON * 0.5 + SLACK,
            _ => false,
        });
        let side = if at.x < window.x * 0.5 { Side::Left } else { Side::Right };
        let stick = || self.controls.iter().enumerate().position(|(i, c)| c.kind == Kind::Stick(side) && !held(i));
        match button.or_else(stick) {
            Some(i) => Job::Control(i, at),
            None if self.mouse && !self.fingers.values().any(|f| !f.gone && f.job == Job::Mouse) => Job::Mouse,
            None => Job::None,
        }
    }
}

/// Where a stick is: `-1..1` with up positive, as keys and pads say it.
fn stick(from: Vec2, to: Vec2) -> Vec2 {
    let v = (to - from) * Vec2::new(1.0, -1.0) / REACH;
    if v.length() < REST { Vec2::ZERO } else { v.clamp_length_max(1.0) }
}

/// Is there something to press in the interface at this physical position?
#[allow(deprecated)]
fn on_interface(at: Vec2, nodes: &Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<DeprecatedInteraction>>) -> bool {
    nodes.iter().any(|(n, t, v)| v.get() && n.contains_point(*t, at))
}

#[allow(clippy::too_many_arguments, deprecated)]
fn fingers(
    mut touch: ResMut<Touch>,
    mut events: MessageReader<TouchInput>,
    mut life: MessageReader<AppLifecycle>,
    windows: Query<&Window, With<PrimaryWindow>>,
    nodes: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<DeprecatedInteraction>>,
    input: Option<ResMut<GoboInput>>,
    mouse: Option<ResMut<ButtonInput<MouseButton>>>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
) {
    let Ok(window) = windows.single() else { return };
    let size = window.size();
    touch.fingers.retain(|_, f| !f.gone);
    if keys.is_some_and(|k| k.get_just_pressed().next().is_some()) {
        touch.used = false;
    }
    for e in events.read() {
        match e.phase {
            TouchPhase::Started => {
                touch.used = true;
                let job = if on_interface(e.position * window.scale_factor(), &nodes) { Job::None } else { touch.job(e.position, size) };
                touch.fingers.insert(e.id, Finger { job, at: e.position, gone: false });
            }
            TouchPhase::Moved => {
                if let Some(f) = touch.fingers.get_mut(&e.id) {
                    f.at = e.position;
                }
            }
            // a tap can begin and end between two frames: it is still seen for one
            TouchPhase::Ended | TouchPhase::Canceled => {
                if let Some(f) = touch.fingers.get_mut(&e.id) {
                    f.at = e.position;
                    f.gone = true;
                }
            }
        }
    }
    // no finger is on the screen of an app that is not there, and nobody says it left
    if life.read().any(|l| matches!(l, AppLifecycle::WillSuspend | AppLifecycle::Suspended)) {
        touch.fingers.clear();
    }

    let mut now: Vec<(String, Vec2)> = Vec::new();
    for f in touch.fingers.values() {
        if let Job::Control(i, from) = f.job
            && let Some(c) = touch.controls.get(i)
        {
            let value = match c.kind {
                Kind::Stick(_) => stick(from, f.at),
                Kind::Button(..) => Vec2::X,
            };
            now.push((c.action.clone(), value));
        }
    }
    if let Some(mut input) = input {
        for a in std::mem::take(&mut touch.driven) {
            if !now.iter().any(|(b, _)| *b == a) {
                input.release(&a);
            }
        }
        for (a, v) in now {
            input.inject(&a, v);
            touch.driven.push(a);
        }
    }
    let down = touch.fingers.values().any(|f| f.job == Job::Mouse);
    if let Some(mut mouse) = mouse
        && down != touch.mouse_down
    {
        if down { mouse.press(MouseButton::Left) } else { mouse.release(MouseButton::Left) }
        touch.mouse_down = down;
    }
}

/// The finger's place as the mouse's, after the input map has read the (absent) cursor.
fn pointer(touch: Res<Touch>, input: Option<ResMut<GoboInput>>) {
    if let Some(mut input) = input
        && let Some(f) = touch.fingers.values().find(|f| f.job == Job::Mouse)
    {
        input.mouse_position = f.at;
    }
}

// ---- what is drawn --------------------------------------------------------------------------------

/// A node of the controls: of which control, and which part.
#[derive(Component, Clone, Copy, PartialEq)]
struct Part(usize, Piece);

#[derive(Clone, Copy, PartialEq)]
enum Piece {
    Ring,
    Knob,
    Button,
}

fn circle(width: f32, back: f32, line: f32) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            width: px(width),
            height: px(width),
            border: px(2.0).all(),
            border_radius: BorderRadius::MAX,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, back)),
        BorderColor::all(Color::srgba(1.0, 1.0, 1.0, line)),
        FocusPolicy::Pass,
        Pickable::IGNORE,
        GlobalZIndex(900),
        Visibility::Hidden,
    )
}

/// The nodes of the controls there are.
fn build(mut commands: Commands, touch: Res<Touch>, mut shown: Local<Vec<Control>>, parts: Query<Entity, With<Part>>) {
    if *shown == touch.controls {
        return;
    }
    *shown = touch.controls.clone();
    for e in &parts {
        commands.entity(e).despawn();
    }
    for (i, c) in touch.controls.iter().enumerate() {
        match &c.kind {
            Kind::Stick(_) => {
                commands.spawn((Part(i, Piece::Ring), circle(REACH * 2.0, 0.07, 0.3)));
                commands.spawn((Part(i, Piece::Knob), circle(REACH, 0.28, 0.5)));
            }
            Kind::Button(label, _) => {
                commands.spawn((Part(i, Piece::Button), circle(BUTTON, 0.14, 0.45))).with_child((
                    Text::new(label.clone()),
                    TextFont { font_size: FontSize::Px(18.0), ..default() },
                    TextColor(Color::srgba(1.0, 1.0, 1.0, 0.85)),
                    FocusPolicy::Pass,
                    Pickable::IGNORE,
                ));
            }
        }
    }
}

fn draw(
    touch: Res<Touch>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut parts: Query<(&Part, &mut Node, &mut Visibility, &mut BackgroundColor)>,
) {
    let Ok(window) = windows.single() else { return };
    for (part, mut node, mut visible, mut back) in &mut parts {
        let Some(c) = touch.controls.get(part.0) else { continue };
        let finger = touch.fingers.values().find(|f| !f.gone && matches!(f.job, Job::Control(i, _) if i == part.0));
        let from = finger.map(|f| match f.job {
            Job::Control(_, from) => (from, f.at),
            _ => (f.at, f.at),
        });
        let (middle, width) = match (&c.kind, part.1) {
            (Kind::Button(_, p), _) => {
                back.set_if_neq(BackgroundColor(Color::srgba(1.0, 1.0, 1.0, if finger.is_some() { 0.4 } else { 0.14 })));
                (Some(touch.place(*p, window.size())), BUTTON)
            }
            (_, Piece::Knob) => (from.map(|(a, b)| a + (b - a).clamp_length_max(REACH)), REACH),
            _ => (from.map(|(a, _)| a), REACH * 2.0),
        };
        let see = if touch.used && middle.is_some() { Visibility::Visible } else { Visibility::Hidden };
        visible.set_if_neq(see);
        if let Some(m) = middle {
            let (left, top) = (px(m.x - width * 0.5), px(m.y - width * 0.5));
            if node.left != left || node.top != top {
                node.left = left;
                node.top = top;
            }
        }
    }
}

// ---- the safe part of the screen ------------------------------------------------------------------

/// What the camera hole takes of each edge, in physical pixels (left, top, right, bottom).
#[cfg(target_os = "android")]
fn cutout() -> Option<Vec4> {
    use jni::objects::JObject;
    use jni::{JavaVM, JNIEnv};
    fn ask(env: &mut JNIEnv, activity: &JObject) -> jni::errors::Result<Option<Vec4>> {
        let window = env.call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?.l()?;
        let view = env.call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?.l()?;
        let insets = env.call_method(&view, "getRootWindowInsets", "()Landroid/view/WindowInsets;", &[])?.l()?;
        if insets.is_null() {
            return Ok(None);
        }
        let hole = env.call_method(&insets, "getDisplayCutout", "()Landroid/view/DisplayCutout;", &[])?.l()?;
        if hole.is_null() {
            return Ok(Some(Vec4::ZERO));
        }
        let mut edge = |name: &str| -> jni::errors::Result<f32> { Ok(env.call_method(&hole, name, "()I", &[])?.i()? as f32) };
        Ok(Some(Vec4::new(edge("getSafeInsetLeft")?, edge("getSafeInsetTop")?, edge("getSafeInsetRight")?, edge("getSafeInsetBottom")?)))
    }
    let app = bevy::android::ANDROID_APP.get()?;
    // SAFETY: both pointers are the running app's, valid as long as it runs; the activity is only borrowed
    let (vm, activity) = unsafe { (JavaVM::from_raw(app.vm_as_ptr().cast()).ok()?, JObject::from_raw(app.activity_as_ptr().cast())) };
    let mut env = vm.attach_current_thread().ok()?;
    let found = ask(&mut env, &activity);
    if found.is_err() {
        let _ = env.exception_clear();
    }
    found.ok().flatten()
}
#[cfg(not(target_os = "android"))]
fn cutout() -> Option<Vec4> {
    Some(Vec4::ZERO)
}

/// Asks again when the window changes (a phone turned around) and until there is an answer.
fn safe_area(mut touch: ResMut<Touch>, windows: Query<&Window, With<PrimaryWindow>>, time: Res<Time<Real>>, mut asked: Local<(UVec2, f64)>) {
    let Ok(window) = windows.single() else { return };
    let now = time.elapsed_secs_f64();
    if asked.0 == window.physical_size() && now < asked.1 {
        return;
    }
    *asked = (window.physical_size(), now + 2.0);
    if let Some(edges) = cutout() {
        let edges = edges / window.scale_factor();
        if touch.safe != edges {
            touch.safe = edges;
        }
    }
}

/// An interface node whose padding grows by the safe area; it keeps the padding of its document.
#[derive(Component, Clone, Copy)]
struct Clear(UiRect);

fn keep_clear(touch: Res<Touch>, mut nodes: Query<(&mut Node, Ref<Clear>)>) {
    let add = |own: Val, safe: f32| match own {
        _ if safe <= 0.0 => own,
        Val::Px(v) => px(v + safe),
        _ => px(safe),
    };
    for (mut node, own) in &mut nodes {
        if !touch.is_changed() && !own.is_changed() {
            continue;
        }
        let UiRect { left, right, top, bottom } = own.0;
        let s = touch.safe;
        let padding = UiRect { left: add(left, s.x), top: add(top, s.y), right: add(right, s.z), bottom: add(bottom, s.w) };
        if node.padding != padding {
            node.padding = padding;
        }
    }
}

// ---- the Gobo module ------------------------------------------------------------------------------

pub struct Api;

fn known(ctx: &mut HostCtx, action: &str) -> Result<(), String> {
    match ctx.world().get_resource::<GoboInput>() {
        Some(i) if i.index(action).is_none() => Err(format!("touch: the input map has no action `{action}`")),
        _ => Ok(()),
    }
}

#[gobo::module(name = "touch", ctx = HostCtx)]
impl Api {
    /// A stick for an action with two directions, on the `"left"` or the `"right"` half of the screen: it appears under the finger.
    pub fn stick(ctx: &mut HostCtx, action: String, side: String) -> Result<(), String> {
        known(ctx, &action)?;
        let side = match side.as_str() {
            "left" => Side::Left,
            "right" => Side::Right,
            _ => return Err(format!("touch::stick: the side is \"left\" or \"right\", not \"{side}\"")),
        };
        ctx.world().resource_mut::<Touch>().set(Control { action, kind: Kind::Stick(side) });
        Ok(())
    }
    /// A round button that presses an action. `x` and `y` are its middle, from the left and the top; negative: from the right and the bottom.
    pub fn button(ctx: &mut HostCtx, action: String, label: String, x: f64, y: f64) -> Result<(), String> {
        known(ctx, &action)?;
        ctx.world().resource_mut::<Touch>().set(Control { action, kind: Kind::Button(label, Vec2::new(x as f32, y as f32)) });
        Ok(())
    }
    /// Takes every control away.
    pub fn clear(ctx: &mut HostCtx) {
        ctx.world().resource_mut::<Touch>().clear();
    }
    /// Was the last input a finger? (Say "tap" and not "press R".)
    pub fn is_used(ctx: &mut HostCtx) -> bool {
        ctx.world().resource::<Touch>().used
    }
    /// Does a finger that is on no control work as the mouse? It does from the start.
    pub fn set_mouse(ctx: &mut HostCtx, on: bool) {
        ctx.world().resource_mut::<Touch>().mouse = on;
    }
    /// Keeps what is inside a widget of the interface (the root of a HUD, a menu) clear of a camera hole: its padding grows by what the hole takes. Once, after `ui::spawn`.
    pub fn keep_clear(ctx: &mut HostCtx, node: gobo::EntityId) -> Result<(), String> {
        let e = Entity::from_bits(node.0);
        let world = ctx.world();
        if world.get::<Clear>(e).is_none() {
            let own = world.get::<Node>(e).ok_or("touch::keep_clear: this is not a widget of the interface")?.padding;
            world.entity_mut(e).insert(Clear(own));
        }
        Ok(())
    }
    /// How much of the left edge a camera hole takes, in the pixels of the interface.
    pub fn safe_left(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Touch>().safe.x as f64
    }
    pub fn safe_top(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Touch>().safe.y as f64
    }
    pub fn safe_right(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Touch>().safe.z as f64
    }
    pub fn safe_bottom(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Touch>().safe.w as f64
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.touch: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        systems(app);
    }
}

fn systems(app: &mut App) {
    app.init_resource::<Touch>().add_message::<TouchInput>().add_message::<AppLifecycle>();
    app.add_systems(PreUpdate, fingers.after(bevy::input::InputSystems).before(InputActionSet));
    app.add_systems(PreUpdate, pointer.after(InputActionSet));
    app.add_systems(Update, (safe_area, keep_clear, build, draw).chain());
}

/// The text of `scripts/host.goboi`: the interface of `touch` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.touch (made by `cargo test` in crate/): the touch module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).init_resource::<ButtonInput<MouseButton>>();
        app.insert_resource(
            GoboInput::from_ron("(actions: [(name: \"move\", kind: Vec2, bindings: []), (name: \"jump\", kind: Button, bindings: [])])").unwrap(),
        );
        systems(&mut app);
        app.world_mut().spawn((Window { resolution: (800, 400).into(), ..default() }, PrimaryWindow));
        let mut t = app.world_mut().resource_mut::<Touch>();
        t.set(Control { action: "move".into(), kind: Kind::Stick(Side::Left) });
        t.set(Control { action: "jump".into(), kind: Kind::Button("Jump".into(), Vec2::new(-80.0, -80.0)) });
        app
    }

    fn finger(app: &mut App, id: u64, phase: TouchPhase, x: f32, y: f32) {
        let window = app.world_mut().query_filtered::<Entity, With<PrimaryWindow>>().single(app.world()).unwrap();
        app.world_mut().write_message(TouchInput { phase, position: Vec2::new(x, y), window, force: None, id });
    }

    fn driven(app: &App) -> Vec<String> {
        let mut v = app.world().resource::<Touch>().driven.clone();
        v.sort();
        v
    }

    #[test]
    fn two_fingers_move_and_jump() {
        let mut app = app();
        finger(&mut app, 1, TouchPhase::Started, 100.0, 300.0);
        finger(&mut app, 2, TouchPhase::Started, 715.0, 325.0);
        app.update();
        assert_eq!(driven(&app), ["jump", "move"]);
        finger(&mut app, 2, TouchPhase::Ended, 715.0, 325.0);
        app.update();
        app.update();
        assert_eq!(driven(&app), ["move"]);
    }

    #[test]
    fn a_tap_between_two_frames_is_seen_once() {
        let mut app = app();
        finger(&mut app, 1, TouchPhase::Started, 720.0, 320.0);
        finger(&mut app, 1, TouchPhase::Ended, 720.0, 320.0);
        app.update();
        assert_eq!(driven(&app), ["jump"]);
        app.update();
        assert!(driven(&app).is_empty());
    }

    #[test]
    fn a_stick_rests_in_the_middle_and_up_is_up() {
        assert_eq!(stick(Vec2::ZERO, Vec2::new(3.0, 3.0)), Vec2::ZERO);
        assert_eq!(stick(Vec2::ZERO, Vec2::new(0.0, -500.0)), Vec2::Y);
        assert!((stick(Vec2::ZERO, Vec2::new(REACH * 0.5, 0.0)).x - 0.5).abs() < 1.0e-5);
    }

    #[test]
    fn a_free_finger_is_the_mouse_and_leaving_the_app_lets_go() {
        let mut app = app();
        finger(&mut app, 1, TouchPhase::Started, 500.0, 50.0);
        app.update();
        assert!(app.world().resource::<ButtonInput<MouseButton>>().pressed(MouseButton::Left));
        app.world_mut().write_message(AppLifecycle::WillSuspend);
        app.update();
        assert!(!app.world().resource::<ButtonInput<MouseButton>>().pressed(MouseButton::Left));
    }

    #[test]
    fn a_button_stays_clear_of_the_camera_hole() {
        let t = Touch { safe: Vec4::new(40.0, 0.0, 30.0, 0.0), ..default() };
        assert_eq!(t.place(Vec2::new(80.0, -80.0), Vec2::new(800.0, 400.0)), Vec2::new(120.0, 320.0));
        assert_eq!(t.place(Vec2::new(-80.0, 80.0), Vec2::new(800.0, 400.0)), Vec2::new(690.0, 80.0));
    }

    #[test]
    fn a_menu_stays_clear_of_it_too() {
        let mut app = app();
        let menu = app.world_mut().spawn((Node::default(), Clear(UiRect::all(px(10))))).id();
        let padding = |app: &App| app.world().get::<Node>(menu).unwrap().padding;
        app.update();
        assert_eq!(padding(&app), UiRect::all(px(10)));
        // (the phone answers after some frames, and again when it is turned)
        for top in [40.0, 0.0] {
            app.world_mut().run_system_once(move |mut t: ResMut<Touch>| t.safe.y = top).unwrap();
            app.world_mut().run_system_once(keep_clear).unwrap();
            assert_eq!(padding(&app), UiRect { top: px(10.0 + top), ..UiRect::all(px(10)) });
        }
    }

    #[test]
    fn the_controls_wait_for_a_finger() {
        let mut app = app();
        app.update();
        app.update();
        let shown = |app: &mut App| app.world_mut().query::<(&Part, &Visibility)>().iter(app.world()).filter(|(_, v)| **v == Visibility::Visible).count();
        assert_eq!(shown(&mut app), 0);
        finger(&mut app, 1, TouchPhase::Started, 100.0, 300.0);
        app.update();
        assert_eq!(shown(&mut app), 3, "the stick under the finger, and the button");
    }
}
