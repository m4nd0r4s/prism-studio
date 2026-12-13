//! WESL and WGSL in the code editor (I4): highlighting, completion and diagnostics.
//!
//! * [`tokens`] is a small lexer (keywords, types, built-in functions, attributes, numbers,
//!   comments, and Prism's `import a::b::{c, d};` lines);
//! * [`complete`] offers keywords, built-ins, types, attributes, the names the file declares, the
//!   functions of the modules it imports (`bevy_prism::math`, a project file) and the parameters of
//!   the materials that name the file as their shader;
//! * [`diagnose`] compiles the file the way Prism does (wesl composes the imports, naga validates
//!   the result) and maps what fails to lines of the file. It runs on save, on the worker.
//!
//! A module Prism generates at build time (`bevy_prism::material`, ...) cannot be resolved here; an
//! import of one is a warning, never an error.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use wesl::error::ResolveError;
use wesl::resolver::{FileResolver, Resolver, Router, VirtualResolver};
use wesl::{CompileOptions, Compiler};
use wgsl_parse::syntax::{ModulePath, PathOrigin};

use crate::script::{ScriptDiag, ScriptToken, Sev, TokenClass};
use crate::script_lsp::{CompletionItem, ItemKind};

/// Prism's shader library: the modules `bevy_prism::*` imports resolve to.
const LIBRARY: &[(&str, &str)] = &[
    (
        "math",
        include_str!("../../../../prism/crates/prism_shader/src/wesl/lib/math.wesl"),
    ),
    (
        "random",
        include_str!("../../../../prism/crates/prism_shader/src/wesl/lib/random.wesl"),
    ),
    (
        "color",
        include_str!("../../../../prism/crates/prism_shader/src/wesl/lib/color.wesl"),
    ),
    (
        "noise",
        include_str!("../../../../prism/crates/prism_shader/src/wesl/lib/noise.wesl"),
    ),
    (
        "sdf",
        include_str!("../../../../prism/crates/prism_shader/src/wesl/lib/sdf.wesl"),
    ),
    (
        "uv",
        include_str!("../../../../prism/crates/prism_shader/src/wesl/lib/uv.wesl"),
    ),
    (
        "scene_math",
        include_str!("../../../../prism/crates/prism_shader/src/wesl/lib/scene_math.wesl"),
    ),
];

const KEYWORDS: &[&str] = &[
    "alias",
    "break",
    "case",
    "const",
    "const_assert",
    "continue",
    "continuing",
    "default",
    "diagnostic",
    "discard",
    "else",
    "enable",
    "false",
    "fn",
    "for",
    "if",
    "let",
    "loop",
    "override",
    "requires",
    "return",
    "struct",
    "switch",
    "true",
    "var",
    "while",
    // WESL
    "import",
    "as",
    "super",
    "package",
    "self",
];

const TYPES: &[&str] = &[
    "bool",
    "i32",
    "u32",
    "f32",
    "f16",
    "vec2",
    "vec3",
    "vec4",
    "vec2f",
    "vec3f",
    "vec4f",
    "vec2i",
    "vec3i",
    "vec4i",
    "vec2u",
    "vec3u",
    "vec4u",
    "mat2x2f",
    "mat3x3f",
    "mat4x4f",
    "mat2x2",
    "mat3x3",
    "mat4x4",
    "array",
    "atomic",
    "ptr",
    "sampler",
    "sampler_comparison",
    "texture_1d",
    "texture_2d",
    "texture_2d_array",
    "texture_3d",
    "texture_cube",
    "texture_depth_2d",
    "texture_storage_2d",
];

