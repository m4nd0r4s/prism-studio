//! `prism migrate prefabs` (F2): finds the `.scene.ron` files a project already uses as prefabs,
//! renames them to `.prefab.ron`, and rewrites every reference and the catalog.
//!
//! A `.scene.ron` is a prefab when it says `role: Prefab` or `role: Variant`, when another scene,
//! prefab or UI document instances it (`of:`) or varies it (`base:`), or when a script asks for it
//! (`asset::prefab("..")`). The file keeps its text (a `role: Level` file that is instanced gets
//! `role: Prefab`); a reference is a string literal that is exactly the old asset path, so it is
//! rewritten wherever it is written: scenes, data assets, Gobo scripts, `Prism.toml`, Rust sources.
//! A literal that names a `.scene.ron` that no longer exists where a `.prefab.ron` of the same name
//! does is rewritten too: that is how a project follows a package that migrated.
//!
//! The same command works on a package folder (`package.toml` + `assets/`): it renames inside the
//! package and rewrites the package's own files; the version bump is the author's.
//!
//! Files of installed packages (`assets/packages/<id>/..`) are left alone: migrate the package and
//! `prism pkg update` brings the new files.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use prism_scene::format;
use prism_scene::sdm::Role;
use regex::Regex;

use crate::catalog::Catalog;
use crate::project::Project;
use crate::scan::hash_bytes;

/// What a migration did (or would do, in a dry run).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct PrefabMigration {
    /// `(old, new)`, asset paths relative to the asset root, in the order they were done.
    pub renamed: Vec<(String, String)>,
    /// `(file, how many references)` for each file whose text changed (project-relative).
    pub rewritten: Vec<(String, usize)>,
    /// Renamed files whose role became Prefab (they said Level and were instanced).
    pub role_fixed: Vec<String>,
    /// Catalog entries that moved or got a fresh hash.
    pub catalog_updated: usize,
    /// Things the person has to look at: more than one root entity, a name taken.
    pub warnings: Vec<String>,
}

const SKIP_DIRS: &[&str] = &[
    "target",
    ".git",
    ".prism",
    "dist",
    ".obsidian",
    "node_modules",
    "build",
];

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let path = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) || name.starts_with(".beads") {
                continue;
            }
            // installed packages are updated by `prism pkg update`, not edited here
            if name == "packages" && path.parent().is_some_and(|p| p.ends_with("assets")) {
                continue;
            }
            walk(&path, out);
        } else if path.is_file() {
            let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("");
            // the catalog is rewritten as a catalog (path, kind, hash), not as text
            if name == "catalog.ron" {
                continue;
            }
            if matches!(ext, "ron" | "gobo" | "goboi" | "rs") || name == "Prism.toml" {
                out.push(path);
            }
        }
    }
}

