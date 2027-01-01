//! The audio rules of `prism check` (prism.sound, S2): the sound banks of a project (`*.sound.data.ron`) and the sound files they play.
//!
//! | code | severity | what |
//! |---|---|---|
//! | `sound/unreadable` | error | a bank file that does not read |
//! | `sound/bank-id` | error | a bank without an id, or two banks with the same id |
//! | `sound/no-variations` | error | a bank with no file to play |
//! | `sound/file-missing` | error | a bank names a file that is not there |
//! | `sound/not-a-wav` | error | a sound file that is not a PCM or float WAV the engine can decode |
//! | `sound/stereo-in-3d` | warning | a stereo file in a bank of the world (a sound with a place wants a mono source) |
//! | `sound/too-hot` | warning | a file whose peak is above -1 dBFS |
//! | `sound/not-in-sources` | warning | a file of `audio/` that `fontes.toml` does not list (where it came from and its licence) |
//! | `sound/source-licence` | error | a source of `fontes.toml` that is not CC0 or one of our own |
//! | `sound/source-missing-file` | warning | `fontes.toml` lists a file that is not there |
//! | `sound/unused-file` | info | a file of `audio/` that no bank plays |
//! | `sound/ambience-bank` | error | an ambience whose bed or spot names a bank that is not there, a bed that is not a loop, or a spot that is one |
//! | `sound/ambience-place` | error | an ambience that asks for a place (`places`) no `Space` has |
//! | `sound/space-twice` | error | a zone or a building that two spaces both claim |
//! | `sound/surface-bank` | error | a ground (`Surface`) with no step bank, or one that names a bank that is not there |
//! | `sound/space-floor` | error | a space whose `floor` is not a ground |
//! | `sound/class-bank` | error | a sound class (impacts by matter) whose strike, body, ring, rub or mark bank is not there, or that has no voice at all |
//! | `sound/class-matter` | error | a matter listed in two sound classes |
//! | `sound/footwear-bank` | error | footwear whose `clink` names a bank that is not there |
//! | `sound/music-file` | error | a music stem that is not a `.stem.ogg` that is there and begins like an OGG |
//! | `sound/music-bars` | error | the bars of a piece that do not grow, or leave its length |
//! | `sound/music-layer` | error | a layer that names a stem the piece has not, or a piece with no stems |
//! | `sound/music-source` | warning | a music stem that `fontes.toml` does not list |
//! | `sound/score-piece` | error | a state of a score or a stinger that plays a piece that is not there (a stinger also has to be one stem, not a loop), or a state whose `next` is not a state |
//! | `sound/creature-voice` | error | a creature whose `sound: (voice: ..)` has no `creature.<voice>.hurt` or `creature.<voice>.die` bank (the other calls and the marks are optional) |
//!
//! It reads the data with `ron` as plain values, so that the Studio's core does not need the game's crates.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ron::Value;

use crate::check::{CheckReport, Problem, Severity};
use crate::project::Project;

/// The channels that sound in the world: a source of these wants to be mono.
const WORLD_CHANNELS: [&str; 6] = ["Impacts", "Steps", "Voices", "Craft", "Beds", "Spots"];
/// The loudest a file may be.
const PEAK_LIMIT_DB: f32 = -1.0;

fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    match value {
        Value::Map(map) => map
            .iter()
            .find(|(k, _)| matches!(k, Value::String(s) if s == name))
            .map(|(_, v)| v),
        _ => None,
    }
}

fn text(value: &Value) -> Option<&str> {
    match value {
        Value::String(s) => Some(s),
        _ => None,
    }
}

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Seq(list) => list,
        _ => &[],
    }
}

/// The word after `channel:` in the text of a bank (`Impacts`): a plain `ron::Value` does not keep the name of a unit variant.
fn channel_of(raw: &str) -> Option<String> {
    let rest = raw.split("channel:").nth(1)?;
    let word: String = rest
        .trim_start()
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!word.is_empty()).then_some(word)
}