const BUILTINS: &[(&str, &str)] = &[
    ("abs", "abs(e)"),
    ("acos", "acos(e)"),
    ("all", "all(e)"),
    ("any", "any(e)"),
    ("arrayLength", "arrayLength(&array)"),
    ("asin", "asin(e)"),
    ("atan", "atan(e)"),
    ("atan2", "atan2(y, x)"),
    ("bitcast", "bitcast<T>(e)"),
    ("ceil", "ceil(e)"),
    ("clamp", "clamp(e, low, high)"),
    ("cos", "cos(e)"),
    ("cross", "cross(a, b)"),
    ("degrees", "degrees(e)"),
    ("determinant", "determinant(m)"),
    ("distance", "distance(a, b)"),
    ("dot", "dot(a, b)"),
    ("dpdx", "dpdx(e)"),
    ("dpdy", "dpdy(e)"),
    ("exp", "exp(e)"),
    ("exp2", "exp2(e)"),
    ("floor", "floor(e)"),
    ("fma", "fma(a, b, c)"),
    ("fract", "fract(e)"),
    ("fwidth", "fwidth(e)"),
    ("inverseSqrt", "inverseSqrt(e)"),
    ("length", "length(e)"),
    ("log", "log(e)"),
    ("log2", "log2(e)"),
    ("max", "max(a, b)"),
    ("min", "min(a, b)"),
    ("mix", "mix(a, b, t)"),
    ("normalize", "normalize(e)"),
    ("pow", "pow(base, exponent)"),
    ("radians", "radians(e)"),
    ("reflect", "reflect(e1, e2)"),
    ("refract", "refract(e1, e2, eta)"),
    ("round", "round(e)"),
    ("saturate", "saturate(e)"),
    ("select", "select(f, t, cond)"),
    ("sign", "sign(e)"),
    ("sin", "sin(e)"),
    ("smoothstep", "smoothstep(low, high, x)"),
    ("sqrt", "sqrt(e)"),
    ("step", "step(edge, x)"),
    ("tan", "tan(e)"),
    ("textureDimensions", "textureDimensions(t)"),
    ("textureLoad", "textureLoad(t, coords, level)"),
    ("textureSample", "textureSample(t, s, coords)"),
    (
        "textureSampleLevel",
        "textureSampleLevel(t, s, coords, level)",
    ),
    ("textureStore", "textureStore(t, coords, value)"),
    ("transpose", "transpose(m)"),
    ("trunc", "trunc(e)"),
    ("workgroupBarrier", "workgroupBarrier()"),
    ("atomicAdd", "atomicAdd(&a, v)"),
    ("atomicLoad", "atomicLoad(&a)"),
    ("atomicStore", "atomicStore(&a, v)"),
];

const ATTRIBUTES: &[&str] = &[
    "vertex",
    "fragment",
    "compute",
    "workgroup_size",
    "group",
    "binding",
    "location",
    "builtin",
    "interpolate",
    "invariant",
    "align",
    "size",
    "id",
    "must_use",
    "diagnostic",
];

const BUILTIN_VALUES: &[&str] = &[
    "position",
    "vertex_index",
    "instance_index",
    "front_facing",
    "frag_depth",
    "sample_index",
    "global_invocation_id",
    "local_invocation_id",
    "local_invocation_index",
    "workgroup_id",
    "num_workgroups",
];

fn is_type_name(s: &str) -> bool {
    TYPES.contains(&s)
        || (s.starts_with("vec") && s.len() <= 5)
        || (s.starts_with("mat") && s.contains('x'))
}

fn is_builtin_fn(s: &str) -> bool {
    BUILTINS.iter().any(|(n, _)| *n == s)
}

// ---- highlighting ----------------------------------------------------------------------------

/// The class of a WESL keyword by role.
fn keyword_class(word: &str) -> Option<TokenClass> {
    Some(match word {
        "if" | "else" | "for" | "while" | "loop" | "switch" | "case" | "default" | "break"
        | "continue" | "continuing" | "return" | "discard" => TokenClass::KeywordControl,
        "fn" | "struct" | "alias" | "import" | "enable" | "requires" | "diagnostic" => {
            TokenClass::KeywordDecl
        }
        "var" | "let" | "const" | "override" | "const_assert" => TokenClass::KeywordStorage,
        "as" | "super" | "package" => TokenClass::Keyword,
        _ => return None,
    })
}

