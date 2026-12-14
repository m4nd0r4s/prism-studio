//! The Console: what the game said, in one list (proposal §3.4, session S7).
//!
//! Three things end up here: the game's **structured** log events (over the link: level, target,
//! the Rust place, a script's `script=file:line` field), the game's **raw output** (stdout and
//! stderr, which also carries panics and `println!`), and the **Studio's own** notes (the game
//! started, crashed, reloaded a file). When the link is up, a raw line that is in Bevy's log format
//! is dropped, because the structured event is the same line with more in it.
//!
//! A line that names a place (`src/logic.rs:12:5`, `script=scripts/game.gobo:17`) gets a
//! [`SourceRef`] when the file is in the project: the Console turns it into a click that opens the
//! file at that line.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

pub use prism_slp::Level;
use prism_slp::LogEvent;

/// How many entries the console keeps.
pub const CAPACITY: usize = 20_000;

/// Where an entry came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A structured event over the link.
    Game,
    /// A line of the game's stdout.
    Stdout,
    /// A line of the game's stderr.
    Stderr,
    /// The Studio itself.
    Studio,
}

/// A place in a project file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRef {
    /// Project-relative path.
    pub rel: String,
    /// 1-based line.
    pub line: usize,
}

/// One line of the console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u64,
    /// When it happened (Unix ms): the game's clock for structured events, ours otherwise.
    pub ts_ms: u64,
    pub source: Source,
    pub level: Level,
    pub target: String,
    pub message: String,
    pub at: Option<SourceRef>,
    /// A raw line that is in Bevy's log format (dropped when the link delivers it structured).
    pub raw_bevy: bool,
    /// The text the filter searches: target, message (every line) and the place, lower case.
    hay: String,
}

impl Entry {
    /// How many lines the message has (a panic with its backtrace, a pretty-printed value).
    pub fn line_count(&self) -> usize {
        self.message.lines().count().max(1)
    }

    /// The message's first line.
    pub fn first_line(&self) -> &str {
        self.message.lines().next().unwrap_or("")
    }

    /// What copying the entry puts on the clipboard: the target, the message (every line) and
    /// the place it names.
    pub fn copy_text(&self) -> String {
        let mut t = String::new();
        if !self.target.is_empty() && self.source != Source::Studio {
            t.push_str(&self.target);
            t.push_str("  ");
        }
        t.push_str(&self.message);
        if let Some(at) = &self.at {
            t.push_str(&format!("  ({}:{})", at.rel, at.line));
        }
        t
    }

    fn make_hay(target: &str, message: &str, at: Option<&SourceRef>) -> String {
        let mut h = String::with_capacity(target.len() + message.len() + 16);
        h.push_str(target);
        h.push(' ');
        h.push_str(message);
        if let Some(at) = at {
            h.push(' ');
            h.push_str(&at.rel);
            h.push(':');
            h.push_str(&at.line.to_string());
        }
        h.to_lowercase()
    }
}

/// What the console shows: levels, sources and a search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    /// Which levels show, indexed by [`Level`] (`Trace` first).
    pub levels: [bool; 5],
    /// The game's lines (structured, stdout, stderr).
    pub game: bool,
    /// The Studio's notes.
    pub studio: bool,
    /// Words that must all appear in the target or the message, any case.
    pub search: String,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            levels: [false, true, true, true, true],
            game: true,
            studio: true,
            search: String::new(),
        }
    }
}

impl Filter {
    pub fn level_on(&self, l: Level) -> bool {
        self.levels[l as usize]
    }

    pub fn toggle_level(&mut self, l: Level) {
        self.levels[l as usize] = !self.levels[l as usize];
    }

    pub fn matches(&self, e: &Entry) -> bool {
        if !self.level_on(e.level) {
            return false;
        }
        let group = if e.source == Source::Studio {
            self.studio
        } else {
            self.game
        };
        if !group {
            return false;
        }
        let q = self.search.trim();
        if q.is_empty() {
            return true;
        }
        q.to_lowercase()
            .split_whitespace()
            .all(|w| e.hay.contains(w))
    }
}

/// Finds project files for the places a line names.
struct Resolver {
    root: PathBuf,
    /// Directories a relative path may also be relative to (the scripts root).
    dirs: Vec<PathBuf>,
    cache: HashMap<String, Option<String>>,
}

