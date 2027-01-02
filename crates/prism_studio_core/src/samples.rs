//! Samples (session S17): projects the Welcome screen opens to look at, or copies to keep.
//!
//! A sample is Volley (the game next to this repository) or one of the project templates. *Opening*
//! one makes a fresh copy in the Studio's cache (`<config>/samples/<id>`, made again every time, so
//! nothing done to it is kept and the original is never touched); *copying* one writes an editable
//! project where the person chooses.

use std::fs;
use std::path::{Path, PathBuf};

use crate::engine::Engine;
use crate::templates;

/// What a sample is made of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A folder to copy (Volley).
    Folder(PathBuf),
    /// A project template, generated.
    Template(&'static str),
}

/// A project to look at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    pub id: String,
    pub name: String,
    pub description: String,
    pub source: Source,
}

/// Where Volley is: `PRISM_STUDIO_VOLLEY`, or the sibling checkout.
pub fn volley_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("PRISM_STUDIO_VOLLEY")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../volley"));
    dir.join("Prism.toml").is_file().then_some(dir)
}

/// The samples this computer has: Volley when it is there, then the four templates.
pub fn all() -> Vec<Sample> {
    let mut out = Vec::new();
    if let Some(dir) = volley_dir() {
        out.push(Sample {
            id: "volley".into(),
            name: "Volley".into(),
            description: "A small complete shooter: menus, three levels, difficulty, settings, saved scores. Prism for the look, Gobo \
                          for the game, every screen authored in the Studio."
                .into(),
            source: Source::Folder(dir),
        });
    }
    for t in templates::all() {
        out.push(Sample {
            id: t.id.into(),
            name: t.name.into(),
            description: t.tagline.into(),
            source: Source::Template(t.id),
        });
    }
    out
}

pub fn get(id: &str) -> Option<Sample> {
    all().into_iter().find(|s| s.id == id)
}

/// Folders a copy of a game never takes: build output, git, generated crates and the links of installed packages.
const SKIP: [&str; 7] = [
    "target",
    ".git",
    ".prism",
    ".beads",
    ".obsidian",
    "node_modules",
    "pkg",
];

fn copy_tree(from: &Path, to: &Path, top: bool) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)?.flatten() {
        let name = e.file_name();
        let name_s = name.to_string_lossy();
        let ty = e.file_type()?;
        // a symlink is generated (scripts/pkg links to the installed packages)
        if ty.is_symlink() {
            continue;
        }
        if ty.is_dir() {
            // `pkg` is only generated inside `scripts/`
            if SKIP.contains(&&*name_s) && (&*name_s != "pkg" || from.ends_with("scripts")) {
                continue;
            }
            copy_tree(&e.path(), &to.join(&name), false)?;
        } else if !(top && name_s == "Cargo.lock") {
            fs::copy(e.path(), to.join(&name))?;
        }
    }
    Ok(())
}

/// A relative `path = "../x"` of a manifest made absolute from `base` (the folder the copy was made from).
fn absolute_paths(text: &str, base: &Path) -> String {
    let parent = base.parent().unwrap_or(base);
    let mut out = String::new();
    for line in text.lines() {
        let mut line = line.to_string();
        while let Some(i) = line.find("path = \"../") {
            let start = i + "path = \"".len();
            let rest = &line[start + 3..];
            line = format!("{}{}/{}", &line[..start], parent.display(), rest);
        }
        out += &line;
        out.push('\n');
    }
    out
}

/// Writes the sample as a project in `dir` (made if missing; it must be empty or new).
pub fn write(sample: &Sample, dir: &Path, from: &Engine) -> Result<(), String> {
    match &sample.source {
        Source::Template(id) => {
            let t = templates::get(id).ok_or_else(|| format!("no template {id}"))?;
            let name = crate::scaffold::name_from_dir(dir);
            templates::create(dir, &name, t, from, None).map(|_| ())
        }
        Source::Folder(src) => {
            if dir.join("Prism.toml").exists() {
                return Err(format!("{} already holds a project", dir.display()));
            }
            copy_tree(src, dir, true).map_err(|e| format!("{}: {e}", dir.display()))?;
            for f in ["Cargo.toml", "Prism.toml", "prism.lock"] {
                if let Ok(text) = fs::read_to_string(dir.join(f)) {
                    fs::write(dir.join(f), absolute_paths(&text, src))
                        .map_err(|e| format!("{f}: {e}"))?;
                }
            }
            Ok(())
        }
    }
}

/// A fresh copy of the sample in `<cache>/samples/<id>`, for the Studio to open: what was there is
/// replaced. Returns the folder.
pub fn fresh_copy(sample: &Sample, cache: &Path, from: &Engine) -> Result<PathBuf, String> {
    let dir = cache.join("samples").join(&sample.id);
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    write(sample, &dir, from)?;
    dir.canonicalize().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_of_a_manifest_become_absolute() {
        let out = absolute_paths(
            "a = { path = \"../prism/crates/x\", f = 1 }\nb = \"keep\"\n[x]\n\"p\" = { path = \"../prism-studio/packages/y\" }\n",
            Path::new("/w/volley"),
        );
        assert_eq!(
            out,
            "a = { path = \"/w/prism/crates/x\", f = 1 }\nb = \"keep\"\n[x]\n\"p\" = { path = \"/w/prism-studio/packages/y\" }\n"
        );
    }

    #[test]
    fn the_templates_are_samples() {
        let ids: Vec<_> = all().into_iter().map(|s| s.id).collect();
        for t in templates::all() {
            assert!(ids.iter().any(|i| i == t.id), "{}", t.id);
        }
    }
}
