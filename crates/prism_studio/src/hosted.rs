//! Prism's panels hosted as file-first documents (session S6).
//!
//! The Studio's **document is the truth**; Prism's Materials, Nodes (graph workspace) and VFX
//! panels edit the *assets* the Edit World loaded from it. This module is the bridge, and it runs
//! in both directions once a frame ([`sync`]):
//!
//! ```text
//!  document text ──(project_assets overlay)──▶ AssetServer ──▶ Assets<DynamicSurfaceMaterial> ──▶ Prism's panel
//!        ▲                                                                                              │ an edit
//!        │ replace_text: one undo step, the dirty dot                              save-back (Prism's own, comments kept)
//!        └──────────────── DocStore.write ◀─────────────────── debounce (150 ms) ◀──────────────────────┘
//! ```
//!
//! * **Opening** a `.mat.ron` with `shader:` or `graph:`, a `.pgraph` or a `.vfx.ron` loads the
//!   asset in the Edit World from the document's text (not the file) and selects it in its panel:
//!   Materials, Nodes or VFX. A `.mat.ron` with `type:` names a Rust material the Studio does not
//!   have; it keeps the generic view and says so.
//! * **An edit in the panel** (a drag, a typed number, a node moved) is committed to the document
//!   when it has been quiet for [`QUIET`]: Prism's own save-back (`save_material`, `save_vfx`,
//!   `NodesPanelCommand::Save`) runs with [`DocStore`](crate::project_assets::DocStore) as its
//!   store, so the text that lands in the document is what Prism would have written to the file:
//!   one changed line, comments kept. A drag is one document step, however long.
//! * **A change that does not come from the panel** (the Studio's undo and redo, an external
//!   change that reloaded the document, the generic view, the text view) makes the asset load
//!   again from the new text (`AssetServer::reload`); the panel shows the new values.
//! * **Save** is the document's: the file is written once, atomically, by the document manager.
//!   The game's own watcher reloads it when it is playing (S7 confirms the reload).
//!
//! Prism's own undo stack (`Cmd+Z` on its page, its History tab) keeps working for the edits made
//! in its panel; each undo is one more edit of the text. The document's stack, which the Studio's
//! Document page and its History tab show through the shell's host undo scope, has every step of
//! both origins, labelled.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::asset::{LoadState, UntypedAssetId, UntypedHandle};
use bevy::prelude::*;
use bevy_prism::asset::{DynamicSurfaceMaterial, MatSaveStore, save_material};
use bevy_prism::inspector::{InspectorUiCommand, Panel};
use bevy_prism::inspector_core::graph::RescanPgraph;
use bevy_prism::inspector_core::{
    GraphEditor, InspectorCommand, InspectorModel, NodesPanelCommand,
};
use bevy_prism::vfx::{Vfx, VfxPlayer};
use prism_doc::Path as DocPath;
use prism_studio_core::document::Document;
use prism_studio_core::kind::kinds;

use crate::StudioCommand;
use crate::model::Studio;
use crate::project_assets::{self, DocStore, ProjectFiles};

/// How long an edit must have been quiet before it is committed to the document: a drag is one
/// step, not one per frame.
pub const QUIET: Duration = Duration::from_millis(150);

/// The kinds of document a Prism panel hosts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HostKind {
    /// A `.mat.ron` that declares its own layout (`shader:` or `graph:`): the Materials panel.
    Material,
    /// A `.pgraph`: the Nodes panel's workspace.
    Graph,
    /// A `.vfx.ron`: the VFX panel.
    Vfx,
}

impl HostKind {
    /// The panel that edits it.
    pub fn panel(self) -> Panel {
        match self {
            HostKind::Material => Panel::Materials,
            HostKind::Graph => Panel::Nodes,
            HostKind::Vfx => Panel::Vfx,
        }
    }

    /// What the panel is called on screen.
    pub fn panel_name(self) -> &'static str {
        match self {
            HostKind::Material => "Materials",
            HostKind::Graph => "Nodes",
            HostKind::Vfx => "VFX",
        }
    }
}