impl Resolver {
    fn resolve(&mut self, path: &str) -> Option<String> {
        if let Some(hit) = self.cache.get(path) {
            return hit.clone();
        }
        let found = self.find(path);
        if self.cache.len() > 4096 {
            self.cache.clear();
        }
        self.cache.insert(path.to_string(), found.clone());
        found
    }

    fn find(&self, path: &str) -> Option<String> {
        let p = Path::new(path);
        let rel_of = |abs: &Path| -> Option<String> {
            let rel = abs.strip_prefix(&self.root).ok()?;
            Some(rel.to_string_lossy().replace('\\', "/"))
        };
        if p.is_absolute() {
            return (p.is_file()).then(|| rel_of(p)).flatten();
        }
        let p = path.trim_start_matches("./");
        std::iter::once(&self.root)
            .chain(self.dirs.iter())
            .map(|base| base.join(p))
            .find(|c| c.is_file())
            .and_then(|c| rel_of(&c))
    }
}

/// The console's entries and what is needed to make them.
pub struct Console {
    entries: VecDeque<Entry>,
    next_id: u64,
    resolver: Resolver,
    revision: u64,
    counts: [usize; 5],
    dropped: u64,
    /// The last raw line, so a continuation (an indented line, a backtrace frame) joins it.
    tail: Option<RawTail>,
}

/// The raw entry the next line may continue.
#[derive(Clone, Copy, Debug)]
struct RawTail {
    stderr: bool,
    id: u64,
    /// Lines after a panic message that still belong to it (the message, the `note:`).
    panic_budget: u8,
}

impl Console {
    /// A console for the project at `root`; `script_dirs` are project-relative directories that
    /// script paths are relative to.
    pub fn new(root: &Path, script_dirs: &[String]) -> Self {
        Self {
            entries: VecDeque::new(),
            next_id: 1,
            resolver: Resolver {
                root: root.to_path_buf(),
                dirs: script_dirs.iter().map(|d| root.join(d)).collect(),
                cache: HashMap::new(),
            },
            revision: 0,
            counts: [0; 5],
            dropped: 0,
            tail: None,
        }
    }

    /// Changes whenever the entries do.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// How many entries of each level are kept.
    pub fn counts(&self) -> [usize; 5] {
        self.counts
    }

