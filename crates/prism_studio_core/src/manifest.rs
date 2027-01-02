//! `Prism.toml` (proposal §1.2).
//!
//! Two views of the same file:
//!
//! - [`Manifest`]: typed, read through serde. Unknown keys are tolerated (a newer Studio may add
//!   some); [`ManifestDoc::unknown_keys`] lists them so `prism check` can flag typos.
//! - [`ManifestDoc`]: the **lossless** document. The Studio rewrites the manifest often, so edits
//!   go through `toml_edit` and keep comments, order and spacing; one edit changes one line.
//!
//! The manifest is versioned by a top-level `format = 1`. A missing `format` means 1.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use toml_edit::{Document, DocumentMut, Item, Value};

use crate::error::{Error, Result, SourceError};
use crate::versions::MANIFEST_FORMAT;

pub const MANIFEST_FILE: &str = "Prism.toml";

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Manifest {
    /// The manifest format; absent means 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<u32>,
    pub project: ProjectSection,
    #[serde(default)]
    pub assets: AssetsSection,
    #[serde(default)]
    pub scripts: ScriptsSection,
    #[serde(default)]
    pub studio: StudioSection,
    #[serde(default)]
    pub targets: BTreeMap<String, Target>,
    /// How `prism export` packages the game (S14).
    #[serde(default)]
    pub export: ExportSection,
    #[serde(default)]
    pub checks: ChecksSection,
    /// The packages the project asks for (K1): id to version requirement, or a linked folder.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub packages: BTreeMap<String, crate::pkg::PackageDep>,
}

