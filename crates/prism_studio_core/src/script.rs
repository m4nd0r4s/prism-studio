//! Gobo scripts in the Studio (S11): the analysis of `.gobo` files for the script editor, the
//! Problems list and Details.
//!
//! Gobo is a dependency, used as it is (it is paused): this module links `gobo-lsp`'s in-process
//! [`Workspace`] (no JSON-RPC, no second process) and turns what it answers into plain data the
//! UI can keep: [`ScriptReport`] (diagnostics, highlight tokens, the type table of the whole
//! project) and the answers to *go to definition* and *hover*. The type table is produced by the
//! compiler from declarations, never by running script code, so it survives a half-written file.
//!
//! The host is **not** `Send` (`Workspace` holds `Rc`s): a Studio keeps it where one thread
//! reaches it and shares the reports.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use gobo_core::schema::{EnumDesc, FieldDesc, TypeDesc, TypeRef, TypeTable, Value};
use gobo_lsp::json::Json;
use gobo_lsp::text::Encoding;
use gobo_lsp::workspace::{Document, Workspace, path_to_uri, uri_to_path};
use gobo_lsp::{diag, nav, tokens};

/// How bad a diagnostic is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sev {
    /// The script does not compile.
    Error,
    /// It compiles; the compiler or a lint has something to say.
    Warning,
}

/// A diagnostic of a script, with its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptDiag {
    /// How bad.
    pub severity: Sev,
    /// The compiler's code (`E0201`).
    pub code: String,
    /// What is wrong (it may carry a `help:` line).
    pub message: String,
    /// Byte range in the text that was analysed.
    pub start: usize,
    /// End of the range.
    pub end: usize,
    /// 1-based line of the start.
    pub line: usize,
    /// 1-based column (in bytes) of the start.
    pub col: usize,
}

/// The class of a token, as the editor colours it (the theme table in `highlight` gives each its
/// colour). Gobo's semantic tokens, its lexer and the WESL lexer all speak this vocabulary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenClass {
    /// `use`, `as`, `in`, `and`, `or`, `not`: a keyword that is none of the three below.
    Keyword,
    /// `if`, `else`, `while`, `for`, `loop`, `match`, `return`, `break`, `continue`, `wait_until`.
    KeywordControl,
    /// `fn`, `struct`, `enum`, `trait`, `impl`, `coro`, `system`, `import`: what declares.
    KeywordDecl,
    /// `let`, `var`, `export`, `const`, `data`: what stores.
    KeywordStorage,
    /// A type name (struct, behaviour, enum, a host type).
    Type,
    /// A generic parameter.
    TypeParam,
    /// A module path segment (`math` in `math::max`).
    Namespace,
    /// A function.
    Function,
    /// A method.
    Method,
    /// A macro.
    Macro,
    /// A function or type of the language itself or the host (`default library`).
    Builtin,
    /// A parameter, `self`.
    Parameter,
    /// A local.
    Variable,
    /// A field, an export, a state variable.
    Property,
    /// `true`, `false`, a read-only local, a `const`.
    Constant,
    /// An enum variant.
    EnumMember,
    /// A number.
    Number,
    /// A `#a78bfa` colour literal.
    ColorLit,
    /// The text of a string.
    String,
    /// `\n`, `\"` in a string.
    StringEscape,
    /// The braces of `{x}` in a string.
    Interpolation,
    /// `:0.0` in `{hp:0.0}`.
    FormatSpec,
    /// A comment.
    Comment,
    /// A `///` doc comment.
    DocComment,
    /// An operator (`+`, `==`, `=>`, `?`).
    Operator,
    /// Brackets, commas, `:`, `;`, `.`, `::`: plain by choice of the theme.
    Punctuation,
    /// An identifier nothing resolved: plain by choice of the theme.
    Ident,
    /// `@behaviour`, `@range`.
    Decorator,
    /// A path or a URL that opens on a click (a RON asset path, a Markdown link).
    Link,
    /// A Markdown heading.
    Heading,
    /// Markdown emphasis (`*x*`, `**x**`).
    Emphasis,
    /// Code in Markdown (`` `x` ``, a fenced block).
    Code,
    /// Anything else that is classified.
    Other,
}