fn variations_files(list: Option<&Value>) -> Vec<String> {
    list.map(|l| {
        items(l)
            .iter()
            .filter_map(|v| field(v, "file").and_then(text).map(String::from))
            .collect()
    })
    .unwrap_or_default()
}

/// What a WAV file says of itself and of its level.
#[derive(Debug, Clone, PartialEq)]
pub struct WavInfo {
    pub channels: u16,
    pub rate: u32,
    pub seconds: f32,
    pub peak_db: f32,
}

/// Reads a PCM (16, 24, 32 bit) or float (32 bit) WAV: its format and its peak. `None` when it is not one.
pub fn read_wav(bytes: &[u8]) -> Option<WavInfo> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let (mut format, mut channels, mut rate, mut bits) = (0u16, 0u16, 0u32, 0u16);
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
        let body = &bytes[at + 8..(at + 8 + size).min(bytes.len())];
        match id {
            b"fmt " if body.len() >= 16 => {
                format = u16::from_le_bytes(body[0..2].try_into().ok()?);
                channels = u16::from_le_bytes(body[2..4].try_into().ok()?);
                rate = u32::from_le_bytes(body[4..8].try_into().ok()?);
                bits = u16::from_le_bytes(body[14..16].try_into().ok()?);
                if format == 0xFFFE && body.len() >= 26 {
                    format = u16::from_le_bytes(body[24..26].try_into().ok()?);
                }
            }
            b"data" => {
                let mut peak = 0f32;
                let step = (bits / 8) as usize;
                if channels == 0 || rate == 0 || step == 0 {
                    return None;
                }
                let sample = |c: &[u8]| -> Option<f32> {
                    Some(match (format, bits) {
                        (1, 16) => i16::from_le_bytes(c.try_into().ok()?) as f32 / 32768.0,
                        (1, 24) => {
                            i32::from_le_bytes([0, c[0], c[1], c[2]]) as f32 / 2_147_483_648.0
                        }
                        (1, 32) => i32::from_le_bytes(c.try_into().ok()?) as f32 / 2_147_483_648.0,
                        (3, 32) => f32::from_le_bytes(c.try_into().ok()?),
                        _ => return None,
                    })
                };
                for c in body.chunks_exact(step) {
                    peak = peak.max(sample(c)?.abs());
                }
                let frames = body.len() / step / channels as usize;
                let peak_db = if peak <= 0.0 {
                    f32::NEG_INFINITY
                } else {
                    20.0 * peak.log10()
                };
                return Some(WavInfo {
                    channels,
                    rate,
                    seconds: frames as f32 / rate as f32,
                    peak_db,
                });
            }
            _ => {}
        }
        at += 8 + size + (size & 1);
    }
    None
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = read.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// The sound classes: the banks they name are there, they have a voice, and no matter is in two of them.
fn check_classes(
    root: &Path,
    files: &[PathBuf],
    ids: &BTreeMap<String, String>,
    report: &mut CheckReport,
) {
    let mut owner: BTreeMap<String, String> = BTreeMap::new();
    for f in files
        .iter()
        .filter(|f| f.to_string_lossy().ends_with(".class.data.ron"))
    {
        let shown = f
            .strip_prefix(root)
            .unwrap_or(f)
            .to_string_lossy()
            .replace('\\', "/");
        let Ok(raw) = std::fs::read_to_string(f) else {
            continue;
        };
        let value: Value = match ron::from_str(&raw) {
            Ok(v) => v,
            Err(e) => {
                report.problems.push(
                    Problem::new(Severity::Error, "sound/unreadable", e.code.to_string()).at(
                        &shown,
                        Some(e.span.start.line),
                        Some(e.span.start.col),
                    ),
                );
                continue;
            }
        };
        let Some(class) = field(&value, "values") else {
            continue;
        };
        let id = field(class, "id").and_then(text).unwrap_or("").to_string();
        let bank = |name: &str| field(class, name).and_then(text).unwrap_or("").to_string();
        if bank("strike").is_empty() && bank("body").is_empty() {
            report.problems.push(
                Problem::new(
                    Severity::Error,
                    "sound/class-bank",
                    format!("the class `{id}` has neither a strike nor a body bank"),
                )
                .at(&shown, None, None),
            );
        }
        let mut named: Vec<(String, String)> = ["strike", "body", "ring", "rub"]
            .iter()
            .map(|n| ((*n).to_string(), bank(n)))
            .collect();
        for pair in field(class, "marks").map(items).unwrap_or(&[]) {
            if let [Value::String(mark), Value::String(b)] = items(pair) {
                named.push((format!("mark `{mark}`"), b.clone()));
            }
        }
        for (what, b) in named.into_iter().filter(|(_, b)| !b.is_empty()) {
            if !ids.contains_key(&b) {
                report.problems.push(
                    Problem::new(
                        Severity::Error,
                        "sound/class-bank",
                        format!("the class `{id}`: its {what} bank `{b}` is not there"),
                    )
                    .at(&shown, None, None),
                );
            }
        }
        for matter in field(class, "matters")
            .map(items)
            .unwrap_or(&[])
            .iter()
            .filter_map(text)
        {
            if let Some(other) = owner
                .insert(matter.to_string(), id.clone())
                .filter(|o| *o != id)
            {
                report.problems.push(
                    Problem::new(
                        Severity::Error,
                        "sound/class-matter",
                        format!("the matter `{matter}` is in the classes `{other}` and `{id}`"),
                    )
                    .at(&shown, None, None),
                );
            }
        }
    }
}

