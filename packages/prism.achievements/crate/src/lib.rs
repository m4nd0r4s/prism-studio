//! `prism.achievements`: a list of achievements is one data asset (`type: "Achievements"`). The Gobo module
//! `achievements` counts (`add`, `reach`, `unlock`), remembers in the player's preferences (one for every
//! save) and shows a card when one is earned.
use std::collections::VecDeque;

use bevy::asset::{AssetLoader, LoadContext, io::Reader};
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, GoboSave, HostCtx, SaveValue, ScriptSet};
use serde::Deserialize;

/// Seconds a card is on the screen, and of them the ones it comes and goes in.
const SHOWN: f32 = 4.0;
const FADE: f32 = 0.35;

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Achievement {
    /// What scripts and the save call it. Never change it after the game is out.
    pub id: String,
    pub title: String,
    pub text: String,
    /// How many it takes.
    pub count: i64,
    /// Its text is not told before it is earned.
    pub secret: bool,
    /// A picture for the card.
    pub icon: String,
}

#[derive(Asset, TypePath, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct List {
    pub list: Vec<Achievement>,
}

#[derive(Deserialize)]
#[serde(rename = "Data")]
struct File {
    #[allow(dead_code)]
    version: u32,
    r#type: String,
    values: List,
}

/// Reads the text of a `.data.ron` of type `Achievements`.
pub fn read(text: &str) -> Result<List, String> {
    let file: File = ron::from_str(text).map_err(|e| e.to_string())?;
    if file.r#type != "Achievements" {
        return Err(format!("its type is `{}`, not `Achievements`", file.r#type));
    }
    let list = file.values.list;
    for (i, a) in list.iter().enumerate() {
        if a.id.is_empty() || !a.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("`{}`: an id has letters, digits and `_`", a.id));
        }
        if list[..i].iter().any(|b| b.id == a.id) {
            return Err(format!("`{}` is there twice", a.id));
        }
    }
    Ok(List { list })
}

#[derive(Default, TypePath)]
struct ListLoader;

impl AssetLoader for ListLoader {
    type Asset = List;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(&self, reader: &mut dyn Reader, _: &(), _: &mut LoadContext<'_>) -> Result<List, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        read(&String::from_utf8_lossy(&bytes)).map_err(std::io::Error::other)
    }
}

#[derive(Resource)]
pub struct Achievements {
    list: Option<Handle<List>>,
    /// The card is drawn by this package.
    card: bool,
    /// Earned and not announced yet.
    waiting: VecDeque<Achievement>,
    /// Earned and not told to the script yet.
    news: VecDeque<String>,
    showing: f32,
}

impl Default for Achievements {
    fn default() -> Self {
        Self { list: None, card: true, waiting: VecDeque::new(), news: VecDeque::new(), showing: 0.0 }
    }
}

fn counted(id: &str) -> String {
    format!("prefs.achievements.{id}")
}

/// Apart from the count: an achievement that is made harder later is not taken away.
fn earned(id: &str) -> String {
    format!("prefs.achievements.{id}.earned")
}

/// What was counted enough is earned. It is looked at each frame: the list may load after the counting, and a game that is updated may
/// have an achievement whose count is already there.
fn earn(mut state: ResMut<Achievements>, lists: Res<Assets<List>>, save: Option<ResMut<GoboSave>>) {
    let (Some(list), Some(mut save)) = (state.list.as_ref().and_then(|l| lists.get(l)), save) else { return };
    if !save.is_changed() && !lists.is_changed() && !state.is_changed() {
        return;
    }
    let new: Vec<Achievement> = (list.list.iter())
        .filter(|a| save.get_int(&counted(&a.id), 0) >= a.count.max(1) && !save.get_bool(&earned(&a.id), false))
        .cloned()
        .collect();
    for a in new {
        save.set(&earned(&a.id), SaveValue::Bool(true));
        state.news.push_back(a.id.clone());
        if state.card {
            state.waiting.push_back(a);
        }
    }
}

#[derive(Component)]
struct Card;

/// How much of a card is there after `t` seconds.
fn there(t: f32) -> f32 {
    let s = (t / FADE).min((SHOWN - t) / FADE).clamp(0.0, 1.0);
    s * s * (3.0 - 2.0 * s)
}

