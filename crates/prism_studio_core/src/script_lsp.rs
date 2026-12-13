//! The language features of `gobo-lsp` as plain data for the code editor (I4): completion,
//! signature help, references, rename, the outline and quick fixes.
//!
//! `gobo-lsp` answers in protocol JSON; this module turns the answers into small structs with **byte
//! offsets** in the text they describe, so the editor never parses JSON. Everything here runs on the
//! analysis worker (`script_service`); the main thread sends a query and applies the answer.

use std::path::{Path, PathBuf};

use gobo_lsp::json::Json;
use gobo_lsp::text::{LineIndex, Pos};
use gobo_lsp::workspace::{Document, Workspace, uri_to_path};
use gobo_lsp::{complete, diag, hints, nav};
use gobo_syntax::Span;

use crate::script::ScriptHost;

/// A replacement in a file: `start..end` (bytes) becomes `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    /// Start.
    pub start: usize,
    /// End.
    pub end: usize,
    /// The new text.
    pub text: String,
}

/// What kind of thing a completion item is (the protocol's numbers, grouped).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    /// A function or method.
    Function,
    /// A variable, parameter or field.
    Variable,
    /// A struct, class, behaviour or enum.
    Type,
    /// A module or a file.
    Module,
    /// A keyword.
    Keyword,
    /// A snippet.
    Snippet,
    /// An enum member or constant.
    Value,
    /// Anything else.
    Other,
}

impl ItemKind {
    /// From the protocol's `CompletionItemKind`.
    pub fn from_lsp(k: u32) -> ItemKind {
        match k {
            2..=4 => ItemKind::Function,
            5 | 6 | 10 => ItemKind::Variable,
            7 | 8 | 13 | 22 => ItemKind::Type,
            9 | 17 | 19 => ItemKind::Module,
            14 => ItemKind::Keyword,
            15 => ItemKind::Snippet,
            12 | 20 | 21 => ItemKind::Value,
            _ => ItemKind::Other,
        }
    }

    /// A one-letter badge for the popup.
    pub fn badge(self) -> &'static str {
        match self {
            ItemKind::Function => "f",
            ItemKind::Variable => "v",
            ItemKind::Type => "T",
            ItemKind::Module => "m",
            ItemKind::Keyword => "k",
            ItemKind::Snippet => "s",
            ItemKind::Value => "c",
            ItemKind::Other => "\u{b7}",
        }
    }
}

/// One entry of the completion popup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionItem {
    /// What the list shows and the typed text is matched against.
    pub label: String,
    /// Its kind.
    pub kind: ItemKind,
    /// A short line after the label (a type, a module).
    pub detail: String,
    /// The documentation (Markdown), for the preview.
    pub doc: String,
    /// The range the typed prefix covers (bytes): what the item replaces.
    pub replace: (usize, usize),
    /// The text that goes there, snippet markers already expanded.
    pub text: String,
    /// Where the caret goes inside `text` (bytes), when it is not the end.
    pub caret: Option<usize>,
    /// Other edits that come with it (a `use` line).
    pub extra: Vec<TextEdit>,
}

/// The signature of the call the caret is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    /// `fn name(a: T, b: U) -> R`.
    pub label: String,
    /// The char range of each parameter in `label`.
    pub params: Vec<(usize, usize)>,
    /// The parameter the caret is at.
    pub active: usize,
    /// The documentation.
    pub doc: String,
}

/// A place in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The file.
    pub file: PathBuf,
    /// 1-based line.
    pub line: usize,
    /// 1-based column in chars.
    pub col: usize,
    /// Byte offset of the start.
    pub start: usize,
    /// Byte offset of the end.
    pub end: usize,
    /// The line's text, trimmed.
    pub preview: String,
}

/// The edits of one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEdits {
    /// The file.
    pub file: PathBuf,
    /// The edits, in the file's current text.
    pub edits: Vec<TextEdit>,
}

/// An entry of the outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    /// The name.
    pub name: String,
    /// `behaviour`, `fn`, `export`...
    pub detail: String,
    /// 0 for a top-level item, 1 for a member.
    pub depth: usize,
    /// Byte offset of its name.
    pub offset: usize,
    /// 1-based line of its name.
    pub line: usize,
}

/// A quick fix or a refactor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    /// What the menu says.
    pub title: String,
    /// `quickfix`, `refactor`.
    pub kind: String,
    /// The edits it makes.
    pub files: Vec<FileEdits>,
}