/// Every token of a WESL or WGSL text but whitespace, classified: keywords by role, the built-in
/// types and functions, attributes, numbers, comments, Prism's `import a::b::{c, d};` lines (the
/// path is a namespace, what it brings in a function or a type), operators and punctuation.
pub fn tokens(text: &str) -> Vec<ScriptToken> {
    use TokenClass as C;
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut in_import = false;
    let mut prev: &str = "";
    macro_rules! push {
        ($s:expr, $e:expr, $c:expr) => {{
            out.push(ScriptToken {
                start: $s,
                end: $e,
                class: $c,
            });
            prev = &text[$s..$e];
        }};
    }
    while i < b.len() {
        let c = b[i];
        match c {
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            b'/' if b.get(i + 1) == Some(&b'/') => {
                let e = text[i..].find('\n').map_or(b.len(), |n| i + n);
                let doc = text[i..e].starts_with("///") && !text[i..e].starts_with("////");
                push!(i, e, if doc { C::DocComment } else { C::Comment });
                i = e;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let mut depth = 1;
                let mut j = i + 2;
                while j < b.len() && depth > 0 {
                    if b[j] == b'/' && b.get(j + 1) == Some(&b'*') {
                        depth += 1;
                        j += 2;
                    } else if b[j] == b'*' && b.get(j + 1) == Some(&b'/') {
                        depth -= 1;
                        j += 2;
                    } else {
                        j += 1;
                    }
                }
                let e = j.min(b.len());
                push!(i, e, C::Comment);
                i = e;
            }
            b'@' => {
                let mut j = i + 1;
                while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                    j += 1;
                }
                push!(i, j, C::Decorator);
                i = j;
            }
            b'0'..=b'9' => {
                let j = crate::highlight::number_end(b, i);
                push!(i, j, C::Number);
                i = j;
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let mut j = i;
                while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                    j += 1;
                }
                let word = &text[i..j];
                let after = text[j..].trim_start_matches([' ', '\t', '\r', '\n']);
                let upper = word.chars().next().is_some_and(char::is_uppercase);
                let class = if word == "import" && !in_import && prev != "." {
                    in_import = true;
                    C::KeywordDecl
                } else if prev == "." {
                    if after.starts_with('(') {
                        C::Method
                    } else {
                        C::Property
                    }
                } else if matches!(word, "true" | "false") {
                    C::Constant
                } else if word == "self" {
                    C::Parameter
                } else if let Some(k) = keyword_class(word) {
                    k
                } else if in_import {
                    if after.starts_with("::") {
                        C::Namespace
                    } else if upper {
                        C::Type
                    } else {
                        C::Function
                    }
                } else if is_type_name(word) {
                    C::Builtin
                } else if is_builtin_fn(word) {
                    C::Builtin
                } else if BUILTIN_VALUES.contains(&word) && prev == "(" {
                    C::EnumMember
                } else if prev == "@" {
                    C::Decorator
                } else if prev == "::"
                    && !upper
                    && !after.starts_with("::")
                    && !after.starts_with('(')
                {
                    // a value of a module (`shard::params`)
                    C::Property
                } else if after.starts_with("::") {
                    if upper { C::Type } else { C::Namespace }
                } else if after.starts_with('(') {
                    if upper { C::Type } else { C::Function }
                } else if word.len() > 1
                    && word
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                {
                    C::Constant
                } else if upper {
                    C::Type
                } else if after.starts_with(':') && !after.starts_with("::") {
                    // a field or a parameter being declared
                    C::Property
                } else {
                    C::Ident
                };
                push!(i, j, class);
                i = j;
            }
            _ => {
                if c == b';' {
                    in_import = false;
                }
                let (n, class) = crate::highlight::op_or_punct(text, i);
                push!(i, i + n, class);
                i += n;
            }
        }
    }
    out
}

// ---- completion ------------------------------------------------------------------------------

fn strip_attrs(mut s: &str) -> &str {
    while s.starts_with('@') {
        let mut depth = 0;
        let mut end = s.len();
        for (i, c) in s.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                c if c.is_whitespace() && depth == 0 => {
                    end = i;
                    break;
                }
                _ => {}
            }
        }
        s = s[end..].trim_start();
    }
    s
}

/// What a file declares at the top level: `(kind, name, first line)`.
pub fn declarations(text: &str) -> Vec<(ItemKind, String, String)> {
    let mask = crate::editor::quiet_mask(text);
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut at = 0;
    for line in text.split('\n') {
        let top = depth == 0 && !mask.get(at).copied().unwrap_or(false);
        for (i, ch) in line.char_indices() {
            if mask.get(at + i).copied().unwrap_or(false) {
                continue;
            }
            match ch {
                '{' | '(' | '[' => depth += 1,
                '}' | ')' | ']' => depth -= 1,
                _ => {}
            }
        }
        at += line.len() + 1;
        if !top {
            continue;
        }
        let s = strip_attrs(line.trim_start());
        for (kw, kind) in [
            ("fn ", ItemKind::Function),
            ("struct ", ItemKind::Type),
            ("alias ", ItemKind::Type),
            ("const ", ItemKind::Value),
            ("override ", ItemKind::Value),
        ] {
            if let Some(rest) = s.strip_prefix(kw) {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if !name.is_empty() {
                    out.push((kind, name, s.trim_end().chars().take(80).collect()));
                }
                break;
            }
        }
    }
    out
}

