//! The audio rules of `prism check`: sound banks and the files they play, on a real project folder.

use std::fs;
use std::path::Path;

use prism_studio_core::check::{CheckReport, Severity};
use prism_studio_core::check_sound::{check_sound, read_wav};
use prism_studio_core::project::Project;

/// A PCM 16-bit WAV: `channels`, `peak` (0 to 1) as the level of a square wave.
fn wav(channels: u16, peak: f32) -> Vec<u8> {
    let frames = 480usize;
    let mut data = Vec::new();
    for i in 0..frames {
        let v = if i % 2 == 0 { peak } else { -peak };
        for _ in 0..channels {
            data.extend_from_slice(&((v * 32767.0) as i16).to_le_bytes());
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&48000u32.to_le_bytes());
    out.extend_from_slice(&(48000 * 2 * channels as u32).to_le_bytes());
    out.extend_from_slice(&(2 * channels).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    out
}

fn bank(id: &str, channel: &str, files: &[&str]) -> String {
    let variations: Vec<String> = files.iter().map(|f| format!("(file: \"{f}\")")).collect();
    format!(
        "(\n    version: 1,\n    type: \"SoundBank\",\n    values: (\n        id: \"{id}\",\n        channel: {channel},\n        variations: [{}],\n    ),\n)\n",
        variations.join(", ")
    )
}

fn project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("assets/audio")).unwrap();
    fs::create_dir_all(dir.join("assets/data/sound")).unwrap();
    fs::write(
        dir.join("Prism.toml"),
        "format = 1\n[project]\nname = \"demo\"\nprism = \"0.9\"\nbevy = \"0.20\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n",
    )
    .unwrap();
    fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
}

fn run(dir: &Path) -> CheckReport {
    let project = Project::open(dir).unwrap();
    let mut report = CheckReport::default();
    check_sound(&project, &mut report);
    report
}

fn codes(report: &CheckReport) -> Vec<String> {
    let mut v: Vec<String> = report
        .problems
        .iter()
        .map(|p| format!("{}:{}", p.code, p.file.clone().unwrap_or_default()))
        .collect();
    v.sort();
    v
}

const SOURCES: &str = "version = 1\n[[recording]]\nid = \"1\"\nlicence = \"CC0-1.0\"\n[[file]]\npath = \"audio/ok.wav\"\norigin = \"synthesis\"\ntool = \"x\"\n";

#[test]
fn a_whole_set_of_banks_has_no_problem() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    fs::write(root.join("assets/audio/ok.wav"), wav(1, 0.5)).unwrap();
    fs::write(root.join("assets/audio/fontes.toml"), SOURCES).unwrap();
    fs::write(
        root.join("assets/data/sound/hit.sound.data.ron"),
        bank("hit", "Impacts", &["audio/ok.wav"]),
    )
    .unwrap();
    let report = run(&root);
    assert!(report.problems.is_empty(), "{:?}", codes(&report));
}

