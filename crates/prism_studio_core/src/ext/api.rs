//! The `editor` module of Gobo, as an extension sees it (K2), and the `ui` builders.
//!
//! Everything here is a host function of [`ExtCtx`]: Gobo calls it with the extension's context and
//! the arguments decoded as values. The doc comment of each function is its documentation in the
//! editor (hover and completion): the language server reads the generated `.goboi`.
//!
//! * **Registration** (`command`, `panel`, `tool`, `asset_kind`, `generator`, `on_save`, ...) is
//!   allowed only while `activate` runs.
//! * **Reading** (`selection`, `entities`, `field`, ...) works in any call.
//! * **Editing** (`spawn`, `instantiate`, `set_field`, ...) goes through the Studio's document
//!   operations, so it is checked, shown in the History and undone with `Cmd+Z`: **one undo step per
//!   command**, whatever the number of calls. A command that fails takes its edits back.
//! * **Permissions** (`read_file`, `write_file`, `http_get`, `exec`) are refused unless approved.

use gobo_host::{Value, Vec3};
use prism_scene::{Instance, Patch, SceneEntity, format};

use super::ctx::{
    CommandReg, Effect, ExtCtx, GeneratorReg, Gizmo, KindReg, LayerReg, PanelReg, Param, ParamTy,
    SceneBuilder, Shape, ToolReg,
};
use super::perm::inside_project;
use super::widget::{self, Kind, parse_color};
use crate::pkg::Permission;
use crate::scene;

/// The types the module's functions use, as `.goboi` text.
pub const TYPES: &str = r#"/// An entity of a scene, as `editor::entities` lists it.
struct EntityInfo { id: string, name: string, parent: string, prefab: string, position: Vec3 }
/// A pointer event in a viewport tool: `kind` is `down`, `move`, `up` or `click`; `at` is the point of the ground plane (y = 0) under the cursor, or of the entity picked; `handle` is the id of the gizmo handle under the cursor (or empty).
struct Pointer { kind: string, button: int, at: Vec3, hit: bool, handle: string, shift: bool, ctrl: bool, alt: bool }
@module("ui") struct Widget { h: int }
"#;