/// The `import` statements of a text: the module path (`bevy_prism::math`) and the names imported.
pub fn imports(text: &str) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("import ") {
        let after = &rest[i + "import ".len()..];
        let Some(end) = after.find(';') else { break };
        let stmt = after[..end].trim();
        rest = &after[end..];
        if let Some((path, names)) = stmt.split_once("::{") {
            let names = names
                .trim_end_matches('}')
                .split(',')
                .map(|n| n.trim().split(" as ").next().unwrap_or("").to_string())
                .filter(|n| !n.is_empty())
                .collect();
            out.push((path.trim().to_string(), names));
        } else if let Some((path, name)) = stmt.rsplit_once("::") {
            out.push((path.trim().to_string(), vec![name.trim().to_string()]));
        }
    }
    out
}

/// The source of the module `path` (`bevy_prism::math`, `package::m::noise`), from the library or
/// the project's files under `asset_root`.
pub fn module_source(path: &str, asset_root: &Path) -> Option<String> {
    let parts: Vec<&str> = path.split("::").collect();
    if parts.first() == Some(&"bevy_prism") {
        let name = parts.get(1)?;
        return LIBRARY
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, s)| s.to_string());
    }
    let rel: PathBuf = parts.iter().skip_while(|p| **p == "package").collect();
    ["wesl", "wgsl"]
        .iter()
        .find_map(|ext| std::fs::read_to_string(asset_root.join(&rel).with_extension(ext)).ok())
}

/// The parameters of the `.mat.ron` materials under `asset_root` that name `shader_rel` as their
/// shader: `(name, material file)`. A text scan of `params: (name: value, ...)`.
pub fn material_params(asset_root: &Path, shader_rel: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut stack = vec![asset_root.to_path_buf()];
    let mut seen = 0;
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if !p
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                {
                    stack.push(p);
                }
                continue;
            }
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !name.ends_with(".mat.ron") {
                continue;
            }
            seen += 1;
            if seen > 400 {
                return out;
            }
            let Ok(text) = std::fs::read_to_string(&p) else {
                continue;
            };
            if !text.contains(shader_rel) {
                continue;
            }
            let Some(i) = text.find("params:") else {
                continue;
            };
            let mut depth = 0;
            let mut cur = String::new();
            for c in text[i + "params:".len()..].chars() {
                match c {
                    '(' => {
                        depth += 1;
                        cur.clear();
                    }
                    ')' => {
                        depth -= 1;
                        if depth <= 0 {
                            break;
                        }
                    }
                    ':' if depth == 1 => {
                        let n = cur.trim().to_string();
                        if !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_') {
                            out.push((n, name.clone()));
                        }
                        cur.clear();
                    }
                    ',' if depth == 1 => cur.clear(),
                    c if depth == 1 => cur.push(c),
                    _ => {}
                }
            }
        }
    }
    out
}

