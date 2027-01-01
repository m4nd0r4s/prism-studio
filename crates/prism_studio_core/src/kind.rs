//! Asset kinds (proposal §1.3.1) and the registry that classifies files and reads their
//! references (§1.3.4 "Dependencies", §4.4 "`AssetKind` is the central extension point").
//!
//! A kind is an id plus file name patterns plus a [`Refs`] policy. Prism's own kinds are
//! registered through the same API an extension would use, so there are no privileged built-ins:
//! [`KindRegistry::builtin`] is just a list of [`KindSpec`]s. A kind whose references cannot be
//! read yet (scenes arrive in S4) is registered as [`Refs::Pending`]: the index reports it as
//! "not scanned" instead of silently pretending it has no references.

use std::borrow::Cow;
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use crate::project::Project;
use crate::scan::Scan;

/// The identity of an asset kind. A plain name (`Material`), as written in `catalog.ron`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize)]
pub struct KindId(Cow<'static, str>);

impl KindId {
    pub const fn from_static(name: &'static str) -> Self {
        Self(Cow::Borrowed(name))
    }

    pub fn new(name: impl Into<String>) -> Self {
        Self(Cow::Owned(name.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for KindId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Ids of the kinds of §1.3.1.
pub mod kinds {
    use super::KindId;
    pub const MATERIAL: KindId = KindId::from_static("Material");
    pub const SHADER_GRAPH: KindId = KindId::from_static("ShaderGraph");
    pub const SHADER: KindId = KindId::from_static("Shader");
    pub const VFX: KindId = KindId::from_static("Vfx");
    pub const SCENE: KindId = KindId::from_static("Scene");
    /// A prefab (`.prefab.ron`): the scene format with one root entity, made to be instanced (F2).
    pub const PREFAB: KindId = KindId::from_static("Prefab");
    pub const DATA: KindId = KindId::from_static("Data");
    pub const SCRIPT: KindId = KindId::from_static("Script");
    pub const TEXTURE: KindId = KindId::from_static("Texture");
    pub const MODEL: KindId = KindId::from_static("Model");
    pub const AUDIO: KindId = KindId::from_static("Audio");
    pub const INPUT_MAP: KindId = KindId::from_static("InputMap");
    pub const LOCALIZATION: KindId = KindId::from_static("Localization");
    pub const CURVE: KindId = KindId::from_static("Curve");
    pub const GRADIENT: KindId = KindId::from_static("Gradient");
    pub const KERNEL_PRESET: KindId = KindId::from_static("KernelPreset");
    pub const PIPELINES: KindId = KindId::from_static("Pipelines");
    /// A UI document (`.ui.ron`): a scene of Bevy UI nodes (G3+U1).
    pub const UI: KindId = KindId::from_static("Ui");
    /// A style sheet (`.style.ron`): tokens and classes for UI documents (G3+U1).
    pub const STYLE: KindId = KindId::from_static("Style");
}

/// A reference found in an asset: the text of a path (or module) inside the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawRef {
    /// The asset path it names, relative to an asset root (`materials/rock.mat.ron`).
    pub target: String,
    /// Byte range **of the target text** in the file (inside the quotes for a string literal), so
    /// a rewrite is a splice that keeps everything else.
    pub span: Range<usize>,
    pub class: RefClass,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RefClass {
    /// A path written out in the file.
    Path,
    /// A module path (`use ai::shade`) resolved to the file that holds it. Rewriting a module
    /// reference is not a text replacement of the file path, so repair skips these.
    Module,
    /// A link no path spells out (I7): a script's `Action::Fire` to the input map that defines
    /// it, a scene's `"ship::Ship"` to the script that declares it, a script's `@node` to the UI
    /// document it controls. The span is the text that makes the link; a move never rewrites it
    /// and repair skips it.
    Symbol,
}

/// What a reader gets to see.
pub struct ReadContext<'a> {
    pub project: &'a Project,
    pub registry: &'a KindRegistry,
    /// Every asset of the project: lets a reader check that a target exists.
    pub scan: &'a Scan,
    /// The asset path of the file being read.
    pub path: &'a str,
    pub text: &'a str,
    /// What the other files say that this one's links need (I7).
    pub links: &'a crate::links::LinkTable,
}

/// A problem reading a file's references (it is reported, never fatal).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadError {
    pub message: String,
    pub offset: usize,
}

/// Reads the references of one kind of file. Implement it to give an extension kind dependency
/// tracking.
pub trait ReferenceReader: Send + Sync {
    fn references(&self, ctx: &ReadContext<'_>) -> Result<Vec<RawRef>, ReadError>;
}

/// How a kind's references are found.
#[derive(Clone)]
pub enum Refs {
    /// The kind cannot reference other assets (a texture, audio, a curve).
    Leaf,
    /// A reader parses the file.
    Reader(Arc<dyn ReferenceReader>),
    /// The references exist but cannot be read yet; the string says why. The index counts these
    /// files and reports them as not scanned.
    Pending(&'static str),
}

#[derive(Clone)]
pub struct KindSpec {
    pub id: KindId,
    /// A pattern starting with `.` matches the end of the file name (`.mat.ron`); any other
    /// pattern matches the whole file name (`pipelines.ron`). The longest match wins.
    pub patterns: Vec<String>,
    pub refs: Refs,
    /// How the Studio shows a kind it has no built-in words for (a package's kind).
    pub meta: KindMeta,
}

/// What a declared kind is called and how it looks (built-in kinds leave it empty: the Studio
/// knows them).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KindMeta {
    /// Singular (`Sprite sheet`).
    pub name: Option<String>,
    /// Plural, for a Type chip (`Sprite sheets`).
    pub label: Option<String>,
    /// A Studio icon, by name (`film`, `grid`).
    pub icon: Option<String>,
    /// The browser thumbnail.
    pub preview: Option<KindPreview>,
    /// The package that declared it.
    pub package: Option<String>,
}

/// How a declared kind is previewed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KindPreview {
    /// The first image (texture) the file references, cropped from its top left to the `(w, h)`
    /// held by the field `cell` when there is one: a sprite sheet's first frame.
    FirstImage { cell: Option<String> },
}

impl KindSpec {
    pub fn new(id: KindId, patterns: &[&str], refs: Refs) -> Self {
        Self {
            id,
            patterns: patterns.iter().map(|p| (*p).to_string()).collect(),
            refs,
            meta: KindMeta::default(),
        }
    }

    /// The kind a package's `[[asset_kinds]]` entry declares.
    pub fn from_decl(package: &str, d: &crate::pkg::package::AssetKindDecl) -> Self {
        let refs = match d.refs.as_deref() {
            Some("paths") => Refs::Reader(Arc::new(RonPathReader)),
            Some("relative") => Refs::Reader(Arc::new(RelativePathReader {
                base_field: d.refs_base.clone(),
            })),
            _ => Refs::Leaf,
        };
        let name = d.name.clone().unwrap_or_else(|| d.id.clone());
        Self {
            id: KindId::new(d.id.clone()),
            patterns: vec![d.ext.clone()],
            refs,
            meta: KindMeta {
                label: Some(d.label.clone().unwrap_or_else(|| format!("{name}s"))),
                name: Some(name),
                icon: d.icon.clone(),
                preview: match d.preview.as_deref() {
                    Some("first-image") => Some(KindPreview::FirstImage {
                        cell: d.preview_cell.clone(),
                    }),
                    _ => None,
                },
                package: Some(package.to_string()),
            },
        }
    }
}

#[derive(Clone, Default)]
pub struct KindRegistry {
    specs: Vec<KindSpec>,
}

impl KindRegistry {
    pub fn empty() -> Self {
        Self::default()
    }

    /// Prism's own kinds (§1.3.1).
    pub fn builtin() -> Self {
        let ron: Arc<dyn ReferenceReader> = Arc::new(RonPathReader);
        let gobo: Arc<dyn ReferenceReader> = Arc::new(GoboReader);
        let reader = |r: &Arc<dyn ReferenceReader>| Refs::Reader(r.clone());
        let mut reg = Self::empty();
        for spec in [
            KindSpec::new(kinds::MATERIAL, &[".mat.ron"], reader(&ron)),
            KindSpec::new(kinds::SHADER_GRAPH, &[".pgraph"], reader(&ron)),
            KindSpec::new(
                kinds::SHADER,
                &[".wesl"],
                Refs::Pending("WESL imports are not read yet"),
            ),
            KindSpec::new(kinds::VFX, &[".vfx.ron"], reader(&ron)),
            // A scene names assets by path: `of`, `base`, `settings`, and any handle in a component
            // (a mesh, a material, a script). Entity ids and names are not references.
            KindSpec::new(
                kinds::SCENE,
                &[".scene.ron"],
                Refs::Reader(Arc::new(SceneReader)),
            ),
            // A prefab is the same format with exactly one root entity; it has its own kind so the
            // browser, the editor mode and the Gobo APIs tell it from a level.
            KindSpec::new(
                kinds::PREFAB,
                &[".prefab.ron"],
                Refs::Reader(Arc::new(SceneReader)),
            ),
            KindSpec::new(kinds::DATA, &[".data.ron"], reader(&ron)),
            KindSpec::new(kinds::SCRIPT, &[".gobo"], reader(&gobo)),
            KindSpec::new(
                kinds::TEXTURE,
                &[".png", ".jpg", ".jpeg", ".ktx2", ".hdr", ".exr"],
                Refs::Leaf,
            ),
            KindSpec::new(kinds::MODEL, &[".glb", ".gltf"], Refs::Leaf),
            KindSpec::new(kinds::AUDIO, &[".ogg", ".wav", ".mp3", ".flac"], Refs::Leaf),
            KindSpec::new(kinds::INPUT_MAP, &[".input.ron"], reader(&ron)),
            KindSpec::new(kinds::LOCALIZATION, &[".loc.ron"], Refs::Leaf),
            KindSpec::new(kinds::CURVE, &[".curve.ron"], Refs::Leaf),
            KindSpec::new(kinds::GRADIENT, &[".gradient.ron"], Refs::Leaf),
            KindSpec::new(kinds::KERNEL_PRESET, &[".kernel.ron"], reader(&ron)),
            KindSpec::new(kinds::PIPELINES, &["pipelines.ron"], reader(&ron)),
            // A UI document is a scene: its `of:` (a widget prefab) and any handle name assets.
            KindSpec::new(kinds::UI, &[".ui.ron"], Refs::Reader(Arc::new(SceneReader))),
            KindSpec::new(kinds::STYLE, &[".style.ron"], reader(&ron)),
        ] {
            reg.register(spec);
        }
        reg
    }

    /// Adds the kinds the given packages declare (`[[asset_kinds]]`). A package never replaces one
    /// of Prism's own kinds: a declaration whose id or file ending is already taken is skipped.
    pub fn register_package_kinds<'a>(
        &mut self,
        packages: impl IntoIterator<Item = &'a crate::pkg::package::PackageManifest>,
    ) {
        for m in packages {
            for d in &m.asset_kinds {
                let id = KindId::new(d.id.clone());
                let taken = self
                    .get(&id)
                    .is_some_and(|s| s.meta.package.as_deref() != Some(&m.id))
                    || self
                        .specs
                        .iter()
                        .any(|s| s.id != id && s.patterns.iter().any(|p| p == &d.ext));
                if !taken {
                    self.register(KindSpec::from_decl(&m.id, d));
                }
            }
        }
    }

    /// Add a kind, replacing one with the same id.
    pub fn register(&mut self, spec: KindSpec) {
        self.specs.retain(|s| s.id != spec.id);
        self.specs.push(spec);
    }

    pub fn get(&self, id: &KindId) -> Option<&KindSpec> {
        self.specs.iter().find(|s| &s.id == id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &KindSpec> {
        self.specs.iter()
    }

    /// The kind of a file, from its name (path separators are `/`). `None`: not an asset.
    pub fn classify(&self, path: &str) -> Option<&KindSpec> {
        let name = path.rsplit('/').next().unwrap_or(path);
        if name.ends_with(".meta") {
            return None; // Bevy's loader settings, they belong to the asset next to them
        }
        let mut best: Option<(&KindSpec, usize)> = None;
        for spec in &self.specs {
            for pattern in &spec.patterns {
                let hit = if pattern.starts_with('.') {
                    name.len() > pattern.len() && name.ends_with(pattern.as_str())
                } else {
                    name == pattern
                };
                if hit && best.is_none_or(|(_, len)| pattern.len() > len) {
                    best = Some((spec, pattern.len()));
                }
            }
        }
        best.map(|(spec, _)| spec)
    }

    pub fn kind_of(&self, path: &str) -> Option<KindId> {
        self.classify(path).map(|s| s.id.clone())
    }

    /// A file name split into its stem and its extension: the longest pattern of a registered kind
    /// that the name ends with (`rock.mat.ron` is `rock` and `.mat.ron`), else the text from the
    /// last dot (`notes.txt`), else no extension. The extension keeps its dot. Renaming edits the
    /// stem and keeps the extension, so a rename cannot turn an asset into something else.
    pub fn split_name<'a>(&self, name: &'a str) -> (&'a str, &'a str) {
        if let Some(spec) = self.classify(name) {
            let mut best = "";
            for pattern in &spec.patterns {
                let hit = if pattern.starts_with('.') {
                    name.len() > pattern.len() && name.ends_with(pattern.as_str())
                } else {
                    name == pattern
                };
                if hit && pattern.len() > best.len() {
                    best = pattern;
                }
            }
            if best.starts_with('.') {
                return name.split_at(name.len() - best.len());
            }
            return (name, "");
        }
        match name.rfind('.') {
            Some(i) if i > 0 => name.split_at(i),
            _ => (name, ""),
        }
    }
}

/// Every string literal of a RON file that names a registered kind of asset (`parent`, `inherits`,
/// `graph`, textures, shaders, subgraphs…). Prism's text formats write references as plain path
/// literals, so this reads all of them without knowing each format's field names. Comments are
/// skipped; literals with escapes or raw strings are not paths and are ignored.
pub struct RonPathReader;

impl ReferenceReader for RonPathReader {
    fn references(&self, ctx: &ReadContext<'_>) -> Result<Vec<RawRef>, ReadError> {
        let mut refs = Vec::new();
        for lit in ron_string_literals(ctx.text)? {
            let value = &ctx.text[lit.clone()];
            let plausible = !value.is_empty()
                && !value.starts_with('/')
                && (!value.contains("://") || crate::project::is_package_path(value))
                && !value.chars().any(char::is_whitespace);
            if plausible && ctx.registry.classify(value).is_some() {
                refs.push(RawRef {
                    target: value.to_string(),
                    span: lit,
                    class: RefClass::Path,
                });
            }
        }
        Ok(refs)
    }
}

/// The references of a package kind whose paths are relative to the file's own folder (a sprite
/// sheet's clip images): every string literal that, joined to the folder (and to the value of the
/// `base_field` literal when there is one), names a registered asset that exists. A literal that
/// starts with `/` is from the asset root. They are [`RefClass::Symbol`] links: a move does not
/// rewrite them (the text is not the asset path), but the dependency index, the previews and the
/// Details panel see them.
pub struct RelativePathReader {
    pub base_field: Option<String>,
}

impl ReferenceReader for RelativePathReader {
    fn references(&self, ctx: &ReadContext<'_>) -> Result<Vec<RawRef>, ReadError> {
        let lits = ron_string_literals(ctx.text)?;
        let folder = ctx.path.rsplit_once('/').map_or("", |(d, _)| d);
        let base = self.base_field.as_deref().and_then(|f| {
            lits.iter().find_map(|l| {
                let before = ctx.text[..l.start.saturating_sub(1)].trim_end();
                before
                    .strip_suffix(':')
                    .map(str::trim_end)
                    .filter(|b| {
                        b.ends_with(f)
                            && !b[..b.len() - f.len()]
                                .ends_with(|c: char| c.is_alphanumeric() || c == '_')
                    })
                    .map(|_| ctx.text[l.clone()].to_string())
            })
        });
        let mut refs = Vec::new();
        for lit in lits {
            let value = &ctx.text[lit.clone()];
            if value.is_empty() || value.contains("://") || value.chars().any(char::is_whitespace) {
                continue;
            }
            let target = if let Some(abs) = value.strip_prefix('/') {
                abs.to_string()
            } else {
                let mut t = String::from(folder);
                for part in [base.as_deref().unwrap_or(""), value] {
                    if part.is_empty() {
                        continue;
                    }
                    if !t.is_empty() && !t.ends_with('/') {
                        t.push('/');
                    }
                    t.push_str(part);
                }
                normalize_rel(&t)
            };
            if ctx.registry.classify(&target).is_some() {
                refs.push(RawRef {
                    target,
                    span: lit,
                    class: RefClass::Symbol,
                });
            }
        }
        Ok(refs)
    }
}

/// `a/./b/../c` is `a/c`.
fn normalize_rel(p: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in p.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            x => out.push(x),
        }
    }
    out.join("/")
}

/// The references of a `.scene.ron`: every string literal that names a registered kind of asset,
/// except the values of `id`, `name` and `parent` (an entity called `"icon.png"` is not a
/// reference). A move or a rename of an asset rewrites these in place, one line each (bead
/// `prism-studio-nq1.58`).
pub struct SceneReader;

impl ReferenceReader for SceneReader {
    fn references(&self, ctx: &ReadContext<'_>) -> Result<Vec<RawRef>, ReadError> {
        let mut refs = RonPathReader.references(ctx)?;
        refs.retain(|r| {
            // `span` is inside the quotes: look at what comes before the opening one.
            let before = ctx.text[..r.span.start.saturating_sub(1)].trim_end();
            !["id:", "name:", "parent:"]
                .iter()
                .any(|k| before.ends_with(k))
        });
        // A behaviour a component key names (`"ship::Ship": (..)`) is the script that declares it.
        if let Some(prefix) = ctx.project.scripts_asset_prefix() {
            for lit in ron_string_literals(ctx.text)? {
                let value = &ctx.text[lit.clone()];
                let is_key = ctx.text[lit.end + 1..].trim_start().starts_with(':');
                if is_key
                    && let Some(file) = crate::links::behaviour_file(&prefix, value)
                    && ctx.scan.files.contains_key(&file)
                {
                    refs.push(RawRef {
                        target: file,
                        span: lit,
                        class: RefClass::Symbol,
                    });
                }
            }
        }
        Ok(refs)
    }
}

/// Byte ranges (inside the quotes) of the plain string literals of a RON text.
pub fn ron_string_literals(text: &str) -> Result<Vec<Range<usize>>, ReadError> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                let start = i;
                let mut depth = 0usize;
                loop {
                    match (bytes.get(i), bytes.get(i + 1)) {
                        (Some(b'/'), Some(b'*')) => {
                            depth += 1;
                            i += 2;
                        }
                        (Some(b'*'), Some(b'/')) => {
                            depth -= 1;
                            i += 2;
                            if depth == 0 {
                                break;
                            }
                        }
                        (Some(_), _) => i += 1,
                        (None, _) => {
                            return Err(ReadError {
                                message: "unterminated block comment".into(),
                                offset: start,
                            });
                        }
                    }
                }
            }
            b'\'' => {
                // a char literal ('"' must not open a string)
                i += 1;
                if bytes.get(i) == Some(&b'\\') {
                    i += 1;
                }
                // skip one (possibly multi-byte) char, then the closing quote
                i += text[i..].chars().next().map_or(0, char::len_utf8);
                if bytes.get(i) == Some(&b'\'') {
                    i += 1;
                }
            }
            b'r' if matches!(bytes.get(i + 1), Some(b'"' | b'#'))
                && (i == 0 || !is_ident(bytes[i - 1])) =>
            {
                // raw string r#"..."#
                let start = i;
                let mut j = i + 1;
                let mut hashes = 0;
                while bytes.get(j) == Some(&b'#') {
                    hashes += 1;
                    j += 1;
                }
                if bytes.get(j) != Some(&b'"') {
                    i += 1;
                    continue;
                }
                let closer = format!("\"{}", "#".repeat(hashes));
                match text[j + 1..].find(&closer) {
                    Some(end) => i = j + 1 + end + closer.len(),
                    None => {
                        return Err(ReadError {
                            message: "unterminated raw string".into(),
                            offset: start,
                        });
                    }
                }
            }
            b'"' => {
                let start = i + 1;
                let mut j = start;
                let mut escaped = false;
                loop {
                    match bytes.get(j) {
                        None | Some(b'\n') => {
                            return Err(ReadError {
                                message: "unterminated string literal".into(),
                                offset: i,
                            });
                        }
                        Some(b'\\') => {
                            escaped = true;
                            j += 2;
                        }
                        Some(b'"') => break,
                        Some(_) => j += 1,
                    }
                }
                if !escaped {
                    out.push(start..j);
                }
                i = j + 1;
            }
            _ => i += 1,
        }
    }
    Ok(out)
}

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The references of a `.gobo` script: `use asset "path" as name`, and `use a::b::item` module
/// imports resolved to the file that holds the module (module path = file path under the
/// project's `scripts.root`).
///
/// A module import names a project file only when its first segment matches a file or directory
/// of the scripts root; anything else (`std`, `ecs`, `time`, host modules) is not a reference.
pub struct GoboReader;