fn pos_of(j: &Json) -> Option<Pos> {
    Some(Pos {
        line: j.get("line")?.as_u32()?,
        character: j.get("character")?.as_u32()?,
    })
}

fn range_of(doc: &Document, j: &Json) -> Option<(usize, usize)> {
    let s = doc.offset(pos_of(j.get("start")?)?) as usize;
    let e = doc.offset(pos_of(j.get("end")?)?) as usize;
    Some((s, e))
}

fn edits_of(doc: &Document, arr: &Json) -> Vec<TextEdit> {
    arr.as_array()
        .unwrap_or_default()
        .iter()
        .filter_map(|e| {
            let (start, end) = range_of(doc, e.get("range")?)?;
            Some(TextEdit {
                start,
                end,
                text: e.get("newText")?.as_str()?.to_string(),
            })
        })
        .collect()
}

/// The edits of a workspace edit (`changes`: uri to edits), with offsets in each file's text.
fn changes_of(ws: &Workspace, j: &Json) -> Vec<FileEdits> {
    let Some(Json::Obj(changes)) = j.get("changes") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (uri, arr) in changes {
        let (Some(file), Some(text)) = (uri_to_path(uri), nav::text_of(ws, uri)) else {
            continue;
        };
        let lines = LineIndex::new(&text, ws.enc);
        let edits = arr
            .as_array()
            .unwrap_or_default()
            .iter()
            .filter_map(|e| {
                let r = e.get("range")?;
                let at = |k: &str| Some(lines.offset(&text, pos_of(r.get(k)?)?) as usize);
                Some(TextEdit {
                    start: at("start")?,
                    end: at("end")?,
                    text: e.get("newText")?.as_str()?.to_string(),
                })
            })
            .collect();
        out.push(FileEdits { file, edits });
    }
    out
}

/// The Studio's own snippets for Gobo (the language service offers none for statements): a
/// block of code for what is being typed, indented like the line it goes on. Not offered after a
/// `.`, a `::` or an `@`, where a member or an attribute is wanted.
pub fn snippets(text: &str, offset: usize) -> Vec<CompletionItem> {
    let offset = offset.min(text.len());
    let b = text.as_bytes();
    let mut from = offset;
    while from > 0 && (b[from - 1].is_ascii_alphanumeric() || b[from - 1] == b'_') {
        from -= 1;
    }
    if from > 0 && matches!(b[from - 1], b'.' | b':' | b'@') {
        return Vec::new();
    }
    let line_start = text[..from].rfind('\n').map_or(0, |i| i + 1);
    let indent: String = text[line_start..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    // only where nothing but the indent comes before the word: the start of a statement
    if text[line_start..from].trim() != "" {
        return Vec::new();
    }
    const TABLE: &[(&str, &str, &str)] = &[
        ("fn function", "A function", "fn ${1:name}($2) {\n    $0\n}"),
        ("if block", "if ... { }", "if ${1:condition} {\n    $0\n}"),
        (
            "if else",
            "if ... { } else { }",
            "if ${1:condition} {\n    $2\n} else {\n    $0\n}",
        ),
        (
            "for loop",
            "for ... in ... { }",
            "for ${1:item} in ${2:items} {\n    $0\n}",
        ),
        (
            "while loop",
            "while ... { }",
            "while ${1:condition} {\n    $0\n}",
        ),
        (
            "match",
            "match ... { }",
            "match ${1:value} {\n    ${2:pattern} => $0\n}",
        ),
        ("struct", "A struct", "struct ${1:Name} {\n    $0\n}"),
        ("impl block", "impl ... { }", "impl ${1:Name} {\n    $0\n}"),
        (
            "behaviour",
            "A behaviour with its struct",
            "@behaviour\nstruct ${1:Name} {\n    $0\n}",
        ),
        (
            "on update",
            "A method run every frame",
            "@on(update)\nfn update(var self, dt: float) {\n    $0\n}",
        ),
    ];
    TABLE
        .iter()
        .map(|(label, detail, body)| {
            let (text, caret) = expand_snippet(&body.replace('\n', &format!("\n{indent}")));
            CompletionItem {
                label: (*label).to_string(),
                kind: ItemKind::Snippet,
                detail: (*detail).to_string(),
                doc: format!("```gobo\n{}\n```", text.trim_end()),
                replace: (from, offset),
                text,
                caret,
                extra: Vec::new(),
            }
        })
        .collect()
}

/// Turns a snippet (`${1:name}`, `$0`) into plain text and where the caret goes.
pub fn expand_snippet(s: &str) -> (String, Option<usize>) {
    let mut out = String::new();
    let mut first: Option<(u32, usize)> = None;
    let mut chars = s.chars().peekable();
    // `$0` is the final stop: it comes after every numbered one
    let note = |n: u32, at: usize, first: &mut Option<(u32, usize)>| {
        let key = if n == 0 { u32::MAX } else { n };
        if first.is_none_or(|(k, _)| key < k) {
            *first = Some((key, at));
        }
    };
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some(d) if d.is_ascii_digit() => {
                chars.next();
                note(d.to_digit(10).unwrap_or(0), out.len(), &mut first);
            }
            Some('{') => {
                chars.next();
                let mut num = String::new();
                while let Some(&d) = chars.peek() {
                    if d.is_ascii_digit() {
                        num.push(d);
                        chars.next();
                    } else {
                        break;
                    }
                }
                note(num.parse().unwrap_or(0), out.len(), &mut first);
                if chars.peek() == Some(&':') {
                    chars.next();
                }
                let mut depth = 1;
                for d in chars.by_ref() {
                    match d {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    out.push(d);
                }
            }
            _ => out.push('$'),
        }
    }
    (out, first.map(|f| f.1))
}

