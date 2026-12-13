//! The code editor's text model (I4): pure functions on a text and its selections, no UI.
//!
//! The editor (`prism_studio::code`) keeps the text in the document and a list of [`Sel`]
//! (several carets: multi-cursor). Every key is one of the functions here: it takes the text and the
//! selections and answers an [`Outcome`] (the new text and the new selections), or `None` when there is
//! nothing to do. Offsets are **byte offsets** on char boundaries; columns count chars.
//!
//! What lives here: typing with auto-close and auto-indent, deletes, motions, indent and outdent,
//! toggle comment, move and duplicate lines, next occurrence, bracket matching, fold ranges, find and
//! replace (plain, regex, case, whole word), the fuzzy matcher the pickers use.

use std::collections::BTreeSet;
use std::ops::Range;

/// The indent unit: four spaces.
pub const INDENT: &str = "    ";

/// The language of a file, as far as the editor cares (comment syntax, pairs, folding).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    /// A Gobo script (`.gobo`, `.goboi`).
    Gobo,
    /// A WESL or WGSL shader.
    Wesl,
    /// RON (every `.ron` of a project).
    Ron,
    /// TOML (`Prism.toml`, `Cargo.toml`).
    Toml,
    /// JSON.
    Json,
    /// Markdown.
    Markdown,
    /// Anything else.
    Plain,
}

impl Lang {
    /// The language of a project-relative path.
    pub fn of(rel: &str) -> Lang {
        match rel.rsplit('.').next().unwrap_or_default() {
            "gobo" | "goboi" => Lang::Gobo,
            "wesl" | "wgsl" => Lang::Wesl,
            "ron" => Lang::Ron,
            "toml" => Lang::Toml,
            "json" => Lang::Json,
            "md" | "markdown" => Lang::Markdown,
            _ => Lang::Plain,
        }
    }

    /// The line comment marker (`//`), or `""`.
    pub fn line_comment(self) -> &'static str {
        match self {
            Lang::Gobo | Lang::Wesl | Lang::Ron => "//",
            Lang::Toml => "#",
            Lang::Json | Lang::Markdown | Lang::Plain => "",
        }
    }

    /// Whether the language has a language service (the worker's completion, definition, outline
    /// and diagnostics): Gobo and the shaders.
    pub fn is_code(self) -> bool {
        matches!(self, Lang::Gobo | Lang::Wesl)
    }

    /// Whether files of this language are coloured by the editor (`false`: plain text).
    pub fn is_highlighted(self) -> bool {
        self != Lang::Plain
    }
}

/// A selection: where it started (`anchor`) and where the caret is (`head`). A caret is a selection
/// with `anchor == head`. `goal` is the column Up and Down try to keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Sel {
    /// Where the selection started.
    pub anchor: usize,
    /// Where the caret is.
    pub head: usize,
    /// The column (chars) vertical motion aims at.
    pub goal: Option<usize>,
}

impl Sel {
    /// A caret at `at`.
    pub fn caret(at: usize) -> Sel {
        Sel {
            anchor: at,
            head: at,
            goal: None,
        }
    }

    /// A selection from `anchor` to `head`.
    pub fn range(anchor: usize, head: usize) -> Sel {
        Sel {
            anchor,
            head,
            goal: None,
        }
    }

    /// The start of the selected text.
    pub fn start(&self) -> usize {
        self.anchor.min(self.head)
    }

    /// The end of the selected text.
    pub fn end(&self) -> usize {
        self.anchor.max(self.head)
    }

    /// Whether nothing is selected.
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
}

/// What an edit made: the new text and the new selections (sorted, not overlapping).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The whole new text.
    pub text: String,
    /// The selections in it.
    pub sels: Vec<Sel>,
}

/// One replacement of a text: `start..end` becomes `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replace {
    /// Start (byte offset).
    pub start: usize,
    /// End (byte offset).
    pub end: usize,
    /// What goes there.
    pub text: String,
}

/// Applies replacements sorted by start and not overlapping.
pub fn apply(text: &str, edits: &[Replace]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for e in edits {
        out.push_str(&text[at..e.start]);
        out.push_str(&e.text);
        at = e.end;
    }
    out.push_str(&text[at..]);
    out
}

/// Where the offset `off` of the old text is in the text `edits` made. An insertion at `off` moves
/// it after the inserted text; an offset inside a replaced range goes to its start.
pub fn map_offset(edits: &[Replace], off: usize) -> usize {
    let mut delta: isize = 0;
    for e in edits {
        if e.end < off || (e.start == e.end && e.start <= off) {
            delta += e.text.len() as isize - (e.end - e.start) as isize;
        } else if e.start < off {
            // inside a replaced range
            return (e.start as isize + delta) as usize;
        } else {
            break;
        }
    }
    (off as isize + delta) as usize
}

// ---- lines -----------------------------------------------------------------------------------

/// The byte offset where each line starts.
pub fn line_starts(text: &str) -> Vec<usize> {
    let mut v = vec![0];
    v.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    v
}

/// The 0-based line of byte offset `off`.
pub fn line_of(text: &str, off: usize) -> usize {
    text[..off.min(text.len())].matches('\n').count()
}

/// The start of the line holding `off`.
pub fn line_start(text: &str, off: usize) -> usize {
    text[..off.min(text.len())].rfind('\n').map_or(0, |i| i + 1)
}

/// The end of the line holding `off` (before its `\n`).
pub fn line_end(text: &str, off: usize) -> usize {
    let off = off.min(text.len());
    text[off..].find('\n').map_or(text.len(), |i| off + i)
}

/// The column (chars) of `off` in its line.
pub fn col_of(text: &str, off: usize) -> usize {
    let off = off.min(text.len());
    text[line_start(text, off)..off].chars().count()
}

/// The byte offset of 0-based `line` and char column `col` (clamped to the line).
pub fn offset_at(text: &str, line: usize, col: usize) -> usize {
    let starts = line_starts(text);
    let Some(&s) = starts.get(line) else {
        return text.len();
    };
    let e = line_end(text, s);
    text[s..e].char_indices().nth(col).map_or(e, |(i, _)| s + i)
}

/// The text of 0-based `line` (without its newline).
pub fn line_text(text: &str, line: usize) -> &str {
    let starts = line_starts(text);
    match starts.get(line) {
        Some(&s) => &text[s..line_end(text, s)],
        None => "",
    }
}

/// How many lines the text has (a trailing newline starts one more).
pub fn line_count(text: &str) -> usize {
    text.matches('\n').count() + 1
}

fn indent_of(line: &str) -> &str {
    let n = line.len() - line.trim_start_matches([' ', '\t']).len();
    &line[..n]
}

// ---- characters and words --------------------------------------------------------------------

