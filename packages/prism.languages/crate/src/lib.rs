//! `prism.languages`: a game in several languages. One file per language, `assets/lang/<code>.lang`:
//!
//! ```text
//! language = Português
//! menu.play = Jogar
//! fish.one = Pegou {n} peixe
//! fish.other = Pegou {n} peixes
//! ```
//!
//! A text of the interface that starts with `@` is a key: `@menu.play`, `@fish(n=3)`. It is written in the
//! player's language, and again when the language changes. In a script `lang::t("menu.play")` gives the text.
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bevy::prelude::*;
use bevy::ui::UiSystems;
use bevy_gobo::{GoboRuntime, GoboSave, HostCtx, SaveValue};
use gobo::core::vfs;

mod words;
pub use words::{Language, Words};

/// Where the choice is kept: a preference, the same in every save.
const PREF: &str = "prefs.language";

#[derive(Resource, Debug, Default)]
pub struct Lang {
    pub words: Words,
    dir: PathBuf,
    /// What the files looked like when they were read.
    stamp: Vec<(PathBuf, Option<SystemTime>)>,
    /// Goes up when the language or its files are others: every text is written again.
    revision: u32,
    /// Keys nobody has, told once each.
    unknown: std::collections::BTreeSet<String>,
}

impl Lang {
    fn files(dir: &Path) -> Vec<PathBuf> {
        let mut files = vfs::list_files(dir).unwrap_or_default();
        files.retain(|f| f.extension().is_some_and(|e| e == "lang"));
        files.sort();
        files
    }

    fn stamp(dir: &Path) -> Vec<(PathBuf, Option<SystemTime>)> {
        let at = |f: &PathBuf| std::fs::metadata(f).and_then(|m| m.modified()).ok();
        Self::files(dir).into_iter().map(|f| (f.clone(), at(&f))).collect()
    }

    /// Reads every language of the folder; the one that speaks stays.
    pub fn read(&mut self) {
        self.words.languages.clear();
        self.unknown.clear();
        self.revision += 1;
        for file in Self::files(&self.dir) {
            let code = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            match vfs::read_to_string(&file) {
                Ok(text) => {
                    let (l, wrong) = Language::parse(&code, &text);
                    for w in wrong {
                        error!("prism.languages: {}: {w}", file.display());
                    }
                    self.words.languages.push(l);
                }
                Err(e) => error!("prism.languages: {}: {e}", file.display()),
            }
        }
        if cfg!(debug_assertions) {
            for l in &self.words.languages {
                let missing = self.words.missing(&l.code);
                if !missing.is_empty() {
                    let first = missing.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
                    warn!("prism.languages: {} lacks {} texts: {first}{}", l.code, missing.len(), if missing.len() > 8 { ", …" } else { "" });
                }
            }
        }
    }

    /// The text of a key; a key nobody has is shown as it is.
    fn say(&mut self, key: &str) -> Option<String> {
        let text = self.words.say(key);
        if text.is_none() && self.unknown.insert(key.to_string()) {
            warn!("prism.languages: no language has `{key}`");
        }
        text
    }
}

/// On a text whose words come from a key.
#[derive(Component, Debug)]
pub struct Key {
    key: String,
    shown: String,
}

/// The languages of the player, the best one first.
#[cfg(not(target_os = "android"))]
fn wanted() -> Vec<String> {
    sys_locale::get_locales().collect()
}

