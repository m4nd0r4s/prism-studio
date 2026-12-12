//! The scene's state in the Studio, and what the Hierarchy and Details ask of it (session S4).
//!
//! Everything here is plain Rust on top of [`prism_studio_core::scene`]: the **document is the
//! truth**, this module reads the scene from the active document, keeps the selection, the open
//! and closed rows and the search, and turns a [`SceneCmd`] into scene operations. The UI
//! (`scene_ui`) only sends commands and draws what is here, so the behaviour is tested with no
//! window (the tests below, and the scripted check on the real binary).

use std::collections::HashSet;

use bevy::prelude::*;
use prism_scene::spawn::SpawnReport;
use prism_scene::{Row, Scene, Value};
use prism_studio_core::scene::{self as ops, Place, SceneOpError};

use crate::commands::{Effect, toast_err};
use crate::model::Studio;

/// What the Hierarchy and the Details ask for.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneCmd {
    /// Click on a row: select it (`extend`: add or remove, `range`: from the last click).
    Select {
        /// The entity.
        id: String,
        /// `Cmd`/`Ctrl`.
        extend: bool,
        /// `Shift`.
        range: bool,
    },
    /// Clear the selection.
    Deselect,
    /// Open or close a row.
    Toggle(String),
    /// The search text.
    Search(String),
    /// Make an entity (from a preset) under `parent` (`None`: at the root).
    Create {
        /// What kind.
        preset: Preset,
        /// Where; `None` means at the root.
        parent: Option<String>,
    },
    /// Start renaming a row (the row turns into a text field).
    BeginRename(String),
    /// Stop renaming without a change.
    EndRename,
    /// Rename an entity.
    Rename {
        /// The entity.
        id: String,
        /// The new name.
        name: String,
    },
    /// Move an entity.
    Reparent {
        /// The entity.
        id: String,
        /// The new parent (`None`: the root).
        parent: Option<String>,
        /// Where among the siblings.
        place: Place,
    },
    /// Delete the selection and what is under it.
    Delete,
    /// Duplicate the selection.
    Duplicate,
    /// Hide or show an entity.
    SetHidden {
        /// The entity.
        id: String,
        /// Hidden.
        hidden: bool,
    },
    /// Lock or unlock an entity.
    SetLocked {
        /// The entity.
        id: String,
        /// Locked.
        locked: bool,
    },
    /// Add a component to the selected entity.
    AddComponent {
        /// The type path.
        ty: String,
        /// The value it starts with.
        value: Value,
    },
    /// Remove a component from the selected entity.
    RemoveComponent(String),
    /// Set a field of a component of the selected entity (`gesture`: the final flag of a drag).
    SetField {
        /// The entity.
        id: String,
        /// The component's type as written in the file.
        ty: String,
        /// The struct fields down to the value.
        path: Vec<String>,
        /// The new value.
        value: Value,
        /// `Some(is_final)` while a control is dragged.
        gesture: Option<bool>,
    },
    /// Open a scene as the one the Hierarchy shows.
    Show(String),
    /// Open or close a component's section in Details (`"<entity>/<component>"`).
    ToggleSection(String),
    /// The result of a gizmo drag: the new transform of every entity it moved, written as **one**
    /// undo step called `label` (S5).
    SetTransforms {
        /// The undo step's name.
        label: String,
        /// The entities and their new fields.
        edits: Vec<ops::TransformEdit>,
    },
}

/// A kind of entity the Create menu makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// Nothing but a transform.
    Empty,
    /// A box.
    Cube,
    /// A sphere.
    Sphere,
    /// A sun.
    DirectionalLight,
    /// A lamp.
    PointLight,
    /// A camera.
    Camera,
}

impl Preset {
    /// Every preset, in menu order.
    pub const ALL: [Preset; 6] = [
        Preset::Empty,
        Preset::Cube,
        Preset::Sphere,
        Preset::DirectionalLight,
        Preset::PointLight,
        Preset::Camera,
    ];