impl Manifest {
    pub fn format_version(&self) -> u32 {
        self.format.unwrap_or(1)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct ProjectSection {
    pub name: String,
    /// The Prism version (minor) this project targets.
    #[serde(default)]
    pub prism: Option<String>,
    /// The Bevy version (minor) this project targets.
    #[serde(default)]
    pub bevy: Option<String>,
    /// Asset path (relative to an asset root) of the scene the game opens first.
    #[serde(default)]
    pub startup_scene: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct AssetsSection {
    /// Project-relative directories mounted as asset roots. The first is the primary root: it
    /// holds `catalog.ron`.
    #[serde(default = "default_roots")]
    pub roots: Vec<String>,
    /// Globs (relative to an asset root) of files that are not assets.
    #[serde(default)]
    pub ignore: Vec<String>,
}

fn default_roots() -> Vec<String> {
    vec!["assets".into()]
}

impl Default for AssetsSection {
    fn default() -> Self {
        Self {
            roots: default_roots(),
            ignore: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ScriptsSection {
    /// Project-relative Gobo module root: module path = file path.
    #[serde(default = "default_scripts_root")]
    pub root: String,
    #[serde(default)]
    pub fuel_per_frame: Option<u64>,
    /// Modules compiled in deterministic mode.
    #[serde(default)]
    pub deterministic: Vec<String>,
}

fn default_scripts_root() -> String {
    "assets/scripts".into()
}

impl Default for ScriptsSection {
    fn default() -> Self {
        Self {
            root: default_scripts_root(),
            fuel_per_frame: None,
            deterministic: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EditWorld {
    /// Schema-driven; the Studio never links the game (default).
    #[default]
    Stock,
    /// Links the project's crate (§4.2).
    Project,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayMode {
    /// Always a separate process (§2.2).
    #[default]
    Process,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct StudioSection {
    #[serde(default)]
    pub edit_world: EditWorld,
    #[serde(default)]
    pub play: PlayMode,
    /// Project-relative directories with Studio extensions (Gobo).
    #[serde(default = "default_extensions")]
    pub extensions: Vec<String>,
}

fn default_extensions() -> Vec<String> {
    vec!["extensions".into()]
}

impl Default for StudioSection {
    fn default() -> Self {
        Self {
            edit_world: EditWorld::default(),
            play: PlayMode::default(),
            extensions: default_extensions(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Target {
    #[serde(default = "default_profile")]
    pub profile: String,
    #[serde(default)]
    pub platforms: Vec<String>,
    /// Cargo features of the game for this build profile (S14). `studio` is refused: the link
    /// to the Studio never ships.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
}

/// `[export]`: what the packaged game is called and carries (S14).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct ExportSection {
    /// The name of the app (`Halflight.app`); default: the project's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The bundle identifier (`com.studio.halflight`); default `dev.prism.<name>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    /// The marketing version (`1.2.0`); default: the Cargo package's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The build number: a whole number that only goes up. Exporting with `--bump` (or the
    /// dialog's box) adds one and writes it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<u32>,
    /// A PNG, project-relative or an asset path (512 px or more).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The Mac App Store category (`public.app-category.games`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// The build profile exported by default (a `[targets.<name>]`); default `release`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// What is exported when nobody says it: `android` or `web`; default: this computer's system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// Asset path globs that always ship (what the reference graph cannot see: a path built at run
    /// time).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include: Vec<String>,
    /// Asset path globs that never ship.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<String>,
    /// An asset bigger than this many megabytes is warned about (default 8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oversize_mb: Option<f64>,
    /// Who made it (the company or the person): in the report and `prism-export.json`, and the
    /// default of the copyright line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// `NSHumanReadableCopyright` of the bundle (`© 2026 Studio`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copyright: Option<String>,
    /// One or two sentences about the game (`NSHumanReadableDescription`, the report).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The oldest macOS that runs it (`LSMinimumSystemVersion`, default `12.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_macos: Option<String>,
    /// Strip the symbols of the binary in the bundle (default on: the symbols are most of a
    /// release binary). The build in Cargo's target directory is left as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strip: Option<bool>,
    /// Also write a zip (the panel's switch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zip: Option<bool>,
    /// Drop the assets nothing references (default on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prune: Option<bool>,
    /// Add one to the build number after every successful export (the panel's switch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_bump: Option<bool>,
    /// Where the exports go, from the project folder (default `dist/<profile>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<String>,
    /// `[export.android]`: what only a phone asks.
    #[serde(default, skip_serializing_if = "AndroidSection::is_empty")]
    pub android: AndroidSection,
}

/// `[export.android]`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct AndroidSection {
    /// How the screen is held: `landscape` (default), `portrait` or `any`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<String>,
    /// Build the release library for size (default on); `false` takes the game's own profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small: Option<bool>,
    /// `<meta-data>` of the app, such as your app id at an ad network; it replaces the value a
    /// package comes with.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub meta_data: std::collections::BTreeMap<String, String>,
}

impl AndroidSection {
    fn is_empty(&self) -> bool {
        *self == AndroidSection::default()
    }
}

fn default_profile() -> String {
    "release".into()
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct ChecksSection {
    #[serde(default)]
    pub goldens: Option<String>,
    #[serde(default)]
    pub tolerance: Option<Tolerance>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct Tolerance {
    /// Fraction of pixels allowed to differ.
    pub max_pixels: f64,
    /// Largest allowed per-channel difference, in 0..=255.
    pub max_level: u8,
}

/// Parse the text of a manifest. `file` is only used in error messages.
pub fn parse_manifest(file: &Path, text: &str) -> Result<Manifest> {
    let manifest: Manifest = toml_edit::de::from_str(text).map_err(|e| {
        let mut err = SourceError::new(file, e.message().to_string());
        if let Some(span) = e.span() {
            err = err.at(text, span.start);
        }
        Error::Source(err)
    })?;
    if manifest.format_version() > MANIFEST_FORMAT {
        return Err(Error::NewerFormat {
            file: file.to_path_buf(),
            found: manifest.format_version(),
            supported: MANIFEST_FORMAT,
        });
    }
    if manifest.project.name.trim().is_empty() {
        return Err(SourceError::new(file, "`project.name` must not be empty").into());
    }
    Ok(manifest)
}

/// A key the schema does not know, with its position.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UnknownKey {
    /// Dotted path, e.g. `project.startup_sene`.
    pub path: String,
    pub line: usize,
    pub column: usize,
}

/// The manifest as a lossless document plus its typed reading.
#[derive(Clone, Debug)]
pub struct ManifestDoc {
    path: PathBuf,
    /// What is on disk (or was last saved): `save` skips the write when nothing changed.
    saved: String,
    doc: DocumentMut,
    manifest: Manifest,
}

impl ManifestDoc {
    pub fn load(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let text = std::fs::read_to_string(&path).map_err(|e| Error::io(&path, e))?;
        Self::parse(path, &text)
    }

    pub fn parse(path: impl Into<PathBuf>, text: &str) -> Result<Self> {
        let path = path.into();
        let doc = text.parse::<DocumentMut>().map_err(|e| {
            let mut err = SourceError::new(&path, e.message().to_string());
            if let Some(span) = e.span() {
                err = err.at(text, span.start);
            }
            Error::Source(err)
        })?;
        let manifest = parse_manifest(&path, text)?;
        Ok(Self {
            path,
            saved: text.to_string(),
            doc,
            manifest,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The document as it would be written now, comments and all.
    pub fn text(&self) -> String {
        self.doc.to_string()
    }

    pub fn is_dirty(&self) -> bool {
        self.text() != self.saved
    }

    /// Set `a.b.c` to `value`, creating missing tables, keeping everything else byte for byte.
    /// The result is validated against the schema; on failure nothing changes.
    pub fn set(&mut self, key_path: &[&str], value: impl Into<Value>) -> Result<()> {
        let backup = self.doc.clone();
        let Some((leaf, parents)) = key_path.split_last() else {
            return Err(Error::Other("empty key path".into()));
        };
        let mut table = self.doc.as_table_mut();
        for key in parents {
            table = table
                .entry(key)
                .or_insert_with(|| Item::Table(toml_edit::Table::new()))
                .as_table_mut()
                .ok_or_else(|| Error::Other(format!("`{key}` is not a table")))?;
        }
        let value = value.into();
        match table.get_mut(leaf) {
            // Keep the decor (the comment after the value) of the old value.
            Some(Item::Value(old)) => {
                let decor = old.decor().clone();
                *old = value;
                *old.decor_mut() = decor;
            }
            _ => {
                table.insert(leaf, Item::Value(value));
            }
        }
        self.revalidate(backup)
    }

    /// Remove `a.b.c`; returns whether it existed.
    pub fn remove(&mut self, key_path: &[&str]) -> Result<bool> {
        let backup = self.doc.clone();
        let Some((leaf, parents)) = key_path.split_last() else {
            return Ok(false);
        };
        let mut table = self.doc.as_table_mut();
        for key in parents {
            match table.get_mut(key).and_then(Item::as_table_mut) {
                Some(next) => table = next,
                None => return Ok(false),
            }
        }
        let existed = table.remove(leaf).is_some();
        if existed {
            self.revalidate(backup)?;
        }
        Ok(existed)
    }

    /// Set (or clear, with `None`) `project.startup_scene`.
    pub fn set_startup_scene(&mut self, scene: Option<&str>) -> Result<()> {
        match scene {
            Some(path) => self.set(&["project", "startup_scene"], path),
            None => self.remove(&["project", "startup_scene"]).map(|_| ()),
        }
    }

    /// Set `[packages]."<id>"` to a version requirement (`^1`) or a linked folder.
    pub fn set_package(&mut self, id: &str, dep: &crate::pkg::PackageDep) -> Result<()> {
        let value: Value = match dep {
            crate::pkg::PackageDep::Req(r) => r.as_str().into(),
            crate::pkg::PackageDep::Link { path } => {
                let mut t = toml_edit::InlineTable::new();
                t.insert("path", path.as_str().into());
                Value::InlineTable(t)
            }
        };
        self.set(&["packages", id], value)
    }

    /// Remove `[packages]."<id>"`, and the table when it was the last one.
    pub fn remove_package(&mut self, id: &str) -> Result<bool> {
        let existed = self.remove(&["packages", id])?;
        let empty = self
            .doc
            .get("packages")
            .and_then(Item::as_table_like)
            .is_some_and(|t| t.is_empty());
        if empty {
            self.remove(&["packages"])?;
        }
        Ok(existed)
    }

    /// Set the manifest `format`, as the Upgrade assistant does.
    pub fn set_format(&mut self, format: u32) -> Result<()> {
        self.set(&["format"], i64::from(format))
    }

    fn revalidate(&mut self, backup: DocumentMut) -> Result<()> {
        match parse_manifest(&self.path, &self.doc.to_string()) {
            Ok(manifest) => {
                self.manifest = manifest;
                Ok(())
            }
            Err(e) => {
                self.doc = backup;
                Err(e)
            }
        }
    }

    /// Write the manifest if (and only if) it changed. Returns whether a write happened.
    pub fn save(&mut self) -> Result<bool> {
        let text = self.text();
        if text == self.saved {
            return Ok(false);
        }
        crate::util::write_atomic(&self.path, text.as_bytes())
            .map_err(|e| Error::io(&self.path, e))?;
        self.saved = text;
        Ok(true)
    }

    /// Keys the schema does not know (typos, or keys from a newer Studio), with positions.
    pub fn unknown_keys(&self) -> Vec<UnknownKey> {
        let text = self.text();
        let Ok(doc) = Document::parse(text.as_str()) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        walk_unknown(doc.as_table(), &SCHEMA, "", &text, &mut found);
        found
    }
}

enum Known {
    Leaf,
    Table(&'static [(&'static str, Known)]),
    /// A table whose keys are free-form (`[targets.<name>]`), each value following the schema.
    Named(&'static Known),
}

static TARGET: Known = Known::Table(&[
    ("profile", Known::Leaf),
    ("platforms", Known::Leaf),
    ("features", Known::Leaf),
]);

static SCHEMA: Known = Known::Table(&[
    ("format", Known::Leaf),
    (
        "project",
        Known::Table(&[
            ("name", Known::Leaf),
            ("prism", Known::Leaf),
            ("bevy", Known::Leaf),
            ("startup_scene", Known::Leaf),
        ]),
    ),
    (
        "assets",
        Known::Table(&[("roots", Known::Leaf), ("ignore", Known::Leaf)]),
    ),
    (
        "scripts",
        Known::Table(&[
            ("root", Known::Leaf),
            ("fuel_per_frame", Known::Leaf),
            ("deterministic", Known::Leaf),
        ]),
    ),
    (
        "studio",
        Known::Table(&[
            ("edit_world", Known::Leaf),
            ("play", Known::Leaf),
            ("extensions", Known::Leaf),
        ]),
    ),
    ("targets", Known::Named(&TARGET)),
    (
        "export",
        Known::Table(&[
            ("title", Known::Leaf),
            ("identifier", Known::Leaf),
            ("version", Known::Leaf),
            ("build", Known::Leaf),
            ("icon", Known::Leaf),
            ("category", Known::Leaf),
            ("target", Known::Leaf),
            ("include", Known::Leaf),
            ("exclude", Known::Leaf),
            ("oversize_mb", Known::Leaf),
            ("author", Known::Leaf),
            ("copyright", Known::Leaf),
            ("description", Known::Leaf),
            ("min_macos", Known::Leaf),
            ("strip", Known::Leaf),
            ("zip", Known::Leaf),
            ("prune", Known::Leaf),
            ("auto_bump", Known::Leaf),
            ("out", Known::Leaf),
            ("platform", Known::Leaf),
            (
                "android",
                Known::Table(&[
                    ("orientation", Known::Leaf),
                    ("small", Known::Leaf),
                    ("meta_data", Known::Named(&Known::Leaf)),
                ]),
            ),
        ]),
    ),
    ("packages", Known::Named(&Known::Leaf)),
    (
        "checks",
        Known::Table(&[
            ("goldens", Known::Leaf),
            (
                "tolerance",
                Known::Table(&[("max_pixels", Known::Leaf), ("max_level", Known::Leaf)]),
            ),
        ]),
    ),
]);

fn walk_unknown(
    table: &dyn toml_edit::TableLike,
    schema: &Known,
    prefix: &str,
    text: &str,
    out: &mut Vec<UnknownKey>,
) {
    for (name, item) in table.iter() {
        let child_schema = match schema {
            Known::Table(fields) => fields.iter().find(|(k, _)| *k == name).map(|(_, s)| s),
            Known::Named(inner) => Some(*inner),
            Known::Leaf => Some(&Known::Leaf),
        };
        let path = if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix}.{name}")
        };
        match child_schema {
            None => {
                let offset = table
                    .get_key_value(name)
                    .and_then(|(k, _)| k.span())
                    .map_or(0, |s| s.start);
                let (line, column) = crate::util::line_col(text, offset);
                out.push(UnknownKey { path, line, column });
            }
            Some(child) => {
                if let Some(inner) = item.as_table_like() {
                    walk_unknown(inner, child, &path, text, out);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"# Prism.toml of the sample
format = 1

[project]
name          = "halflight"   # the game
prism         = "0.9"
bevy          = "0.20"
startup_scene = "scenes/levels/hall.scene.ron"

[assets]
roots   = ["assets"]
ignore  = ["**/*.psd", "**/.DS_Store"]

[scripts]
root           = "assets/scripts"
fuel_per_frame = 2_000_000
deterministic  = ["game::sim"]

[studio]
edit_world = "stock"
play       = "process"
extensions = ["extensions"]

[targets.desktop]  
profile = "release"
platforms = ["macos-aarch64"]

[checks]
goldens   = "tests/goldens"
tolerance = { max_pixels = 0.0005, max_level = 1 }
"#;

    fn doc(text: &str) -> ManifestDoc {
        ManifestDoc::parse("Prism.toml", text).unwrap()
    }

    fn changed_lines(a: &str, b: &str) -> usize {
        let (a, b): (Vec<_>, Vec<_>) = (a.lines().collect(), b.lines().collect());
        assert_eq!(a.len(), b.len(), "line count changed");
        a.iter().zip(&b).filter(|(x, y)| x != y).count()
    }

    #[test]
    fn parses_the_proposal_example() {
        let m = doc(SAMPLE);
        let m = m.manifest();
        assert_eq!(m.format, Some(1));
        assert_eq!(m.project.name, "halflight");
        assert_eq!(
            m.project.startup_scene.as_deref(),
            Some("scenes/levels/hall.scene.ron")
        );
        assert_eq!(m.scripts.fuel_per_frame, Some(2_000_000));
        assert_eq!(m.scripts.deterministic, ["game::sim"]);
        assert_eq!(m.studio.edit_world, EditWorld::Stock);
        assert_eq!(m.targets["desktop"].platforms, ["macos-aarch64"]);
        assert_eq!(m.checks.tolerance.unwrap().max_level, 1);
    }

    #[test]
    fn defaults_fill_the_optional_sections() {
        let m = doc("[project]\nname = \"x\"\n");
        let m = m.manifest();
        assert_eq!(m.format_version(), 1);
        assert_eq!(m.assets.roots, ["assets"]);
        assert_eq!(m.scripts.root, "assets/scripts");
        assert_eq!(m.studio.extensions, ["extensions"]);
    }

    #[test]
    fn untouched_document_round_trips_byte_for_byte() {
        let d = doc(SAMPLE);
        assert_eq!(d.text(), SAMPLE);
        assert!(!d.is_dirty());
    }

    #[test]
    fn one_edit_changes_one_line_and_keeps_comments_and_order() {
        let mut d = doc(SAMPLE);
        d.set(
            &["project", "startup_scene"],
            "scenes/levels/vault.scene.ron",
        )
        .unwrap();
        let out = d.text();
        assert_eq!(changed_lines(SAMPLE, &out), 1);
        assert!(out.contains("startup_scene = \"scenes/levels/vault.scene.ron\""));
        assert!(out.contains("# Prism.toml of the sample"));
        assert!(out.contains("name          = \"halflight\"   # the game"));
        assert_eq!(
            d.manifest().project.startup_scene.as_deref(),
            Some("scenes/levels/vault.scene.ron")
        );
    }

    #[test]
    fn editing_a_value_keeps_its_trailing_comment() {
        let mut d = doc(SAMPLE);
        d.set(&["project", "name"], "ember").unwrap();
        assert!(d.text().contains("\"ember\"   # the game"), "{}", d.text());
        assert_eq!(changed_lines(SAMPLE, &d.text()), 1);
    }

    #[test]
    fn set_creates_a_missing_key_and_a_missing_table() {
        let mut d = doc("[project]\nname = \"x\" # c\n");
        d.set(&["project", "prism"], "0.9").unwrap();
        d.set(&["studio", "edit_world"], "project").unwrap();
        let out = d.text();
        assert!(
            out.starts_with("[project]\nname = \"x\" # c\nprism = \"0.9\"\n"),
            "{out}"
        );
        assert!(out.contains("[studio]\nedit_world = \"project\""), "{out}");
        assert_eq!(d.manifest().studio.edit_world, EditWorld::Project);
    }

    #[test]
    fn remove_drops_only_that_line() {
        let mut d = doc(SAMPLE);
        assert!(d.set_startup_scene(None).is_ok());
        assert!(!d.text().contains("startup_scene"));
        assert_eq!(SAMPLE.lines().count() - d.text().lines().count(), 1);
        assert!(!d.remove(&["nope", "x"]).unwrap());
    }

    #[test]
    fn an_edit_that_breaks_the_schema_is_rejected_and_rolled_back() {
        let mut d = doc(SAMPLE);
        let err = d.set(&["studio", "edit_world"], "banana").unwrap_err();
        assert!(err.to_string().contains("banana"), "{err}");
        assert_eq!(d.text(), SAMPLE);
        assert_eq!(d.manifest().studio.edit_world, EditWorld::Stock);
    }

    #[test]
    fn save_writes_only_when_dirty_and_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Prism.toml");
        std::fs::write(&path, SAMPLE).unwrap();
        let mut d = ManifestDoc::load(&path).unwrap();
        assert!(!d.save().unwrap());
        d.set(&["project", "bevy"], "0.21").unwrap();
        assert!(d.is_dirty());
        assert!(d.save().unwrap());
        assert!(!d.is_dirty());
        let on_disk = std::fs::read_to_string(&path).unwrap();
        assert_eq!(changed_lines(SAMPLE, &on_disk), 1);
        assert!(!d.save().unwrap());
        let leftovers: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(leftovers.len(), 1, "temporary file left behind");
    }

    #[test]
    fn syntax_errors_carry_file_and_line() {
        let err = ManifestDoc::parse(
            "Prism.toml",
            "[project]\nname = \"x\"\n[assets\nroots = []\n",
        )
        .unwrap_err();
        let Error::Source(e) = err else {
            panic!("{err:?}")
        };
        assert_eq!(e.line, Some(3), "{e}");
        assert!(e.to_string().starts_with("Prism.toml:3:"), "{e}");
    }

    #[test]
    fn schema_errors_carry_file_and_line() {
        let text = "[project]\nname = \"x\"\n\n[studio]\nedit_world = \"banana\"\n";
        let err = ManifestDoc::parse("Prism.toml", text).unwrap_err();
        let Error::Source(e) = err else {
            panic!("{err:?}")
        };
        assert_eq!(e.line, Some(5), "{e}");
        assert!(e.message.contains("banana"), "{e}");
    }

    #[test]
    fn missing_project_table_is_an_error() {
        let err = ManifestDoc::parse("Prism.toml", "format = 1\n").unwrap_err();
        assert!(err.to_string().contains("project"), "{err}");
    }

    #[test]
    fn a_newer_format_is_reported_as_such() {
        let err =
            ManifestDoc::parse("Prism.toml", "format = 9\n[project]\nname = \"x\"\n").unwrap_err();
        assert!(
            matches!(err, Error::NewerFormat { found: 9, .. }),
            "{err:?}"
        );
    }

    #[test]
    fn the_keys_of_a_phone_are_known() {
        let text = "format = 1\n[project]\nname = \"g\"\nprism = \"0.9\"\n[export]\nplatform = \"android\"\n\
                    [export.android]\norientation = \"portrait\"\nsmall = false\n[export.android.meta_data]\n\"a.b.C\" = \"1\"\n";
        let d = ManifestDoc::parse("Prism.toml", text).unwrap();
        assert!(d.unknown_keys().is_empty(), "{:?}", d.unknown_keys());
    }

    #[test]
    fn unknown_keys_are_listed_with_positions() {
        let text = "[project]\nname = \"x\"\nstartup_sene = \"a\"\n\n[targets.web]\nprofile = \"release\"\nwat = 1\n";
        let d = doc(text);
        let keys = d.unknown_keys();
        assert_eq!(
            keys,
            vec![
                UnknownKey {
                    path: "project.startup_sene".into(),
                    line: 3,
                    column: 1
                },
                UnknownKey {
                    path: "targets.web.wat".into(),
                    line: 7,
                    column: 1
                },
            ]
        );
        assert!(doc(SAMPLE).unknown_keys().is_empty());
    }

    /// Every key of `[export]` that the struct reads is a known key: the schema walked by `prism check` follows `ExportSection` (pavio-jogo-nir: `prune` was documented and read, yet reported as unknown).
    #[test]
    fn every_export_key_the_struct_reads_is_known() {
        let text = "[project]\nname = \"x\"\nprism = \"0.9\"\nbevy = \"0.20\"\nstartup_scene = \"s.scene.ron\"\n[export]\ntitle = \"T\"\nidentifier = \"a.b\"\nversion = \"1.0.0\"\nbuild = 1\nicon = \"i.png\"\ncategory = \"c\"\ntarget = \"release\"\ninclude = [\"**/*\"]\nexclude = []\noversize_mb = 8.0\nauthor = \"a\"\ncopyright = \"c\"\ndescription = \"d\"\nmin_macos = \"12.0\"\nstrip = true\nzip = false\nprune = true\nauto_bump = false\nout = \"dist\"\n";
        let d = doc(text);
        assert!(d.unknown_keys().is_empty(), "{:?}", d.unknown_keys());
        // and the struct really reads all of them (a key added to one side only is caught here)
        let m = parse_manifest(Path::new("Prism.toml"), text).unwrap();
        let e = m.export;
        assert_eq!(
            (e.prune, e.strip, e.zip, e.auto_bump),
            (Some(true), Some(true), Some(false), Some(false))
        );
        assert_eq!(
            (
                e.author.as_deref(),
                e.min_macos.as_deref(),
                e.out.as_deref()
            ),
            (Some("a"), Some("12.0"), Some("dist"))
        );
    }
}