/// The phone's, or what the player chose for this game in the settings of the phone.
#[cfg(target_os = "android")]
fn wanted() -> Vec<String> {
    use jni::objects::{JObject, JString};
    use jni::{JNIEnv, JavaVM};
    fn ask(env: &mut JNIEnv, activity: &JObject) -> jni::errors::Result<String> {
        let resources = env.call_method(activity, "getResources", "()Landroid/content/res/Resources;", &[])?.l()?;
        let now = env.call_method(&resources, "getConfiguration", "()Landroid/content/res/Configuration;", &[])?.l()?;
        let locales = env.call_method(&now, "getLocales", "()Landroid/os/LocaleList;", &[])?.l()?;
        let tags: JString = env.call_method(&locales, "toLanguageTags", "()Ljava/lang/String;", &[])?.l()?.into();
        Ok(env.get_string(&tags)?.into())
    }
    let Some(app) = bevy::android::ANDROID_APP.get() else { return Vec::new() };
    // SAFETY: both pointers are the running app's, valid as long as it runs; the activity is only borrowed
    let (vm, activity) = unsafe { (JavaVM::from_raw(app.vm_as_ptr().cast()), JObject::from_raw(app.activity_as_ptr().cast())) };
    let tags = vm.and_then(|vm| {
        let mut env = vm.attach_current_thread_permanently()?;
        let tags = env.with_local_frame(16, |env| ask(env, &activity));
        if tags.is_err() && env.exception_check()? {
            env.exception_clear()?;
        }
        tags
    });
    tags.unwrap_or_else(|e| {
        error!("prism.languages: the language of the phone: {e}");
        String::new()
    })
    .split(',')
    .map(str::to_string)
    .collect()
}

/// The remembered choice, else the language of the system, else the source.
fn choose(mut lang: ResMut<Lang>, save: Option<Res<GoboSave>>) {
    let saved = save.map(|s| s.get_string(PREF, "")).filter(|s| !s.is_empty());
    let words = &lang.words;
    let code = (saved.as_deref().and_then(|c| words.get(c)))
        .or_else(|| wanted().iter().find_map(|w| words.closest(w)))
        .or(words.source())
        .map(|l| l.code.clone());
    lang.words.current = code.unwrap_or_default();
    lang.revision += 1;
}

/// While the game is being made: a file that was saved is read again.
fn watch(mut lang: ResMut<Lang>, time: Res<Time<Real>>, mut next: Local<f32>) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 1.0;
    let now = Lang::stamp(&lang.dir);
    if now != lang.stamp {
        lang.stamp = now;
        lang.read();
    }
}

/// A component whose text may be a key.
trait Written: Component<Mutability = bevy::ecs::component::Mutable> {
    fn text(&mut self) -> &mut String;
}
impl Written for Text {
    fn text(&mut self) -> &mut String {
        &mut self.0
    }
}
impl Written for Text2d {
    fn text(&mut self) -> &mut String {
        &mut self.0
    }
}
impl Written for TextSpan {
    fn text(&mut self) -> &mut String {
        &mut self.0
    }
}

fn write<T: Written>(mut commands: Commands, mut lang: ResMut<Lang>, mut last: Local<u32>, mut texts: Query<(Entity, &mut T, Option<&mut Key>)>) {
    let all = lang.revision != *last;
    *last = lang.revision;
    for (e, mut t, key) in &mut texts {
        if !t.is_changed() && !(all && key.is_some()) {
            continue;
        }
        let raw = t.bypass_change_detection().text().clone();
        let new = raw.strip_prefix('@').map(str::to_string);
        let known = key.as_ref().filter(|k| k.shown == raw).map(|k| k.key.clone());
        let Some(k) = new.or(known) else {
            // somebody wrote plain words over it
            if key.is_some() {
                commands.entity(e).remove::<Key>();
            }
            continue;
        };
        let Some(shown) = lang.say(&k) else { continue };
        if raw != shown {
            *t.text() = shown.clone();
        }
        match key {
            Some(mut old) => *old = Key { key: k, shown },
            None => {
                commands.entity(e).insert(Key { key: k, shown });
            }
        }
    }
}

pub struct Api;

fn lang<'a>(ctx: &'a HostCtx) -> Mut<'a, Lang> {
    ctx.world().resource_mut::<Lang>()
}