/// Whether a `.mat.ron` with these top-level keys is a dynamic material: it declares its own layout
/// (`shader:` or `graph:`), or it is a **variant** (`parent:`) of one and says no `type:` of its own.
/// (Volley's shard variants are `( parent: "materials/shard.mat.ron", params: (..) )`: they were
/// refused as "naming a Rust type" until the game's own files met this.) A `type:` material is a
/// Rust type the Studio does not have.
fn dynamic_material(has: impl Fn(&str) -> bool) -> bool {
    has("shader") || has("graph") || (has("parent") && !has("type"))
}

/// Which panel hosts `doc`, if any. A `.mat.ron` is hosted when it is a dynamic material (see
/// [`dynamic_material`]).
pub fn host_kind(doc: &Document) -> Option<HostKind> {
    let kind = doc.kind()?;
    if *kind == kinds::MATERIAL {
        let ron = doc.ron()?;
        let has = |name: &str| {
            name.parse::<DocPath>()
                .map(|p| ron.contains(&p))
                .unwrap_or(false)
        };
        return dynamic_material(has).then_some(HostKind::Material);
    }
    if *kind == kinds::SHADER_GRAPH {
        return Some(HostKind::Graph);
    }
    if *kind == kinds::VFX {
        return Some(HostKind::Vfx);
    }
    None
}

/// Why a document is not hosted though its kind has a panel: the line the document view shows.
pub fn why_not_hosted(doc: &Document) -> Option<&'static str> {
    let kind = doc.kind()?;
    (*kind == kinds::MATERIAL && host_kind(doc).is_none()).then_some(
        "This material names a Rust type (`type:`) that the Studio does not have, so no panel can \
         edit it here. A material with `shader:` or `graph:`, or a variant (`parent:`) of one, opens in the \
         Materials panel.",
    )
}

/// What the document view says about a hosted document.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct HostedInfo {
    /// The panel that edits it.
    pub kind: Option<HostKind>,
    /// The asset has loaded in the Edit World.
    pub loaded: bool,
    /// Why it did not.
    pub error: Option<String>,
    /// How many times an edit of the panel was committed to the document.
    pub commits: u32,
    /// How many times the asset loaded again from a change of the document.
    pub reloads: u32,
}

#[derive(Debug)]
struct Entry {
    kind: HostKind,
    /// The asset path (`materials/rock.mat.ron`).
    asset: String,
    handle: Option<UntypedHandle>,
    /// The vfx's player in the Edit World.
    player: Option<Entity>,
    /// The document revision the asset is in step with.
    seen: u64,
    /// The revision the last commit produced (a change of the document with that revision came
    /// from the panel: the asset is already right).
    committed: u64,
    /// What the panel's unsaved state looked like and since when.
    quiet: Option<(String, Instant)>,
    info: HostedInfo,
}

/// What is hosted now and what to select once it has loaded.
#[derive(Resource, Default)]
pub struct Hosted {
    project: Option<PathBuf>,
    entries: HashMap<String, Entry>,
    /// The active document the panel was last pointed at.
    focused: Option<String>,
    /// Pointed at, waiting for the asset to load.
    pending: Option<String>,
    /// The packages the `pkg` source serves now (K1).
    packages: Vec<(String, PathBuf)>,
}

impl Hosted {
    /// What is known of the hosted document `rel`.
    pub fn info(&self, rel: &str) -> Option<&HostedInfo> {
        self.entries.get(rel).map(|e| &e.info)
    }

    /// The asset of a hosted material.
    pub fn material_id(&self, rel: &str) -> Option<UntypedAssetId> {
        let e = self.entries.get(rel)?;
        (e.kind == HostKind::Material)
            .then(|| e.handle.as_ref().map(|h| h.id()))
            .flatten()
    }

    /// The hosted documents, by their project-relative path.
    pub fn docs(&self) -> impl Iterator<Item = (&str, HostKind)> {
        self.entries.iter().map(|(k, e)| (k.as_str(), e.kind))
    }

    /// The asset path of a hosted document.
    pub fn asset_of(&self, rel: &str) -> Option<&str> {
        self.entries.get(rel).map(|e| e.asset.as_str())
    }

    /// Points the panel at `rel` once it has loaded (the next frame that can).
    pub fn focus(&mut self, rel: &str) {
        self.focused = None;
        self.pending = Some(rel.to_string());
    }
}

