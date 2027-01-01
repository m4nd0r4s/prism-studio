//! The sound files of a project by section, the voices matrix and the used-by index.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ron::Value;

use crate::project::Project;

/// The calls of a creature's voice (`creature.<voice>.<call>`); the rest of its banks are marks.
pub const CALLS: [&str; 12] = [
    "idle", "alert", "hunt", "attack", "hurt", "flee", "die", "hungry", "fed", "digest", "warn",
    "feint",
];

/// The sound data types, one per file extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Bank,
    Mix,
    Space,
    Surface,
    Footwear,
    Impact,
    Class,
    Ambience,
    Music,
    Score,
}

impl Kind {
    pub const ALL: [Kind; 10] = [
        Kind::Bank,
        Kind::Mix,
        Kind::Space,
        Kind::Surface,
        Kind::Footwear,
        Kind::Impact,
        Kind::Class,
        Kind::Ambience,
        Kind::Music,
        Kind::Score,
    ];

    pub fn extension(self) -> &'static str {
        match self {
            Kind::Bank => ".sound.data.ron",
            Kind::Mix => ".mix.data.ron",
            Kind::Space => ".space.data.ron",
            Kind::Surface => ".surface.data.ron",
            Kind::Footwear => ".footwear.data.ron",
            Kind::Impact => ".impact.data.ron",
            Kind::Class => ".class.data.ron",
            Kind::Ambience => ".ambience.data.ron",
            Kind::Music => ".music.data.ron",
            Kind::Score => ".score.data.ron",
        }
    }

    /// The `type` the data file declares.
    pub fn type_name(self) -> &'static str {
        match self {
            Kind::Bank => "SoundBank",
            Kind::Mix => "Mix",
            Kind::Space => "Space",
            Kind::Surface => "Surface",
            Kind::Footwear => "Footwear",
            Kind::Impact => "ImpactRule",
            Kind::Class => "SoundClass",
            Kind::Ambience => "Ambience",
            Kind::Music => "Music",
            Kind::Score => "Score",
        }
    }

    pub fn of_path(path: &str) -> Option<Kind> {
        Kind::ALL
            .into_iter()
            .find(|k| path.ends_with(k.extension()))
    }

    pub fn section(self) -> Section {
        match self {
            Kind::Bank => Section::Banks,
            Kind::Mix => Section::Mix,
            Kind::Space => Section::Spaces,
            Kind::Surface | Kind::Footwear => Section::Grounds,
            Kind::Impact | Kind::Class => Section::Impacts,
            Kind::Ambience => Section::Ambience,
            Kind::Music | Kind::Score => Section::Music,
        }
    }
}

/// What the library is shown by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    Banks,
    Spaces,
    Ambience,
    Grounds,
    Impacts,
    Voices,
    Music,
    Mix,
}

impl Section {
    pub const ALL: [Section; 8] = [
        Section::Banks,
        Section::Spaces,
        Section::Ambience,
        Section::Grounds,
        Section::Impacts,
        Section::Voices,
        Section::Music,
        Section::Mix,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::Banks => "Banks",
            Section::Spaces => "Spaces",
            Section::Ambience => "Ambience",
            Section::Grounds => "Grounds",
            Section::Impacts => "Impacts",
            Section::Voices => "Voices",
            Section::Music => "Music",
            Section::Mix => "Mix",
        }
    }
}

/// One sound data file.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The asset path (`data/sound/fight/swing.sound.data.ron`).
    pub rel: String,
    /// The asset root's name in the manifest (`assets`): the project-relative path of the file is `root/rel`.
    pub root: String,
    pub kind: Kind,
    /// What the game calls it (the bank id, the space name…); the file's name when the file does not say.
    pub id: String,
    /// One line of what it is.
    pub summary: String,
    /// The channel of a bank (`Impacts`).
    pub channel: Option<String>,
    pub looping: bool,
    /// The sound files it names (`audio/x.wav`), in order, once each.
    pub files: Vec<String>,
    /// The banks it names.
    pub banks: Vec<String>,
    /// Whether the file reads at all.
    pub readable: bool,
}

