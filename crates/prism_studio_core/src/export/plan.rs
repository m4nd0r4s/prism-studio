//! What ships: the assets reachable from the game, and a report of what is dropped (S14).
//!
//! The roots of reachability are the main scene (`project.startup_scene`), every asset path that a
//! **string literal of the game's code** names (`src/**/*.rs` and the Gobo scripts: a game loads
//! `"audio/shot.wav"` by name, which no asset file says), and the `[export] include` globs. From
//! those the reference graph of the [`Index`](crate::index::Index) adds what they need, directly
//! or not. Everything else is dropped and listed. This is a pure function of its inputs so the
//! rule is unit-tested without a project on disk.
//!
//! A literal that cannot name one file still keeps a family: `"sounds/{}.wav"` and `"levels/"`
//! keep every asset whose path starts with the text before the first `{` (it must hold a `/`)
//! and ends with the text after the last `}`, so a path built at run time does not silently go
//! missing. What this cannot see (a path read from a data file, from the network) is what
//! `[export] include` is for; the report lists every dropped file so a miss shows up in the first
//! export, not in the player's hands.

use std::collections::BTreeMap;

use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};

/// One asset the planner sees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetFile {
    pub path: String,
    pub kind: String,
    pub size: u64,
}

/// A string of the game's code, and the file it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Literal {
    pub text: String,
    pub file: String,
}

/// Why a file ships, or why it does not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub path: String,
    pub kind: String,
    pub size: u64,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetPlan {
    pub kept: Vec<Item>,
    pub dropped: Vec<Item>,
}

impl AssetPlan {
    pub fn kept_bytes(&self) -> u64 {
        self.kept.iter().map(|i| i.size).sum()
    }

    pub fn dropped_bytes(&self) -> u64 {
        self.dropped.iter().map(|i| i.size).sum()
    }

    /// Dropped because nothing references them (not because of `exclude` or the editor).
    pub fn unreferenced(&self) -> impl Iterator<Item = &Item> {
        self.dropped.iter().filter(|i| i.reason == UNREFERENCED)
    }

    /// `kind → (files, bytes)` of what ships.
    pub fn kept_by_kind(&self) -> BTreeMap<String, (usize, u64)> {
        let mut out: BTreeMap<String, (usize, u64)> = BTreeMap::new();
        for i in &self.kept {
            let e = out.entry(i.kind.clone()).or_default();
            e.0 += 1;
            e.1 += i.size;
        }
        out
    }
}

/// The kind of a file the Studio does not classify (an extension no kind claims): the reference
/// graph says nothing about it, so it ships.
pub const OTHER_KIND: &str = "Other";
pub const UNKNOWN_KIND_REASON: &str = "kind unknown to the Studio: ships as it is";
pub const UNREFERENCED: &str = "unreferenced";
pub const EXCLUDED: &str = "excluded by [export] exclude";
pub const EDITOR_ONLY: &str = "editor only";

/// What the planner needs, with no project attached.
pub struct PlanInput<'a> {
    pub files: &'a [AssetFile],
    /// `path → the asset paths it references` (resolved targets only).
    pub graph: &'a BTreeMap<String, Vec<String>>,
    pub main: Option<&'a str>,
    pub literals: &'a [Literal],
    pub include: &'a [String],
    pub exclude: &'a [String],
    /// Paths that never ship (the catalog, extension code).
    pub editor_only: &'a dyn Fn(&str) -> bool,
    /// `false` keeps everything that is not editor-only or excluded.
    pub prune: bool,
}

fn globs(patterns: &[String]) -> GlobSet {
    let mut b = GlobSetBuilder::new();
    for p in patterns {
        if let Ok(g) = Glob::new(p) {
            b.add(g);
        }
    }
    b.build().unwrap_or_else(|_| GlobSet::empty())
}

