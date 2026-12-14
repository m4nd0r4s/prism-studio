//! The dependency index (proposal §1.3.4 "Dependencies"): which asset references which, built by
//! reading every asset file with its kind's [`ReferenceReader`](crate::kind::ReferenceReader).
//!
//! It answers *Referenced by*, *Used by*, safe delete and move, and dangling references, and it
//! records the byte span of every reference so a move can rewrite its referrers by splicing.
//!
//! The index is in memory and updated incrementally ([`Index::update`], fed by the watcher's
//! batches). Persisting it under `.prism/index/` for a warm start is a follow-up.
//!
//! References are paths relative to an asset root, as in the files; a reference is *resolved* when
//! the scan has that path.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use serde::Serialize;

use crate::kind::{KindId, KindRegistry, ReadContext, RefClass, Refs, kinds};
use crate::links::LinkTable;
use crate::project::Project;
use crate::scan::Scan;
use crate::util::line_col;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Reference {
    /// The asset path it names.
    pub target: String,
    pub class: RefClass,
    /// Byte range of the target text in the referrer.
    pub span: Range<usize>,
    /// 1-based position of the reference in the referrer.
    pub line: usize,
    pub column: usize,
    /// Whether the target exists.
    pub resolved: bool,
}

/// A reference whose target does not exist.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Dangling {
    pub from: String,
    pub reference: Reference,
}

/// Files of a kind the index could not read references from yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Unscanned {
    pub count: usize,
    pub reason: String,
}

#[derive(Clone, Debug)]
struct Node {
    kind: KindId,
    refs: Vec<Reference>,
    /// The file could not be read or parsed: its references are unknown.
    problem: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Index {
    nodes: BTreeMap<String, Node>,
    /// target → referrers (including targets that do not exist, so they resolve when they appear)
    reverse: BTreeMap<String, BTreeSet<String>>,
    /// What the input maps and the UI documents say that the scripts' links need.
    links: LinkTable,
}

impl Index {
    pub fn build(project: &Project, registry: &KindRegistry, scan: &Scan) -> Index {
        let mut index = Index {
            links: LinkTable::build(project, registry, scan),
            ..Index::default()
        };
        for (path, info) in &scan.files {
            let node = read_node(
                project,
                registry,
                scan,
                &index.links,
                path,
                &info.kind,
                info.root,
            );
            index.insert_node(path.clone(), node);
        }
        index
    }

    /// Re-read `changed` asset paths (already refreshed in `scan`), dropping the ones that are
    /// gone, and re-resolve the references that point at them.
    pub fn update(
        &mut self,
        project: &Project,
        registry: &KindRegistry,
        scan: &Scan,
        changed: &[String],
    ) {
        let mut existence_changed = false;
        // an input map or a UI document that changed can change what a script links to
        let links = LinkTable::build(project, registry, scan);
        let links_changed = links != self.links;
        self.links = links;
        for path in changed {
            existence_changed |= self.nodes.contains_key(path) != scan.files.contains_key(path);
            self.drop_node(path);
            if let Some(info) = scan.files.get(path) {
                let node = read_node(
                    project,
                    registry,
                    scan,
                    &self.links,
                    path,
                    &info.kind,
                    info.root,
                );
                self.insert_node(path.clone(), node);
            }
        }
        if links_changed {
            let scripts: Vec<String> = self
                .nodes
                .iter()
                .filter(|(p, n)| n.kind == kinds::SCRIPT && !changed.contains(p))
                .map(|(p, _)| p.clone())
                .collect();
            for path in scripts {
                self.drop_node(&path);
                if let Some(info) = scan.files.get(&path) {
                    let node = read_node(
                        project,
                        registry,
                        scan,
                        &self.links,
                        &path,
                        &info.kind,
                        info.root,
                    );
                    self.insert_node(path, node);
                }
            }
        }
        // A module reference resolves to the longest existing prefix: it can change when any
        // file appears or disappears.
        if existence_changed {
            let modules: Vec<String> = self
                .nodes
                .iter()
                .filter(|(p, n)| {
                    !changed.contains(p)
                        && n.refs
                            .iter()
                            .any(|r| matches!(r.class, RefClass::Module | RefClass::Symbol))
                })
                .map(|(p, _)| p.clone())
                .collect();
            for path in modules {
                self.drop_node(&path);
                if let Some(info) = scan.files.get(&path) {
                    let node = read_node(
                        project,
                        registry,
                        scan,
                        &self.links,
                        &path,
                        &info.kind,
                        info.root,
                    );
                    self.insert_node(path, node);
                }
            }
        }
        // references to the changed paths: the target may now exist or not
        for path in changed {
            let exists = scan.files.contains_key(path);
            if let Some(referrers) = self.reverse.get(path).cloned() {
                for referrer in referrers {
                    if let Some(node) = self.nodes.get_mut(&referrer) {
                        for r in node.refs.iter_mut().filter(|r| &r.target == path) {
                            r.resolved = exists;
                        }
                    }
                }
            }
        }
    }