fn strukt(fields: Vec<(&str, Value)>) -> Value {
    Value::Struct(
        fields
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

fn v3(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

fn val3(p: [f32; 3]) -> Value {
    Value::Vec(vec![f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
}

fn id_ok(s: &str, what: &str) -> Result<(), String> {
    if s.is_empty()
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
    {
        return Err(format!("{what} `{s}`: use letters, digits and `_ - . :`"));
    }
    Ok(())
}

/// The function an id of a callback names, qualified: `apply` is `main::apply`.
pub fn callback(name: &str) -> String {
    if name.contains("::") {
        name.to_string()
    } else {
        format!("main::{name}")
    }
}

impl ExtCtx {
    fn registering(&self, what: &str) -> Result<(), String> {
        if self.activating {
            Ok(())
        } else {
            Err(format!(
                "`{what}` registers something: call it from `fn activate()`, which runs once when the extension loads"
            ))
        }
    }

    fn editing(&mut self) -> Result<(), String> {
        self.env()?;
        if self.activating {
            return Err("documents cannot be edited while the script loads".into());
        }
        Ok(())
    }

    fn position_of(e: &SceneEntity) -> [f32; 3] {
        let num = |v: &prism_scene::Value| match v {
            prism_scene::Value::Float(f) => Some(*f as f32),
            prism_scene::Value::Int(i) => Some(*i as f32),
            _ => None,
        };
        let from = |v: &prism_scene::Value| -> Option<[f32; 3]> {
            let items = match v {
                prism_scene::Value::Tuple(_, i) | prism_scene::Value::List(i) => i,
                _ => return None,
            };
            Some([
                num(items.first()?)?,
                num(items.get(1)?)?,
                num(items.get(2)?)?,
            ])
        };
        if let Some(c) = e.component("Transform")
            && let prism_scene::Value::Struct(_, fields) = &c.value
            && let Some((_, v)) = fields.iter().find(|(k, _)| k == "translation")
            && let Some(p) = from(v)
        {
            return p;
        }
        if let Some(i) = &e.instance {
            for (a, v) in &i.patch.sets {
                if a.is_placement()
                    && a.field_path().first().map(String::as_str) == Some("translation")
                    && let Some(p) = from(v)
                {
                    return p;
                }
            }
        }
        [0.0; 3]
    }

    fn info(e: &SceneEntity) -> Value {
        strukt(vec![
            ("id", Value::Str(e.id.clone())),
            ("name", Value::Str(e.name.clone())),
            ("parent", Value::Str(e.parent.clone().unwrap_or_default())),
            (
                "prefab",
                Value::Str(
                    e.instance
                        .as_ref()
                        .map(|i| i.of.clone())
                        .unwrap_or_default(),
                ),
            ),
            ("position", val3(Self::position_of(e))),
        ])
    }

    fn scene_of(&mut self, doc: &str) -> Result<std::sync::Arc<prism_scene::Scene>, String> {
        if self.env()?.session.docs().get(doc).is_none() {
            return self.closed_scene(doc);
        }
        self.parsed_scene(doc, |d| scene::read(d).map_err(|e| e.to_string()))
    }

    fn builder(&mut self, h: i64) -> Result<&mut SceneBuilder, String> {
        self.scenes
            .get_mut(usize::try_from(h).map_err(|_| "not a scene handle".to_string())?)
            .ok_or_else(|| format!("{h} is not a scene made by editor::new_scene in this call"))
    }

    fn gizmo(&mut self, shape: Shape, color: &str, preview: bool) -> Result<(), String> {
        self.check_time()?;
        if self.out.gizmos.len() >= 20_000 {
            return Err("at most 20000 gizmos per call".into());
        }
        let color = parse_color(color).unwrap_or([1.0, 1.0, 1.0, 1.0]);
        self.out.gizmos.push(Gizmo {
            shape,
            color,
            preview,
        });
        Ok(())
    }

    fn state_get(&self, key: &str) -> Option<&Value> {
        self.store.values.get(key)
    }

    fn rel_path(&self, path: &str, what: &str) -> Result<std::path::PathBuf, String> {
        if inside_project(path) {
            return Ok(self.root.join(path));
        }
        self.perms.check(
            Permission::FsOutsideProject,
            &self.id,
            &format!("{what} `{path}` outside the project"),
        )?;
        Ok(std::path::PathBuf::from(path))
    }
}

/// The editor API.
pub struct EditorApi;

#[gobo_host::module(name = "editor", ctx = ExtCtx)]
impl EditorApi {
    // ---- registration ----

    /// Registers a command: `handler` is the name of a function of `main` (`fn handler()`). It shows in the command palette as `title`. One undo step per run.
    pub fn command(
        ctx: &mut ExtCtx,
        id: String,
        title: String,
        handler: String,
    ) -> Result<(), String> {
        ctx.registering("editor::command")?;
        id_ok(&id, "command id")?;
        if ctx.regs.commands.iter().any(|c| c.id == id) {
            return Err(format!("the command `{id}` is registered twice"));
        }
        ctx.regs.commands.push(CommandReg {
            id,
            title,
            handler: callback(&handler),
            shortcut: None,
            menu: None,
            toolbar: None,
        });
        Ok(())
    }

    /// Gives a command a keyboard shortcut: `cmd+shift+a` (`cmd` is Command on macOS and Control elsewhere; also `alt`, `shift`, `ctrl`).
    pub fn command_shortcut(ctx: &mut ExtCtx, id: String, chord: String) -> Result<(), String> {
        ctx.registering("editor::command_shortcut")?;
        let c = ctx
            .regs
            .commands
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| format!("no command `{id}`: register it with editor::command first"))?;
        c.shortcut = Some(chord.to_lowercase());
        Ok(())
    }

    /// Puts a command in the menu bar: `Tools/Array…` (the first part is the menu, the rest its submenus).
    pub fn command_menu(ctx: &mut ExtCtx, id: String, path: String) -> Result<(), String> {
        ctx.registering("editor::command_menu")?;
        let c = ctx
            .regs
            .commands
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| format!("no command `{id}`: register it with editor::command first"))?;
        c.menu = Some(path);
        Ok(())
    }

    /// Puts a command on the viewport's toolbar as a button with this short text or glyph.
    pub fn command_toolbar(ctx: &mut ExtCtx, id: String, glyph: String) -> Result<(), String> {
        ctx.registering("editor::command_toolbar")?;
        let c = ctx
            .regs
            .commands
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| format!("no command `{id}`: register it with editor::command first"))?;
        c.toolbar = Some(glyph);
        Ok(())
    }

    /// Registers a dockable panel. `build` is the name of a function `fn build() -> Widget` that returns the panel's content, built with the `ui` module; it runs again whenever the panel's state (`editor::set_state_*`) or the selection changes.
    pub fn panel(ctx: &mut ExtCtx, id: String, title: String, build: String) -> Result<(), String> {
        ctx.registering("editor::panel")?;
        id_ok(&id, "panel id")?;
        if ctx.regs.panels.iter().any(|p| p.id == id) {
            return Err(format!("the panel `{id}` is registered twice"));
        }
        ctx.regs.panels.push(PanelReg {
            id,
            title,
            build: callback(&build),
        });
        Ok(())
    }

    /// Registers a viewport tool: while it is active, pointer events over the viewport call `pointer` (`fn pointer(e: Pointer)`) and `draw` (`fn draw()`) draws its gizmos with `editor::gizmo_*` and `editor::preview_*`.
    pub fn tool(
        ctx: &mut ExtCtx,
        id: String,
        title: String,
        pointer: String,
        draw: String,
    ) -> Result<(), String> {
        ctx.registering("editor::tool")?;
        id_ok(&id, "tool id")?;
        if ctx.regs.tools.iter().any(|t| t.id == id) {
            return Err(format!("the tool `{id}` is registered twice"));
        }
        ctx.regs.tools.push(ToolReg {
            id,
            title,
            pointer: callback(&pointer),
            draw: callback(&draw),
            glyph: None,
        });
        Ok(())
    }

    /// Registers a **layer** of the viewport's *Show* menu, in this extension's section: `draw` (`fn draw()`) draws gizmos over the viewport **all the time**, not only while a tool is active, and runs again when a document, the selection, the extension's state (`editor::set_state_*`) or the layer's switch changes. `default_on` is what a project starts with. A layer that is switched off is **not drawn at all**: `draw` is not called. Keep it cheap: it runs on every change.
    pub fn layer(
        ctx: &mut ExtCtx,
        id: String,
        title: String,
        draw: String,
        default_on: bool,
    ) -> Result<(), String> {
        ctx.registering("editor::layer")?;
        id_ok(&id, "layer id")?;
        if ctx.regs.layers.iter().any(|o| o.id == id) {
            return Err(format!("the layer `{id}` is registered twice"));
        }
        ctx.regs.layers.push(LayerReg {
            id,
            title,
            draw: callback(&draw),
            default_on,
        });
        Ok(())
    }

    /// Whether the layer `id` of this extension is shown (the Show menu's switch, "Hide all" and the project's choice taken into account).
    pub fn layer_visible(ctx: &mut ExtCtx, id: String) -> bool {
        let on = ctx
            .regs
            .layers
            .iter()
            .find(|l| l.id == id)
            .is_some_and(|l| l.default_on);
        ctx.layers.get(&id).copied().unwrap_or(on)
    }

    /// Switches the layer `id` of this extension on or off, as the Show menu does (kept per project).
    pub fn set_layer_visible(ctx: &mut ExtCtx, id: String, on: bool) -> Result<(), String> {
        ctx.check_time()?;
        if !ctx.regs.layers.iter().any(|l| l.id == id) {
            return Err(format!(
                "no layer `{id}`: register it with editor::layer first"
            ));
        }
        ctx.layers.insert(id.clone(), on);
        ctx.out.effects.push(Effect::SetLayer(id, on));
        Ok(())
    }

    /// Whether the Show menu's **Only selected** is on: a layer draws only what belongs to the selected entities.
    pub fn only_selected(ctx: &mut ExtCtx) -> bool {
        ctx.only_selected
    }

    /// Gives a tool an icon in the viewport bar (`pointer`, `brush`, `grid`, `cube`, `layers`, `move`, `focus`): the tool then shows there while its panel is open, and always while it is active. A tool without a glyph shows in the bar only while it is active.
    pub fn tool_glyph(ctx: &mut ExtCtx, id: String, glyph: String) -> Result<(), String> {
        ctx.registering("editor::tool_glyph")?;
        let t = ctx
            .regs
            .tools
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or_else(|| format!("no tool `{id}`: register it with editor::tool first"))?;
        t.glyph = Some(glyph);
        Ok(())
    }

    /// Changes the running game, when one runs (Play): `method` is `world.mutate_resources`, `world.insert_resources` or `world.mutate_components` (Bevy's remote protocol), `params` its parameters as JSON text (`{"resource": "bevy_rapier3d::render::DebugRenderContext", "path": ".enabled", "value": true}`). It is sent when the command ends and does nothing without a game. Nothing comes back.
    pub fn play_call(ctx: &mut ExtCtx, method: String, params: String) -> Result<(), String> {
        const ALLOWED: [&str; 3] = [
            "world.mutate_resources",
            "world.insert_resources",
            "world.mutate_components",
        ];
        if !ALLOWED.contains(&method.as_str()) {
            return Err(format!(
                "`editor::play_call` takes {}, not `{method}`",
                ALLOWED.join(", ")
            ));
        }
        serde_json::from_str::<serde_json::Value>(&params)
            .map_err(|e| format!("`params` is not JSON: {e}"))?;
        ctx.out
            .effects
            .push(crate::ext::Effect::PlayCall(method, params));
        Ok(())
    }

    /// Registers an asset kind: files whose name ends with `ext` (`.foo.ron`) are of kind `id` and shown with `title`. Give it a thumbnail, an inspector and an editor with `editor::kind_*`.
    pub fn asset_kind(
        ctx: &mut ExtCtx,
        id: String,
        ext: String,
        title: String,
    ) -> Result<(), String> {
        ctx.registering("editor::asset_kind")?;
        id_ok(&id, "kind id")?;
        if !ext.starts_with('.') || ext.len() < 3 || ext.contains('/') {
            return Err(format!(
                "`{ext}` is not an extension: write it like `.foo.ron`"
            ));
        }
        if ctx.regs.kinds.iter().any(|k| k.id == id) {
            return Err(format!("the kind `{id}` is registered twice"));
        }
        ctx.regs.kinds.push(KindReg {
            id,
            ext,
            title,
            ..KindReg::default()
        });
        Ok(())
    }

    /// The card the Assets browser shows for files of the kind: `fn thumb(path: string) -> Widget`, built with `ui` (a `text`, an `image`, a `progress` ...).
    pub fn kind_thumbnail(ctx: &mut ExtCtx, kind: String, func: String) -> Result<(), String> {
        ctx.registering("editor::kind_thumbnail")?;
        let k = ctx
            .regs
            .kinds
            .iter_mut()
            .find(|k| k.id == kind)
            .ok_or_else(|| {
                format!("no kind `{kind}`: register it with editor::asset_kind first")
            })?;
        k.thumbnail = Some(callback(&func));
        Ok(())
    }

    /// What Properties shows for a file of the kind: `fn inspect(path: string) -> Widget`, built with `ui`.
    pub fn kind_inspector(ctx: &mut ExtCtx, kind: String, func: String) -> Result<(), String> {
        ctx.registering("editor::kind_inspector")?;
        let k = ctx
            .regs
            .kinds
            .iter_mut()
            .find(|k| k.id == kind)
            .ok_or_else(|| {
                format!("no kind `{kind}`: register it with editor::asset_kind first")
            })?;
        k.inspector = Some(callback(&func));
        Ok(())
    }

    /// The panel that edits files of the kind ("Open as"): opening such a file opens this panel with the file's path in the state `asset`.
    pub fn kind_open_as(ctx: &mut ExtCtx, kind: String, panel: String) -> Result<(), String> {
        ctx.registering("editor::kind_open_as")?;
        let k = ctx
            .regs
            .kinds
            .iter_mut()
            .find(|k| k.id == kind)
            .ok_or_else(|| {
                format!("no kind `{kind}`: register it with editor::asset_kind first")
            })?;
        k.open_as = Some(panel);
        Ok(())
    }

    /// Registers a "Generate…" entry: the Studio shows a form of the parameters (`editor::generator_*`) and, on Generate, calls `run` (`fn run()`), which reads them with `editor::param_*`. One undo step.
    pub fn generator(
        ctx: &mut ExtCtx,
        id: String,
        title: String,
        run: String,
    ) -> Result<(), String> {
        ctx.registering("editor::generator")?;
        id_ok(&id, "generator id")?;
        if ctx.regs.generators.iter().any(|g| g.id == id) {
            return Err(format!("the generator `{id}` is registered twice"));
        }
        ctx.regs.generators.push(GeneratorReg {
            id,
            title,
            run: callback(&run),
            params: Vec::new(),
        });
        Ok(())
    }

    /// Adds an integer field to a generator's form.
    pub fn generator_int(
        ctx: &mut ExtCtx,
        generator: String,
        name: String,
        label: String,
        default: i64,
        min: i64,
        max: i64,
    ) -> Result<(), String> {
        add_param(
            ctx,
            &generator,
            name,
            label,
            ParamTy::Int { min, max },
            Value::Int(default.clamp(min, max)),
        )
    }

    /// Adds a number field to a generator's form.
    pub fn generator_float(
        ctx: &mut ExtCtx,
        generator: String,
        name: String,
        label: String,
        default: f64,
        min: f64,
        max: f64,
    ) -> Result<(), String> {
        add_param(
            ctx,
            &generator,
            name,
            label,
            ParamTy::Float { min, max },
            Value::Float(default.clamp(min, max)),
        )
    }

    /// Adds a switch to a generator's form.
    pub fn generator_bool(
        ctx: &mut ExtCtx,
        generator: String,
        name: String,
        label: String,
        default: bool,
    ) -> Result<(), String> {
        add_param(
            ctx,
            &generator,
            name,
            label,
            ParamTy::Bool,
            Value::Bool(default),
        )
    }

    /// Adds a text field to a generator's form.
    pub fn generator_text(
        ctx: &mut ExtCtx,
        generator: String,
        name: String,
        label: String,
        default: String,
    ) -> Result<(), String> {
        add_param(
            ctx,
            &generator,
            name,
            label,
            ParamTy::Text,
            Value::Str(default),
        )
    }

    /// Adds a choice to a generator's form: `param_text(name)` is the chosen option, the first one until the person picks another.
    pub fn generator_choice(
        ctx: &mut ExtCtx,
        generator: String,
        name: String,
        label: String,
        options: Vec<String>,
    ) -> Result<(), String> {
        if options.is_empty() {
            return Err("a choice needs at least one option".into());
        }
        let d = options[0].clone();
        add_param(
            ctx,
            &generator,
            name,
            label,
            ParamTy::Choice(options),
            Value::Str(d),
        )
    }

    /// Runs `func` (`fn on_save(path: string)`) after a document is saved.
    pub fn on_save(ctx: &mut ExtCtx, func: String) -> Result<(), String> {
        ctx.registering("editor::on_save")?;
        ctx.regs.on_save.push(callback(&func));
        Ok(())
    }

    /// Runs `func` (`fn on_play_start()`) when Play starts.
    pub fn on_play_start(ctx: &mut ExtCtx, func: String) -> Result<(), String> {
        ctx.registering("editor::on_play_start")?;
        ctx.regs.on_play_start.push(callback(&func));
        Ok(())
    }

    /// Runs `func` (`fn on_play_stop()`) when Play stops.
    pub fn on_play_stop(ctx: &mut ExtCtx, func: String) -> Result<(), String> {
        ctx.registering("editor::on_play_stop")?;
        ctx.regs.on_play_stop.push(callback(&func));
        Ok(())
    }

    // ---- the Studio ----

    /// Opens (shows) a panel of this extension.
    pub fn open_panel(ctx: &mut ExtCtx, id: String) -> Result<(), String> {
        ctx.check_time()?;
        ctx.out.effects.push(Effect::OpenPanel(id));
        Ok(())
    }

    /// Closes a panel of this extension.
    pub fn close_panel(ctx: &mut ExtCtx, id: String) -> Result<(), String> {
        ctx.check_time()?;
        ctx.out.effects.push(Effect::ClosePanel(id));
        Ok(())
    }

    /// Makes a viewport tool of this extension the active one (the pointer events go to it).
    pub fn activate_tool(ctx: &mut ExtCtx, id: String) -> Result<(), String> {
        ctx.check_time()?;
        ctx.out.effects.push(Effect::ActivateTool(Some(id)));
        Ok(())
    }

    /// Leaves the extension's viewport tool: the Studio's own tool is active again.
    pub fn deactivate_tool(ctx: &mut ExtCtx) -> Result<(), String> {
        ctx.check_time()?;
        ctx.out.effects.push(Effect::ActivateTool(None));
        Ok(())
    }

    /// Shows a short message to the person (a toast).
    pub fn toast(ctx: &mut ExtCtx, message: String) -> Result<(), String> {
        ctx.check_time()?;
        ctx.out.effects.push(Effect::Toast(message));
        Ok(())
    }

    // ---- state (what a panel, a tool and a generator share) ----

    /// A number kept by this extension under `key`, or `default` if none was set. Changing one rebuilds the panels.
    pub fn state_float(ctx: &mut ExtCtx, key: String, default: f64) -> f64 {
        ctx.state_get(&key)
            .and_then(Value::as_f64)
            .unwrap_or(default)
    }
    /// Keeps a number under `key`.
    pub fn set_state_float(ctx: &mut ExtCtx, key: String, value: f64) {
        ctx.store.set(&key, Value::Float(value));
    }
    /// An integer kept under `key`, or `default`.
    pub fn state_int(ctx: &mut ExtCtx, key: String, default: i64) -> i64 {
        ctx.state_get(&key)
            .and_then(Value::as_i64)
            .unwrap_or(default)
    }
    /// Keeps an integer under `key`.
    pub fn set_state_int(ctx: &mut ExtCtx, key: String, value: i64) {
        ctx.store.set(&key, Value::Int(value));
    }
    /// A switch kept under `key`, or `default`.
    pub fn state_bool(ctx: &mut ExtCtx, key: String, default: bool) -> bool {
        ctx.state_get(&key)
            .and_then(Value::as_bool)
            .unwrap_or(default)
    }
    /// Keeps a switch under `key`.
    pub fn set_state_bool(ctx: &mut ExtCtx, key: String, value: bool) {
        ctx.store.set(&key, Value::Bool(value));
    }
    /// A text kept under `key`, or `default`.
    pub fn state_text(ctx: &mut ExtCtx, key: String, default: String) -> String {
        ctx.state_get(&key)
            .and_then(Value::as_str)
            .map_or(default, str::to_string)
    }
    /// Keeps a text under `key`.
    pub fn set_state_text(ctx: &mut ExtCtx, key: String, value: String) {
        ctx.store.set(&key, Value::Str(value));
    }

    /// The value of the generator parameter `name` as a number (an integer parameter too).
    pub fn param_float(ctx: &mut ExtCtx, name: String) -> Result<f64, String> {
        ctx.params
            .get(&name)
            .and_then(Value::as_f64)
            .ok_or_else(|| {
                format!("no number parameter `{name}` (declare it with editor::generator_float)")
            })
    }
    /// The value of the generator parameter `name` as an integer.
    pub fn param_int(ctx: &mut ExtCtx, name: String) -> Result<i64, String> {
        ctx.params
            .get(&name)
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                format!("no integer parameter `{name}` (declare it with editor::generator_int)")
            })
    }
    /// The value of the generator parameter `name` as a switch.
    pub fn param_bool(ctx: &mut ExtCtx, name: String) -> Result<bool, String> {
        ctx.params
            .get(&name)
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                format!("no switch parameter `{name}` (declare it with editor::generator_bool)")
            })
    }
    /// The value of the generator parameter `name` as text (a choice too).
    pub fn param_text(ctx: &mut ExtCtx, name: String) -> Result<String, String> {
        ctx.params
            .get(&name)
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| {
                format!("no text parameter `{name}` (declare it with editor::generator_text)")
            })
    }

    // ---- selection and documents ----

    /// The ids of the selected entities of the active scene.
    pub fn selection(ctx: &mut ExtCtx) -> Result<Vec<String>, String> {
        Ok(ctx.env()?.selection.clone())
    }

    /// Selects these entities (ids of the active scene); the Hierarchy and Properties follow.
    pub fn select(ctx: &mut ExtCtx, ids: Vec<String>) -> Result<(), String> {
        let env = ctx.env()?;
        env.selection = ids;
        env.selection_changed = true;
        Ok(())
    }

    /// The project path of the active scene document, or an empty string.
    pub fn active_document(ctx: &mut ExtCtx) -> Result<String, String> {
        Ok(ctx
            .env()?
            .session
            .docs()
            .active()
            .unwrap_or_default()
            .to_string())
    }

    /// The project paths of the open documents.
    pub fn documents(ctx: &mut ExtCtx) -> Result<Vec<String>, String> {
        Ok(ctx
            .env()?
            .session
            .docs()
            .iter()
            .map(|d| d.rel().to_string())
            .collect())
    }

    /// Opens a project file as a document (a scene, a data asset ...) and shows it. A file the command is creating is opened when the command ends. Returns whether it exists.
    pub fn open_document(ctx: &mut ExtCtx, path: String) -> Result<bool, String> {
        if !inside_project(&path) {
            return Err(format!("`{path}` is not a project path"));
        }
        if ctx.is_queued(&path) {
            ctx.out.effects.push(Effect::OpenDocument(path));
            return Ok(true);
        }
        let env = ctx.env()?;
        if env.session.docs().get(&path).is_none() {
            if !env.session.root().join(&path).is_file() {
                return Ok(false);
            }
            env.session
                .docs_mut()
                .open(&path)
                .map_err(|e| e.to_string())?;
        }
        ctx.out.effects.push(Effect::OpenDocument(path));
        Ok(true)
    }

    /// The project's files (paths from the project folder) whose name ends with `suffix` (`.scene.ron`).
    pub fn files(ctx: &mut ExtCtx, suffix: String) -> Result<Vec<String>, String> {
        Ok(ctx
            .env()?
            .session
            .files()
            .iter()
            .filter(|f| f.ends_with(&suffix))
            .cloned()
            .collect())
    }

    /// The folder (from the project folder) the project's assets live in: `assets`.
    pub fn asset_root(ctx: &mut ExtCtx) -> Result<String, String> {
        let env = ctx.env()?;
        let p = env.session.project();
        Ok(p.primary_root()
            .and_then(|r| {
                r.path
                    .strip_prefix(p.root())
                    .ok()
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
            })
            .unwrap_or_else(|| "assets".into()))
    }

    /// The entities of a scene document, in file order.
    #[gobo(sig = "(doc: string) -> [EntityInfo]")]
    pub fn entities(ctx: &mut ExtCtx, doc: String) -> Result<Value, String> {
        let s = ctx.scene_of(&doc)?;
        Ok(Value::List(s.entities.iter().map(ExtCtx::info).collect()))
    }

    /// One entity of a scene document, or none.
    #[gobo(sig = "(doc: string, id: string) -> EntityInfo?")]
    pub fn entity(ctx: &mut ExtCtx, doc: String, id: String) -> Result<Value, String> {
        let s = ctx.scene_of(&doc)?;
        Ok(match s.get(&id) {
            Some(e) => Value::Some(Box::new(ExtCtx::info(e))),
            None => Value::None,
        })
    }

    /// The ids of the children of an entity (the roots for an empty `id`).
    pub fn children(ctx: &mut ExtCtx, doc: String, id: String) -> Result<Vec<String>, String> {
        let s = ctx.scene_of(&doc)?;
        let p = (!id.is_empty()).then_some(id.as_str());
        Ok(s.children(p)
            .into_iter()
            .map(|i| s.entities[i].id.clone())
            .collect())
    }

    /// The component types an entity has (as written in the scene file).
    pub fn components(ctx: &mut ExtCtx, doc: String, id: String) -> Result<Vec<String>, String> {
        let s = ctx.scene_of(&doc)?;
        let e = s
            .get(&id)
            .ok_or_else(|| format!("no entity `{id}` in {doc}"))?;
        Ok(e.components.iter().map(|c| c.ty.clone()).collect())
    }

    /// The value of a field of a component, as text in the scene file's syntax (`(1.0, 2.0, 0.0)`); `path` is the field, `a.b` for a nested one. An empty text when the file does not set it.
    pub fn field(
        ctx: &mut ExtCtx,
        doc: String,
        id: String,
        component: String,
        path: String,
    ) -> Result<String, String> {
        let s = ctx.scene_of(&doc)?;
        let e = s
            .get(&id)
            .ok_or_else(|| format!("no entity `{id}` in {doc}"))?;
        let Some(c) = e.component(&component) else {
            return Ok(String::new());
        };
        let parts: Vec<&str> = path.split('.').filter(|p| !p.is_empty()).collect();
        Ok(c.value
            .at(&parts)
            .map(prism_scene::Value::to_ron)
            .unwrap_or_default())
    }

    /// A number field of a component, or `default`.
    pub fn field_float(
        ctx: &mut ExtCtx,
        doc: String,
        id: String,
        component: String,
        path: String,
        default: f64,
    ) -> Result<f64, String> {
        let s = ctx.scene_of(&doc)?;
        let e = s
            .get(&id)
            .ok_or_else(|| format!("no entity `{id}` in {doc}"))?;
        let parts: Vec<&str> = path.split('.').filter(|p| !p.is_empty()).collect();
        Ok(e.component(&component)
            .and_then(|c| c.value.at(&parts))
            .and_then(prism_scene::Value::as_f64)
            .unwrap_or(default))
    }

    // ---- edits: one undo step per command ----

    /// Adds an empty entity named `name` under `parent` (empty: the root). Returns its id.
    pub fn spawn(
        ctx: &mut ExtCtx,
        doc: String,
        name: String,
        parent: String,
    ) -> Result<String, String> {
        ctx.editing()?;
        let p = (!parent.is_empty()).then_some(parent.as_str());
        let d = ctx.doc(&doc)?;
        scene::create_entity(d, &name, p, Vec::new()).map_err(|e| e.to_string())
    }

    /// Adds an instance of the prefab `prefab` (an asset path to a `.prefab.ron`: `prefabs/crate.prefab.ron` or `pkg://prism.prototype-materials/prefabs/floor.prefab.ron`) named `name` under `parent` (empty: the root) at `at`. Returns its id.
    pub fn instantiate(
        ctx: &mut ExtCtx,
        doc: String,
        prefab: String,
        name: String,
        parent: String,
        at: Vec3,
    ) -> Result<String, String> {
        ctx.editing()?;
        if let Some(id) = prefab
            .strip_prefix(crate::project::PKG_SCHEME)
            .and_then(|r| r.split('/').next())
            && !ctx
                .env()?
                .session
                .project()
                .packages()
                .iter()
                .any(|m| m.id == id)
        {
            return Err(format!(
                "`{prefab}` is in the package `{id}`, which is not installed in this project: install it from the Marketplace (or add it to [packages] in Prism.toml) and run the generator again"
            ));
        }
        if ctx
            .env()?
            .session
            .project()
            .resolve_asset(&prefab)
            .is_none_or(|p| !p.is_file())
        {
            return Err(format!(
                "`{prefab}` is not a file of this project (an asset path to a prefab: `prefabs/x.prefab.ron`, `pkg://id/prefabs/x.prefab.ron`)"
            ));
        }
        let p = (!parent.is_empty()).then_some(parent.as_str());
        let d = ctx.doc(&doc)?;
        crate::instance::instantiate_unchecked(d, &prefab, &name, p, Some(v3(at)))
            .map_err(|e| e.to_string())
    }

    /// Duplicates an entity with its subtree and overrides, right after it. `name` and `new_id` may be empty. Returns the new id.
    pub fn duplicate(
        ctx: &mut ExtCtx,
        doc: String,
        id: String,
        name: String,
        new_id: String,
    ) -> Result<String, String> {
        ctx.editing()?;
        let d = ctx.doc(&doc)?;
        let n = (!name.is_empty()).then_some(name.as_str());
        let i = (!new_id.is_empty()).then_some(new_id.as_str());
        scene::duplicate_as(d, &id, n, i).map_err(|e| e.to_string())
    }

    /// Renames an entity (its display name; the id stays).
    pub fn rename(ctx: &mut ExtCtx, doc: String, id: String, name: String) -> Result<(), String> {
        ctx.editing()?;
        let d = ctx.doc(&doc)?;
        scene::rename(d, &id, &name).map_err(|e| e.to_string())
    }

    /// Sets a field of a component. `field` is the component and the field: `Enemy.col`, `Transform.scale` (`Component.a.b` for a nested one); `value` is its new value as text in the scene file's syntax (`3.5`, `(1.0, 0.0, 0.0)`, `"text"`). An instance gets an override. (One text for both, because a Gobo call takes at most four text arguments.)
    pub fn set_field(
        ctx: &mut ExtCtx,
        doc: String,
        id: String,
        field: String,
        value: String,
    ) -> Result<(), String> {
        ctx.editing()?;
        let (component, path) = field
            .split_once('.')
            .ok_or_else(|| format!("`{field}` is not Component.field"))?;
        let (component, path) = (component.to_string(), path.to_string());
        let v = prism_scene::Value::parse(&value)
            .map_err(|e| format!("`{value}` is not a value: {e}"))?;
        let parts: Vec<String> = path
            .split('.')
            .filter(|p| !p.is_empty())
            .map(String::from)
            .collect();
        let s = ctx.scene_of(&doc)?;
        let plain = s
            .get(&id)
            .ok_or_else(|| format!("no entity `{id}` in {doc}"))?
            .instance
            .is_none();
        let d = ctx.doc(&doc)?;
        if plain {
            scene::set_field(d, &id, &component, &parts, &v, None).map_err(|e| e.to_string())
        } else {
            crate::instance::set_override(
                d,
                &crate::instance::Target::Entity(id),
                &component,
                &parts,
                &v,
                None,
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
        }
    }

    /// Sets the translation of an entity (its position).
    pub fn set_position(ctx: &mut ExtCtx, doc: String, id: String, at: Vec3) -> Result<(), String> {
        ctx.editing()?;
        let label = ctx.label().to_string();
        let d = ctx.doc(&doc)?;
        scene::set_transforms(
            d,
            &label,
            &[scene::TransformEdit {
                id,
                translation: Some(v3(at)),
                rotation: None,
                scale: None,
            }],
        )
        .map_err(|e| e.to_string())
    }

    /// Moves an entity under another (`parent` empty: the root), last among its children.
    pub fn reparent(
        ctx: &mut ExtCtx,
        doc: String,
        id: String,
        parent: String,
    ) -> Result<(), String> {
        ctx.editing()?;
        let p = (!parent.is_empty()).then_some(parent.as_str());
        let d = ctx.doc(&doc)?;
        scene::reparent(d, &id, p, scene::Place::Last).map_err(|e| e.to_string())
    }

    /// Deletes entities with everything under them. Returns how many entities went.
    pub fn delete(ctx: &mut ExtCtx, doc: String, ids: Vec<String>) -> Result<i64, String> {
        ctx.editing()?;
        let d = ctx.doc(&doc)?;
        scene::delete(d, &ids)
            .map(|n| n as i64)
            .map_err(|e| e.to_string())
    }

    /// Adds a component to an entity with a value (`value` as text in the scene file's syntax, `()` for the defaults).
    pub fn add_component(
        ctx: &mut ExtCtx,
        doc: String,
        id: String,
        component: String,
        value: String,
    ) -> Result<(), String> {
        ctx.editing()?;
        let v = prism_scene::Value::parse(&value)
            .map_err(|e| format!("`{value}` is not a value: {e}"))?;
        let d = ctx.doc(&doc)?;
        scene::add_component(d, &id, &component, &v).map_err(|e| e.to_string())
    }

    /// Creates a file in the project when the command ends (`path` is from the asset folder: `levels/dungeon.scene.ron`, or `prefabs/room.prefab.ron` for a prefab). It joins the command's undo step.
    pub fn create_asset(ctx: &mut ExtCtx, path: String, text: String) -> Result<(), String> {
        ctx.editing()?;
        if !inside_project(&path) || path.starts_with('/') {
            return Err(format!(
                "`{path}` is not a path inside the project's asset folder"
            ));
        }
        ctx.queue_file(&path, text);
        Ok(())
    }

    // ---- scenes made in memory (generators) ----

    /// Starts a scene in memory named `name`; returns its handle. Fill it with `scene_entity` and `scene_instance` and write it with `scene_write`: a generator makes thousands of entities without a document edit each.
    pub fn new_scene(ctx: &mut ExtCtx, name: String) -> Result<i64, String> {
        ctx.check_time()?;
        ctx.scenes.push(SceneBuilder {
            name,
            role: prism_scene::Role::Level,
            entities: Vec::new(),
        });
        Ok(ctx.scenes.len() as i64 - 1)
    }

    /// Sets what a scene made in memory is when it is written: `"level"` (the default, loaded as the world) or `"prefab"` (designed to be instanced in other scenes).
    pub fn scene_role(ctx: &mut ExtCtx, scene: i64, role: String) -> Result<(), String> {
        ctx.check_time()?;
        let r = match role.as_str() {
            "level" | "scene" => prism_scene::Role::Level,
            "prefab" => prism_scene::Role::Prefab,
            other => {
                return Err(format!(
                    "`{other}` is not a scene role: use \"level\" or \"prefab\""
                ));
            }
        };
        ctx.builder(scene)?.role = r;
        Ok(())
    }

    /// Adds an empty entity to a scene made in memory; returns its id (unique in the scene).
    pub fn scene_entity(
        ctx: &mut ExtCtx,
        scene: i64,
        name: String,
        parent: String,
        at: Vec3,
    ) -> Result<String, String> {
        ctx.check_time()?;
        let b = ctx.builder(scene)?;
        let id = unique(b, &name);
        let tr = prism_scene::Value::Struct(
            Some("Transform".into()),
            vec![(
                "translation".into(),
                prism_scene::Value::Tuple(
                    None,
                    v3(at)
                        .iter()
                        .map(|x| prism_scene::Value::Float(round4(*x)))
                        .collect(),
                ),
            )],
        );
        b.entities.push(SceneEntity {
            id: id.clone(),
            name,
            parent: (!parent.is_empty()).then_some(parent),
            locked: false,
            components: vec![prism_scene::ComponentData {
                ty: "Transform".into(),
                value: tr,
            }],
            instance: None,
        });
        Ok(id)
    }

    /// Adds an instance of a prefab to a scene made in memory at `at`; returns its id.
    pub fn scene_instance(
        ctx: &mut ExtCtx,
        scene: i64,
        prefab: String,
        name: String,
        parent: String,
        at: Vec3,
    ) -> Result<String, String> {
        ctx.check_time()?;
        let b = ctx.builder(scene)?;
        let id = unique(b, &name);
        let mut patch = Patch::default();
        let v = prism_scene::Value::Tuple(
            None,
            v3(at)
                .iter()
                .map(|x| prism_scene::Value::Float(round4(*x)))
                .collect(),
        );
        patch.sets.push((
            prism_scene::Address::field(
                &[prism_scene::patch::ROOT.to_string()],
                "Transform",
                &["translation".to_string()],
            ),
            v,
        ));
        b.entities.push(SceneEntity {
            id: id.clone(),
            name,
            parent: (!parent.is_empty()).then_some(parent),
            locked: false,
            components: Vec::new(),
            instance: Some(Instance { of: prefab, patch }),
        });
        Ok(id)
    }

    /// Sets a component of an entity of a scene made in memory (`value` as text in the scene file's syntax).
    pub fn scene_component(
        ctx: &mut ExtCtx,
        scene: i64,
        id: String,
        component: String,
        value: String,
    ) -> Result<(), String> {
        ctx.check_time()?;
        let v = prism_scene::Value::parse(&value)
            .map_err(|e| format!("`{value}` is not a value: {e}"))?;
        let b = ctx.builder(scene)?;
        let e = b
            .entities
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| format!("no entity `{id}` in this scene"))?;
        match e.components.iter_mut().find(|c| c.ty == component) {
            Some(c) => c.value = v,
            None => e.components.push(prism_scene::ComponentData {
                ty: component,
                value: v,
            }),
        }
        Ok(())
    }

    /// Writes a scene made in memory as a new scene file when the command ends (`path` is from the asset folder: `levels/dungeon.scene.ron`). The file is opened after the command if `open` is true.
    pub fn scene_write(
        ctx: &mut ExtCtx,
        scene: i64,
        path: String,
        open: bool,
    ) -> Result<(), String> {
        ctx.editing()?;
        if !path.ends_with(".scene.ron") && !path.ends_with(".prefab.ron") {
            return Err(format!(
                "`{path}` must end with `.scene.ron` (a level) or `.prefab.ron` (a prefab)"
            ));
        }
        let b = ctx.builder(scene)?.clone();
        // a prefab of a package that is not installed: say which package, and what to do
        let mut missing: Vec<String> = Vec::new();
        for e in &b.entities {
            let Some(of) = e.instance.as_ref().map(|i| i.of.as_str()) else {
                continue;
            };
            if let Some(id) = of
                .strip_prefix(crate::project::PKG_SCHEME)
                .and_then(|r| r.split('/').next())
                && !missing.iter().any(|m| m == id)
                && !ctx
                    .env()?
                    .session
                    .project()
                    .packages()
                    .iter()
                    .any(|m| m.id == id)
            {
                missing.push(id.to_string());
            }
        }
        if !missing.is_empty() {
            return Err(format!(
                "the scene refers to prefabs of {} which {} not installed in this project: install {} from the Marketplace (or add {} to [packages] in Prism.toml) and run the generator again",
                missing
                    .iter()
                    .map(|m| format!("`{m}`"))
                    .collect::<Vec<_>>()
                    .join(", "),
                if missing.len() == 1 { "is" } else { "are" },
                if missing.len() == 1 { "it" } else { "them" },
                if missing.len() == 1 { "it" } else { "them" },
            ));
        }
        let mut text = format::template(b.role, &b.name);
        let list: String = b
            .entities
            .iter()
            .map(|e| format!("        {},\n", format::entity_text(e, 8)))
            .collect();
        text = text.replace(
            "    entities: [\n    ],\n",
            &format!("    entities: [\n{list}    ],\n"),
        );
        let asset_root = {
            let p = ctx.env()?.session.project();
            p.primary_root()
                .and_then(|r| {
                    r.path
                        .strip_prefix(p.root())
                        .ok()
                        .map(|r| r.to_string_lossy().replace('\\', "/"))
                })
                .unwrap_or_else(|| "assets".into())
        };
        ctx.queue_file(&path, text);
        if open {
            ctx.out
                .effects
                .push(Effect::OpenDocument(format!("{asset_root}/{path}")));
        }
        Ok(())
    }

    // ---- the viewport ----

    /// Draws a line over the viewport (a gizmo). `color` is `#rrggbb` or a name (`red`, `green`, `blue`, `yellow`, `orange`, `cyan`, `white`).
    pub fn gizmo_line(ctx: &mut ExtCtx, a: Vec3, b: Vec3, color: String) -> Result<(), String> {
        ctx.gizmo(Shape::Line { a: v3(a), b: v3(b) }, &color, false)
    }
    /// Draws a circle on the ground plane.
    pub fn gizmo_circle(
        ctx: &mut ExtCtx,
        center: Vec3,
        radius: f64,
        color: String,
    ) -> Result<(), String> {
        ctx.gizmo(
            Shape::Circle {
                center: v3(center),
                radius: radius as f32,
            },
            &color,
            false,
        )
    }
    /// Draws a box outline.
    pub fn gizmo_box(
        ctx: &mut ExtCtx,
        center: Vec3,
        size: Vec3,
        color: String,
    ) -> Result<(), String> {
        ctx.gizmo(
            Shape::Box {
                center: v3(center),
                size: v3(size),
            },
            &color,
            false,
        )
    }
    /// Draws a handle: a small square the pointer can grab. Pointer events over it carry `id` in `handle`.
    pub fn gizmo_handle(
        ctx: &mut ExtCtx,
        id: String,
        at: Vec3,
        color: String,
    ) -> Result<(), String> {
        ctx.gizmo(Shape::Handle { id, at: v3(at) }, &color, false)
    }
    /// Draws a box in the **preview layer**: what the tool is about to make, dimmer than the gizmos. A tool shows its result live with these and makes it with a command.
    pub fn preview_box(
        ctx: &mut ExtCtx,
        center: Vec3,
        size: Vec3,
        color: String,
    ) -> Result<(), String> {
        ctx.gizmo(
            Shape::Box {
                center: v3(center),
                size: v3(size),
            },
            &color,
            true,
        )
    }
    /// Draws a line in the preview layer.
    pub fn preview_line(ctx: &mut ExtCtx, a: Vec3, b: Vec3, color: String) -> Result<(), String> {
        ctx.gizmo(Shape::Line { a: v3(a), b: v3(b) }, &color, true)
    }

    // ---- what needs a permission ----

    /// Reads a text file. Inside the project it is always allowed; elsewhere it needs the permission `fs:outside-project`.
    pub fn read_file(ctx: &mut ExtCtx, path: String) -> Result<String, String> {
        ctx.check_time()?;
        let abs = ctx.rel_path(&path, "read")?;
        std::fs::read_to_string(&abs).map_err(|e| format!("cannot read `{path}`: {e}"))
    }

    /// Whether a file exists. Inside the project it is always allowed; elsewhere it needs the permission `fs:outside-project`.
    pub fn file_exists(ctx: &mut ExtCtx, path: String) -> Result<bool, String> {
        ctx.check_time()?;
        let abs = ctx.rel_path(&path, "read")?;
        Ok(abs.is_file())
    }

    /// Writes a text file (replacing it). Inside the project it is allowed (prefer `create_asset`, which is undoable); elsewhere it needs `fs:outside-project`.
    pub fn write_file(ctx: &mut ExtCtx, path: String, text: String) -> Result<(), String> {
        ctx.check_time()?;
        let abs = ctx.rel_path(&path, "write")?;
        if let Some(d) = abs.parent() {
            std::fs::create_dir_all(d)
                .map_err(|e| format!("cannot make `{}`: {e}", d.display()))?;
        }
        std::fs::write(&abs, text).map_err(|e| format!("cannot write `{path}`: {e}"))
    }

    /// Fetches a URL and returns its text. Needs the permission `net`.
    pub fn http_get(ctx: &mut ExtCtx, url: String) -> Result<String, String> {
        ctx.check_time()?;
        ctx.perms
            .check(Permission::Net, &ctx.id, &format!("fetch {url}"))?;
        Err(format!(
            "{}: `net` is approved, but this Studio has no HTTP client yet",
            ctx.id
        ))
    }

    /// Runs a program and returns what it printed. Needs the permission `process`.
    pub fn exec(ctx: &mut ExtCtx, program: String, args: Vec<String>) -> Result<String, String> {
        ctx.check_time()?;
        ctx.perms
            .check(Permission::Process, &ctx.id, &format!("run `{program}`"))?;
        let out = std::process::Command::new(&program)
            .args(&args)
            .current_dir(&ctx.root)
            .output()
            .map_err(|e| format!("cannot run `{program}`: {e}"))?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

fn round4(x: f32) -> f64 {
    (f64::from(x) * 1e4).round() / 1e4 + 0.0
}

fn unique(b: &SceneBuilder, name: &str) -> String {
    let base = prism_scene::sdm::slug(name);
    if !b.entities.iter().any(|e| e.id == base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}_{n}"))
        .find(|c| !b.entities.iter().any(|e| e.id == *c))
        .expect("an unbounded range")
}

fn add_param(
    ctx: &mut ExtCtx,
    generator: &str,
    name: String,
    label: String,
    ty: ParamTy,
    default: Value,
) -> Result<(), String> {
    ctx.registering("editor::generator_*")?;
    id_ok(&name, "parameter name")?;
    let g = ctx
        .regs
        .generators
        .iter_mut()
        .find(|g| g.id == generator)
        .ok_or_else(|| {
            format!("no generator `{generator}`: register it with editor::generator first")
        })?;
    if g.params.iter().any(|p| p.name == name) {
        return Err(format!("the parameter `{name}` is declared twice"));
    }
    g.params.push(Param {
        name,
        label,
        ty,
        default,
    });
    Ok(())
}

// ---- the `ui` module ----

/// The widget builders of `ui` (the game's module, G3): they build a tree for a panel.
pub struct UiApi;

fn kids_of(v: &Value) -> Result<Vec<i64>, String> {
    match v {
        Value::List(xs) => xs
            .iter()
            .map(|x| {
                x.field("h")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "a list of widgets expected".to_string())
            })
            .collect(),
        _ => Err("a list of widgets expected".into()),
    }
}

