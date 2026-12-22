//! The steps of a hands-free test: `sound::debug(verb, argument)` (the game maps its `PV_DO` steps `sound_play`, `sound_impact`... onto it).
//!
//! | verb | argument | what it does |
//! |---|---|---|
//! | `play` | `bank[:x,y,z]` | plays a bank (at the point when there is one) |
//! | `impact` | `tool:target:force[:mark][:name=value...]` | a blow between two matters (`steel:flesh:0.8:crit`, `iron:iron:0.9:heat=0.8:soft=1`): what plays and with which numbers |
//! | `snapshot` | `name` | moves the mix to a state |
//! | `context` | `key:value` | sets a fact of the `SoundContext` and holds it against what the game says (`surface:stone`, `danger:0.8`); `key:auto` lets it go |
//! | `expect` | `bank:n` | fails (the run ends with code 3) when the bank was played fewer than `n` times since the start |
//! | `dump` | | the voices, the mix, the context, the loops and what each bank played |
//! | `level` | `group` | the peak of a group (`world`, `hero`, `interface`, `music`) in dB |
//! | `capture` | `seconds:file` | records the final output to a WAV (needs the offline backend) |
//! | `mute` | `channel[:off]` | silences a channel by hand (the mix state is not touched); `off` gives it back |
//! | `unmute` | | every channel is heard again |
//! | `solo` | `channel` or `off` | hears one channel alone |
//! | `meters` | `on` or `off` | the meter of every channel and the loudness analyser (the panel turns them on while it is open) |
//! | `dots` | `on` or `off` | draws a dot at every voice that has a place, as big as it is audible (the game draws them from [`SoundDebug`]) |
//! | `ambience` | | what the ambience director has going: the place and its echo, the beds with their levels, the emitters, the spots played |
//! | `step` | `gait[:n[:speed]]` | the hero's feet come down `n` times (`step`, `run`, `land`, `drag`; speed in m/s) over the ground the context says, with the outfit it has |
//! | `outfit` | `key:value` | holds a part of the hero's outfit or ground against the game (`sole:leather`, `plate:1`, `bag:0.8`, `weight`, `ground`, `wet`); `key:auto` lets it go |
//! | `steps` | | the hero's ground, outfit and noise number, how many footfalls were played, and the last ones |
//! | `music` | `now`, `cue:<name>[:on|off|auto|secs]`, `stinger:<name>`, `tension:<x|auto>`, `expect:<state>`, `enable`, `disable`, `score:<id>` | the music director: what it plays, a cue, a stinger, a held tension, a check of the state (the run ends with code 3 when it is not) |
//! | `panel` | `levels` or `voices` | the live text of the panel: the mix, the context and the meters, or the voices |
use crate::bank::Play;
use crate::{SoundBanks, SoundContext};
use bevy::prelude::*;
use bevy_gobo::{Channel, GoboAudio, Group, OFFLINE_RATE, OfflineAudio, write_wav};
use std::path::PathBuf;

/// A recording of the offline output that is going on.
#[derive(Resource, Default)]
pub struct Capture {
    until: f32,
    path: Option<PathBuf>,
    pub written: Vec<PathBuf>,
}

impl Capture {
    pub fn tick(&mut self, now: f32, offline: Option<ResMut<OfflineAudio>>) {
        let Some(path) = self.path.clone() else { return };
        if now < self.until {
            return;
        }
        let Some(mut offline) = offline else { return };
        let samples = offline.take_capture();
        match write_wav(&path, &samples, OFFLINE_RATE) {
            Ok(()) => {
                info!("sound: capture written to {} ({} frames)", path.display(), samples.len() / 2);
                self.written.push(path);
            }
            Err(e) => error!("sound: capture to {} failed: {e}", path.display()),
        }
        self.path = None;
    }
}

/// What the debug tools ask the game to show.
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub struct SoundDebug {
    /// Draw a dot at every voice that has a place.
    pub dots: bool,
}

/// How audible a voice is, 0 to 1, from its distance and its bank's distance rule (the default when it has none): what the size of its dot says.
pub fn audibility(distance: f32, rule: Option<&crate::SpatialRule>) -> f32 {
    let (min, max) = rule.map_or((2.0, 30.0), |r| (r.min, r.max));
    if distance <= min {
        1.0
    } else if distance >= max {
        0.0
    } else {
        1.0 - (distance - min) / (max - min)
    }
}