    fn insert_node(&mut self, path: String, node: Node) {
        for r in &node.refs {
            self.reverse
                .entry(r.target.clone())
                .or_default()
                .insert(path.clone());
        }
        self.nodes.insert(path, node);
    }

    fn drop_node(&mut self, path: &str) {
        if let Some(old) = self.nodes.remove(path) {
            for r in old.refs {
                if let Some(set) = self.reverse.get_mut(&r.target) {
                    set.remove(path);
                    if set.is_empty() {
                        self.reverse.remove(&r.target);
                    }
                }
            }
        }
    }

    /// Number of assets in the index.
    pub fn asset_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn reference_count(&self) -> usize {
        self.nodes.values().map(|n| n.refs.len()).sum()
    }

    pub fn contains(&self, path: &str) -> bool {
        self.nodes.contains_key(path)
    }

    /// What `path` references ("Dependencies").
    pub fn dependencies_of(&self, path: &str) -> &[Reference] {
        self.nodes.get(path).map_or(&[], |n| &n.refs)
    }

    /// Who references `path` ("Referenced by", "Used by"), sorted.
    pub fn referrers_of(&self, path: &str) -> Vec<&str> {
        self.reverse
            .get(path)
            .map(|s| s.iter().map(String::as_str).collect())
            .unwrap_or_default()
    }

    /// Every reference to `target`, with its referrer (what a move rewrites).
    pub fn references_to<'a>(
        &'a self,
        target: &'a str,
    ) -> impl Iterator<Item = (&'a str, &'a Reference)> + 'a {
        self.reverse
            .get(target)
            .into_iter()
            .flat_map(move |referrers| {
                referrers.iter().flat_map(move |from| {
                    self.nodes[from]
                        .refs
                        .iter()
                        .filter(move |r| r.target == target)
                        .map(move |r| (from.as_str(), r))
                })
            })
    }

    /// Everything `path` needs, directly or not (what ships with it), without `path` itself.
    pub fn transitive_dependencies(&self, path: &str) -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut stack = vec![path.to_string()];
        while let Some(p) = stack.pop() {
            for r in self.dependencies_of(&p) {
                if r.resolved && r.target != path && seen.insert(r.target.clone()) {
                    stack.push(r.target.clone());
                }
            }
        }
        seen
    }

    pub fn dangling(&self) -> Vec<Dangling> {
        self.nodes
            .iter()
            .flat_map(|(from, n)| {
                n.refs
                    .iter()
                    .filter(|r| !r.resolved)
                    .map(move |r| Dangling {
                        from: from.clone(),
                        reference: r.clone(),
                    })
            })
            .collect()
    }

    /// Files whose references could not be read, with the reason.
    pub fn unreadable(&self) -> Vec<(&str, &str)> {
        self.nodes
            .iter()
            .filter_map(|(p, n)| n.problem.as_deref().map(|m| (p.as_str(), m)))
            .collect()
    }

    /// Kinds present in the project whose references the index cannot read yet.
    pub fn unscanned(&self, registry: &KindRegistry) -> BTreeMap<KindId, Unscanned> {
        let mut out = BTreeMap::new();
        for node in self.nodes.values() {
            if let Some(Refs::Pending(reason)) = registry.get(&node.kind).map(|s| &s.refs) {
                out.entry(node.kind.clone())
                    .or_insert_with(|| Unscanned {
                        count: 0,
                        reason: (*reason).to_string(),
                    })
                    .count += 1;
            }
        }
        out
    }
}