fn widget(h: i64) -> Value {
    strukt(vec![("h", Value::Int(h))])
}

fn build(
    ctx: &mut ExtCtx,
    kind: Kind,
    text: &str,
    props: &str,
    kids: &[i64],
) -> Result<Value, String> {
    ctx.check_time()?;
    ctx.arena.add(kind, text, props, kids).map(widget)
}

#[gobo_host::module(name = "ui", ctx = ExtCtx)]
impl UiApi {
    /// A box. `props` is `key: value` pairs separated by `;` (`gap: 8; padding: 12; background: #202428`), plus `id`.
    #[gobo(values, sig = "(props: string, kids: [Widget]) -> Widget")]
    pub fn panel(ctx: &mut ExtCtx, props: String, kids: Value) -> Result<Value, String> {
        build(ctx, Kind::Panel, "", &props, &kids_of(&kids)?)
    }
    /// A box that stacks its children top to bottom.
    #[gobo(values, sig = "(props: string, kids: [Widget]) -> Widget")]
    pub fn column(ctx: &mut ExtCtx, props: String, kids: Value) -> Result<Value, String> {
        build(ctx, Kind::Column, "", &props, &kids_of(&kids)?)
    }
    /// A box that lays its children out left to right.
    #[gobo(values, sig = "(props: string, kids: [Widget]) -> Widget")]
    pub fn row(ctx: &mut ExtCtx, props: String, kids: Value) -> Result<Value, String> {
        build(ctx, Kind::Row, "", &props, &kids_of(&kids)?)
    }
    /// A box whose content scrolls.
    #[gobo(values, sig = "(props: string, kids: [Widget]) -> Widget")]
    pub fn scroll(ctx: &mut ExtCtx, props: String, kids: Value) -> Result<Value, String> {
        build(ctx, Kind::Scroll, "", &props, &kids_of(&kids)?)
    }
    /// Text. Props: `color`, `font_size`, `id`.
    #[gobo(values, sig = "(content: string, props: string) -> Widget")]
    pub fn text(ctx: &mut ExtCtx, content: String, props: String) -> Result<Value, String> {
        build(ctx, Kind::Text, &content, &props, &[])
    }
    /// An image from a project asset path.
    #[gobo(values, sig = "(path: string, props: string) -> Widget")]
    pub fn image(ctx: &mut ExtCtx, path: String, props: String) -> Result<Value, String> {
        build(ctx, Kind::Image, &path, &props, &[])
    }
    /// A button. `on_click: apply` names the function (`fn apply()` of `main`) that runs on a click.
    #[gobo(values, sig = "(label: string, props: string) -> Widget")]
    pub fn button(ctx: &mut ExtCtx, label: String, props: String) -> Result<Value, String> {
        build(ctx, Kind::Button, &label, &props, &[])
    }
    /// A slider. Props: `id`, `min`, `max`, `step`, `value`, `label`, `on_change: set_rows` (the function gets the new `float`).
    #[gobo(values, sig = "(props: string) -> Widget")]
    pub fn slider(ctx: &mut ExtCtx, props: String) -> Result<Value, String> {
        build(ctx, Kind::Slider, "", &props, &[])
    }
    /// A switch with a label. Props: `id`, `on: true`, `on_change: toggled` (the function gets a `float`, 1 or 0).
    #[gobo(values, sig = "(label: string, props: string) -> Widget")]
    pub fn toggle(ctx: &mut ExtCtx, label: String, props: String) -> Result<Value, String> {
        build(ctx, Kind::Toggle, &label, &props, &[])
    }
    /// A bar from 0 to 1 (`value`).
    #[gobo(values, sig = "(props: string) -> Widget")]
    pub fn progress(ctx: &mut ExtCtx, props: String) -> Result<Value, String> {
        build(ctx, Kind::Progress, "", &props, &[])
    }
    /// A list of lines of text. Props: `id`, `on_change` (the function gets the clicked index as a `float`).
    #[gobo(values, sig = "(items: [string], props: string) -> Widget")]
    pub fn list(ctx: &mut ExtCtx, items: Value, props: String) -> Result<Value, String> {
        let lines: Vec<String> = match &items {
            Value::List(xs) => xs
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect(),
            _ => return Err("a list of texts expected".into()),
        };
        build(ctx, Kind::List, &lines.join("\n"), &props, &[])
    }
    /// A text field. Props: `id`, `value`, `placeholder`, `on_change: renamed` (the function gets the new `string`).
    #[gobo(values, sig = "(props: string) -> Widget")]
    pub fn text_input(ctx: &mut ExtCtx, props: String) -> Result<Value, String> {
        build(ctx, Kind::TextInput, "", &props, &[])
    }
}