fn slash(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn asset_rel(path: &Path, roots: &[PathBuf]) -> Option<String> {
    roots
        .iter()
        .filter_map(|r| path.strip_prefix(r).ok())
        .map(slash)
        .next()
}

/// Migrates the project or package folder at `dir`. With `apply: false` nothing is written.
pub fn prefabs(dir: &Path, apply: bool) -> Result<PrefabMigration, String> {
    let is_package = dir.join("package.toml").is_file() && !dir.join("Prism.toml").is_file();
    let (base, asset_roots, project): (PathBuf, Vec<PathBuf>, Option<Project>) = if is_package {
        (dir.to_path_buf(), vec![dir.join("assets")], None)
    } else {
        let project = Project::open(dir).map_err(|e| e.to_string())?;
        let roots = project
            .asset_roots()
            .into_iter()
            .filter(|r| !r.is_readonly() && r.only.is_none())
            .map(|r| r.path)
            .collect();
        (project.root().to_path_buf(), roots, Some(project))
    };

    // every text file that can hold a reference
    let mut files: Vec<PathBuf> = Vec::new();
    walk(&base, &mut files);
    for r in &asset_roots {
        if !r.starts_with(&base) {
            walk(r, &mut files);
        }
    }
    files.sort();
    files.dedup();
    let mut texts: BTreeMap<PathBuf, String> = BTreeMap::new();
    for f in &files {
        if let Ok(t) = fs::read_to_string(f) {
            texts.insert(f.clone(), t);
        }
    }

    // the `.scene.ron` files of the asset roots: asset path -> (file, root index)
    let mut scenes: BTreeMap<String, (PathBuf, usize)> = BTreeMap::new();
    for (n, root) in asset_roots.iter().enumerate() {
        for f in texts.keys() {
            if f.to_string_lossy().ends_with(".scene.ron")
                && let Ok(rel) = f.strip_prefix(root)
            {
                scenes.entry(slash(rel)).or_insert((f.clone(), n));
            }
        }
    }

    // who is a prefab
    let mut prefab: BTreeSet<String> = BTreeSet::new();
    let mut by_use: BTreeSet<String> = BTreeSet::new();
    let call = Regex::new(r#"asset::prefab\(\s*"([^"]+\.scene\.ron)""#).expect("a valid pattern");
    for (path, text) in &texts {
        let name = path.to_string_lossy();
        if name.ends_with(".scene.ron")
            || name.ends_with(".prefab.ron")
            || name.ends_with(".ui.ron")
        {
            if let Ok(s) = format::read(text) {
                if name.ends_with(".scene.ron")
                    && matches!(s.role, Role::Prefab | Role::Variant)
                    && let Some(rel) = asset_rel(path, &asset_roots)
                {
                    prefab.insert(rel);
                }
                if let Some(b) = &s.base {
                    by_use.insert(b.clone());
                }
                for e in &s.entities {
                    if let Some(i) = &e.instance {
                        by_use.insert(i.of.clone());
                    }
                }
            }
        } else {
            for c in call.captures_iter(text) {
                by_use.insert(c[1].to_string());
            }
        }
    }
    prefab.extend(by_use.into_iter().filter(|u| scenes.contains_key(u)));
    prefab.retain(|p| scenes.contains_key(p));

    let mut out = PrefabMigration::default();
    // renames; a name that is taken stays a scene
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for old in &prefab {
        let new = format!("{}.prefab.ron", old.trim_end_matches(".scene.ron"));
        let (_, root_n) = &scenes[old];
        if asset_roots[*root_n].join(&new).exists() {
            out.warnings
                .push(format!("`{old}` stays: `{new}` already exists"));
            continue;
        }
        map.insert(old.clone(), new);
    }
    // a `.scene.ron` that vanished where its `.prefab.ron` exists (a package that migrated)
    let exists = |rel: &str| asset_roots.iter().any(|r| r.join(rel).is_file());
    let lit = Regex::new(r#""([^"\n]+\.scene\.ron)""#).expect("a valid pattern");
    for text in texts.values() {
        for c in lit.captures_iter(text) {
            let old = c[1].to_string();
            if map.contains_key(&old) || scenes.contains_key(&old) || exists(&old) {
                continue;
            }
            let new = format!("{}.prefab.ron", old.trim_end_matches(".scene.ron"));
            if exists(&new) {
                map.insert(old, new);
            }
        }
    }
    if map.is_empty() {
        return Ok(out);
    }

    // new texts: the references first (a string that is exactly an old path, with or without the
    // asset folder in front), then the role of a level that is used as a prefab
    let renamed_rel: BTreeSet<&String> = map.keys().filter(|k| scenes.contains_key(*k)).collect();
    let mut after: BTreeMap<PathBuf, String> = BTreeMap::new();
    for (path, text) in &texts {
        let mut t = text.clone();
        let mut n = 0usize;
        for (old, new) in &map {
            for (o, nw) in [
                (format!("\"{old}\""), format!("\"{new}\"")),
                (format!("\"assets/{old}\""), format!("\"assets/{new}\"")),
            ] {
                let c = t.matches(o.as_str()).count();
                if c > 0 {
                    t = t.replace(&o, &nw);
                    n += c;
                }
            }
        }
        if let Some(rel) = asset_rel(path, &asset_roots)
            && renamed_rel.contains(&rel)
            && let Ok(s) = format::read(&t)
            && s.role == Role::Level
            && let Some(at) = t.find("role: Level")
        {
            t.replace_range(at..at + "role: Level".len(), "role: Prefab");
            out.role_fixed.push(rel);
            n += 1;
        }
        if t != *text {
            out.rewritten
                .push((slash(path.strip_prefix(&base).unwrap_or(path)), n));
            after.insert(path.clone(), t);
        }
    }
    // one root
    for old in &renamed_rel {
        let (abs, _) = &scenes[*old];
        let t = after.get(abs).or_else(|| texts.get(abs));
        if let Some(Ok(s)) = t.map(|t| format::read(t))
            && s.role == Role::Prefab
        {
            let roots = format::roots(&s);
            if roots.len() != 1 {
                out.warnings.push(format!(
                    "`{}` has {} root entities: a prefab needs exactly one (put them under a new root)",
                    map[*old],
                    roots.len()
                ));
            }
        }
    }

    // do it: renames (with the new text) first, then the other rewrites
    let mut renamed_abs: BTreeSet<PathBuf> = BTreeSet::new();
    let mut moved: BTreeMap<String, (String, String)> = BTreeMap::new(); // old -> (new, hash)
    for old in &renamed_rel {
        let (abs, root_n) = &scenes[*old];
        let new = &map[*old];
        let target = asset_roots[*root_n].join(new);
        let text = after
            .get(abs)
            .or_else(|| texts.get(abs))
            .cloned()
            .unwrap_or_default();
        moved.insert((*old).clone(), (new.clone(), hash_bytes(text.as_bytes())));
        out.renamed.push(((*old).clone(), new.clone()));
        renamed_abs.insert(abs.clone());
        if apply {
            fs::write(&target, &text).map_err(|e| format!("{}: {e}", target.display()))?;
            fs::remove_file(abs).map_err(|e| format!("{}: {e}", abs.display()))?;
            let meta = PathBuf::from(format!("{}.meta", abs.display()));
            if meta.is_file() {
                let _ = fs::rename(&meta, format!("{}.meta", target.display()));
            }
        }
    }
    if apply {
        for (path, t) in &after {
            if !renamed_abs.contains(path) {
                fs::write(path, t).map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
    }

    // the catalog follows
    if let Some(project) = &project {
        let cat_path = project.catalog_path();
        if let Ok(mut cat) = Catalog::load_or_empty(&cat_path) {
            let by_path: BTreeMap<String, String> = cat
                .iter()
                .map(|(g, e)| (e.path.clone(), g.clone()))
                .collect();
            for (old, (new, hash)) in &moved {
                if let Some(g) = by_path.get(old)
                    && let Some(e) = cat.entry_mut(g)
                {
                    e.path = new.clone();
                    e.kind = crate::kind::kinds::PREFAB;
                    e.hash = hash.clone();
                    out.catalog_updated += 1;
                }
            }
            // a rewritten file keeps a fresh hash when it was fresh
            for (path, t) in &after {
                if renamed_abs.contains(path) {
                    continue;
                }
                let Some(rel) = asset_rel(path, &asset_roots) else {
                    continue;
                };
                let Some(g) = by_path.get(&rel) else {
                    continue;
                };
                let old_hash = texts.get(path).map(|o| hash_bytes(o.as_bytes()));
                if let Some(e) = cat.entry_mut(g)
                    && Some(&e.hash) == old_hash.as_ref()
                {
                    e.hash = hash_bytes(t.as_bytes());
                    out.catalog_updated += 1;
                }
            }
            if apply && out.catalog_updated > 0 {
                cat.save(&cat_path).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    const PREFAB: &str = "( version: 1, role: Prefab, name: \"Crate\", entities: [ ( id: \"c\", name: \"Crate\", components: {} ) ] )\n";
    const LEVEL_USED: &str = "( version: 1, role: Level, name: \"Pad\", entities: [ ( id: \"p\", name: \"Pad\", components: {} ) ] )\n";
    const HALL: &str = "( version: 1, role: Level, name: \"Hall\", entities: [\n  ( id: \"a\", name: \"A\", of: \"prefabs/crate.scene.ron\" ),\n  ( id: \"b\", name: \"B\", of: \"prefabs/pad.scene.ron\" ),\n] )\n";

    fn fixture() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        w(
            r,
            "Prism.toml",
            "[project]\nname = \"x\"\nprism = \"0.8\"\nbevy = \"0.19\"\n",
        );
        w(r, "assets/prefabs/crate.scene.ron", PREFAB);
        w(r, "assets/prefabs/pad.scene.ron", LEVEL_USED);
        w(r, "assets/levels/hall.scene.ron", HALL);
        w(
            r,
            "scripts/main.gobo",
            "fn f() { let e = scene::instantiate(asset::prefab(\"prefabs/crate.scene.ron\"), Vec3::zero()) }\n",
        );
        w(
            r,
            "src/main.rs",
            "const L: &str = \"levels/hall.scene.ron\"; const C: &str = \"prefabs/crate.scene.ron\";\n",
        );
        d
    }

    #[test]
    fn a_prefab_in_use_is_renamed_and_its_references_follow() {
        let d = fixture();
        let dry = prefabs(d.path(), false).unwrap();
        assert_eq!(dry.renamed.len(), 2, "{dry:?}");
        assert!(
            d.path().join("assets/prefabs/crate.scene.ron").is_file(),
            "a dry run writes nothing"
        );
        let done = prefabs(d.path(), true).unwrap();
        assert_eq!(done.renamed, dry.renamed);
        assert!(d.path().join("assets/prefabs/crate.prefab.ron").is_file());
        assert!(!d.path().join("assets/prefabs/crate.scene.ron").exists());
        let hall = fs::read_to_string(d.path().join("assets/levels/hall.scene.ron")).unwrap();
        assert!(hall.contains("of: \"prefabs/crate.prefab.ron\""), "{hall}");
        assert!(hall.contains("of: \"prefabs/pad.prefab.ron\""), "{hall}");
        // the level stays a level; the level that was instanced is a prefab now
        let pad = fs::read_to_string(d.path().join("assets/prefabs/pad.prefab.ron")).unwrap();
        assert!(pad.contains("role: Prefab"), "{pad}");
        assert_eq!(done.role_fixed, ["prefabs/pad.scene.ron"]);
        let gobo = fs::read_to_string(d.path().join("scripts/main.gobo")).unwrap();
        assert!(
            gobo.contains("asset::prefab(\"prefabs/crate.prefab.ron\")"),
            "{gobo}"
        );
        let rs = fs::read_to_string(d.path().join("src/main.rs")).unwrap();
        assert!(
            rs.contains("\"prefabs/crate.prefab.ron\"") && rs.contains("\"levels/hall.scene.ron\"")
        );
        // idempotent: a second run has nothing to do
        assert_eq!(prefabs(d.path(), true).unwrap(), PrefabMigration::default());
    }

    #[test]
    fn a_reference_to_a_vanished_scene_follows_the_prefab_that_replaced_it() {
        let d = fixture();
        w(d.path(), "assets/prefabs/old.prefab.ron", PREFAB);
        w(
            d.path(),
            "assets/levels/two.scene.ron",
            "( version: 1, role: Level, name: \"Two\", entities: [ ( id: \"a\", name: \"A\", of: \"prefabs/old.scene.ron\" ) ] )\n",
        );
        let done = prefabs(d.path(), true).unwrap();
        let two = fs::read_to_string(d.path().join("assets/levels/two.scene.ron")).unwrap();
        assert!(two.contains("prefabs/old.prefab.ron"), "{two}");
        assert!(
            done.rewritten
                .iter()
                .any(|(f, _)| f.ends_with("two.scene.ron"))
        );
    }

    #[test]
    fn a_prefab_with_two_roots_is_reported() {
        let d = fixture();
        w(
            d.path(),
            "assets/prefabs/crate.scene.ron",
            "( version: 1, role: Prefab, name: \"C\", entities: [ ( id: \"a\", name: \"A\", components: {} ), ( id: \"b\", name: \"B\", components: {} ) ] )\n",
        );
        let done = prefabs(d.path(), false).unwrap();
        assert!(
            done.warnings.iter().any(|w| w.contains("2 root")),
            "{done:?}"
        );
    }
}