/// What names a bank.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UsedKind {
    /// Another sound data file (an ambience, a ground, a class…): `who` is its id, `rel` its file.
    Data(Kind),
    /// A creature whose `sound: (voice: ..)` is the bank's voice.
    Creature,
    /// A Gobo script.
    Script,
    /// A Rust source.
    Code,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct UsedBy {
    pub kind: UsedKind,
    pub who: String,
    pub rel: String,
}

/// A creature voice: which of the twelve calls have a bank, and its marks.
#[derive(Debug, Clone, PartialEq)]
pub struct Voice {
    pub name: String,
    /// The bank id of each call in `CALLS` order, if it has one.
    pub calls: Vec<Option<String>>,
    pub marks: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Library {
    pub entries: Vec<Entry>,
    /// The sound files of the project (`audio/..`): wav and ogg.
    pub audio: Vec<String>,
    /// The text of every sound data file as it was read (`(asset path, text)`): what the engine is loaded from.
    pub texts: Vec<(String, String)>,
    used: BTreeMap<String, BTreeSet<UsedBy>>,
}

fn text_of(v: &Value) -> Option<&str> {
    if let Value::String(s) = v {
        Some(s)
    } else {
        None
    }
}

fn field<'a>(v: &'a Value, name: &str) -> Option<&'a Value> {
    match v {
        Value::Map(m) => m
            .iter()
            .find(|(k, _)| text_of(k) == Some(name))
            .map(|(_, v)| v),
        _ => None,
    }
}

/// Every string of a value, in order.
fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Seq(l) => l.iter().for_each(|i| strings(i, out)),
        Value::Map(m) => m.iter().for_each(|(k, v)| {
            strings(k, out);
            strings(v, out);
        }),
        Value::Option(Some(i)) => strings(i, out),
        _ => {}
    }
}

fn channel_of(raw: &str) -> Option<String> {
    let word: String = raw
        .split("channel:")
        .nth(1)?
        .trim_start()
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!word.is_empty()).then_some(word)
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = read.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if path.is_dir() {
            if name != "target" && !name.starts_with('.') {
                walk(&path, out);
            }
        } else {
            out.push(path);
        }
    }
}

fn is_sound_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".wav") || lower.ends_with(".ogg")
}

fn read_entry(root: &str, rel: &str, kind: Kind, raw: &str) -> Entry {
    let stem = rel
        .rsplit('/')
        .next()
        .unwrap_or(rel)
        .trim_end_matches(kind.extension())
        .to_string();
    let mut e = Entry {
        rel: rel.to_string(),
        root: root.to_string(),
        kind,
        id: stem,
        summary: String::new(),
        channel: None,
        looping: false,
        files: Vec::new(),
        banks: Vec::new(),
        readable: false,
    };
    let Ok(value) = ron::from_str::<Value>(raw) else {
        e.summary = "cannot be read".into();
        return e;
    };
    e.readable = true;
    let values = field(&value, "values").unwrap_or(&value);
    for key in ["id", "name"] {
        if let Some(id) = field(values, key)
            .and_then(text_of)
            .filter(|s| !s.is_empty())
        {
            e.id = id.to_string();
            break;
        }
    }
    let mut names = Vec::new();
    strings(values, &mut names);
    let mut seen = BTreeSet::new();
    e.files = names
        .iter()
        .filter(|s| is_sound_file(s) && seen.insert((*s).clone()))
        .cloned()
        .collect();
    // the strings that may be bank ids are matched against the real ids afterwards
    e.banks = names.into_iter().filter(|s| !is_sound_file(s)).collect();
    if kind == Kind::Bank {
        e.channel = channel_of(raw);
        e.looping = matches!(field(values, "looping"), Some(Value::Bool(true)));
        let mut parts = vec![e.channel.clone().unwrap_or_else(|| "Sfx".into())];
        parts.push(format!(
            "{} file{}",
            e.files.len(),
            if e.files.len() == 1 { "" } else { "s" }
        ));
        if e.looping {
            parts.push("loop".into());
        }
        e.summary = parts.join(" · ");
    }
    e
}