/// The `.goboi` text of the whole extension API (types, the `editor` and the `ui` modules): what
/// the language server reads for completion and hover in an extension's scripts.
pub fn goboi() -> String {
    let e: gobo_host::Engine<ExtCtx> = gobo_host::Engine::new()
        .interface(TYPES)
        .module(EditorApi::module())
        .module(UiApi::module());
    e.goboi()
}

/// A [`widget::Widget`] from the value a build function returned.
pub fn tree_of(ctx: &ExtCtx, v: &Value) -> Option<widget::Widget> {
    ctx.arena.tree(v.field("h")?.as_i64()?)
}

/// The `Pointer` value a tool's `pointer` function gets.
#[allow(clippy::too_many_arguments)]
pub fn pointer_value(
    kind: &str,
    button: i64,
    at: [f32; 3],
    hit: bool,
    handle: &str,
    shift: bool,
    ctrl: bool,
    alt: bool,
) -> Value {
    strukt(vec![
        ("kind", Value::Str(kind.to_string())),
        ("button", Value::Int(button)),
        ("at", val3(at)),
        ("hit", Value::Bool(hit)),
        ("handle", Value::Str(handle.to_string())),
        ("shift", Value::Bool(shift)),
        ("ctrl", Value::Bool(ctrl)),
        ("alt", Value::Bool(alt)),
    ])
}