/// Whether `c` is part of a word (identifier).
pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn prev_char(text: &str, off: usize) -> Option<char> {
    text[..off].chars().next_back()
}

fn next_char(text: &str, off: usize) -> Option<char> {
    text[off..].chars().next()
}

/// The word touching `off` (the identifier under or just before the caret), if any.
pub fn word_range(text: &str, off: usize) -> Option<Range<usize>> {
    let off = off.min(text.len());
    let mut s = off;
    while let Some(c) = prev_char(text, s).filter(|c| is_word(*c)) {
        s -= c.len_utf8();
    }
    let mut e = off;
    while let Some(c) = next_char(text, e).filter(|c| is_word(*c)) {
        e += c.len_utf8();
    }
    (s < e).then_some(s..e)
}

// ---- selections ------------------------------------------------------------------------------

/// Sorts selections and merges the ones that overlap (or the carets that coincide).
pub fn normalize(mut sels: Vec<Sel>) -> Vec<Sel> {
    sels.sort_by_key(|s| (s.start(), s.end()));
    let mut out: Vec<Sel> = Vec::with_capacity(sels.len());
    for s in sels {
        match out.last_mut() {
            Some(l)
                if s.start() < l.end()
                    || (s.start() == l.end() && (s.is_empty() || l.is_empty())) =>
            {
                let (a, b) = (l.start().min(s.start()), l.end().max(s.end()));
                *l = if s.head >= s.anchor {
                    Sel::range(a, b)
                } else {
                    Sel::range(b, a)
                };
            }
            _ => out.push(s),
        }
    }
    out
}

/// The selected text, the selections' texts joined by newlines; with only carets, their lines (a
/// copy of a caret copies the line, as editors do). The second value says it was whole lines.
pub fn copy_text(text: &str, sels: &[Sel]) -> (String, bool) {
    if sels.iter().all(Sel::is_empty) {
        let mut seen = BTreeSet::new();
        let mut parts = Vec::new();
        for s in sels {
            let l = line_of(text, s.head);
            if seen.insert(l) {
                let a = line_start(text, s.head);
                let b = line_end(text, s.head);
                parts.push(&text[a..b]);
            }
        }
        return (format!("{}\n", parts.join("\n")), true);
    }
    let parts: Vec<&str> = sels
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| &text[s.start()..s.end()])
        .collect();
    (parts.join("\n"), false)
}

/// Cut: the text to copy, and the edit that removes it (whole lines for carets).
pub fn cut(text: &str, sels: &[Sel]) -> (String, Option<Outcome>) {
    let (clip, lines) = copy_text(text, sels);
    if lines {
        return (clip, delete_lines(text, sels));
    }
    (clip, delete_selection(text, sels))
}

// ---- building edits --------------------------------------------------------------------------

/// Edits made one selection at a time, ascending, with the new selections tracked.
struct Build<'a> {
    src: &'a str,
    edits: Vec<Replace>,
    sels: Vec<Sel>,
    delta: isize,
    moved: bool,
}

impl<'a> Build<'a> {
    fn new(src: &'a str) -> Build<'a> {
        Build {
            src,
            edits: Vec::new(),
            sels: Vec::new(),
            delta: 0,
            moved: false,
        }
    }

    /// Replaces `start..end` with `text`; the selection afterwards runs from `anchor` to `head`,
    /// both relative to the start of `text`.
    fn put(&mut self, start: usize, end: usize, text: &str, anchor: usize, head: usize) {
        let base = (start as isize + self.delta) as usize;
        self.sels.push(Sel::range(base + anchor, base + head));
        self.delta += text.len() as isize - (end - start) as isize;
        self.edits.push(Replace {
            start,
            end,
            text: text.to_string(),
        });
    }

    /// Same, with a caret at `caret` (relative).
    fn put_caret(&mut self, start: usize, end: usize, text: &str, caret: usize) {
        self.put(start, end, text, caret, caret);
    }

    /// A selection that moves without an edit.
    fn keep(&mut self, anchor: usize, head: usize) {
        self.moved = true;
        let d = self.delta;
        self.sels.push(Sel::range(
            (anchor as isize + d) as usize,
            (head as isize + d) as usize,
        ));
    }

    fn done(self) -> Option<Outcome> {
        if self.edits.is_empty() && !self.moved {
            return None;
        }
        Some(Outcome {
            text: apply(self.src, &self.edits),
            sels: normalize(self.sels),
        })
    }
}

fn closer_of(c: char) -> Option<char> {
    match c {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        _ => None,
    }
}

fn is_closer(c: char) -> bool {
    matches!(c, ')' | ']' | '}')
}

// ---- typing ----------------------------------------------------------------------------------

/// Typing `s` at every selection. One char is a keystroke (auto-close, skip over a closer, surround
/// a selection, dedent a `}`); longer text is a paste (one line per caret when the counts match).
pub fn type_text(text: &str, sels: &[Sel], s: &str, _lang: Lang) -> Option<Outcome> {
    if s.is_empty() {
        return None;
    }
    let mut chars = s.chars();
    let single = match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    };
    let lines: Vec<&str> = s.trim_end_matches('\n').split('\n').collect();
    let spread = sels.len() > 1 && lines.len() == sels.len();
    let mut b = Build::new(text);
    for (i, sel) in sels.iter().enumerate() {
        let (a, e) = (sel.start(), sel.end());
        let next = next_char(text, e);
        let prev = prev_char(text, a);
        if let Some(c) = single {
            // typed over a selection: surround
            if !sel.is_empty()
                && let Some(close) = closer_of(c)
            {
                let inner = &text[a..e];
                let out = format!("{c}{inner}{close}");
                let n = c.len_utf8();
                b.put(a, e, &out, n, n + inner.len());
                continue;
            }
            // a closer typed in front of the same closer: step over it
            if sel.is_empty() && next == Some(c) && (is_closer(c) || c == '"') {
                b.keep(a + c.len_utf8(), a + c.len_utf8());
                continue;
            }
            // an opener typed where a pair makes sense
            if let Some(close) = closer_of(c) {
                let ok_next =
                    next.is_none_or(|n| n.is_whitespace() || is_closer(n) || n == ',' || n == ';');
                let ok_prev =
                    c != '"' || !prev.is_some_and(|p| is_word(p) || p == '"' || p == '\\');
                if ok_next && ok_prev {
                    let out = format!("{c}{close}");
                    b.put_caret(a, e, &out, c.len_utf8());
                    continue;
                }
            }
            // a `}` alone on an indented line takes the line back one level
            if c == '}' && sel.is_empty() {
                let ls = line_start(text, a);
                let before = &text[ls..a];
                if !before.is_empty() && before.chars().all(|c| c == ' ') {
                    let cut = before.len().min(INDENT.len());
                    b.put_caret(a - cut, a, "}", 1);
                    continue;
                }
            }
            b.put_caret(a, e, s, s.len());
            continue;
        }
        let piece = if spread { lines[i] } else { s };
        b.put_caret(a, e, piece, piece.len());
    }
    b.done()
}

