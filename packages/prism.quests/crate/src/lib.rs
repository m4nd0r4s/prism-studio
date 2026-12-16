//! `prism.quests`: a runtime package. A quest is a data asset (`type: "Quest"`) with a title and steps; the Gobo module `quests` runs one
//! at a time. The game tells what happened (`quests::tell("strike")`) and decides what a `place` is; the package counts and moves on.
use bevy::asset::{AssetLoader, LoadContext, io::Reader};
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use serde::Deserialize;

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Step {
    /// What to do, in a few words.
    pub text: String,
    /// How to do it: keys, a piece of advice.
    pub hint: String,
    /// What has to be told for the step to be over, and how many times.
    pub goal: String,
    pub count: u32,
    /// A name the game turns into a point to mark on the map. Empty: nowhere.
    pub place: String,
    /// What somebody says when it is over.
    pub says: String,
    /// What it is worth; the game decides in what.
    pub reward: i64,
    /// Its goal counts even before its turn, and ends the steps before it.
    pub shortcut: bool,
}

#[derive(Asset, TypePath, Deserialize, Clone, Debug)]
pub struct Quest {
    pub title: String,
    pub steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(rename = "Data")]
struct File {
    #[allow(dead_code)]
    version: u32,
    r#type: String,
    values: Quest,
}

/// Reads the text of a `.data.ron` of type `Quest`.
pub fn read(text: &str) -> Result<Quest, String> {
    let file: File = ron::from_str(text).map_err(|e| e.to_string())?;
    match () {
        _ if file.r#type != "Quest" => Err(format!("its type is `{}`, not `Quest`", file.r#type)),
        _ if file.values.steps.is_empty() => Err("a quest needs at least one step".into()),
        _ => Ok(file.values),
    }
}

#[derive(Default, TypePath)]
struct QuestLoader;

impl AssetLoader for QuestLoader {
    type Asset = Quest;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<Quest, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        read(&String::from_utf8_lossy(&bytes)).map_err(std::io::Error::other)
    }
}

/// How far one is in a quest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub step: usize,
    pub told: u32,
}

impl Progress {
    /// Something happened. True when a step ended.
    pub fn tell(&mut self, quest: &Quest, goal: &str) -> bool {
        let Some(now) = quest.steps.get(self.step) else {
            return false;
        };
        if now.goal == goal {
            self.told += 1;
            if self.told < now.count.max(1) {
                return false;
            }
            *self = Progress {
                step: self.step + 1,
                told: 0,
            };
            return true;
        }
        let Some(ahead) = quest.steps[self.step..]
            .iter()
            .position(|s| s.shortcut && s.goal == goal && s.count <= 1)
        else {
            return false;
        };
        *self = Progress {
            step: self.step + ahead + 1,
            told: 0,
        };
        true
    }
}

/// The quest going on.
#[derive(Resource, Default)]
pub struct Quests {
    quest: Option<Handle<Quest>>,
    progress: Progress,
}

fn current<R: Default>(ctx: &mut HostCtx, ask: impl FnOnce(&Quest, &mut Progress) -> R) -> R {
    ctx.world().resource_scope(|world, mut going: Mut<Quests>| {
        let Quests { quest, progress } = &mut *going;
        let quest = quest
            .as_ref()
            .and_then(|q| world.resource::<Assets<Quest>>().get(q));
        quest.map(|q| ask(q, progress)).unwrap_or_default()
    })
}

fn step<R: Default>(ctx: &mut HostCtx, ask: impl FnOnce(&Step, u32) -> R) -> R {
    current(ctx, |quest, progress| {
        quest
            .steps
            .get(progress.step)
            .map(|s| ask(s, progress.told))
            .unwrap_or_default()
    })
}

/// The `quests` module: what scripts can call. With no step to do, texts are empty and numbers are 0.
pub struct QuestsApi;
#[gobo::module(name = "quests", ctx = HostCtx)]
impl QuestsApi {
    /// Starts a quest (a `.data.ron` of type `Quest`) from a step: 0, or what `step()` was when the game was saved.
    pub fn begin(ctx: &mut HostCtx, path: String, step: i64) {
        let quest = ctx.world().resource::<AssetServer>().load(path);
        *ctx.world().resource_mut::<Quests>() = Quests {
            quest: Some(quest),
            progress: Progress {
                step: step.max(0) as usize,
                told: 0,
            },
        };
    }
    /// Is there a step to do?
    pub fn active(ctx: &mut HostCtx) -> bool {
        step(ctx, |_, _| true)
    }
    /// Was every step of the quest done? False while it loads.
    pub fn done(ctx: &mut HostCtx) -> bool {
        current(ctx, |quest, progress| progress.step >= quest.steps.len())
    }
    /// Something happened. True when that ended a step.
    pub fn tell(ctx: &mut HostCtx, goal: String) -> bool {
        current(ctx, |quest, progress| progress.tell(quest, &goal))
    }
    /// The number of the step, to save.
    pub fn step(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Quests>().progress.step as i64
    }
    pub fn title(ctx: &mut HostCtx) -> String {
        current(ctx, |quest, _| quest.title.clone())
    }
    /// What to do now, with how many are done when the step asks for more than one.
    pub fn text(ctx: &mut HostCtx) -> String {
        step(ctx, |s, told| {
            if s.count > 1 {
                format!("{}  {told}/{}", s.text, s.count)
            } else {
                s.text.clone()
            }
        })
    }
    pub fn hint(ctx: &mut HostCtx) -> String {
        step(ctx, |s, _| s.hint.clone())
    }
    /// What has to be told next.
    pub fn goal(ctx: &mut HostCtx) -> String {
        step(ctx, |s, _| s.goal.clone())
    }
    /// The name of where to go.
    pub fn place(ctx: &mut HostCtx) -> String {
        step(ctx, |s, _| s.place.clone())
    }
    /// What somebody says when the step ends. Ask before `tell`.
    pub fn says(ctx: &mut HostCtx) -> String {
        step(ctx, |s, _| s.says.clone())
    }
    /// What the step is worth. Ask before `tell`.
    pub fn reward(ctx: &mut HostCtx) -> i64 {
        step(ctx, |s, _| s.reward)
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.quests: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(QuestsApi::module());
        app.init_asset::<Quest>()
            .init_asset_loader::<QuestLoader>()
            .init_resource::<Quests>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `quests` for the language server.
pub fn interface() -> String {
    format!(
        "// The interface of prism.quests (made by `cargo test` in crate/): the quests module.\n{}",
        QuestsApi::module().goboi()
    )
}