#[test]
fn every_rule_says_what_is_wrong_and_where() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let a = root.join("assets");
    fs::write(a.join("audio/ok.wav"), wav(1, 0.5)).unwrap();
    fs::write(a.join("audio/stereo.wav"), wav(2, 0.5)).unwrap();
    fs::write(a.join("audio/hot.wav"), wav(1, 0.99)).unwrap();
    fs::write(a.join("audio/odd.wav"), b"not a wav at all").unwrap();
    fs::write(a.join("audio/loose.wav"), wav(1, 0.5)).unwrap();
    fs::write(
        a.join("audio/fontes.toml"),
        format!("{SOURCES}[[recording]]\nid = \"2\"\nlicence = \"CC-BY-NC-4.0\"\n[[file]]\npath = \"audio/gone.wav\"\norigin = \"synthesis\"\ntool = \"x\"\n"),
    )
    .unwrap();
    let d = a.join("data/sound");
    fs::write(
        d.join("missing.sound.data.ron"),
        bank("missing", "Impacts", &["audio/nowhere.wav"]),
    )
    .unwrap();
    fs::write(
        d.join("stereo.sound.data.ron"),
        bank("stereo", "Steps", &["audio/stereo.wav"]),
    )
    .unwrap();
    // a stereo file in a bank of the interface is fine
    fs::write(
        d.join("ui.sound.data.ron"),
        bank("ui", "Interface", &["audio/stereo.wav"]),
    )
    .unwrap();
    fs::write(
        d.join("hot.sound.data.ron"),
        bank("hot", "Hero", &["audio/hot.wav"]),
    )
    .unwrap();
    fs::write(
        d.join("odd.sound.data.ron"),
        bank("odd", "Hero", &["audio/odd.wav"]),
    )
    .unwrap();
    fs::write(
        d.join("twin_a.sound.data.ron"),
        bank("twin", "Hero", &["audio/ok.wav"]),
    )
    .unwrap();
    fs::write(
        d.join("twin_b.sound.data.ron"),
        bank("twin", "Hero", &["audio/ok.wav"]),
    )
    .unwrap();
    fs::write(d.join("empty.sound.data.ron"), bank("empty", "Hero", &[])).unwrap();
    fs::write(d.join("broken.sound.data.ron"), "( values: (\n").unwrap();
    let report = run(&root);
    let got = codes(&report);
    let has = |code: &str, file: &str| got.iter().any(|c| c == &format!("{code}:{file}"));
    assert!(
        has("sound/file-missing", "data/sound/missing.sound.data.ron"),
        "{got:?}"
    );
    assert!(has("sound/stereo-in-3d", "audio/stereo.wav"), "{got:?}");
    assert_eq!(
        got.iter()
            .filter(|c| c.starts_with("sound/stereo-in-3d"))
            .count(),
        1,
        "the interface may be stereo, and a file is told once: {got:?}"
    );
    assert!(has("sound/too-hot", "audio/hot.wav"), "{got:?}");
    assert!(has("sound/not-a-wav", "audio/odd.wav"), "{got:?}");
    assert!(
        has("sound/bank-id", "data/sound/twin_b.sound.data.ron")
            || has("sound/bank-id", "data/sound/twin_a.sound.data.ron"),
        "{got:?}"
    );
    assert!(
        has("sound/no-variations", "data/sound/empty.sound.data.ron"),
        "{got:?}"
    );
    assert!(
        has("sound/unreadable", "data/sound/broken.sound.data.ron"),
        "{got:?}"
    );
    assert!(has("sound/not-in-sources", "audio/hot.wav"), "{got:?}");
    assert!(has("sound/source-licence", "audio/fontes.toml"), "{got:?}");
    assert!(
        has("sound/source-missing-file", "audio/fontes.toml"),
        "{got:?}"
    );
    assert!(has("sound/unused-file", "audio/loose.wav"), "{got:?}");
    let severity = |code: &str| {
        report
            .problems
            .iter()
            .find(|p| p.code == code)
            .map(|p| p.severity)
            .unwrap()
    };
    assert_eq!(severity("sound/file-missing"), Severity::Error);
    assert_eq!(severity("sound/too-hot"), Severity::Warning);
    assert_eq!(severity("sound/unused-file"), Severity::Info);
}

#[test]
fn a_wav_is_read_for_its_format_and_its_peak() {
    let info = read_wav(&wav(2, 0.5)).unwrap();
    assert_eq!((info.channels, info.rate), (2, 48000));
    assert!((info.peak_db - (-6.02)).abs() < 0.1, "{}", info.peak_db);
    assert!((info.seconds - 0.01).abs() < 1e-4);
    assert!(read_wav(b"RIFFxxxxWAVE").is_none());
    assert!(read_wav(b"hello").is_none());
}

fn looping_bank(id: &str, file: &str) -> String {
    format!(
        "(version: 1, type: \"SoundBank\", values: (id: \"{id}\", channel: Beds, variations: [(file: \"{file}\")], looping: true))\n"
    )
}

fn ambience(id: &str, when: &str, beds: &[&str], spots: &[&str]) -> String {
    let beds: Vec<String> = beds.iter().map(|b| format!("(bank: \"{b}\")")).collect();
    let spots: Vec<String> = spots.iter().map(|b| format!("(bank: \"{b}\")")).collect();
    format!(
        "(version: 1, type: \"Ambience\", values: (id: \"{id}\", when: ({when}), beds: [{}], spots: [{}]))\n",
        beds.join(", "),
        spots.join(", ")
    )
}