    /// The menu id.
    pub fn id(self) -> &'static str {
        match self {
            Preset::Empty => "empty",
            Preset::Cube => "cube",
            Preset::Sphere => "sphere",
            Preset::DirectionalLight => "sun",
            Preset::PointLight => "lamp",
            Preset::Camera => "camera",
        }
    }

    /// From a menu id.
    pub fn from_id(id: &str) -> Option<Preset> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }

    /// The name shown, and the new entity's name.
    pub fn label(self) -> &'static str {
        match self {
            Preset::Empty => "Empty",
            Preset::Cube => "Cube",
            Preset::Sphere => "Sphere",
            Preset::DirectionalLight => "Sun",
            Preset::PointLight => "Lamp",
            Preset::Camera => "Camera",
        }
    }

    /// The components it starts with.
    pub fn components(self) -> Vec<prism_scene::ComponentData> {
        use prism_scene::ComponentData;
        let c = |ty: &str, value: Value| ComponentData {
            ty: ty.into(),
            value,
        };
        let mesh = |shape: Value| {
            c(
                "PrimitiveMesh",
                Value::Struct(None, vec![("shape".into(), shape)]),
            )
        };
        match self {
            Preset::Empty => vec![],
            Preset::Cube => vec![mesh(Value::Tuple(
                Some("Cuboid".into()),
                vec![Value::Float(1.0), Value::Float(1.0), Value::Float(1.0)],
            ))],
            Preset::Sphere => vec![mesh(Value::Tuple(
                Some("Sphere".into()),
                vec![Value::Float(0.5)],
            ))],
            Preset::DirectionalLight => vec![c(
                "DirectionalLight",
                Value::Struct(
                    None,
                    vec![("shadow_maps_enabled".into(), Value::Bool(true))],
                ),
            )],
            Preset::PointLight => vec![c("PointLight", Value::Unit)],
            Preset::Camera => vec![c("Camera3d", Value::Unit)],
        }
    }
}

/// The scene the Hierarchy shows and what is selected in it.
#[derive(Default)]
pub struct SceneState {
    /// The scene document being shown (project-relative path).
    pub current: Option<String>,
    /// The scene, read from that document.
    pub scene: Option<Scene>,
    /// Why the document does not read as a scene (it still shows its text).
    pub error: Option<String>,
    /// `(document, revision)` the scene was read at.
    pub(crate) read_at_: Option<(String, u64)>,
    /// The selected entity ids; the last one is the primary (the one Details shows).
    pub selection: Vec<String>,
    /// The selection each other open scene had when it was left (switching scene tabs gives it
    /// back).
    pub remembered: std::collections::HashMap<String, Vec<String>>,
    /// The entities whose children are hidden.
    pub collapsed: HashSet<String>,
    /// The component sections of Details that are closed (`"<entity>/<component>"`).
    pub closed_sections: HashSet<String>,
    /// The search text; with it the rows are a flat list of matches.
    pub query: String,
    /// The rows of the tree (or the matches), in order.
    pub rows: Vec<Row>,
    /// The row being renamed.
    pub renaming: Option<String>,
    /// The entity being dragged.
    pub drag: Option<String>,
    /// The last click, for a range.
    anchor: Option<String>,
    /// Counters: the rows and the header, and the details.
    pub revs: SceneRevs,
    /// The document revision a control of Details produced: not a reason to build Details again
    /// (it would take the control from under the pointer).
    pub own_edit: Option<(String, u64)>,
    /// What the last spawn into the world reported.
    pub spawn: SpawnReport,
    /// `(document, revision)` the world was last spawned at.
    pub spawned_at: Option<(String, u64)>,
    /// How many times the world was spawned: a respawn of the same revision is a new one (the
    /// viewport's tables of entities are keyed on it).
    pub spawn_gen: u64,
}

/// One counter per region of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SceneRevs {
    /// The toolbar and the scene header.
    pub header: u64,
    /// The rows.
    pub rows: u64,
    /// The details of the selection.
    pub details: u64,
}

impl SceneState {
    /// `(document, revision)` the scene was read at.
    pub fn read_at(&self) -> Option<&(String, u64)> {
        self.read_at_.as_ref()
    }

    /// The primary selected id.
    pub fn primary(&self) -> Option<&str> {
        self.selection.last().map(String::as_str)
    }

