//! The visual UI editor's state and what it is asked to do (U2).
//!
//! The **document is the truth**: a `.ui.ron` read as a scene (`Studio::scene`, the Hierarchy's own
//! state), the style sheets that style it, and the controller script. This module holds what the editor
//! keeps besides: the canvas (resolution, zoom, pan), the hover, the drag in progress, the preview
//! state and the sample data. Every edit is a [`UiCmd`] that ends in a call of
//! `prism_studio_core::ui_edit`, so it is one undo step and the same code runs in a test with no window.

use prism_scene::ui::{self, StyleSheet, WidgetKind};
use prism_scene::{Scene, Value};
use prism_studio_core::scene::{Place, SceneOpError};
use prism_studio_core::ui_edit::{
    self, AlignTo, Anchor, Backdrop, Canvas, Controller, Edges, Handle, Laid, PRESETS, Placed,
    Rect, SampleData, Side,
};

use crate::commands::{Effect, StudioCommand, toast_err, toast_ok};
use crate::model::Studio;

/// What a widget in the palette makes.
#[derive(Clone, Debug, PartialEq)]
pub enum PaletteItem {
    /// A widget of the palette.
    Widget(WidgetKind),
    /// An instance of a UI prefab (a project path).
    Prefab(String),
}

impl PaletteItem {
    /// The name on the palette.
    pub fn label(&self) -> String {
        match self {
            PaletteItem::Widget(k) => k.name().to_string(),
            PaletteItem::Prefab(p) => p
                .rsplit('/')
                .next()
                .unwrap_or(p)
                .trim_end_matches(".ui.ron")
                .to_string(),
        }
    }
}

/// Where a widget goes: under `parent` (`None`: at the root of the document), before `before` among
/// the parent's children (`None`: last).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DropAt {
    /// The container.
    pub parent: Option<String>,
    /// The sibling it goes before.
    pub before: Option<String>,
}

impl DropAt {
    fn place(&self) -> Place {
        match &self.before {
            Some(b) => Place::Before(b.clone()),
            None => Place::Last,
        }
    }
}

/// The state of the widget the canvas shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewState {
    /// At rest.
    #[default]
    None,
    /// The pointer is over it.
    Hover,
    /// It is pressed.
    Pressed,
    /// It is disabled.
    Disabled,
}

impl PreviewState {
    /// The name of the state in a style sheet.
    pub fn name(self) -> &'static str {
        match self {
            PreviewState::None => "rest",
            PreviewState::Hover => "hover",
            PreviewState::Pressed => "pressed",
            PreviewState::Disabled => "disabled",
        }
    }
}

/// Which event field of a widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventField {
    /// `on_click`.
    Click,
    /// `on_change`.
    Change,
}

impl EventField {
    /// The field of `UiWidget`.
    pub fn name(self) -> &'static str {
        match self {
            EventField::Click => "on_click",
            EventField::Change => "on_change",
        }
    }
}

/// What the editor is asked to do.
#[derive(Clone, Debug, PartialEq)]
pub enum UiCmd {
    /// The resolution preset `PRESETS[i]`.
    Preset(usize),
    /// A custom resolution.
    Size(u32, u32),
    /// Zoom by a factor about the middle of the canvas.
    Zoom(f32),
    /// Zoom to this factor.
    ZoomTo(f32),
    /// Fit the whole resolution in the surface.
    Fit,
    /// Pan by surface pixels.
    Pan([f32; 2]),
    /// The backdrop.
    Backdrop(Backdrop),
    /// The safe-area overlay on or off.
    ToggleSafe,
    /// Snap to whole pixels on or off.
    ToggleSnap,
    /// Save each edit while a game runs, so the game reloads it (live preview).
    ToggleLive,
    /// The widget under the pointer (`None`: none).
    Hover(Option<String>),
    /// Show a widget in a state.
    State(PreviewState),
    /// The text of the sample-data panel (`score=1200, name=Ana`).
    Sample(String),
    /// Add a widget or a prefab instance inside the selected container (else the document's root).
    AddAtSelection(PaletteItem),
    /// Add a widget or a prefab instance.
    Add {
        /// What.
        item: PaletteItem,
        /// Where.
        at: DropAt,
    },
    /// Move a widget (reparent and reorder).
    Move {
        /// The widget.
        id: String,
        /// Where.
        at: DropAt,
    },
    /// Set a style prop of a widget as its own value.
    SetProp {
        /// The widget.
        id: String,
        /// The prop (`padding`).
        key: String,
        /// The value in a style sheet's form.
        value: Value,
        /// `Some(is_final)` while dragging.
        gesture: Option<bool>,
    },
    /// Anchor the selected widgets (`position: absolute`, the sides they touch and the centred axes).
    Anchor(Anchor),
    /// Line the selected widgets up (their `left` or `top`).
    Align(AlignTo),
    /// Space the selected widgets evenly along an axis (`true`: horizontally).
    Distribute(bool),
    /// Select these widgets (a marquee on the canvas); `extend` adds them to the selection.
    SelectMany {
        /// The widgets.
        ids: Vec<String>,
        /// Keep what was selected.
        extend: bool,
    },
    /// Resize a widget (width and height in pixels).
    Resize {
        /// The widget.
        id: String,
        /// New width.
        w: f32,
        /// New height.
        h: f32,
        /// Whether the width and the height are written.
        axes: (bool, bool),
        /// `Some(is_final)` while dragging.
        gesture: Option<bool>,
    },
    /// Set the padding or the margin (all four sides).
    Edge {
        /// The widget.
        id: String,
        /// `padding` or `margin`.
        key: String,
        /// The new value of the four sides.
        edges: Edges,
        /// `Some(is_final)` while dragging.
        gesture: Option<bool>,
    },
    /// Take a widget's own value of a prop away.
    ResetProp {
        /// The widget.
        id: String,
        /// The prop.
        key: String,
    },
    /// Give a widget a class.
    AddClass {
        /// The widget.
        id: String,
        /// The class.
        class: String,
    },
    /// Take a class away.
    RemoveClass {
        /// The widget.
        id: String,
        /// The class.
        class: String,
    },
    /// Set a token of a style sheet.
    StyleToken {
        /// The sheet's path.
        sheet: String,
        /// The token.
        name: String,
        /// Its value.
        value: Value,
    },
    /// Remove a token.
    StyleRemoveToken {
        /// The sheet's path.
        sheet: String,
        /// The token.
        name: String,
    },
    /// Set a prop of a class (`hover.background` too).
    StyleProp {
        /// The sheet's path.
        sheet: String,
        /// The class.
        class: String,
        /// The prop.
        prop: String,
        /// Its value.
        value: Value,
        /// `Some(is_final)` while dragging.
        gesture: Option<bool>,
    },
    /// Remove a prop of a class.
    StyleRemoveProp {
        /// The sheet's path.
        sheet: String,
        /// The class.
        class: String,
        /// The prop.
        prop: String,
    },
    /// Add an empty class.
    StyleAddClass {
        /// The sheet's path.
        sheet: String,
        /// The class.
        class: String,
    },
    /// Remove a class.
    StyleRemoveClass {
        /// The sheet's path.
        sheet: String,
        /// The class.
        class: String,
    },
    /// The behaviour on the document's root (`""`: none).
    SetController(String),
    /// The method an event of a widget calls (`""`: none).
    SetEvent {
        /// The widget.
        id: String,
        /// Which event.
        field: EventField,
        /// The method.
        method: String,
    },
    /// Add a stub of a method to the controller's script and open it.
    CreateMethod(String),
    /// Edit the sheet in its own tab.
    OpenStyle(String),
    /// Open or close a section of the side panel.
    ToggleSection(String),
    /// Select a class of a sheet in the style editor.
    SelectClass(Option<String>),
}