#[test]
fn an_ambience_that_names_the_wrong_bank_or_place_and_a_building_in_two_spaces_are_found() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let a = root.join("assets");
    fs::write(a.join("audio/ok.wav"), wav(1, 0.5)).unwrap();
    fs::write(a.join("audio/fontes.toml"), SOURCES).unwrap();
    let d = a.join("data/sound");
    fs::write(
        d.join("bed.sound.data.ron"),
        looping_bank("bed", "audio/ok.wav"),
    )
    .unwrap();
    fs::write(
        d.join("hit.sound.data.ron"),
        bank("hit", "Spots", &["audio/ok.wav"]),
    )
    .unwrap();
    fs::write(d.join("forge.space.data.ron"), "(version: 1, type: \"Space\", values: (id: \"forge\", enclosed: true, buildings: [\"smithy\"], zones: [\"deep\"]))\n").unwrap();
    // the same building and zone in another space
    fs::write(d.join("house.space.data.ron"), "(version: 1, type: \"Space\", values: (id: \"house\", enclosed: true, buildings: [\"smithy\", \"home\"], zones: [\"deep\"]))\n").unwrap();
    // a ground that names a bank that is not there, a ground with no step, a floor that is no ground, and footwear that clinks with a bank that is not there
    fs::write(
        d.join("stone.surface.data.ron"),
        "(version: 1, type: \"Surface\", values: (id: \"stone\", step: \"hit\", run: \"gone\"))\n",
    )
    .unwrap();
    fs::write(
        d.join("void.surface.data.ron"),
        "(version: 1, type: \"Surface\", values: (id: \"void\", matter: \"air\"))\n",
    )
    .unwrap();
    fs::write(
        d.join("cave.space.data.ron"),
        "(version: 1, type: \"Space\", values: (id: \"cave\", floor: \"ice\"))\n",
    )
    .unwrap();
    fs::write(
        d.join("good.space.data.ron"),
        "(version: 1, type: \"Space\", values: (id: \"cavern\", floor: \"stone\"))\n",
    )
    .unwrap();
    fs::write(
        d.join("iron.footwear.data.ron"),
        "(version: 1, type: \"Footwear\", values: (id: \"iron\", clink: \"nothing\"))\n",
    )
    .unwrap();
    fs::write(
        d.join("good.ambience.data.ron"),
        ambience("good", "places: [\"forge\"]", &["bed"], &["hit"]),
    )
    .unwrap();
    fs::write(
        d.join("ghost.ambience.data.ron"),
        ambience("ghost", "", &["nowhere"], &["gone"]),
    )
    .unwrap();
    fs::write(
        d.join("flat.ambience.data.ron"),
        ambience("flat", "", &["hit"], &["bed"]),
    )
    .unwrap();
    fs::write(
        d.join("lost.ambience.data.ron"),
        ambience("lost", "places: [\"cellar\"]", &["bed"], &[]),
    )
    .unwrap();
    let report = run(&root);
    let got = codes(&report);
    let has = |code: &str, file: &str| got.iter().any(|c| c == &format!("{code}:{file}"));
    assert!(
        has("sound/ambience-bank", "data/sound/ghost.ambience.data.ron"),
        "{got:?}"
    );
    assert!(
        has("sound/ambience-bank", "data/sound/flat.ambience.data.ron"),
        "{got:?}"
    );
    assert_eq!(
        report
            .problems
            .iter()
            .filter(|p| p.code == "sound/ambience-bank"
                && p.file.as_deref() == Some("data/sound/ghost.ambience.data.ron"))
            .count(),
        2,
        "its bed and its spot: {got:?}"
    );
    assert_eq!(
        report
            .problems
            .iter()
            .filter(|p| p.code == "sound/ambience-bank"
                && p.file.as_deref() == Some("data/sound/flat.ambience.data.ron"))
            .count(),
        2,
        "a bed that is no loop and a spot that is one: {got:?}"
    );
    assert!(
        has("sound/ambience-place", "data/sound/lost.ambience.data.ron"),
        "{got:?}"
    );
    assert!(
        !got.iter().any(|c| c.ends_with("good.ambience.data.ron")),
        "the good one passes: {got:?}"
    );
    assert_eq!(
        report
            .problems
            .iter()
            .filter(|p| p.code == "sound/space-twice")
            .count(),
        2,
        "the smithy and the zone `deep`: {got:?}"
    );
    let count = |code: &str| report.problems.iter().filter(|p| p.code == code).count();
    assert_eq!(
        count("sound/surface-bank"),
        2,
        "the bank that is not there and the ground with no step: {got:?}"
    );
    assert!(
        has("sound/surface-bank", "data/sound/void.surface.data.ron")
            && has("sound/surface-bank", "data/sound/stone.surface.data.ron"),
        "{got:?}"
    );
    assert_eq!(count("sound/space-floor"), 1, "only the cave: {got:?}");
    assert!(
        has("sound/space-floor", "data/sound/cave.space.data.ron"),
        "{got:?}"
    );
    assert!(
        has("sound/footwear-bank", "data/sound/iron.footwear.data.ron"),
        "{got:?}"
    );
    assert!(
        report
            .problems
            .iter()
            .filter(|p| p.code.starts_with("sound/"))
            .all(|p| p.severity == Severity::Error
                || p.code == "sound/unused-file"
                || p.code == "sound/not-in-sources"),
        "{got:?}"
    );
}

