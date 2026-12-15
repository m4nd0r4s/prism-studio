//! The references that no single file spells out as a path (I7): a script says `Action::Fire`, and
//! the input map defines `fire`; a UI document's root names a controller behaviour
//! (`"hud::Hud": ()`), and `scripts/hud.gobo` declares it; a scene attaches `"ship::Ship"`.
//!
//! [`LinkTable`] is what the index reads these with (a fact about *other* files, computed once per
//! scan); [`attachments`] answers "which entities attach the behaviours of this script"; and
//! [`code_mentions`] finds the assets a game's Rust code names by path, which no asset file shows.
//! Together they are what "Used by" and "safe to delete" stand on.

use std::collections::BTreeMap;
use std::path::Path;

use crate::kind::{KindRegistry, kinds};
use crate::project::Project;
use crate::scan::Scan;

/// Cross-file facts, by what they are about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkTable {
    /// An action's variant name (`Fire` for `fire`: what a script says as `Action::Fire`) to the
    /// input maps that define it (asset paths).
    pub actions: BTreeMap<String, Vec<String>>,
    /// A script (asset path) to the UI documents whose controller it declares.
    pub controllers: BTreeMap<String, Vec<String>>,
}

/// The script file a behaviour type is declared in: `ship::Ship` is `<scripts>/ship.gobo`, and
/// `ai::boss::Boss` is `<scripts>/ai/boss.gobo` (the module path is the file path). `None` for a
/// name that is not a module path (`Transform`); the caller checks that the file exists.
pub fn behaviour_file(prefix: &str, ty: &str) -> Option<String> {
    let (module, name) = ty.rsplit_once("::")?;
    if module.is_empty() || name.is_empty() {
        return None;
    }
    Some(format!("{prefix}/{}.gobo", module.replace("::", "/")))
}

fn read_asset(project: &Project, scan: &Scan, path: &str) -> Option<String> {
    let info = scan.files.get(path)?;
    let root = project.asset_roots().into_iter().nth(info.root)?;
    std::fs::read_to_string(root.file(path)).ok()
}

impl LinkTable {
    /// Reads every input map and every UI document of the scan.
    pub fn build(project: &Project, registry: &KindRegistry, scan: &Scan) -> LinkTable {
        let mut table = LinkTable::default();
        let prefix = project.scripts_asset_prefix();
        let roots = project.asset_roots();
        for (path, info) in &scan.files {
            let kind = registry.kind_of(path);
            let is_map = kind.as_ref() == Some(&kinds::INPUT_MAP);
            let is_ui = kind.as_ref() == Some(&kinds::UI);
            if !is_map && !is_ui {
                continue;
            }
            let Some(root) = roots.get(info.root) else {
                continue;
            };
            let Ok(text) = std::fs::read_to_string(root.file(path)) else {
                continue;
            };
            if is_map {
                if let Ok(map) = crate::input_map::InputMap::read(&text) {
                    for a in &map.actions {
                        table
                            .actions
                            .entry(crate::input_map::variant_name(&a.name))
                            .or_default()
                            .push(path.clone());
                    }
                }
            } else if let (Some(prefix), Ok(scene)) = (&prefix, prism_scene::format::read(&text)) {
                for e in scene.entities.iter().filter(|e| e.parent.is_none()) {
                    for c in &e.components {
                        if let Some(f) = behaviour_file(prefix, &c.ty)
                            && scan.files.contains_key(&f)
                        {
                            let v = table.controllers.entry(f).or_default();
                            if !v.contains(path) {
                                v.push(path.clone());
                            }
                        }
                    }
                }
            }
        }
        table
    }
}

/// One entity that attaches a behaviour of a script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    /// The scene or prefab or UI document (asset path).
    pub scene: String,
    /// Its name (`scene.name`, or the file's stem when it has none).
    pub scene_name: String,
    /// The entity's stable id, and the name the Hierarchy shows.
    pub entity_id: String,
    pub entity_name: String,
    /// The behaviour it attaches (`ship::Ship`).
    pub behaviour: String,
}

