//! `package.toml` and the package folder (K1; the format of `docs/plugins-and-marketplace.md`).
//!
//! ```toml
//! [package]
//! id = "prism.ui-kit-dark"
//! version = "1.0.0"
//! name = "Dark UI kit"
//! kinds = ["ui-kit"]
//! requires = { studio = "^0.1", prism = "^0.9" }
//! depends = { "prism.noise" = "^1" }
//! provides = []
//! permissions = []
//! tags = ["ui", "dark"]
//!
//! [contents]
//! assets = "assets/"
//! scripts = "scripts/"
//! ```
//!
//! [`PackageManifest::parse`] says everything that is wrong at once, with the line of the first
//! syntax error. [`Package::load`] checks the folder too (the directories `[contents]` names, no
//! links, safe paths) and hashes it: the **content hash** is SHA-256 over the sorted
//! `(path, bytes)` of every file, so the same folder is the same hash on every machine and the
//! lockfile can pin it.
//!
//! Both code tiers install: editor tools (K2, Gobo in the Studio) and runtime packages (K3, a Rust
//! crate the game compiles in, see [`super::native`]).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::semver::{Version, VersionReq};
use crate::error::SourceError;
use crate::util::hex;

pub const PACKAGE_FILE: &str = "package.toml";

/// Most files in a package folder.
pub const MAX_FILES: usize = 20_000;

/// What a package is, for the Marketplace's filter and for what the Studio does with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// Textures, meshes, audio, prefabs, scenes: read-only assets at `pkg://<id>/…`.
    AssetPack,
    /// Materials, shaders and graphs (`.mat.ron`, `.wesl`, `.pgraph`).
    MaterialPack,
    /// A `.style.ron` and the widget prefabs that go with it.
    UiKit,
    /// Gobo modules a project `use`s.
    ScriptLibrary,
    /// Gobo tools, panels and generators that run in the Studio (K2): `[contents] editor`.
    EditorTool,
    /// Rust and Gobo that run in the game (K3).
    Runtime,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::AssetPack,
        Kind::MaterialPack,
        Kind::UiKit,
        Kind::ScriptLibrary,
        Kind::EditorTool,
        Kind::Runtime,
    ];

    /// The name in `package.toml`.
    pub fn id(self) -> &'static str {
        match self {
            Kind::AssetPack => "asset-pack",
            Kind::MaterialPack => "material-pack",
            Kind::UiKit => "ui-kit",
            Kind::ScriptLibrary => "script-library",
            Kind::EditorTool => "editor-tool",
            Kind::Runtime => "runtime",
        }
    }

    /// What the Marketplace calls it.
    pub fn label(self) -> &'static str {
        match self {
            Kind::AssetPack => "Asset pack",
            Kind::MaterialPack => "Material pack",
            Kind::UiKit => "UI kit",
            Kind::ScriptLibrary => "Script library",
            Kind::EditorTool => "Editor tool",
            Kind::Runtime => "Runtime",
        }
    }

    pub fn from_id(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == id)
    }

    /// Content only: nothing of the package runs.
    pub fn is_content(self) -> bool {
        !matches!(self, Kind::EditorTool | Kind::Runtime)
    }
}

/// What a package may ask to do (shown before install). Content packages ask for nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Permission {
    #[serde(rename = "fs:outside-project")]
    FsOutsideProject,
    #[serde(rename = "net")]
    Net,
    #[serde(rename = "process")]
    Process,
}

impl Permission {
    pub const ALL: [Permission; 3] = [
        Permission::FsOutsideProject,
        Permission::Net,
        Permission::Process,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Permission::FsOutsideProject => "fs:outside-project",
            Permission::Net => "net",
            Permission::Process => "process",
        }
    }

    /// What it lets the package do, for the details page.
    pub fn describe(self) -> &'static str {
        match self {
            Permission::FsOutsideProject => "read and write files outside the project",
            Permission::Net => "use the network",
            Permission::Process => "start other programs",
        }
    }

    pub fn from_id(id: &str) -> Option<Permission> {
        Permission::ALL.into_iter().find(|p| p.id() == id)
    }
}

/// What a package needs of the tools it runs in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Requires {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub studio: Option<VersionReq>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prism: Option<VersionReq>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gobo: Option<VersionReq>,
    /// The Bevy minor the package's crate is built against (`"0.20"`): a runtime package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bevy: Option<VersionReq>,
}

/// Where the parts of a package are, as paths inside the package folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contents {
    /// Assets, mounted at `pkg://<id>/…`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assets: Option<String>,
    /// Gobo modules, mounted at `pkg://<id>/scripts/…` and importable with `use`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scripts: Option<String>,
    /// A Rust crate the game compiles in (K3, kind `runtime`): a folder with a `Cargo.toml`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rust: Option<String>,
    /// Gobo modules that run in the Studio (K2): `main.gobo` is the entry, with `fn activate()`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    /// Files copied **into the project** when the package is installed (and taken away again on
    /// removal): a folder laid out like the project's asset folder. For what cannot be read in
    /// place from `pkg://`, such as a material with its own shader (a Prism limit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