    /// Whether `id` is selected.
    pub fn is_selected(&self, id: &str) -> bool {
        self.selection.iter().any(|s| s == id)
    }

    /// Rebuilds the rows from the scene, the open rows and the search.
    pub fn refresh_rows(&mut self) {
        self.rows = match &self.scene {
            None => Vec::new(),
            Some(s) if !self.query.trim().is_empty() => s
                .search(&self.query)
                .into_iter()
                .map(|index| Row {
                    index,
                    depth: 0,
                    has_children: false,
                    expanded: false,
                })
                .collect(),
            Some(s) => {
                let closed = &self.collapsed;
                s.rows(&|id| closed.contains(id))
            }
        };
        self.revs.rows += 1;
    }
}

impl Studio {
    /// Keeps the scene state in line with the documents: which scene is shown, its parse, its rows,
    /// the selection. Returns whether anything changed (so the resource is marked changed).
    pub fn sync_scene(&mut self) -> bool {
        let Some(s) = &self.session else {
            if self.scene.current.is_some() {
                self.scene = SceneState::default();
                return true;
            }
            return false;
        };
        // The scene shown: the active document if it is a scene, else the last one shown while it
        // is still open (so opening a material does not empty the Hierarchy).
        let active_scene = s
            .docs()
            .active_doc()
            .filter(|d| ops::is_scene(d))
            .map(|d| d.rel().to_string());
        let next = active_scene.or_else(|| {
            self.scene
                .current
                .clone()
                .filter(|rel| s.docs().get(rel).is_some())
        });
        let mut changed = false;
        if next != self.scene.current {
            let left = std::mem::take(&mut self.scene.selection);
            if let Some(old) = &self.scene.current {
                self.scene.remembered.insert(old.clone(), left);
            }
            self.scene.current = next.clone();
            self.scene.selection = next
                .as_ref()
                .and_then(|n| self.scene.remembered.get(n).cloned())
                .unwrap_or_default();
            self.scene.collapsed.clear();
            self.scene.renaming = None;
            self.scene.read_at_ = None;
            self.scene.own_edit = None;
            changed = true;
        }
        let Some(rel) = next else {
            if self.scene.scene.take().is_some() {
                changed = true;
            }
            return changed;
        };
        let Some(doc) = s.docs().get(&rel) else {
            return changed;
        };
        let at = (rel.clone(), doc.revision());
        if self.scene.read_at_.as_ref() == Some(&at) {
            return changed;
        }
        match ops::read(doc) {
            Ok(scene) => {
                self.scene.scene = Some(scene);
                self.scene.error = None;
            }
            Err(e) => {
                // A half-edited text keeps the last good scene on screen and says why.
                self.scene.error = Some(e.to_string());
                if self.scene.scene.is_none() {
                    self.scene.scene = None;
                }
            }
        }
        self.scene.read_at_ = Some(at.clone());
        let own = self.scene.own_edit.as_ref() == Some(&at);
        if let Some(sc) = &self.scene.scene {
            let ids: HashSet<&str> = sc.entities.iter().map(|e| e.id.as_str()).collect();
            let before = self.scene.selection.len();
            self.scene.selection.retain(|i| ids.contains(i.as_str()));
            if self.scene.selection.len() != before {
                self.scene.revs.details += 1;
            }
        }
        self.scene.refresh_rows();
        self.scene.revs.header += 1;
        if !own {
            self.scene.revs.details += 1;
        }
        true
    }

    fn scene_doc_error(&self) -> Option<String> {
        self.scene.error.clone()
    }