    /// Entries lost to the capacity.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    fn push(&mut self, mut e: Entry) {
        self.tail = None;
        e.hay = Entry::make_hay(&e.target, &e.message, e.at.as_ref());
        e.id = self.next_id;
        self.next_id += 1;
        if self.entries.len() == CAPACITY {
            if let Some(old) = self.entries.pop_front() {
                self.counts[old.level as usize] -= 1;
            }
            self.dropped += 1;
        }
        self.counts[e.level as usize] += 1;
        self.entries.push_back(e);
        self.revision += 1;
    }

    fn place(&mut self, candidates: &[(String, usize)]) -> Option<SourceRef> {
        candidates.iter().find_map(|(path, line)| {
            self.resolver
                .resolve(path)
                .map(|rel| SourceRef { rel, line: *line })
        })
    }

    /// A structured event from the game.
    pub fn push_event(&mut self, ev: &LogEvent) {
        let mut candidates = Vec::new();
        if let Some((_, v)) = ev.fields.iter().find(|(k, _)| k == "script")
            && let Some(c) = split_place(v)
        {
            candidates.push(c);
        }
        if let (Some(f), Some(l)) = (&ev.file, ev.line) {
            candidates.push((f.clone(), l as usize));
        }
        if let Some(c) = find_source(&ev.message) {
            candidates.push(c);
        }
        let at = self.place(&candidates);
        // the fields other than the script place read as `key=value` after the message
        let extra: Vec<String> = ev
            .fields
            .iter()
            .filter(|(k, _)| k != "script" && k != "function")
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        let mut message = ev.message.clone();
        if !extra.is_empty() {
            message.push(' ');
            message.push_str(&extra.join(" "));
        }
        self.push(Entry {
            id: 0,
            ts_ms: ev.ts_ms,
            source: Source::Game,
            level: ev.level,
            target: ev.target.clone(),
            message,
            at,
            raw_bevy: false,
            hay: String::new(),
        });
    }

    /// A raw line of the game's output. `drop_bevy_logs` is true once structured events arrive:
    /// a line in Bevy's log format is then the same as one of them.
    pub fn push_line(&mut self, stderr: bool, text: &str, drop_bevy_logs: bool, now_ms: u64) {
        let text = strip_ansi(text);
        if text.trim().is_empty() {
            return;
        }
        let parsed = parse_bevy_line(&text);
        if parsed.is_some() && drop_bevy_logs {
            return;
        }
        if parsed.is_none() && self.continue_tail(stderr, &text) {
            return;
        }
        let (level, target, message, raw_bevy) = match parsed {
            Some((l, t, m)) => (l, t, m, true),
            None => {
                let level = plain_level(&text);
                (level, String::new(), text.trim_end().to_string(), false)
            }
        };
        let mut candidates: Vec<(String, usize)> = Vec::new();
        candidates.extend(find_source(&message));
        let at = self.place(&candidates);
        let message_panics = message.contains("panicked at");
        self.push(Entry {
            id: 0,
            ts_ms: now_ms,
            source: if stderr {
                Source::Stderr
            } else {
                Source::Stdout
            },
            level,
            target,
            message,
            at,
            raw_bevy,
            hay: String::new(),
        });
        self.tail = Some(RawTail {
            stderr,
            id: self.next_id - 1,
            panic_budget: if message_panics { 3 } else { 0 },
        });
    }

    /// Joins a continuation line to the raw entry before it (an indented line, a backtrace frame,
    /// the lines a panic prints after its first), so a stack trace is one entry that folds.
    fn continue_tail(&mut self, stderr: bool, text: &str) -> bool {
        let Some(tail) = self.tail else { return false };
        if tail.stderr != stderr {
            return false;
        }
        let t = text.trim_end();
        let trimmed = t.trim_start();
        let indented = t.starts_with([' ', '\t']);
        let frame = trimmed
            .split_once(':')
            .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        let backtrace = trimmed.starts_with("stack backtrace:")
            || trimmed.starts_with("note: Some details are omitted")
            || trimmed.starts_with("note: run with `RUST_BACKTRACE");
        let panic_tail = tail.panic_budget > 0;
        if !(indented || frame || backtrace || panic_tail) {
            return false;
        }
        let Some(last) = self.entries.back_mut() else {
            return false;
        };
        if last.id != tail.id {
            return false;
        }
        last.message.push('\n');
        last.message.push_str(t);
        last.hay = Entry::make_hay(&last.target, &last.message, last.at.as_ref());
        if last.at.is_none() {
            // `at src/logic.rs:9:3` in a backtrace names the place when the first line did not
            if let Some(c) = find_source(trimmed)
                && let Some(r) = self.resolver.resolve(&c.0)
            {
                last.at = Some(SourceRef { rel: r, line: c.1 });
                last.hay = Entry::make_hay(&last.target, &last.message, last.at.as_ref());
            }
        }
        if let Some(t) = &mut self.tail {
            t.panic_budget = if backtrace || frame || indented {
                0
            } else {
                t.panic_budget.saturating_sub(1)
            };
        }
        self.revision += 1;
        true
    }

    /// A note from the Studio itself.
    pub fn push_studio(
        &mut self,
        level: Level,
        text: impl Into<String>,
        at: Option<SourceRef>,
        now_ms: u64,
    ) {
        self.push(Entry {
            id: 0,
            ts_ms: now_ms,
            source: Source::Studio,
            level,
            target: "studio".into(),
            message: text.into(),
            at,
            raw_bevy: false,
            hay: String::new(),
        });
    }

    /// Removes the raw lines that are in Bevy's log format (the link is up and sends them again,
    /// structured, from the start).
    pub fn drop_raw_bevy(&mut self) {
        let before = self.entries.len();
        let counts = &mut self.counts;
        self.entries.retain(|e| {
            let drop = e.raw_bevy;
            if drop {
                counts[e.level as usize] -= 1;
            }
            !drop
        });
        if self.entries.len() != before {
            self.revision += 1;
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.counts = [0; 5];
        self.revision += 1;
    }

    /// The last `limit` entries that pass `filter`, oldest first, and how many pass in all.
    pub fn visible(&self, filter: &Filter, limit: usize) -> (Vec<&Entry>, usize) {
        let mut out: Vec<&Entry> = Vec::new();
        let mut total = 0;
        for e in self.entries.iter().rev() {
            if filter.matches(e) {
                total += 1;
                if out.len() < limit {
                    out.push(e);
                }
            }
        }
        out.reverse();
        (out, total)
    }

    /// The last `n` entries of the game, as text (what to show about a crash).
    pub fn tail_text(&self, n: usize) -> Vec<String> {
        let mut v: Vec<String> = self
            .entries
            .iter()
            .rev()
            .filter(|e| e.source != Source::Studio)
            .take(n)
            .map(|e| e.message.clone())
            .collect();
        v.reverse();
        v
    }

    /// The entry with this id (ids rise with the entries, so this is a binary search).
    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.entries
            .binary_search_by_key(&id, |e| e.id)
            .ok()
            .map(|i| &self.entries[i])
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Entry> {
        self.entries.iter()
    }
}