fn class(id: &str, matters: &str, strike: &str, body: &str, marks: &str) -> String {
    format!(
        "(\n    version: 1,\n    type: \"SoundClass\",\n    values: (id: \"{id}\", matters: [{matters}], strike: \"{strike}\", body: \"{body}\", marks: [{marks}]),\n)\n"
    )
}

#[test]
fn a_sound_class_that_names_a_missing_bank_or_shares_a_matter_is_found() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let a = root.join("assets");
    fs::write(a.join("audio/ok.wav"), wav(1, 0.5)).unwrap();
    fs::write(a.join("audio/fontes.toml"), SOURCES).unwrap();
    for id in ["s.metal", "b.metal", "b.wood"] {
        fs::write(
            a.join(format!("data/sound/{id}.sound.data.ron")),
            bank(id, "Impacts", &["audio/ok.wav"]),
        )
        .unwrap();
    }
    fs::create_dir_all(a.join("data/sound/class")).unwrap();
    // whole: both banks there, a mark bank there
    fs::write(
        a.join("data/sound/class/metal.class.data.ron"),
        class(
            "metal",
            "\"iron\"",
            "s.metal",
            "b.metal",
            "(\"crit\", \"b.wood\")",
        ),
    )
    .unwrap();
    fs::write(
        a.join("data/sound/class/wood.class.data.ron"),
        class("wood", "\"oak\"", "", "b.wood", ""),
    )
    .unwrap();
    let report = run(&root);
    assert!(report.problems.is_empty(), "{:?}", codes(&report));
    // broken: a mark bank that is not there, and `iron` in two classes
    fs::write(
        a.join("data/sound/class/metal.class.data.ron"),
        class(
            "metal",
            "\"iron\"",
            "s.metal",
            "b.metal",
            "(\"crit\", \"b.missing\")",
        ),
    )
    .unwrap();
    fs::write(
        a.join("data/sound/class/wood.class.data.ron"),
        class("wood", "\"oak\", \"iron\"", "", "b.wood", ""),
    )
    .unwrap();
    let report = run(&root);
    let codes = codes(&report);
    assert!(
        codes
            .iter()
            .any(|c| c.starts_with("sound/class-bank:") && c.ends_with("metal.class.data.ron")),
        "{codes:?}"
    );
    assert!(
        codes.iter().any(|c| c.starts_with("sound/class-matter:")),
        "{codes:?}"
    );
}

fn creature(voice: &str) -> String {
    format!(
        "(\n    version: 1,\n    type: \"Creature\",\n    values: (\n        sound: ( material: \"hide\", voice: \"{voice}\" ),\n    ),\n)\n"
    )
}

#[test]
fn a_creature_whose_voice_has_no_cry_or_death_bank_is_found() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let a = root.join("assets");
    fs::write(a.join("audio/ok.wav"), wav(1, 0.5)).unwrap();
    fs::write(a.join("audio/fontes.toml"), SOURCES).unwrap();
    fs::create_dir_all(a.join("data/creatures")).unwrap();
    fs::write(
        a.join("data/sound/creature.boar.hurt.sound.data.ron"),
        bank("creature.boar.hurt", "Voices", &["audio/ok.wav"]),
    )
    .unwrap();
    fs::write(a.join("data/creatures/boar.data.ron"), creature("boar")).unwrap();
    let report = run(&root);
    let found = codes(&report);
    assert!(
        found
            .iter()
            .any(|c| c.starts_with("sound/creature-voice:") && c.ends_with("boar.data.ron")),
        "no death bank: {found:?}"
    );
    fs::write(
        a.join("data/sound/creature.boar.die.sound.data.ron"),
        bank("creature.boar.die", "Voices", &["audio/ok.wav"]),
    )
    .unwrap();
    let report = run(&root);
    let found = codes(&report);
    assert!(
        !found.iter().any(|c| c.starts_with("sound/creature-voice:")),
        "{found:?}"
    );
}

fn piece(id: &str, stems: &[(&str, &str)], looped: bool, bars: &str, layers: &str) -> String {
    let stems: Vec<String> = stems
        .iter()
        .map(|(s, f)| format!("(id: \"{s}\", file: \"{f}\")"))
        .collect();
    format!(
        "(version: 1, type: \"Music\", values: (id: \"{id}\", stems: [{}], length: 10.0, bars: [{bars}], loops: {looped}, layers: [{layers}]))\n",
        stems.join(", ")
    )
}