/// A drag in progress on the canvas.
#[derive(Clone, Debug)]
pub enum UiDrag {
    /// Panning with the middle button.
    Pan,
    /// A resize handle.
    Resize {
        /// The widget.
        id: String,
        /// The handle.
        handle: Handle,
        /// Its box when the drag began.
        start: Rect,
        /// The pointer, in document pixels, when it began.
        from: [f32; 2],
    },
    /// A padding or margin handle.
    Edge {
        /// The widget.
        id: String,
        /// `padding` or `margin`.
        key: &'static str,
        /// The side.
        side: Side,
        /// The values when it began.
        start: Edges,
        /// The pointer, in document pixels, when it began.
        from: [f32; 2],
    },
    /// A rectangle dragged on the empty canvas: what it touches is selected.
    Marquee {
        /// Where it began, in document pixels.
        from: [f32; 2],
        /// Where the pointer is, in document pixels.
        to: [f32; 2],
        /// Shift or Cmd was down: add to the selection.
        extend: bool,
    },
    /// A press on a widget: a click until it moves, then a move of the widget.
    Press {
        /// The widget.
        id: String,
        /// The pointer, in surface pixels, when it began.
        from: [f32; 2],
        /// It has moved far enough to be a drag.
        moving: bool,
    },
}

/// Where a drop would land, for the indicator.
#[derive(Clone, Debug, PartialEq)]
pub struct DropHint {
    /// Where it goes.
    pub at: DropAt,
    /// The line or box that shows it, in document pixels.
    pub rect: Rect,
}

/// A sheet the document is styled by.
#[derive(Clone, Debug)]
pub struct Sheet {
    /// Its project path.
    pub rel: String,
    /// What it says now (open documents count, saved or not).
    pub sheet: StyleSheet,
    /// A change of this makes the canvas build again.
    pub stamp: String,
}

