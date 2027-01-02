//! The fields of the Export panel (S14 polish): what each one is, how it is checked while you
//! type, and where it lands in `Prism.toml` (`[export]`, and `[targets.<profile>] features`).
//!
//! The panel, the CLI and the tests share this: a text that passes [`check`] is written by
//! [`apply`] and read back by [`read`], so what the form shows is what the manifest holds.

use std::path::Path;

use crate::manifest::ManifestDoc;
use crate::project::Project;

/// The Mac App Store categories offered (`LSApplicationCategoryType`).
pub const CATEGORIES: &[(&str, &str)] = &[
    ("public.app-category.games", "Games"),
    ("public.app-category.action-games", "Action games"),
    ("public.app-category.adventure-games", "Adventure games"),
    ("public.app-category.arcade-games", "Arcade games"),
    ("public.app-category.board-games", "Board games"),
    ("public.app-category.card-games", "Card games"),
    ("public.app-category.puzzle-games", "Puzzle games"),
    ("public.app-category.racing-games", "Racing games"),
    (
        "public.app-category.role-playing-games",
        "Role-playing games",
    ),
    ("public.app-category.simulation-games", "Simulation games"),
    ("public.app-category.sports-games", "Sports games"),
    ("public.app-category.strategy-games", "Strategy games"),
    ("public.app-category.education", "Education"),
    ("public.app-category.entertainment", "Entertainment"),
    ("public.app-category.graphics-design", "Graphics and design"),
    ("public.app-category.music", "Music"),
    ("public.app-category.utilities", "Utilities"),
];

/// What the panel exports: the value of `[export] platform` and its name.
pub const PLATFORMS: &[(&str, &str)] = &[("", "Computer"), ("android", "Android"), ("web", "Web")];

/// `[export.android] orientation` and its name; the first is the default.
pub const ORIENTATIONS: &[(&str, &str)] = &[
    ("landscape", "Landscape"),
    ("portrait", "Portrait"),
    ("any", "Any"),
];

/// The icon must be at least this many pixels on a side (the icns goes up to 1024).
pub const ICON_MIN_PX: u32 = 512;

/// One thing the panel edits.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Title,
    Identifier,
    Version,
    Build,
    Author,
    Copyright,
    Description,
    Category,
    MinMacos,
    Icon,
    Out,
    /// The build profile exported by default.
    Target,
    /// What it is built for (empty: this computer).
    Platform,
    /// How a phone is held (`[export.android]`).
    Orientation,
    /// The Cargo features of a build profile, comma separated.
    Features(String),
    Strip,
    Zip,
    Prune,
    AutoBump,
}

impl Field {
    /// The id the panel gives the field's widget (`studio.export.field.<id>`).
    pub fn id(&self) -> String {
        match self {
            Field::Title => "title".into(),
            Field::Identifier => "identifier".into(),
            Field::Version => "version".into(),
            Field::Build => "build".into(),
            Field::Author => "author".into(),
            Field::Copyright => "copyright".into(),
            Field::Description => "description".into(),
            Field::Category => "category".into(),
            Field::MinMacos => "min_macos".into(),
            Field::Icon => "icon".into(),
            Field::Out => "out".into(),
            Field::Target => "target".into(),
            Field::Platform => "platform".into(),
            Field::Orientation => "orientation".into(),
            Field::Features(p) => format!("features.{p}"),
            Field::Strip => "strip".into(),
            Field::Zip => "zip".into(),
            Field::Prune => "prune".into(),
            Field::AutoBump => "auto_bump".into(),
        }
    }

    /// The label on the form.
    pub fn label(&self) -> &'static str {
        match self {
            Field::Title => "Name",
            Field::Identifier => "Bundle id",
            Field::Version => "Version",
            Field::Build => "Build number",
            Field::Author => "Author or company",
            Field::Copyright => "Copyright",
            Field::Description => "Description",
            Field::Category => "Category",
            Field::MinMacos => "Minimum macOS",
            Field::Icon => "Icon file",
            Field::Out => "Output folder",
            Field::Target => "Profile",
            Field::Platform => "Platform",
            Field::Orientation => "Screen",
            Field::Features(_) => "Features",
            Field::Strip => "Strip symbols",
            Field::Zip => "Also a zip",
            Field::Prune => "Drop unreferenced assets",
            Field::AutoBump => "Auto-bump build",
        }
    }

    /// The key in `[export]`, when it is one.
    fn key(&self) -> Option<&'static str> {
        Some(match self {
            Field::Platform => "platform",
            Field::Title => "title",
            Field::Identifier => "identifier",
            Field::Version => "version",
            Field::Build => "build",
            Field::Author => "author",
            Field::Copyright => "copyright",
            Field::Description => "description",
            Field::Category => "category",
            Field::MinMacos => "min_macos",
            Field::Icon => "icon",
            Field::Out => "out",
            Field::Target => "target",
            Field::Strip => "strip",
            Field::Zip => "zip",
            Field::Prune => "prune",
            Field::AutoBump => "auto_bump",
            Field::Features(_) | Field::Orientation => return None,
        })
    }
}

