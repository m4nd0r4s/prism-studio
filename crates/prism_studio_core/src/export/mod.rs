//! Build and export (S14, proposal §2.6): `prism export`, the Studio's Export panel.
//!
//! ```text
//! 1 Check     `prism check` (errors block) · what the build profile asks · unreferenced and oversized assets
//! 2 Cook      the assets that are referenced, the Gobo scripts (as source), staged
//! 3 Compile   cargo build --profile <p> [--features …]   (the `studio` feature never)
//! 4 Package   Halflight.app: Info.plist, icon, binary, Resources/; ad-hoc signed; an optional zip
//!             (Windows and Linux: a folder `Halflight/` with the binary, assets/ and scripts/ beside it)
//! 5 Report    sizes by kind, what was dropped and why, timings
//! ```
//!
//! The pipeline runs on a background thread ([`start`]) and speaks in typed [`ExportEvent`]s, like
//! [`crate::build::BuildRunner`] does; it can be cancelled at any point and leaves no partial
//! bundle behind. The CLI, the Studio and the scripted check all use it.
//!
//! Target: the host (macOS `.app`; on Windows and Linux a folder), built natively. Another platform
//! is only packaged from a binary built elsewhere (`--binary`); see [`NOT_YET`] and `docs/export.md`.
//! `--platform android` makes an APK ([`android`]).
//! `--platform web` builds for the browser on any host ([`web`]): `wasm32-unknown-unknown`, then
//! `wasm-bindgen --target web`, an `index.html`, `assets/`, and the game's text files packed into
//! the binary (`GOBO_PACK`, read through `gobo_core::vfs`); `--zip` makes the itch.io upload.

pub mod android;
pub mod builds;
pub mod bundle;
pub mod fields;
pub mod plan;
mod run;
pub mod web;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::check::{Problem, Severity, check_project};
use crate::index::Index;
use crate::kind::KindRegistry;
use crate::manifest::Manifest;
use crate::project::Project;
use crate::scan::Scan;

pub use plan::{AssetPlan, Item};
pub use run::{
    ExportEvent, ExportHandle, ExportOptions, ExportOutcome, ExportOutput, ExportReport,
    ExportState, LogLevel, LogLine, Stage, start,
};

/// The platforms an export does not cross-compile, and what it takes. A platform that is the host's
/// is built natively (macOS `.app`, or a folder on Windows and Linux); another one is only packaged
/// from a binary built elsewhere (`--binary`).
pub const NOT_YET: &[(&str, &str)] = &[
    (
        "windows-x86_64",
        "is built on a Windows machine (GitHub Actions `windows-latest` works); to build it elsewhere use `cargo-xwin` and pass the `.exe` with `--binary`, which packages the folder",
    ),
    (
        "linux-x86_64",
        "is built on a Linux machine (GitHub Actions `ubuntu-latest` works); to build it elsewhere use `cargo zigbuild` and pass the binary with `--binary`, which packages the folder",
    ),
    (
        "macos-x86_64",
        "needs `rustup target add x86_64-apple-darwin` on an Apple silicon host (the same `.app`, a universal binary with `lipo` later)",
    ),
];

/// The operating system of a platform word (`windows-x86_64` → [`Os::Windows`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Mac,
    Linux,
    Windows,
    /// A phone (`--platform android`): an APK with the game as a library ([`android`]).
    Android,
    /// The browser (`--platform web`): wasm32 + wasm-bindgen, an `index.html` beside `assets/`.
    Web,
}

impl Os {
    pub fn of(platform: &str) -> Option<Os> {
        match platform.split('-').next()? {
            "macos" => Some(Os::Mac),
            "linux" => Some(Os::Linux),
            "windows" => Some(Os::Windows),
            "web" | "wasm32" => Some(Os::Web),
            "android" => Some(Os::Android),
            _ => None,
        }
    }