/// The `[package]` table, validated.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageManifest {
    pub id: String,
    pub version: Version,
    pub name: String,
    pub description: String,
    pub authors: Vec<String>,
    pub license: Option<String>,
    pub tags: Vec<String>,
    pub kinds: Vec<Kind>,
    pub requires: Requires,
    pub depends: BTreeMap<String, VersionReq>,
    pub provides: Vec<String>,
    pub permissions: Vec<Permission>,
    /// The picture of the Marketplace card, relative to the package folder.
    pub thumbnail: Option<String>,
    /// More pictures, for the details page.
    pub gallery: Vec<String>,
    pub contents: Contents,
    /// `[rust]`: how the runtime crate is plugged in.
    pub rust: RustSpec,
    /// `[android]`: what the package adds to an Android export besides its crate.
    #[serde(default, skip_serializing_if = "AndroidSpec::is_empty")]
    pub android: AndroidSpec,
    /// `[[asset_kinds]]`: the kinds of asset file the package gives a project (a runtime package's
    /// loader reads them), so the Studio's browser and Details recognise them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asset_kinds: Vec<AssetKindDecl>,
}

/// One `[[asset_kinds]]` entry of a `package.toml`:
///
/// ```toml
/// [[asset_kinds]]
/// id = "SpriteSheet"          # the kind's id (as the catalog and `prism check` name it)
/// ext = ".sheet.ron"          # the file name ending (or a whole file name, without a dot)
/// name = "Sprite sheet"       # singular, for Details; default the id
/// label = "Sprite sheets"     # plural, for the browser's Type chips; default name + "s"
/// icon = "film"               # a Studio icon, by its name (`grid`, `frame`, `layers`…)
/// refs = "relative"           # "none" (default), "paths" (asset paths) or "relative" (to the file)
/// refs_base = "dir"           # with "relative": a field whose value is a folder prefixed to each path
/// preview = "first-image"     # the browser thumbnail: the first image the file references
/// preview_cell = "cell"       # crop it to the `(w, h)` this field holds (the first frame)
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetKindDecl {
    pub id: String,
    pub ext: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refs: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refs_base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_cell: Option<String>,
}

impl AssetKindDecl {
    /// The values `refs` takes.
    pub const REFS: [&'static str; 3] = ["none", "paths", "relative"];
    /// The values `preview` takes.
    pub const PREVIEWS: [&'static str; 1] = ["first-image"];

    /// The problems of this entry (empty: it is valid).
    pub fn problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        let at = format!("asset_kinds `{}`", self.id);
        if self.id.is_empty()
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            p.push(format!(
                "{at}: `id` must be a name of letters, digits and `_`"
            ));
        }
        let e = &self.ext;
        if e.len() < 2 || e.contains('/') || e.chars().any(char::is_whitespace) {
            p.push(format!(
                "{at}: `ext` must be a file name ending such as `.sheet.ron`"
            ));
        }
        if let Some(r) = &self.refs
            && !Self::REFS.contains(&r.as_str())
        {
            p.push(format!("{at}: `refs` is one of {}", Self::REFS.join(", ")));
        }
        if self.refs_base.is_some() && self.refs.as_deref() != Some("relative") {
            p.push(format!("{at}: `refs_base` needs `refs = \"relative\"`"));
        }
        if let Some(v) = &self.preview
            && !Self::PREVIEWS.contains(&v.as_str())
        {
            p.push(format!(
                "{at}: `preview` is one of {}",
                Self::PREVIEWS.join(", ")
            ));
        }
        if self.preview_cell.is_some() && self.preview.is_none() {
            p.push(format!("{at}: `preview_cell` needs `preview`"));
        }
        p
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    package: RawPackage,
    #[serde(default)]
    contents: Contents,
    #[serde(default)]
    rust: RustSpec,
    #[serde(default)]
    android: AndroidSpec,
    #[serde(default)]
    asset_kinds: Vec<AssetKindDecl>,
}

/// The `[android]` table of a runtime package: what only Java can do (a store, an ad network), for
/// `prism export --platform android`.
///
/// ```toml
/// [android]
/// java = "android/java/"                                            # the package's own classes
/// dependencies = ["com.google.android.gms:play-services-ads:25.6.0"] # Gradle downloads them
/// permissions = ["android.permission.INTERNET"]
/// [android.meta_data]                                                # a project can say another value
/// "com.example.KEY" = "the value for trying it"
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AndroidSpec {
    /// A folder of Java sources (`dev/prism/ads/Ads.java`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java: Option<String>,
    /// Libraries, as `group:name:version`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<String>,
    /// What the app asks Android to be allowed to do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<String>,
    /// Classes of `java` that hand a file to another app (a `ContentProvider`): `dev.prism.phone.Pictures`
    /// answers at `<application id>.pictures`, and only who is given the address may read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<String>,
    /// `<meta-data>` of the app; `[export.android] meta_data` of the project comes first.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub meta_data: BTreeMap<String, String>,
}

impl AndroidSpec {
    pub fn is_empty(&self) -> bool {
        *self == AndroidSpec::default()
    }