/// Enter at every selection: a new line with the indentation of the line, one level deeper after an
/// opener, and the closer on its own line when the caret was between a pair.
pub fn newline(text: &str, sels: &[Sel], _lang: Lang) -> Option<Outcome> {
    let mut b = Build::new(text);
    for sel in sels {
        let (a, e) = (sel.start(), sel.end());
        let ls = line_start(text, a);
        let lead = indent_of(&text[ls..a]);
        let before = text[ls..a].trim_end();
        let opens = before.ends_with(['{', '(', '[']);
        let between = opens
            && next_char(text, e).is_some_and(is_closer)
            && closer_of(before.chars().next_back().unwrap_or(' ')) == next_char(text, e);
        if between {
            let inner = format!("\n{lead}{INDENT}");
            let out = format!("{inner}\n{lead}");
            b.put_caret(a, e, &out, inner.len());
        } else {
            let extra = if opens { INDENT } else { "" };
            let out = format!("\n{lead}{extra}");
            b.put_caret(a, e, &out, out.len());
        }
    }
    b.done()
}

/// Backspace at every selection: the selection, an empty pair, back to the previous indent stop in
/// leading whitespace, or one char.
pub fn backspace(text: &str, sels: &[Sel]) -> Option<Outcome> {
    let mut b = Build::new(text);
    let mut any = false;
    for sel in sels {
        if !sel.is_empty() {
            b.put_caret(sel.start(), sel.end(), "", 0);
            any = true;
            continue;
        }
        let at = sel.head;
        let Some(p) = prev_char(text, at) else {
            b.keep(at, at);
            continue;
        };
        any = true;
        if let Some(n) = next_char(text, at)
            && closer_of(p) == Some(n)
        {
            b.put_caret(at - p.len_utf8(), at + n.len_utf8(), "", 0);
            continue;
        }
        let ls = line_start(text, at);
        let before = &text[ls..at];
        if !before.is_empty() && before.chars().all(|c| c == ' ') {
            let rem = before.len() % INDENT.len();
            let back = if rem == 0 { INDENT.len() } else { rem };
            b.put_caret(at - back, at, "", 0);
            continue;
        }
        b.put_caret(at - p.len_utf8(), at, "", 0);
    }
    if any { b.done() } else { None }
}

/// Delete at every selection: the selection or the next char.
pub fn delete_forward(text: &str, sels: &[Sel]) -> Option<Outcome> {
    let mut b = Build::new(text);
    for sel in sels {
        if !sel.is_empty() {
            b.put_caret(sel.start(), sel.end(), "", 0);
        } else if let Some(n) = next_char(text, sel.head) {
            b.put_caret(sel.head, sel.head + n.len_utf8(), "", 0);
        } else {
            b.keep(sel.head, sel.head);
        }
    }
    b.done()
}

/// Deletes the selection (what Cut does with a real selection).
fn delete_selection(text: &str, sels: &[Sel]) -> Option<Outcome> {
    let mut b = Build::new(text);
    for sel in sels {
        if sel.is_empty() {
            b.keep(sel.head, sel.head);
        } else {
            b.put_caret(sel.start(), sel.end(), "", 0);
        }
    }
    b.done()
}

/// Opt+Backspace: the selection, or the word before the caret.
pub fn delete_word_back(text: &str, sels: &[Sel]) -> Option<Outcome> {
    let mut b = Build::new(text);
    for sel in sels {
        let (s, e) = if sel.is_empty() {
            (word_left(text, sel.head), sel.head)
        } else {
            (sel.start(), sel.end())
        };
        if s == e {
            b.keep(sel.head, sel.head);
        } else {
            b.put_caret(s, e, "", 0);
        }
    }
    b.done()
}

/// Cmd+Backspace: the selection, or what is before the caret on its line.
pub fn delete_to_line_start(text: &str, sels: &[Sel]) -> Option<Outcome> {
    let mut b = Build::new(text);
    for sel in sels {
        let (s, e) = if sel.is_empty() {
            (line_start(text, sel.head), sel.head)
        } else {
            (sel.start(), sel.end())
        };
        if s == e {
            b.keep(sel.head, sel.head);
        } else {
            b.put_caret(s, e, "", 0);
        }
    }
    b.done()
}