    /// Applies a scene command.
    pub fn run_scene(&mut self, cmd: SceneCmd, fx: &mut Vec<Effect>) {
        self.sync_scene();
        use SceneCmd as C;
        match cmd {
            C::Select { id, extend, range } => self.select(&id, extend, range),
            C::Deselect => {
                if !self.scene.selection.is_empty() {
                    self.scene.selection.clear();
                    self.scene.revs.rows += 1;
                    self.scene.revs.details += 1;
                }
            }
            C::Toggle(id) => {
                if !self.scene.collapsed.remove(&id) {
                    self.scene.collapsed.insert(id);
                }
                self.scene.refresh_rows();
            }
            C::Search(q) => {
                self.scene.query = q;
                self.scene.refresh_rows();
            }
            C::ToggleSection(key) => {
                if !self.scene.closed_sections.remove(&key) {
                    self.scene.closed_sections.insert(key);
                }
                self.scene.revs.details += 1;
            }
            C::BeginRename(id) => {
                self.scene.renaming = Some(id);
                self.scene.revs.rows += 1;
            }
            C::EndRename => {
                if self.scene.renaming.take().is_some() {
                    self.scene.revs.rows += 1;
                }
            }
            C::Show(rel) => {
                if let Some(s) = &mut self.session
                    && s.docs_mut().open(&rel).is_ok()
                {
                    self.revs.bar += 1;
                    self.revs.doc += 1;
                    self.sync_scene();
                }
            }
            other => self.edit_scene(other, fx),
        }
    }

    fn select(&mut self, id: &str, extend: bool, range: bool) {
        let Some(scene) = &self.scene.scene else {
            return;
        };
        if scene.get(id).is_none() {
            return;
        }
        let sel = &mut self.scene.selection;
        if range && let Some(anchor) = self.scene.anchor.clone() {
            let pos = |x: &str| {
                self.scene
                    .rows
                    .iter()
                    .position(|r| scene.entities[r.index].id == x)
            };
            if let (Some(a), Some(b)) = (pos(&anchor), pos(id)) {
                let (lo, hi) = (a.min(b), a.max(b));
                *sel = self.scene.rows[lo..=hi]
                    .iter()
                    .map(|r| scene.entities[r.index].id.clone())
                    .collect();
                // The one that was clicked is the primary.
                sel.retain(|s| s != id);
                sel.push(id.to_string());
            }
        } else if extend {
            if let Some(i) = sel.iter().position(|s| s == id) {
                sel.remove(i);
            } else {
                sel.push(id.to_string());
            }
            self.scene.anchor = Some(id.to_string());
        } else {
            *sel = vec![id.to_string()];
            self.scene.anchor = Some(id.to_string());
        }
        self.scene.revs.rows += 1;
        self.scene.revs.details += 1;
        self.scene.renaming = None;
    }