impl ReferenceReader for GoboReader {
    fn references(&self, ctx: &ReadContext<'_>) -> Result<Vec<RawRef>, ReadError> {
        let scripts = ctx.project.scripts_asset_prefix();
        let mut refs = Vec::new();
        let mut offset = 0;
        for line in ctx.text.split_inclusive('\n') {
            let line_start = offset;
            offset += line.len();
            let trimmed = line.trim_start();
            let Some(rest) = trimmed.strip_prefix("use ") else {
                continue;
            };
            let indent = line.len() - trimmed.len();
            let rest_start = line_start + indent + "use ".len();
            let rest_trim = rest.trim_start();
            let rest_start = rest_start + (rest.len() - rest_trim.len());
            if let Some(after) = rest_trim.strip_prefix("asset") {
                let after_trim = after.trim_start();
                if let Some(body) = after_trim.strip_prefix('"') {
                    if let Some(end) = body.find('"') {
                        let start = rest_start + (rest_trim.len() - body.len());
                        refs.push(RawRef {
                            target: body[..end].to_string(),
                            span: start..start + end,
                            class: RefClass::Path,
                        });
                    } else {
                        return Err(ReadError {
                            message: "unterminated `use asset` path".into(),
                            offset: rest_start,
                        });
                    }
                    continue;
                }
            }
            let Some(prefix) = scripts.as_deref() else {
                continue;
            };
            // `use a::b::c;` `use a::b::{c, d};` `use a::b as x`
            let path_end = rest_trim
                .find(|c: char| c == ';' || c == '{' || c.is_whitespace())
                .unwrap_or(rest_trim.len());
            let path = rest_trim[..path_end].trim_end_matches("::");
            let segments: Vec<&str> = path.split("::").filter(|s| !s.is_empty()).collect();
            let Some(first) = segments.first() else {
                continue;
            };
            let file_of = |n: usize| format!("{prefix}/{}.gobo", segments[..n].join("/"));
            let is_project_module = ctx
                .scan
                .files
                .contains_key(&format!("{prefix}/{first}.gobo"))
                || ctx.scan.has_dir(&format!("{prefix}/{first}"));
            if !is_project_module {
                continue;
            }
            // the longest prefix of the path that is a file; the rest names items inside it
            let target = (1..=segments.len())
                .rev()
                .map(file_of)
                .find(|f| ctx.scan.files.contains_key(f))
                .unwrap_or_else(|| file_of(segments.len()));
            refs.push(RawRef {
                target,
                span: rest_start..rest_start + path.len(),
                class: RefClass::Module,
            });
        }
        // An asset path in a string (`ui::spawn("ui/hud.ui.ron")`, `asset::data_file("data/x.data.ron")`).
        for lit in ron_string_literals(ctx.text).unwrap_or_default() {
            let value = &ctx.text[lit.clone()];
            if ctx.scan.files.contains_key(value) && !refs.iter().any(|r| r.span == lit) {
                refs.push(RawRef {
                    target: value.to_string(),
                    span: lit,
                    class: RefClass::Path,
                });
            }
        }
        // `Action::Fire` is the input map that defines `fire`.
        for (span, name) in action_uses(ctx.text) {
            for map in ctx.links.actions.get(&name).into_iter().flatten() {
                refs.push(RawRef {
                    target: map.clone(),
                    span: span.clone(),
                    class: RefClass::Symbol,
                });
            }
        }
        // `@node` ids are the widgets of the UI documents whose controller this script declares.
        if let Some(at) = code_find(ctx.text, "@node(")
            && let Some(docs) = ctx.links.controllers.get(ctx.path)
        {
            for d in docs {
                refs.push(RawRef {
                    target: d.clone(),
                    span: at..at + "@node".len(),
                    class: RefClass::Symbol,
                });
            }
        }
        Ok(refs)
    }
}