/// One coloured stretch of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptToken {
    /// Byte offset.
    pub start: usize,
    /// End byte offset (exclusive).
    pub end: usize,
    /// Its class.
    pub class: TokenClass,
}

/// A behaviour of the project, as Add Component and Details know it.
#[derive(Clone, Debug, PartialEq)]
pub struct Behaviour {
    /// The stable name a scene stores (`ship::Ship`; a lone script keeps `Ship`).
    pub name: String,
    /// The type as written (`Ship`).
    pub short: String,
    /// The first doc line.
    pub doc: String,
    /// The module that declares it (`ship`).
    pub module: String,
    /// The file that declares it, absolute.
    pub file: Option<PathBuf>,
    /// 1-based line of the declaration.
    pub line: usize,
    /// `requires A, B` (components the entity must have).
    pub requires: Vec<String>,
    /// `update`, `event(Interacted)`..
    pub hooks: Vec<String>,
    /// `run(restart)`..
    pub coros: Vec<String>,
    /// The exports (fields shown in Details and stored in scenes) and `var`s, in declaration order.
    pub fields: Vec<FieldDesc>,
}

impl Behaviour {
    /// The exported fields only.
    pub fn exports(&self) -> impl Iterator<Item = &FieldDesc> {
        self.fields.iter().filter(|f| f.export)
    }
}

/// The type table of a project's scripts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptTable {
    /// The behaviours the project declares.
    pub behaviours: Vec<Behaviour>,
    /// Every type of the table (structs, `data`, behaviours, host components): what a field's
    /// `TypeRef::Struct(name)` refers to.
    pub types: Vec<TypeDesc>,
    /// Every enum.
    pub enums: Vec<EnumDesc>,
}

impl ScriptTable {
    /// The behaviour with this stable (or short) name.
    pub fn behaviour(&self, name: &str) -> Option<&Behaviour> {
        self.behaviours.iter().find(|b| b.name == name).or_else(|| {
            let tail = name.rsplit("::").next().unwrap_or(name);
            let mut hits = self.behaviours.iter().filter(|b| b.short == tail);
            let first = hits.next()?;
            hits.next().is_none().then_some(first)
        })
    }

    /// The table as Gobo's reader and writer take it.
    pub fn gobo(&self) -> TypeTable {
        TypeTable {
            version: gobo_core::schema::FORMAT_VERSION,
            module: String::new(),
            types: self.types.clone(),
            enums: self.enums.clone(),
            fns: Vec::new(),
        }
    }
}

/// What one analysis of a script says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptReport {
    /// The file (absolute) the diagnostics and tokens belong to.
    pub file: PathBuf,
    /// Its module (`ship`).
    pub module: String,
    /// Diagnostics, in source order.
    pub diagnostics: Vec<ScriptDiag>,
    /// Coloured tokens, in source order.
    pub tokens: Vec<ScriptToken>,
    /// The project's type table at this text.
    pub table: ScriptTable,
}

impl ScriptReport {
    /// How many errors.
    pub fn errors(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Sev::Error)
            .count()
    }
}

/// Where a *go to definition* lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    /// The file, absolute.
    pub file: PathBuf,
    /// 1-based line.
    pub line: usize,
    /// 1-based column in bytes.
    pub col: usize,
}

/// The in-process analysis of a project's scripts.
pub struct ScriptHost {
    ws: Workspace,
    root: PathBuf,
    versions: BTreeMap<String, i32>,
}

impl ScriptHost {
    /// A host for the scripts under `root` (the manifest's `scripts.root`); `None` when the
    /// directory does not exist.
    pub fn open(root: &Path) -> Option<ScriptHost> {
        if !root.is_dir() {
            return None;
        }
        let mut ws = Workspace::new();
        // Columns count bytes: the editor works in byte offsets.
        ws.enc = Encoding::Utf8;
        ws.add_root(root);
        Some(ScriptHost {
            ws,
            root: root.to_path_buf(),
            versions: BTreeMap::new(),
        })
    }