/// The marker of the entity a hosted VFX plays on.
#[derive(Component, Debug)]
pub struct HostedPreview(pub String);

/// A document, as far as the bridge needs it.
struct DocSnap {
    rel: String,
    kind: HostKind,
    asset: String,
    revision: u64,
    text: String,
}

struct Snapshot {
    roots: Vec<PathBuf>,
    /// The installed packages' assets folders, by id.
    packages: Vec<(String, PathBuf)>,
    root: PathBuf,
    docs: Vec<DocSnap>,
    active: Option<String>,
}

/// The asset path of `rel` under the asset roots.
pub fn asset_path(roots: &[PathBuf], project_root: &Path, rel: &str) -> Option<String> {
    let abs = project_root.join(rel);
    roots
        .iter()
        .find_map(|r| abs.strip_prefix(r).ok())
        .map(project_assets::key)
}

fn snapshot(studio: &Studio) -> Option<Snapshot> {
    let s = studio.session()?;
    let roots: Vec<PathBuf> = s
        .project()
        .asset_roots()
        .into_iter()
        .filter(|r| r.only.is_none() && r.package.is_none())
        .map(|r| r.path)
        .collect();
    let packages: Vec<(String, PathBuf)> = s
        .project()
        .asset_roots()
        .into_iter()
        .filter_map(|r| {
            let p = r.package?;
            (p.prefix == format!("pkg://{}", p.id)).then_some((p.id, r.path))
        })
        .collect();
    let root = s.root().to_path_buf();
    let docs = s
        .docs()
        .iter()
        .filter_map(|d| {
            let kind = host_kind(d)?;
            let asset = asset_path(&roots, &root, d.rel())?;
            Some(DocSnap {
                rel: d.rel().to_string(),
                kind,
                asset,
                revision: d.revision(),
                text: d.text().to_string(),
            })
        })
        .collect();
    Some(Snapshot {
        roots,
        packages,
        root,
        docs,
        active: s.docs().active().map(str::to_string),
    })
}

/// The bridge, once a frame, after the Studio's commands.
pub fn sync(world: &mut World) {
    let snap = snapshot(world.resource::<Studio>());
    let files = world.resource::<ProjectFiles>().clone();
    let mut hosted = world.remove_resource::<Hosted>().unwrap_or_default();
    run(world, &mut hosted, &files, snap);
    world.insert_resource(hosted);
}

fn run(world: &mut World, h: &mut Hosted, files: &ProjectFiles, snap: Option<Snapshot>) {
    let Some(snap) = snap else {
        if h.project.take().is_some() {
            close_all(world, h, files);
            files.set_roots(Vec::new());
            world
                .resource::<prism_pkg_source::PkgSource>()
                .set(Vec::new());
            h.packages.clear();
        }
        return;
    };
    // Packages installed, removed or updated: the `pkg` source follows (a loaded asset of a
    // package that changed is read again by the Studio's reload list).
    if h.packages != snap.packages {
        world
            .resource::<prism_pkg_source::PkgSource>()
            .set(snap.packages.clone());
        h.packages = snap.packages.clone();
    }
    // A project opened or changed: point the Edit World's files at it.
    if h.project.as_deref() != Some(snap.root.as_path()) {
        close_all(world, h, files);
        files.set_roots(snap.roots.clone());
        world.insert_resource(MatSaveStore(Arc::new(DocStore(files.clone()))));
        world.write_message(RescanPgraph);
        h.project = Some(snap.root.clone());
    }

    // Closed documents go; new ones come.
    let gone: Vec<String> = h
        .entries
        .keys()
        .filter(|k| !snap.docs.iter().any(|d| &d.rel == *k))
        .cloned()
        .collect();
    for rel in gone {
        if let Some(e) = h.entries.remove(&rel) {
            close_entry(world, files, &e);
        }
    }
    for d in &snap.docs {
        if !h.entries.contains_key(&d.rel) {
            let e = open_entry(world, files, d);
            h.entries.insert(d.rel.clone(), e);
        }
    }

    // A change of the document that the panel did not make: load the asset again.
    for d in &snap.docs {
        let Some(e) = h.entries.get_mut(&d.rel) else {
            continue;
        };
        if d.revision == e.seen {
            continue;
        }
        e.seen = d.revision;
        if d.revision == e.committed {
            continue;
        }
        if files.set_text(&e.asset, &d.text) {
            reload_entry(world, e);
            e.info.reloads += 1;
        }
    }

    reload_changed_files(world, h, &snap);
    commit_written(world, h, files);
    commit_quiet(world, h);
    update_info(world, h);
    focus(world, h, &snap);
}