/// Does the string literal `lit` name the asset `path`?
pub fn literal_names(lit: &str, path: &str) -> bool {
    let lit = lit.trim();
    if lit.is_empty() {
        return false;
    }
    if lit == path || lit.strip_prefix('/').is_some_and(|l| l == path) {
        return true;
    }
    // `concat!(env!("CARGO_MANIFEST_DIR"), "/assets/input/a.ron")`, `"assets/input/a.ron"`
    if lit.len() > path.len()
        && lit.ends_with(path)
        && lit.as_bytes()[lit.len() - path.len() - 1] == b'/'
    {
        return true;
    }
    // a family: `"sounds/{}.wav"`, `"levels/"`
    let (prefix, suffix) = match (lit.find('{'), lit.rfind('}')) {
        (Some(a), Some(b)) if a < b => (&lit[..a], &lit[b + 1..]),
        (Some(a), None) => (&lit[..a], ""),
        (None, _) if lit.ends_with('/') => (lit, ""),
        _ => return false,
    };
    let prefix = prefix.trim_start_matches('/');
    let prefix = prefix.strip_prefix("assets/").unwrap_or(prefix);
    prefix.contains('/') && path.starts_with(prefix) && path.ends_with(suffix)
}

pub fn plan(input: &PlanInput) -> AssetPlan {
    let include = globs(input.include);
    let exclude = globs(input.exclude);
    let by_path: BTreeMap<&str, &AssetFile> =
        input.files.iter().map(|f| (f.path.as_str(), f)).collect();
    let mut dropped: BTreeMap<String, &'static str> = BTreeMap::new();
    let mut reason: BTreeMap<String, String> = BTreeMap::new();
    let mut stack: Vec<String> = Vec::new();
    let add = |path: &str,
               why: String,
               stack: &mut Vec<String>,
               reason: &mut BTreeMap<String, String>| {
        if !reason.contains_key(path) {
            reason.insert(path.to_string(), why);
            stack.push(path.to_string());
        }
    };
    for f in input.files {
        if (input.editor_only)(&f.path) {
            dropped.insert(f.path.clone(), EDITOR_ONLY);
        } else if exclude.is_match(&f.path) {
            dropped.insert(f.path.clone(), EXCLUDED);
        }
    }
    let shippable = |p: &str| by_path.contains_key(p) && !dropped.contains_key(p);
    if input.prune {
        if let Some(main) = input.main.filter(|m| shippable(m)) {
            add(main, "main scene".into(), &mut stack, &mut reason);
        }
        for f in input.files.iter().filter(|f| shippable(&f.path)) {
            if include.is_match(&f.path) {
                add(&f.path, "[export] include".into(), &mut stack, &mut reason);
            } else if f.kind == OTHER_KIND {
                add(&f.path, UNKNOWN_KIND_REASON.into(), &mut stack, &mut reason);
            }
        }
        for lit in input.literals {
            for f in input.files.iter().filter(|f| shippable(&f.path)) {
                if literal_names(&lit.text, &f.path) {
                    add(
                        &f.path,
                        format!("named in {}", lit.file),
                        &mut stack,
                        &mut reason,
                    );
                }
            }
        }
        while let Some(p) = stack.pop() {
            for t in input.graph.get(&p).into_iter().flatten() {
                if shippable(t) {
                    add(t, format!("used by {p}"), &mut stack, &mut reason);
                }
            }
        }
    } else {
        for f in input.files.iter().filter(|f| shippable(&f.path)) {
            reason.insert(f.path.clone(), "kept (pruning off)".into());
        }
    }
    let mut out = AssetPlan::default();
    for f in input.files {
        let item = |reason: &str| Item {
            path: f.path.clone(),
            kind: f.kind.clone(),
            size: f.size,
            reason: reason.to_string(),
        };
        match (reason.get(&f.path), dropped.get(&f.path)) {
            (Some(r), None) => out.kept.push(item(r)),
            (_, Some(r)) => out.dropped.push(item(r)),
            (None, None) => out.dropped.push(item(UNREFERENCED)),
        }
    }
    out
}

