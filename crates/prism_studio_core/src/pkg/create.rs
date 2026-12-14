//! `prism pkg new`: the files of an empty package (K1).

use std::fs;
use std::path::Path;

use super::package::{Kind, PackageManifest, PkgError, check_id};
use super::semver::Version;

/// Writes a package folder into `dir` (created; it may exist if it holds none of the files):
/// `package.toml`, `README.md`, `CHANGELOG.md` and a folder per content kind with a sample file.
/// Returns what it wrote, relative to `dir`.
pub fn new_package(
    dir: &Path,
    id: &str,
    name: Option<&str>,
    kinds: &[Kind],
) -> Result<Vec<String>, PkgError> {
    check_id(id).map_err(PkgError::Other)?;
    let kinds: Vec<Kind> = if kinds.is_empty() {
        vec![Kind::AssetPack]
    } else {
        kinds.to_vec()
    };
    if let Some(k) = kinds.iter().find(|k| k.unsupported().is_some()) {
        return Err(PkgError::Unsupported {
            package: id.to_string(),
            what: format!("kind `{}`", k.id()),
            why: k.unsupported().unwrap_or("not built yet").into(),
        });
    }
    let mut m = PackageManifest {
        id: id.to_string(),
        version: Version::new(0, 1, 0),
        name: name
            .map(String::from)
            .unwrap_or_else(|| id.rsplit('.').next().unwrap_or(id).to_string()),
        description: "What this package gives a project, in a sentence.".into(),
        authors: Vec::new(),
        license: Some("MIT OR Apache-2.0".into()),
        tags: Vec::new(),
        kinds: kinds.clone(),
        requires: Default::default(),
        depends: Default::default(),
        provides: Vec::new(),
        permissions: Vec::new(),
        thumbnail: None,
        gallery: Vec::new(),
        contents: Default::default(),
    };
    let mut files: Vec<(String, String)> = Vec::new();
    if kinds
        .iter()
        .any(|k| !matches!(k, Kind::ScriptLibrary | Kind::EditorTool))
    {
        m.contents.assets = Some("assets/".into());
        files.push((
            "assets/README.md".into(),
            format!("Assets of {id}. Everything in this folder is read as `pkg://{id}/…` in a project.\nReference your own files by that path, for example `pkg://{id}/materials/grid.mat.ron`.\n"),
        ));
    }
    if kinds.contains(&Kind::ScriptLibrary) {
        m.contents.scripts = Some("scripts/".into());
        files.push((
            "scripts/lib.gobo".into(),
            format!(
                "// Gobo module of {id}. A project writes `use pkg::{}::lib;`.\n",
                super::install::script_module(id)
            ),
        ));
    }
    if kinds.contains(&Kind::EditorTool) {
        m.contents.editor = Some("editor/".into());
        files.push((
            "editor/main.gobo".into(),
            crate::ext::TEMPLATE_MAIN.replace("{id}", id),
        ));
        // the API's types and docs, for the language server (completion and hover in `main.gobo`)
        files.push(("editor/host.goboi".into(), crate::ext::api::goboi()));
    }
    files.push(("package.toml".into(), m.to_toml()));
    files.push((
        "README.md".into(),
        format!("# {}\n\n{}\n", m.name, m.description),
    ));
    files.push((
        "CHANGELOG.md".into(),
        format!("# Changelog\n\n## {}\n\n- First version.\n", m.version),
    ));
    for (rel, _) in &files {
        if dir.join(rel).exists() {
            return Err(PkgError::Other(format!(
                "{} already exists",
                dir.join(rel).display()
            )));
        }
    }
    let mut written = Vec::new();
    for (rel, text) in files {
        let path = dir.join(&rel);
        if let Some(d) = path.parent() {
            fs::create_dir_all(d).map_err(|e| PkgError::io(d, e))?;
        }
        fs::write(&path, text).map_err(|e| PkgError::io(&path, e))?;
        written.push(rel);
    }
    written.sort();
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pkg::Package;

    #[test]
    fn a_new_package_loads_and_does_not_overwrite() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("p");
        let files = new_package(
            &dir,
            "me.thing",
            None,
            &[Kind::MaterialPack, Kind::ScriptLibrary],
        )
        .unwrap();
        assert!(
            files.contains(&"package.toml".to_string())
                && files.contains(&"scripts/lib.gobo".to_string())
        );
        let p = Package::load(&dir).unwrap();
        assert_eq!(p.manifest.id, "me.thing");
        assert_eq!(p.manifest.kinds, [Kind::MaterialPack, Kind::ScriptLibrary]);
        let e = new_package(&dir, "me.thing", None, &[])
            .unwrap_err()
            .to_string();
        assert!(e.contains("already exists"), "{e}");
        let e = new_package(&t.path().join("q"), "me.rt", None, &[Kind::Runtime])
            .unwrap_err()
            .to_string();
        assert!(e.contains("not supported yet"), "{e}");
        let files =
            new_package(&t.path().join("tool"), "me.tool", None, &[Kind::EditorTool]).unwrap();
        assert!(files.contains(&"editor/main.gobo".to_string()), "{files:?}");
        assert!(!files.iter().any(|f| f.starts_with("assets")), "{files:?}");
        Package::load(&t.path().join("tool")).unwrap();
        assert!(new_package(&t.path().join("r"), "nodot", None, &[]).is_err());
    }
}