/// What checking a text found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    /// The text cannot be saved.
    pub error: Option<String>,
    /// It can, but look at this.
    pub warning: Option<String>,
}

impl Check {
    fn err(m: impl Into<String>) -> Check {
        Check {
            error: Some(m.into()),
            warning: None,
        }
    }
    fn warn(m: impl Into<String>) -> Check {
        Check {
            error: None,
            warning: Some(m.into()),
        }
    }
    pub fn ok(&self) -> bool {
        self.error.is_none()
    }
}

fn numbers(text: &str) -> Option<Vec<u32>> {
    text.split('.')
        .map(|p| {
            (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                .then(|| p.parse::<u32>().ok())
                .flatten()
        })
        .collect()
}

fn too_long(text: &str, max: usize, what: &str) -> Option<Check> {
    (text.chars().count() > max).then(|| Check::err(format!("{what} is at most {max} characters")))
}

/// Checks the text typed in `field`. An empty text is always fine: it clears the key, and the
/// default applies.
pub fn check(project: &Project, field: &Field, text: &str) -> Check {
    let t = text.trim();
    if t.is_empty() {
        return Check::default();
    }
    match field {
        Field::Title => {
            if t.contains(['/', '\\', ':', '\0']) {
                return Check::err("A name cannot contain / \\ or :");
            }
            if t.starts_with('.') {
                return Check::err("A name cannot start with a dot");
            }
            too_long(t, 60, "The name").unwrap_or_default()
        }
        Field::Identifier => {
            let parts: Vec<&str> = t.split('.').collect();
            if parts.len() < 2 {
                return Check::err("Use reverse-DNS form: com.studio.game");
            }
            for p in &parts {
                if p.is_empty() {
                    return Check::err("An empty part between dots");
                }
                if !p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                    return Check::err(format!("`{p}`: only letters, digits and - between dots"));
                }
                if p.starts_with('-') {
                    return Check::err(format!("`{p}` starts with a hyphen"));
                }
            }
            if t.starts_with("com.apple.") {
                return Check::err("com.apple. is reserved for Apple");
            }
            if t.starts_with("dev.prism.") {
                return Check::warn("dev.prism.* is the placeholder: use your own domain");
            }
            Check::default()
        }
        Field::Version => match numbers(t) {
            Some(n) if n.len() <= 3 => Check::default(),
            _ => Check::err("Use 1, 1.2 or 1.2.3 (numbers and dots)"),
        },
        Field::Build => match t.parse::<u32>() {
            Ok(n) if n <= 999_999 => {
                let current = project.manifest().export.build.unwrap_or(0);
                if n < current {
                    Check::warn(format!(
                        "Lower than the last build ({current}): a build number only goes up"
                    ))
                } else {
                    Check::default()
                }
            }
            Ok(_) => Check::err("At most 999999"),
            Err(_) => Check::err("A whole number, 0 or more"),
        },
        Field::Author => too_long(t, 120, "The author").unwrap_or_default(),
        Field::Copyright => too_long(t, 200, "The copyright line").unwrap_or_default(),
        Field::Description => too_long(t, 500, "The description").unwrap_or_default(),
        Field::Category => {
            if CATEGORIES.iter().any(|(id, _)| *id == t) {
                Check::default()
            } else if t.starts_with("public.app-category.") {
                Check::warn("Not one of the categories the list offers")
            } else {
                Check::err("Pick a category from the list")
            }
        }
        Field::MinMacos => match numbers(t) {
            Some(n) if n.len() <= 3 && (10..=30).contains(&n[0]) => {
                if n[0] == 10 && n.get(1).copied().unwrap_or(0) < 13 {
                    Check::err("Bevy needs macOS 10.13 or newer")
                } else {
                    Check::default()
                }
            }
            _ => Check::err("Use 12, 12.0 or 13.3 (macOS 10.13 to 30)"),
        },
        Field::Icon => check_icon(project, t),
        Field::Out => check_out(project, t),
        Field::Target => {
            if super::profiles(project.manifest())
                .iter()
                .any(|p| p.name == t)
            {
                Check::default()
            } else {
                Check::err(format!("No build profile `{t}`"))
            }
        }
        Field::Platform => {
            if PLATFORMS.iter().any(|(id, _)| *id == t) || t == super::host_platform() {
                Check::default()
            } else {
                Check::err(format!("`{t}`: android, web, or nothing for this computer"))
            }
        }
        Field::Orientation => {
            if ORIENTATIONS.iter().any(|(id, _)| *id == t) {
                Check::default()
            } else {
                Check::err(format!("`{t}`: landscape, portrait or any"))
            }
        }
        Field::Features(_) => {
            for f in features_of(t) {
                if super::is_studio_feature(&f) {
                    return Check::err(format!("`{f}` is the Studio's link: it never ships"));
                }
                if !f
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'/'))
                {
                    return Check::err(format!("`{f}` is not a Cargo feature name"));
                }
            }
            Check::default()
        }
        Field::Strip | Field::Zip | Field::Prune | Field::AutoBump => Check::default(),
    }
}