/// The completion items at byte `offset` of `text` (the shader `shader_rel`, its project's assets
/// under `asset_root`).
pub fn complete(
    text: &str,
    offset: usize,
    asset_root: &Path,
    shader_rel: &str,
) -> Vec<CompletionItem> {
    let offset = offset.min(text.len());
    let b = text.as_bytes();
    let mut from = offset;
    while from > 0 && (b[from - 1].is_ascii_alphanumeric() || b[from - 1] == b'_') {
        from -= 1;
    }
    let item = |label: &str,
                kind: ItemKind,
                detail: &str,
                doc: &str,
                ins: Option<(&str, Option<usize>)>| {
        let (t, caret) = ins.map_or((label.to_string(), None), |(t, c)| (t.to_string(), c));
        CompletionItem {
            label: label.to_string(),
            kind,
            detail: detail.to_string(),
            doc: doc.to_string(),
            replace: (from, offset),
            text: t,
            caret,
            extra: Vec::new(),
        }
    };
    let mut out = Vec::new();
    let before = &text[..from];
    if before.ends_with('@') {
        for a in ATTRIBUTES {
            out.push(item(a, ItemKind::Keyword, "attribute", "", None));
        }
        return out;
    }
    // the modules Prism generates for the materials of this shader (`import prism_generated::shard`)
    let generated: Vec<String> = imports(text)
        .into_iter()
        .filter(|(p, _)| p == "prism_generated")
        .flat_map(|(_, names)| names)
        .collect();
    // `shard::params.`: the material's parameters
    if let Some(path) = before.strip_suffix('.')
        && let Some(module) = path.strip_suffix("::params")
        && generated.iter().any(|g| {
            module
                .rsplit(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
                == Some(g)
        })
    {
        for (p, mat) in material_params(asset_root, shader_rel) {
            out.push(item(
                &p,
                ItemKind::Variable,
                &format!("material parameter ({mat})"),
                "",
                None,
            ));
        }
        return out;
    }
    // after `path::`: the names of that module
    if let Some(path) = before.strip_suffix("::") {
        let start = path
            .rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':'))
            .map_or(0, |i| i + 1);
        let path = &path[start..];
        if generated.iter().any(|g| g == path) {
            out.push(item(
                "params",
                ItemKind::Variable,
                "material parameters",
                "The parameters of the material, as the `.mat.ron` sets them.",
                None,
            ));
        } else if path == "bevy_prism" {
            for (n, _) in LIBRARY {
                out.push(item(n, ItemKind::Module, "bevy_prism", "", None));
            }
        } else if let Some(src) = module_source(path, asset_root) {
            for (kind, name, detail) in declarations(&src) {
                out.push(item(&name, kind, path, &detail, None));
            }
        }
        return out;
    }
    // an import line: module paths
    let ls = crate::editor::line_start(text, from);
    if text[ls..from].trim_start().starts_with("import") {
        for (n, _) in LIBRARY {
            out.push(item(
                &format!("bevy_prism::{n}"),
                ItemKind::Module,
                "Prism library",
                "",
                None,
            ));
        }
        out.push(item("package", ItemKind::Keyword, "this project", "", None));
        return out;
    }
    for k in KEYWORDS {
        out.push(item(k, ItemKind::Keyword, "keyword", "", None));
    }
    for t in TYPES {
        out.push(item(t, ItemKind::Type, "type", "", None));
    }
    for (n, sig) in BUILTINS {
        let snippet = format!("{n}()");
        out.push(item(
            n,
            ItemKind::Function,
            sig,
            "built-in function",
            Some((&snippet, Some(n.len() + 1))),
        ));
    }
    for (kind, name, detail) in declarations(text) {
        out.push(item(&name, kind, "this file", &detail, None));
    }
    for (path, names) in imports(text) {
        for n in names {
            let detail = module_source(&path, asset_root)
                .and_then(|s| declarations(&s).into_iter().find(|d| d.1 == n))
                .map_or_else(String::new, |d| d.2);
            out.push(item(&n, ItemKind::Function, &path, &detail, None));
        }
    }
    for v in BUILTIN_VALUES {
        out.push(item(v, ItemKind::Value, "built-in value", "", None));
    }
    for (p, mat) in material_params(asset_root, shader_rel) {
        out.push(item(
            &p,
            ItemKind::Variable,
            &format!("material parameter ({mat})"),
            "",
            None,
        ));
    }
    out.push(item(
        "fn",
        ItemKind::Snippet,
        "function",
        "",
        Some(("fn name() {\n    \n}", Some(3))),
    ));
    out.push(item(
        "struct",
        ItemKind::Snippet,
        "struct",
        "",
        Some(("struct Name {\n    \n}", Some(7))),
    ));
    out
}

// ---- diagnostics -----------------------------------------------------------------------------

fn diag(text: &str, sev: Sev, code: &str, msg: String, start: usize, end: usize) -> ScriptDiag {
    let start = start.min(text.len());
    let end = end.clamp(start, text.len());
    ScriptDiag {
        severity: sev,
        code: code.to_string(),
        message: msg,
        start,
        end,
        line: crate::editor::line_of(text, start) + 1,
        col: crate::editor::col_of(text, start) + 1,
    }
}

/// Where in `text` a message about the composed text `snippet` probably points: the first
/// occurrence of its first identifier.
fn locate(text: &str, snippet: &str) -> (usize, usize) {
    // a name in backticks (`saturate`) is what the message is about
    let quoted = snippet
        .split('`')
        .nth(1)
        .filter(|_| snippet.matches('`').count() >= 2);
    let snippet = quoted.unwrap_or(snippet);
    let word: String = snippet
        .chars()
        .skip_while(|c| !(c.is_alphabetic() || *c == '_'))
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if word.len() > 1
        && let Some(i) = text.find(&word)
    {
        return (i, i + word.len());
    }
    (0, 1)
}