    /// The executable's file name for a Cargo binary called `bin`.
    pub fn exe_name(self, bin: &str) -> String {
        match self {
            Os::Windows => format!("{bin}.exe"),
            Os::Web => format!("{bin}.wasm"),
            Os::Android => format!("lib{}.so", android::LIB),
            _ => bin.to_string(),
        }
    }

    /// Built from any computer, with tools of its own, instead of for the one it runs on.
    pub fn is_cross(self) -> bool {
        matches!(self, Os::Web | Os::Android)
    }
}

/// The platform word of the host, as `[targets.*] platforms` writes it (`macos-aarch64`).
pub fn host_platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// A build profile (`[targets.<name>]`): a Cargo profile and the game's Cargo features.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BuildProfile {
    pub name: String,
    /// The Cargo profile: `release`, `dev` or a custom one.
    pub cargo_profile: String,
    pub features: Vec<String>,
    pub platforms: Vec<String>,
}

/// The project's build profiles: the manifest's `[targets.*]`, plus `release` and `debug` when it
/// does not define them.
pub fn profiles(manifest: &Manifest) -> Vec<BuildProfile> {
    let mut out: Vec<BuildProfile> = manifest
        .targets
        .iter()
        .map(|(name, t)| BuildProfile {
            name: name.clone(),
            cargo_profile: t.profile.clone(),
            features: t.features.clone(),
            platforms: t.platforms.clone(),
        })
        .collect();
    for (name, cargo) in [("release", "release"), ("debug", "dev")] {
        if !out.iter().any(|p| p.name == name) {
            out.push(BuildProfile {
                name: name.into(),
                cargo_profile: cargo.into(),
                features: Vec::new(),
                platforms: Vec::new(),
            });
        }
    }
    out
}

/// The profile exported when none is named: `[export] target`, else `release`.
pub fn default_target(manifest: &Manifest) -> String {
    manifest
        .export
        .target
        .clone()
        .unwrap_or_else(|| "release".into())
}

/// Whether `feature` is the Studio's link (it never ships).
pub fn is_studio_feature(feature: &str) -> bool {
    feature == "studio" || feature.contains("studio_link") || feature.contains("studio-link")
}

/// What the game's `Cargo.toml` says that the export needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CargoInfo {
    pub package: String,
    pub version: Option<String>,
    /// The binary to build: the first `[[bin]]`, else the package name.
    pub bin: String,
    /// `[features] default`.
    pub default_features: Vec<String>,
}