/// The string literals of a Rust or Gobo source, comments skipped. Raw strings are read as
/// ordinary ones (good enough: only whether a path appears matters).
pub fn string_literals(src: &str) -> Vec<String> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
            }
            b'\'' => {
                // a char literal (`'"'`) or a lifetime: skip the quote and what it quotes
                if b.get(i + 1) == Some(&b'\\') {
                    i += 4;
                } else if b.get(i + 2) == Some(&b'\'') {
                    i += 3;
                } else {
                    i += 1;
                }
            }
            b'"' => {
                let mut s = Vec::new();
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' && i + 1 < b.len() {
                        i += 1;
                    }
                    s.push(b[i]);
                    i += 1;
                }
                i += 1;
                if let Ok(s) = String::from_utf8(s) {
                    out.push(s);
                }
            }
            _ => i += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, size: u64) -> AssetFile {
        AssetFile {
            path: path.into(),
            kind: "Thing".into(),
            size,
        }
    }

    fn lit(text: &str) -> Literal {
        Literal {
            text: text.into(),
            file: "src/main.rs".into(),
        }
    }

    struct Case {
        files: Vec<AssetFile>,
        graph: BTreeMap<String, Vec<String>>,
        literals: Vec<Literal>,
        include: Vec<String>,
        exclude: Vec<String>,
    }

    impl Case {
        fn new(files: &[(&str, u64)]) -> Self {
            Case {
                files: files.iter().map(|(p, s)| file(p, *s)).collect(),
                graph: BTreeMap::new(),
                literals: Vec::new(),
                include: Vec::new(),
                exclude: Vec::new(),
            }
        }

        fn edge(mut self, from: &str, to: &str) -> Self {
            self.graph.entry(from.into()).or_default().push(to.into());
            self
        }

        fn run(&self, main: Option<&str>, prune: bool) -> AssetPlan {
            plan(&PlanInput {
                files: &self.files,
                graph: &self.graph,
                main,
                literals: &self.literals,
                include: &self.include,
                exclude: &self.exclude,
                editor_only: &|p| p == "catalog.ron",
                prune,
            })
        }
    }

    fn paths(items: &[Item]) -> Vec<&str> {
        items.iter().map(|i| i.path.as_str()).collect()
    }

    #[test]
    fn keeps_the_main_scene_and_what_it_needs_transitively() {
        let case = Case::new(&[
            ("a.scene.ron", 10),
            ("m.mat.ron", 20),
            ("t.png", 300),
            ("orphan.png", 4000),
            ("catalog.ron", 5),
        ])
        .edge("a.scene.ron", "m.mat.ron")
        .edge("m.mat.ron", "t.png");
        let p = case.run(Some("a.scene.ron"), true);
        assert_eq!(paths(&p.kept), ["a.scene.ron", "m.mat.ron", "t.png"]);
        assert_eq!(paths(&p.dropped), ["orphan.png", "catalog.ron"]);
        assert_eq!(p.dropped[0].reason, UNREFERENCED);
        assert_eq!(p.dropped[1].reason, EDITOR_ONLY);
        assert_eq!((p.kept_bytes(), p.dropped_bytes()), (330, 4005));
        assert_eq!(p.unreferenced().count(), 1);
        assert_eq!(p.kept[2].reason, "used by m.mat.ron");
    }

    #[test]
    fn a_cycle_terminates_and_a_dangling_target_is_ignored() {
        let case = Case::new(&[("a", 1), ("b", 1)])
            .edge("a", "b")
            .edge("b", "a")
            .edge("a", "missing");
        let p = case.run(Some("a"), true);
        assert_eq!(paths(&p.kept), ["a", "b"]);
    }

    #[test]
    fn a_literal_in_the_code_is_a_root() {
        let mut case = Case::new(&[
            ("audio/shot.wav", 9),
            ("input/game.input.ron", 3),
            ("levels/l1.scene.ron", 3),
            ("unused.wav", 9),
        ]);
        case.literals = vec![
            lit("audio/shot.wav"),
            lit("/Users/x/game/assets/input/game.input.ron"),
            lit("not a path"),
        ];
        let p = case.run(None, true);
        assert_eq!(paths(&p.kept), ["audio/shot.wav", "input/game.input.ron"]);
        assert_eq!(p.kept[0].reason, "named in src/main.rs");
        assert_eq!(paths(&p.dropped), ["levels/l1.scene.ron", "unused.wav"]);
    }

    #[test]
    fn a_literal_that_is_a_family_keeps_the_family() {
        let mut case = Case::new(&[
            ("sounds/a.wav", 1),
            ("sounds/b.wav", 1),
            ("sounds/readme.txt", 1),
            ("levels/one.scene.ron", 1),
            ("music/x.ogg", 1),
        ]);
        case.literals = vec![lit("sounds/{}.wav"), lit("levels/"), lit("{}.ogg")];
        let p = case.run(None, true);
        assert_eq!(
            paths(&p.kept),
            ["sounds/a.wav", "sounds/b.wav", "levels/one.scene.ron"]
        );
        // `{}.ogg` has no directory in its prefix: too broad to mean anything
        assert!(paths(&p.dropped).contains(&"music/x.ogg"));
    }

    #[test]
    fn a_file_of_an_unknown_kind_ships_unless_excluded() {
        let mut case = Case::new(&[("volley.layers.ron", 5), ("skip.dat", 5), ("x.png", 5)]);
        case.files[0].kind = OTHER_KIND.into();
        case.files[1].kind = OTHER_KIND.into();
        case.exclude = vec!["skip.dat".into()];
        let p = case.run(None, true);
        assert_eq!(paths(&p.kept), ["volley.layers.ron"]);
        assert_eq!(p.kept[0].reason, UNKNOWN_KIND_REASON);
        assert_eq!(paths(&p.dropped), ["skip.dat", "x.png"]);
    }

    #[test]
    fn a_suffix_must_follow_a_slash() {
        assert!(literal_names("assets/a/b.png", "a/b.png"));
        assert!(!literal_names("assets/xa/b.png", "a/b.png"));
        assert!(!literal_names("", "a.png"));
        assert!(literal_names("/a.png", "a.png"));
    }

    #[test]
    fn include_and_exclude_globs() {
        let mut case = Case::new(&[("dlc/x.png", 1), ("dlc/y.psd", 1), ("keep/z.png", 1)]);
        case.include = vec!["dlc/**".into()];
        case.exclude = vec!["**/*.psd".into()];
        let p = case.run(None, true);
        assert_eq!(paths(&p.kept), ["dlc/x.png"]);
        assert_eq!(p.kept[0].reason, "[export] include");
        let dropped: Vec<_> = p
            .dropped
            .iter()
            .map(|i| (i.path.as_str(), i.reason.as_str()))
            .collect();
        assert_eq!(
            dropped,
            [("dlc/y.psd", EXCLUDED), ("keep/z.png", UNREFERENCED)]
        );
    }

    #[test]
    fn exclude_beats_a_reference() {
        let mut case =
            Case::new(&[("a.scene.ron", 1), ("big.png", 1)]).edge("a.scene.ron", "big.png");
        case.exclude = vec!["big.png".into()];
        let p = case.run(Some("a.scene.ron"), true);
        assert_eq!(paths(&p.kept), ["a.scene.ron"]);
        assert_eq!(p.dropped[0].reason, EXCLUDED);
    }

    #[test]
    fn without_pruning_everything_but_editor_files_ships() {
        let case = Case::new(&[("a", 1), ("orphan", 1), ("catalog.ron", 1)]);
        let p = case.run(Some("a"), false);
        assert_eq!(paths(&p.kept), ["a", "orphan"]);
        assert_eq!(paths(&p.dropped), ["catalog.ron"]);
    }

    #[test]
    fn kept_by_kind_sums_files_and_bytes() {
        let mut case = Case::new(&[("a.png", 10), ("b.png", 5), ("c.wav", 7)]);
        case.files[2].kind = "Audio".into();
        case.include = vec!["**".into()];
        let by = case.run(None, true).kept_by_kind();
        assert_eq!(by["Thing"], (2, 15));
        assert_eq!(by["Audio"], (1, 7));
    }

    #[test]
    fn string_literals_skip_comments_and_chars() {
        let src = r#"
            // "commented.png"
            let a = "audio/shot.wav"; /* "block.png" */
            let q = '"';
            let b = concat!(env!("D"), "/assets/x.ron");
            let c = "esc\"aped";
            fn f<'a>(x: &'a str) {}
        "#;
        assert_eq!(
            string_literals(src),
            ["audio/shot.wav", "D", "/assets/x.ron", "esc\"aped"]
        );
    }
}