/// The editor's state.
#[derive(Debug)]
pub struct UiEditor {
    /// The resolution, zoom and pan.
    pub canvas: Canvas,
    /// What is behind the UI.
    pub backdrop: Backdrop,
    /// The safe-area overlay.
    pub safe: bool,
    /// Whole pixels while dragging.
    pub snap: bool,
    /// While a game is linked each edit is saved, and the game reloads the file (live preview).
    pub live: bool,
    /// Checks: act as if a game were linked, to test the write-through without one.
    pub pretend_linked: bool,
    /// How many times an edit was written through to a running game.
    pub live_saves: usize,
    /// The documents the live preview saved during this run, each with the text it had before the
    /// first such save: the UI part of the play change set (S10).
    pub live_start: Vec<(String, String)>,
    /// Fit the canvas to the surface on the next frame that knows its size.
    pub fit_pending: bool,
    /// The surface's size in pixels (set by the sync system).
    pub surface: [f32; 2],
    /// The widget under the pointer.
    pub hover: Option<String>,
    /// The state the selected widget is shown in.
    pub preview: PreviewState,
    /// What the sample-data field says.
    pub sample_text: String,
    /// The values it sets.
    pub sample: SampleData,
    /// The style sheets of the project that style the document.
    pub sheets: Vec<Sheet>,
    /// The root's controller.
    pub controller: Controller,
    /// What the controller was read from (a change reads it again).
    pub controller_stamp: String,
    /// The boxes the canvas laid out, in document pixels (set by the sync system).
    pub laid: Vec<Laid>,
    /// The drag in progress.
    pub drag: Option<UiDrag>,
    /// The palette item being dragged.
    pub palette_drag: Option<PaletteItem>,
    /// Where the drag would land.
    pub hint: Option<DropHint>,
    /// The prefabs of the project, for the palette: `(path, name)`.
    pub prefabs: Vec<(String, String)>,
    /// Sections of the side panel the user closed.
    pub closed: std::collections::HashSet<String>,
    /// Counters: the toolbar and palette, the side panels, and the canvas world.
    pub revs: UiRevs,
    /// The distance an anchor keeps from the sides it touches, in pixels.
    pub anchor_margin: f32,
    /// The class selected in the style editor.
    pub style_class: Option<String>,
    /// What the last build of the canvas world was made from.
    pub built: String,
    /// What the sheets, controller and prefabs were last read for.
    pub synced: String,
    /// Counts changes of [`UiEditor::laid`] (the overlays follow it).
    pub laid_rev: u64,
    /// What the side panel was last built from.
    pub panel_key: String,
    /// What the toolbar and palette were last built from.
    pub bar_key: String,
    /// The text the class picker's field holds.
    pub class_text: String,
    /// The name of a method being typed for "create method".
    pub method_text: String,
    /// What the canvas could not draw.
    pub problems: Vec<String>,
}

/// One counter per region.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UiRevs {
    /// The toolbar and the palette.
    pub bar: u64,
    /// The side panels.
    pub panel: u64,
    /// The canvas world: a change builds it again.
    pub canvas: u64,
}

impl Default for UiEditor {
    fn default() -> Self {
        UiEditor {
            canvas: Canvas::default(),
            backdrop: Backdrop::Game,
            safe: false,
            snap: true,
            live: true,
            pretend_linked: false,
            live_saves: 0,
            live_start: Vec::new(),
            fit_pending: true,
            surface: [0.0, 0.0],
            hover: None,
            preview: PreviewState::None,
            sample_text: String::new(),
            sample: SampleData::default(),
            sheets: Vec::new(),
            controller: Controller::default(),
            controller_stamp: String::new(),
            laid: Vec::new(),
            drag: None,
            palette_drag: None,
            hint: None,
            prefabs: Vec::new(),
            closed: Default::default(),
            revs: UiRevs {
                bar: 1,
                panel: 1,
                canvas: 1,
            },
            anchor_margin: 16.0,
            style_class: None,
            built: String::new(),
            synced: String::new(),
            laid_rev: 0,
            panel_key: String::new(),
            bar_key: String::new(),
            class_text: String::new(),
            method_text: String::new(),
            problems: Vec::new(),
        }
    }
}

impl UiEditor {
    /// The sheets as the styling functions take them.
    pub fn sheet_refs(&self) -> Vec<&StyleSheet> {
        self.sheets.iter().map(|s| &s.sheet).collect()
    }

    /// The sheet at `rel`.
    pub fn sheet(&self, rel: &str) -> Option<&Sheet> {
        self.sheets.iter().find(|s| s.rel == rel)
    }

    /// The box of widget `id` in document pixels.
    pub fn rect_of(&self, id: &str) -> Option<Rect> {
        self.laid.iter().find(|l| l.id == id).map(|l| l.rect)
    }

    /// A change that the canvas and the panels must show.
    pub fn touch(&mut self) {
        self.revs.canvas += 1;
        self.revs.panel += 1;
        self.revs.bar += 1;
    }
}

impl Studio {
    /// The document the editor edits: the scene shown, when it is a UI document.
    pub fn ui_doc(&self) -> Option<&str> {
        let rel = self.scene.current.as_deref()?;
        let d = self.session()?.docs().get(rel)?;
        ui_edit::is_ui(d).then_some(rel)
    }

    /// Reads the style sheets and the controller again when their files changed. `true` when anything
    /// the canvas shows did.
    pub fn sync_ui(&mut self) -> bool {
        let Some(s) = &self.session else {
            return false;
        };
        let all: Vec<String> = s
            .with_library(|l| {
                l.files()
                    .iter()
                    .filter(|(_, i)| i.kind == prism_studio_core::kind::kinds::STYLE)
                    .map(|(p, _)| p.clone())
                    .collect()
            })
            .unwrap_or_default();
        let paths = match &self.scene.scene {
            Some(sc) => ui_edit::sheet_paths(sc, &all),
            None => all,
        };
        // `Sheet.rel` is the document key (project-relative), the library lists asset paths
        let text_of = |asset: &str| -> Option<(String, String, String)> {
            let abs = s.asset_abs(asset)?;
            let rel = s.docs().rel_of(&abs).ok()?;
            if let Some(d) = s.docs().get(&rel) {
                return Some((
                    rel.clone(),
                    d.text().to_string(),
                    format!("{rel}:{}", d.revision()),
                ));
            }
            let text = std::fs::read_to_string(&abs).ok()?;
            let stamp = format!("{rel}:disk:{}", text.len());
            Some((rel, text, stamp))
        };
        let mut changed = false;
        let mut sheets = Vec::new();
        for asset in &paths {
            let Some((rel, text, stamp)) = text_of(asset) else {
                continue;
            };
            match self.ui.sheet(&rel) {
                Some(old) if old.stamp == stamp => sheets.push(old.clone()),
                _ => match StyleSheet::read(&text) {
                    Ok(sheet) => {
                        changed = true;
                        sheets.push(Sheet {
                            rel: rel.clone(),
                            sheet,
                            stamp,
                        });
                    }
                    Err(e) => {
                        // a half-edited sheet keeps the last good one
                        if let Some(old) = self.ui.sheet(&rel) {
                            sheets.push(old.clone());
                        }
                        bevy::log::debug!("style sheet {rel}: {e}");
                    }
                },
            }
        }
        if sheets.len() != self.ui.sheets.len() {
            changed = true;
        }
        self.ui.sheets = sheets;
        // the controller
        if let Some((c, stamp)) = self.read_controller()
            && stamp != self.ui.controller_stamp
        {
            self.ui.controller = c;
            self.ui.controller_stamp = stamp;
            changed = true;
        }
        // the prefabs of the project
        let me = self.scene.current.clone();
        let prefabs = self.read_prefabs(me.as_deref());
        if prefabs != self.ui.prefabs {
            self.ui.prefabs = prefabs;
            self.ui.revs.bar += 1;
        }
        if changed {
            self.ui.revs.canvas += 1;
            self.ui.revs.panel += 1;
        }
        changed
    }