/// The line ranges (start line, end line, inclusive) the selections touch, merged.
fn line_blocks(text: &str, sels: &[Sel]) -> Vec<(usize, usize)> {
    let mut v: Vec<(usize, usize)> = sels
        .iter()
        .map(|s| {
            let a = line_of(text, s.start());
            let mut b = line_of(text, s.end());
            // a selection that ends at the start of a line does not touch that line
            if b > a && !s.is_empty() && s.end() == line_start(text, s.end()) {
                b -= 1;
            }
            (a, b)
        })
        .collect();
    v.sort();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (a, b) in v {
        match out.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// Cmd+Shift+K: deletes the lines the selections touch.
pub fn delete_lines(text: &str, sels: &[Sel]) -> Option<Outcome> {
    let starts = line_starts(text);
    let mut edits = Vec::new();
    for (a, b) in line_blocks(text, sels) {
        let s = starts[a];
        let e = starts.get(b + 1).copied().unwrap_or(text.len());
        // the last line takes the newline before it instead
        let s = if e == text.len() && s > 0 { s - 1 } else { s };
        edits.push(Replace {
            start: s,
            end: e,
            text: String::new(),
        });
    }
    if edits.is_empty() {
        return None;
    }
    let new = apply(text, &edits);
    let sels = normalize(
        sels.iter()
            .map(|s| Sel::caret(map_offset(&edits, s.head).min(new.len())))
            .collect(),
    );
    Some(Outcome { text: new, sels })
}

// ---- motions ---------------------------------------------------------------------------------

/// A caret motion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    /// One char left.
    Left,
    /// One char right.
    Right,
    /// `n` lines up.
    Up(usize),
    /// `n` lines down.
    Down(usize),
    /// A word left.
    WordLeft,
    /// A word right.
    WordRight,
    /// The first non-blank of the line, then its start.
    LineStart,
    /// The end of the line.
    LineEnd,
    /// The start of the text.
    DocStart,
    /// The end of the text.
    DocEnd,
}

fn class(c: char) -> u8 {
    if is_word(c) {
        0
    } else if c.is_whitespace() {
        1
    } else {
        2
    }
}

/// The start of the word before `off` (blanks skipped, then a run of one class).
pub fn word_left(text: &str, off: usize) -> usize {
    let mut i = off;
    while let Some(c) = prev_char(text, i).filter(|c| c.is_whitespace() && *c != '\n') {
        i -= c.len_utf8();
    }
    if let Some(c) = prev_char(text, i) {
        if c == '\n' {
            return i - 1;
        }
        let k = class(c);
        while let Some(c) = prev_char(text, i).filter(|c| class(*c) == k && *c != '\n') {
            i -= c.len_utf8();
        }
    }
    i
}

/// The end of the word after `off`.
pub fn word_right(text: &str, off: usize) -> usize {
    let mut i = off;
    while let Some(c) = next_char(text, i).filter(|c| c.is_whitespace() && *c != '\n') {
        i += c.len_utf8();
    }
    if let Some(c) = next_char(text, i) {
        if c == '\n' {
            return i + 1;
        }
        let k = class(c);
        while let Some(c) = next_char(text, i).filter(|c| class(*c) == k && *c != '\n') {
            i += c.len_utf8();
        }
    }
    i
}

/// Moves every selection by `m`; with `extend` the anchor stays, otherwise it follows.
pub fn motion(text: &str, sels: &[Sel], m: Motion, extend: bool) -> Vec<Sel> {
    let moved: Vec<Sel> = sels
        .iter()
        .map(|s| {
            // Left and Right collapse a selection to its edge
            if !extend && !s.is_empty() {
                match m {
                    Motion::Left => return Sel::caret(s.start()),
                    Motion::Right => return Sel::caret(s.end()),
                    _ => {}
                }
            }
            let at = s.head;
            let (to, goal) = match m {
                Motion::Left => (at - prev_char(text, at).map_or(0, char::len_utf8), None),
                Motion::Right => (at + next_char(text, at).map_or(0, char::len_utf8), None),
                Motion::WordLeft => (word_left(text, at), None),
                Motion::WordRight => (word_right(text, at), None),
                Motion::LineStart => {
                    let ls = line_start(text, at);
                    let lead = indent_of(&text[ls..line_end(text, at)]).len();
                    (if at == ls + lead { ls } else { ls + lead }, None)
                }
                Motion::LineEnd => (line_end(text, at), None),
                Motion::DocStart => (0, None),
                Motion::DocEnd => (text.len(), None),
                Motion::Up(n) | Motion::Down(n) => {
                    let line = line_of(text, at);
                    let goal = s.goal.unwrap_or_else(|| col_of(text, at));
                    let last = line_count(text) - 1;
                    let target = if matches!(m, Motion::Up(_)) {
                        match line.checked_sub(n) {
                            Some(t) => t,
                            None => return stay_or_edge(s, 0, extend),
                        }
                    } else if line + n > last {
                        return stay_or_edge(s, text.len(), extend);
                    } else {
                        line + n
                    };
                    (offset_at(text, target, goal), Some(goal))
                }
            };
            Sel {
                anchor: if extend { s.anchor } else { to },
                head: to,
                goal,
            }
        })
        .collect();
    normalize(moved)
}

fn stay_or_edge(s: &Sel, to: usize, extend: bool) -> Sel {
    Sel {
        anchor: if extend { s.anchor } else { to },
        head: to,
        goal: s.goal,
    }
}

/// The word under the caret selected (double click).
pub fn select_word(text: &str, at: usize) -> Sel {
    match word_range(text, at) {
        Some(r) => Sel::range(r.start, r.end),
        None => Sel::caret(at),
    }
}

/// The whole line holding `at`, with its newline (triple click).
pub fn select_line(text: &str, at: usize) -> Sel {
    let s = line_start(text, at);
    let e = (line_end(text, at) + 1).min(text.len());
    Sel::range(s, e)
}

// ---- indentation and comments ----------------------------------------------------------------

/// Tab: indent the lines of a multi-line selection; with a caret or a one-line selection, spaces up
/// to the next indent stop.
pub fn tab(text: &str, sels: &[Sel]) -> Option<Outcome> {
    let multi = sels
        .iter()
        .any(|s| !s.is_empty() && line_of(text, s.start()) != line_of(text, s.end()));
    if multi {
        return indent(text, sels);
    }
    let mut b = Build::new(text);
    for s in sels {
        let col = col_of(text, s.start());
        let n = INDENT.len() - col % INDENT.len();
        let sp = " ".repeat(n);
        b.put_caret(s.start(), s.end(), &sp, n);
    }
    b.done()
}

/// Indents every line the selections touch.
pub fn indent(text: &str, sels: &[Sel]) -> Option<Outcome> {
    let starts = line_starts(text);
    let mut edits = Vec::new();
    for (a, b) in line_blocks(text, sels) {
        for &s in &starts[a..=b] {
            if line_end(text, s) > s {
                edits.push(Replace {
                    start: s,
                    end: s,
                    text: INDENT.to_string(),
                });
            }
        }
    }
    remap(text, sels, edits)
}

/// Takes one level of indent back from every line the selections touch.
pub fn outdent(text: &str, sels: &[Sel]) -> Option<Outcome> {
    let starts = line_starts(text);
    let mut edits = Vec::new();
    for (a, b) in line_blocks(text, sels) {
        #[allow(clippy::needless_range_loop)]
        for l in a..=b {
            let s = starts[l];
            let line = line_text(text, l);
            let n = if line.starts_with('\t') {
                1
            } else {
                line.chars()
                    .take(INDENT.len())
                    .take_while(|c| *c == ' ')
                    .count()
            };
            if n > 0 {
                edits.push(Replace {
                    start: s,
                    end: s + n,
                    text: String::new(),
                });
            }
        }
    }
    remap(text, sels, edits)
}

/// Cmd+/: comments the lines the selections touch, or uncomments them when all are commented.
pub fn toggle_comment(text: &str, sels: &[Sel], lang: Lang) -> Option<Outcome> {
    let mark = lang.line_comment();
    if mark.is_empty() {
        return None;
    }
    let starts = line_starts(text);
    let blocks = line_blocks(text, sels);
    let lines: Vec<usize> = blocks.iter().flat_map(|(a, b)| *a..=*b).collect();
    let live: Vec<usize> = lines
        .iter()
        .copied()
        .filter(|l| !line_text(text, *l).trim().is_empty())
        .collect();
    let target = if live.is_empty() { &lines } else { &live };
    let all = target
        .iter()
        .all(|l| line_text(text, *l).trim_start().starts_with(mark));
    let mut edits = Vec::new();
    if all {
        for l in target {
            let line = line_text(text, *l);
            let lead = indent_of(line).len();
            let after = &line[lead + mark.len()..];
            let n = mark.len() + usize::from(after.starts_with(' '));
            edits.push(Replace {
                start: starts[*l] + lead,
                end: starts[*l] + lead + n,
                text: String::new(),
            });
        }
    } else {
        let col = target
            .iter()
            .map(|l| indent_of(line_text(text, *l)).len())
            .min()
            .unwrap_or(0);
        for l in target {
            let at = starts[*l] + col.min(line_text(text, *l).len());
            edits.push(Replace {
                start: at,
                end: at,
                text: format!("{mark} "),
            });
        }
    }
    remap(text, sels, edits)
}

fn remap(text: &str, sels: &[Sel], mut edits: Vec<Replace>) -> Option<Outcome> {
    if edits.is_empty() {
        return None;
    }
    edits.sort_by_key(|e| (e.start, e.end));
    let new = apply(text, &edits);
    let sels = sels
        .iter()
        .map(|s| Sel {
            anchor: map_offset(&edits, s.anchor).min(new.len()),
            head: map_offset(&edits, s.head).min(new.len()),
            goal: None,
        })
        .collect();
    Some(Outcome {
        text: new,
        sels: normalize(sels),
    })
}

/// Opt+Up / Opt+Down: moves the lines the selections touch past the line above or below.
pub fn move_lines(text: &str, sels: &[Sel], up: bool) -> Option<Outcome> {
    let blocks = line_blocks(text, sels);
    if blocks.len() != 1 {
        return None;
    }
    let (a, b) = blocks[0];
    let starts = line_starts(text);
    let last = starts.len() - 1;
    if (up && a == 0) || (!up && b == last) {
        return None;
    }
    let block_s = starts[a];
    let block_e = line_end(text, starts[b]);
    let (new, shift): (String, isize) = if up {
        let prev_s = starts[a - 1];
        let prev = &text[prev_s..block_s - 1];
        let block = &text[block_s..block_e];
        (
            format!("{}{block}\n{prev}{}", &text[..prev_s], &text[block_e..]),
            -(prev.len() as isize + 1),
        )
    } else {
        let next_e = line_end(text, starts[b + 1]);
        let next = &text[block_e + 1..next_e];
        let block = &text[block_s..block_e];
        (
            format!("{}{next}\n{block}{}", &text[..block_s], &text[next_e..]),
            next.len() as isize + 1,
        )
    };
    let sels = sels
        .iter()
        .map(|s| Sel {
            anchor: (s.anchor as isize + shift) as usize,
            head: (s.head as isize + shift) as usize,
            goal: None,
        })
        .collect();
    Some(Outcome { text: new, sels })
}

/// Shift+Opt+Down: copies the lines the selections touch below themselves, the selections follow.
pub fn duplicate_lines(text: &str, sels: &[Sel]) -> Option<Outcome> {
    let blocks = line_blocks(text, sels);
    let starts = line_starts(text);
    let mut edits = Vec::new();
    let mut shifts: Vec<(usize, usize, isize)> = Vec::new(); // block start, end, shift of its sels
    let mut delta: isize = 0;
    for (a, b) in &blocks {
        let s = starts[*a];
        let e = line_end(text, starts[*b]);
        let copy = format!("\n{}", &text[s..e]);
        shifts.push((s, e, delta + (e - s) as isize + 1));
        delta += copy.len() as isize;
        edits.push(Replace {
            start: e,
            end: e,
            text: copy,
        });
    }
    let new = apply(text, &edits);
    let moved = |o: usize| {
        let sh = shifts
            .iter()
            .find(|(s, e, _)| o >= *s && o <= *e)
            .map_or(0, |x| x.2);
        (o as isize + sh) as usize
    };
    let sels = sels
        .iter()
        .map(|s| Sel::range(moved(s.anchor), moved(s.head)))
        .collect();
    Some(Outcome {
        text: new,
        sels: normalize(sels),
    })
}

// ---- occurrences -----------------------------------------------------------------------------

/// Cmd+D: with only carets, selects the word under the primary one; with a selection, adds the next
/// occurrence of its text (wrapping round). `None` when there is nothing to add.
pub fn add_next_occurrence(text: &str, sels: &[Sel]) -> Option<Vec<Sel>> {
    let last = *sels.last()?;
    if last.is_empty() {
        let w = word_range(text, last.head)?;
        let mut v = sels.to_vec();
        *v.last_mut()? = Sel::range(w.start, w.end);
        return Some(v);
    }
    let needle = &text[last.start()..last.end()];
    let from = last.end();
    let found = text[from..]
        .find(needle)
        .map(|i| from + i)
        .or_else(|| text[..last.start()].find(needle));
    let at = found?;
    if sels
        .iter()
        .any(|s| s.start() == at && s.end() == at + needle.len())
    {
        return None;
    }
    let mut v = sels.to_vec();
    v.push(Sel::range(at, at + needle.len()));
    Some(v)
}

/// Cmd+Shift+L: every occurrence of the primary selection's text (or word).
pub fn select_all_occurrences(text: &str, sels: &[Sel]) -> Option<Vec<Sel>> {
    let last = *sels.last()?;
    let r = if last.is_empty() {
        word_range(text, last.head)?
    } else {
        last.start()..last.end()
    };
    let needle = &text[r];
    let v: Vec<Sel> = text
        .match_indices(needle)
        .map(|(i, m)| Sel::range(i, i + m.len()))
        .collect();
    (!v.is_empty()).then_some(v)
}

// ---- brackets, strings and comments ----------------------------------------------------------

/// For every byte: whether it is inside a comment or a string (delimiters included).
pub fn quiet_mask(text: &str) -> Vec<bool> {
    let b = text.as_bytes();
    let mut m = vec![false; b.len()];
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                let e = text[i..].find('\n').map_or(b.len(), |n| i + n);
                m[i..e].fill(true);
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
                m[i..e].fill(true);
                i = e;
            }
            b'"' => {
                let mut j = i + 1;
                while j < b.len() && b[j] != b'"' && b[j] != b'\n' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                let e = (j + 1).min(b.len());
                m[i..e].fill(true);
                i = e;
            }
            _ => i += 1,
        }
    }
    m
}

