//! `prism.toasts`: short messages over the game. The Gobo host module `toasts`: `say(text)`, `warn(text)`,
//! `set_place(edge)`, `set_margin(pixels)`, `clear()`.
use std::collections::VecDeque;

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx, ScriptSet};

/// How many are on the screen together.
const ROOM: usize = 3;
/// Seconds it comes and goes in.
const FADE: f32 = 0.25;

#[derive(Clone, Debug, PartialEq)]
struct Toast {
    text: String,
    warm: bool,
    /// Seconds it has been there, and how many it stays.
    age: f32,
    stay: f32,
    node: Option<Entity>,
}

impl Toast {
    /// How much of it is there.
    fn there(&self) -> f32 {
        (self.age / FADE).min((self.stay - self.age) / FADE).clamp(0.0, 1.0)
    }
}

#[derive(Resource, Debug)]
pub struct Toasts {
    shown: Vec<Toast>,
    waiting: VecDeque<Toast>,
    top: bool,
    /// Pixels from the edge.
    margin: f32,
    root: Option<Entity>,
}

impl Default for Toasts {
    fn default() -> Self {
        Toasts { shown: Vec::new(), waiting: VecDeque::new(), top: false, margin: 32.0, root: None }
    }
}

/// Time to see it and to read it.
fn reading(text: &str) -> f32 {
    (1.6 + text.chars().count() as f32 * 0.05).clamp(2.2, 7.0)
}

impl Toasts {
    fn say(&mut self, text: String, warm: bool) {
        if text.is_empty() {
            return;
        }
        if let Some(t) = self.shown.iter_mut().find(|t| t.text == text && t.stay - t.age > FADE) {
            t.age = t.age.min(FADE);
        } else if !self.waiting.iter().any(|t| t.text == text) {
            self.waiting.push_back(Toast { stay: reading(&text), text, warm, age: 0.0, node: None });
        }
    }

    /// Gives the nodes of those that are over.
    fn pass(&mut self, dt: f32) -> Vec<Entity> {
        for t in &mut self.shown {
            t.age += dt;
        }
        let over = self.shown.extract_if(.., |t| t.age >= t.stay).filter_map(|t| t.node).collect();
        while self.shown.len() < ROOM
            && let Some(t) = self.waiting.pop_front()
        {
            self.shown.push(t);
        }
        over
    }
}

fn draw(mut commands: Commands, mut toasts: ResMut<Toasts>, time: Res<Time<Real>>, mut nodes: Query<(&mut Node, &mut BackgroundColor, &mut BorderColor)>, mut inks: Query<&mut TextColor>, kids: Query<&Children>) {
    let t = toasts.bypass_change_detection();
    for e in t.pass(time.delta_secs().min(0.1)) {
        commands.entity(e).despawn();
    }
    if t.shown.is_empty() {
        if let Some(root) = t.root.take() {
            commands.entity(root).despawn();
        }
        return;
    }
    let (top, margin) = (t.top, px(t.margin));
    let root = *t.root.get_or_insert_with(|| {
        commands
            .spawn((
                Name::new("Toasts"),
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    top: if top { margin } else { auto() },
                    bottom: if top { auto() } else { margin },
                    padding: UiRect::horizontal(px(18)),
                    flex_direction: if top { FlexDirection::Column } else { FlexDirection::ColumnReverse },
                    align_items: AlignItems::Center,
                    row_gap: px(8),
                    ..default()
                },
                GlobalZIndex(8_500),
                Pickable::IGNORE,
            ))
            .id()
    });
    for toast in &mut t.shown {
        let there = toast.there();
        let back = BackgroundColor(Color::srgba(0.07, 0.08, 0.11, 0.92 * there));
        let edge = BorderColor::all(if toast.warm { Color::srgba(1.0, 0.62, 0.35, there) } else { Color::srgba(1.0, 1.0, 1.0, 0.14 * there) });
        let ink = TextColor(Color::srgba(0.93, 0.95, 0.98, there));
        match toast.node {
            None => {
                let words = (Text::new(toast.text.clone()), TextFont { font_size: FontSize::Px(18.0), ..default() }, ink, Pickable::IGNORE);
                let node = Node { padding: UiRect::axes(px(18), px(11)), border: px(1.5).all(), border_radius: BorderRadius::all(px(12)), max_width: px(560), ..default() };
                toast.node = Some(commands.spawn((node, back, edge, ChildOf(root), Pickable::IGNORE)).with_child(words).id());
            }
            Some(e) => {
                if let Ok((_, mut b, mut l)) = nodes.get_mut(e) {
                    b.set_if_neq(back);
                    l.set_if_neq(edge);
                }
                for kid in kids.get(e).into_iter().flatten() {
                    if let Ok(mut c) = inks.get_mut(*kid) {
                        c.set_if_neq(ink);
                    }
                }
            }
        }
    }
}