impl Entry {
    /// The project-relative path: the key of the document when it is open.
    pub fn doc(&self) -> String {
        if self.root.is_empty() {
            self.rel.clone()
        } else {
            format!("{}/{}", self.root, self.rel)
        }
    }
}

impl Library {
    /// Reads the sound files of `roots` (asset roots, `(name in the manifest, directory)`) and the code in `code` (Gobo scripts and Rust sources) for who uses what. `overlay` replaces
    /// the text of a file by its project-relative path (the documents that are open and not saved).
    pub fn scan(
        roots: &[(String, PathBuf)],
        code: &[PathBuf],
        overlay: &BTreeMap<String, String>,
    ) -> Library {
        let mut lib = Library::default();
        let mut creatures: Vec<(String, String, String)> = Vec::new();
        let doc_of = |root: &str, rel: &str| {
            if root.is_empty() {
                rel.to_string()
            } else {
                format!("{root}/{rel}")
            }
        };
        for (name, root) in roots {
            let mut files = Vec::new();
            walk(root, &mut files);
            for f in files {
                let rel = f
                    .strip_prefix(root)
                    .unwrap_or(&f)
                    .to_string_lossy()
                    .replace('\\', "/");
                let doc = doc_of(name, &rel);
                if is_sound_file(&rel) {
                    lib.audio.push(rel);
                } else if let Some(kind) = Kind::of_path(&rel) {
                    let raw = overlay
                        .get(&doc)
                        .cloned()
                        .or_else(|| std::fs::read_to_string(&f).ok())
                        .unwrap_or_default();
                    lib.entries.push(read_entry(name, &rel, kind, &raw));
                    lib.texts.push((rel.clone(), raw));
                } else if rel.ends_with(".data.ron") {
                    let raw = overlay
                        .get(&doc)
                        .cloned()
                        .or_else(|| std::fs::read_to_string(&f).ok())
                        .unwrap_or_default();
                    if let Some(voice) = voice_of(&raw) {
                        let name = rel
                            .rsplit('/')
                            .next()
                            .unwrap_or(&rel)
                            .split('.')
                            .next()
                            .unwrap_or("")
                            .to_string();
                        creatures.push((voice, name, rel));
                    }
                }
            }
        }
        // a document that is open and not on disk yet
        if let Some((name, _)) = roots.first() {
            for (doc, raw) in overlay {
                let rel = doc.strip_prefix(&format!("{name}/")).unwrap_or(doc);
                if let Some(kind) = Kind::of_path(rel)
                    && !lib.entries.iter().any(|e| e.doc() == *doc)
                {
                    lib.entries.push(read_entry(name, rel, kind, raw));
                    lib.texts.push((rel.to_string(), raw.clone()));
                }
            }
        }
        lib.entries.sort_by(|a, b| {
            (a.kind.section(), &a.id, &a.rel).cmp(&(b.kind.section(), &b.id, &b.rel))
        });
        lib.audio.sort();
        let ids: BTreeSet<String> = lib
            .entries
            .iter()
            .filter(|e| e.kind == Kind::Bank)
            .map(|e| e.id.clone())
            .collect();
        for e in &mut lib.entries {
            e.banks.retain(|s| ids.contains(s));
            e.banks.sort();
            e.banks.dedup();
            if e.kind != Kind::Bank && e.readable {
                e.summary = format!(
                    "{} bank{}",
                    e.banks.len(),
                    if e.banks.len() == 1 { "" } else { "s" }
                );
            }
        }
        let mut used: BTreeMap<String, BTreeSet<UsedBy>> = BTreeMap::new();
        for e in lib.entries.iter().filter(|e| e.kind != Kind::Bank) {
            for b in &e.banks {
                used.entry(b.clone()).or_default().insert(UsedBy {
                    kind: UsedKind::Data(e.kind),
                    who: e.id.clone(),
                    rel: e.rel.clone(),
                });
            }
        }
        for (voice, name, rel) in &creatures {
            let prefix = format!("creature.{voice}.");
            for id in ids.iter().filter(|i| i.starts_with(&prefix)) {
                used.entry(id.clone()).or_default().insert(UsedBy {
                    kind: UsedKind::Creature,
                    who: name.clone(),
                    rel: rel.clone(),
                });
            }
        }
        // the code: a bank id as a string literal
        let mut sources = Vec::new();
        for dir in code {
            walk(dir, &mut sources);
        }
        for src in sources {
            let name = src.to_string_lossy().into_owned();
            let kind = if name.ends_with(".gobo") {
                UsedKind::Script
            } else if name.ends_with(".rs") {
                UsedKind::Code
            } else {
                continue;
            };
            let Ok(text) = std::fs::read_to_string(&src) else {
                continue;
            };
            let shown = src
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut literals: BTreeSet<&str> = BTreeSet::new();
            for part in text.split('"').skip(1).step_by(2) {
                if ids.contains(part) {
                    literals.insert(part);
                }
            }
            for id in literals {
                used.entry(id.to_string()).or_default().insert(UsedBy {
                    kind,
                    who: shown.clone(),
                    rel: name.clone(),
                });
            }
        }
        lib.used = used;
        lib
    }