/// `"a, b c"` → `["a", "b", "c"]`.
pub fn features_of(text: &str) -> Vec<String> {
    text.split([',', ' ', ';'])
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect()
}

/// A path the way the manifest writes it: from the project folder when it is inside, else absolute.
pub fn locate(project: &Project, text: &str) -> std::path::PathBuf {
    let p = Path::new(text);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        project.root().join(p)
    }
}

/// The file `[export] icon` names: a project path, or an asset path.
pub fn icon_file(project: &Project, text: &str) -> Option<std::path::PathBuf> {
    let p = locate(project, text);
    if p.is_file() {
        Some(p)
    } else {
        project.resolve_asset(text)
    }
}

fn check_icon(project: &Project, t: &str) -> Check {
    let Some(file) = icon_file(project, t) else {
        return Check::err(format!("`{t}` does not exist"));
    };
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "icns" => Check::default(),
        "png" => match image::image_dimensions(&file) {
            Ok((w, h)) if w != h => {
                Check::err(format!("The icon must be square, this is {w} × {h}"))
            }
            Ok((w, _)) if w < ICON_MIN_PX => Check::warn(format!(
                "{w} px is small: {ICON_MIN_PX} px or more keeps it sharp in the Dock"
            )),
            Ok(_) => Check::default(),
            Err(e) => Check::err(format!("Cannot read the PNG: {e}")),
        },
        _ => Check::err("An icon is a .png or an .icns"),
    }
}

fn check_out(project: &Project, t: &str) -> Check {
    let p = locate(project, t);
    if p.is_file() {
        return Check::err("That is a file, not a folder");
    }
    for root in project.asset_roots() {
        let base = root.base();
        if p.starts_with(&base) {
            return Check::warn("Inside the assets folder: the bundle would be an asset");
        }
    }
    Check::default()
}

/// The text a field shows for what the manifest holds (what [`apply`] wrote, or the empty text).
pub fn read(project: &Project, field: &Field) -> String {
    let e = &project.manifest().export;
    let s = |v: &Option<String>| v.clone().unwrap_or_default();
    match field {
        Field::Title => s(&e.title),
        Field::Identifier => s(&e.identifier),
        Field::Version => s(&e.version),
        Field::Build => e.build.map(|b| b.to_string()).unwrap_or_default(),
        Field::Author => s(&e.author),
        Field::Copyright => s(&e.copyright),
        Field::Description => s(&e.description),
        Field::Category => s(&e.category),
        Field::MinMacos => s(&e.min_macos),
        Field::Icon => s(&e.icon),
        Field::Out => s(&e.out),
        Field::Target => s(&e.target),
        Field::Platform => s(&e.platform),
        Field::Orientation => s(&e.android.orientation),
        Field::Features(p) => super::profiles(project.manifest())
            .into_iter()
            .find(|b| &b.name == p)
            .map(|b| b.features.join(", "))
            .unwrap_or_default(),
        Field::Strip => e.strip.map(|b| b.to_string()).unwrap_or_default(),
        Field::Zip => e.zip.map(|b| b.to_string()).unwrap_or_default(),
        Field::Prune => e.prune.map(|b| b.to_string()).unwrap_or_default(),
        Field::AutoBump => e.auto_bump.map(|b| b.to_string()).unwrap_or_default(),
    }
}