/// The bracket next to `off` (after it, else before it) and its partner, as byte offsets.
pub fn match_bracket(text: &str, mask: &[bool], off: usize) -> Option<(usize, usize)> {
    let b = text.as_bytes();
    let pairs = [(b'(', b')'), (b'[', b']'), (b'{', b'}')];
    let quiet = |i: usize| mask.get(i).copied().unwrap_or(false);
    let at = |i: usize| -> Option<usize> {
        if i >= b.len() || quiet(i) {
            return None;
        }
        let c = b[i];
        if let Some(&(o, cl)) = pairs.iter().find(|(o, _)| *o == c) {
            let mut depth = 0;
            #[allow(clippy::needless_range_loop)]
            for j in i..b.len() {
                if quiet(j) {
                    continue;
                }
                if b[j] == o {
                    depth += 1;
                } else if b[j] == cl {
                    depth -= 1;
                    if depth == 0 {
                        return Some(j);
                    }
                }
            }
            return None;
        }
        if let Some(&(o, cl)) = pairs.iter().find(|(_, cl)| *cl == c) {
            let mut depth = 0;
            for j in (0..=i).rev() {
                if quiet(j) {
                    continue;
                }
                if b[j] == cl {
                    depth += 1;
                } else if b[j] == o {
                    depth -= 1;
                    if depth == 0 {
                        return Some(j);
                    }
                }
            }
        }
        None
    };
    if let Some(j) = at(off) {
        return Some((off, j));
    }
    off.checked_sub(1).and_then(|i| at(i).map(|j| (i, j)))
}