fn point(text: &str) -> Option<Vec3> {
    let n: Vec<f32> = text.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    (n.len() == 3).then(|| Vec3::new(n[0], n[1], n[2]))
}

/// Runs a step. Gives what it says (one line, or several for `dump`).
pub fn run(world: &mut World, verb: &str, arg: &str) -> String {
    let parts: Vec<&str> = arg.split(':').collect();
    match verb.trim_start_matches("sound_") {
        "play" => {
            let mut play = Play::new();
            if let Some(p) = parts.get(1).and_then(|p| point(p)) {
                play = play.at(p);
            }
            let voice = crate::play_in_world(world, parts[0], &play);
            format!("sound play {} -> voice {voice}", parts[0])
        }
        "impact" => {
            if parts.len() < 3 {
                return "sound impact needs tool:target:force[:mark][:name=value...]".into();
            }
            let force = parts[2].parse().unwrap_or(0.5);
            let at = world.get_resource::<GoboAudio>().map_or(Vec3::ZERO, |a| a.listener_at() + Vec3::new(0.0, 0.0, -2.0));
            let mut blow = crate::Blow::new(parts[0], parts[1], force);
            for extra in parts.iter().skip(3) {
                match extra.split_once('=') {
                    Some((name, value)) => blow = blow.with(name, value.parse().unwrap_or(0.0)),
                    None => blow = blow.mark(extra),
                }
            }
            let table = world.get_resource::<prism_materials::Table>().cloned().unwrap_or_default();
            let plan = world.resource::<SoundBanks>().plan_blow(&table, &blow);
            let voice = crate::blow_in_world(world, &blow, bevy_gobo::Place::At(at));
            let said: Vec<String> = plan.iter().map(|l| format!("{} {}", l.role, l.bank)).collect();
            format!("sound impact {} on {} ({force}) -> voice {voice}: {}", parts[0], parts[1], said.join(", "))
        }
        "snapshot" => {
            let ok = world.resource_mut::<GoboAudio>().set_state(parts[0], 0.4);
            format!("sound snapshot {} {}", parts[0], if ok { "ok" } else { "unknown" })
        }
        "context" => {
            if parts.len() < 2 {
                return "sound context needs key:value".into();
            }
            match world.resource_mut::<SoundContext>().force(parts[0], parts[1]) {
                Ok(()) => format!("sound context {} = {}{}", parts[0], parts[1], if parts[1] == "auto" { " (let go)" } else { " (held)" }),
                Err(e) => format!("sound context: {e}"),
            }
        }
        "expect" => {
            let want: u32 = parts.get(1).and_then(|n| n.parse().ok()).unwrap_or(1);
            let have = world.resource::<SoundBanks>().plays.get(parts[0]).copied().unwrap_or(0);
            if have >= want {
                format!("sound expect {} >= {want}: ok ({have})", parts[0])
            } else {
                let line = format!("sound expect {} >= {want}: FAIL (played {have})", parts[0]);
                error!("{line}");
                std::process::exit(3);
            }
        }
        "step" => {
            let gait = match parts[0] {
                "run" => crate::steps::Gait::Run,
                "land" => crate::steps::Gait::Land,
                "drag" => crate::steps::Gait::Drag,
                _ => crate::steps::Gait::Step,
            };
            let n: usize = parts.get(1).and_then(|n| n.parse().ok()).unwrap_or(1);
            let speed: f32 = parts.get(2).and_then(|n| n.parse().ok()).unwrap_or(if gait == crate::steps::Gait::Run { 6.2 } else { 3.2 });
            let Some(hero) = crate::steps::hero_of(world) else { return "sound step: there is no hero stepper".into() };
            for _ in 0..n {
                crate::steps::step_in_world(world, hero, gait, speed);
            }
            format!("sound step {} x{n} at {speed} m/s", gait.name())
        }
        "outfit" => {
            if parts.len() < 2 {
                return "sound outfit needs key:value".into();
            }
            let Some(hero) = crate::steps::hero_of(world) else { return "sound outfit: there is no hero stepper".into() };
            match world.get_mut::<crate::Stepper>(hero).map(|mut s| s.tell(parts[0], parts[1])) {
                Some(Ok(())) => format!("sound outfit {} = {}{}", parts[0], parts[1], if parts[1] == "auto" { " (let go)" } else { " (held)" }),
                Some(Err(e)) => format!("sound outfit: {e}"),
                None => "sound outfit: no stepper".into(),
            }
        }
        "steps" => crate::steps::report(world),
        "dump" => dump(world),
        "ambience" => ambience(world),
        "panel" => panel(world, parts[0]),
        "mute" => {
            let Some(channel) = Channel::from_name(parts[0]) else { return format!("sound mute: no channel `{}`", parts[0]) };
            let on = parts.get(1) != Some(&"off");
            world.resource_mut::<GoboAudio>().channel_muted[channel.index()] = on;
            format!("sound mute {}: {}", channel.name(), if on { "muted" } else { "heard" })
        }
        "unmute" => {
            let mut audio = world.resource_mut::<GoboAudio>();
            audio.channel_muted = [false; Channel::COUNT];
            audio.channel_solo = None;
            "sound: every channel is heard".to_string()
        }
        "solo" => {
            let channel = Channel::from_name(parts[0]);
            if channel.is_none() && parts[0] != "off" {
                return format!("sound solo: no channel `{}`", parts[0]);
            }
            world.resource_mut::<GoboAudio>().channel_solo = channel;
            format!("sound solo: {}", channel.map_or("off", |c| c.name()))
        }
        "meters" => {
            let on = parts[0] != "off";
            let mut audio = world.resource_mut::<GoboAudio>();
            audio.set_channel_meters(on);
            audio.set_loudness(on);
            format!("sound meters {}", if on { "on" } else { "off" })
        }
        "dots" => {
            let on = parts[0] != "off";
            world.resource_mut::<SoundDebug>().dots = on;
            format!("sound dots {}", if on { "on" } else { "off" })
        }
        "level" if Channel::from_name(parts[0]).is_some() => {
            let channel = Channel::from_name(parts[0]).unwrap_or(Channel::Sfx);
            let [l, r] = world.resource::<GoboAudio>().meters.channel_peak_db[channel.index()];
            format!("sound level {}: {:.1} / {:.1} dB", channel.name(), l, r)
        }
        "level" => {
            let group = match parts[0] {
                "world" => Group::World,
                "hero" => Group::Hero,
                "interface" => Group::Interface,
                _ => Group::Music,
            };
            let a = world.resource::<GoboAudio>();
            let [l, r] = a.meters.group_peak_db[group as usize];
            format!("sound level {}: {:.1} / {:.1} dB", parts[0], l, r)
        }
        "capture" => {
            let secs: f32 = parts.first().and_then(|s| s.parse().ok()).unwrap_or(2.0);
            let Some(file) = parts.get(1) else { return "sound capture needs seconds:file".into() };
            let now = world.get_resource::<Time<Real>>().map_or(0.0, |t| t.elapsed_secs());
            let Some(mut offline) = world.get_resource_mut::<OfflineAudio>() else { return "sound capture needs GOBO_AUDIO=offline".into() };
            offline.start_capture();
            let mut cap = world.resource_mut::<Capture>();
            cap.until = now + secs;
            cap.path = Some(PathBuf::from(file));
            format!("sound capture {secs}s -> {file}")
        }
        "duck" => {
            let ok = world.resource_mut::<GoboAudio>().duck(parts[0]);
            format!("sound duck {} {}", parts[0], if ok { "started" } else { "unknown" })
        }
        "bus" => {
            let Some(bus) = parts.first().and_then(|n| bus_named(n)) else { return "sound bus needs master|sfx|music|ambience|voices|interface[:0..1]".into() };
            let mut audio = world.resource_mut::<GoboAudio>();
            if let Some(v) = parts.get(1).and_then(|v| v.parse::<f32>().ok()) {
                audio.set_volume(bus, v);
            }
            format!("sound bus {} = {:.2}", parts[0], audio.volume(bus))
        }
        "listen" => {
            let mut audio = world.resource_mut::<GoboAudio>();
            match parts[0] {
                "hrtf" => audio.set_hrtf(parts.get(1) != Some(&"off")),
                "focus" => audio.set_focused(parts.get(1) != Some(&"off")),
                "mute_unfocused" => audio.set_mute_unfocused(parts.get(1) != Some(&"off")),
                other => return format!("sound listen: no `{other}` (hrtf|focus|mute_unfocused[:off])"),
            }
            let l = audio.listening();
            format!("sound listen hrtf={} mute_unfocused={} focused={}", l.hrtf, l.mute_unfocused, audio.focused())
        }
        "subtitles" => {
            let mut subs = world.resource_mut::<crate::Subtitles>();
            match parts[0] {
                "on" => subs.set_on(true),
                "off" => subs.set_on(false),
                _ => {}
            }
            let lines: Vec<String> = subs.lines.iter().map(|l| l.line()).collect();
            format!("sound subtitles {}: [{}] ({} written)", if subs.on { "on" } else { "off" }, lines.join(" | "), subs.written.len())
        }
        "voice" => crate::voice::debug(world, arg),
        "voices" => crate::voice::report(world),
        "music" => crate::music::debug(world, arg),
        other => format!("sound: no step `{other}`"),
    }
}