/// The file's own text in place of what is on disk, the rest from the resolver below it.
struct Overlay {
    inner: Router,
    main: ModulePath,
    text: String,
}

impl Resolver for Overlay {
    fn resolve_source<'a>(&'a self, path: &ModulePath) -> Result<Cow<'a, str>, ResolveError> {
        if *path == self.main {
            Ok(Cow::Borrowed(&self.text))
        } else {
            self.inner.resolve_source(path)
        }
    }
    fn display_name(&self, path: &ModulePath) -> Option<String> {
        self.inner.display_name(path)
    }
}

/// Compiles `text` as the shader `file` (its path under `asset_root` is its module path) and
/// answers what is wrong, mapped to lines of `text`.
pub fn diagnose(file: &Path, text: &str, asset_root: &Path) -> Vec<ScriptDiag> {
    // 1. the syntax, with spans in this very text
    if let Err(e) = text.parse::<wgsl_parse::syntax::TranslationUnit>() {
        let r = e.span.range();
        let msg = e
            .to_string()
            .lines()
            .next()
            .unwrap_or("syntax error")
            .to_string();
        return vec![diag(
            text,
            Sev::Error,
            "wesl",
            msg,
            r.start,
            r.end.max(r.start + 1),
        )];
    }
    // 2. the imports, composed from the library and the project's files
    let mut vr = VirtualResolver::new();
    for (name, src) in LIBRARY {
        vr.add_module(
            ModulePath::new(PathOrigin::Absolute, vec![(*name).to_string()]),
            Cow::Borrowed(*src),
        );
    }
    let mut router = Router::new();
    router.mount_resolver(
        ModulePath::new(PathOrigin::Package("bevy_prism".into()), Vec::new()),
        vr,
    );
    router.mount_fallback_resolver(FileResolver::new(asset_root));
    let rel = file
        .strip_prefix(asset_root)
        .unwrap_or(file)
        .with_extension("");
    let comps: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let main = ModulePath::new(PathOrigin::Absolute, comps);
    let resolver = Overlay {
        inner: router,
        main: main.clone(),
        text: text.to_string(),
    };
    let compiler = Compiler::new_with_resolver(
        // everything is checked, not only what an entry point reaches
        CompileOptions {
            strip: false,
            ..Default::default()
        },
        resolver,
    );
    match compiler.compile_module(&main) {
        Err(e) => {
            let msg = e.to_string();
            let first = msg.lines().next().unwrap_or("compile error").to_string();
            // wesl treats the library as a package, Prism's resolver does not: a visibility
            // complaint about an import is not an error of the file
            if first.contains("visibility") {
                return Vec::new();
            }
            // an import of a module Prism generates at build time cannot be checked here
            let sev = if first.contains("bevy_prism") || first.contains("prism") {
                Sev::Warning
            } else {
                Sev::Error
            };
            let (s, en) = locate(text, &first);
            vec![diag(text, sev, "wesl", first, s, en)]
        }
        Ok(r) => match validate(&r.to_string()) {
            Ok(()) => Vec::new(),
            Err((msg, snip)) => {
                let (s, e) = locate(text, &snip);
                vec![diag(text, Sev::Error, "naga", msg, s, e)]
            }
        },
    }
}