/// The voices of the creatures: a creature file that names a voice (`sound: (voice: "boar")`) has at least the cry of pain and the death, `creature.<voice>.hurt` and `.die`.
fn check_voices(
    root: &Path,
    files: &[PathBuf],
    ids: &BTreeMap<String, String>,
    report: &mut CheckReport,
) {
    for f in files.iter().filter(|f| {
        f.to_string_lossy().ends_with(".data.ron")
            && !f.to_string_lossy().ends_with(".sound.data.ron")
    }) {
        let Ok(raw) = std::fs::read_to_string(f) else {
            continue;
        };
        if !raw.contains("voice:") {
            continue;
        }
        let Ok(value) = ron::from_str::<Value>(&raw) else {
            continue;
        };
        if field(&value, "type").and_then(text) != Some("Creature") {
            continue;
        }
        let Some(voice) = field(&value, "values")
            .and_then(|v| field(v, "sound"))
            .and_then(|s| field(s, "voice"))
            .and_then(text)
            .filter(|v| !v.is_empty())
        else {
            continue;
        };
        let shown = f
            .strip_prefix(root)
            .unwrap_or(f)
            .to_string_lossy()
            .replace('\\', "/");
        for call in ["hurt", "die"] {
            let bank = format!("creature.{voice}.{call}");
            if !ids.contains_key(&bank) {
                report.problems.push(Problem::new(Severity::Error, "sound/creature-voice", format!("the creature speaks with the voice `{voice}`, and the bank `{bank}` is not there")).at(&shown, None, None));
            }
        }
    }
}