/// The text without terminal colour codes.
pub fn strip_ansi(s: &str) -> String {
    if !s.contains('\u{1b}') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for n in chars.by_ref() {
                    if n.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The level of a line that is not in Bevy's log format. Being on stderr says nothing: Cargo,
/// the OS (Metal, `objc[…]`) and plain `eprintln!` all write progress and notices there, so only
/// the words of the line count.
fn plain_level(text: &str) -> Level {
    let t = text.trim_start();
    let lower = t.to_ascii_lowercase();
    if text.contains("panicked at")
        || lower.starts_with("error")
        || lower.starts_with("fatal")
        || lower.starts_with("thread '") && lower.contains("panicked")
    {
        Level::Error
    } else if lower.starts_with("warn") {
        Level::Warn
    } else {
        Level::Info
    }
}

/// A line in Bevy's default log format
/// (`2026-12-12T10:00:00.123456Z  INFO bevy_render: message`).
pub fn parse_bevy_line(line: &str) -> Option<(Level, String, String)> {
    let line = line.trim_start();
    let (stamp, rest) = line.split_once(char::is_whitespace)?;
    let looks_like_time = stamp.len() >= 20
        && stamp.ends_with('Z')
        && stamp.as_bytes().get(4) == Some(&b'-')
        && stamp.contains('T');
    if !looks_like_time {
        return None;
    }
    let rest = rest.trim_start();
    let (level, rest) = rest.split_once(char::is_whitespace)?;
    let level = Level::parse(level)?;
    let rest = rest.trim_start();
    // `target: message`; a message with no target colon is the whole rest
    match rest.split_once(": ") {
        Some((target, message)) if !target.contains(char::is_whitespace) && !target.is_empty() => {
            Some((level, target.to_string(), message.to_string()))
        }
        _ => Some((level, String::new(), rest.to_string())),
    }
}

const EXTENSIONS: [&str; 8] = [
    "rs", "gobo", "ron", "wesl", "wgsl", "toml", "pgraph", "goboi",
];

/// `path:line` or `path:line:col` → the path and the line, if the path has a known extension.
fn split_place(token: &str) -> Option<(String, usize)> {
    let mut parts = token.split(':');
    let path = parts.next()?;
    let line: usize = parts.next()?.parse().ok()?;
    if line == 0 {
        return None;
    }
    // an optional column, and nothing else
    if let Some(col) = parts.next()
        && !col.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let ext = path.rsplit('.').next()?;
    (EXTENSIONS.contains(&ext) && path.len() > ext.len() + 1).then(|| (path.to_string(), line))
}

/// The first place a text names: a word like `src/logic.rs:12:5` or `script=scripts/game.gobo:17`.
pub fn find_source(text: &str) -> Option<(String, usize)> {
    text.split_whitespace().find_map(|w| {
        let w = w.trim_matches(|c: char| {
            matches!(c, '(' | ')' | '"' | '\'' | ',' | ';' | '[' | ']' | '`')
        });
        let w = w.rsplit_once('=').map_or(w, |(_, v)| v);
        let w = w.trim_end_matches(':');
        split_place(w)
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn console() -> (tempfile::TempDir, Console) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("scripts")).unwrap();
        fs::write(root.join("src/logic.rs"), "fn main() {}\n").unwrap();
        fs::write(root.join("scripts/game.gobo"), "fn a() {}\n").unwrap();
        let c = Console::new(&root, &["scripts".to_string()]);
        (dir, c)
    }

    #[test]
    fn parses_bevys_default_format_with_and_without_a_target_and_colour() {
        let (l, t, m) =
            parse_bevy_line("2026-12-12T10:00:00.123456Z  INFO volley::logic: spawned 12 enemies")
                .unwrap();
        assert_eq!(
            (l, t.as_str(), m.as_str()),
            (Level::Info, "volley::logic", "spawned 12 enemies")
        );
        let (l, _, m) = parse_bevy_line("2026-12-12T10:00:00.1Z ERROR  oops").unwrap();
        assert_eq!((l, m.as_str()), (Level::Error, "oops"));
        let coloured = "\u{1b}[2m2026-12-12T10:00:00.123456Z\u{1b}[0m \u{1b}[32m INFO\u{1b}[0m \u{1b}[2mgobo\u{1b}[0m\u{1b}[2m:\u{1b}[0m hi";
        let (l, t, m) = parse_bevy_line(&strip_ansi(coloured)).unwrap();
        assert_eq!((l, t.as_str(), m.as_str()), (Level::Info, "gobo", "hi"));
        assert!(parse_bevy_line("hello world").is_none());
        assert!(parse_bevy_line("thread 'main' panicked at src/x.rs:1:1:").is_none());
    }

    #[test]
    fn finds_the_places_lines_name() {
        assert_eq!(
            find_source("thread 'main' panicked at src/logic.rs:12:5:"),
            Some(("src/logic.rs".into(), 12))
        );
        assert_eq!(
            find_source("picked up 3 script=scripts/game.gobo:17 function=on_touch"),
            Some(("scripts/game.gobo".into(), 17))
        );
        assert_eq!(
            find_source("error in `assets/m.mat.ron:4`, expected"),
            Some(("assets/m.mat.ron".into(), 4))
        );
        assert_eq!(find_source("took 12:30 minutes"), None);
        assert_eq!(find_source("version 1.2.3"), None);
        assert_eq!(find_source("a.rs:0"), None);
    }

    #[test]
    fn a_raw_line_names_a_file_of_the_project_and_a_foreign_one_gets_no_link() {
        let (_d, mut c) = console();
        c.push_line(
            true,
            "thread 'main' panicked at src/logic.rs:9:3:",
            false,
            1,
        );
        // a line of its own, far from the panic: its place is not in the project
        c.push_line(
            false,
            "after /rustc/abc/library/core/src/panicking.rs:100:5",
            false,
            2,
        );
        let (v, _) = c.visible(&Filter::default(), 10);
        assert_eq!(v[0].level, Level::Error);
        assert_eq!(
            v[0].at,
            Some(SourceRef {
                rel: "src/logic.rs".into(),
                line: 9
            })
        );
        assert_eq!(v[1].at, None);
    }

    #[test]
    fn a_panic_and_its_backtrace_are_one_entry_that_search_reads_whole() {
        let (_d, mut c) = console();
        c.push_line(
            true,
            "thread 'main' panicked at src/logic.rs:9:3:",
            false,
            1,
        );
        c.push_line(true, "index out of bounds", false, 2);
        c.push_line(true, "stack backtrace:", false, 3);
        c.push_line(true, "   0: rust_begin_unwind", false, 4);
        c.push_line(
            true,
            "             at /rustc/abc/library/std/src/panicking.rs:690:5",
            false,
            5,
        );
        c.push_line(true, "   1: volley::logic::fire", false, 6);
        c.push_line(
            true,
            "note: Some details are omitted, run with `RUST_BACKTRACE=full`",
            false,
            7,
        );
        c.push_line(false, "next thing", false, 8);
        assert_eq!(c.len(), 2, "the trace is one entry");
        let e = c.iter().next().unwrap();
        assert_eq!(e.line_count(), 7);
        assert!(e.first_line().contains("panicked at"));
        assert!(e.copy_text().contains("volley::logic::fire"));
        let f = Filter {
            search: "logic::fire".into(),
            ..Filter::default()
        };
        assert_eq!(c.visible(&f, 10).1, 1, "search reads every line");
        // the place of a line names a file: found by file:line too
        let f = Filter {
            search: "logic.rs:9".into(),
            ..Filter::default()
        };
        assert_eq!(c.visible(&f, 10).1, 1);
    }

    #[test]
    fn a_script_field_resolves_against_the_scripts_directory() {
        let (_d, mut c) = console();
        let mut ev = LogEvent::new(Level::Info, "gobo", "picked up 3");
        ev.fields.push(("script".into(), "game.gobo:17".into()));
        ev.fields.push(("function".into(), "on_touch".into()));
        ev.fields.push(("coins".into(), "3".into()));
        c.push_event(&ev);
        let e = c.iter().next().unwrap();
        assert_eq!(
            e.at,
            Some(SourceRef {
                rel: "scripts/game.gobo".into(),
                line: 17
            })
        );
        assert_eq!(e.message, "picked up 3 coins=3");
    }

    #[test]
    fn structured_events_replace_raw_bevy_lines_but_not_other_output() {
        let (_d, mut c) = console();
        c.push_line(
            false,
            "2026-12-12T10:00:00.1Z  INFO volley: early",
            false,
            1,
        );
        c.push_line(false, "plain println output", false, 2);
        assert_eq!(c.len(), 2);
        c.drop_raw_bevy();
        assert_eq!(c.len(), 1);
        assert_eq!(c.counts()[Level::Info as usize], 1);
        // with the link up a Bevy-format line is not even stored
        c.push_line(false, "2026-12-12T10:00:00.1Z  INFO volley: again", true, 3);
        c.push_line(true, "stderr text", true, 4);
        assert_eq!(c.len(), 2);
    }

    #[test]
    fn stderr_is_not_a_warning_by_itself() {
        let (_d, mut c) = console();
        c.push_line(true, "   Compiling volley v0.1.0", false, 1);
        c.push_line(true, "objc[1]: Class X is implemented in both", false, 2);
        c.push_line(true, "warning: unused variable: `x`", false, 3);
        c.push_line(true, "error[E0425]: cannot find value", false, 4);
        c.push_line(true, "thread 'main' panicked at src/main.rs:3:5:", false, 5);
        assert_eq!(c.counts()[Level::Info as usize], 2);
        assert_eq!(c.counts()[Level::Warn as usize], 1);
        assert_eq!(c.counts()[Level::Error as usize], 2);
    }

    #[test]
    fn filters_by_level_source_and_search_words() {
        let (_d, mut c) = console();
        c.push_event(&LogEvent::new(Level::Debug, "volley::logic", "tick 1"));
        c.push_event(&LogEvent::new(Level::Info, "volley::logic", "score is 40"));
        c.push_event(&LogEvent::new(Level::Warn, "gobo", "slow script"));
        c.push_studio(Level::Info, "started", None, 5);
        let mut f = Filter::default();
        assert_eq!(c.visible(&f, 10).1, 4);
        f.toggle_level(Level::Debug);
        assert_eq!(c.visible(&f, 10).1, 3);
        f.studio = false;
        assert_eq!(c.visible(&f, 10).1, 2);
        f.search = "SCORE  logic".into();
        let (v, total) = c.visible(&f, 10);
        assert_eq!((v.len(), total), (1, 1));
        assert_eq!(v[0].message, "score is 40");
        // the limit keeps the newest
        let f = Filter {
            levels: [true; 5],
            ..Filter::default()
        };
        let (v, total) = c.visible(&f, 2);
        assert_eq!((v.len(), total), (2, 4));
        assert_eq!(v[1].message, "started");
    }

    #[test]
    fn the_capacity_drops_the_oldest_and_counts_stay_true() {
        let (_d, mut c) = console();
        for i in 0..(CAPACITY + 5) {
            c.push_studio(
                if i % 2 == 0 { Level::Info } else { Level::Warn },
                format!("n{i}"),
                None,
                0,
            );
        }
        assert_eq!(c.len(), CAPACITY);
        assert_eq!(c.dropped(), 5);
        assert_eq!(c.counts().iter().sum::<usize>(), CAPACITY);
        assert_eq!(c.iter().next().unwrap().message, "n5");
    }
}