    /// The script root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The `.gobo` files under the root, sorted.
    pub fn files(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        walk(&self.root, 0, &["gobo"], &mut out);
        out.sort();
        out
    }

    /// What an analysis reads: the scripts and the `.goboi` interfaces under the root, sorted.
    pub(crate) fn sources(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        walk(&self.root, 0, &["gobo", "goboi"], &mut out);
        out.sort();
        out
    }

    /// Whether `file` is one of this project's scripts.
    pub fn owns(&self, file: &Path) -> bool {
        file.starts_with(&self.root) && file.extension().is_some_and(|e| e == "gobo")
    }

    /// Tells the host what `file` says now (the editor's text, saved or not).
    pub fn set_text(&mut self, file: &Path, text: &str) {
        let uri = path_to_uri(file);
        let v = self.versions.entry(uri.clone()).or_insert(0);
        *v += 1;
        let version = *v;
        if self.ws.doc(&uri).is_some() {
            self.ws.change(&uri, version, text.to_string());
        } else {
            self.ws.open(&uri, None, text.to_string(), version);
        }
    }

    /// Drops the open copy of `file`: the project reads the disk again.
    pub fn close(&mut self, file: &Path) {
        let uri = path_to_uri(file);
        self.versions.remove(&uri);
        self.ws.close(&uri);
    }

    /// Tells the host a file changed on disk (not open in the editor).
    pub fn file_changed(&mut self, file: &Path) {
        let uri = path_to_uri(file);
        if self.ws.doc(&uri).is_none() {
            self.ws.file_changed(&uri, !file.exists());
        }
    }

    /// The module a file defines (`enemies::formation`).
    pub fn module_of(&self, file: &Path) -> String {
        gobo_core::project::module_name(&self.root, file).unwrap_or_default()
    }

    pub(crate) fn with_doc<T>(
        &self,
        file: &Path,
        f: impl FnOnce(&Workspace, &Document) -> T,
    ) -> Option<T> {
        let uri = path_to_uri(file);
        if let Some(d) = self.ws.doc(&uri) {
            return Some(f(&self.ws, d));
        }
        let d = self.ws.disk_document(&uri)?;
        Some(f(&self.ws, &d))
    }

    /// The analysis of `file`: diagnostics, tokens and the project's type table. A file that is
    /// not open is read from disk and kept open (its diagnostics need an open document).
    pub fn analyse(&mut self, file: &Path) -> Option<ScriptReport> {
        if self.ws.doc(&path_to_uri(file)).is_none() {
            let text = std::fs::read_to_string(file).ok()?;
            self.set_text(file, &text);
        }
        self.with_doc(file, |ws, doc| {
            let a = ws.analysis_for(doc)?;
            let mut diagnostics: Vec<ScriptDiag> = diag::diagnostics(ws, doc)
                .into_iter()
                .map(|s| {
                    let sev = match s.json.get("severity").and_then(Json::as_i64) {
                        Some(1) => Sev::Error,
                        _ => Sev::Warning,
                    };
                    let (start, end) = (s.span.start as usize, s.span.end as usize);
                    let (line, col) = line_col(&doc.text, start);
                    let text = |k: &str| {
                        s.json
                            .get(k)
                            .and_then(Json::as_str)
                            .unwrap_or_default()
                            .to_string()
                    };
                    ScriptDiag {
                        severity: sev,
                        code: text("code"),
                        message: text("message"),
                        start,
                        end,
                        line,
                        col,
                    }
                })
                .collect();
            diagnostics.sort_by_key(|d| (d.start, d.end));
            let table = self.table_from(ws, doc, &a);
            Some(ScriptReport {
                file: file.to_path_buf(),
                module: self.module_of(file),
                diagnostics,
                tokens: crate::highlight::gobo_tokens(
                    &doc.text,
                    &decode_tokens(&doc.text, &tokens::encode(doc, &a)),
                ),
                table,
            })
        })?
    }