/// The audio rules over a project.
/// The ambiences and the spaces: the banks they name are there and are of the right kind, the places they ask for exist, and no zone or building is in two spaces.
fn check_ambience(
    root: &Path,
    files: &[PathBuf],
    loops: &BTreeMap<String, bool>,
    report: &mut CheckReport,
) {
    let shown = |f: &Path| {
        f.strip_prefix(root)
            .unwrap_or(f)
            .to_string_lossy()
            .replace('\\', "/")
    };
    let read = |f: &Path, report: &mut CheckReport| -> Option<Value> {
        let raw = std::fs::read_to_string(f).ok()?;
        match ron::from_str::<Value>(&raw) {
            Ok(v) => field(&v, "values").cloned(),
            Err(e) => {
                report.problems.push(
                    Problem::new(Severity::Error, "sound/unreadable", e.code.to_string()).at(
                        &shown(f),
                        Some(e.span.start.line),
                        Some(e.span.start.col),
                    ),
                );
                None
            }
        }
    };
    let ends = |f: &&PathBuf, tail: &str| f.to_string_lossy().ends_with(tail);
    let mut spaces: BTreeSet<String> = BTreeSet::new();
    let mut floors: Vec<(String, String, String)> = Vec::new();
    let mut claimed: BTreeMap<(&'static str, String), String> = BTreeMap::new();
    for f in files.iter().filter(|f| ends(f, ".space.data.ron")) {
        let Some(space) = read(f, report) else {
            continue;
        };
        let id = field(&space, "id").and_then(text).unwrap_or("").to_string();
        spaces.insert(id.clone());
        if let Some(floor) = field(&space, "floor")
            .and_then(text)
            .filter(|f| !f.is_empty())
        {
            floors.push((id.clone(), floor.to_string(), shown(f)));
        }
        for (kind, name) in [("zones", "zone"), ("buildings", "building")] {
            for item in field(&space, kind).map(items).unwrap_or(&[]) {
                let Some(what) = text(item) else { continue };
                if let Some(other) = claimed.insert((name, what.to_string()), id.clone()) {
                    report.problems.push(
                        Problem::new(
                            Severity::Error,
                            "sound/space-twice",
                            format!("the {name} `{what}` is in two spaces: `{other}` and `{id}`"),
                        )
                        .at(&shown(f), None, None),
                    );
                }
            }
        }
    }
    // the grounds: every bank a ground names is there, and the floor of a space is one of them
    let mut grounds: BTreeSet<String> = BTreeSet::new();
    for f in files.iter().filter(|f| ends(f, ".surface.data.ron")) {
        let Some(surface) = read(f, report) else {
            continue;
        };
        let id = field(&surface, "id")
            .and_then(text)
            .unwrap_or("")
            .to_string();
        grounds.insert(id.clone());
        let file = shown(f);
        if field(&surface, "step")
            .and_then(text)
            .is_none_or(str::is_empty)
        {
            report.problems.push(
                Problem::new(
                    Severity::Error,
                    "sound/surface-bank",
                    format!("the ground `{id}` has no `step` bank"),
                )
                .at(&file, None, None),
            );
        }
        for name in [
            "step", "run", "drag", "land", "wet_step", "wet_run", "wet_land",
        ] {
            if let Some(bank) = field(&surface, name)
                .and_then(text)
                .filter(|b| !b.is_empty())
                && !loops.contains_key(bank)
            {
                report.problems.push(Problem::new(Severity::Error, "sound/surface-bank", format!("the ground `{id}`: its `{name}` is the bank `{bank}`, which is not there")).at(&file, None, None));
            }
        }
    }
    for (space, floor, file) in &floors {
        if !grounds.contains(floor) {
            report.problems.push(
                Problem::new(
                    Severity::Error,
                    "sound/space-floor",
                    format!("the floor of `{space}` is `{floor}`, and no ground has that id"),
                )
                .at(file, None, None),
            );
        }
    }
    for f in files.iter().filter(|f| ends(f, ".footwear.data.ron")) {
        let Some(shoe) = read(f, report) else {
            continue;
        };
        if let Some(bank) = field(&shoe, "clink")
            .and_then(text)
            .filter(|b| !b.is_empty())
            && !loops.contains_key(bank)
        {
            let id = field(&shoe, "id").and_then(text).unwrap_or("");
            report.problems.push(
                Problem::new(
                    Severity::Error,
                    "sound/footwear-bank",
                    format!(
                        "the footwear `{id}`: its `clink` is the bank `{bank}`, which is not there"
                    ),
                )
                .at(&shown(f), None, None),
            );
        }
    }
    for f in files.iter().filter(|f| ends(f, ".ambience.data.ron")) {
        let Some(a) = read(f, report) else { continue };
        let id = field(&a, "id").and_then(text).unwrap_or("").to_string();
        let file = shown(f);
        let mut push = |code: &str, message: String| {
            report
                .problems
                .push(Problem::new(Severity::Error, code, message).at(&file, None, None))
        };
        for place in field(&a, "when")
            .and_then(|w| field(w, "places"))
            .map(items)
            .unwrap_or(&[])
        {
            if let Some(p) = text(place)
                && !spaces.contains(p)
            {
                push(
                    "sound/ambience-place",
                    format!("`{id}` asks for the place `{p}`, and no space has that id"),
                );
            }
        }
        for (list, want_loop, what) in [("beds", true, "bed"), ("spots", false, "spot")] {
            for item in field(&a, list).map(items).unwrap_or(&[]) {
                let Some(bank) = field(item, "bank").and_then(text) else {
                    continue;
                };
                match loops.get(bank) {
                    None => push(
                        "sound/ambience-bank",
                        format!("`{id}`: its {what} names the bank `{bank}`, which is not there"),
                    ),
                    Some(l) if *l != want_loop => push(
                        "sound/ambience-bank",
                        format!(
                            "`{id}`: its {what} `{bank}` {}",
                            if want_loop {
                                "is not a loop (`looping: true`)"
                            } else {
                                "is a loop (a spot is a single sound)"
                            }
                        ),
                    ),
                    Some(_) => {}
                }
            }
        }
    }
}

/// The music: the pieces (`*.music.data.ron`) and the scores (`*.score.data.ron`).
fn check_music(root: &Path, files: &[PathBuf], report: &mut CheckReport) {
    let shown = |f: &Path| {
        f.strip_prefix(root)
            .unwrap_or(f)
            .to_string_lossy()
            .replace('\\', "/")
    };
    let read = |f: &Path, report: &mut CheckReport| -> Option<Value> {
        let raw = std::fs::read_to_string(f).ok()?;
        match ron::from_str::<Value>(&raw) {
            Ok(v) => field(&v, "values").cloned(),
            Err(e) => {
                report.problems.push(
                    Problem::new(Severity::Error, "sound/unreadable", e.code.to_string()).at(
                        &shown(f),
                        Some(e.span.start.line),
                        Some(e.span.start.col),
                    ),
                );
                None
            }
        }
    };
    let number = |v: &Value| -> Option<f64> {
        match v {
            Value::Number(n) => Some(n.into_f64()),
            _ => None,
        }
    };
    let sources = std::fs::read_to_string(root.join("audio/fontes.toml")).unwrap_or_default();
    // piece id -> (is a loop, how many stems)
    let mut pieces: BTreeMap<String, (bool, usize)> = BTreeMap::new();
    let mut pending: Vec<(PathBuf, Value)> = Vec::new();
    for f in files
        .iter()
        .filter(|f| f.to_string_lossy().ends_with(".music.data.ron"))
    {
        let Some(m) = read(f, report) else { continue };
        let id = field(&m, "id").and_then(text).unwrap_or("").to_string();
        let looped = field(&m, "loops").is_some_and(|l| matches!(l, Value::Bool(true)));
        let stems = field(&m, "stems").map(items).unwrap_or(&[]);
        pieces.insert(id.clone(), (looped, stems.len()));
        pending.push((f.clone(), m));
    }
    for (f, m) in &pending {
        let id = field(m, "id").and_then(text).unwrap_or("");
        let file = shown(f);
        let mut push = |sev: Severity, code: &str, message: String| {
            report
                .problems
                .push(Problem::new(sev, code, message).at(&file, None, None))
        };
        let stems = field(m, "stems").map(items).unwrap_or(&[]);
        if stems.is_empty() {
            push(
                Severity::Error,
                "sound/music-layer",
                format!("`{id}` has no stems"),
            );
        }
        let mut names = BTreeSet::new();
        for s in stems {
            let sid = field(s, "id").and_then(text).unwrap_or("");
            names.insert(sid.to_string());
            let path = field(s, "file").and_then(text).unwrap_or("");
            if !path.ends_with(".stem.ogg") {
                push(
                    Severity::Error,
                    "sound/music-file",
                    format!(
                        "`{id}`: the stem `{sid}` is `{path}`: a stem is streamed, so its name ends in `.stem.ogg`"
                    ),
                );
                continue;
            }
            match std::fs::read(root.join(path)) {
                Err(_) => push(
                    Severity::Error,
                    "sound/music-file",
                    format!("`{id}`: the stem `{sid}` is `{path}`, which is not there"),
                ),
                Ok(bytes) if !bytes.starts_with(b"OggS") => push(
                    Severity::Error,
                    "sound/music-file",
                    format!("`{id}`: `{path}` is not an OGG file"),
                ),
                Ok(_) => {
                    if !sources.contains(&format!("path = \"{path}\"")) {
                        push(
                            Severity::Warning,
                            "sound/music-source",
                            format!(
                                "`{path}` is not in fontes.toml: where it came from and its licence are not written down"
                            ),
                        );
                    }
                }
            }
        }
        let length = field(m, "length").and_then(number).unwrap_or(0.0);
        let bars: Vec<f64> = field(m, "bars")
            .map(items)
            .unwrap_or(&[])
            .iter()
            .filter_map(number)
            .collect();
        if bars.windows(2).any(|w| w[0] >= w[1])
            || bars.iter().any(|b| *b < 0.0 || *b >= length.max(0.001))
        {
            push(
                Severity::Error,
                "sound/music-bars",
                format!("`{id}`: the bars must grow and stay inside the length ({length} s)"),
            );
        }
        for layer in field(m, "layers").map(items).unwrap_or(&[]) {
            let stem = field(layer, "stem").and_then(text).unwrap_or("");
            if !names.contains(stem) {
                push(
                    Severity::Error,
                    "sound/music-layer",
                    format!("`{id}`: a layer names the stem `{stem}`, which the piece has not"),
                );
            }
        }
    }
    for f in files
        .iter()
        .filter(|f| f.to_string_lossy().ends_with(".score.data.ron"))
    {
        let Some(score) = read(f, report) else {
            continue;
        };
        let id = field(&score, "id").and_then(text).unwrap_or("");
        let file = shown(f);
        let mut push = |message: String| {
            report.problems.push(
                Problem::new(Severity::Error, "sound/score-piece", message).at(&file, None, None),
            )
        };
        let states = field(&score, "states").map(items).unwrap_or(&[]);
        let state_ids: BTreeSet<&str> = states
            .iter()
            .filter_map(|s| field(s, "id").and_then(text))
            .collect();
        for s in states {
            let sid = field(s, "id").and_then(text).unwrap_or("");
            let piece = field(s, "piece").and_then(text).unwrap_or("");
            if !piece.is_empty() && !pieces.contains_key(piece) {
                push(format!(
                    "`{id}`: the state `{sid}` plays `{piece}`, and there is no such piece"
                ));
            }
            let next = field(s, "next").and_then(text).unwrap_or("");
            if !next.is_empty() && !state_ids.contains(next) {
                push(format!(
                    "`{id}`: the state `{sid}` goes on to `{next}`, which is not a state of the score"
                ));
            }
        }
        for g in field(&score, "stingers").map(items).unwrap_or(&[]) {
            let gid = field(g, "id").and_then(text).unwrap_or("");
            let piece = field(g, "piece").and_then(text).unwrap_or("");
            match pieces.get(piece) {
                None => push(format!(
                    "`{id}`: the stinger `{gid}` plays `{piece}`, and there is no such piece"
                )),
                Some((looped, stems)) if *looped || *stems != 1 => push(format!(
                    "`{id}`: the stinger `{gid}` plays `{piece}`, which is a loop or has more than one stem: a stinger is one stem that plays once"
                )),
                Some(_) => {}
            }
        }
    }
}

pub fn check_sound(project: &Project, report: &mut CheckReport) {
    let relative = |root: &Path, file: &Path| {
        file.strip_prefix(root)
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/")
    };
    for root in project.asset_roots() {
        // a root that mounts only one folder of the project (`scripts`) or a package's own assets is not where the game's sounds live
        if root.only.is_some() || root.package.is_some() {
            continue;
        }
        let mut files = Vec::new();
        walk(&root.path, &mut files);
        let banks: Vec<&PathBuf> = files
            .iter()
            .filter(|f| f.to_string_lossy().ends_with(".sound.data.ron"))
            .collect();
        let sources = root.path.join("audio/fontes.toml");
        let audio: Vec<&PathBuf> = files
            .iter()
            .filter(|f| {
                f.starts_with(root.path.join("audio")) && f.extension().is_some_and(|e| e == "wav")
            })
            .collect();
        if banks.is_empty() && !sources.exists() {
            continue;
        }
        let mut ids: BTreeMap<String, String> = BTreeMap::new();
        // bank id -> whether it loops (a bed has to, a spot must not)
        let mut loops: BTreeMap<String, bool> = BTreeMap::new();
        let mut used: BTreeSet<String> = BTreeSet::new();
        // (file as the bank names it, whether a bank of the world plays it, the bank file)
        let mut played: Vec<(String, bool, String)> = Vec::new();
        for path in &banks {
            let shown = relative(&root.path, path);
            let raw = match std::fs::read_to_string(path) {
                Ok(t) => t,
                Err(e) => {
                    report.problems.push(
                        Problem::new(Severity::Error, "sound/unreadable", e.to_string())
                            .at(&shown, None, None),
                    );
                    continue;
                }
            };
            let value: Value =
                match ron::from_str(&raw) {
                    Ok(v) => v,
                    Err(e) => {
                        let (line, column) = (e.span.start.line, e.span.start.col);
                        report.problems.push(
                            Problem::new(Severity::Error, "sound/unreadable", e.code.to_string())
                                .at(&shown, Some(line), Some(column)),
                        );
                        continue;
                    }
                };
            let Some(bank) = field(&value, "values") else {
                continue;
            };
            let id = field(bank, "id").and_then(text).unwrap_or("").to_string();
            if id.is_empty() {
                report.problems.push(
                    Problem::new(Severity::Error, "sound/bank-id", "a sound bank needs an id")
                        .at(&shown, None, None),
                );
            } else if let Some(other) = ids.insert(id.clone(), shown.clone()) {
                report.problems.push(
                    Problem::new(
                        Severity::Error,
                        "sound/bank-id",
                        format!("the bank `{id}` is also in {other}"),
                    )
                    .at(&shown, None, None),
                );
            }
            loops.insert(
                id.clone(),
                field(bank, "looping").is_some_and(|l| matches!(l, Value::Bool(true))),
            );
            let main = variations_files(field(bank, "variations"));
            if main.is_empty() {
                report.problems.push(
                    Problem::new(
                        Severity::Error,
                        "sound/no-variations",
                        format!("the bank `{id}` has no file to play"),
                    )
                    .at(&shown, None, None),
                );
            }
            let in_world = channel_of(&raw).is_some_and(|c| WORLD_CHANNELS.contains(&c.as_str()))
                || field(bank, "spatial").is_some_and(|s| matches!(s, Value::Option(Some(_))));
            let mut every = main;
            if let Some(layers) = field(bank, "layers") {
                for layer in items(layers) {
                    every.extend(variations_files(field(layer, "variations")));
                }
            }
            for file in every {
                used.insert(file.clone());
                played.push((file, in_world, shown.clone()));
            }
        }
        check_ambience(&root.path, &files, &loops, report);
        check_music(&root.path, &files, report);
        check_classes(&root.path, &files, &ids, report);
        check_voices(&root.path, &files, &ids, report);
        // the files: there, readable, mono where they are placed, not too hot
        let mut checked: BTreeSet<String> = BTreeSet::new();
        for (file, in_world, bank) in &played {
            let full = root.path.join(file);
            if !full.exists() {
                report.problems.push(
                    Problem::new(
                        Severity::Error,
                        "sound/file-missing",
                        format!("it plays `{file}`, which is not in {}", root.name),
                    )
                    .at(bank, None, None),
                );
                continue;
            }
            if !checked.insert(file.clone()) && !*in_world {
                continue;
            }
            let Ok(bytes) = std::fs::read(&full) else {
                continue;
            };
            match read_wav(&bytes) {
                None => {
                    report.problems.push(
                        Problem::new(
                            Severity::Error,
                            "sound/not-a-wav",
                            "it is not a PCM or float WAV the engine can read",
                        )
                        .at(file, None, None),
                    );
                }
                Some(info) => {
                    if *in_world && info.channels > 1 {
                        let message = format!(
                            "`{file}` is stereo and a bank of the world plays it (`{bank}`): a sound with a place wants a mono source"
                        );
                        if !report.problems.iter().any(|p| {
                            p.code == "sound/stereo-in-3d"
                                && p.file.as_deref() == Some(file.as_str())
                        }) {
                            report.problems.push(
                                Problem::new(Severity::Warning, "sound/stereo-in-3d", message)
                                    .at(file, None, None),
                            );
                        }
                    }
                    if info.peak_db > PEAK_LIMIT_DB
                        && !report.problems.iter().any(|p| {
                            p.code == "sound/too-hot" && p.file.as_deref() == Some(file.as_str())
                        })
                    {
                        report.problems.push(
                            Problem::new(
                                Severity::Warning,
                                "sound/too-hot",
                                format!(
                                    "its peak is {:.1} dBFS, above {PEAK_LIMIT_DB} dBFS",
                                    info.peak_db
                                ),
                            )
                            .at(file, None, None),
                        );
                    }
                }
            }
        }
        // the sources list
        let mut listed: BTreeSet<String> = BTreeSet::new();
        if sources.exists() {
            let shown = relative(&root.path, &sources);
            match std::fs::read_to_string(&sources)
                .map_err(|e| e.to_string())
                .and_then(|t| {
                    t.parse::<toml_edit::DocumentMut>()
                        .map_err(|e| e.to_string())
                }) {
                Err(e) => report.problems.push(
                    Problem::new(Severity::Error, "sound/unreadable", e).at(&shown, None, None),
                ),
                Ok(doc) => {
                    if let Some(files) = doc.get("file").and_then(|f| f.as_array_of_tables()) {
                        for table in files {
                            if let Some(path) = table.get("path").and_then(|p| p.as_str()) {
                                listed.insert(path.to_string());
                                if !root.path.join(path).exists() {
                                    report.problems.push(
                                        Problem::new(
                                            Severity::Warning,
                                            "sound/source-missing-file",
                                            format!("it lists `{path}`, which is not there"),
                                        )
                                        .at(&shown, None, None),
                                    );
                                }
                            }
                        }
                    }
                    if let Some(recordings) =
                        doc.get("recording").and_then(|f| f.as_array_of_tables())
                    {
                        for table in recordings {
                            let licence =
                                table.get("licence").and_then(|l| l.as_str()).unwrap_or("");
                            let id = table.get("id").and_then(|l| l.as_str()).unwrap_or("?");
                            if licence != "CC0-1.0" {
                                report.problems.push(Problem::new(Severity::Error, "sound/source-licence", format!("the recording {id} is `{licence}`: only CC0-1.0 comes in")).at(&shown, None, None));
                            }
                        }
                    }
                }
            }
            for path in &audio {
                let rel = relative(&root.path, path);
                if !listed.contains(&rel) {
                    report.problems.push(Problem::new(Severity::Warning, "sound/not-in-sources", "it is not in fontes.toml: where it came from and its licence are not written down").at(&rel, None, None));
                }
            }
        }
        if !banks.is_empty() {
            for path in &audio {
                let rel = relative(&root.path, path);
                if !used.contains(&rel) {
                    report.problems.push(
                        Problem::new(Severity::Info, "sound/unused-file", "no bank plays it")
                            .at(&rel, None, None),
                    );
                }
            }
        }
    }
}