    /// These go into a build script and a manifest: nothing but names may pass.
    fn problems(&self) -> Vec<String> {
        let word = |s: &str| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        };
        let mut p = Vec::new();
        for d in &self.dependencies {
            if d.split(':').count() != 3 || !d.split(':').all(word) {
                p.push(format!(
                    "android.dependencies: `{d}` must be `group:name:version`"
                ));
            }
        }
        for n in &self.permissions {
            if !word(n) || !n.contains('.') {
                p.push(format!(
                    "android.permissions: `{n}` must be a whole name, like `android.permission.INTERNET`"
                ));
            }
        }
        for n in &self.providers {
            if !word(n) || !n.contains('.') {
                p.push(format!(
                    "android.providers: `{n}` must be a class with its package, like `dev.prism.phone.Pictures`"
                ));
            }
        }
        for k in self.meta_data.keys().filter(|k| !word(k)) {
            p.push(format!("android.meta_data: `{k}` is not a name"));
        }
        if let Some(d) = &self.java
            && let Err(e) = check_rel("android.java", d)
        {
            p.push(e);
        }
        p
    }
}

/// The `[rust]` table of a runtime package: what the generated `prism_packages` crate adds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RustSpec {
    /// The type the crate exports that implements Bevy's `Plugin` (default `PrismPackagePlugin`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    /// The category the crate's components are listed under in the Add Component menu (default
    /// `Game (<crate>)`): `Physics (Rapier)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

impl RustSpec {
    pub const DEFAULT_PLUGIN: &'static str = "PrismPackagePlugin";