/// A foldable range: the lines after `start` up to (not including) `end` hide when it folds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fold {
    /// The 0-based line that stays and shows the fold marker.
    pub start: usize,
    /// The 0-based line of the closing bracket, which stays too.
    pub end: usize,
}

/// The ranges that can fold: every multi-line bracket pair that hides at least one line.
pub fn fold_ranges(text: &str, mask: &[bool]) -> Vec<Fold> {
    let b = text.as_bytes();
    let mut stack: Vec<(u8, usize)> = Vec::new();
    let mut line = 0;
    let mut out: Vec<Fold> = Vec::new();
    for (i, &c) in b.iter().enumerate() {
        if c == b'\n' {
            line += 1;
            continue;
        }
        if mask.get(i).copied().unwrap_or(false) {
            continue;
        }
        match c {
            b'(' | b'[' | b'{' => stack.push((c, line)),
            b')' | b']' | b'}' => {
                let open = match c {
                    b')' => b'(',
                    b']' => b'[',
                    _ => b'{',
                };
                if let Some(p) = stack.iter().rposition(|(o, _)| *o == open) {
                    let (_, start) = stack.remove(p);
                    stack.truncate(p);
                    if line >= start + 2 {
                        out.push(Fold { start, end: line });
                    }
                }
            }
            _ => {}
        }
    }
    // one fold per start line: the one that reaches furthest
    out.sort_by_key(|f| (f.start, std::cmp::Reverse(f.end)));
    out.dedup_by_key(|f| f.start);
    out
}

/// The document lines each row of the editor shows, with the folded ranges (by start line) hidden.
pub fn visible_lines(lines: usize, folds: &[Fold], folded: &BTreeSet<usize>) -> Vec<usize> {
    let mut out = Vec::with_capacity(lines);
    let mut l = 0;
    while l < lines {
        out.push(l);
        match folds.iter().find(|f| f.start == l && folded.contains(&l)) {
            Some(f) => l = f.end,
            None => l += 1,
        }
    }
    out
}

// ---- fuzzy matching --------------------------------------------------------------------------

/// How well `query` matches `cand` (a subsequence, case-insensitive) and which chars matched;
/// `None` when it is not a subsequence. Consecutive chars, word starts and the first char score.
pub fn fuzzy(query: &str, cand: &str) -> Option<(i32, Vec<usize>)> {
    let qo: Vec<char> = query.chars().collect();
    let q: Vec<char> = qo
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let c: Vec<char> = cand.chars().collect();
    let lc: Vec<char> = c
        .iter()
        .map(|ch| ch.to_lowercase().next().unwrap_or(*ch))
        .collect();
    if q.is_empty() {
        return Some((0, Vec::new()));
    }
    if q.len() > c.len() {
        return None;
    }
    const NO: i32 = i32::MIN / 2;
    let (n, m) = (q.len(), c.len());
    // best[i][j]: the best score matching q[..=i] with q[i] at cand j
    let mut best = vec![vec![NO; m]; n];
    let mut from = vec![vec![usize::MAX; m]; n];
    let boundary = |j: usize| {
        j == 0
            || !is_word(c[j - 1])
            || c[j - 1] == '_'
            || (c[j].is_uppercase() && c[j - 1].is_lowercase())
    };
    for i in 0..n {
        for j in i..m {
            if lc[j] != q[i] {
                continue;
            }
            let here = 1
                + if boundary(j) { 8 } else { 0 }
                + if j == 0 { 6 } else { 0 }
                + i32::from(c[j] == qo[i]);
            if i == 0 {
                best[0][j] = here - j.min(20) as i32 / 2;
                continue;
            }
            let mut top = NO;
            let mut who = usize::MAX;
            #[allow(clippy::needless_range_loop)]
            for p in (i - 1)..j {
                if best[i - 1][p] == NO {
                    continue;
                }
                let gap = (j - p - 1) as i32;
                let s = best[i - 1][p] + if gap == 0 { 10 } else { -gap.min(6) };
                if s > top {
                    top = s;
                    who = p;
                }
            }
            if top != NO {
                best[i][j] = top + here;
                from[i][j] = who;
            }
        }
    }
    let (mut j, score) = (0..m)
        .filter(|j| best[n - 1][*j] != NO)
        .map(|j| (j, best[n - 1][j]))
        .max_by_key(|(_, s)| *s)?;
    let mut pos = vec![0; n];
    for i in (0..n).rev() {
        pos[i] = j;
        if i > 0 {
            j = from[i][j];
        }
    }
    Some((score - (m as i32) / 4, pos))
}

// ---- find and replace ------------------------------------------------------------------------

/// What Find looks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindOpts {
    /// The text, or the pattern with `regex`.
    pub query: String,
    /// `query` is a regular expression.
    pub regex: bool,
    /// Match the case.
    pub case: bool,
    /// Only whole words.
    pub word: bool,
}

/// The most matches one search keeps.
pub const MAX_MATCHES: usize = 10_000;

fn build_regex(o: &FindOpts) -> Result<regex::Regex, String> {
    let body = if o.regex {
        o.query.clone()
    } else {
        regex::escape(&o.query)
    };
    let body = if o.word {
        format!(r"\b(?:{body})\b")
    } else {
        body
    };
    regex::RegexBuilder::new(&body)
        .case_insensitive(!o.case)
        .multi_line(true)
        .size_limit(1 << 20)
        .build()
        .map_err(|e| {
            let m = e.to_string();
            m.lines().last().unwrap_or("bad pattern").trim().to_string()
        })
}

/// Every match of `o` in `text`, in order. An empty query matches nothing; a bad pattern is an
/// error with a short message.
pub fn find_all(text: &str, o: &FindOpts) -> Result<Vec<Range<usize>>, String> {
    if o.query.is_empty() {
        return Ok(Vec::new());
    }
    let re = build_regex(o)?;
    Ok(re
        .find_iter(text)
        .filter(|m| !m.is_empty())
        .take(MAX_MATCHES)
        .map(|m| m.range())
        .collect())
}