    /// The library of an open project.
    pub fn of_project(project: &Project, overlay: &BTreeMap<String, String>) -> Library {
        let roots: Vec<(String, PathBuf)> = project
            .asset_roots()
            .into_iter()
            .filter(|r| r.only.is_none() && r.package.is_none())
            .map(|r| (r.name, r.path))
            .collect();
        let mut code: Vec<PathBuf> = roots.iter().map(|(_, p)| p.clone()).collect();
        code.push(project.root().join("src"));
        code.push(project.scripts_root());
        code.sort();
        code.dedup();
        Library::scan(&roots, &code, overlay)
    }

    pub fn in_section(&self, section: Section) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| e.kind.section() == section)
            .collect()
    }

    pub fn entry(&self, rel: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.rel == rel)
    }

    pub fn bank(&self, id: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| e.kind == Kind::Bank && e.id == id)
    }

    pub fn used_by(&self, bank: &str) -> Vec<&UsedBy> {
        self.used
            .get(bank)
            .map(|s| s.iter().collect())
            .unwrap_or_default()
    }

    /// The banks the files of `file` (a sound file) are played by.
    pub fn banks_playing(&self, file: &str) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| e.kind == Kind::Bank && e.files.iter().any(|f| f == file))
            .collect()
    }

    /// Banks nothing names (neither data, a creature, nor code).
    pub fn unused_banks(&self) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| e.kind == Kind::Bank && !self.used.contains_key(&e.id))
            .collect()
    }

    /// The creature voices: every `creature.<voice>.<call>` bank grouped by voice.
    pub fn voices(&self) -> Vec<Voice> {
        let mut by: BTreeMap<String, Voice> = BTreeMap::new();
        for e in self.entries.iter().filter(|e| e.kind == Kind::Bank) {
            let Some(rest) = e.id.strip_prefix("creature.") else {
                continue;
            };
            let Some((voice, call)) = rest.split_once('.') else {
                continue;
            };
            let v = by.entry(voice.to_string()).or_insert_with(|| Voice {
                name: voice.to_string(),
                calls: vec![None; CALLS.len()],
                marks: Vec::new(),
            });
            match CALLS.iter().position(|c| *c == call) {
                Some(i) => v.calls[i] = Some(e.id.clone()),
                None => v.marks.push(e.id.clone()),
            }
        }
        by.into_values().collect()
    }
}