fn read_node(
    project: &Project,
    registry: &KindRegistry,
    scan: &Scan,
    links: &LinkTable,
    path: &str,
    kind: &KindId,
    root: usize,
) -> Node {
    let mut node = Node {
        kind: kind.clone(),
        refs: Vec::new(),
        problem: None,
    };
    let Some(Refs::Reader(reader)) = registry.get(kind).map(|s| &s.refs) else {
        return node;
    };
    let abs = project.asset_roots()[root].path.join(path);
    let text = match std::fs::read_to_string(&abs) {
        Ok(text) => text,
        Err(e) => {
            node.problem = Some(format!("cannot read the file: {e}"));
            return node;
        }
    };
    let ctx = ReadContext {
        project,
        registry,
        scan,
        path,
        text: &text,
        links,
    };
    match reader.references(&ctx) {
        Ok(raw) => {
            node.refs = raw
                .into_iter()
                .map(|r| {
                    let (line, column) = line_col(&text, r.span.start);
                    Reference {
                        resolved: scan.files.contains_key(&r.target),
                        target: r.target,
                        class: r.class,
                        span: r.span,
                        line,
                        column,
                    }
                })
                .collect();
        }
        Err(e) => {
            let (line, column) = line_col(&text, e.offset);
            node.problem = Some(format!("{line}:{column}: {}", e.message));
        }
    }
    node
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;
    use std::sync::Arc;

    use super::*;
    use crate::kind::{KindSpec, RawRef, ReadError, ReferenceReader, kinds};
    use crate::project::tests::temp_project;

    pub(crate) fn put(project: &Project, rel: &str, text: &str) {
        let path = project.root().join("assets").join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn build(project: &Project) -> (KindRegistry, Scan, Index) {
        let reg = KindRegistry::builtin();
        let scan = Scan::run(project, &reg, None).unwrap();
        let index = Index::build(project, &reg, &scan);
        (reg, scan, index)
    }

    #[test]
    fn material_and_vfx_references_are_read_from_ron() {
        let (_g, project) = temp_project();
        put(&project, "textures/moss.png", "png");
        put(
            &project,
            "materials/moss_stone.pgraph",
            "Graph(name: \"g\", sub: \"materials/lib/wave.pgraph\")",
        );
        put(&project, "materials/lib/wave.pgraph", "Graph()");
        put(
            &project,
            "materials/moss.mat.ron",
            "// uses \"textures/ghost.png\" in a comment only\n(\n    graph: \"materials/moss_stone.pgraph\",\n    textures: ( albedo: \"textures/moss.png\" ),\n    missing: \"textures/gone.png\",\n)\n",
        );
        put(
            &project,
            "vfx/child.vfx.ron",
            "(inherits: \"vfx/base.vfx.ron\", name: \"not a path\")",
        );
        let (_reg, _scan, index) = build(&project);

        let deps: Vec<_> = index
            .dependencies_of("materials/moss.mat.ron")
            .iter()
            .map(|r| (r.target.as_str(), r.resolved))
            .collect();
        assert_eq!(
            deps,
            [
                ("materials/moss_stone.pgraph", true),
                ("textures/moss.png", true),
                ("textures/gone.png", false)
            ]
        );
        let first = &index.dependencies_of("materials/moss.mat.ron")[0];
        assert_eq!((first.line, first.column), (3, 13));
        assert_eq!(
            index.referrers_of("textures/moss.png"),
            ["materials/moss.mat.ron"]
        );
        assert_eq!(
            index.referrers_of("materials/lib/wave.pgraph"),
            ["materials/moss_stone.pgraph"]
        );
        let dangling: Vec<_> = index
            .dangling()
            .iter()
            .map(|d| (d.from.clone(), d.reference.target.clone()))
            .collect();
        assert_eq!(
            dangling,
            [
                (
                    "materials/moss.mat.ron".to_string(),
                    "textures/gone.png".to_string()
                ),
                (
                    "vfx/child.vfx.ron".to_string(),
                    "vfx/base.vfx.ron".to_string()
                ),
            ]
        );
        assert_eq!(
            index
                .transitive_dependencies("materials/moss.mat.ron")
                .into_iter()
                .collect::<Vec<_>>(),
            [
                "materials/lib/wave.pgraph",
                "materials/moss_stone.pgraph",
                "textures/moss.png"
            ]
        );
    }

    #[test]
    fn gobo_use_asset_and_project_modules() {
        let (_g, project) = temp_project();
        put(&project, "materials/rock.mat.ron", "()");
        put(&project, "scripts/ai/shade.gobo", "");
        put(&project, "scripts/game/types.gobo", "");
        put(
            &project,
            "scripts/door.gobo",
            "use ai::shade;\nuse game::types::{Door, Key};\nuse std::math;\nuse ecs::query;\n  use asset \"materials/rock.mat.ron\" as rock\nuse game::missing;\nuse ai::nope::deep;\n",
        );
        let (_reg, _scan, index) = build(&project);
        let deps: Vec<_> = index
            .dependencies_of("scripts/door.gobo")
            .iter()
            .map(|r| (r.target.as_str(), r.class, r.resolved, r.line))
            .collect();
        assert_eq!(
            deps,
            [
                ("scripts/ai/shade.gobo", RefClass::Module, true, 1),
                ("scripts/game/types.gobo", RefClass::Module, true, 2),
                ("materials/rock.mat.ron", RefClass::Path, true, 5),
                // `game::missing` and `ai::nope::deep` start in a project directory but name no file
                ("scripts/game/missing.gobo", RefClass::Module, false, 6),
                ("scripts/ai/nope/deep.gobo", RefClass::Module, false, 7),
            ]
        );
    }

    #[test]
    fn scripts_link_to_the_maps_uis_scenes_and_paths_they_use() {
        let (_g, project) = temp_project();
        put(
            &project,
            "input/pad.input.ron",
            "(actions: [(name: \"fire\", kind: Button, bindings: [Key(\"Space\")]), (name: \"ui_up\", kind: Button, bindings: [Key(\"ArrowUp\")])])",
        );
        put(&project, "input/unused.input.ron", "(actions: [])");
        put(&project, "data/ship.data.ron", "()");
        put(
            &project,
            "scripts/hud.gobo",
            "// Action::Fire in a comment\nuse ui::@node\n@behaviour\nstruct Hud {\n    var @node(\"play\") play: Entity\n}\nfn go() {\n    if input::pressed(Action::Fire) { ui::spawn(\"ui/hud.ui.ron\") }\n    let d = asset::data_file(\"data/ship.data.ron\")\n    let s = \"Action::UiUp is only text\"\n}\n",
        );
        put(
            &project,
            "scripts/ship.gobo",
            "@behaviour\nstruct Ship {}\n",
        );
        put(
            &project,
            "ui/hud.ui.ron",
            "(entities: [(id: \"hud\", name: \"HUD\", components: { \"hud::Hud\": () })])",
        );
        put(
            &project,
            "levels/arena.scene.ron",
            "(entities: [(id: \"ship\", name: \"Ship\", components: { \"ship::Ship\": () })])",
        );
        let (_reg, _scan, index) = build(&project);
        let deps = |p: &str| -> Vec<(String, RefClass)> {
            let mut v: Vec<_> = index
                .dependencies_of(p)
                .iter()
                .map(|r| (r.target.clone(), r.class))
                .collect();
            v.dedup();
            v
        };
        let hud = deps("scripts/hud.gobo");
        assert!(
            hud.contains(&("input/pad.input.ron".into(), RefClass::Symbol)),
            "Action::Fire reaches the map that defines fire: {hud:?}"
        );
        assert!(
            hud.contains(&("ui/hud.ui.ron".into(), RefClass::Path)),
            "a spawned UI path: {hud:?}"
        );
        assert!(
            hud.contains(&("data/ship.data.ron".into(), RefClass::Path)),
            "a data path in a string: {hud:?}"
        );
        assert!(
            hud.contains(&("ui/hud.ui.ron".into(), RefClass::Symbol)),
            "@node reaches the UI document the controller belongs to: {hud:?}"
        );
        assert!(
            !hud.iter().any(|(t, _)| t == "input/unused.input.ron"),
            "a map that defines none of the actions is not used"
        );
        // Action::UiUp in a string or a comment is nothing
        let lines: Vec<usize> = index
            .references_to("input/pad.input.ron")
            .map(|(_, r)| r.line)
            .collect();
        assert_eq!(lines, [8], "only the code line counts: {lines:?}");
        // the other direction
        assert_eq!(
            index.referrers_of("input/pad.input.ron"),
            ["scripts/hud.gobo"]
        );
        assert!(index.referrers_of("input/unused.input.ron").is_empty());
        assert_eq!(
            deps("ui/hud.ui.ron"),
            [("scripts/hud.gobo".to_string(), RefClass::Symbol)],
            "a UI document uses the script of its controller"
        );
        assert_eq!(
            deps("levels/arena.scene.ron"),
            [("scripts/ship.gobo".to_string(), RefClass::Symbol)],
            "a scene uses the script of a behaviour"
        );
        assert_eq!(
            index.referrers_of("scripts/ship.gobo"),
            ["levels/arena.scene.ron"]
        );
    }

    #[test]
    fn script_links_follow_edits_of_the_maps() {
        let (_g, project) = temp_project();
        put(&project, "input/pad.input.ron", "(actions: [])");
        put(
            &project,
            "scripts/ship.gobo",
            "fn f() { input::pressed(Action::Fire) }\n",
        );
        let reg = KindRegistry::builtin();
        let scan = Scan::run(&project, &reg, None).unwrap();
        let mut index = Index::build(&project, &reg, &scan);
        assert!(index.referrers_of("input/pad.input.ron").is_empty());
        put(
            &project,
            "input/pad.input.ron",
            "(actions: [(name: \"fire\", kind: Button, bindings: [])])",
        );
        let scan = Scan::run(&project, &reg, None).unwrap();
        index.update(&project, &reg, &scan, &["input/pad.input.ron".to_string()]);
        assert_eq!(
            index.referrers_of("input/pad.input.ron"),
            ["scripts/ship.gobo"],
            "adding the action to the map links the script that was already there"
        );
    }

    #[test]
    fn gobo_glob_and_group_imports_name_the_module_file() {
        let (_g, project) = temp_project();
        put(&project, "scripts/bullets.gobo", "");
        put(
            &project,
            "scripts/main.gobo",
            "use bullets::*;\nuse bullets::{Bullet, spawn};\nuse bullets as b;\n",
        );
        let (_reg, _scan, index) = build(&project);
        let deps: Vec<_> = index
            .dependencies_of("scripts/main.gobo")
            .iter()
            .map(|r| (r.target.as_str(), r.resolved))
            .collect();
        assert_eq!(deps, [("scripts/bullets.gobo", true); 3]);
    }

    #[test]
    fn scenes_are_read_and_shaders_are_still_not_scanned() {
        let (_g, project) = temp_project();
        put(
            &project,
            "scenes/levels/hall.scene.ron",
            "(entities: [(of: \"scenes/prefabs/p.scene.ron\")])",
        );
        put(&project, "graphs/nodes/dissolve.wesl", "");
        let (reg, _scan, index) = build(&project);
        // The scene's `of` is a reference (to a file that is not there: dangling, but read).
        assert_eq!(index.reference_count(), 1);
        let unscanned = index.unscanned(&reg);
        assert!(!unscanned.contains_key(&kinds::SCENE));
        assert_eq!(unscanned[&kinds::SHADER].count, 1);
    }

    /// The extension point: a kind registered from outside gets dependency tracking, including
    /// the unreadable-file report, with no change to the core.
    struct FakeReader;
    impl ReferenceReader for FakeReader {
        fn references(&self, ctx: &ReadContext<'_>) -> Result<Vec<RawRef>, ReadError> {
            let mut refs = Vec::new();
            let mut at = 0;
            for line in ctx.text.split_inclusive('\n') {
                if let Some(target) = line.strip_prefix("needs: ") {
                    let target = target.trim_end();
                    let start = at + "needs: ".len();
                    refs.push(RawRef {
                        target: target.to_string(),
                        span: start..start + target.len(),
                        class: RefClass::Path,
                    });
                } else if line.starts_with("!!") {
                    return Err(ReadError {
                        message: "syntax error".into(),
                        offset: at,
                    });
                }
                at += line.len();
            }
            Ok(refs)
        }
    }

    fn registry_with_fake() -> KindRegistry {
        let mut reg = KindRegistry::builtin();
        reg.register(KindSpec::new(
            KindId::new("Fake"),
            &[".fake"],
            Refs::Reader(Arc::new(FakeReader)),
        ));
        reg
    }

    #[test]
    fn a_fake_kind_gets_references_dangling_and_read_errors() {
        let (_g, project) = temp_project();
        put(
            &project,
            "a.fake",
            "needs: b.fake\nneeds: textures/t.png\nneeds: nowhere.fake\n",
        );
        put(&project, "b.fake", "needs: c.mat.ron\n");
        put(&project, "c.mat.ron", "()");
        put(&project, "textures/t.png", "png");
        put(&project, "broken.fake", "ok\n!!\n");
        let reg = registry_with_fake();
        let scan = Scan::run(&project, &reg, None).unwrap();
        let index = Index::build(&project, &reg, &scan);
        assert_eq!(index.referrers_of("b.fake"), ["a.fake"]);
        assert_eq!(index.referrers_of("c.mat.ron"), ["b.fake"]);
        let d = index.dangling();
        assert_eq!(d.len(), 1);
        assert_eq!(
            (
                d[0].from.as_str(),
                d[0].reference.target.as_str(),
                d[0].reference.line
            ),
            ("a.fake", "nowhere.fake", 3)
        );
        assert_eq!(index.unreadable(), [("broken.fake", "2:1: syntax error")]);
    }

    #[test]
    fn incremental_update_follows_edits_adds_and_deletes() {
        let (_g, project) = temp_project();
        put(&project, "m.mat.ron", "(t: \"textures/a.png\")");
        let reg = KindRegistry::builtin();
        let mut scan = Scan::run(&project, &reg, None).unwrap();
        let mut index = Index::build(&project, &reg, &scan);
        assert_eq!(index.dangling().len(), 1);

        // the target appears: the reference resolves
        put(&project, "textures/a.png", "png");
        scan.update_paths(&project, &reg, &["textures/a.png".into()])
            .unwrap();
        index.update(&project, &reg, &scan, &["textures/a.png".into()]);
        assert!(index.dangling().is_empty());
        assert_eq!(index.referrers_of("textures/a.png"), ["m.mat.ron"]);

        // the referrer is edited to point elsewhere
        put(&project, "m.mat.ron", "(t: \"textures/b.png\")");
        scan.update_paths(&project, &reg, &["m.mat.ron".into()])
            .unwrap();
        index.update(&project, &reg, &scan, &["m.mat.ron".into()]);
        assert!(index.referrers_of("textures/a.png").is_empty());
        assert_eq!(index.dangling().len(), 1);

        // the referrer is moved away (it vanishes from its old path)
        fs::rename(
            project.root().join("assets/m.mat.ron"),
            project.root().join("assets/n.mat.ron"),
        )
        .unwrap();
        let paths = vec!["m.mat.ron".to_string(), "n.mat.ron".to_string()];
        scan.update_paths(&project, &reg, &paths).unwrap();
        index.update(&project, &reg, &scan, &paths);
        assert!(!index.contains("m.mat.ron"));
        assert_eq!(index.dangling()[0].from, "n.mat.ron");

        // an incremental update gives what a fresh build gives
        let fresh = Index::build(&project, &reg, &scan);
        assert_eq!(fresh.dangling(), index.dangling());
        assert_eq!(fresh.asset_count(), index.asset_count());
    }

    #[test]
    fn module_references_are_re_resolved_when_files_appear() {
        let (_g, project) = temp_project();
        put(&project, "scripts/ai/shade.gobo", "");
        put(&project, "scripts/main.gobo", "use ai::shade::act;\n");
        let reg = KindRegistry::builtin();
        let mut scan = Scan::run(&project, &reg, None).unwrap();
        let mut index = Index::build(&project, &reg, &scan);
        assert_eq!(
            index.dependencies_of("scripts/main.gobo")[0].target,
            "scripts/ai/shade.gobo"
        );
        put(&project, "scripts/ai/shade/act.gobo", "");
        let changed = vec!["scripts/ai/shade/act.gobo".to_string()];
        scan.update_paths(&project, &reg, &changed).unwrap();
        index.update(&project, &reg, &scan, &changed);
        assert_eq!(
            index.dependencies_of("scripts/main.gobo")[0].target,
            "scripts/ai/shade/act.gobo"
        );
    }
}