impl ScriptHost {
    /// The completion items at byte `offset` of `file`, in the order the language service ranks
    /// them; filtering by what is typed is the editor's job.
    pub fn complete(&self, file: &Path, offset: usize) -> Vec<CompletionItem> {
        self.with_doc(file, |ws, doc| {
            let j = complete::complete(ws, doc, offset as u32);
            let typed_from = {
                let b = doc.text.as_bytes();
                let mut s = offset.min(b.len());
                while s > 0 && (b[s - 1].is_ascii_alphanumeric() || b[s - 1] == b'_') {
                    s -= 1;
                }
                s
            };
            j.get("items")
                .and_then(Json::as_array)
                .unwrap_or_default()
                .iter()
                .filter_map(|it| {
                    let label = it.get("label")?.as_str()?.to_string();
                    let kind =
                        ItemKind::from_lsp(it.get("kind").and_then(Json::as_u32).unwrap_or(0));
                    let detail = it.get("detail").and_then(Json::as_str).unwrap_or_default();
                    let doc_text = it
                        .path("documentation.value")
                        .or_else(|| it.get("documentation"))
                        .and_then(Json::as_str)
                        .unwrap_or_default();
                    let (replace, raw) = match it.get("textEdit") {
                        Some(te) => (
                            range_of(doc, te.get("range")?)?,
                            te.get("newText")?.as_str()?.to_string(),
                        ),
                        None => (
                            (typed_from, offset),
                            it.get("insertText")
                                .and_then(Json::as_str)
                                .unwrap_or(&label)
                                .to_string(),
                        ),
                    };
                    let snippet = it.get("insertTextFormat").and_then(Json::as_u32) == Some(2);
                    let (text, caret) = if snippet {
                        expand_snippet(&raw)
                    } else {
                        (raw, None)
                    };
                    let extra = it
                        .get("additionalTextEdits")
                        .map(|a| edits_of(doc, a))
                        .unwrap_or_default();
                    Some(CompletionItem {
                        label,
                        kind: if snippet { ItemKind::Snippet } else { kind },
                        detail: detail.to_string(),
                        doc: doc_text.to_string(),
                        replace,
                        text,
                        caret,
                        extra,
                    })
                })
                .collect::<Vec<_>>()
                .into_iter()
                .chain(snippets(&doc.text, offset))
                .collect()
        })
        .unwrap_or_default()
    }