#[gobo::module(name = "lang", ctx = HostCtx)]
impl Api {
    /// The text of a key in the player's language: `lang::t("menu.play")`, with values `lang::t("fish(n={n}, who={who})")`. `n` chooses the plural. In the interface write the key itself: `ui::set_text(node, "@menu.play")`.
    pub fn t(ctx: &mut HostCtx, key: String) -> String {
        lang(ctx).say(&key).unwrap_or(key)
    }
    /// Is there a text for this key?
    pub fn has(ctx: &mut HostCtx, key: String) -> bool {
        lang(ctx).words.say(&key).is_some()
    }
    /// The codes of the languages of the game (`en`, `pt-BR`): the files of `assets/lang/`.
    pub fn all(ctx: &mut HostCtx) -> Vec<String> {
        lang(ctx).words.languages.iter().map(|l| l.code.clone()).collect()
    }
    /// What a language calls itself, for the menu that chooses one.
    pub fn name_of(ctx: &mut HostCtx, code: String) -> String {
        lang(ctx).words.get(&code).map_or(code, |l| l.name.clone())
    }
    /// The language that speaks now.
    pub fn current(ctx: &mut HostCtx) -> String {
        lang(ctx).words.current.clone()
    }
    /// Another language, from now on and the next time the game starts.
    pub fn set(ctx: &mut HostCtx, code: String) -> Result<(), String> {
        let mut l = lang(ctx);
        if l.words.get(&code).is_none() {
            return Err(format!("lang::set: there is no assets/lang/{code}.lang"));
        }
        l.words.current = code.clone();
        l.revision += 1;
        if let Some(mut save) = ctx.world().get_resource_mut::<GoboSave>() {
            save.set(PREF, SaveValue::Str(code));
        }
        Ok(())
    }
    /// The next one of `all`: a button that goes through them.
    pub fn next(ctx: &mut HostCtx) -> Result<(), String> {
        let (all, now) = (Self::all(ctx), Self::current(ctx));
        let i = all.iter().position(|c| *c == now).map_or(0, |i| (i + 1) % all.len());
        all.get(i).cloned().map_or(Ok(()), |code| Self::set(ctx, code))
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.languages: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        let assets = app.get_added_plugins::<AssetPlugin>().first().map_or_else(|| "assets".to_string(), |p| p.file_path.clone());
        let mut lang = Lang { dir: Path::new(&assets).join("lang"), ..default() };
        lang.stamp = Lang::stamp(&lang.dir);
        lang.read();
        if lang.words.languages.is_empty() {
            warn!("prism.languages: no languages in {}: make a file like `en.lang`", lang.dir.display());
        }
        app.insert_resource(lang)
            .add_systems(PreStartup, choose)
            .add_systems(PostUpdate, (write::<Text>, write::<Text2d>, write::<TextSpan>).chain().before(UiSystems::Prepare));
        if cfg!(debug_assertions) && !vfs::is_mounted() {
            app.add_systems(Update, watch);
        }
    }
}

/// The text of `scripts/host.goboi`: the interface of `lang` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.languages (made by `cargo test` in crate/): the lang module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interface_changes_language_while_it_is_shown() {
        let dir = std::env::temp_dir().join(format!("prism_lang_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("en.lang"), "play = Play\nfish.one = a fish\nfish.other = {n} fish").unwrap();
        std::fs::write(dir.join("pt.lang"), "play = Jogar\nfish.one = um peixe\nfish.other = {n} peixes").unwrap();
        let mut lang = Lang { dir: dir.clone(), ..default() };
        lang.read();
        lang.words.current = "en".into();
        let mut app = App::new();
        app.insert_resource(lang).add_systems(Update, write::<Text>);
        let [play, fish, name] = ["@play", "@fish(n=3)", "@somebody"].map(|t| app.world_mut().spawn(Text::new(t)).id());
        let text = |app: &App, e| app.world().get::<Text>(e).unwrap().0.clone();
        app.update();
        assert_eq!([play, fish, name].map(|e| text(&app, e)), ["Play", "3 fish", "@somebody"]);

        let mut l = app.world_mut().resource_mut::<Lang>();
        l.words.current = "pt".into();
        l.revision += 1;
        app.update();
        assert_eq!([play, fish].map(|e| text(&app, e)), ["Jogar", "3 peixes"]);

        // plain words written over a key stay, also after another change
        app.world_mut().get_mut::<Text>(play).unwrap().0 = "Ana".into();
        app.world_mut().get_mut::<Text>(fish).unwrap().0 = "@fish(n=1)".into();
        app.update();
        app.world_mut().resource_mut::<Lang>().revision += 1;
        app.update();
        assert_eq!([play, fish].map(|e| text(&app, e)), ["Ana", "um peixe"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