fn bus_named(name: &str) -> Option<bevy_gobo::Bus> {
    use bevy_gobo::Bus;
    Bus::ALL.into_iter().find(|b| format!("{b:?}").eq_ignore_ascii_case(name))
}

/// What the ambience director has going: the place, the beds and emitters with their levels, and how many spots played of each bank.
pub fn ambience(world: &World) -> String {
    let (Some(dir), Some(ctx), Some(field)) = (world.get_resource::<crate::AmbienceDirector>(), world.get_resource::<SoundContext>(), world.get_resource::<crate::SpaceField>()) else {
        return "ambience: the plugin is not there".into();
    };
    let mut out = format!("ambience: place `{}` (walls hold back the outside: `{}`), {} volumes, {} emitters, rain {:.2}, hour {:.1}", ctx.place, field.listener(), field.volumes(), dir.emitters_on(), ctx.rain, ctx.hour);
    for line in dir.report() {
        out.push_str(&format!("\n  {line}"));
    }
    if !dir.spot_plays.is_empty() {
        out.push_str(&format!("\n  spots: {}", dir.spot_plays.iter().map(|(b, n)| format!("{b}x{n}")).collect::<Vec<_>>().join(" ")));
    }
    out
}

/// What the sound is doing now, for a person or a log.
pub fn dump(world: &World) -> String {
    let audio = world.resource::<GoboAudio>();
    let banks = world.resource::<SoundBanks>();
    let ctx = world.resource::<SoundContext>();
    let mut out = String::new();
    out.push_str(&format!("sound dump: {} voices ({} peak), mix `{}`, {} loops, {} banks, {} pending layers\n", audio.voices.len(), audio.stats.peak_voices, audio.state_name(), audio.loop_count(), banks.banks.len(), banks.pending()));
    out.push_str(&format!("  context: {}\n", SoundContext::KEYS.iter().map(|k| format!("{k}={}", ctx.get(k))).collect::<Vec<_>>().join(" ")));
    let buses: Vec<String> = bevy_gobo::Bus::ALL.iter().map(|b| format!("{b:?} {:.2}{}", audio.volume(*b), if audio.is_muted(*b) { " (muted)" } else { "" })).collect();
    let ducks: Vec<String> = audio.ducking().iter().map(|(n, l)| format!("{n} {l:.2}")).collect();
    out.push_str(&format!("  buses: {}  ducks: {}  hrtf {} focused {}\n", buses.join(" "), if ducks.is_empty() { "-".into() } else { ducks.join(" ") }, audio.listening().hrtf, audio.focused()));
    if let Some(subs) = world.get_resource::<crate::Subtitles>() {
        out.push_str(&format!("  subtitles {}: {}\n", if subs.on { "on" } else { "off" }, subs.lines.iter().map(|l| l.line()).collect::<Vec<_>>().join(" | ")));
    }
    out.push_str(&ambience(world).lines().map(|l| format!("  {l}\n")).collect::<String>());
    if let Some(music) = world.get_resource::<crate::MusicDirector>() {
        out.push_str(&music.report(banks).lines().map(|l| format!("  {l}\n")).collect::<String>());
    }
    for v in &audio.voices {
        out.push_str(&format!("  voice {} {} ch={} prio={} dist={}\n", v.id, v.bank.as_deref().unwrap_or(&v.path), v.channel.name(), v.priority, v.distance.map_or("-".into(), |d| format!("{d:.1}"))));
    }
    for (g, name) in [(Group::World, "world"), (Group::Hero, "hero"), (Group::Interface, "interface"), (Group::Music, "music")] {
        let [l, r] = audio.meters.group_peak_db[g as usize];
        out.push_str(&format!("  group {name}: {l:.1}/{r:.1} dB\n"));
    }
    let stats = &audio.stats;
    out.push_str(&format!("  stats: stolen {} dropped {} limited {}\n", stats.stolen, stats.dropped, stats.limited));
    let played: Vec<String> = banks.plays.iter().map(|(b, n)| format!("{b}x{n}")).collect();
    out.push_str(&format!("  played: {}\n", played.join(" ")));
    let _ = Channel::ALL;
    out
}