fn show(
    mut commands: Commands,
    mut state: ResMut<Achievements>,
    time: Res<Time<Real>>,
    assets: Option<Res<AssetServer>>,
    mut card: Query<(Entity, &mut Node), With<Card>>,
) {
    if let Ok((e, mut node)) = card.single_mut() {
        let s = state.bypass_change_detection();
        s.showing += time.delta_secs().min(0.1);
        if s.showing >= SHOWN {
            commands.entity(e).despawn();
        } else {
            node.top = px(-90.0 + 114.0 * there(s.showing));
        }
        return;
    }
    if state.waiting.is_empty() {
        return;
    }
    let Some(a) = state.waiting.pop_front() else { return };
    state.showing = 0.0;
    let words = |text: &str, size: f32, color: Color| (Text::new(text), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(color));
    commands
        .spawn((
            Card,
            Name::new("Achievement"),
            Node { position_type: PositionType::Absolute, top: px(-90), width: percent(100), justify_content: JustifyContent::Center, ..default() },
            GlobalZIndex(8_000),
            Pickable::IGNORE,
        ))
        .with_children(|p| {
            p.spawn((
                Node {
                    padding: UiRect::axes(px(18), px(12)),
                    column_gap: px(14),
                    align_items: AlignItems::Center,
                    border_radius: BorderRadius::all(px(10)),
                    max_width: percent(80),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.07, 0.08, 0.11, 0.94)),
                Pickable::IGNORE,
            ))
            .with_children(|p| {
                if let Some(assets) = assets.filter(|_| !a.icon.is_empty()) {
                    p.spawn((ImageNode::new(assets.load(&a.icon)), Node { width: px(44), height: px(44), flex_shrink: 0.0, ..default() }));
                }
                p.spawn(Node { flex_direction: FlexDirection::Column, row_gap: px(2), ..default() }).with_children(|p| {
                    p.spawn(words(&a.title, 19.0, Color::srgb(0.98, 0.84, 0.5)));
                    if !a.text.is_empty() {
                        p.spawn(words(&a.text, 14.0, Color::srgb(0.82, 0.84, 0.88)));
                    }
                });
            });
        });
}

fn about<R: Default>(ctx: &mut HostCtx, id: &str, ask: impl FnOnce(&Achievement) -> R) -> R {
    let world = ctx.world();
    let Some(list) = &world.resource::<Achievements>().list else { return R::default() };
    let found = world.resource::<Assets<List>>().get(list).and_then(|l| l.list.iter().find(|a| a.id == id));
    found.map(ask).unwrap_or_default()
}

fn count(ctx: &mut HostCtx, id: &str) -> i64 {
    ctx.world().get_resource::<GoboSave>().map_or(0, |s| s.get_int(&counted(id), 0))
}

fn store(ctx: &mut HostCtx, id: &str, n: i64) {
    if count(ctx, id) != n
        && let Some(mut save) = ctx.world().get_resource_mut::<GoboSave>()
    {
        save.set(&counted(id), SaveValue::Int(n));
    }
}

pub struct Api;

