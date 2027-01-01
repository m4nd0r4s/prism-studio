//! `prism.babble`: a voice without words, from a text. Every vowel of the text is a syllable; what stands before it is
//! how it begins (soft, hissing, a stop), commas and full stops are pauses, a question goes up at the end. The same
//! text always sounds the same. The Gobo host module `babble`:
//!
//! * `say(text, place, pitch, pace, loud)`: begins to speak (`place`: "radio" or "room"), and tells how long it takes;
//! * `stop()`, `left()`: cut it off; the seconds that are left;
//! * `length(text, pace)`: how long a text would take.
use bevy::prelude::*;
use bevy_gobo::{Channel, GoboAudio, GoboRuntime, HostCtx, ScriptSet, Sound};

/// Where the sounds of the package are installed.
pub const FOLDER: &str = "packages/prism_babble/babble";

/// One syllable of a sentence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    /// seconds from the beginning
    pub at: f32,
    /// "soft", "hiss" or "stop"
    pub onset: &'static str,
    pub vowel: char,
    /// how much higher or lower than the voice
    pub lift: f32,
    pub loud: f32,
}

/// The letter without its accent, as one of the five vowels.
fn vowel(c: char) -> Option<char> {
    Some(match c {
        'a' | 'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'e' | 'é' | 'è' | 'ê' | 'ë' => 'e',
        'i' | 'í' | 'ì' | 'î' | 'ï' | 'y' => 'i',
        'o' | 'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'u' | 'ú' | 'ù' | 'û' | 'ü' => 'u',
        _ => return None,
    })
}
fn is_accented(c: char) -> bool {
    !c.is_ascii()
}

/// The syllables of a text, and how long it is. `pace` is syllables per second.
pub fn beats(text: &str, pace: f32) -> (Vec<Beat>, f32) {
    let step = 1.0 / pace.clamp(1.0, 20.0);
    let (mut out, mut at): (Vec<Beat>, f32) = (Vec::new(), 0.0);
    let (mut onset, mut before, mut first, mut phrase) = ("soft", ' ', true, 0usize);
    // a small number that only depends on the text: nobody says two sentences with one tune
    let mut seed = text.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    let low: Vec<char> = text.to_lowercase().chars().collect();
    for (i, &c) in low.iter().enumerate() {
        // the u of "gue" and "qui" is written and not said
        if c == 'u' && matches!(before, 'g' | 'q') && matches!(low.get(i + 1).copied().and_then(vowel), Some('e' | 'i')) {
            continue;
        }
        if let Some(v) = vowel(c) {
            // two vowels together are one syllable, unless the second carries the accent
            if vowel(before).is_none() || is_accented(c) {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let chance = (seed >> 16) as f32 / 65535.0 - 0.5;
                let accent = if is_accented(c) || first { 0.05 } else { 0.0 };
                out.push(Beat { at, onset, vowel: v, lift: 1.0 + 0.09 * chance + accent - 0.008 * phrase.min(10) as f32, loud: 0.85 + accent * 3.0 });
                at += step * if is_accented(c) { 1.25 } else { 1.0 };
                phrase += 1;
                first = false;
            }
            onset = "soft";
        } else {
            match c {
                's' | 'z' | 'x' | 'f' | 'v' | 'j' | 'h' | 'ç' => onset = "hiss",
                'p' | 't' | 'k' | 'b' | 'd' | 'g' | 'q' | 'c' => onset = "stop",
                'm' | 'n' | 'l' | 'r' | 'w' | 'ñ' => onset = "soft",
                ' ' => {
                    at += if before.is_alphanumeric() { step * 0.18 } else { 0.0 };
                    first = true;
                }
                ',' | ';' | ':' => at += step * 1.4,
                '.' | '!' | '?' | '…' => {
                    if c == '?' {
                        for (b, up) in out.iter_mut().rev().take(3.min(phrase)).zip([0.20, 0.09, 0.03]) {
                            b.lift += up;
                        }
                    }
                    at += step * 2.2;
                    phrase = 0;
                }
                _ => {}
            }
        }
        before = c;
    }
    let end = out.last().map_or(0.0, |b| b.at + step.max(0.19));
    (out, end)
}