pub struct Api;

fn toasts<'a>(ctx: &'a mut HostCtx) -> Mut<'a, Toasts> {
    ctx.world().resource_mut::<Toasts>()
}

#[gobo::module(name = "toasts", ctx = HostCtx)]
impl Api {
    /// A short message. A longer one stays longer.
    pub fn say(ctx: &mut HostCtx, text: String) {
        toasts(ctx).say(text, false);
    }
    /// A message with a warm edge: something did not work.
    pub fn warn(ctx: &mut HostCtx, text: String) {
        toasts(ctx).say(text, true);
    }
    /// Where they come: at the `"top"` or the `"bottom"`, from the next one on.
    pub fn set_place(ctx: &mut HostCtx, edge: String) -> Result<(), String> {
        toasts(ctx).top = match edge.as_str() {
            "top" => true,
            "bottom" => false,
            _ => return Err(format!("toasts::set_place: \"top\" or \"bottom\", not \"{edge}\"")),
        };
        Ok(())
    }
    /// How many pixels from that edge (32 at the start), from the next one on: more keeps them clear of a banner (`32.0 + ads::banner_height()`) or of a camera hole.
    pub fn set_margin(ctx: &mut HostCtx, pixels: f64) {
        toasts(ctx).margin = pixels.clamp(0.0, 4000.0) as f32;
    }
    /// Takes them all away, also those that wait.
    pub fn clear(ctx: &mut HostCtx) {
        let mut t = toasts(ctx);
        t.waiting.clear();
        t.shown.iter_mut().for_each(|t| t.age = t.stay);
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.toasts: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_resource::<Toasts>().add_systems(Update, draw.after(ScriptSet::Update));
    }
}

/// The text of `scripts/host.goboi`: the interface of `toasts` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.toasts (made by `cargo test` in crate/): the toasts module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_at_a_time_and_none_twice() {
        let mut t = Toasts::default();
        for text in ["a", "b", "c", "d", "a", ""] {
            t.say(text.into(), false);
        }
        t.pass(0.0);
        let texts = |t: &Toasts| t.shown.iter().map(|t| t.text.clone()).collect::<Vec<_>>();
        assert_eq!((texts(&t), t.waiting.len()), (vec!["a".to_string(), "b".into(), "c".into()], 1));
        t.pass(1.5);
        t.say("a".into(), false); // it stays longer
        t.pass(1.0);
        assert_eq!(texts(&t), ["a", "d"]);
    }

    #[test]
    fn it_can_be_read() {
        assert_eq!(reading("Saved"), 2.2);
        assert!(reading(&"word ".repeat(12)) > 4.0);
        let t = |age| Toast { text: String::new(), warm: false, age, stay: 2.0, node: None }.there();
        assert_eq!((t(0.0), t(1.0), t(2.0)), (0.0, 1.0, 0.0));
    }

    #[test]
    fn nothing_is_left_on_the_screen() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).init_resource::<Toasts>().add_systems(Update, draw);
        app.world_mut().resource_mut::<Toasts>().say("a".into(), true);
        app.update();
        let nodes = |app: &mut App| app.world_mut().query::<&Node>().iter(app.world()).count();
        assert_eq!(nodes(&mut app), 3, "the column, the message and its text");
        app.world_mut().resource_mut::<Toasts>().shown[0].age = 100.0;
        app.update();
        assert_eq!(nodes(&mut app), 0);
    }
}
