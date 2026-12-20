# prism.cutscene

Cutscenes and trailers as a Gobo script. One timeline of `coro fn` steps drives a camera, the actors, the screen furniture and the sound; the same script plays inside the game (a story moment the player watches) and is filmed frame by frame into a trailer.

A runtime package: a Rust crate (`crate/`) keeps the state (`Cinema`, `Cast`, the camera rig, the overlay, the capture), `scripts/cutscene.gobo` is the Gobo face of it. The game connects its own camera and bodies (in the game that is a small adapter that moves the game's camera and the player and residents from the cast), the package keeps the timeline.

## Use

```gobo
use pkg::prism_cutscene::cutscene
use cinema::{Easing, Gait, CardKind}

coro fn arrival() {
    cutscene::begin(7.0)                              // letterbox bars of 7 % of the height close in
    cinema::cast("hero", game::here(), 0.0)           // an actor: a name, a place, a heading
    cutscene::cut(focus, 30.0, 40.0, 6.0)             // the camera looks at `focus`: yaw, pitch (degrees), zoom (half the height in metres)
    cutscene::fade_in(0.8)
    all {
        cutscene::go(focus2, 10.0, 35.0, 4.0, 5.0, Easing::Soft)   // the camera glides there in 5 seconds
        cutscene::walk("hero", door, Gait::Walk)                    // faces the way it goes, plays the clip of its gait
    }
    cutscene::say("Odalis", "It has your name in the steel.", 3.0)
    cutscene::card(CardKind::Caption, "Life is the coin.", "", 3.0)
    cutscene::fade_out(0.6)
    cutscene::finish()
}
```

- Camera: `cut`, `go` (a glide to a new shot), `dolly`, `orbit`, `crane`, `track` (along points), `follow`/`unfollow` (an actor, with a lag), `shake`. Easings: `Linear`, `In`, `Out`, `Soft`.
- Actors: `walk`, `walk_facing`, `go_to`, `go_to_facing`, `walk_through` (a route), `face`, `turn`, `act` and `act_upper` (a motion clip), `stand`. A `Gait` is a speed and the clip that goes with it, so nobody walks sideways or glides.
- Screen: letterbox (`begin`, `finish`), `fade_in`, `fade_out`, `start_black`, cards (`Title`, `Caption`, `Tag`, `Quote`), subtitles (`say`).
- Sound: `sound(path, volume, pitch)` and `music(path, volume, fade)`. While a cutscene runs, every sound the game plays is also logged.

## Filming

With a `CaptureSettings` resource (the game makes one from `PV_CAPTURE=<dir>` and `PV_FPS`) a cutscene is filmed with a fixed time step, not the clock: one `frame_00000.png` per frame, so a take is the same every time and nothing drops. When the cutscene ends the package writes `cues.json` (the sounds the game made, with their seconds in the take) and `capture.json`, and the game exits. Then `ffmpeg -framerate 30 -i frame_%05d.png -c:v libx264 -crf 13 -pix_fmt yuv420p take.mp4`.

```
PV_CUTSCENE=<name> PV_CAPTURE=<dir> PV_FPS=30 PV_RES=1920x1080 pavio
```

A take has a limit of 240 seconds; past that it stops with an error (a script that never ends would fill the disk).

## Look

The overlay is plain Bevy UI above everything (z 9000 and up); the sizes are in `crate/src/overlay.rs`. Text uses the font of the game.
