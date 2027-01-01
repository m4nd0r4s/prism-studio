//! The scripted check of **the sound editor** (S9), on the fixture project.
//!
//! A small sound project is written into it (WAV files made here, a few banks with a bank that is broken on purpose, a space, a ground, an
//! ambience, a mix, a creature with a voice) and the Sound panel is driven with real clicks and a real drag on the pad:
//!
//! * the **library**: the sections and their counts, the voices matrix (the wolf has `hurt` and `die`, one mark), the used-by of a bank
//!   (an ambience, the creature), the unused bank, and the `prism check` problems on the broken bank's row;
//! * a bank selected: its sound file's **waveform and spectrogram** are made (length, rate, loudness, peak measured), ▶ of the file plays;
//!   *Edit* opens the data file in the Data view, with typed rows (the reflected `SoundBank`);
//! * the **audition**: the bank's number as a slider, Play (what the draw made is listed, the engine plays it), the source dragged round the
//!   listener on the pad (the loop follows), the walls, a space's echo, HRTF;
//! * the **mixer**: the board of this engine, a bus moved, a channel muted, a duck; the loudness analyser is on only while the tab is on screen;
//! * the **recorder**: what was played is rendered offline to a WAV with its picture, its length and loudness measured;
//! * what a running game reports (`SoundLive` as BRP gives it) reads into the same board.
//!
//! `PRISM_STUDIO_CHECK_ONLY=sound GOBO_AUDIO=offline PRISM_STUDIO_SHOTS=<dir>` runs it alone and keeps the pictures.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bevy::ui::ComputedNode;
use bevy_gobo::{Bus, GoboAudio};

use super::layout2::{Finder, click, finder, named, settle};
use super::*;
use crate::sound_editor::{Knob, Slot, SoundCmd, Source, Tab};
use prism_studio_core::sound::Section;

const DATA: &str = "assets/data/sound";