fn validate(wgsl: &str) -> Result<(), (String, String)> {
    let module = naga::front::wgsl::parse_str(wgsl).map_err(|e| {
        let snip = e
            .labels()
            .next()
            .and_then(|(s, _)| s.to_range())
            .and_then(|r| wgsl.get(r))
            .unwrap_or_default()
            .to_string();
        (e.message().to_string(), snip)
    })?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map(|_| ())
    .map_err(|e| {
        let snip = e
            .spans()
            .next()
            .and_then(|(s, _)| s.to_range())
            .and_then(|r| wgsl.get(r))
            .unwrap_or_default()
            .to_string();
        (e.as_inner().to_string(), snip)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlighting_knows_keywords_types_builtins_attributes_and_imports() {
        let t = "import bevy_prism::math::{lerp};\n@fragment fn main(p: vec3f) -> f32 { return dot(p, p) + 1.0; } // done";
        let toks = tokens(t);
        let class = |w: &str| {
            let i = t.find(w).unwrap();
            toks.iter().find(|k| k.start == i).map(|k| k.class)
        };
        assert_eq!(class("import"), Some(TokenClass::KeywordDecl));
        assert_eq!(class("bevy_prism"), Some(TokenClass::Namespace));
        assert_eq!(class("lerp"), Some(TokenClass::Function));
        assert_eq!(class("@fragment"), Some(TokenClass::Decorator));
        assert_eq!(class("fn"), Some(TokenClass::KeywordDecl));
        assert_eq!(class("return"), Some(TokenClass::KeywordControl));
        assert_eq!(class("vec3f"), Some(TokenClass::Builtin));
        assert_eq!(class("dot"), Some(TokenClass::Builtin));
        assert_eq!(class("main"), Some(TokenClass::Function));
        assert_eq!(class("+"), Some(TokenClass::Operator));
        assert_eq!(class("1.0"), Some(TokenClass::Number));
        assert_eq!(class("// done"), Some(TokenClass::Comment));
    }

    #[test]
    fn highlighting_covers_a_whole_material_shader() {
        let src = include_str!("../tests/fixtures/shard.wesl");
        let toks = tokens(src);
        let mut covered = vec![false; src.len()];
        for t in &toks {
            for c in &mut covered[t.start..t.end] {
                *c = true;
            }
        }
        for (i, ch) in src.char_indices() {
            if !ch.is_whitespace() {
                assert!(covered[i], "byte {i} ({ch:?}) is in no token");
            }
        }
        let word = |w: &str| {
            let i = src.find(w).unwrap();
            toks.iter().find(|k| k.start == i).unwrap().class
        };
        assert_eq!(word("SurfaceInput"), TokenClass::Type);
        assert_eq!(word("spectrum"), TokenClass::Function);
        assert_eq!(word("params"), TokenClass::Property);
        assert_eq!(word("shard::"), TokenClass::Namespace);
    }

    #[test]
    fn a_file_declares_and_imports_names_that_complete() {
        let t = "import bevy_prism::math::{remap01};\nstruct Light { dir: vec3f }\nfn shade(l: Light) -> f32 { return 1.0; }\nconst PI2: f32 = 6.28;\n";
        let d = declarations(t);
        let names: Vec<&str> = d.iter().map(|x| x.1.as_str()).collect();
        assert_eq!(names, ["Light", "shade", "PI2"]);
        assert_eq!(
            imports(t),
            vec![("bevy_prism::math".to_string(), vec!["remap01".to_string()])]
        );
        let items = complete(t, t.len(), Path::new("/nonexistent"), "m/x.wesl");
        for want in ["shade", "Light", "remap01", "vec3f", "return", "smoothstep"] {
            assert!(items.iter().any(|i| i.label == want), "{want}");
        }
        let src = "import bevy_prism::math::";
        let items = complete(src, src.len(), Path::new("/nonexistent"), "m/x.wesl");
        assert!(!items.is_empty(), "the module's functions");
    }

    #[test]
    fn syntax_and_type_errors_are_mapped_to_lines() {
        let root = tempfile::tempdir().unwrap();
        let f = root.path().join("m/bad.wesl");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        let ok = "@fragment fn main() -> @location(0) vec4f { return vec4f(1.0); }\n";
        assert!(diagnose(&f, ok, root.path()).is_empty());
        let syntax = "fn main() {\n    let x = ;\n}\n";
        let d = diagnose(&f, syntax, root.path());
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0].line, 2, "{d:?}");
        let typed = "fn main() -> f32 {\n    let a: f32 = 1u;\n    return a;\n}\n";
        let d = diagnose(&f, typed, root.path());
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0].severity, Sev::Error);
        // a name the module does not have: a warning on the line that imports it
        let missing =
            "// m\nimport bevy_prism::math::{nope};\nfn f() -> f32 { return nope(1.0); }\n";
        let d = diagnose(&f, missing, root.path());
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0].line, 2, "{d:?}");
        // an import of the library compiles
        let lib = "import bevy_prism::math::{remap01};\nfn f(x: f32) -> f32 { return remap01(x, 0.0, 2.0); }\n";
        assert!(
            diagnose(&f, lib, root.path()).is_empty(),
            "{:?}",
            diagnose(&f, lib, root.path())
        );
    }
}