/// A file saved or changed on disk that the Edit World may have loaded (a shader a material
/// imports, a texture, a graph a material uses) is read again. Asking for one that is not loaded
/// does nothing. A hosted document is not asked: its text is the overlay, and a change of it is
/// handled by its revision.
fn reload_changed_files(world: &mut World, h: &Hosted, snap: &Snapshot) {
    let paths: Vec<String> = {
        let mut studio = world.resource_mut::<Studio>();
        if studio.reload_assets.is_empty() {
            return;
        }
        std::mem::take(&mut studio.bypass_change_detection().reload_assets)
    };
    let server = world.resource::<AssetServer>().clone();
    for p in paths {
        let candidates = [Some(p.clone()), asset_path(&snap.roots, &snap.root, &p)];
        for a in candidates.into_iter().flatten() {
            if h.entries.values().any(|e| e.asset == a) {
                continue;
            }
            server.reload(a);
        }
    }
}

fn close_all(world: &mut World, h: &mut Hosted, files: &ProjectFiles) {
    for (_, e) in h.entries.drain() {
        close_entry(world, files, &e);
    }
    h.focused = None;
    h.pending = None;
}

fn close_entry(world: &mut World, files: &ProjectFiles, e: &Entry) {
    files.clear_text(&e.asset);
    if e.kind == HostKind::Graph {
        world.write_message(NodesPanelCommand::Close {
            path: e.asset.clone(),
        });
    }
    if let Some(p) = e.player
        && let Ok(ent) = world.get_entity_mut(p)
    {
        ent.despawn();
    }
}

fn open_entry(world: &mut World, files: &ProjectFiles, d: &DocSnap) -> Entry {
    files.set_text(&d.asset, &d.text);
    let server = world.resource::<AssetServer>().clone();
    let handle = match d.kind {
        // A `.pgraph` is also a material (the preview and the compile need it).
        HostKind::Material | HostKind::Graph => Some(
            server
                .load::<DynamicSurfaceMaterial>(d.asset.clone())
                .untyped(),
        ),
        HostKind::Vfx => Some(server.load::<Vfx>(d.asset.clone()).untyped()),
    };
    if d.kind == HostKind::Graph {
        world.write_message(NodesPanelCommand::Open {
            path: d.asset.clone(),
        });
    }
    Entry {
        kind: d.kind,
        asset: d.asset.clone(),
        handle,
        player: None,
        seen: d.revision,
        committed: u64::MAX,
        quiet: None,
        info: HostedInfo {
            kind: Some(d.kind),
            ..default()
        },
    }
}

fn reload_entry(world: &mut World, e: &Entry) {
    world.resource::<AssetServer>().reload(e.asset.clone());
    if e.kind == HostKind::Graph {
        // The workspace's graph is its own copy: open it again from the new text.
        world.write_message(NodesPanelCommand::Close {
            path: e.asset.clone(),
        });
        world.write_message(NodesPanelCommand::Open {
            path: e.asset.clone(),
        });
    }
}

/// What the panels' save-back wrote goes into the documents.
fn commit_written(world: &mut World, h: &mut Hosted, files: &ProjectFiles) {
    let written = files.take_written();
    if written.is_empty() {
        return;
    }
    let mut studio = world.resource_mut::<Studio>();
    let mut changed = false;
    for (asset, text) in written {
        let Some((rel, e)) = h.entries.iter_mut().find(|(_, e)| e.asset == asset) else {
            continue;
        };
        let name = Path::new(&asset)
            .file_name()
            .map_or(asset.clone(), |n| n.to_string_lossy().into_owned());
        let label = format!("Edit {name}");
        let Some(s) = studio.bypass_change_detection().session.as_mut() else {
            continue;
        };
        let Some(doc) = s.docs_mut().get_mut(rel) else {
            continue;
        };
        match doc.replace_text(&text, &label) {
            Ok(()) => {
                e.committed = doc.revision();
                e.seen = doc.revision();
                e.info.commits += 1;
                changed = true;
            }
            Err(err) => warn!("hosted: could not commit {rel}: {err}"),
        }
    }
    if changed {
        studio.bypass_change_detection().revs.bar += 1;
        studio.set_changed();
    }
}