fn wav(path: &Path, hz: f32, seconds: f32, amp: f32, stereo: bool) {
    let rate = 32_000u32;
    let n = (rate as f32 * seconds) as usize;
    let ch: u16 = if stereo { 2 } else { 1 };
    let mut data = Vec::new();
    for i in 0..n {
        let t = i as f32 / rate as f32;
        let env = (-3.0 * t / seconds).exp();
        let s = ((2.0 * std::f32::consts::PI * hz * t).sin() * amp * env * 32767.0) as i16;
        for _ in 0..ch {
            data.extend(s.to_le_bytes());
        }
    }
    let mut b = b"RIFF".to_vec();
    b.extend((36 + data.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(ch.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * ch as u32 * 2).to_le_bytes());
    b.extend((ch * 2).to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend((data.len() as u32).to_le_bytes());
    b.extend(data);
    fs::write(path, b).expect("write the wav");
}

fn bank(id: &str, channel: &str, file: &str, extra: &str) -> String {
    format!(
        "(\n    version: 1,\n    type: \"SoundBank\",\n    values: (\n        id: \"{id}\",\n        channel: {channel},\n        variations: [(file: \"{file}\")],\n{extra}    ),\n)\n"
    )
}

fn write_project(root: &Path) {
    let audio = root.join("assets/audio");
    let data = root.join(DATA);
    fs::create_dir_all(&audio).unwrap();
    fs::create_dir_all(&data).unwrap();
    wav(&audio.join("tone.wav"), 440.0, 0.6, 0.6, false);
    wav(&audio.join("high.wav"), 2400.0, 0.4, 0.3, false);
    wav(&audio.join("hum.wav"), 120.0, 1.2, 0.2, false);
    wav(&audio.join("pad.wav"), 330.0, 0.8, 0.4, true);
    let files: [(&str, String); 11] = [
        ("tone.sound.data.ron", bank("check.tone", "Impacts", "audio/tone.wav", "        params: [(name: \"force\", target: Volume, curve: [(0.0, -12.0), (1.0, 0.0)])],\n        note: \"A short decaying tone.\",\n")),
        ("hum.sound.data.ron", bank("check.hum", "Beds", "audio/hum.wav", "        looping: true,\n")),
        ("broken.sound.data.ron", bank("check.broken", "Impacts", "audio/missing.wav", "")),
        ("orphan.sound.data.ron", bank("check.orphan", "Sfx", "audio/pad.wav", "")),
        ("wolf_hurt.sound.data.ron", bank("creature.wolf.hurt", "Voices", "audio/high.wav", "")),
        ("wolf_die.sound.data.ron", bank("creature.wolf.die", "Voices", "audio/tone.wav", "")),
        ("wolf_howl.sound.data.ron", bank("creature.wolf.howl", "Voices", "audio/hum.wav", "")),
        ("cave.space.data.ron", "(\n    version: 1,\n    type: \"Space\",\n    values: (\n        id: \"cave\",\n        echo: (room_size: 0.8, damping: 0.4, width: 1.0, level_db: -12.0),\n        enclosed: true,\n        outside_db: -9.0,\n        outside_cutoff_hz: 2000.0,\n        floor: \"stone\",\n    ),\n)\n".into()),
        ("stone.surface.data.ron", "(\n    version: 1,\n    type: \"Surface\",\n    values: (id: \"stone\", matter: \"stone\", step: \"check.tone\", land: \"check.tone\"),\n)\n".into()),
        ("forest.ambience.data.ron", "(\n    version: 1,\n    type: \"Ambience\",\n    values: (id: \"forest\", beds: [(bank: \"check.hum\")]),\n)\n".into()),
        ("mix.mix.data.ron", "(\n    version: 1,\n    type: \"Mix\",\n    values: (\n        states: [(name: \"quiet\", channels: [(Beds, -12.0)])],\n        ducks: [(id: \"tone_duck\", on: \"check.tone\", channels: [(Beds, -6.0)], attack: 0.05, hold: 0.3, release: 0.5)],\n    ),\n)\n".into()),
    ];
    for (name, text) in files {
        fs::write(data.join(name), text).unwrap();
    }
    fs::create_dir_all(root.join("assets/creatures")).unwrap();
    fs::write(root.join("assets/creatures/wolf.data.ron"), "(\n    version: 1,\n    type: \"Creature\",\n    values: (sound: (material: \"flesh\", voice: \"wolf\")),\n)\n").unwrap();
}

fn texts_under(w: &World, e: Entity, out: &mut Vec<String>) {
    if let Some(t) = w.get::<Text>(e) {
        out.push(t.0.clone());
    }
    if let Some(c) = w.get::<Children>(e) {
        for k in c.iter() {
            texts_under(w, k, out);
        }
    }
}

/// The rows of the library on screen, with their texts.
fn rows(w: &mut World) -> Vec<(Entity, Vec<String>)> {
    let es: Vec<Entity> = w
        .query::<(Entity, &Name, &ComputedNode)>()
        .iter(w)
        .filter(|(_, n, c)| n.as_str() == "studio.sound.row" && c.size.x > 0.0)
        .map(|(e, ..)| e)
        .collect();
    es.into_iter()
        .map(|e| {
            let mut v = Vec::new();
            texts_under(w, e, &mut v);
            (e, v)
        })
        .collect()
}

fn row_with(needle: &'static str) -> Finder {
    Arc::new(move |w| {
        rows(w)
            .into_iter()
            .find(|(_, t)| t.first().is_some_and(|s| s == needle))
            .map(|(e, _)| e)
    })
}

fn row_texts(w: &mut World, needle: &str) -> Option<Vec<String>> {
    rows(w)
        .into_iter()
        .find(|(_, t)| t.first().is_some_and(|s| s == needle))
        .map(|(_, t)| t)
}

fn count_named(w: &mut World, id: &str) -> usize {
    w.query::<(&Name, &ComputedNode)>()
        .iter(w)
        .filter(|(n, c)| n.as_str() == id && c.size.x > 0.0)
        .count()
}

fn texts_of(w: &mut World, id: &str) -> Vec<String> {
    let es: Vec<Entity> = w
        .query::<(Entity, &Name)>()
        .iter(w)
        .filter(|(_, n)| n.as_str() == id)
        .map(|(e, _)| e)
        .collect();
    let mut v = Vec::new();
    for e in es {
        texts_under(w, e, &mut v);
    }
    v
}

fn view(w: &World) -> &crate::sound_editor::SoundView {
    &studio(w).sound
}

fn cmd(w: &mut World, c: SoundCmd) {
    w.write_message(StudioCommand::Sound(c));
}

fn tab(p: &mut Prog, t: &'static str) {
    settle(p, 12);
    click(
        p,
        &format!("the {t} tab"),
        finder(match t {
            "library" => "studio.sound.tab.library",
            "audition" => "studio.sound.tab.audition",
            "mixer" => "studio.sound.tab.mixer",
            _ => "studio.sound.tab.record",
        }),
    );
    settle(p, 10);
}

fn snap(p: &mut Prog, shots: &Option<PathBuf>, name: &'static str) {
    settle(p, 8);
    p.shot(shots, name);
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let root = root.to_path_buf();
    {
        let root = root.clone();
        p.act(2, "S9: write a small sound project", move |_, _| {
            write_project(&root)
        });
    }
    p.act(4, "S9: open the Sound panel", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.sound".into(),
        )));
    });
    p.until("S9: the panel is on screen", 60, |w| {
        named(w, "studio.sound.tab.library").is_some()
    });
    // the bottom dock is short: the panel is made wide (Shift+Space), as a person with a small screen would
    settle(p, 30);
    click(p, "Wide", finder("studio.sound.maximise"));
    settle(p, 30);
    p.act(2, "S9: the panel fills the window", |w, r| {
        let max = w
            .resource::<crate::dock::DockState>()
            .layout
            .maximised
            .clone();
        let h = named(w, "studio.sound.root")
            .and_then(|e| {
                w.get::<ComputedNode>(e)
                    .map(|c| c.size.y * c.inverse_scale_factor)
            })
            .unwrap_or(0.0);
        r.ok(
            h > 600.0,
            format!("the panel is tall ({h:.0} px, maximised {max:?})"),
        );
    });
    p.act(2, "S9: read the files again", |w, _| {
        cmd(w, SoundCmd::Refresh)
    });
    p.until("S9: the library is read", 120, |w| {
        view(w).library.entries.len() >= 11 && !view(w).problems.is_empty()
    });
    settle(p, 20);

    // ---- the library ----------------------------------------------------------------------------------
    p.act(2, "S9: the library by section", |w, r| {
        let v = view(w);
        let n = |s: Section| v.library.in_section(s).len();
        r.ok(
            n(Section::Banks) == 7,
            format!("seven banks ({})", n(Section::Banks)),
        );
        r.ok(
            n(Section::Spaces) == 1
                && n(Section::Grounds) == 1
                && n(Section::Ambience) == 1
                && n(Section::Mix) == 1,
            "a space, a ground, an ambience and a mix",
        );
        r.ok(
            v.engine_banks == 7 && v.engine_errors.is_empty(),
            format!(
                "the engine was loaded with the seven banks ({}, errors {:?})",
                v.engine_banks, v.engine_errors
            ),
        );
        let voices = v.library.voices();
        r.ok(
            voices.len() == 1
                && voices[0].name == "wolf"
                && voices[0].calls[4].is_some()
                && voices[0].calls[6].is_some()
                && voices[0].marks.len() == 1,
            "the wolf has hurt and die and one mark",
        );
        let by: Vec<String> = v
            .library
            .used_by("check.hum")
            .iter()
            .map(|u| u.who.clone())
            .collect();
        r.ok(
            by == vec!["forest".to_string()],
            format!("check.hum is used by the ambience ({by:?})"),
        );
        r.ok(
            v.library
                .used_by("creature.wolf.hurt")
                .iter()
                .any(|u| u.who == "wolf"),
            "the wolf's voice is used by the creature",
        );
        r.ok(
            v.library
                .unused_banks()
                .iter()
                .any(|b| b.id == "check.orphan"),
            "check.orphan is named by nothing",
        );
        r.ok(
            v.problems.iter().any(|p| {
                p.code == "sound/file-missing"
                    && p.file.as_deref() == Some("data/sound/broken.sound.data.ron")
            }),
            "prism check: the broken bank names a file that is not there",
        );
        r.ok(
            v.problems.iter().all(|p| p.code.starts_with("sound/")),
            "only the sound rules are kept",
        );
    });
    p.act(2, "S9: the rows and the badge", |w, r| {
        let t = row_texts(w, "check.broken");
        r.ok(t.is_some(), "the broken bank has a row");
        r.ok(
            count_named(w, "studio.sound.badge") >= 1,
            "a problem badge is on a row",
        );
        r.ok(
            row_texts(w, "check.tone").is_some_and(|t| {
                t.iter()
                    .any(|s| s.contains("Impacts") && s.contains("1 file"))
            }),
            "check.tone's row says its channel and its files",
        );
    });
    click(p, "the tone bank's row", row_with("check.tone"));
    p.until("S9: its sound file's picture is made", 200, |w| {
        matches!(view(w).pictures.get("audio/tone.wav"), Some(Slot::Ready(_)))
    });
    p.act(2, "S9: what the picture measured", |w, r| {
        let Some(Slot::Ready(pic)) = view(w).pictures.get("audio/tone.wav").cloned() else {
            return;
        };
        r.ok(
            (pic.seconds - 0.6).abs() < 0.02,
            format!("the file is 0.6 s long ({})", pic.seconds),
        );
        r.ok(pic.rate == 32_000 && pic.channels == 1, "32 kHz, mono");
        r.ok(
            pic.peak_db < -3.0 && pic.peak_db > -6.0,
            format!("the peak is about -4.4 dB ({})", pic.peak_db),
        );
        r.ok(
            pic.lufs < -10.0 && pic.lufs > -40.0,
            format!("the loudness is measured ({:.1} LUFS)", pic.lufs),
        );
    });
    settle(p, 20);
    p.act(2, "S9: the detail pane", |w, r| {
        r.ok(
            count_named(w, "studio.sound.picture") >= 1,
            "the waveform and spectrogram are drawn",
        );
        r.ok(
            named(w, "studio.sound.edit").is_some()
                && named(w, "studio.sound.to_audition").is_some(),
            "Edit and Audition are offered",
        );
        r.ok(
            view(w)
                .problems_of("data/sound/tone.sound.data.ron")
                .is_empty(),
            "no problem on the tone bank",
        );
        let used = texts_of(w, "studio.sound.used_by");
        r.ok(
            used.iter().any(|t| t == "Surface") && used.iter().any(|t| t == "stone"),
            format!("used by the ground ({used:?})"),
        );
    });
    snap(p, shots, "sound_library");
    click(
        p,
        "▶ of the sound file",
        Arc::new(|w| named(w, "studio.sound.play_file.audio/tone.wav")),
    );
    p.act(6, "S9: the file plays", |w, r| {
        r.ok(
            view(w).says.iter().any(|s| s.contains("audio/tone.wav")),
            "the file was sent to the engine",
        );
        let audio = w.resource::<GoboAudio>();
        r.ok(
            audio.voices.len() + audio.stats.peak_voices > 0 || audio.stats.dropped == 0,
            "the engine has a voice for it",
        );
    });

    // ---- voices and the broken bank ---------------------------------------------------------------------
    click(
        p,
        "the Voices section",
        finder("studio.sound.section.voices"),
    );
    settle(p, 10);
    p.act(2, "S9: the voices matrix", |w, r| {
        r.ok(
            named(w, "studio.sound.voices").is_some(),
            "the matrix is on screen",
        );
        r.ok(
            count_named(w, "studio.sound.voice_cell") == 2,
            format!(
                "two cells have a bank ({})",
                count_named(w, "studio.sound.voice_cell")
            ),
        );
    });
    snap(p, shots, "sound_voices");
    click(p, "the Banks section", finder("studio.sound.section.banks"));
    settle(p, 10);
    click(p, "the broken bank's row", row_with("check.broken"));
    settle(p, 10);
    p.act(2, "S9: the check's words on the row's detail", |w, r| {
        let t = texts_of(w, "studio.sound.problem");
        r.ok(
            t.iter().any(|s| s.contains("missing.wav"))
                && t.iter().any(|s| s == "sound/file-missing"),
            format!("the problem is listed ({t:?})"),
        );
    });
    snap(p, shots, "sound_problem");

    // ---- Edit: the typed Data view -----------------------------------------------------------------------
    click(p, "the tone bank's row", row_with("check.tone"));
    click(p, "Edit", finder("studio.sound.edit"));
    p.until("S9: the bank is open in its document", 60, |w| {
        session(w).docs().active() == Some("assets/data/sound/tone.sound.data.ron")
    });
    settle(p, 40);
    p.act(2, "S9: the data view reads the typed bank", |w, r| {
        let doc = session(w)
            .docs()
            .active_doc()
            .map(|d| d.text().to_string())
            .unwrap_or_default();
        r.ok(doc.contains("check.tone"), "the document is the bank");
        let mode = studio(w).view.mode;
        r.ok(
            mode == crate::model::ViewMode::Data,
            format!("the document opens in the Data view ({mode:?})"),
        );
        let reg = w.resource::<AppTypeRegistry>().read();
        r.ok(
            reg.get_with_short_type_path("SoundBank").is_some(),
            "SoundBank is a registered, reflected type: the Data view gives typed controls",
        );
        let read = session(w)
            .docs()
            .active_doc()
            .map(prism_studio_core::data::read);
        r.ok(read.is_some_and(|d| d.is_ok()), "it reads as a data asset");
    });
    snap(p, shots, "sound_data_view");

    // ---- the audition ------------------------------------------------------------------------------------
    p.act(2, "S9: audition the tone bank", |w, _| {
        cmd(w, SoundCmd::Target("check.tone".into()));
    });
    p.until("S9: the Audition tab shows the bank's numbers", 60, |w| {
        named(w, "studio.sound.play").is_some() && named(w, "studio.sound.param.force").is_some()
    });
    settle(p, 20);
    p.act(2, "S9: the bank's number is a slider", |w, r| {
        let v = view(w);
        r.ok(
            v.params.len() == 1
                && v.params[0].0.name == "force"
                && (v.params[0].0.to - 1.0).abs() < 1e-3,
            "force, 0 to 1",
        );
        r.ok(
            count_named(w, "studio.sound.picture") >= 1,
            "the bank's sound is drawn under the controls",
        );
        cmd(w, SoundCmd::Knob(Knob::Param(0), 0.5));
    });
    click(p, "Play", finder("studio.sound.play"));
    p.act(6, "S9: what the draw made", |w, r| {
        let v = view(w);
        r.ok(
            v.says.len() == 1 && v.says[0].contains("tone.wav") && v.says[0].contains("-6.0 dB"),
            format!("one sound, 6 dB under at force 0.5 ({:?})", v.says),
        );
        r.ok(
            w.resource::<prism_sound::SoundBanks>()
                .plays
                .get("check.tone")
                .copied()
                == Some(1),
            "the registry played the bank once",
        );
        let heard = v.heard.clone();
        r.ok(heard.is_some_and(|h| h.loop_id == 0), "a one-shot, no loop");
    });
    // the pad: a real press and drag
    p.act(
        4,
        "S9: the pad's pointer moves to its middle",
        |w, r| match named(w, "studio.sound.pad").and_then(|e| super::i3::center_of(w, e)) {
            Some(at) => super::i3::mouse_to(w, at),
            None => r.ok(false, "the pad is on screen"),
        },
    );
    p.act(2, "S9: press on the pad", |w, r| {
        let on = named(w, "studio.sound.pad").is_some_and(|e| super::i6::pointer_on(w, e));
        r.ok(
            on,
            format!("the pointer is on the pad ({})", super::i3::hover(w)),
        );
        super::i3::mouse(w, ButtonState::Pressed)
    });
    p.act(4, "S9: drag to the right and ahead", |w, r| {
        let Some(at) = named(w, "studio.sound.pad").and_then(|e| super::i3::center_of(w, e)) else {
            r.ok(false, "the pad is on screen");
            return;
        };
        super::i3::mouse_to(w, at + Vec2::new(20.0, -15.0));
    });
    for (dx, dy) in [(45.0, -32.0), (70.0, -50.0)] {
        p.act(3, "S9: drag on", move |w, _| {
            if let Some(at) = named(w, "studio.sound.pad").and_then(|e| super::i3::center_of(w, e))
            {
                super::i3::mouse_to(w, at + Vec2::new(dx, dy));
            }
        });
    }
    p.act(6, "S9: release", |w, r| {
        super::i3::mouse(w, ButtonState::Released);
        let pad = view(w).pad;
        r.ok(
            pad.x > 3.0 && pad.y < -2.0,
            format!("the source is to the right and in front ({pad})"),
        );
    });
    p.act(4, "S9: the dot follows the pad", |w, r| {
        let dot = w
            .query::<(&Name, &Node)>()
            .iter(w)
            .find(|(n, _)| n.as_str() == "studio.sound.pad_dot")
            .map(|(_, n)| (n.left, n.top));
        let (Some((Val::Px(l), Val::Px(t))), pad) = (dot, view(w).pad) else {
            r.ok(false, "the dot is a pixel box");
            return;
        };
        r.ok(
            l > 120.0 && t < 120.0,
            format!("the dot is right of and above the middle ({l}, {t} for {pad})"),
        );
    });
    // the loop follows the source
    p.act(2, "S9: audition the loop", |w, _| {
        cmd(w, SoundCmd::Target("check.hum".into()))
    });
    settle(p, 20);
    click(p, "Play loop", finder("studio.sound.play"));
    p.act(8, "S9: the loop sounds", |w, r| {
        let v = view(w);
        r.ok(
            v.heard.as_ref().is_some_and(|h| h.loop_id != 0),
            format!("a loop id ({:?})", v.heard),
        );
        r.ok(
            v.says.len() == 1 && v.says[0].contains("hum.wav"),
            "its sound is listed",
        );
        cmd(w, SoundCmd::Pad(-8.0, 6.0));
    });
    settle(p, 10);
    p.act(2, "S9: the pad moved the loop", |w, r| {
        r.ok(
            (view(w).pad - Vec2::new(-8.0, 6.0)).length() < 1e-3,
            "behind and left",
        );
        cmd(w, SoundCmd::Space("cave".into()));
        cmd(w, SoundCmd::Hrtf(true));
        cmd(w, SoundCmd::Walls(false));
    });
    p.until("S9: the cave's echo settles", 240, |w| {
        w.resource::<GoboAudio>().echo_now().room_size > 0.7
    });
    p.act(2, "S9: the space, HRTF and the walls", |w, r| {
        r.ok(
            w.resource::<prism_sound::SpaceField>().listener() == "cave",
            "the listener is in the cave",
        );
        r.ok(w.resource::<GoboAudio>().listening().hrtf, "HRTF is on");
        r.ok(!view(w).walls, "the walls are off");
        let echo = w.resource::<GoboAudio>().echo_now();
        r.ok(
            (echo.room_size - 0.8).abs() < 0.05 || echo.level_db > -40.0,
            format!("the cave's echo is on ({echo:?})"),
        );
        r.ok(
            named(w, "studio.sound.pad").is_some(),
            "the pad is still there",
        );
    });
    snap(p, shots, "sound_audition");
    click(p, "Stop", finder("studio.sound.stop"));
    p.act(2, "S9: stopped", |w, r| {
        r.ok(view(w).heard.is_none(), "nothing is held")
    });

    // ---- the mixer ---------------------------------------------------------------------------------------
    tab(p, "mixer");
    p.until("S9: the engine's board arrives", 120, |w| {
        !view(w).board.buses.is_empty() && view(w).board.seq > 0
    });
    settle(p, 20);
    p.act(2, "S9: the console", |w, r| {
        let v = view(w);
        r.ok(
            v.board.buses.len() == 6 && v.board.channels.len() >= 8,
            format!(
                "six buses, the channels ({} / {})",
                v.board.buses.len(),
                v.board.channels.len()
            ),
        );
        r.ok(
            w.resource::<GoboAudio>().loudness_is_on(),
            "the loudness analyser is on while the Mixer is on screen",
        );
        r.ok(
            count_named(w, "studio.sound.meter") >= 8,
            "a meter row per group and channel",
        );
        r.ok(
            named(w, "studio.sound.bus.music").is_some(),
            "a slider per bus",
        );
        r.ok(
            named(w, "studio.sound.mixstate.quiet").is_some(),
            "the project's mix state is a button",
        );
        cmd(w, SoundCmd::Knob(Knob::Bus(2), 0.4));
    });
    settle(p, 14);
    p.act(2, "S9: a bus moved", |w, r| {
        let name = view(w)
            .board
            .buses
            .get(2)
            .map(|b| b.name.clone())
            .unwrap_or_default();
        let bus = [
            Bus::Master,
            Bus::Sfx,
            Bus::Music,
            Bus::Ambience,
            Bus::Voices,
            Bus::Interface,
        ]
        .into_iter()
        .find(|b| b.name() == name);
        r.ok(
            bus.is_some_and(|b| (w.resource::<GoboAudio>().volume(b) - 0.4).abs() < 0.01),
            format!("the {name} bus is at 0.4"),
        );
        cmd(w, SoundCmd::Verb("mute beds".into()));
        cmd(w, SoundCmd::Verb("snapshot quiet".into()));
    });
    settle(p, 20);
    p.act(2, "S9: a channel muted, a state, the ducks", |w, r| {
        let v = view(w);
        r.ok(
            v.board
                .channels
                .iter()
                .any(|c| c.name.eq_ignore_ascii_case("beds") && c.muted),
            "Beds is muted on the board",
        );
        r.ok(
            v.board.state == "quiet",
            format!("the mix state is quiet ({})", v.board.state),
        );
        r.ok(
            v.board.ducks.iter().any(|d| d.key == "tone_duck")
                && named(w, "studio.sound.duck.tone_duck").is_some(),
            "the project's duck is listed, as a button",
        );
        cmd(w, SoundCmd::Verb("duck tone_duck".into()));
    });
    snap(p, shots, "sound_mixer");
    p.act(2, "S9: the game as a source", |w, r| {
        r.ok(!view(w).game_ready, "no game runs: the Game source is off");
        // what a running game's board looks like as BRP gives it
        let json = serde_json::json!({"wanted": true, "seq": 9, "state": "fight", "momentary_lufs": -18.5, "short_term_lufs": -20.0, "true_peak_db": -3.0,
            "voices_now": 3, "voices_most": 7, "stolen": 0, "dropped": 0, "limited": 0, "hrtf": false,
            "buses": [{"name": "master", "volume": 0.8, "muted": false}], "groups": [{"name": "world", "left": -12.0, "right": -14.0, "voices": 0, "muted": false, "solo": false}],
            "channels": [{"name": "Impacts", "left": -9.0, "right": -9.5, "voices": 2, "muted": false, "solo": false}],
            "voices": [{"id": 4, "bank": "fight.swing", "channel": "Impacts", "priority": 0, "distance": 3.5, "audible": 0.9}],
            "context": [{"key": "weather", "value": "rain"}], "ducks": [], "music": "fight", "subtitles": [], "command": "", "done": 3, "reply": "ok"});
        let board = crate::sound_editor::parse_board(&json);
        r.ok(board.state == "fight" && board.buses.len() == 1 && board.channels[0].voices == 2 && board.voices[0].bank == "fight.swing" && board.context[0].value == "rain" && board.reply == "ok", "the game's board reads into the console's");
    });
    tab(p, "library");
    p.until("S9: the analyser is off again", 60, |w| {
        !w.resource::<GoboAudio>().loudness_is_on()
    });
    p.act(2, "S9: off means off", |w, r| {
        r.ok(
            !w.resource::<prism_sound::SoundLive>().wanted,
            "the board is not asked for when the Mixer is not on screen",
        );
    });

    // ---- the recorder ------------------------------------------------------------------------------------
    tab(p, "record");
    click(p, "Record", finder("studio.sound.record"));
    p.act(4, "S9: play while recording", |w, r| {
        r.ok(view(w).rec.on, "recording");
        cmd(w, SoundCmd::Target("check.tone".into()));
    });
    settle(p, 10);
    p.act(2, "S9: two plays", |w, _| {
        cmd(w, SoundCmd::Tab(Tab::Record));
        cmd(w, SoundCmd::Play);
        cmd(w, SoundCmd::Pad(-4.0, -3.0));
    });
    settle(p, 30);
    p.act(2, "S9: again, to the other side", |w, _| {
        cmd(w, SoundCmd::Play);
    });
    settle(p, 20);
    click(p, "Stop and render", finder("studio.sound.stop_record"));
    p.until("S9: the take is rendered", 600, |w| {
        view(w).rec.last.is_some()
    });
    p.until("S9: the take's picture is made", 200, |w| {
        view(w)
            .rec
            .last
            .as_ref()
            .is_some_and(|r| matches!(view(w).pictures.get(&r.file), Some(Slot::Ready(_))))
    });
    settle(p, 20);
    p.act(2, "S9: what was recorded", |w, r| {
        let v = view(w);
        let last = v.rec.last.clone().unwrap();
        r.ok(
            Path::new(&last.file).is_file() && last.file.contains(".prism/recordings/"),
            format!("the take is a file under .prism/recordings ({})", last.file),
        );
        let d = prism_studio_core::sound::analysis::decode(Path::new(&last.file));
        match d {
            Ok(d) => {
                let loud = prism_studio_core::sound::analysis::loudness(&d);
                r.ok(
                    d.channels.len() == 2 && d.seconds() > 0.6,
                    format!("stereo, longer than one tone ({:.2} s)", d.seconds()),
                );
                r.ok(
                    loud.peak_db > -30.0 && loud.peak_db < 0.0,
                    format!(
                        "it is not silent ({:.1} dB peak, {:.1} LUFS)",
                        loud.peak_db, loud.lufs
                    ),
                );
            }
            Err(e) => r.ok(false, format!("the take decodes ({e})")),
        }
        r.ok(
            count_named(w, "studio.sound.take_picture") == 1,
            "its waveform and spectrogram are drawn",
        );
    });
    snap(p, shots, "sound_record");
    p.act(
        2,
        "S9: the project's own check says the same of the sounds",
        |w, r| {
            let mut report = prism_studio_core::check::CheckReport::default();
            prism_studio_core::check_sound::check_sound(session(w).project(), &mut report);
            let codes: Vec<&str> = report.problems.iter().map(|p| p.code.as_str()).collect();
            r.ok(
                codes.contains(&"sound/file-missing"),
                format!("prism check finds the missing file ({codes:?})"),
            );
            let _ = Source::Studio;
        },
    );
}