    /// The type table of the project, read from any of its files (none open: the first on disk).
    pub fn table(&self) -> Option<ScriptTable> {
        let first = self.files().into_iter().next()?;
        self.with_doc(&first, |ws, doc| {
            let a = ws.analysis_for(doc)?;
            Some(self.table_from(ws, doc, &a))
        })?
    }

    fn table_from(
        &self,
        ws: &Workspace,
        doc: &Document,
        a: &gobo_lsp::semantic::FileAnalysis,
    ) -> ScriptTable {
        let table = TypeTable::from_hir(&self.module_of_uri(&doc.uri), &a.core.hir);
        // where each top-level item is declared: stable name -> (file, line)
        let mut sites: BTreeMap<String, (PathBuf, usize)> = BTreeMap::new();
        for file in self.files() {
            let module = self.module_of(&file);
            let uri = path_to_uri(&file);
            let mut place = |d: &Document| {
                for s in nav::declared_symbols(&d.parsed.module) {
                    let line = line_col(&d.text, s.sel.start as usize).0;
                    let stable = gobo_core::project::qualify(&module, &s.name);
                    sites.insert(stable, (file.clone(), line));
                }
            };
            if let Some(d) = ws.doc(&uri) {
                place(d);
            } else if let Some(d) = ws.disk_document(&uri) {
                place(&d);
            }
        }
        let behaviours = table
            .types
            .iter()
            .filter(|t| t.role == "behaviour")
            .map(|t| {
                let site = sites.get(&t.name);
                let (module, short) = match t.name.rsplit_once("::") {
                    Some((m, s)) => (m.to_string(), s.to_string()),
                    None => (String::new(), t.name.clone()),
                };
                Behaviour {
                    name: t.name.clone(),
                    short,
                    doc: t.doc.lines().next().unwrap_or_default().trim().to_string(),
                    module,
                    file: site.map(|s| s.0.clone()),
                    line: site.map_or(1, |s| s.1),
                    requires: t.requires.clone(),
                    hooks: t.hooks.clone(),
                    coros: t.coros.clone(),
                    fields: t.fields.clone(),
                }
            })
            .collect();
        ScriptTable {
            behaviours,
            types: table.types,
            enums: table.enums,
        }
    }

    fn module_of_uri(&self, uri: &str) -> String {
        uri_to_path(uri)
            .map(|p| self.module_of(&p))
            .unwrap_or_default()
    }

    /// Where the name at byte `offset` of `file` is declared.
    pub fn definition(&self, file: &Path, offset: usize) -> Option<Site> {
        self.with_doc(file, |ws, doc| {
            let a = ws.analysis_for(doc)?;
            let j = nav::definition(ws, doc, &a, offset as u32);
            let loc = match &j {
                Json::Arr(v) => v.first()?,
                Json::Null => return None,
                other => other,
            };
            let uri = loc.get("uri").and_then(Json::as_str)?;
            let start = loc
                .path("range.start")
                .or_else(|| loc.path("targetRange.start"))?;
            Some(Site {
                file: uri_to_path(uri)?,
                line: start.get("line")?.as_u32()? as usize + 1,
                col: start.get("character")?.as_u32()? as usize + 1,
            })
        })?
    }

    /// The hover text (Markdown) for the name at byte `offset` of `file`.
    pub fn hover(&self, file: &Path, offset: usize) -> Option<String> {
        self.with_doc(file, |ws, doc| {
            let a = ws.analysis_for(doc)?;
            let j = nav::hover(doc, &a, offset as u32);
            j.path("contents.value")
                .and_then(Json::as_str)
                .map(str::to_string)
        })?
    }
}

// ---- `@was`: scenes written with an old name read with the new one ---------------------------

/// One rename a scene needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Renamed {
    /// The type (`ship::Ship`).
    pub ty: String,
    /// What the scene says.
    pub from: String,
    /// What the script says now.
    pub to: String,
}