    fn read_prefabs(&self, except: Option<&str>) -> Vec<(String, String)> {
        let Some(s) = &self.session else {
            return Vec::new();
        };
        let uis: Vec<String> = s
            .with_library(|l| {
                l.files()
                    .iter()
                    .filter(|(p, i)| {
                        i.kind == prism_studio_core::kind::kinds::UI && Some(p.as_str()) != except
                    })
                    .map(|(p, _)| p.clone())
                    .collect()
            })
            .unwrap_or_default();
        let mut out = Vec::new();
        for rel in uis {
            let text = match s.docs().get(&rel) {
                Some(d) => Some(d.text().to_string()),
                None => s
                    .asset_abs(&rel)
                    .and_then(|a| std::fs::read_to_string(a).ok()),
            };
            if text.is_some_and(|t| ui_edit::is_prefab_text(&t)) {
                let name = PaletteItem::Prefab(rel.clone()).label();
                out.push((rel, name));
            }
        }
        out
    }

    /// The controller of the shown document and what it was read from.
    fn read_controller(&self) -> Option<(Controller, String)> {
        let scene = self.scene.scene.as_ref()?;
        let Some(name) = ui_edit::controller_name(scene) else {
            return Some((Controller::default(), "none".into()));
        };
        let Some(b) = self.scripts.behaviour(&name) else {
            return Some((
                Controller {
                    behaviour: Some(name.clone()),
                    missing: true,
                    ..Controller::default()
                },
                format!("{name}:missing:{}", self.scripts.rev),
            ));
        };
        let file = b.file.clone();
        let text = file.as_ref().and_then(|f| {
            let s = self.session.as_ref()?;
            let from_doc = s
                .docs()
                .rel_of(f)
                .ok()
                .and_then(|r| s.docs().get(&r).map(|d| d.text().to_string()));
            from_doc.or_else(|| std::fs::read_to_string(f).ok())
        });
        let (methods, fields) = text
            .as_deref()
            .map(|t| ui_edit::read_controller(t, &b.short))
            .unwrap_or_default();
        let stamp = format!(
            "{name}:{}:{}:{}",
            self.scripts.rev,
            methods.len(),
            fields.len()
        );
        Some((
            Controller {
                behaviour: Some(name),
                file,
                methods,
                fields,
                missing: false,
            },
            stamp,
        ))
    }

    /// Runs a command of the UI editor.
    pub fn run_ui(&mut self, cmd: UiCmd, fx: &mut Vec<Effect>) {
        self.sync_scene();
        match cmd {
            UiCmd::Preset(i) => {
                if let Some(p) = PRESETS.get(i) {
                    self.ui.canvas = Canvas::sized(p.w, p.h);
                    self.ui.fit_pending = true;
                    self.ui.touch();
                }
            }
            UiCmd::Size(w, h) => {
                self.ui.canvas = Canvas::sized(w, h);
                self.ui.fit_pending = true;
                self.ui.touch();
            }
            UiCmd::Zoom(f) => {
                let at = [self.ui.surface[0] / 2.0, self.ui.surface[1] / 2.0];
                self.ui.canvas.zoom_at(at, f);
                self.ui.revs.bar += 1;
            }
            UiCmd::ZoomTo(z) => {
                let at = [self.ui.surface[0] / 2.0, self.ui.surface[1] / 2.0];
                let f = z / self.ui.canvas.zoom;
                self.ui.canvas.zoom_at(at, f);
                self.ui.revs.bar += 1;
            }
            UiCmd::Fit => {
                self.ui.canvas.fit(self.ui.surface);
                self.ui.revs.bar += 1;
            }
            UiCmd::Pan(d) => self.ui.canvas.pan_by(d),
            UiCmd::Backdrop(b) => {
                self.ui.backdrop = b;
                self.ui.touch();
            }
            UiCmd::ToggleSafe => {
                self.ui.safe = !self.ui.safe;
                self.ui.revs.bar += 1;
            }
            UiCmd::ToggleSnap => {
                self.ui.snap = !self.ui.snap;
                self.ui.revs.bar += 1;
            }
            UiCmd::ToggleLive => {
                self.ui.live = !self.ui.live;
                self.ui.revs.bar += 1;
            }
            UiCmd::Hover(h) => self.ui.hover = h,
            UiCmd::State(s) => {
                self.ui.preview = s;
                self.ui.touch();
            }
            UiCmd::Sample(text) => {
                self.ui.sample = SampleData::parse(&text);
                self.ui.sample_text = text;
                self.ui.revs.canvas += 1;
            }
            UiCmd::ToggleSection(k) => {
                if !self.ui.closed.remove(&k) {
                    self.ui.closed.insert(k);
                }
                self.ui.revs.panel += 1;
            }
            UiCmd::SelectClass(c) => {
                self.ui.style_class = c;
                self.revs.doc += 1;
            }
            UiCmd::OpenStyle(rel) => {
                if let Some(s) = &mut self.session
                    && s.docs_mut().open(&rel).is_ok()
                {
                    self.revs.bar += 1;
                    self.revs.doc += 1;
                    self.settle_view_mode();
                    self.sync_scene();
                }
            }
            UiCmd::SelectMany { ids, extend } => {
                let mut sel = if extend {
                    self.scene.selection.clone()
                } else {
                    Vec::new()
                };
                for id in ids {
                    if !sel.contains(&id) {
                        sel.push(id);
                    }
                }
                if sel != self.scene.selection {
                    self.scene.selection = sel;
                    self.scene.revs.rows += 1;
                    self.scene.revs.details += 1;
                    self.ui.revs.panel += 1;
                    self.ui.revs.bar += 1;
                }
            }
            UiCmd::AddAtSelection(item) => {
                let at = super::view::click_target(self);
                self.edit_ui(UiCmd::Add { item, at }, fx)
            }
            other => self.edit_ui(other, fx),
        }
    }