    /// The scene operations that change the document.
    fn edit_scene(&mut self, cmd: SceneCmd, fx: &mut Vec<Effect>) {
        use SceneCmd as C;
        let Some(rel) = self.scene.current.clone() else {
            return;
        };
        let selection = self.scene.selection.clone();
        let primary = self.scene.primary().map(str::to_string);
        let Some(s) = &mut self.session else { return };
        let Some(doc) = s.docs_mut().get_mut(&rel) else {
            return;
        };
        let mut select_after: Option<Vec<String>> = None;
        let mut structural = true;
        let mut own_edit = false;
        let result: Result<(), SceneOpError> = match cmd {
            C::Create { preset, parent } => {
                ops::create_entity(doc, preset.label(), parent.as_deref(), preset.components()).map(
                    |id| {
                        select_after = Some(vec![id.clone()]);
                        // The parent must be open to show the new row.
                        if let Some(p) = &parent {
                            self.scene.collapsed.remove(p);
                        }
                        self.scene.renaming = Some(id);
                    },
                )
            }
            C::Rename { id, name } => {
                self.scene.renaming = None;
                if name.trim().is_empty() {
                    Ok(())
                } else {
                    ops::rename(doc, &id, name.trim())
                }
            }
            C::Reparent { id, parent, place } => ops::reparent(doc, &id, parent.as_deref(), place),
            C::Delete => ops::delete(doc, &selection).map(|_| select_after = Some(vec![])),
            C::Duplicate => {
                let mut last = Ok(());
                let mut made = Vec::new();
                for id in &selection {
                    match ops::duplicate(doc, id) {
                        Ok(n) => made.push(n),
                        Err(e) => {
                            last = Err(e);
                            break;
                        }
                    }
                }
                select_after = Some(made);
                last
            }
            C::SetHidden { id, hidden } => {
                structural = false;
                ops::set_hidden(doc, &id, hidden)
            }
            C::SetLocked { id, locked } => {
                structural = false;
                ops::set_locked(doc, &id, locked)
            }
            C::AddComponent { ty, value } => match primary.as_deref() {
                Some(id) => ops::add_component(doc, id, &ty, &value),
                None => Ok(()),
            },
            C::RemoveComponent(ty) => match primary.as_deref() {
                Some(id) => ops::remove_component(doc, id, &ty),
                None => Ok(()),
            },
            C::SetField {
                id,
                ty,
                path,
                value,
                gesture,
            } => {
                structural = false;
                own_edit = true;
                ops::set_field(doc, &id, &ty, &path, &value, gesture)
            }
            C::SetTransforms { label, edits } => {
                structural = false;
                ops::set_transforms(doc, &label, &edits)
            }
            _ => Ok(()),
        };
        let revision = doc.revision();
        match result {
            Ok(()) => {
                if own_edit {
                    self.scene.own_edit = Some((rel.clone(), revision));
                }
                if let Some(sel) = select_after {
                    self.scene.selection = sel;
                    self.scene.anchor = self.scene.selection.last().cloned();
                    self.scene.revs.details += 1;
                }
                self.revs.bar += 1;
                self.sync_scene();
                if structural {
                    self.scene.revs.details += 1;
                }
            }
            Err(e) => {
                warn!("scene edit refused: {e}");
                fx.push(toast_err("Could not change the scene", e.to_string()));
            }
        }
        let _ = self.scene_doc_error();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::StudioCommand;
    use prism_studio_core::Waker;
    use std::fs;

    const SCENE: &str = "(\n    version: 1,\n    role: Level,\n    name: \"Hall\",\n    entities: [\n        ( id: \"room\", name: \"Room\" ),\n        ( id: \"lamp\", name: \"Lamp\", parent: \"room\", components: { \"PointLight\": ( intensity: 800.0 ) } ),\n        ( id: \"box\", name: \"Box\", parent: \"room\" ),\n        ( id: \"far\", name: \"Far\" ),\n    ],\n)\n";

    fn rig() -> (tempfile::TempDir, Studio) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("demo");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("assets/scenes")).unwrap();
        fs::write(
            root.join("Prism.toml"),
            "format = 1\n[project]\nname = \"demo\"\nprism = \"0.9\"\nbevy = \"0.20\"\n",
        )
        .unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[workspace]\n",
        )
        .unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(root.join("assets/scenes/hall.scene.ron"), SCENE).unwrap();
        let mut s = Studio::new(Some(dir.path().join("config")), Waker::new(|| {}));
        let mut fx = Vec::new();
        s.run(StudioCommand::OpenProject(root), &mut fx);
        let t = std::time::Instant::now();
        while s.opening.is_some() {
            assert!(t.elapsed().as_secs() < 30);
            s.poll(&mut fx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        s.run(
            StudioCommand::OpenDocument {
                rel: "assets/scenes/hall.scene.ron".into(),
                line: None,
            },
            &mut fx,
        );
        (dir, s)
    }

    #[test]
    fn scene_tabs_keep_their_selection_and_a_scene_opens_in_its_viewport() {
        use crate::model::ViewMode;
        let (dir, mut s) = rig();
        let root = dir.path().join("demo");
        assert_eq!(
            s.view.mode,
            ViewMode::Viewport,
            "a scene opens in its viewport"
        );
        go(
            &mut s,
            SceneCmd::Select {
                id: "lamp".into(),
                extend: false,
                range: false,
            },
        );
        fs::write(
            root.join("assets/scenes/yard.scene.ron"),
            "( version: 1, role: Level, name: \"Yard\", entities: [ ( id: \"tower\", name: \"Tower\" ) ] )",
        )
        .unwrap();
        let mut fx = Vec::new();
        s.run(
            StudioCommand::OpenDocument {
                rel: "assets/scenes/yard.scene.ron".into(),
                line: None,
            },
            &mut fx,
        );
        s.sync_scene();
        assert_eq!(
            s.scene.current.as_deref(),
            Some("assets/scenes/yard.scene.ron")
        );
        assert!(
            s.scene.selection.is_empty(),
            "the other scene starts with none"
        );
        go(
            &mut s,
            SceneCmd::Select {
                id: "tower".into(),
                extend: false,
                range: false,
            },
        );
        s.run(
            StudioCommand::ActivateDocument("assets/scenes/hall.scene.ron".into()),
            &mut fx,
        );
        s.sync_scene();
        assert_eq!(
            s.scene.selection,
            ["lamp"],
            "back on the first tab, its selection is back"
        );
        s.run(
            StudioCommand::ActivateDocument("assets/scenes/yard.scene.ron".into()),
            &mut fx,
        );
        s.sync_scene();
        assert_eq!(s.scene.selection, ["tower"]);
        // A document that is not a scene has no viewport.
        fs::write(root.join("assets/notes.txt"), "hi").unwrap();
        s.run(
            StudioCommand::OpenDocument {
                rel: "assets/notes.txt".into(),
                line: None,
            },
            &mut fx,
        );
        assert_ne!(s.view.mode, ViewMode::Viewport);
    }

    fn go(s: &mut Studio, c: SceneCmd) -> Vec<Effect> {
        let mut fx = Vec::new();
        s.run_scene(c, &mut fx);
        fx
    }

    fn rows(s: &Studio) -> Vec<String> {
        let sc = s.scene.scene.as_ref().unwrap();
        s.scene
            .rows
            .iter()
            .map(|r| format!("{}{}", " ".repeat(r.depth), sc.entities[r.index].id))
            .collect()
    }

    #[test]
    fn the_active_scene_document_is_the_scene_shown() {
        let (_d, mut s) = rig();
        s.sync_scene();
        assert_eq!(
            s.scene.current.as_deref(),
            Some("assets/scenes/hall.scene.ron")
        );
        assert_eq!(rows(&s), ["room", " lamp", " box", "far"]);
        // Opening something that is not a scene keeps the scene on screen.
        let mut fx = Vec::new();
        s.run(
            StudioCommand::OpenDocument {
                rel: "src/main.rs".into(),
                line: None,
            },
            &mut fx,
        );
        s.sync_scene();
        assert_eq!(
            s.scene.current.as_deref(),
            Some("assets/scenes/hall.scene.ron")
        );
        // Closing the scene empties it.
        s.run(
            StudioCommand::CloseDocument(Some("assets/scenes/hall.scene.ron".into())),
            &mut fx,
        );
        s.sync_scene();
        assert!(s.scene.current.is_none() && s.scene.scene.is_none());
    }

    #[test]
    fn select_extend_range_toggle_and_search() {
        let (_d, mut s) = rig();
        go(
            &mut s,
            SceneCmd::Select {
                id: "lamp".into(),
                extend: false,
                range: false,
            },
        );
        assert_eq!(s.scene.selection, ["lamp"]);
        go(
            &mut s,
            SceneCmd::Select {
                id: "far".into(),
                extend: true,
                range: false,
            },
        );
        assert_eq!(s.scene.selection, ["lamp", "far"]);
        assert_eq!(s.scene.primary(), Some("far"));
        go(
            &mut s,
            SceneCmd::Select {
                id: "far".into(),
                extend: true,
                range: false,
            },
        );
        assert_eq!(s.scene.selection, ["lamp"]);
        go(
            &mut s,
            SceneCmd::Select {
                id: "room".into(),
                extend: false,
                range: false,
            },
        );
        go(
            &mut s,
            SceneCmd::Select {
                id: "far".into(),
                extend: false,
                range: true,
            },
        );
        assert_eq!(s.scene.selection, ["room", "lamp", "box", "far"]);
        // Collapse hides the children; a selection that is no longer in the scene goes.
        go(&mut s, SceneCmd::Toggle("room".into()));
        assert_eq!(rows(&s), ["room", "far"]);
        go(&mut s, SceneCmd::Toggle("room".into()));
        go(&mut s, SceneCmd::Search("point".into()));
        assert_eq!(rows(&s), ["lamp"]);
        go(&mut s, SceneCmd::Search(String::new()));
        assert_eq!(rows(&s).len(), 4);
    }

    #[test]
    fn create_rename_reparent_delete_duplicate_and_undo() {
        let (_d, mut s) = rig();
        go(
            &mut s,
            SceneCmd::Select {
                id: "room".into(),
                extend: false,
                range: false,
            },
        );
        go(
            &mut s,
            SceneCmd::Create {
                preset: Preset::Cube,
                parent: Some("room".into()),
            },
        );
        // Under the entity it was asked for, selected and being renamed.
        assert_eq!(s.scene.selection, ["cube"]);
        assert_eq!(s.scene.renaming.as_deref(), Some("cube"));
        assert_eq!(rows(&s), ["room", " lamp", " box", " cube", "far"]);
        go(
            &mut s,
            SceneCmd::Rename {
                id: "cube".into(),
                name: "Crate".into(),
            },
        );
        assert_eq!(s.scene.renaming, None);
        assert_eq!(
            s.scene.scene.as_ref().unwrap().get("cube").unwrap().name,
            "Crate"
        );
        go(
            &mut s,
            SceneCmd::Reparent {
                id: "cube".into(),
                parent: Some("far".into()),
                place: Place::Last,
            },
        );
        assert_eq!(rows(&s), ["room", " lamp", " box", "far", " cube"]);
        go(&mut s, SceneCmd::Duplicate);
        assert_eq!(rows(&s).len(), 6);
        go(
            &mut s,
            SceneCmd::Select {
                id: "room".into(),
                extend: false,
                range: false,
            },
        );
        go(&mut s, SceneCmd::Delete);
        assert_eq!(rows(&s), ["far", " cube", " crate_copy"]);
        assert!(s.scene.selection.is_empty());
        // Everything is on the document's own undo stack.
        let mut fx = Vec::new();
        while s.session.as_mut().unwrap().docs_mut().undo_active() {}
        s.run(StudioCommand::Undo, &mut fx);
        s.sync_scene();
        assert_eq!(rows(&s), ["room", " lamp", " box", "far"]);
    }

    #[test]
    fn set_field_marks_its_own_edit_and_a_refused_edit_says_so() {
        let (_d, mut s) = rig();
        go(
            &mut s,
            SceneCmd::Select {
                id: "lamp".into(),
                extend: false,
                range: false,
            },
        );
        let details = s.scene.revs.details;
        go(
            &mut s,
            SceneCmd::SetField {
                id: "lamp".into(),
                ty: "PointLight".into(),
                path: vec!["intensity".into()],
                value: Value::Float(900.0),
                gesture: Some(false),
            },
        );
        let sc = s.scene.scene.as_ref().unwrap();
        assert_eq!(
            sc.get("lamp")
                .unwrap()
                .component("PointLight")
                .unwrap()
                .value
                .field("intensity"),
            Some(&Value::Float(900.0))
        );
        assert_eq!(
            s.scene.revs.details, details,
            "a drag does not rebuild Details"
        );
        // Undo from outside does.
        let mut fx = Vec::new();
        s.run(StudioCommand::Undo, &mut fx);
        s.sync_scene();
        assert!(s.scene.revs.details > details);
        // A refused edit: no such entity.
        let fx = go(
            &mut s,
            SceneCmd::Rename {
                id: "nope".into(),
                name: "x".into(),
            },
        );
        assert!(fx.iter().any(|e| matches!(e, Effect::Toast(_))));
    }

    #[test]
    fn a_text_that_does_not_parse_keeps_the_last_good_scene() {
        let (_d, mut s) = rig();
        s.sync_scene();
        let rel = "assets/scenes/hall.scene.ron";
        let doc = s.session.as_mut().unwrap().docs_mut().get_mut(rel).unwrap();
        // Valid RON, not a scene: the shape error is shown, the old scene stays.
        doc.replace_text("( entities: 3 )", "break").unwrap();
        s.sync_scene();
        assert!(s.scene.error.is_some());
        assert_eq!(rows(&s).len(), 4);
        let doc = s.session.as_mut().unwrap().docs_mut().get_mut(rel).unwrap();
        doc.replace_text(SCENE, "fix").unwrap();
        s.sync_scene();
        assert!(s.scene.error.is_none());
    }
}