    /// The plugin type's name.
    pub fn plugin_name(&self) -> &str {
        self.plugin.as_deref().unwrap_or(Self::DEFAULT_PLUGIN)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPackage {
    id: String,
    version: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    license: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    kinds: Vec<String>,
    #[serde(default)]
    requires: Requires,
    #[serde(default)]
    depends: BTreeMap<String, String>,
    #[serde(default)]
    provides: Vec<String>,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(default)]
    thumbnail: Option<String>,
    #[serde(default)]
    gallery: Vec<String>,
}

/// A package problem.
#[derive(Debug, thiserror::Error)]
pub enum PkgError {
    /// `package.toml` does not parse (with the position).
    #[error("{0}")]
    Source(SourceError),
    /// `package.toml` parses but is not a valid package: every problem, one per line.
    #[error("{} is not a valid package:\n  - {}", .file.display(), .problems.join("\n  - "))]
    Invalid {
        file: PathBuf,
        problems: Vec<String>,
    },
    /// A kind that is not built yet.
    #[error("{package}: {what} is not supported yet ({why})")]
    Unsupported {
        package: String,
        what: String,
        why: String,
    },
    /// The registry has no such package or version.
    #[error("{0}")]
    NotFound(String),
    /// The dependencies cannot be satisfied.
    #[error("{0}")]
    Resolve(String),
    /// A file's bytes are not what the lockfile or the index says.
    #[error("{0}")]
    Hash(String),
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Other(String),
}

impl PkgError {
    pub fn io(path: &Path, e: std::io::Error) -> PkgError {
        PkgError::Io(format!("{}: {e}", path.display()))
    }
}

/// A Rust type name: letters, digits, `_`, starting with a letter.
fn is_rust_ident(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A valid package id: `publisher.name`, lowercase, each part `[a-z][a-z0-9-]*`.
pub fn check_id(id: &str) -> Result<(), String> {
    let parts: Vec<&str> = id.split('.').collect();
    if parts.len() < 2 {
        return Err(format!(
            "id `{id}` must be `publisher.name`, like `prism.ui-kit-dark`"
        ));
    }
    for p in &parts {
        let ok = p.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            && p.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !p.ends_with('-');
        if !ok {
            return Err(format!(
                "id `{id}`: `{p}` must be lowercase letters, digits and `-`, starting with a letter"
            ));
        }
    }
    if id.len() > 64 {
        return Err(format!("id `{id}` is longer than 64 characters"));
    }
    Ok(())
}

/// A path inside a package: relative, no `..`.
fn check_rel(what: &str, p: &str) -> Result<(), String> {
    let t = p.trim_end_matches('/');
    if t.is_empty() || !super::zip::safe_path(t) {
        return Err(format!(
            "{what} `{p}` must be a relative path inside the package (no `..`, no leading `/`)"
        ));
    }
    Ok(())
}

impl PackageManifest {
    /// Reads `package.toml`'s text. `file` is only for messages.
    pub fn parse(file: &Path, text: &str) -> Result<PackageManifest, PkgError> {
        let raw: RawFile = toml_edit::de::from_str(text).map_err(|e| {
            let mut err = SourceError::new(file, e.message().to_string());
            if let Some(span) = e.span() {
                err = err.at(text, span.start);
            }
            PkgError::Source(err)
        })?;
        let r = raw.package;
        let mut problems = Vec::new();
        if let Err(e) = check_id(&r.id) {
            problems.push(e);
        }
        let version = match r.version.parse::<Version>() {
            Ok(v) => Some(v),
            Err(e) => {
                problems.push(format!("version: {e}"));
                None
            }
        };
        let mut kinds = Vec::new();
        for k in &r.kinds {
            match Kind::from_id(k) {
                Some(kind) if !kinds.contains(&kind) => kinds.push(kind),
                Some(_) => problems.push(format!("kinds: `{k}` is listed twice")),
                None => problems.push(format!(
                    "kinds: unknown kind `{k}` (one of {})",
                    Kind::ALL.map(Kind::id).join(", ")
                )),
            }
        }
        if r.kinds.is_empty() {
            problems.push(format!(
                "kinds: at least one kind is required (one of {})",
                Kind::ALL.map(Kind::id).join(", ")
            ));
        }
        let mut permissions = Vec::new();
        for p in &r.permissions {
            match Permission::from_id(p) {
                Some(perm) if !permissions.contains(&perm) => permissions.push(perm),
                Some(_) => {}
                None => problems.push(format!(
                    "permissions: unknown permission `{p}` (one of {})",
                    Permission::ALL.map(Permission::id).join(", ")
                )),
            }
        }
        let mut depends = BTreeMap::new();
        for (dep, req) in &r.depends {
            if let Err(e) = check_id(dep) {
                problems.push(format!("depends: {e}"));
            }
            if *dep == r.id {
                problems.push("depends: a package cannot depend on itself".into());
            }
            match req.parse::<VersionReq>() {
                Ok(q) => {
                    depends.insert(dep.clone(), q);
                }
                Err(e) => problems.push(format!("depends.{dep}: {e}")),
            }
        }
        for p in &r.provides {
            if p.is_empty()
                || !p
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
            {
                problems.push(format!("provides: `{p}` is not an interface id"));
            }
        }
        for tag in &r.tags {
            if tag.trim().is_empty() || tag.len() > 32 {
                problems.push(format!("tags: `{tag}` is not a tag (1 to 32 characters)"));
            }
        }
        let c = &raw.contents;
        for (what, v) in [
            ("contents.assets", &c.assets),
            ("contents.scripts", &c.scripts),
            ("contents.rust", &c.rust),
            ("contents.editor", &c.editor),
            ("contents.project", &c.project),
        ] {
            if let Some(p) = v
                && let Err(e) = check_rel(what, p)
            {
                problems.push(e);
            }
        }
        for p in r.thumbnail.iter().chain(r.gallery.iter()) {
            if let Err(e) = check_rel("picture", p) {
                problems.push(e);
            }
        }
        for k in &kinds {
            let missing = match k {
                Kind::AssetPack | Kind::MaterialPack | Kind::UiKit
                    if c.assets.is_none() && c.project.is_none() =>
                {
                    Some("assets")
                }
                Kind::ScriptLibrary if c.scripts.is_none() => Some("scripts"),
                Kind::EditorTool if c.editor.is_none() => Some("editor"),
                Kind::Runtime if c.rust.is_none() => Some("rust"),
                _ => None,
            };
            if let Some(m) = missing {
                problems.push(format!("kind `{}` needs `[contents] {m} = \"…\"`", k.id()));
            }
        }
        if c.rust.is_some() && !kinds.contains(&Kind::Runtime) {
            problems.push("`[contents] rust` is for kind `runtime`: add it to `kinds`".into());
        }
        if let Some(p) = &raw.rust.plugin
            && !is_rust_ident(p)
        {
            problems.push(format!("rust.plugin: `{p}` is not a Rust type name"));
        }
        problems.extend(raw.android.problems());
        if !raw.android.is_empty() && !kinds.contains(&Kind::Runtime) {
            problems.push("`[android]` is for kind `runtime`: add it to `kinds`".into());
        }
        for (i, k) in raw.asset_kinds.iter().enumerate() {
            problems.extend(k.problems());
            if raw.asset_kinds[..i]
                .iter()
                .any(|o| o.id == k.id || o.ext == k.ext)
            {
                problems.push(format!(
                    "asset_kinds `{}`: its id or ext is declared twice",
                    k.id
                ));
            }
        }
        if !problems.is_empty() {
            return Err(PkgError::Invalid {
                file: file.to_path_buf(),
                problems,
            });
        }
        Ok(PackageManifest {
            name: r
                .name
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| r.id.rsplit('.').next().unwrap_or(&r.id).to_string()),
            id: r.id,
            version: version.expect("checked above"),
            description: r.description,
            authors: r.authors,
            license: r.license,
            tags: r.tags,
            kinds,
            requires: r.requires,
            depends,
            provides: r.provides,
            permissions,
            thumbnail: r.thumbnail,
            gallery: r.gallery,
            contents: raw.contents,
            rust: raw.rust,
            android: raw.android,
            asset_kinds: raw.asset_kinds,
        })
    }

    /// Whether this package ships a Rust crate that the game compiles (kind `runtime`).
    pub fn is_native(&self) -> bool {
        self.kinds.contains(&Kind::Runtime)
    }

    /// Refuses what this Studio cannot install. Every kind installs since K3, so this only
    /// checks the manifest is whole; it stays the one place a future kind would be refused.
    pub fn check_supported(&self) -> Result<(), PkgError> {
        Ok(())
    }

    /// Whether any kind runs code.
    pub fn runs_code(&self) -> bool {
        self.kinds.iter().any(|k| !k.is_content())
    }

    /// The text of a `package.toml` for this manifest (what `prism pkg new` writes).
    pub fn to_toml(&self) -> String {
        let q = |s: &str| format!("{s:?}");
        let list = |v: Vec<String>| format!("[{}]", v.join(", "));
        let mut s = String::from("[package]\n");
        s += &format!(
            "id = {}\nversion = {}\nname = {}\n",
            q(&self.id),
            q(&self.version.to_string()),
            q(&self.name)
        );
        s += &format!("description = {}\n", q(&self.description));
        if !self.authors.is_empty() {
            s += &format!(
                "authors = {}\n",
                list(self.authors.iter().map(|a| q(a)).collect())
            );
        }
        if let Some(l) = &self.license {
            s += &format!("license = {}\n", q(l));
        }
        s += &format!(
            "tags = {}\n",
            list(self.tags.iter().map(|a| q(a)).collect())
        );
        s += &format!(
            "kinds = {}\n",
            list(self.kinds.iter().map(|k| q(k.id())).collect())
        );
        let mut req = Vec::new();
        for (k, v) in [
            ("studio", &self.requires.studio),
            ("prism", &self.requires.prism),
            ("gobo", &self.requires.gobo),
            ("bevy", &self.requires.bevy),
        ] {
            if let Some(v) = v {
                req.push(format!("{k} = {}", q(v.as_str())));
            }
        }
        if !req.is_empty() {
            s += &format!("requires = {{ {} }}\n", req.join(", "));
        }
        let deps: Vec<String> = self
            .depends
            .iter()
            .map(|(k, v)| format!("{} = {}", q(k), q(v.as_str())))
            .collect();
        s += &format!("depends = {{ {} }}\n", deps.join(", "));
        s += &format!(
            "provides = {}\n",
            list(self.provides.iter().map(|a| q(a)).collect())
        );
        s += &format!(
            "permissions = {}\n",
            list(self.permissions.iter().map(|p| q(p.id())).collect())
        );
        if let Some(t) = &self.thumbnail {
            s += &format!("thumbnail = {}\n", q(t));
        }
        if !self.gallery.is_empty() {
            s += &format!(
                "gallery = {}\n",
                list(self.gallery.iter().map(|a| q(a)).collect())
            );
        }
        s += "\n[contents]\n";
        for (k, v) in [
            ("assets", &self.contents.assets),
            ("scripts", &self.contents.scripts),
            ("rust", &self.contents.rust),
            ("editor", &self.contents.editor),
            ("project", &self.contents.project),
        ] {
            if let Some(v) = v {
                s += &format!("{k} = {}\n", q(v));
            }
        }
        if self.rust.plugin.is_some() || self.rust.category.is_some() {
            s += "\n[rust]\n";
            if let Some(p) = &self.rust.plugin {
                s += &format!("plugin = {}\n", q(p));
            }
            if let Some(c) = &self.rust.category {
                s += &format!("category = {}\n", q(c));
            }
        }
        if !self.android.is_empty() {
            s += "\n[android]\n";
            if let Some(d) = &self.android.java {
                s += &format!("java = {}\n", q(d));
            }
            for (key, v) in [
                ("dependencies", &self.android.dependencies),
                ("permissions", &self.android.permissions),
            ] {
                if !v.is_empty() {
                    s += &format!("{key} = {}\n", list(v.iter().map(|a| q(a)).collect()));
                }
            }
            if !self.android.meta_data.is_empty() {
                s += "[android.meta_data]\n";
                for (k, v) in &self.android.meta_data {
                    s += &format!("{} = {}\n", q(k), q(v));
                }
            }
        }
        for k in &self.asset_kinds {
            s += "\n[[asset_kinds]]\n";
            s += &format!("id = {}\next = {}\n", q(&k.id), q(&k.ext));
            for (key, v) in [
                ("name", &k.name),
                ("label", &k.label),
                ("icon", &k.icon),
                ("refs", &k.refs),
                ("refs_base", &k.refs_base),
                ("preview", &k.preview),
                ("preview_cell", &k.preview_cell),
            ] {
                if let Some(v) = v {
                    s += &format!("{key} = {}\n", q(v));
                }
            }
        }
        s
    }
}

/// The files of a package folder, `(path, bytes)` sorted by path: every file that is not hidden
/// (a name starting with `.`) and is not a crate's `target/`. Links and paths that are not UTF-8
/// are refused.
pub fn collect_files(dir: &Path) -> Result<Vec<(String, Vec<u8>)>, PkgError> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let entries = fs::read_dir(&d).map_err(|e| PkgError::io(&d, e))?;
        for entry in entries {
            let entry = entry.map_err(|e| PkgError::io(&d, e))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            // Cargo's output next to a crate is not part of the package
            if name == "target" && d.join("Cargo.toml").is_file() {
                continue;
            }
            let path = entry.path();
            let ft = entry.file_type().map_err(|e| PkgError::io(&path, e))?;
            if ft.is_symlink() {
                return Err(PkgError::Other(format!(
                    "{}: a package cannot contain links",
                    path.display()
                )));
            }
            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file() {
                let rel = path
                    .strip_prefix(dir)
                    .ok()
                    .and_then(|r| {
                        r.components()
                            .map(|c| c.as_os_str().to_str())
                            .collect::<Option<Vec<_>>>()
                            .map(|p| p.join("/"))
                    })
                    .ok_or_else(|| {
                        PkgError::Other(format!("{}: the path is not UTF-8", path.display()))
                    })?;
                if out.len() >= MAX_FILES {
                    return Err(PkgError::Other(format!(
                        "{}: more than {MAX_FILES} files",
                        dir.display()
                    )));
                }
                let bytes = fs::read(&path).map_err(|e| PkgError::io(&path, e))?;
                out.push((rel, bytes));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// The content hash of a set of files (sorted by path), `sha256:<hex>`.
pub fn content_hash(files: &[(String, Vec<u8>)]) -> String {
    let mut h = Sha256::new();
    for (path, bytes) in files {
        h.update((path.len() as u64).to_le_bytes());
        h.update(path.as_bytes());
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(bytes);
    }
    format!("sha256:{}", hex(&h.finalize()))
}

/// A package on disk: its folder, its manifest and its content hash.
#[derive(Clone, Debug)]
pub struct Package {
    pub dir: PathBuf,
    pub manifest: PackageManifest,
    pub hash: String,
    /// Files in the folder (`package.toml` included).
    pub files: usize,
    /// Their size in bytes.
    pub bytes: u64,
}

impl Package {
    /// Reads and checks a package folder (or an unpacked archive).
    pub fn load(dir: &Path) -> Result<Package, PkgError> {
        let file = dir.join(PACKAGE_FILE);
        let text = fs::read_to_string(&file).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                PkgError::Other(format!(
                    "{}: no {PACKAGE_FILE} (not a package; `prism pkg new` makes one)",
                    dir.display()
                ))
            } else {
                PkgError::io(&file, e)
            }
        })?;
        let manifest = PackageManifest::parse(&file, &text)?;
        let files = collect_files(dir)?;
        Package::check_folder(&file, &manifest, &files)?;
        Ok(Package {
            dir: dir.to_path_buf(),
            hash: content_hash(&files),
            files: files.len(),
            bytes: files.iter().map(|(_, b)| b.len() as u64).sum(),
            manifest,
        })
    }