/// What `repl` makes of the match at `at` (a regex expands `$1`).
pub fn replacement(
    text: &str,
    o: &FindOpts,
    at: Range<usize>,
    repl: &str,
) -> Result<String, String> {
    if !o.regex {
        return Ok(repl.to_string());
    }
    let re = build_regex(o)?;
    let Some(c) = re
        .captures_at(text, at.start)
        .filter(|c| c.get(0).is_some_and(|m| m.range() == at))
    else {
        return Ok(repl.to_string());
    };
    let mut out = String::new();
    c.expand(repl, &mut out);
    Ok(out)
}

/// Replaces every match; the new text and how many were replaced.
pub fn replace_all(text: &str, o: &FindOpts, repl: &str) -> Result<(String, usize), String> {
    if o.query.is_empty() {
        return Ok((text.to_string(), 0));
    }
    let re = build_regex(o)?;
    let mut n = 0;
    let out = re.replace_all(text, |c: &regex::Captures| {
        n += 1;
        if o.regex {
            let mut s = String::new();
            c.expand(repl, &mut s);
            s
        } else {
            repl.to_string()
        }
    });
    Ok((out.into_owned(), n))
}

/// A place a project-wide search found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// The file, project-relative.
    pub rel: String,
    /// 1-based line.
    pub line: usize,
    /// 1-based column (chars).
    pub col: usize,
    /// The line, trimmed.
    pub preview: String,
}

