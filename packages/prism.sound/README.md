# prism.sound

Sound as data. A game says *what happens* (`sound::local("fight.swing")`, `sound::blow_on("steel", "hide", 0.5, {}, creature, "crit")`) and the sound bank says *how it sounds*: which files, which one this time (a weighted draw that does not repeat the last), how loud and how high (a little random each time), what the numbers of the game do to it (a harder blow is louder, a hotter bar sizzles more), what plays with it (layers with a delay and a chance), how many may sound at once, and how far it carries. The engine under it is `bevy_gobo`'s `GoboAudio` (bevy_seedling): channels, 3D, echo, mix states, the 48-voice cap.

A runtime package: a Rust crate (`prism_sound`) with the data types, the loader, the draw and the Gobo module `sound`, and `scripts/host.goboi` (the module's interface, made by `cargo test`).

## Data

Files of `assets/data/sound/**` (any folder), read from `*.<kind>.data.ron`:

| file | type | what |
|---|---|---|
| `x.sound.data.ron` | `SoundBank` | one bank: `id`, `channel`, `variations` (`file`, `weight`, `gain_db`, `when` a parameter range), `avoid_last`, `chance`, `volume`, `volume_db` and `pitch_st` (random ranges), `spatial` (`min`, `max`, `rolloff`), `voices` (`max`, `min_interval`, `steal: Oldest/Drop`), `layers`, `params`, `looping` |
| `x.impact.data.ron` | `ImpactRule` | what a blow sounds like: `tool`, `target`, `bank`, `marks` (`("crit", "fight.crit")` plays a second bank on top) |
| `x.class.data.ron` | `SoundClass` | how a family of matters sounds in a blow: `matters` (ids of `prism.materials`), `categories`, `typical`, the banks `strike` (as a tool), `body` (as a target), `ring`, `rub` (dragged), `marks` (`("crit", "fight.crit")`), `ring_from` |
| `x.mix.data.ron` | `Mix` | the mix states (`normal`, `fight`...) as channel and group gains and cut-offs, and the ducking rules |
| `x.space.data.ron` | `Space` | the echo of a kind of place (forge, hall, mine), and its `floor`: the `Surface` under the feet there |
| `x.surface.data.ron` | `Surface` | the ground under the feet: `matter`, the banks of a `step`, `run`, `drag` and `land` (and `wet_*` for a wet ground), the painted-map `feature` it is (`water`, `mud`, `trail`) and how loud it is (`noise`) |
| `x.footwear.data.ron` | `Footwear` | what is on the feet, by id or by the material of the item (`leather`, `oak`, `iron`, `felt`, `reed`, bare): `hard`, `gain_db`, `muffle`, `quiet`, an optional `clink` bank |
| `x.music.data.ron` | `Music` | a piece of music: `stems` (OGG layers named `*.stem.ogg`, one length, streamed from the compressed bytes), `length`, `bars` (where each bar begins), `loops`, `layers` (a stem heard by the tension: `from`, `full`, `until`, `out_width`, `db`, `fade`), the `channel` (`Music`, `Stingers`, `Hero`) |
| `x.score.data.ron` | `Score` | what a region's music does: how the `tension` is made (`hunted`, `danger`, the flame, a jolt; `rise`, `fall`), the `states` in order of importance (`piece`, `when`, `stay`, `only_next`, `fade`, `on_bar`, `max_wait`, `delay`, `hold`, `plays`, `silence`, `next`) and the `stingers` (`piece`, `jolt`, `cooldown`, `priority`) |

A **parameter** is a number the game hands in with the call (`force`, `heat`, `bellows`): a `ParamRule` maps it through a curve to the bank's volume, its pitch or the volume of one layer, and a variation can be chosen by it (`when: Some(("force", 0.4, 0.75))`). A layer with `needs: "cracked"` plays only when that parameter is above half.

A creature file (`type: "Creature"`) gets a `sound: (material: "hide", voice: "boar")` section: what its body is made of for a blow, and the name of its voice banks (`creature.<voice>.hurt`, `.die`).

## Use

From Gobo:

```gobo
use sound

sound::local("fight.swing")                            // the hero's own, heard in front
sound::play("creature.boar.hurt", position)            // at a point: it has a side and fades with distance
sound::play_on("hit.hide", creature)                   // it follows the entity
sound::with_local("forge.quench", { "heat": 800.0 })   // with the numbers its curves read
sound::blow("steel", "flesh", 0.6, { "edge": 1.0 }, position, "crit")   // a blow: a tool on a matter, the classes pick the banks (see Impacts by matter)
let loop_id = sound::loop_local("forge.fire")          // a loop: sound::loop_set(loop_id, { "bellows": 0.6 }), sound::stop(loop_id, 0.3)
sound::attach(creature, creaturekit::path(creature))   // reads its `sound:` section; then sound::body_material(creature), sound::body_voice(creature)
sound::snapshot("fight", 0.4)                          // the mix state
sound::set_context("danger", "0.8")                    // a fact of where the hero is, for the sound directors
```

From Rust: the `Sounds` system parameter (`sounds.play("forge.quench", &Play::new().with("heat", 800.0))`, `sounds.at`, `sounds.local`, `start_loop`, `set_loop`, `stop_loop`) or `prism_sound::play_in_world(world, id, &play)` from an exclusive function.

The game fills `SoundContext` (zone, ring, space, surface, wet, danger, candle, raining, hour) and the sound directors read it; a hand that holds a fact (`SoundContext::force`, the debug panel) wins over what the game tells.

## Impacts by matter

A blow is a **tool on a target** (`Blow::new("iron", "oak", 0.6)`, `sound::blow`, `sound::blow_on`, `sound::blow_local`, `Sounds::blow`, `blow_in_world`), each a matter of `prism.materials` (or the id of a class, which stands for its `typical` matter). Every matter is in one `SoundClass`; the class names the banks: what a tool of that class sounds like striking (`strike`), what a target of that class answers (`body`), the ring that stays (`ring`) and what a tool dragged over it sounds like (`rub`). `SoundBanks::plan_blow` is the whole decision and is a pure function: the rule of the pair if the data has one, else the `strike` of the tool, the `body` of the target, a `ring` from whichever side rings more (elasticity, hardness and purity, cold, not damped by a soft thing on the other side) and the bank of the blow's `mark` (`weak`, `crit`, `heavy`). The eight properties reach each bank as the numbers its curves read: `force`, `hard`, `dense`, `elastic`, `tough`, `rough` (corrosion), `pure`, `window`, `affinity` and `against` (the hardness of the other side). The caller adds its own, and they win: `edge` (0 blunt, 1 cut), `soft` (hot metal), `heat`, `cracked`, `drop` (a thing let fall), `ring`. A blow marked `rub` plays only the `rub` bank. `class_problems` and the rules `sound/class-bank` and `sound/class-matter` of `prism check` say what is missing.

## Footsteps

Add a `Stepper` to a body and the package plays its feet: from the `prism.motion` marks of a person (`Motion.steps` is turned on for it, also for a gait that plays as an idle clip), by distance for a beast (`stride` in the creature's `sound: (step: (stride, weight, grade_weight))`), and from the start and end of a roll, a slide or a jump (drag, push, land). What each footfall plays is a pure function, `steps::footfall(banks, ctx, stepper, gait, speed, at)`:

- the **ground**: the hero reads `SoundContext.surface` (the game puts there `SoundBanks::ground(place, features)`: a painted feature that has a surface first, else the `floor` of the place); any other body has its own `Stepper.ground`; an unknown ground is `default`;
- the **bank** of the ground for the gait (`step`, `run`, `land`, `drag`; the `wet_*` one when the ground is wet) with the numbers `pace`, `weight`, `hard`, `muffled`, `wet` (and `force` on a landing), which the bank's curves read;
- the **footwear** (`Stepper.outfit.sole`), the **layers of what is worn** (banks `gear.cloth`, `gear.plate`, `gear.mail`, `gear.bag`, `gear.belt`, each with a `level` from 0 to 1) and a **beast's** own bank `creature.<voice>.step` with the ground softly under it, heavier with `set_grade`;
- the **noise** of the body (`Stepper.noise`, `sound::noise(entity)`): 0 silent, about 1 a boot on hard ground at a walk, up to 2 for armour at a run; it falls in half a second. Nothing reads it yet; a creature that hears the hero is the game's to build on it.

`sound::land(entity, force)` is for a fall the game makes; `sound::set_grade(entity, share)` for a beast that grows.

## Mix, ducks, buses, subtitles

The **mix states** (`normal`, `fight`, `pause`... in `x.mix.data.ron`) are chosen by the game with `sound::snapshot(name, fade)`; the package only holds what each does. A **duck** is a short dip that goes on top of the state and adds up with the others: `ducks: [(id: "hero_hurt", channels: [(Beds, -8.0), (Music, -4.0)], attack: 0.04, hold: 0.6, release: 0.9)]`, started by a script (`sound::duck("hero_hurt")`), by the bank named in `on` (the interface's confirmation lowers the music) or for as long as a voice plays on the channel in `while_playing` (a musical phrase over the music).

A channel can be **heard from the camera side**: `views: [(Steps, Camera(3.5))]` in the mix data. The sound is still made at the feet (walls and the voice list use the real place), but its distance, level and side are judged from a point 3.5 m from the listener toward the camera (the camera itself when it is nearer), so a step is a little away, not inside the head. `Ears` (the default) is the listener. The loudness targets (`targets: (..., steps_under_blows_lu: 8.0)`) are what the room test holds the steps to.

The engine's **buses** are what the player's sliders move: `Master`, `Sfx` (effects), `Music`, `Ambience` (beds and spots), `Voices` and `Interface`; every channel belongs to one (`Channel::bus`) and `audio::set_volume(Bus::X, v)` is saved with the preferences by the engine. A game that wants headphones calls `audio::set_hrtf(true)` (the blows, steps, voices and trades go through a head model), and `audio::set_mute_unfocused(true)` silences the game while its window is behind.

A bank with a `caption: (text: "Boar cries out", seconds: 2.5, range: 30.0)` writes a **subtitle** when it plays: with `sound::set_subtitles(true)` the `Subtitles` resource keeps up to four lines (`sound::subtitle(i)`: "< Boar cries out" on the left of where the hero looks, "Leech falls >" on the right, "(far)" at the edge of earshot; the same words renew a line); the game draws them.

An ambience can be `own: true` (the walls of a space do not hold it back: the hero's own candle) and `when: (candle_below: Some(0.45))` (the flame of the hero is low: the heartbeat).

## Creature voices

A creature whose sound data says `sound: (material: "hide", voice: "boar")` gets a `Voicer` and speaks through banks named by its voice: `creature.<voice>.<call>` for the twelve calls `idle`, `alert` (it noticed someone), `hunt`, `attack`, `hurt`, `flee`, `die`, `hungry`, `fed`, `digest` (a loop on the body while its belly holds a tier), `warn` (the windup of a move) and `feint`, and `creature.<voice>.mark.<name>` for the moments of its animation (`melt_start`, `melt_end`, `swell`, `rear`, `paw`, `flap`). Only `hurt` and `die` are required (`prism check`: `sound/creature-voice`); a species without the others is silent there, so **a new species needs only data**: its banks and the line in its creature file.

Every bank reads the numbers `grade` (0 to 1: the share of the grade, lower, fuller and with a deeper copy of itself under it), `level` (the level over 20) and `life` (the health left: the less, the higher and louder the cry). The game tells the voice what the creature is doing: `sound::voice_mood(e, "calm|hunt|flee|dead")` (noticing the hero plays `alert`, the run plays `flee`), `sound::voice_belly(e, "normal|hungry|fed|digest")`, `sound::voice_life(e, life, level)`, and asks for a call with `sound::voice(e, "attack")` or a mark with `sound::mark(e, "paw")`. The calls of a day (`idle`, `hungry`, `fed`, `hunt`, `flee`) come by themselves, at the pace of `sound: (calls: (idle: (9.0, 24.0), hunt: ...))` (seconds between two; the defaults are in `CallSound`).

The **zoo cap**: only the four creatures nearest to the listener (within 45 m) make the calls of a day, the digesting hum and the marks; a cry of pain, a death, a warning and an attack always sound. A creature does not repeat a call before a short gap (a second blow in a breath is another cry; a death is said once).

## Music

The `MusicDirector` (one system, `music::direct`) reads the `SoundContext` (the fact `hunted`, 0 to 1 by how near the foe that is after the hero is, is the thirteenth), the cues the game turns on and off and the `Score`, and plays the pieces as streamed stems. **Tension** is the largest of the hunter, a third of the creatures about, the flame below 20% and a stinger's jolt; it rises in 1.5 s and falls in 8. The first state of the score that holds plays; a switch waits for the next bar of the piece that sounds (read from the sampler's playhead, at most `max_wait`) and crosses over with equal power; a piece that ends rests (`silence`) and its state can not come back before the rest is over. Stingers asked for in one frame: the one with the highest `priority` plays, the others are dropped (and said so in the log). The stems of a piece begin in one frame (the director waits until all are loaded).

Gobo: `sound::music_cue(name, on)`, `music_cue_for(name, seconds)`, `stinger(name) -> bool`, `music_state()`, `music_tension()`. Debug step `sound_music`: `now`, `cue:<name>[:on|off|auto|seconds]` (on and off are held against the game), `stinger:<name>`, `tension:<0..1|auto>`, `expect:<state>` (the run ends with code 3 if it is not there), `enable`, `disable`, `score:<id>`; `dump` shows the music too, and the sound log has `music state A -> B`, `stinger` and `done` lines. The engine side (`bevy_gobo`): `*.stem.ogg` files load as `StreamedOgg`, and `GoboAudio::loop_playhead` says where a loop is.

## Rules a bank can not break

`SoundBanks::problems(has_file)` and `prism check` (rules `sound/*` in the Studio core, with `sound/music-file`, `music-bars`, `music-layer`, `music-source` and `sound/score-piece` for music): a sound class with a bank that is not there or a matter in two classes, a file that is not there, a bank without files or with a repeated id, a stereo file in a bank of the world, a peak above -1 dBFS, a file that `fontes.toml` does not list (where it came from, its licence; only CC0 comes in), a file no bank plays.

## Testing without listening

`sound::debug(verb, argument)` (a game maps it to its test steps; Pavio: `PV_DO="7 sound_play fight.swing; 8 sound_expect fight.swing:1"`): `play`, `impact`, `snapshot`, `context`, `duck`, `bus` (`name[:0..1]`), `listen` (`hrtf|focus|mute_unfocused[:off]`), `subtitles` (`on|off|now`), `step` (`gait[:count[:speed]]`: the hero's feet), `outfit` (`key:value`, `auto` lets go), `voice` (`<call>[:name=value]`, `mood:calm|hunt|flee|dead`, `belly:normal|hungry|fed|digest`, `grade:0..1`, `life:0..1`, `mark:<name>`: of the creature nearest to the listener), `voices` (who speaks, who is held back and why), `steps` (the ground, the outfit, the noise and the last footfalls), `expect` (ends the run with code 3 when the bank did not play), `dump`, `level`, `capture` (the final output to a WAV, offline backend), and for a panel `panel`, `mute`, `unmute`, `solo`, `meters`, `dots`. The engine's own log (`PV_SOUND_LOG=1`) writes one line per sound with the bank and the variation. See `crate/tests/banks.rs` for what is proved about the draw.