/// Who speaks now.
#[derive(Resource, Default)]
pub struct Voice {
    beats: Vec<Beat>,
    next: usize,
    clock: f32,
    end: f32,
    place: String,
    pitch: f32,
    loud: f32,
}
impl Voice {
    pub fn left(&self) -> f32 {
        (self.end - self.clock).max(0.0)
    }
}

fn speak(time: Res<Time>, mut voice: ResMut<Voice>, audio: Option<ResMut<GoboAudio>>) {
    let Some(mut audio) = audio else { return };
    if voice.left() <= 0.0 {
        return;
    }
    voice.clock += time.delta_secs();
    while let Some(b) = voice.beats.get(voice.next).copied().filter(|b| b.at <= voice.clock) {
        voice.next += 1;
        audio.play_sound(
            Sound::new(&format!("{FOLDER}/{}_{}_{}.wav", voice.place, b.onset, b.vowel))
                .volume(voice.loud * b.loud)
                .pitch((voice.pitch * b.lift).clamp(0.3, 3.0))
                .on(Channel::Voices),
        );
    }
}

/// The `babble` module: what scripts can call.
pub struct Api;
#[gobo::module(name = "babble", ctx = HostCtx)]
impl Api {
    /// Begins to speak a text, and ends whoever was speaking. `place` is "radio" or "room"; `pitch` 1 is a man, 1.5 a woman, 1.9 a child; `pace` is syllables per second (6 is calm); `loud` 0 to 1. Returns the seconds it takes.
    pub fn say(ctx: &mut HostCtx, text: String, place: String, pitch: f64, pace: f64, loud: f64) -> f64 {
        let (beats, end) = beats(&text, pace as f32);
        *ctx.world().resource_mut::<Voice>() =
            Voice { beats, next: 0, clock: 0.0, end, place: if place == "room" { "room" } else { "radio" }.into(), pitch: pitch as f32, loud: loud as f32 };
        end as f64
    }
    /// Cuts the voice off.
    pub fn stop(ctx: &mut HostCtx) {
        *ctx.world().resource_mut::<Voice>() = Voice::default();
    }
    /// How many seconds are left of what is being said (0: nobody speaks).
    pub fn left(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Voice>().left() as f64
    }
    /// How many seconds a text takes at this pace.
    pub fn length(_ctx: &mut HostCtx, text: String, pace: f64) -> f64 {
        beats(&text, pace as f32).1 as f64
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.babble: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_resource::<Voice>().add_systems(Update, speak.after(ScriptSet::Update));
        if let Some(mut audio) = app.world_mut().get_resource_mut::<GoboAudio>() {
            for place in ["radio", "room"] {
                for onset in ["soft", "hiss", "stop"] {
                    for v in ['a', 'e', 'i', 'o', 'u'] {
                        audio.preload(&format!("{FOLDER}/{place}_{onset}_{v}.wav"));
                    }
                }
            }
        }
    }
}

/// The text of `scripts/host.goboi`: the interface of `babble` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.babble (made by `cargo test` in crate/): the babble module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sung(text: &str) -> String {
        beats(text, 6.0).0.iter().map(|b| b.vowel).collect()
    }

    #[test]
    fn a_syllable_for_each_group_of_vowels() {
        assert_eq!(sung("Bento Lima."), "eoia");
        assert_eq!(sung("Cheguei."), "ee", "two vowels together are one syllable");
        assert_eq!(sung("Tião, aí"), "iaai", "but not when the second has the accent");
        assert_eq!(sung("..."), "");
        let (b, _) = beats("sapo", 6.0);
        assert_eq!((b[0].onset, b[1].onset), ("hiss", "stop"));
    }

    #[test]
    fn stops_take_time_and_a_question_goes_up() {
        assert!(beats("sim. sim", 6.0).1 > beats("sim sim", 6.0).1 + 0.2);
        let (said, asked) = (beats("vem comigo.", 6.0).0, beats("vem comigo?", 6.0).0);
        assert_eq!(said.len(), asked.len());
        assert!(asked.last().unwrap().lift > 1.1 && said.last().unwrap().lift < 1.06);
        assert_eq!(beats("vem comigo?", 6.0), beats("vem comigo?", 6.0), "the same text sounds the same");
        assert!(beats("vem comigo", 3.0).1 > 1.5 * beats("vem comigo", 6.0).1);
    }
}