    /// The checks that need the files: the directories `[contents]` names exist and hold
    /// something, and the pictures exist.
    pub fn check_folder(
        file: &Path,
        m: &PackageManifest,
        files: &[(String, Vec<u8>)],
    ) -> Result<(), PkgError> {
        let mut problems = Vec::new();
        let has = |p: &str| files.iter().any(|(f, _)| f == p);
        let has_dir = |d: &str| {
            let prefix = format!("{}/", d.trim_end_matches('/'));
            files.iter().any(|(f, _)| f.starts_with(&prefix))
        };
        for (what, v) in [
            ("assets", &m.contents.assets),
            ("scripts", &m.contents.scripts),
            ("rust", &m.contents.rust),
            ("editor", &m.contents.editor),
            ("project", &m.contents.project),
        ] {
            if let Some(d) = v
                && !has_dir(d)
            {
                problems.push(format!(
                    "contents.{what} = \"{d}\": the folder does not exist or is empty"
                ));
            }
        }
        if let Some(d) = &m.android.java
            && !has_dir(d)
        {
            problems.push(format!(
                "android.java = \"{d}\": the folder does not exist or is empty"
            ));
        }
        for p in m.thumbnail.iter().chain(m.gallery.iter()) {
            if !has(p) {
                problems.push(format!("picture `{p}` is not in the package"));
            }
        }
        if let Some(d) = &m.contents.rust {
            let d = d.trim_end_matches('/');
            for need in ["Cargo.toml", "src/lib.rs"] {
                if !has(&format!("{d}/{need}")) {
                    problems.push(format!(
                        "contents.rust = \"{d}/\": the crate has no {need} (a runtime package ships a library crate)"
                    ));
                }
            }
        }
        if !has(PACKAGE_FILE) {
            problems.push(format!("{PACKAGE_FILE} is missing"));
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(PkgError::Invalid {
                file: file.to_path_buf(),
                problems,
            })
        }
    }