/// Searches `files` (`(rel, text)`) for `o`, at most `limit` hits.
pub fn search_texts<'a>(
    files: impl IntoIterator<Item = (&'a str, &'a str)>,
    o: &FindOpts,
    limit: usize,
) -> Result<Vec<Hit>, String> {
    let mut hits = Vec::new();
    if o.query.is_empty() {
        return Ok(hits);
    }
    let re = build_regex(o)?;
    'files: for (rel, text) in files {
        for m in re.find_iter(text).filter(|m| !m.is_empty()) {
            let l = line_of(text, m.start());
            let ls = line_start(text, m.start());
            hits.push(Hit {
                rel: rel.to_string(),
                line: l + 1,
                col: text[ls..m.start()].chars().count() + 1,
                preview: line_text(text, l).trim().chars().take(160).collect(),
            });
            if hits.len() >= limit {
                break 'files;
            }
        }
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> (String, Vec<Sel>) {
        // `|` marks the caret
        let i = s.find('|').expect("a caret");
        (s.replacen('|', "", 1), vec![Sel::caret(i)])
    }

    fn show(o: &Outcome) -> String {
        let mut s = o.text.clone();
        for sel in o.sels.iter().rev() {
            s.insert(sel.head, '|');
        }
        s
    }

    #[test]
    fn typing_closes_a_pair_steps_over_it_and_surrounds() {
        let (t, s) = at("fn f|");
        let o = type_text(&t, &s, "(", Lang::Gobo).unwrap();
        assert_eq!(show(&o), "fn f(|)");
        let o = type_text(&o.text, &o.sels, ")", Lang::Gobo).unwrap();
        assert_eq!(show(&o), "fn f()|");
        // a pair is not opened in front of a word
        let (t, s) = at("|abc");
        assert_eq!(show(&type_text(&t, &s, "(", Lang::Gobo).unwrap()), "(|abc");
        // a quote after a word is a plain quote
        let (t, s) = at("it|");
        assert_eq!(show(&type_text(&t, &s, "\"", Lang::Gobo).unwrap()), "it\"|");
        // a selection is surrounded
        let o = type_text("abc", &[Sel::range(0, 3)], "(", Lang::Gobo).unwrap();
        assert_eq!(o.text, "(abc)");
        assert_eq!(o.sels, vec![Sel::range(1, 4)]);
        // a `}` alone on an indented line takes the indent back
        let (t, s) = at("{\n    |");
        assert_eq!(show(&type_text(&t, &s, "}", Lang::Gobo).unwrap()), "{\n}|");
    }

    #[test]
    fn enter_keeps_the_indent_and_opens_between_a_pair() {
        let (t, s) = at("    let a = 1|");
        assert_eq!(
            show(&newline(&t, &s, Lang::Gobo).unwrap()),
            "    let a = 1\n    |"
        );
        let (t, s) = at("fn f() {|");
        assert_eq!(
            show(&newline(&t, &s, Lang::Gobo).unwrap()),
            "fn f() {\n    |"
        );
        let (t, s) = at("fn f() {|}");
        assert_eq!(
            show(&newline(&t, &s, Lang::Gobo).unwrap()),
            "fn f() {\n    |\n}"
        );
    }

    #[test]
    fn backspace_removes_an_empty_pair_and_an_indent_stop() {
        let (t, s) = at("f(|)");
        assert_eq!(show(&backspace(&t, &s).unwrap()), "f|");
        let (t, s) = at("        |x");
        assert_eq!(show(&backspace(&t, &s).unwrap()), "    |x");
        let (t, s) = at("      |x");
        assert_eq!(show(&backspace(&t, &s).unwrap()), "    |x");
        let (t, s) = at("ab|c");
        assert_eq!(show(&backspace(&t, &s).unwrap()), "a|c");
    }

    #[test]
    fn several_carets_type_and_delete_together() {
        let sels = vec![Sel::caret(1), Sel::caret(3), Sel::caret(5)];
        let o = type_text("a b c d", &sels, "x", Lang::Gobo).unwrap();
        assert_eq!(o.text, "ax bx cx d");
        assert_eq!(o.sels, vec![Sel::caret(2), Sel::caret(5), Sel::caret(8)]);
        // three lines pasted on three carets: one each
        let sels = vec![Sel::caret(0), Sel::caret(2), Sel::caret(4)];
        let o = type_text("a\nb\nc\n", &sels, "1\n2\n3", Lang::Gobo).unwrap();
        assert_eq!(o.text, "1a\n2b\n3c\n");
        let o = backspace(&o.text, &o.sels).unwrap();
        assert_eq!(o.text, "a\nb\nc\n");
    }

    #[test]
    fn motions_word_line_and_vertical_with_a_goal_column() {
        let t = "hello world\nab\nlonger line here";
        let s = vec![Sel::caret(0)];
        assert_eq!(motion(t, &s, Motion::WordRight, false)[0].head, 5);
        assert_eq!(motion(t, &s, Motion::LineEnd, false)[0].head, 11);
        let s = vec![Sel::caret(9)];
        let d = motion(t, &s, Motion::Down(1), false);
        assert_eq!(d[0].head, 14); // clamped to the end of "ab"
        let d = motion(t, &d, Motion::Down(1), false);
        assert_eq!(col_of(t, d[0].head), 9); // the goal column comes back
        // shift extends
        let e = motion(t, &[Sel::caret(2)], Motion::Right, true);
        assert_eq!(e[0], Sel::range(2, 3));
        assert_eq!(word_left("foo bar", 7), 4);
    }

    #[test]
    fn toggle_comment_comments_and_uncomments_blocks() {
        let t = "a\n    b\n\nc";
        let sels = vec![Sel::range(0, t.len())];
        let o = toggle_comment(t, &sels, Lang::Gobo).unwrap();
        assert_eq!(o.text, "// a\n//     b\n\n// c");
        let o2 = toggle_comment(&o.text, &o.sels, Lang::Gobo).unwrap();
        assert_eq!(o2.text, t);
        assert!(toggle_comment(t, &sels, Lang::Plain).is_none());
    }

    #[test]
    fn indent_outdent_and_tab() {
        let t = "a\nb";
        let o = indent(t, &[Sel::range(0, 3)]).unwrap();
        assert_eq!(o.text, "    a\n    b");
        assert_eq!(outdent(&o.text, &o.sels).unwrap().text, t);
        let o = tab("ab", &[Sel::caret(2)]).unwrap();
        assert_eq!(o.text, "ab  ");
    }

    #[test]
    fn lines_move_and_duplicate() {
        let t = "one\ntwo\nthree";
        let o = move_lines(t, &[Sel::caret(5)], true).unwrap();
        assert_eq!(o.text, "two\none\nthree");
        assert_eq!(o.sels[0].head, 1);
        let o = move_lines(t, &[Sel::caret(5)], false).unwrap();
        assert_eq!(o.text, "one\nthree\ntwo");
        assert!(move_lines(t, &[Sel::caret(0)], true).is_none());
        let o = duplicate_lines(t, &[Sel::caret(5)]).unwrap();
        assert_eq!(o.text, "one\ntwo\ntwo\nthree");
        assert_eq!(o.sels[0].head, 9);
        let o = delete_lines(t, &[Sel::caret(5)]).unwrap();
        assert_eq!(o.text, "one\nthree");
        let o = delete_lines(t, &[Sel::caret(10)]).unwrap();
        assert_eq!(o.text, "one\ntwo");
    }

    #[test]
    fn next_occurrence_adds_and_wraps() {
        let t = "foo bar foo baz foo";
        let v = add_next_occurrence(t, &[Sel::caret(1)]).unwrap();
        assert_eq!(v, vec![Sel::range(0, 3)]);
        let v = add_next_occurrence(t, &v).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[1], Sel::range(8, 11));
        let v = add_next_occurrence(t, &v).unwrap();
        assert!(
            add_next_occurrence(t, &v).is_none(),
            "all three are selected"
        );
        assert_eq!(
            select_all_occurrences(t, &[Sel::caret(1)]).unwrap().len(),
            3
        );
    }

    #[test]
    fn brackets_match_outside_strings_and_comments() {
        let t = "f(a, \")\") // )\n{ [x] }";
        let m = quiet_mask(t);
        assert_eq!(match_bracket(t, &m, 1), Some((1, 8)));
        assert_eq!(match_bracket(t, &m, 9), Some((8, 1)), "after the closer");
        let o = t.find('{').unwrap();
        assert_eq!(match_bracket(t, &m, o), Some((o, t.len() - 1)));
        assert_eq!(
            match_bracket(t, &m, 6),
            None,
            "the bracket inside the string"
        );
    }

    #[test]
    fn folds_hide_the_lines_between_a_pair() {
        let t = "fn a() {\n    x\n    y\n}\nfn b() {\n}\nfn c() { 1 }";
        let m = quiet_mask(t);
        let f = fold_ranges(t, &m);
        assert_eq!(f, vec![Fold { start: 0, end: 3 }]);
        let folded = BTreeSet::from([0]);
        assert_eq!(visible_lines(7, &f, &folded), vec![0, 3, 4, 5, 6]);
        assert_eq!(visible_lines(7, &f, &BTreeSet::new()).len(), 7);
    }

    #[test]
    fn fuzzy_prefers_word_starts_and_runs() {
        let (a, pos) = fuzzy("sp", "ship_speed").unwrap();
        let (b, _) = fuzzy("sp", "wasp").unwrap();
        assert!(a > b, "{a} {b}");
        assert_eq!(pos, vec![5, 6]);
        assert!(fuzzy("xyz", "abc").is_none());
        assert!(fuzzy("ab", "a").is_none());
        let (c, _) = fuzzy("ship", "Ship").unwrap();
        let (d, _) = fuzzy("ship", "s_h_i_p").unwrap();
        assert!(c > d);
    }

    #[test]
    fn find_replace_with_options() {
        let t = "Foo foo food\nFOO";
        let plain = FindOpts {
            query: "foo".into(),
            ..Default::default()
        };
        assert_eq!(find_all(t, &plain).unwrap().len(), 4);
        let case = FindOpts {
            case: true,
            ..plain.clone()
        };
        assert_eq!(find_all(t, &case).unwrap().len(), 2);
        let word = FindOpts {
            word: true,
            ..plain.clone()
        };
        assert_eq!(find_all(t, &word).unwrap().len(), 3);
        let re = FindOpts {
            query: r"(\w)oo".into(),
            regex: true,
            case: true,
            ..Default::default()
        };
        assert_eq!(find_all(t, &re).unwrap().len(), 3);
        let (out, n) = replace_all(t, &re, "${1}_").unwrap();
        assert_eq!(n, 3);
        assert_eq!(out, "F_ f_ f_d\nFOO");
        let bad = FindOpts {
            query: "(".into(),
            regex: true,
            ..Default::default()
        };
        assert!(find_all(t, &bad).is_err());
        let hits = search_texts([("a.gobo", t)], &word, 10).unwrap();
        assert_eq!(hits.len(), 3);
        assert_eq!((hits[2].line, hits[2].col), (2, 1));
    }

    #[test]
    fn cut_and_copy_of_a_caret_take_the_line() {
        let t = "one\ntwo\n";
        let (clip, lines) = copy_text(t, &[Sel::caret(5)]);
        assert_eq!((clip.as_str(), lines), ("two\n", true));
        let (clip, o) = cut(t, &[Sel::range(0, 3)]);
        assert_eq!(clip, "one");
        assert_eq!(o.unwrap().text, "\ntwo\n");
    }

    #[test]
    fn positions_roundtrip() {
        let t = "ab\ncdé\nf";
        assert_eq!(offset_at(t, 1, 2), 5);
        assert_eq!(col_of(t, 7), 3);
        assert_eq!(line_count(t), 3);
        assert_eq!(offset_at(t, 9, 0), t.len());
    }
}