/// The live text of the panel in two parts, so that it sits in two columns: `levels` (the mix, the context, the meters of the groups and channels) and `voices`.
pub fn panel(world: &World, part: &str) -> String {
    let audio = world.resource::<GoboAudio>();
    let banks = world.resource::<SoundBanks>();
    let ctx = world.resource::<SoundContext>();
    let m = &audio.meters;
    let mut out = String::new();
    if part == "voices" {
        out.push_str(&format!("voices {} (most {})  stolen {}  dropped {}  limited {}\n", audio.voices.len(), audio.stats.peak_voices, audio.stats.stolen, audio.stats.dropped, audio.stats.limited));
        for v in audio.voices.iter().rev().take(12) {
            let rule = v.bank.as_deref().and_then(|b| banks.bank(b.split('/').next().unwrap_or(b))).and_then(|b| b.spatial.as_ref());
            let heard = v.distance.map_or(String::new(), |d| format!("  {d:.1} m  {:.0}%", audibility(d, rule) * 100.0));
            out.push_str(&format!("{:>4} {:<28} {:<9} p{}{heard}\n", v.id, v.bank.as_deref().unwrap_or(&v.path), v.channel.name(), v.priority));
        }
        return out;
    }
    let db = |v: f32| if v < -89.0 { "  -inf".to_string() } else { format!("{v:6.1}") };
    out.push_str(&format!("mix {}   {:.1} LUFS   true peak {:.1} dB\n", audio.state_name(), m.momentary_lufs.max(-99.9), m.true_peak_db.max(-99.9)));
    let ducks: Vec<String> = audio.ducking().iter().map(|(n, l)| format!("{n} {l:.2}")).collect();
    out.push_str(&format!("buses   {}   ducks {}\n", bevy_gobo::Bus::ALL.iter().map(|b| format!("{b:?} {:.0}%", audio.volume(*b) * 100.0)).collect::<Vec<_>>().join(" "), if ducks.is_empty() { "-".into() } else { ducks.join(" ") }));
    if let Some(subs) = world.get_resource::<crate::Subtitles>() {
        out.push_str(&format!("subtitles {}   {}\n", if subs.on { "on" } else { "off" }, subs.lines.iter().map(|l| l.line()).collect::<Vec<_>>().join(" | ")));
    }
    out.push_str(&format!("{}\n", SoundContext::KEYS.iter().map(|k| format!("{k} {}{}", ctx.get(k), if ctx.is_forced(k) { "*" } else { "" })).collect::<Vec<_>>().join("  ")));
    if let Some(dir) = world.get_resource::<crate::AmbienceDirector>() {
        let beds = dir.beds_on();
        out.push_str(&format!("place {}   beds {}   emitters {}\n", if ctx.place.is_empty() { "-" } else { &ctx.place }, if beds.is_empty() { "-".to_string() } else { beds.join(" ") }, dir.emitters_on()));
    }
    out.push_str(&format!("{}\n", crate::steps::hero_line(world)));
    let groups: Vec<String> = [(Group::World, "world"), (Group::Hero, "hero"), (Group::Interface, "interface"), (Group::Music, "music")]
        .iter()
        .map(|(g, name)| format!("{name} {}", db(m.group_peak_db[*g as usize][0].max(m.group_peak_db[*g as usize][1]))))
        .collect();
    out.push_str(&format!("groups   {}\n", groups.join("   ")));
    for c in Channel::ALL {
        let peak = m.channel_peak_db[c.index()][0].max(m.channel_peak_db[c.index()][1]);
        let n = audio.voices.iter().filter(|v| v.channel == c).count();
        let flag = if audio.channel_muted[c.index()] {
            "  MUTED"
        } else if audio.channel_solo == Some(c) {
            "  SOLO"
        } else if audio.channel_solo.is_some() {
            "  (not heard)"
        } else {
            ""
        };
        out.push_str(&format!("{:<10} {} dB  {n} voices{flag}\n", c.name(), db(peak)));
    }
    out
}