/// `Action::Fire` in code (not in a comment or a string): the span of the whole `Action::Fire` and
/// the variant's name.
pub fn action_uses(text: &str) -> Vec<(Range<usize>, String)> {
    let mut out = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let code = code_part(line);
        let mut from = 0;
        while let Some(i) = code[from..].find("Action::") {
            let start = from + i;
            let after = start + "Action::".len();
            let boundary_ok = start == 0 || !is_ident(code.as_bytes()[start - 1]);
            let end = code[after..]
                .bytes()
                .position(|b| !is_ident(b))
                .map_or(code.len(), |n| after + n);
            if boundary_ok && end > after {
                out.push((offset + start..offset + end, code[after..end].to_string()));
            }
            from = end.max(after);
        }
        offset += line.len();
    }
    out
}

/// The part of a script line that is code: before a `//` that is outside a string, and with the
/// text of strings blanked, so a search does not find a word inside either.
fn code_part(line: &str) -> String {
    let b = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let (mut i, mut in_str) = (0, false);
    while i < b.len() {
        let c = b[i];
        if in_str {
            if c == b'\\' {
                out.push_str("  ");
                i += 2;
                continue;
            }
            if c == b'"' {
                in_str = false;
                out.push('"');
            } else {
                out.push(if c < 0x80 { ' ' } else { 'x' });
            }
        } else if c == b'"' {
            in_str = true;
            out.push('"');
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            break;
        } else {
            out.push(c as char);
        }
        i += 1;
    }
    out
}