    /// The signature of the call the caret is in, and the parameter it is at.
    pub fn signature(&self, file: &Path, offset: usize) -> Option<Signature> {
        self.with_doc(file, |ws, doc| {
            let a = ws.analysis_for(doc)?;
            let j = hints::signature_help(ws, doc, &a, offset as u32);
            let sig = j.get("signatures")?.as_array()?.first()?;
            let params = sig
                .get("parameters")
                .and_then(Json::as_array)
                .unwrap_or_default()
                .iter()
                .filter_map(|p| {
                    let r = p.get("label")?.as_array()?;
                    Some((r.first()?.as_u32()? as usize, r.get(1)?.as_u32()? as usize))
                })
                .collect();
            Some(Signature {
                label: sig.get("label")?.as_str()?.to_string(),
                params,
                active: j.get("activeParameter").and_then(Json::as_u32).unwrap_or(0) as usize,
                doc: sig
                    .path("documentation.value")
                    .and_then(Json::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
        })?
    }

    /// Every use of the name at `offset`, in this file and the project's others.
    pub fn references(&self, file: &Path, offset: usize) -> Vec<Place> {
        self.with_doc(file, |ws, doc| {
            let Some(a) = ws.analysis_for(doc) else {
                return Vec::new();
            };
            let j = nav::references(ws, doc, &a, offset as u32, true);
            let mut out = Vec::new();
            for loc in j.as_array().unwrap_or_default() {
                let (Some(uri), Some(r)) =
                    (loc.get("uri").and_then(Json::as_str), loc.get("range"))
                else {
                    continue;
                };
                let (Some(f), Some(text)) = (uri_to_path(uri), nav::text_of(ws, uri)) else {
                    continue;
                };
                let lines = LineIndex::new(&text, ws.enc);
                let Some(start) = r
                    .get("start")
                    .and_then(pos_of)
                    .map(|p| lines.offset(&text, p) as usize)
                else {
                    continue;
                };
                let end = r
                    .get("end")
                    .and_then(pos_of)
                    .map_or(start, |p| lines.offset(&text, p) as usize);
                let line = crate::editor::line_of(&text, start);
                out.push(Place {
                    file: f,
                    line: line + 1,
                    col: crate::editor::col_of(&text, start) + 1,
                    start,
                    end,
                    preview: crate::editor::line_text(&text, line).trim().to_string(),
                });
            }
            out.sort_by(|a, b| (&a.file, a.start).cmp(&(&b.file, b.start)));
            out
        })
        .unwrap_or_default()
    }

    /// Whether the name at `offset` can be renamed: its range and its text, or why not.
    pub fn prepare_rename(
        &self,
        file: &Path,
        offset: usize,
    ) -> Result<(usize, usize, String), String> {
        self.with_doc(file, |ws, doc| {
            let a = ws.analysis_for(doc).ok_or("the file is not analysed yet")?;
            let j = nav::prepare_rename(doc, &a, offset as u32)?;
            let (s, e) = range_of(doc, j.get("range").ok_or("no range")?).ok_or("no range")?;
            let name = j
                .get("placeholder")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_string();
            Ok((s, e, name))
        })
        .unwrap_or_else(|| Err("the file is not open".into()))
    }

    /// The edits that rename the name at `offset` to `new_name` everywhere.
    pub fn rename(
        &self,
        file: &Path,
        offset: usize,
        new_name: &str,
    ) -> Result<Vec<FileEdits>, String> {
        self.with_doc(file, |ws, doc| {
            let a = ws.analysis_for(doc).ok_or("the file is not analysed yet")?;
            let j = nav::rename(ws, doc, &a, offset as u32, new_name)?;
            Ok(changes_of(ws, &j))
        })
        .unwrap_or_else(|| Err("the file is not open".into()))
    }

    /// The outline of `file`: its declarations and their members.
    pub fn symbols(&self, file: &Path) -> Vec<Symbol> {
        self.with_doc(file, |_, doc| {
            fn walk(doc: &Document, syms: &[nav::Sym], depth: usize, out: &mut Vec<Symbol>) {
                for s in syms {
                    let offset = if s.sel.start >= s.full.start && s.sel.end <= s.full.end {
                        s.sel.start
                    } else {
                        s.full.start
                    } as usize;
                    out.push(Symbol {
                        name: s.name.clone(),
                        detail: s.detail.clone(),
                        depth,
                        offset,
                        line: crate::editor::line_of(&doc.text, offset) + 1,
                    });
                    walk(doc, &s.children, depth + 1, out);
                }
            }
            let mut out = Vec::new();
            walk(doc, &nav::declared_symbols(&doc.parsed.module), 0, &mut out);
            out
        })
        .unwrap_or_default()
    }

    /// The quick fixes and refactors offered for the range `start..end` of `file`.
    pub fn code_actions(&self, file: &Path, start: usize, end: usize) -> Vec<Action> {
        self.with_doc(file, |ws, doc| {
            diag::code_actions(ws, doc, Span::new(start as u32, end as u32))
                .iter()
                .filter_map(|a| {
                    Some(Action {
                        title: a.get("title")?.as_str()?.to_string(),
                        kind: a
                            .get("kind")
                            .and_then(Json::as_str)
                            .unwrap_or("quickfix")
                            .to_string(),
                        files: changes_of(ws, a.get("edit")?),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "@component @module(\"bevy\") struct Transform {\n    translation: Vec3 = Vec3::new(0.0, 0.0, 0.0),\n}\n";
    const SHIP: &str = "use ecs::{@behaviour}\nuse bevy::Transform\n\n@behaviour(requires: [Transform])\nstruct Ship {\n    export speed: float = 9.0\n}\n\nimpl Ship {\n    /// Moves the ship.\n    fn go(self, dt: float) -> float {\n        let s = self.speed\n        s * dt\n    }\n}\n";

    fn host() -> (tempfile::TempDir, ScriptHost, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("gobo.toml"), "").unwrap();
        std::fs::write(dir.path().join("host.goboi"), HOST).unwrap();
        std::fs::write(dir.path().join("ship.gobo"), SHIP).unwrap();
        let mut h = ScriptHost::open(dir.path()).unwrap();
        let f = dir.path().join("ship.gobo");
        h.analyse(&f).unwrap();
        (dir, h, f)
    }

    #[test]
    fn completion_references_rename_and_symbols_come_back_as_data() {
        let (_d, h, f) = host();
        let at = SHIP.find("s * dt").unwrap() + 1;
        let items = h.complete(&f, at);
        assert!(items.iter().any(|i| i.label == "s"), "a local");
        assert!(items.iter().any(|i| i.label == "let"), "a keyword");
        let dot = SHIP.find("self.speed").unwrap() + "self.".len();
        let members = h.complete(&f, dot);
        assert!(members.iter().any(|i| i.label == "speed"), "{members:?}");
        let syms = h.symbols(&f);
        assert!(syms.iter().any(|s| s.name == "Ship" && s.depth == 0));
        let refs = h.references(&f, at - 1);
        assert_eq!(refs.len(), 2, "{refs:?}");
        let edits = h.rename(&f, at - 1, "speed2").unwrap();
        assert_eq!(edits[0].edits.len(), 2);
        assert!(h.prepare_rename(&f, at - 1).is_ok());
    }

    #[test]
    fn a_call_in_progress_has_a_signature() {
        let (_d, mut h, f) = host();
        let src = SHIP.replace("s * dt", "self.go(1.0, ");
        h.set_text(&f, &src);
        let at = src.find("self.go(1.0, ").unwrap() + "self.go(1.0, ".len();
        let sig = h.signature(&f, at).expect("a signature");
        assert!(sig.label.contains("go("), "{}", sig.label);
        assert_eq!((sig.active, sig.params.len()), (0, 1));
    }

    #[test]
    fn statement_snippets_are_indented_like_their_line_and_not_offered_after_a_dot() {
        let text = "impl A {\n    fn f() {\n        fo\n    }\n}\n";
        let at = text.find("fo").unwrap() + 2;
        let items = snippets(text, at);
        let f = items
            .iter()
            .find(|i| i.label == "for loop")
            .expect("for loop");
        assert_eq!(f.kind, ItemKind::Snippet);
        assert_eq!(f.replace, (at - 2, at));
        assert!(
            f.text.starts_with("for item in items {\n            "),
            "{:?}",
            f.text
        );
        assert!(f.text.ends_with("\n        }"), "{:?}", f.text);
        assert!(snippets("x.fo", 4).is_empty());
        assert!(snippets("a::fo", 5).is_empty());
        assert!(snippets("let a = fo", 10).is_empty());
    }

    #[test]
    fn snippets_expand_to_text_and_a_caret() {
        assert_eq!(
            expand_snippet("fn ${1:name}($2) {\n    $0\n}"),
            ("fn name() {\n    \n}".into(), Some(3))
        );
        assert_eq!(expand_snippet("print($0)"), ("print()".into(), Some(6)));
        assert_eq!(expand_snippet("plain"), ("plain".into(), None));
    }
}