    /// The folder of the assets inside the package, if it has any.
    pub fn assets_dir(&self) -> Option<PathBuf> {
        self.manifest
            .contents
            .assets
            .as_ref()
            .map(|a| self.dir.join(a.trim_end_matches('/')))
    }

    /// The folder of the files copied into the project (`[contents] project`), if it has any.
    pub fn project_dir(&self) -> Option<PathBuf> {
        self.manifest
            .contents
            .project
            .as_ref()
            .map(|a| self.dir.join(a.trim_end_matches('/')))
    }

    /// The folder of the editor extension's Gobo modules (`[contents] editor`), if it has any.
    pub fn editor_dir(&self) -> Option<PathBuf> {
        self.manifest
            .contents
            .editor
            .as_ref()
            .map(|a| self.dir.join(a.trim_end_matches('/')))
    }

    /// The folder of the Gobo modules inside the package, if it has any.
    pub fn scripts_dir(&self) -> Option<PathBuf> {
        self.manifest
            .contents
            .scripts
            .as_ref()
            .map(|a| self.dir.join(a.trim_end_matches('/')))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"
[package]
id = "prism.ui-kit-dark"
version = "1.2.0"
kinds = ["ui-kit", "script-library"]
requires = { studio = "^0.1", prism = "^0.9" }
depends = { "prism.noise" = "^1" }
permissions = []
tags = ["ui"]

[contents]
assets = "assets/"
scripts = "scripts/"
"#;

    fn parse(t: &str) -> Result<PackageManifest, PkgError> {
        PackageManifest::parse(Path::new("package.toml"), t)
    }

    #[test]
    fn a_good_manifest_reads() {
        let m = parse(GOOD).unwrap();
        assert_eq!(m.id, "prism.ui-kit-dark");
        assert_eq!(m.version.to_string(), "1.2.0");
        assert_eq!(
            m.name, "ui-kit-dark",
            "the name defaults to the id's last part"
        );
        assert_eq!(m.kinds, [Kind::UiKit, Kind::ScriptLibrary]);
        assert_eq!(m.depends["prism.noise"].as_str(), "^1");
        assert!(m.check_supported().is_ok());
        assert!(!m.runs_code());
        // what `to_toml` writes reads back the same
        assert_eq!(parse(&m.to_toml()).unwrap(), m);
    }

    #[test]
    fn every_problem_is_listed_with_the_field() {
        let e = parse(
            r#"[package]
id = "Bad_ID"
version = "1.0"
kinds = ["ui-kit", "toaster"]
permissions = ["root"]
depends = { "x" = "^1", "prism.ok" = "nope" }
"#,
        )
        .unwrap_err()
        .to_string();
        for want in [
            "Bad_ID",
            "version",
            "toaster",
            "permissions",
            "depends",
            "ui-kit",
        ] {
            assert!(e.contains(want), "{want} in {e}");
        }
        assert!(e.contains("package.toml"));
    }

    #[test]
    fn syntax_errors_carry_the_position_and_typos_are_caught() {
        let e = parse("[package]\nid = \n").unwrap_err().to_string();
        assert!(e.starts_with("package.toml:2:"), "{e}");
        let e = parse("[package]\nid = \"a.b\"\nversion = \"1.0.0\"\nkind = [\"ui-kit\"]\n")
            .unwrap_err()
            .to_string();
        assert!(e.contains("kind"), "an unknown field is named: {e}");
        let e = parse("[package]\nid = \"a.b\"\nversion = \"1.0.0\"\n")
            .unwrap_err()
            .to_string();
        assert!(e.contains("kinds: at least one kind"), "{e}");
    }

    #[test]
    fn a_kind_needs_its_contents() {
        let e =
            parse("[package]\nid = \"a.b\"\nversion = \"1.0.0\"\nkinds = [\"script-library\"]\n")
                .unwrap_err()
                .to_string();
        assert!(e.contains("contents] scripts"), "{e}");
        let e = parse(
            "[package]\nid = \"a.b\"\nversion = \"1.0.0\"\nkinds = [\"asset-pack\"]\n[contents]\nassets = \"../x\"\n",
        )
        .unwrap_err()
        .to_string();
        assert!(e.contains("inside the package"), "{e}");
    }

    #[test]
    fn runtime_kinds_parse_and_install() {
        let m = parse(
            "[package]\nid = \"a.b\"\nversion = \"1.0.0\"\nkinds = [\"editor-tool\"]\n[contents]\neditor = \"editor/\"\n",
        )
        .unwrap();
        assert!(m.runs_code());
        assert!(m.check_supported().is_ok(), "K2: editor tools install");
        assert!(
            parse("[package]\nid = \"a.b\"\nversion = \"1.0.0\"\nkinds = [\"editor-tool\"]\n")
                .unwrap_err()
                .to_string()
                .contains("needs `[contents] editor")
        );
        let m = parse(
            "[package]\nid = \"a.b\"\nversion = \"1.0.0\"\nkinds = [\"runtime\"]\n[contents]\nrust = \"crate/\"\n",
        )
        .unwrap();
        assert!(m.check_supported().is_ok(), "K3: runtime packages install");
        assert!(m.is_native() && m.runs_code());
        assert_eq!(m.rust.plugin_name(), "PrismPackagePlugin");
        let m = parse(
            "[package]\nid = \"a.b\"\nversion = \"1.0.0\"\nkinds = [\"runtime\"]\nrequires = { bevy = \"^0.20\" }\n[rust]\nplugin = \"MyPlugin\"\n[contents]\nrust = \"crate/\"\n",
        )
        .unwrap();
        assert_eq!(m.rust.plugin_name(), "MyPlugin");
        assert!(m.requires.bevy.is_some());
        // it comes back through `to_toml`
        assert_eq!(parse(&m.to_toml()).unwrap(), m);
        assert!(
            parse("[package]\nid = \"a.b\"\nversion = \"1.0.0\"\nkinds = [\"runtime\"]\n[rust]\nplugin = \"not a type\"\n[contents]\nrust = \"crate/\"\n")
                .unwrap_err()
                .to_string()
                .contains("plugin")
        );
    }

    #[test]
    fn ids_are_publisher_dot_name() {
        for ok in ["prism.noise", "a.b-c", "studio.ui-kit-dark2", "a.b.c"] {
            assert!(check_id(ok).is_ok(), "{ok}");
        }
        for bad in [
            "noise",
            "Prism.noise",
            "a..b",
            "a.-b",
            "a.b-",
            "1a.b",
            "a.b c",
        ] {
            assert!(check_id(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_hash_follows_the_content_not_the_order() {
        let a = vec![
            ("a".to_string(), b"1".to_vec()),
            ("b".to_string(), b"2".to_vec()),
        ];
        let h = content_hash(&a);
        assert!(h.starts_with("sha256:") && h.len() == 7 + 64);
        assert_ne!(h, content_hash(&[("a".to_string(), b"1".to_vec())]));
        // the boundary between a path and its bytes is part of the hash
        assert_ne!(
            content_hash(&[("ab".to_string(), b"c".to_vec())]),
            content_hash(&[("a".to_string(), b"bc".to_vec())])
        );
    }

    #[test]
    fn a_folder_is_checked_and_hashed() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(PACKAGE_FILE), GOOD).unwrap();
        let e = Package::load(dir.path()).unwrap_err().to_string();
        assert!(
            e.contains("contents.assets") && e.contains("contents.scripts"),
            "{e}"
        );
        fs::create_dir_all(dir.path().join("assets")).unwrap();
        fs::create_dir_all(dir.path().join("scripts")).unwrap();
        fs::write(dir.path().join("assets/a.txt"), "x").unwrap();
        fs::write(dir.path().join("scripts/m.gobo"), "x").unwrap();
        fs::write(dir.path().join(".DS_Store"), "junk").unwrap();
        let p = Package::load(dir.path()).unwrap();
        assert_eq!(p.files, 3, "hidden files are not part of a package");
        let h = p.hash.clone();
        fs::write(dir.path().join(".other"), "junk").unwrap();
        assert_eq!(Package::load(dir.path()).unwrap().hash, h);
        fs::write(dir.path().join("assets/a.txt"), "y").unwrap();
        assert_ne!(Package::load(dir.path()).unwrap().hash, h);
    }

    #[test]
    fn a_missing_package_toml_says_what_to_do() {
        let dir = tempfile::tempdir().unwrap();
        let e = Package::load(dir.path()).unwrap_err().to_string();
        assert!(e.contains("prism pkg new"), "{e}");
    }

    #[cfg(unix)]
    #[test]
    fn links_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(PACKAGE_FILE), GOOD).unwrap();
        fs::create_dir_all(dir.path().join("assets")).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", dir.path().join("assets/p")).unwrap();
        let e = collect_files(dir.path()).unwrap_err().to_string();
        assert!(e.contains("links"), "{e}");
    }

    #[test]
    fn what_a_package_adds_to_android_is_read_written_and_checked() {
        let head = "[package]\nid = \"a.b\"\nversion = \"1.0.0\"\nkinds = [\"runtime\"]\n[contents]\nrust = \"crate/\"\n[android]\n";
        let m = parse(&format!(
            "{head}java = \"android/java/\"\ndependencies = [\"com.x:y-z:1.2.0\"]\npermissions = [\"android.permission.INTERNET\"]\n[android.meta_data]\n\"com.x.KEY\" = \"a~b\"\n"
        ))
        .unwrap();
        assert_eq!(m.android.meta_data["com.x.KEY"], "a~b");
        assert_eq!(parse(&m.to_toml()).unwrap(), m);
        for bad in [
            "dependencies = [\"com.x:y\"]",
            "dependencies = [\"com.x:y:1\\\")\"]",
            "permissions = [\"INTERNET\"]",
            "java = \"../x\"",
        ] {
            assert!(parse(&format!("{head}{bad}\n")).is_err(), "{bad}");
        }
    }
}