/// The offset of the first `needle` in the code of `text`.
fn code_find(text: &str, needle: &str) -> Option<usize> {
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if let Some(i) = code_part(line).find(needle) {
            return Some(offset + i);
        }
        offset += line.len();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lits(text: &str) -> Vec<&str> {
        ron_string_literals(text)
            .unwrap()
            .into_iter()
            .map(|r| &text[r])
            .collect()
    }

    #[test]
    fn classify_by_longest_suffix_and_exact_name() {
        let reg = KindRegistry::builtin();
        assert_eq!(reg.kind_of("materials/rock.mat.ron"), Some(kinds::MATERIAL));
        assert_eq!(
            reg.kind_of("scenes/levels/hall.scene.ron"),
            Some(kinds::SCENE)
        );
        // F2: a prefab is its own kind, told from a level by the extension
        assert_eq!(reg.kind_of("prefabs/crate.prefab.ron"), Some(kinds::PREFAB));
        assert_eq!(reg.split_name("crate.prefab.ron"), ("crate", ".prefab.ron"));
        assert_eq!(reg.kind_of("textures/moss.png"), Some(kinds::TEXTURE));
        assert_eq!(reg.kind_of("pipelines.ron"), Some(kinds::PIPELINES));
        assert_eq!(reg.kind_of("sub/pipelines.ron"), Some(kinds::PIPELINES));
        assert_eq!(reg.kind_of("sub/my_pipelines.ron"), None);
        assert_eq!(reg.kind_of("textures/moss.png.meta"), None);
        assert_eq!(
            reg.kind_of(".mat.ron"),
            None,
            "a bare extension is not a name"
        );
        assert_eq!(reg.kind_of("notes.txt"), None);
        // G3+U1: a UI document and a style sheet are kinds of their own, not "a .ron"
        assert_eq!(reg.kind_of("ui/hud.ui.ron"), Some(kinds::UI));
        assert_eq!(reg.kind_of("ui/theme.style.ron"), Some(kinds::STYLE));
        assert_eq!(
            reg.kind_of("graphs/nodes/dissolve.wesl"),
            Some(kinds::SHADER)
        );
    }

    #[test]
    fn register_replaces_by_id_and_adds_new_kinds() {
        let mut reg = KindRegistry::builtin();
        reg.register(KindSpec::new(KindId::new("Fake"), &[".fake"], Refs::Leaf));
        assert_eq!(reg.kind_of("a/b.fake"), Some(KindId::new("Fake")));
        reg.register(KindSpec::new(kinds::MATERIAL, &[".material"], Refs::Leaf));
        assert_eq!(reg.kind_of("a.mat.ron"), None);
        assert_eq!(reg.kind_of("a.material"), Some(kinds::MATERIAL));
    }

    #[test]
    fn ron_literals_skip_comments_chars_and_raw_strings() {
        let text = "// a \"comment\" with quotes\n(\n a: \"x/y.png\", /* \"no\" /* nested */ \"no\" */ b: '\"', c: r#\"raw \"q\" \"#, d: \"e\\n\", f: \"z.mat.ron\",\n)";
        assert_eq!(lits(text), ["x/y.png", "z.mat.ron"]);
    }

    #[test]
    fn ron_literals_report_unterminated_strings() {
        let err = ron_string_literals("(a: \"oops,\n b: 1)").unwrap_err();
        assert_eq!(err.offset, 4);
    }
}