    /// The commands that change a file.
    fn edit_ui(&mut self, cmd: UiCmd, fx: &mut Vec<Effect>) {
        if self.bound() {
            fx.push(toast_err(
                "Switch the Hierarchy's Source to the document",
                "While the Hierarchy shows the running game, its widgets are the game's: with Source on the document the editor saves each edit and the game reloads it.",
            ));
            return;
        }
        if matches!(
            cmd,
            UiCmd::StyleToken { .. }
                | UiCmd::StyleRemoveToken { .. }
                | UiCmd::StyleProp { .. }
                | UiCmd::StyleRemoveProp { .. }
                | UiCmd::StyleAddClass { .. }
                | UiCmd::StyleRemoveClass { .. }
        ) {
            return self.edit_sheet(cmd, fx);
        }
        let Some(rel) = self.ui_doc().map(str::to_string) else {
            return;
        };
        if let UiCmd::CreateMethod(name) = cmd {
            return self.create_method(&name, fx);
        }
        let resolved: Scene = self.scene.scene.clone().unwrap_or_default();
        let raw: Scene = self.scene.source.clone().unwrap_or_default();
        let sel_ids: Vec<String> = self.scene.selection.clone();
        let laid: Vec<Laid> = self.ui.laid.clone();
        let styled_scene: Scene = {
            let refs = self.ui.sheet_refs();
            ui_edit::styled(&resolved, &refs).0
        };
        let anchor_margin = self.ui.anchor_margin;
        // "the root" of a UI document is its root widget: a second root would be another screen
        let root = ui::root_of(&raw).map(|r| r.id.clone());
        // a widget that takes no children (a Text, a Slider): what is dropped on it goes after it
        let beside = |at: &mut DropAt| {
            let Some(p) = at.parent.clone() else { return };
            let Some(e) = raw.get(&p) else { return };
            if ui_edit::can_hold(e) || e.instance.is_some() {
                return;
            }
            let Some(up) = e.parent.clone() else { return };
            let sibs: Vec<&str> = raw
                .entities
                .iter()
                .filter(|x| x.parent.as_deref() == Some(up.as_str()))
                .map(|x| x.id.as_str())
                .collect();
            let next = sibs
                .iter()
                .position(|i| *i == p)
                .and_then(|k| sibs.get(k + 1))
                .map(|s| s.to_string());
            *at = DropAt {
                parent: Some(up),
                before: next,
            };
        };
        let cmd = match cmd {
            UiCmd::Add { item, mut at } => {
                if at.parent.is_none() {
                    at.parent = root.clone();
                }
                beside(&mut at);
                UiCmd::Add { item, at }
            }
            UiCmd::Move { id, mut at } => {
                if at.parent.is_none() {
                    at.parent = root.clone();
                }
                beside(&mut at);
                UiCmd::Move { id, at }
            }
            other => other,
        };
        // a widget inside a prefab instance is the prefab's: the file only holds overrides
        let plain = |id: &str| raw.get(id).is_some_and(|e| e.instance.is_none());
        // the widgets an edit of the selection reaches: all of them when `id` is one of several
        let chosen = |id: &str| -> Vec<String> {
            if sel_ids.len() > 1 && sel_ids.iter().any(|s| s == id) {
                sel_ids.clone()
            } else {
                vec![id.to_string()]
            }
        };
        let Some(s) = &mut self.session else { return };
        let Some(doc) = s.docs_mut().get_mut(&rel) else {
            return;
        };
        let mut gesture_mid = false;
        let result: Result<Option<String>, SceneOpError> = match cmd {
            UiCmd::Add { item, at } => match item {
                PaletteItem::Widget(k) => {
                    ui_edit::add_widget(doc, k, at.parent.as_deref(), at.place()).map(Some)
                }
                PaletteItem::Prefab(p) => {
                    ui_edit::add_prefab(doc, &p, at.parent.as_deref(), at.place()).map(Some)
                }
            },
            UiCmd::Move { id, at } => {
                prism_studio_core::scene::reparent(doc, &id, at.parent.as_deref(), at.place())
                    .map(|_| None)
            }
            UiCmd::SetProp {
                id,
                key,
                value,
                gesture,
            } => {
                gesture_mid = gesture == Some(false);
                let ids = chosen(&id);
                if !ids.iter().all(|i| plain(i)) {
                    Err(inside_prefab())
                } else {
                    ui_edit::set_prop_many(doc, &ids, &key, &value, gesture).map(|_| None)
                }
            }
            UiCmd::Anchor(a) => {
                let ids = sel_ids.clone();
                if ids.is_empty() {
                    Err(SceneOpError::Refused("Select a widget to anchor".into()))
                } else if !ids.iter().all(|i| plain(i)) {
                    Err(inside_prefab())
                } else {
                    let main = centre_main_axis(&ids, a, &laid, &styled_scene);
                    ui_edit::set_anchor(doc, &ids, a, anchor_margin, &main).map(|_| None)
                }
            }
            UiCmd::Align(to) => {
                match placed(&sel_ids, &laid, &styled_scene)
                    .and_then(|p| ui_edit::align_moves(&p, to))
                {
                    Ok(m) => ui_edit::apply_moves(doc, &m, to.label()).map(|_| None),
                    Err(e) => Err(SceneOpError::Refused(e)),
                }
            }
            UiCmd::Distribute(h) => {
                match placed(&sel_ids, &laid, &styled_scene)
                    .and_then(|p| ui_edit::distribute_moves(&p, h))
                {
                    Ok(m) => ui_edit::apply_moves(
                        doc,
                        &m,
                        if h {
                            "Distribute horizontally"
                        } else {
                            "Distribute vertically"
                        },
                    )
                    .map(|_| None),
                    Err(e) => Err(SceneOpError::Refused(e)),
                }
            }
            UiCmd::Resize {
                id,
                w,
                h,
                axes,
                gesture,
            } => {
                gesture_mid = gesture == Some(false);
                if !plain(&id) {
                    Err(inside_prefab())
                } else {
                    resize(doc, &id, (w, h), axes, gesture).map(|_| None)
                }
            }
            UiCmd::Edge {
                id,
                key,
                edges,
                gesture,
            } => {
                gesture_mid = gesture == Some(false);
                let ids = chosen(&id);
                if !ids.iter().all(|i| plain(i)) {
                    Err(inside_prefab())
                } else {
                    ui_edit::set_prop_many(doc, &ids, &key, &edges.to_style(), gesture)
                        .map(|_| None)
                }
            }
            UiCmd::ResetProp { id, key } => {
                ui_edit::reset_prop_many(doc, &chosen(&id), &key).map(|_| None)
            }
            UiCmd::AddClass { id, class } => {
                let mut cur = resolved
                    .get(&id)
                    .map(ui_edit::classes_of)
                    .unwrap_or_default();
                if !cur.contains(&class) {
                    cur.push(class);
                }
                ui_edit::set_classes(doc, &id, &cur).map(|_| None)
            }
            UiCmd::RemoveClass { id, class } => {
                let mut cur = resolved
                    .get(&id)
                    .map(ui_edit::classes_of)
                    .unwrap_or_default();
                cur.retain(|c| *c != class);
                ui_edit::set_classes(doc, &id, &cur).map(|_| None)
            }
            UiCmd::SetController(name) => set_controller(doc, &raw, &name).map(|_| None),
            UiCmd::SetEvent { id, field, method } => {
                set_event(doc, &resolved, &id, field, &method).map(|_| None)
            }
            _ => Ok(None),
        };
        let revision = doc.revision();
        match result {
            Ok(created) => {
                if gesture_mid {
                    self.scene.own_edit = Some((rel.clone(), revision));
                } else {
                    self.write_through(&rel, fx);
                }
                self.revs.bar += 1;
                self.sync_scene();
                self.sync_ui();
                self.ui.revs.canvas += 1;
                self.ui.revs.bar += 1;
                if !gesture_mid {
                    self.ui.revs.panel += 1;
                    self.scene.revs.details += 1;
                }
                if let Some(id) = created {
                    // the new widget is the selection
                    self.scene.selection = vec![id];
                    self.scene.revs.details += 1;
                    self.scene.revs.rows += 1;
                    self.scene.refresh_rows();
                }
            }
            Err(e) => {
                bevy::log::warn!("ui edit refused: {e}");
                fx.push(toast_err("Could not change the UI", e.to_string()));
            }
        }
    }