#[gobo::module(name = "achievements", ctx = HostCtx)]
impl Api {
    /// The list of the game: a `.data.ron` of type `Achievements`. Once, when the game starts.
    pub fn open(ctx: &mut HostCtx, path: String) {
        let list = ctx.world().resource::<AssetServer>().load(path);
        ctx.world().resource_mut::<Achievements>().list = Some(list);
    }
    /// One more, or `n` more, of what the achievement counts. When there are enough it is earned, once.
    pub fn add(ctx: &mut HostCtx, id: String, n: i64) {
        let now = count(ctx, &id);
        store(ctx, &id, now.saturating_add(n.max(0)));
    }
    /// The best so far: a level, a height, a score. A smaller one than before changes nothing.
    pub fn reach(ctx: &mut HostCtx, id: String, n: i64) {
        let now = count(ctx, &id);
        store(ctx, &id, now.max(n));
    }
    /// Earned now, whatever it counts.
    pub fn unlock(ctx: &mut HostCtx, id: String) {
        let n = about(ctx, &id, |a| a.count).max(1);
        Self::reach(ctx, id, n);
    }
    pub fn is_earned(ctx: &mut HostCtx, id: String) -> bool {
        ctx.world().get_resource::<GoboSave>().is_some_and(|s| s.get_bool(&earned(&id), false))
    }
    /// The `id` of an achievement that was just earned, each one once; `""` when there is none. For a sound, or a card of your own.
    pub fn news(ctx: &mut HostCtx) -> String {
        ctx.world().resource_mut::<Achievements>().bypass_change_detection().news.pop_front().unwrap_or_default()
    }
    /// Every `id`, in the order of the file. Empty while it loads.
    pub fn all(ctx: &mut HostCtx) -> Vec<String> {
        let world = ctx.world();
        let list = world.resource::<Achievements>().list.as_ref().and_then(|l| world.resource::<Assets<List>>().get(l));
        list.map(|l| l.list.iter().map(|a| a.id.clone()).collect()).unwrap_or_default()
    }
    pub fn title(ctx: &mut HostCtx, id: String) -> String {
        about(ctx, &id, |a| a.title.clone())
    }
    /// What to do for it; `"?"` while it is a secret.
    pub fn text(ctx: &mut HostCtx, id: String) -> String {
        let known = Self::is_earned(ctx, id.clone());
        about(ctx, &id, |a| if a.secret && !known { "?".into() } else { a.text.clone() })
    }
    pub fn icon(ctx: &mut HostCtx, id: String) -> String {
        about(ctx, &id, |a| a.icon.clone())
    }
    /// How many there are, up to `goal`.
    pub fn progress(ctx: &mut HostCtx, id: String) -> i64 {
        let goal = about(ctx, &id, |a| a.count.max(1));
        if Self::is_earned(ctx, id.clone()) { goal } else { count(ctx, &id).min(goal) }
    }
    /// How many it takes.
    pub fn goal(ctx: &mut HostCtx, id: String) -> i64 {
        about(ctx, &id, |a| a.count.max(1))
    }
    /// The card of this package (on at the start). Off: draw your own with `news`.
    pub fn set_card(ctx: &mut HostCtx, on: bool) {
        ctx.world().resource_mut::<Achievements>().card = on;
    }
    /// None was ever earned: for trying them, or for "erase everything".
    pub fn forget(ctx: &mut HostCtx) {
        for id in Self::all(ctx) {
            if let Some(mut save) = ctx.world().get_resource_mut::<GoboSave>() {
                save.remove(&counted(&id));
                save.remove(&earned(&id));
            }
        }
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.achievements: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_asset::<List>().init_asset_loader::<ListLoader>().init_resource::<Achievements>();
        app.add_systems(Update, (earn, show).chain().after(ScriptSet::Update));
    }
}

/// The text of `scripts/host.goboi`: the interface of `achievements` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.achievements (made by `cargo test` in crate/): the achievements module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_gobo::GoboSavePlugin;

    const FILE: &str = r#"(version: 1, type: "Achievements", values: (list: [
        (id: "first", title: "First fish"),
        (id: "hundred", title: "A hundred", text: "Catch 100 fish", count: 100),
    ]))"#;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), bevy_gobo::GoboPlugin, GoboSavePlugin::new("t").in_memory(), PrismPackagePlugin));
        let list = app.world_mut().resource_mut::<Assets<List>>().add(read(FILE).unwrap());
        app.world_mut().resource_mut::<Achievements>().list = Some(list);
        app
    }

    fn put(app: &mut App, id: &str, n: i64) {
        app.world_mut().resource_mut::<GoboSave>().set(&counted(id), SaveValue::Int(n));
    }

    #[test]
    fn it_is_earned_once_and_has_a_card() {
        let mut app = app();
        put(&mut app, "first", 1);
        put(&mut app, "hundred", 99);
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Achievements>().news, ["first"]);
        assert_eq!(app.world_mut().query::<&Card>().iter(app.world()).count(), 1);
        put(&mut app, "first", 2);
        put(&mut app, "hundred", 100);
        app.update();
        assert_eq!(app.world().resource::<Achievements>().news, ["first", "hundred"]);
        assert_eq!(app.world_mut().query::<&Card>().iter(app.world()).count(), 1, "one at a time");
        assert!(app.world().resource::<GoboSave>().get_bool(&earned("hundred"), false));
    }

    #[test]
    fn a_wrong_file_says_what_is_wrong() {
        let file = |list: &str| format!("(version: 1, type: \"Achievements\", values: (list: [{list}]))");
        assert!(read(&file("(id: \"a\"), (id: \"a\")")).unwrap_err().contains("twice"));
        assert!(read(&file("(id: \"a b\")")).unwrap_err().contains("letters"));
        assert!(read(&file("(id: \"a\", cuont: 3)")).is_err(), "a typing mistake");
        assert!(read("(version: 1, type: \"Quest\", values: (list: []))").unwrap_err().contains("Quest"));
    }

    #[test]
    fn a_card_comes_and_goes() {
        assert_eq!((there(0.0), there(SHOWN / 2.0), there(SHOWN)), (0.0, 1.0, 0.0));
    }
}