pub fn cargo_info(project: &Project) -> Result<CargoInfo, String> {
    let path = project.cargo_toml();
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let doc: toml_edit::DocumentMut = text
        .parse()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let package = doc
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .ok_or_else(|| format!("{}: no [package] name", path.display()))?
        .to_string();
    let version = doc
        .get("package")
        .and_then(|p| p.get("version"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let bin = doc
        .get("bin")
        .and_then(|b| b.as_array_of_tables())
        .and_then(|b| b.iter().next())
        .and_then(|b| b.get("name"))
        .and_then(|n| n.as_str())
        .map_or_else(|| package.clone(), str::to_string);
    let default_features = doc
        .get("features")
        .and_then(|f| f.get("default"))
        .and_then(|d| d.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Ok(CargoInfo {
        package,
        version,
        bin,
        default_features,
    })
}

/// "my_game" → "My Game".
pub fn title_from_name(name: &str) -> String {
    name.split(['_', '-', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What the bundle is called and says, with the defaults filled in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Settings {
    pub title: String,
    pub identifier: String,
    pub version: String,
    pub build: u32,
    pub icon: Option<PathBuf>,
    pub category: Option<String>,
    pub author: Option<String>,
    pub copyright: Option<String>,
    pub description: Option<String>,
    /// `LSMinimumSystemVersion`.
    pub min_macos: String,
    /// Strip the symbols of the binary in the bundle.
    pub strip: bool,
    pub bin: String,
    pub package: String,
}

/// `LSMinimumSystemVersion` when `[export] min_macos` says nothing.
pub const DEFAULT_MIN_MACOS: &str = "12.0";

pub fn settings(project: &Project, cargo: &CargoInfo) -> Settings {
    let m = project.manifest();
    let name = &m.project.name;
    let id_part: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    Settings {
        title: m
            .export
            .title
            .clone()
            .unwrap_or_else(|| title_from_name(name)),
        identifier: m
            .export
            .identifier
            .clone()
            .unwrap_or_else(|| format!("dev.prism.{id_part}")),
        version: m
            .export
            .version
            .clone()
            .or_else(|| cargo.version.clone())
            .unwrap_or_else(|| "0.1.0".into()),
        build: m.export.build.unwrap_or(1),
        icon: find_icon(project),
        category: m.export.category.clone(),
        author: m.export.author.clone(),
        copyright: m.export.copyright.clone(),
        description: m.export.description.clone(),
        min_macos: m
            .export
            .min_macos
            .clone()
            .unwrap_or_else(|| DEFAULT_MIN_MACOS.into()),
        strip: m.export.strip.unwrap_or(true),
        bin: cargo.bin.clone(),
        package: cargo.package.clone(),
    }
}

/// `[export] icon` (project-relative, or an asset path), else `icon.png` / `assets/icon.png`.
fn find_icon(project: &Project) -> Option<PathBuf> {
    let configured = project.manifest().export.icon.clone();
    let candidates: Vec<String> = match &configured {
        Some(i) => vec![i.clone()],
        None => vec!["icon.png".into(), "assets/icon.png".into()],
    };
    candidates.into_iter().find_map(|c| {
        let p = project.root().join(&c);
        if p.is_file() {
            Some(p)
        } else {
            project.resolve_asset(&c)
        }
    })
}

/// The result of the first stage.
#[derive(Clone, Debug)]
pub struct Validation {
    /// `prism check`'s problems, then the export's own (`export/…`).
    pub problems: Vec<Problem>,
    pub plan: AssetPlan,
    pub settings: Settings,
    pub profile: Option<BuildProfile>,
    /// Scripts that ship: `(files, bytes)` (source; precompiling is Gobo's to offer, docs/export.md).
    pub scripts: (usize, u64),
    /// Where each shipped asset lives: asset path → the asset root's name (`assets`).
    pub root_of: BTreeMap<String, String>,
}

impl Validation {
    pub fn errors(&self) -> usize {
        self.problems
            .iter()
            .filter(|p| p.severity == Severity::Error)
            .count()
    }

    pub fn warnings(&self) -> usize {
        self.problems
            .iter()
            .filter(|p| p.severity == Severity::Warning)
            .count()
    }

    /// Errors block an export; warnings never do.
    pub fn blocked(&self) -> bool {
        self.errors() > 0
    }
}

pub const DEFAULT_OVERSIZE_MB: f64 = 8.0;

/// Asset paths that never ship: the catalog and the extension directories.
fn editor_only(project: &Project) -> impl Fn(&str) -> bool {
    let mut dirs: Vec<String> = Vec::new();
    for ext in &project.manifest().studio.extensions {
        let abs = crate::util::normalize(&project.root().join(ext));
        for root in project.asset_roots() {
            if let Some(rel) = root.rel_of(&abs)
                && !rel.is_empty()
                && root.package.is_none()
            {
                dirs.push(format!("{rel}/"));
            }
        }
    }
    move |p: &str| p == "catalog.ron" || dirs.iter().any(|d| p.starts_with(d.as_str()))
}

/// The files the planner sees, and the root each lives in.
fn asset_files(project: &Project, scan: &Scan) -> (Vec<plan::AssetFile>, BTreeMap<String, String>) {
    let roots = project.asset_roots();
    let scripts_prefix = project.scripts_asset_prefix();
    let mut files = Vec::new();
    let mut root_of = BTreeMap::new();
    for (path, info) in &scan.files {
        let Some(root) = roots.get(info.root) else {
            continue;
        };
        if root.only.is_some() || root.package.is_some() {
            continue;
        }
        if scripts_prefix
            .as_ref()
            .is_some_and(|s| path == s || path.starts_with(&format!("{s}/")))
        {
            continue;
        }
        files.push(plan::AssetFile {
            path: path.clone(),
            kind: info.kind.as_str().to_string(),
            size: info.size,
        });
        root_of.insert(path.clone(), root.name.clone());
    }
    // files the Studio gives no kind (a `.layers.ron` the physics package reads, a font): the scan
    // skips them, the export must not lose them
    let ignore = project.ignore_matcher();
    for root in roots
        .iter()
        .filter(|r| r.only.is_none() && r.package.is_none())
    {
        let mut stack = vec![root.base()];
        while let Some(dir) = stack.pop() {
            let Ok(rd) = fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_dir() {
                    stack.push(e.path());
                    continue;
                }
                let Some(rel) = root.rel_of(&e.path()) else {
                    continue;
                };
                if !ft.is_file()
                    || (root.primary && rel == "catalog.ron")
                    || scan.files.contains_key(&rel)
                    || root_of.contains_key(&rel)
                    || ignore.is_ignored(&rel)
                    || scripts_prefix
                        .as_ref()
                        .is_some_and(|s| rel == *s || rel.starts_with(&format!("{s}/")))
                {
                    continue;
                }
                files.push(plan::AssetFile {
                    path: rel.clone(),
                    kind: plan::OTHER_KIND.to_string(),
                    size: e.metadata().map_or(0, |m| m.len()),
                });
                root_of.insert(rel, root.name.clone());
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    (files, root_of)
}

fn walk_ext(dir: &Path, ext: &str, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 8 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let Ok(meta) = fs::metadata(&p) else { continue };
        if meta.is_dir() {
            walk_ext(&p, ext, out, depth + 1);
        } else if p.extension().is_some_and(|x| x == ext) {
            out.push(p);
        }
    }
}

/// Every string literal of the game's code (`src/**/*.rs` and the Gobo scripts), and whether the
/// code bakes `CARGO_MANIFEST_DIR` / looks at `current_exe`.
fn code_literals(project: &Project) -> (Vec<plan::Literal>, bool, bool) {
    let mut rs = Vec::new();
    walk_ext(&project.root().join("src"), "rs", &mut rs, 0);
    let mut gobo = Vec::new();
    walk_ext(&project.scripts_root(), "gobo", &mut gobo, 0);
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let (mut bakes, mut detects) = (false, false);
    for (list, is_rust) in [(&rs, true), (&gobo, false)] {
        for p in list {
            let Ok(text) = fs::read_to_string(p) else {
                continue;
            };
            if is_rust {
                bakes |= text.contains("CARGO_MANIFEST_DIR");
                detects |= text.contains("current_exe");
            }
            let file = p
                .strip_prefix(project.root())
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/");
            for s in plan::string_literals(&text) {
                if s.len() > 2 && s.len() < 260 && seen.insert(s.clone()) {
                    out.push(plan::Literal {
                        text: s,
                        file: file.clone(),
                    });
                }
            }
        }
    }
    (out, bakes, detects)
}

/// The files of the scripts root that do not ship: the editor's interface files.
pub fn script_skipped(rel: &Path) -> bool {
    let name = rel
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    name == ".DS_Store" || name.ends_with(".goboi")
}

/// Stage 1: `prism check`, what the profile asks, and the plan of the assets.
pub fn validate(
    project: &Project,
    registry: &KindRegistry,
    target: &str,
    prune: bool,
) -> Validation {
    let cargo = cargo_info(project);
    let fallback = CargoInfo {
        package: project.manifest().project.name.clone(),
        version: None,
        bin: project.manifest().project.name.clone(),
        default_features: Vec::new(),
    };
    let settings = settings(project, cargo.as_ref().unwrap_or(&fallback));
    let mut problems = check_project(project, registry).problems;
    problems.extend(crate::check::check_scripts(project));
    // the check's infos (refs/not-scanned) are noise in an export
    problems.retain(|p| p.severity != Severity::Info);
    let mut push = |severity: Severity, code: &str, message: String| {
        problems.push(Problem::new(severity, code, message));
    };
    if let Err(e) = &cargo {
        push(Severity::Error, "export/cargo", e.clone());
    }
    let all = profiles(project.manifest());
    let profile = all.iter().find(|p| p.name == target).cloned();
    match &profile {
        None => push(
            Severity::Error,
            "export/unknown-target",
            format!(
                "no build profile `{target}` (have {}); define `[targets.{target}]` in Prism.toml",
                all.iter()
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ),
        Some(p) => {
            if let Some(f) = p.features.iter().find(|f| is_studio_feature(f)) {
                push(
                    Severity::Error,
                    "export/studio-feature",
                    format!(
                        "build profile `{}` asks for the `{f}` feature: the link to the Studio never ships (remove it from `[targets.{}] features`)",
                        p.name, p.name
                    ),
                );
            }
            let host = host_platform();
            if !p.platforms.is_empty() && !p.platforms.contains(&host) {
                push(
                    Severity::Error,
                    "export/platform",
                    format!(
                        "build profile `{}` lists {} but this machine exports {host} only",
                        p.name,
                        p.platforms.join(", ")
                    ),
                );
            }
        }
    }
    match (&project.manifest().export.icon, &settings.icon) {
        (Some(icon), None) => push(
            Severity::Error,
            "export/icon-missing",
            format!("[export] icon `{icon}` does not exist"),
        ),
        (None, None) => push(
            Severity::Warning,
            "export/no-icon",
            "no app icon: set `[export] icon = \"icon.png\"` (a square PNG, 512 px or more)".into(),
        ),
        _ => {}
    }
    if settings.version.is_empty() {
        push(
            Severity::Error,
            "export/version",
            "the version is empty".into(),
        );
    }

    let scan = Scan::run(project, registry, None).unwrap_or_default();
    let index = Index::build(project, registry, &scan);
    let (files, root_of) = asset_files(project, &scan);
    let (literals, bakes, detects) = code_literals(project);
    if bakes && !detects {
        push(
            Severity::Warning,
            "export/baked-paths",
            "the code reads its files from `env!(\"CARGO_MANIFEST_DIR\")` and never looks at `current_exe`: a shipped app would read the checkout's files (or none). Find `Resources/` from the executable, as `project_root()` in docs/export.md does".into(),
        );
    }
    let mut graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for f in &files {
        let deps: Vec<String> = index
            .dependencies_of(&f.path)
            .iter()
            .filter(|r| r.resolved)
            .map(|r| r.target.clone())
            .collect();
        if !deps.is_empty() {
            graph.insert(f.path.clone(), deps);
        }
    }
    let m = project.manifest();
    let is_editor_only = editor_only(project);
    let plan = plan::plan(&plan::PlanInput {
        files: &files,
        graph: &graph,
        main: m.project.startup_scene.as_deref(),
        literals: &literals,
        include: &m.export.include,
        exclude: &m.export.exclude,
        editor_only: &is_editor_only,
        prune,
    });
    let unref: Vec<&Item> = plan.unreferenced().collect();
    if !unref.is_empty() {
        let bytes: u64 = unref.iter().map(|i| i.size).sum();
        let names: Vec<&str> = unref.iter().take(5).map(|i| i.path.as_str()).collect();
        push(
            Severity::Warning,
            "export/unreferenced",
            format!(
                "{} unreferenced asset{} ({}) will not ship: {}{} (the report lists them all; `[export] include` keeps one)",
                unref.len(),
                if unref.len() == 1 { "" } else { "s" },
                human_bytes(bytes),
                names.join(", "),
                if unref.len() > 5 { ", …" } else { "" }
            ),
        );
    }
    let limit = (m.export.oversize_mb.unwrap_or(DEFAULT_OVERSIZE_MB) * 1_048_576.0) as u64;
    for i in plan.kept.iter().filter(|i| i.size > limit) {
        push(
            Severity::Warning,
            "export/oversized",
            format!(
                "{} is {} and ships ({}); `[export] oversize_mb` changes the limit",
                i.path,
                human_bytes(i.size),
                i.reason
            ),
        );
    }
    let scripts = scripts_size(&project.scripts_root());
    Validation {
        problems,
        plan,
        settings,
        profile,
        scripts,
        root_of,
    }
}

/// `(files, bytes)` of what the scripts directory ships.
fn scripts_size(dir: &Path) -> (usize, u64) {
    fn walk(dir: &Path, depth: usize, out: &mut (usize, u64)) {
        if depth > 8 {
            return;
        }
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(meta) = fs::metadata(&p) else { continue };
            if meta.is_dir() {
                walk(&p, depth + 1, out);
            } else if !script_skipped(&p) {
                out.0 += 1;
                out.1 += meta.len();
            }
        }
    }
    let mut out = (0, 0);
    walk(dir, 0, &mut out);
    out
}

/// "38.2 MB".
pub fn human_bytes(b: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = b as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

/// The folder of an export: `[export] out` (from the project folder, or absolute), else
/// `<project>/dist/<target>`.
pub fn default_out(project: &Project, target: &str) -> PathBuf {
    match project.manifest().export.out.as_deref().map(str::trim) {
        Some(out) if !out.is_empty() => {
            let p = Path::new(out);
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                project.root().join(p)
            }
        }
        _ => project.root().join("dist").join(target),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::ManifestDoc;

    fn manifest(text: &str) -> Manifest {
        ManifestDoc::parse("Prism.toml", text)
            .unwrap()
            .manifest()
            .clone()
    }

    #[test]
    fn release_and_debug_exist_even_when_the_manifest_has_neither() {
        let m = manifest(
            "[project]\nname = \"g\"\n\n[targets.desktop]\nprofile = \"release\"\nfeatures = [\"wav\"]\n",
        );
        let ps = profiles(&m);
        let names: Vec<_> = ps.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["desktop", "release", "debug"]);
        assert_eq!(ps[0].features, ["wav"]);
        assert_eq!(ps[2].cargo_profile, "dev");
        assert_eq!(default_target(&m), "release");
    }

    #[test]
    fn the_studio_feature_is_recognised_under_its_names() {
        assert!(is_studio_feature("studio"));
        assert!(is_studio_feature("prism_studio_link"));
        assert!(!is_studio_feature("wav"));
    }

    #[test]
    fn titles_from_names() {
        assert_eq!(title_from_name("halflight"), "Halflight");
        assert_eq!(title_from_name("my_game-2"), "My Game 2");
    }

    #[test]
    fn export_section_round_trips() {
        let m = manifest(
            "[project]\nname = \"g\"\n\n[export]\ntitle = \"G\"\nbuild = 7\ninclude = [\"dlc/**\"]\noversize_mb = 2.5\n",
        );
        assert_eq!(m.export.title.as_deref(), Some("G"));
        assert_eq!(m.export.build, Some(7));
        assert_eq!(m.export.include, ["dlc/**"]);
        assert_eq!(m.export.oversize_mb, Some(2.5));
    }

    #[test]
    fn bytes_read_well() {
        assert_eq!(human_bytes(12), "12 B");
        assert_eq!(human_bytes(1536), "1.5 KB");
        assert_eq!(human_bytes(40_000_000), "38.1 MB");
    }
}