    /// An edit of a style sheet (a token or a class).
    fn edit_sheet(&mut self, cmd: UiCmd, fx: &mut Vec<Effect>) {
        let rel = match &cmd {
            UiCmd::StyleToken { sheet, .. }
            | UiCmd::StyleRemoveToken { sheet, .. }
            | UiCmd::StyleProp { sheet, .. }
            | UiCmd::StyleRemoveProp { sheet, .. }
            | UiCmd::StyleAddClass { sheet, .. }
            | UiCmd::StyleRemoveClass { sheet, .. } => sheet.clone(),
            _ => return,
        };
        let Some(s) = &mut self.session else { return };
        // a sheet that is not open opens (its tab shows what the editor changed)
        let was = s.docs().active().map(str::to_string);
        if s.docs().get(&rel).is_none() {
            if s.docs_mut().open(&rel).is_err() {
                fx.push(toast_err("Could not open the style sheet", rel));
                return;
            }
            // the editor stays on the document it is editing (Cmd+S saves that one)
            if let Some(was) = &was {
                s.docs_mut().activate(was);
            }
        }
        let Some(doc) = s.docs_mut().get_mut(&rel) else {
            return;
        };
        let mut mid = false;
        let result = match cmd {
            UiCmd::StyleToken { name, value, .. } => ui_edit::edit_token(doc, &name, &value),
            UiCmd::StyleRemoveToken { name, .. } => ui_edit::remove_token(doc, &name),
            UiCmd::StyleProp {
                class,
                prop,
                value,
                gesture,
                ..
            } => {
                mid = gesture == Some(false);
                ui_edit::edit_class(doc, &class, &prop, &value, gesture)
            }
            UiCmd::StyleRemoveProp { class, prop, .. } => {
                ui_edit::remove_class_prop(doc, &class, &prop)
            }
            UiCmd::StyleAddClass { class, .. } => ui_edit::add_class(doc, &class),
            UiCmd::StyleRemoveClass { class, .. } => ui_edit::remove_class(doc, &class),
            _ => Ok(()),
        };
        match result {
            Ok(()) => {
                if !mid {
                    self.write_through(&rel, fx);
                }
                self.revs.bar += 1;
                self.sync_ui();
                self.ui.revs.canvas += 1;
                self.ui.revs.bar += 1;
                if !mid {
                    self.ui.revs.panel += 1;
                    self.revs.doc += 1;
                }
            }
            Err(e) => fx.push(toast_err("Could not change the style sheet", e.to_string())),
        }
    }