/// Every entity of every scene, prefab and UI document that attaches a behaviour declared in the
/// script `script` (an asset path): sorted by scene, then in file order.
pub fn attachments(
    project: &Project,
    registry: &KindRegistry,
    scan: &Scan,
    script: &str,
) -> Vec<Attachment> {
    let Some(prefix) = project.scripts_asset_prefix() else {
        return vec![];
    };
    let mut out = Vec::new();
    for path in scan.files.keys() {
        let kind = registry.kind_of(path);
        if kind.as_ref() != Some(&kinds::SCENE)
            && kind.as_ref() != Some(&kinds::PREFAB)
            && kind.as_ref() != Some(&kinds::UI)
        {
            continue;
        }
        let Some(text) = read_asset(project, scan, path) else {
            continue;
        };
        if !text.contains("::") {
            continue;
        }
        let Ok(scene) = prism_scene::format::read(&text) else {
            continue;
        };
        let scene_name = if scene.name.is_empty() {
            Path::new(path)
                .file_stem()
                .map_or_else(|| path.clone(), |s| s.to_string_lossy().into_owned())
        } else {
            scene.name.clone()
        };
        for e in &scene.entities {
            for c in &e.components {
                if behaviour_file(&prefix, &c.ty).as_deref() == Some(script) {
                    out.push(Attachment {
                        scene: path.clone(),
                        scene_name: scene_name.clone(),
                        entity_id: e.id.clone(),
                        entity_name: if e.name.is_empty() {
                            e.id.clone()
                        } else {
                            e.name.clone()
                        },
                        behaviour: c.ty.clone(),
                    });
                }
            }
        }
    }
    out
}

/// A place where the game's Rust code names an asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeMention {
    /// The source file, relative to the project root.
    pub rel: String,
    pub line: usize,
}

/// Where the `.rs` files of the project (not `target/`, not the asset roots) name the asset by its
/// path (`"input/volley.input.ron"`, or `"/assets/input/volley.input.ron"`). The index reads asset
/// files only, so a game that loads an asset from its Rust code would otherwise look unused.
pub fn code_mentions(project: &Project, asset: &str) -> Vec<CodeMention> {
    let mut out = Vec::new();
    let root = project.root().to_path_buf();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if name == "assets"
                    || name == "target"
                    || name == "node_modules"
                    || name.starts_with('.')
                {
                    continue;
                }
                stack.push(p);
            } else if name.ends_with(".rs")
                && let Ok(text) = std::fs::read_to_string(&p)
                && text.contains(asset)
            {
                let rel = p
                    .strip_prefix(&root)
                    .map_or_else(|_| name.clone(), |r| r.to_string_lossy().replace('\\', "/"));
                for (i, line) in text.lines().enumerate() {
                    if line.contains(asset) && !line.trim_start().starts_with("//") {
                        out.push(CodeMention {
                            rel: rel.clone(),
                            line: i + 1,
                        });
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| (&a.rel, a.line).cmp(&(&b.rel, b.line)));
    out
}

/// What the reference index cannot see: files it could not read, and kinds it does not scan yet.
/// While this is not empty, "nothing uses it" is not a promise.
pub fn index_gaps(index: &crate::index::Index, registry: &KindRegistry) -> Vec<String> {
    let mut gaps: Vec<String> = index
        .unreadable()
        .iter()
        .map(|(p, why)| format!("{p} could not be read ({why})"))
        .collect();
    for (kind, u) in index.unscanned(registry) {
        gaps.push(format!(
            "{} {} file{} not scanned yet ({})",
            u.count,
            kind.as_str(),
            if u.count == 1 { " is" } else { "s are" },
            u.reason
        ));
    }
    gaps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_behaviour_is_a_module_path() {
        assert_eq!(
            behaviour_file("scripts", "ship::Ship").as_deref(),
            Some("scripts/ship.gobo")
        );
        assert_eq!(
            behaviour_file("scripts", "ai::boss::Boss").as_deref(),
            Some("scripts/ai/boss.gobo")
        );
        assert_eq!(behaviour_file("scripts", "Transform"), None);
        assert_eq!(behaviour_file("scripts", "::X"), None);
    }
}