#[test]
fn music_with_a_stem_that_is_missing_bars_that_do_not_grow_or_a_score_that_plays_nothing_is_found()
{
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let a = root.join("assets");
    fs::write(a.join("audio/ok.wav"), wav(1, 0.5)).unwrap();
    fs::create_dir_all(a.join("audio/music")).unwrap();
    fs::write(a.join("audio/music/good_lead.stem.ogg"), b"OggS\0\0\0\0").unwrap();
    fs::write(a.join("audio/music/bad_lead.stem.ogg"), b"RIFF not an ogg").unwrap();
    fs::write(a.join("audio/music/extra_mix.stem.ogg"), b"OggS\0\0\0\0").unwrap();
    fs::write(a.join("audio/fontes.toml"), format!("{SOURCES}\n[[file]]\npath = \"audio/music/good_lead.stem.ogg\"\norigin = \"synthesis\"\ntool = \"musica.js\"\n")).unwrap();
    fs::write(
        a.join("data/sound/ok.sound.data.ron"),
        bank("ok", "Sfx", &["audio/ok.wav"]),
    )
    .unwrap();
    let d = a.join("data/sound");
    fs::write(
        d.join("good.music.data.ron"),
        piece(
            "good",
            &[("lead", "audio/music/good_lead.stem.ogg")],
            true,
            "0.0, 2.5, 5.0",
            "(stem: \"lead\", from: 0.0, full: 0.2)",
        ),
    )
    .unwrap();
    // a stem that is not there, one that is not an ogg, one that is not streamed, bars that go back, a layer of a stem the piece has not
    fs::write(
        d.join("lost.music.data.ron"),
        piece(
            "lost",
            &[("lead", "audio/music/lost_lead.stem.ogg")],
            true,
            "0.0, 2.5",
            "",
        ),
    )
    .unwrap();
    fs::write(
        d.join("bad.music.data.ron"),
        piece(
            "bad",
            &[
                ("lead", "audio/music/bad_lead.stem.ogg"),
                ("pad", "audio/ok.wav"),
            ],
            true,
            "0.0, 5.0, 2.0",
            "(stem: \"drums\", from: 0.0, full: 0.2)",
        ),
    )
    .unwrap();
    fs::write(
        d.join("one.music.data.ron"),
        piece(
            "one",
            &[("mix", "audio/music/extra_mix.stem.ogg")],
            false,
            "0.0",
            "",
        ),
    )
    .unwrap();
    fs::write(
        d.join("tune.score.data.ron"),
        "(version: 1, type: \"Score\", values: (id: \"tune\", states: [(id: \"a\", piece: \"good\", next: \"b\"), (id: \"b\", piece: \"ghost\"), (id: \"c\", piece: \"\", next: \"nowhere\")], stingers: [(id: \"s\", piece: \"one\"), (id: \"t\", piece: \"good\"), (id: \"u\", piece: \"gone\")]))\n",
    )
    .unwrap();
    let report = run(&root);
    let got = codes(&report);
    let count = |code: &str, file: &str| {
        report
            .problems
            .iter()
            .filter(|p| p.code == code && p.file.as_deref() == Some(file))
            .count()
    };
    assert_eq!(
        count("sound/music-file", "data/sound/lost.music.data.ron"),
        1,
        "{got:?}"
    );
    assert_eq!(
        count("sound/music-file", "data/sound/bad.music.data.ron"),
        2,
        "not an ogg, and not a .stem.ogg: {got:?}"
    );
    assert_eq!(
        count("sound/music-bars", "data/sound/bad.music.data.ron"),
        1,
        "{got:?}"
    );
    assert_eq!(
        count("sound/music-layer", "data/sound/bad.music.data.ron"),
        1,
        "{got:?}"
    );
    assert!(
        !got.iter().any(|c| c.ends_with("good.music.data.ron")),
        "the good one passes: {got:?}"
    );
    assert_eq!(
        count("sound/score-piece", "data/sound/tune.score.data.ron"),
        4,
        "a state on a ghost, a next that is no state, a stinger on a loop, a stinger on a ghost: {got:?}"
    );
    // a stem that fontes.toml does not list is a warning
    assert_eq!(
        count("sound/music-source", "data/sound/one.music.data.ron"),
        1,
        "{got:?}"
    );
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.code == "sound/music-source" && p.severity == Severity::Warning),
        "{got:?}"
    );
}