/// Rewrites a scene (RON text) so that what a script renamed with `@was("old")` reads with its new
/// name: an export of a behaviour, a field of a struct inside it, and an enum variant. Only the
/// renamed names are spliced (one line each, comments and order survive). `None` when the scene
/// needs nothing. Lists and maps inside a value are not followed (recorded as a limit).
pub fn migrate_scene(text: &str, table: &ScriptTable) -> Option<(String, Vec<Renamed>)> {
    use prism_doc::{Kind, RonDoc, Seg};
    let doc = RonDoc::parse(text).ok()?;
    let types = table.gobo();
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let mut notes: Vec<Renamed> = Vec::new();

    /// The span of the key written before the value at `value_start`.
    fn key_before(src: &str, value_start: usize) -> Option<std::ops::Range<usize>> {
        let b = src.as_bytes();
        let mut i = value_start;
        while i > 0 && b[i - 1].is_ascii_whitespace() {
            i -= 1;
        }
        if i == 0 || b[i - 1] != b':' {
            return None;
        }
        i -= 1;
        while i > 0 && b[i - 1].is_ascii_whitespace() {
            i -= 1;
        }
        let end = i;
        while i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_') {
            i -= 1;
        }
        (i < end).then_some(i..end)
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_struct(
        doc: &RonDoc,
        types: &TypeTable,
        path: &[Seg],
        ty: &str,
        owner: &str,
        edits: &mut Vec<(std::ops::Range<usize>, String)>,
        notes: &mut Vec<Renamed>,
        depth: usize,
    ) {
        let Some(t) = types.find(ty) else { return };
        let Ok((Kind::Struct, entries)) = doc.entries(path) else {
            return;
        };
        for e in entries {
            let Seg::Key(key) = &e.seg else { continue };
            let field = t.fields.iter().find(|f| &f.name == key).or_else(|| {
                t.fields
                    .iter()
                    .find(|f| f.attrs.was.as_deref() == Some(key.as_str()))
            });
            let Some(f) = field else { continue };
            if &f.name != key
                && let Some(k) = key_before(doc.text(), e.span.start)
            {
                edits.push((k, f.name.clone()));
                notes.push(Renamed {
                    ty: owner.to_string(),
                    from: key.clone(),
                    to: f.name.clone(),
                });
            }
            let mut inner = path.to_vec();
            inner.push(Seg::Key(key.clone()));
            walk_value(
                doc,
                types,
                &inner,
                &f.ty,
                &e,
                owner,
                edits,
                notes,
                depth + 1,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_value(
        doc: &RonDoc,
        types: &TypeTable,
        path: &[Seg],
        ty: &TypeRef,
        entry: &prism_doc::Entry,
        owner: &str,
        edits: &mut Vec<(std::ops::Range<usize>, String)>,
        notes: &mut Vec<Renamed>,
        depth: usize,
    ) {
        if depth > 6 {
            return;
        }
        match ty {
            TypeRef::Struct(n) | TypeRef::Data(n) => {
                walk_struct(doc, types, path, n, owner, edits, notes, depth);
            }
            TypeRef::Enum(n) => {
                let Some(en) = types.find_enum(n) else { return };
                let word: String = entry
                    .text
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if let Some(v) = en
                    .variants
                    .iter()
                    .find(|v| v.was.as_deref() == Some(word.as_str()))
                    && !en.variants.iter().any(|x| x.name == word)
                {
                    let at = entry.span.start;
                    edits.push((at..at + word.len(), v.name.clone()));
                    notes.push(Renamed {
                        ty: owner.to_string(),
                        from: word,
                        to: v.name.clone(),
                    });
                }
            }
            _ => {}
        }
    }

    let (_, entities) = doc.entries(&[Seg::key("entities")]).ok()?;
    for ent in entities {
        let base = [
            Seg::key("entities"),
            ent.seg.clone(),
            Seg::key("components"),
        ];
        let Ok((_, comps)) = doc.entries(&base) else {
            continue;
        };
        for c in comps {
            let Seg::Key(name) = &c.seg else { continue };
            let Some(b) = table.behaviour(name) else {
                continue;
            };
            let mut path = base.to_vec();
            path.push(c.seg.clone());
            walk_struct(
                &doc, &types, &path, &b.name, &b.name, &mut edits, &mut notes, 0,
            );
        }
    }
    if edits.is_empty() {
        return None;
    }
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut out = text.to_string();
    for (r, with) in edits {
        out.replace_range(r, &with);
    }
    Some((out, notes))
}

pub(crate) fn walk(dir: &Path, depth: usize, kinds: &[&str], out: &mut Vec<PathBuf>) {
    if depth > 8 {
        return;
    }
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for e in read.flatten() {
        let p = e.path();
        if p.is_dir() {
            if !e.file_name().to_string_lossy().starts_with('.') {
                walk(&p, depth + 1, kinds, out);
            }
        } else if p.extension().is_some_and(|x| kinds.iter().any(|k| x == *k)) {
            out.push(p);
        }
    }
}

/// 1-based line and byte column of `offset` in `text`.
pub fn line_col(text: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(text.len());
    let before = &text.as_bytes()[..offset];
    let line = before.iter().filter(|b| **b == b'\n').count() + 1;
    let col = offset
        - before
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |i| i + 1)
        + 1;
    (line, col)
}

/// The protocol's delta-encoded tokens as byte ranges (the host counts columns in bytes).
fn decode_tokens(text: &str, data: &[u32]) -> Vec<ScriptToken> {
    let mut starts = vec![0usize];
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    let (mut line, mut col) = (0usize, 0usize);
    let mut out = Vec::with_capacity(data.len() / 5);
    for t in data.as_chunks::<5>().0.iter() {
        let (dl, dc, len, ty) = (t[0] as usize, t[1] as usize, t[2] as usize, t[3] as usize);
        if dl == 0 {
            col += dc;
        } else {
            line += dl;
            col = dc;
        }
        let Some(&base) = starts.get(line) else { break };
        let start = base + col;
        let end = (start + len).min(text.len());
        if start >= end || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
            continue;
        }
        let class = crate::highlight::from_semantic(
            tokens::TYPES.get(ty).copied().unwrap_or(""),
            t[4],
            &text[start..end],
        );
        out.push(ScriptToken { start, end, class });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIP: &str = r#"use ecs::{@behaviour, @on}
use bevy::Transform
use editor::{@range, @was}

/// The player's ship.
@behaviour(requires: [Transform])
struct Ship {
    export @range(1, 20) speed: float = 9.0
    export mode: Mode = Mode::Calm
    var cd: float = 0.0
}

enum Mode {
    Calm,
    @was("Angry") Furious,
}

impl Ship {
    @on(update)
    fn update(var self, dt: float) {
        self.cd = self.cd - dt
    }
}
"#;

    /// What the game's `host.goboi` says (the plugin writes it): `Transform` is a component.
    const HOST: &str = "@component @module(\"bevy\") struct Transform {\n    translation: Vec3 = Vec3::new(0.0, 0.0, 0.0),\n}\n";

    fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, ScriptHost) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("gobo.toml"), "").unwrap();
        std::fs::write(dir.path().join("host.goboi"), HOST).unwrap();
        for (name, text) in files {
            let p = dir.path().join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        let host = ScriptHost::open(dir.path()).unwrap();
        (dir, host)
    }

    #[test]
    fn a_behaviour_is_in_the_table_with_its_exports_and_a_place() {
        let (dir, mut host) = project(&[("ship.gobo", SHIP)]);
        let r = host.analyse(&dir.path().join("ship.gobo")).unwrap();
        assert_eq!(r.errors(), 0, "{:?}", r.diagnostics);
        let b = r.table.behaviour("ship::Ship").expect("the behaviour");
        assert_eq!(b.short, "Ship");
        assert_eq!(b.module, "ship");
        assert_eq!(b.requires, ["Transform"]);
        assert_eq!(
            b.exports().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["speed", "mode"]
        );
        assert_eq!(b.line, 7);
        assert!(b.file.as_ref().is_some_and(|f| f.ends_with("ship.gobo")));
        assert!(b.doc.contains("ship"));
        assert!(!r.tokens.is_empty());
    }

    #[test]
    fn a_broken_file_reports_its_errors_and_keeps_the_table_of_the_rest() {
        let broken = SHIP.replace("self.cd - dt", "self.cd - dtt");
        let (dir, mut host) = project(&[("ship.gobo", &broken)]);
        let r = host.analyse(&dir.path().join("ship.gobo")).unwrap();
        assert_eq!(r.errors(), 1, "{:?}", r.diagnostics);
        let d = &r.diagnostics[0];
        assert_eq!(d.line, 21);
        assert!(d.message.contains("dtt"));
    }

    #[test]
    fn an_edit_is_seen_at_once_and_definition_finds_the_declaration() {
        let (dir, mut host) = project(&[("ship.gobo", SHIP)]);
        let f = dir.path().join("ship.gobo");
        let edited = SHIP.replace("speed: float = 9.0", "speed: float = 5.0");
        host.set_text(&f, &edited);
        let r = host.analyse(&f).unwrap();
        let b = r.table.behaviour("Ship").unwrap();
        assert_eq!(
            b.exports().next().unwrap().default,
            Some(gobo_core::schema::Value::Float(5.0))
        );
        // `Mode` in the type of `mode` goes to the enum
        let at = edited.find("mode: Mode").unwrap() + 7;
        let site = host.definition(&f, at).expect("a definition");
        assert_eq!((site.line, site.file.ends_with("ship.gobo")), (13, true));
    }

    #[test]
    fn a_module_in_another_file_is_stable_named_and_found() {
        let (_dir, host) = project(&[
            ("ship.gobo", SHIP),
            (
                "enemies/mine.gobo",
                "use ecs::{@behaviour}\n@behaviour\nstruct Mine { export fuse: float = 2.0 }\n",
            ),
        ]);
        let t = host.table().unwrap();
        let m = t.behaviour("enemies::mine::Mine").expect("qualified name");
        assert!(m.file.as_ref().unwrap().ends_with("enemies/mine.gobo"));
    }

    #[test]
    fn a_scene_with_old_names_is_rewritten_with_the_new_ones() {
        let renamed = SHIP.replace(
            "var cd: float = 0.0",
            "export @was(\"pace\") cooldown: float = 0.28\n    var cd: float = 0.0",
        );
        let (_dir, mut host) = project(&[("ship.gobo", &renamed)]);
        let f = _dir.path().join("ship.gobo");
        let t = host.analyse(&f).unwrap().table;
        let scene = r#"(
    version: 1,
    role: Level,
    name: "S",
    entities: [
        ( id: "a", name: "A", components: { "ship::Ship": ( speed: 12.0, pace: 0.5, mode: Angry ), "Transform": () } ),
        ( id: "b", name: "B", components: { "ship::Ship": ( speed: 3.0 ) } ),
        ( id: "c", name: "C" ),
    ],
)
"#;
        let (out, notes) = migrate_scene(scene, &t).expect("renames");
        assert_eq!(
            out,
            scene
                .replace("pace: 0.5", "cooldown: 0.5")
                .replace("Angry", "Furious")
        );
        assert_eq!(notes.len(), 2);
        // nothing left to do
        assert!(migrate_scene(&out, &t).is_none());
    }

    #[test]
    fn volleys_scripts_read_without_errors() {
        let volley = Path::new("/Users/diogoleite/dev/.personal/volley/scripts");
        let Some(mut host) = ScriptHost::open(volley) else {
            return;
        };
        for f in host.files() {
            let r = host.analyse(&f).unwrap();
            assert_eq!(r.errors(), 0, "{}: {:?}", f.display(), r.diagnostics);
        }
        let t = host.table().unwrap();
        assert!(t.behaviour("ship::Ship").is_some(), "{:?}", t.behaviours);
    }
}