/// The panels' unsaved edits, once they have been quiet.
fn commit_quiet(world: &mut World, h: &mut Hosted) {
    let now = Instant::now();
    let rels: Vec<String> = h.entries.keys().cloned().collect();
    for rel in rels {
        let print = {
            let Some(e) = h.entries.get(&rel) else {
                continue;
            };
            unsaved_print(world, e)
        };
        let Some(e) = h.entries.get_mut(&rel) else {
            continue;
        };
        let Some(print) = print else {
            e.quiet = None;
            continue;
        };
        match &e.quiet {
            Some((p, _)) if *p != print => e.quiet = Some((print, now)),
            Some((_, since)) if now.duration_since(*since) >= QUIET => {
                e.quiet = None;
                commit(world, e);
            }
            Some(_) => {}
            None => e.quiet = Some((print, now)),
        }
    }
}

/// A fingerprint of what is unsaved in the panel, or `None` when nothing is.
fn unsaved_print(world: &mut World, e: &Entry) -> Option<String> {
    let id = e.handle.as_ref()?.id();
    match e.kind {
        HostKind::Material => {
            let model = world.get_resource::<InspectorModel>()?;
            let m = model.materials.iter().find(|m| m.id == id)?;
            m.unsaved.then(|| {
                format!(
                    "{:?}|{:?}|{:?}",
                    m.params.iter().map(|p| &p.value).collect::<Vec<_>>(),
                    m.variants.iter().map(|p| &p.value).collect::<Vec<_>>(),
                    m.textures.iter().map(|p| &p.value).collect::<Vec<_>>()
                )
            })
        }
        HostKind::Graph => {
            let editor = world.get_resource::<GraphEditor>()?;
            let s = editor.session(&e.asset)?;
            s.dirty().then(|| {
                let v = editor.history_view(&e.asset);
                format!("{}/{}", v.applied, v.labels.len())
            })
        }
        HostKind::Vfx => {
            let vfx = id.typed::<Vfx>();
            let unsaved = bevy_prism::vfx::save::unsaved_modules(world, vfx).ok()?;
            (!unsaved.is_empty()).then(|| unsaved.join(","))
        }
    }
}

fn commit(world: &mut World, e: &Entry) {
    let Some(id) = e.handle.as_ref().map(|h| h.id()) else {
        return;
    };
    match e.kind {
        HostKind::Material => {
            if let Err(err) = save_material(world, id) {
                warn!("hosted: {} did not save back: {err}", e.asset);
            }
        }
        HostKind::Graph => {
            world.write_message(NodesPanelCommand::Save);
        }
        HostKind::Vfx => {
            if let Err(err) = bevy_prism::vfx::save::save_vfx(world, id.typed::<Vfx>()) {
                warn!("hosted: {} did not save back: {err}", e.asset);
            }
        }
    }
}

fn update_info(world: &mut World, h: &mut Hosted) {
    let server = world.resource::<AssetServer>().clone();
    for e in h.entries.values_mut() {
        let Some(handle) = &e.handle else { continue };
        let (loaded, error) = match server.load_state(handle.id()) {
            LoadState::Loaded => (true, None),
            LoadState::Failed(err) => (false, Some(err.to_string())),
            _ => (false, None),
        };
        if e.info.loaded != loaded || e.info.error != error {
            e.info.loaded = loaded;
            e.info.error = error;
        }
    }
}