    /// The active document when it is a UI document or a style sheet (what a game reloads).
    pub(crate) fn live_doc(&self) -> Option<String> {
        let s = self.session.as_ref()?;
        let rel = s.docs().active()?;
        let d = s.docs().get(rel)?;
        (ui_edit::is_ui(d) || d.kind() == Some(&prism_studio_core::kind::kinds::STYLE))
            .then(|| rel.to_string())
    }

    /// Live preview: while a game runs the edit is written to the file, which the game reloads
    /// (a UI document or a style sheet is hot-reloaded on the Gobo side).
    pub(crate) fn write_through(&mut self, rel: &str, fx: &mut Vec<Effect>) {
        if self.ui.live && (self.linked() || self.ui.pretend_linked) {
            // the change set remembers what the file was before the game's first write
            if !self.ui.live_start.iter().any(|(r, _)| r == rel)
                && let Some(d) = self.session.as_ref().and_then(|s| s.docs().get(rel))
            {
                self.ui
                    .live_start
                    .push((rel.to_string(), d.saved_text().to_string()));
            }
            if self.save_one(rel, fx, false) {
                self.ui.live_saves += 1;
            }
        }
    }

    /// Adds a stub of the method to the controller's script and opens it at the stub.
    fn create_method(&mut self, name: &str, fx: &mut Vec<Effect>) {
        let name = name.trim().to_string();
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            fx.push(toast_err(
                "Not a method name",
                "A method name is letters, digits and underscores.",
            ));
            return;
        }
        let Some(b) = self
            .ui
            .controller
            .behaviour
            .as_deref()
            .and_then(|n| self.scripts.behaviour(n))
            .cloned()
        else {
            fx.push(toast_err(
                "No controller",
                "Give the root a controller behaviour first.",
            ));
            return;
        };
        let Some(file) = b.file.clone() else { return };
        let Some(s) = &mut self.session else { return };
        let Some(rel) = s.docs().rel_of(&file).ok() else {
            fx.push(toast_err(
                "The script is outside the assets",
                file.display().to_string(),
            ));
            return;
        };
        if s.docs().get(&rel).is_none() && s.docs_mut().open(&rel).is_err() {
            fx.push(toast_err("Could not open the script", rel));
            return;
        }
        let Some(doc) = s.docs_mut().get_mut(&rel) else {
            return;
        };
        let (text, line) = ui_edit::add_method_stub(doc.text(), &b.short, &name);
        match doc.replace_text(&text, &format!("Add method {name}")) {
            Ok(()) => {
                self.revs.bar += 1;
                self.revs.doc += 1;
                self.view.goto = Some((rel.clone(), line, 5));
                self.settle_view_mode();
                self.sync_ui();
                self.ui.revs.panel += 1;
                fx.push(toast_ok(
                    "Method added",
                    format!("{}::{name} is a stub in {rel}", b.short),
                ));
            }
            Err(e) => fx.push(toast_err("Could not edit the script", e.to_string())),
        }
    }
}

fn resize(
    doc: &mut prism_studio_core::document::Document,
    id: &str,
    (w, h): (f32, f32),
    axes: (bool, bool),
    gesture: Option<bool>,
) -> Result<(), SceneOpError> {
    // width and height are two edits: one gesture scope (or one group) keeps the drag one step
    let run = |doc: &mut prism_studio_core::document::Document| {
        // the gesture ends with the last axis
        let first = if axes.1 {
            gesture.map(|_| false)
        } else {
            gesture
        };
        if axes.0 {
            ui_edit::set_prop(doc, id, "width", &ui_edit::Size::px(w).to_style(), first)?;
        }
        if axes.1 {
            ui_edit::set_prop(doc, id, "height", &ui_edit::Size::px(h).to_style(), gesture)?;
        }
        Ok::<(), SceneOpError>(())
    };
    if gesture.is_some() {
        doc.gesture_scope(&format!("ui:{id}"), "Resize", run)
    } else {
        doc.group("Resize", run)
    }
}