/// Writes `text` for `field` into the manifest document (an empty text removes the key). The text
/// must pass [`check`] (the caller checks); the write only fails when the schema refuses it.
pub fn apply(doc: &mut ManifestDoc, field: &Field, text: &str) -> Result<(), String> {
    let t = text.trim();
    let e = |r: crate::error::Result<()>| r.map_err(|e| e.to_string());
    if let Field::Features(profile) = field {
        let list = features_of(t);
        let exists = doc.manifest().targets.contains_key(profile);
        if list.is_empty() {
            if exists {
                doc.remove(&["targets", profile, "features"])
                    .map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
        if !exists {
            let cargo = if profile == "debug" { "dev" } else { "release" };
            e(doc.set(&["targets", profile, "profile"], cargo))?;
        }
        let arr: toml_edit::Array = list.iter().map(String::as_str).collect();
        return e(doc.set(&["targets", profile, "features"], arr));
    }
    if *field == Field::Orientation {
        let key = ["export", "android", "orientation"];
        return if t.is_empty() {
            doc.remove(&key).map(drop).map_err(|e| e.to_string())
        } else {
            e(doc.set(&key, t))
        };
    }
    let Some(key) = field.key() else {
        return Ok(());
    };
    if t.is_empty() {
        doc.remove(&["export", key]).map_err(|e| e.to_string())?;
        return Ok(());
    }
    match field {
        Field::Build => {
            let n: i64 = t.parse().map_err(|_| format!("`{t}` is not a number"))?;
            e(doc.set(&["export", key], n))
        }
        Field::Strip | Field::Zip | Field::Prune | Field::AutoBump => {
            e(doc.set(&["export", key], t == "true"))
        }
        _ => e(doc.set(&["export", key], t)),
    }
}

/// A project path (or the absolute one when outside) for a file, the way the form writes it.
pub fn project_path(project: &Project, file: &Path) -> String {
    file.strip_prefix(project.root())
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Makes `<name>.icns` beside the PNG the icon field names (`sips` and `iconutil`, which ship with
/// macOS) and returns its path as the form writes it.
pub fn generate_icns(project: &Project, icon: &str) -> Result<String, String> {
    let png = icon_file(project, icon.trim()).ok_or_else(|| format!("`{icon}` does not exist"))?;
    if !png
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
        return Err("Choose a PNG first: an .icns is made from one".into());
    }
    let c = check_icon(project, icon.trim());
    if let Some(e) = c.error {
        return Err(e);
    }
    let out = png.with_extension("icns");
    let scratch = std::env::temp_dir().join(format!("prism-icns-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let r = super::bundle::make_icns(&png, &out, &scratch);
    let _ = std::fs::remove_dir_all(&scratch);
    r?;
    Ok(project_path(project, &out))
}

/// A PNG to show for the icon the field names: the file itself, or, for an `.icns`, a picture
/// `sips` makes of it (kept under `.prism/thumbs`).
pub fn icon_preview(project: &Project, icon: &str) -> Option<std::path::PathBuf> {
    let file = icon_file(project, icon.trim())?;
    let ext = file.extension()?.to_string_lossy().to_lowercase();
    if ext == "png" {
        return Some(file);
    }
    if ext != "icns" {
        return None;
    }
    let meta = std::fs::metadata(&file).ok()?;
    let stamp = meta
        .modified()
        .ok()
        .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let dir = project.root().join(".prism/thumbs");
    std::fs::create_dir_all(&dir).ok()?;
    let name = format!("export-icon-{}-{stamp}.png", meta.len());
    let out = dir.join(name);
    if !out.is_file() {
        let ok = std::process::Command::new("sips")
            .args(["-s", "format", "png"])
            .arg(&file)
            .arg("--out")
            .arg(&out)
            .output()
            .is_ok_and(|o| o.status.success());
        if !ok {
            return None;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_platform_and_the_screen_land_in_the_manifest() {
        let mut doc = ManifestDoc::parse("Prism.toml", "[project]\nname = \"g\"\n").unwrap();
        apply(&mut doc, &Field::Platform, "android").unwrap();
        apply(&mut doc, &Field::Orientation, "portrait").unwrap();
        let e = &doc.manifest().export;
        assert_eq!(e.platform.as_deref(), Some("android"));
        assert_eq!(e.android.orientation.as_deref(), Some("portrait"));
        apply(&mut doc, &Field::Platform, "").unwrap();
        apply(&mut doc, &Field::Orientation, "").unwrap();
        let e = &doc.manifest().export;
        assert!(e.platform.is_none() && e.android.orientation.is_none());
    }

    #[test]
    fn numbers_are_dotted_digits() {
        assert_eq!(numbers("1.2.3"), Some(vec![1, 2, 3]));
        assert_eq!(numbers("1..3"), None);
        assert_eq!(numbers("1.x"), None);
        assert_eq!(numbers(""), None);
    }

    #[test]
    fn features_split_on_commas_and_spaces() {
        assert_eq!(features_of("a, b  c;d"), ["a", "b", "c", "d"]);
        assert!(features_of("  ").is_empty());
    }
}