/// Points Prism's panel at the document that became active.
fn focus(world: &mut World, h: &mut Hosted, snap: &Snapshot) {
    let active_hosted = snap
        .active
        .as_ref()
        .filter(|rel| h.entries.contains_key(*rel))
        .cloned();
    if let Some(rel) = &active_hosted
        && h.focused.as_ref() != Some(rel)
        && h.pending.is_none()
    {
        h.pending = Some(rel.clone());
    }
    let Some(rel) = h.pending.clone() else { return };
    let Some(e) = h.entries.get_mut(&rel) else {
        h.pending = None;
        return;
    };
    if !e.info.loaded {
        if e.info.error.is_some() {
            h.pending = None;
        }
        return;
    }
    let Some(handle) = e.handle.clone() else {
        return;
    };
    match e.kind {
        HostKind::Material => {
            let id = handle.id();
            world.write_message(InspectorUiCommand::SelectMaterial(id));
            world.write_message(InspectorCommand::PreviewMaterial(Some(id)));
            world.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
                "prism.Materials".into(),
            )));
        }
        HostKind::Graph => {
            // The workspace has the graph once its file is read.
            let open = world
                .get_resource::<GraphEditor>()
                .is_some_and(|g| g.session(&e.asset).is_some());
            if !open {
                return;
            }
            world.write_message(NodesPanelCommand::Show {
                path: e.asset.clone(),
            });
            world.write_message(InspectorCommand::PreviewMaterial(Some(handle.id())));
            // (the graph tab is the editor, I8: Prism's Nodes page opens from Window ▸ Prism)
        }
        HostKind::Vfx => {
            let player = match e.player {
                Some(p) => p,
                None => {
                    let vfx: Handle<Vfx> = handle.typed();
                    let p = world
                        .spawn((
                            VfxPlayer::new(vfx).looping(),
                            Transform::default(),
                            HostedPreview(rel.clone()),
                            Name::new(format!("hosted vfx: {rel}")),
                        ))
                        .id();
                    e.player = Some(p);
                    p
                }
            };
            world.write_message(InspectorUiCommand::SelectVfx(player));
            world.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
                "prism.VFX".into(),
            )));
        }
    }
    h.focused = Some(rel);
    h.pending = None;
}

/// Copies what the document view needs into the Studio, and tells it when that changed.
pub fn publish(world: &mut World) {
    let infos: HashMap<String, HostedInfo> = {
        let Some(h) = world.get_resource::<Hosted>() else {
            return;
        };
        h.entries
            .iter()
            .map(|(k, e)| (k.clone(), e.info.clone()))
            .collect()
    };
    let mut studio = world.resource_mut::<Studio>();
    if studio.hosted != infos {
        let st = studio.bypass_change_detection();
        st.hosted = infos;
        st.revs.doc += 1;
        studio.set_changed();
    }
}

/// Registers the systems.
pub fn plugin(app: &mut App) {
    app.init_resource::<Hosted>().add_systems(
        Update,
        (sync, publish, crate::hosted_ui::refresh_page)
            .chain()
            .after(crate::apply_commands),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_path_is_relative_to_the_root_that_holds_it() {
        let roots = vec![PathBuf::from("/p/assets"), PathBuf::from("/p/more")];
        let root = Path::new("/p");
        assert_eq!(
            asset_path(&roots, root, "assets/materials/a.mat.ron").as_deref(),
            Some("materials/a.mat.ron")
        );
        assert_eq!(
            asset_path(&roots, root, "more/x.pgraph").as_deref(),
            Some("x.pgraph")
        );
        assert_eq!(asset_path(&roots, root, "src/main.rs"), None);
    }

    #[test]
    fn a_variant_of_a_dynamic_material_is_hosted_and_a_typed_one_is_not() {
        let keys = |ks: &'static [&'static str]| move |k: &str| ks.contains(&k);
        assert!(dynamic_material(keys(&["shader", "params"])));
        assert!(dynamic_material(keys(&["graph"])));
        assert!(dynamic_material(keys(&["parent", "params"])), "a variant");
        assert!(!dynamic_material(keys(&["type", "params"])), "a Rust type");
        assert!(
            !dynamic_material(keys(&["type", "parent"])),
            "a typed variant"
        );
        assert!(!dynamic_material(keys(&["params"])));
    }

    #[test]
    fn panels_by_kind() {
        assert_eq!(HostKind::Material.panel(), Panel::Materials);
        assert_eq!(HostKind::Graph.panel(), Panel::Nodes);
        assert_eq!(HostKind::Vfx.panel(), Panel::Vfx);
    }
}