/// The voice a creature file names (`sound: (material: .., voice: "wolf")`).
fn voice_of(raw: &str) -> Option<String> {
    let after = raw.split("voice:").nth(1)?;
    let after = after.trim_start().strip_prefix('"')?;
    let name = after.split('"').next()?;
    (!name.is_empty() && !raw.contains("SoundBank")).then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn bank(id: &str, file: &str, channel: &str) -> String {
        format!(
            "(version: 1, type: \"SoundBank\", parent: None, values: (id: \"{id}\", channel: {channel}, variations: [(file: \"{file}\")], looping: false))"
        )
    }

    #[test]
    fn the_library_groups_files_and_says_who_uses_a_bank() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("assets");
        write(
            &root,
            "data/s/a.sound.data.ron",
            &bank("fight.swing", "audio/a.wav", "Impacts"),
        );
        write(
            &root,
            "data/s/b.sound.data.ron",
            &bank("creature.wolf.hurt", "audio/b.ogg", "Voices"),
        );
        write(
            &root,
            "data/s/c.sound.data.ron",
            &bank("creature.wolf.howl", "audio/c.wav", "Voices"),
        );
        write(
            &root,
            "data/s/lone.sound.data.ron",
            &bank("lonely", "audio/l.wav", "Sfx"),
        );
        write(
            &root,
            "data/s/forest.ambience.data.ron",
            "(version: 1, type: \"Ambience\", parent: None, values: (name: \"forest\", beds: [(bank: \"fight.swing\")]))",
        );
        write(
            &root,
            "data/c/wolf.data.ron",
            "(version: 1, type: \"Creature\", parent: None, values: (sound: (material: \"flesh\", voice: \"wolf\")))",
        );
        write(&root, "audio/a.wav", "");
        write(&root, "audio/b.ogg", "");
        let code = dir.path().join("src");
        write(&code, "main.rs", "fn main() { play(\"lonely\"); }");
        write(
            &root,
            "scripts/x.gobo",
            "fn f() { sound::play(\"fight.swing\") }",
        );
        let lib = Library::scan(
            &[("assets".into(), root.clone())],
            &[code, root.join("scripts")],
            &BTreeMap::new(),
        );
        assert_eq!(lib.in_section(Section::Banks).len(), 4);
        assert_eq!(lib.in_section(Section::Ambience).len(), 1);
        assert_eq!(lib.audio, vec!["audio/a.wav", "audio/b.ogg"]);
        let b = lib.bank("fight.swing").unwrap();
        assert_eq!(b.summary, "Impacts · 1 file");
        let by: Vec<String> = lib
            .used_by("fight.swing")
            .iter()
            .map(|u| format!("{:?}:{}", u.kind, u.who))
            .collect();
        assert_eq!(by, vec!["Data(Ambience):forest", "Script:x.gobo"]);
        assert_eq!(
            lib.used_by("creature.wolf.hurt")[0].kind,
            UsedKind::Creature
        );
        assert_eq!(lib.used_by("lonely")[0].kind, UsedKind::Code);
        assert!(lib.unused_banks().is_empty());
        let voices = lib.voices();
        assert_eq!(voices.len(), 1);
        assert_eq!(voices[0].calls[4].as_deref(), Some("creature.wolf.hurt"));
        assert_eq!(voices[0].marks, vec!["creature.wolf.howl"]);
        assert_eq!(lib.banks_playing("audio/a.wav")[0].id, "fight.swing");
    }

    #[test]
    fn an_open_document_overrides_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("assets");
        write(
            &root,
            "a.sound.data.ron",
            &bank("one", "audio/a.wav", "Sfx"),
        );
        let mut overlay = BTreeMap::new();
        overlay.insert(
            "assets/a.sound.data.ron".to_string(),
            bank("renamed", "audio/a.wav", "Sfx"),
        );
        overlay.insert(
            "assets/new.sound.data.ron".to_string(),
            bank("fresh", "audio/n.wav", "Sfx"),
        );
        let lib = Library::scan(&[("assets".into(), root)], &[], &overlay);
        assert!(
            lib.bank("renamed").is_some()
                && lib.bank("one").is_none()
                && lib.bank("fresh").is_some()
        );
        assert_eq!(lib.unused_banks().len(), 2);
        assert_eq!(
            lib.bank("fresh").unwrap().doc(),
            "assets/new.sound.data.ron"
        );
    }
}