/// The selected widgets as the align and distribute tools see them: their boxes on the canvas, where
/// their parents start, and whether the widget is positioned absolutely.
/// `(id, left, top)` in pixels for the widgets a centring anchor cannot centre along the main axis
/// of a flex parent (Taffy centres an absolute child across the parent's direction only).
fn centre_main_axis(
    ids: &[String],
    a: ui_edit::Anchor,
    laid: &[Laid],
    styled: &Scene,
) -> Vec<(String, Option<f32>, Option<f32>)> {
    let Some((col, row)) = a.cell() else {
        return Vec::new();
    };
    let rect = |id: &str| laid.iter().find(|l| l.id == id).map(|l| l.rect);
    let word = |e: &prism_scene::SceneEntity, k: &str| match ui_edit::read_prop(e, k) {
        Some(v) => v.as_str().unwrap_or("").to_lowercase(),
        None => String::new(),
    };
    ids.iter()
        .filter_map(|id| {
            let e = styled.get(id)?;
            let parent = styled.get(e.parent.as_deref()?)?;
            if word(parent, "display") == "grid" {
                return None;
            }
            let (own, pr) = (rect(id)?, rect(&parent.id)?);
            let vertical = word(parent, "direction").starts_with("column");
            let left = (!vertical && col == 1).then(|| (pr.w - own.w) / 2.0);
            let top = (vertical && row == 1).then(|| (pr.h - own.h) / 2.0);
            (left.is_some() || top.is_some()).then(|| (id.clone(), left, top))
        })
        .collect()
}

fn placed(sel: &[String], laid: &[Laid], styled: &Scene) -> Result<Vec<Placed>, String> {
    if sel.len() < 2 {
        return Err("Select two or more widgets".into());
    }
    let rect = |id: &str| laid.iter().find(|l| l.id == id).map(|l| l.rect);
    sel.iter()
        .map(|id| {
            let r = rect(id).ok_or_else(|| format!("`{id}` is not on the canvas"))?;
            let e = styled.get(id);
            let origin = e
                .and_then(|e| e.parent.as_deref())
                .and_then(rect)
                .map_or([0.0, 0.0], |p| [p.x, p.y]);
            let margin = e
                .and_then(|e| ui_edit::read_prop(e, "margin"))
                .and_then(|v| ui_edit::Edges::from_style(&v))
                .map_or([0.0, 0.0], |m| [m.left, m.top]);
            let origin = [origin[0] + margin[0], origin[1] + margin[1]];
            let absolute = e
                .and_then(|e| ui_edit::read_prop(e, "position"))
                .is_some_and(|v| v.as_str() == Some("absolute"));
            let set = |k: &str| {
                e.and_then(|e| ui_edit::read_prop(e, k))
                    .and_then(|v| ui_edit::Size::from_style(&v))
                    .is_some_and(|s| s.mode != ui_edit::SizeMode::Auto)
            };
            let auto = |k: &str| !set(k);
            Ok(Placed {
                id: id.clone(),
                rect: r,
                origin,
                absolute,
                stretch: (
                    set("left") && set("right") && auto("width"),
                    set("top") && set("bottom") && auto("height"),
                ),
            })
        })
        .collect()
}

fn inside_prefab() -> SceneOpError {
    SceneOpError::Refused(
        "this widget is inside a prefab: open the prefab to change it, or override it from the Hierarchy"
            .into(),
    )
}

/// Sets the behaviour on the root (`""` removes it). The root's components other than the controller
/// stay.
fn set_controller(
    doc: &mut prism_studio_core::document::Document,
    raw: &Scene,
    name: &str,
) -> Result<(), SceneOpError> {
    use prism_studio_core::scene;
    let Some(root) = ui::root_of(raw) else {
        return Err(SceneOpError::Refused("the document has no root".into()));
    };
    let id = root.id.clone();
    let old = ui::controller(raw).map(|(t, _)| t.to_string());
    if old.as_deref().unwrap_or("") == name {
        return Ok(());
    }
    doc.group(&format!("Set controller of {}", root.name), |d| {
        if let Some(o) = &old {
            scene::remove_component(d, &id, o)?;
        }
        if !name.is_empty() {
            scene::add_component(d, &id, name, &Value::Unit)?;
        }
        Ok::<(), SceneOpError>(())
    })
}

/// Sets `on_click` or `on_change` of a widget (`""` removes the field).
fn set_event(
    doc: &mut prism_studio_core::document::Document,
    resolved: &Scene,
    id: &str,
    field: EventField,
    method: &str,
) -> Result<(), SceneOpError> {
    use prism_studio_core::scene;
    let Some(e) = resolved.get(id) else {
        return Err(SceneOpError::NoEntity(id.to_string()));
    };
    let has_widget = e.component(ui::UI_WIDGET).is_some();
    let had = e
        .component(ui::UI_WIDGET)
        .and_then(|c| c.value.at(&[field.name()]))
        .is_some();
    if method.is_empty() {
        if had {
            return ui_edit::reset_local(doc, id, ui::UI_WIDGET, &[field.name()]).map(|_| ());
        }
        return Ok(());
    }
    if !has_widget {
        let v = Value::Struct(
            None,
            vec![
                (
                    "kind".into(),
                    Value::Ident(ui::kind_of(e).name().to_string()),
                ),
                (field.name().into(), Value::str(method)),
            ],
        );
        return scene::add_component(doc, id, ui::UI_WIDGET, &v);
    }
    scene::set_field(
        doc,
        id,
        ui::UI_WIDGET,
        &[field.name().to_string()],
        &Value::str(method),
        None,
    )
}

impl From<UiCmd> for StudioCommand {
    fn from(c: UiCmd) -> Self {
        StudioCommand::Ui(c)
    }
}
