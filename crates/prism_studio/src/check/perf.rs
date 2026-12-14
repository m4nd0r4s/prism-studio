//! The embedded game's speed against the same game in a window of its own (I9). Built after a
//! hand test said Play felt very slow: the windowless loop's sleep woke 2 to 3 ms late (52 fps for
//! a 60 fps pace) and the stream was fixed at 60 on a 120 Hz display.
//!
//! `PRISM_STUDIO_CHECK=1 PRISM_STUDIO_CHECK_ONLY=embedfps`. Volley (built with its `studio`
//! feature) is run twice: first **standalone** (its own window, vsynced; `PRISM_FPS_LOG=1` makes
//! it print its frame rate), then **embedded** in the Game tab, whose profiler sample says how
//! often the game draws a frame. The embedded game must reach 90 % of what the standalone one did
//! (capped at the rate the Studio asked the stream for), and the Studio must show at least 80 % of
//! the pictures the game made. The numbers are printed (`PRISM_STUDIO_CHECK ok: …`).

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use super::s13::{exe, status};
use super::volley::{copy_dir, find};
use super::*;
use crate::game_view::GameView;
use prism_studio_core::embed::EmbedStatus;

/// What the standalone run measured: the median of its once-a-second `[fps]` lines.
static STANDALONE: Mutex<Option<Result<f32, String>>> = Mutex::new(None);

/// The `fps` of a `[fps] game 119.8 fps, …` line.
pub fn parse_fps(line: &str) -> Option<f32> {
    let rest = line.split("[fps] game ").nth(1)?;
    rest.split_whitespace().next()?.parse().ok()
}

/// The median of the readings after the first (which carries the load).
pub fn median_after_warmup(mut v: Vec<f32>) -> Option<f32> {
    if v.len() < 3 {
        return None;
    }
    v.remove(0);
    v.sort_by(|a, b| a.total_cmp(b));
    Some(v[v.len() / 2])
}

fn standalone(exe: PathBuf, cwd: PathBuf, secs: u64) {
    std::thread::spawn(move || {
        let result = (|| -> Result<f32, String> {
            let mut child = Command::new(&exe)
                .current_dir(&cwd)
                .env("PRISM_FPS_LOG", "1")
                .env("VOLLEY_NO_MENU", "1")
                .env_remove(prism_slp::ENV_PORT)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| e.to_string())?;
            let err = child.stderr.take().ok_or("no stderr")?;
            let pid = child.id();
            // the reader ends when the process does
            let reader = std::thread::spawn(move || {
                BufReader::new(err)
                    .lines()
                    .map_while(Result::ok)
                    .filter_map(|l| parse_fps(&l))
                    .collect::<Vec<f32>>()
            });
            std::thread::sleep(std::time::Duration::from_secs(secs));
            let _ = child.kill();
            let _ = child.wait();
            let _ = pid;
            let readings = reader.join().map_err(|_| "reader panicked")?;
            median_after_warmup(readings).ok_or_else(|| "the game printed no frame rate".into())
        })();
        *STANDALONE.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
    });
}

/// The steps. `tmp` is the check's temporary directory.
pub fn run(p: &mut Prog, _shots: &Option<PathBuf>, tmp: &Path) {
    let (Some(src), Some(exe)) = (find(), exe()) else {
        p.act(1, "no Volley build with the studio feature", |_, r| {
            r.ok(true, "no Volley binary: the speed check is skipped");
        });
        return;
    };
    let dir = tmp.join("embedfps");
    {
        let (src, dir, exe) = (src.clone(), dir.clone(), exe.clone());
        p.act(
            2,
            "perf: the baseline, Volley in a window of its own",
            move |_, _| {
                standalone(exe.clone(), src.clone(), 7);
                let _ = &dir;
            },
        );
    }
    p.until("perf: the standalone run ended", 4000, |_| {
        STANDALONE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    });
    p.act(1, "perf: the baseline", |_, r| {
        match STANDALONE.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            Some(Ok(fps)) => r.ok(fps >= 20.0, format!("standalone: {fps:.1} fps")),
            Some(Err(e)) => r.ok(false, format!("the standalone run failed: {e}")),
            None => r.ok(false, "the standalone run did not end"),
        }
    });
    {
        let (src, dir, exe) = (src.clone(), dir.clone(), exe.clone());
        p.act(2, "perf: open a copy of Volley's content", move |w, _| {
            copy_dir(&src.join("assets"), &dir.join("assets"));
            copy_dir(&src.join("scripts"), &dir.join("scripts"));
            let _ = std::fs::copy(src.join("Prism.toml"), dir.join("Prism.toml"));
            let _ = std::fs::copy(src.join("prism.lock"), dir.join("prism.lock"));
            let _ = std::fs::write(
                dir.join("Cargo.toml"),
                "[package]\nname = \"volley\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            );
            let _ = std::fs::create_dir_all(dir.join(".prism"));
            let _ = std::fs::write(
                dir.join(".prism/last_good_build.json"),
                serde_json::json!({"exe": exe, "linked": true, "at": 1}).to_string(),
            );
            w.write_message(StudioCommand::OpenProject(dir.clone()));
        });
    }
    p.until("perf: the project", 60, |w| {
        studio(w).is_open() && page_ready(w, crate::pages::ASSETS)
    });
    p.act(3, "perf: the Game tab, then Play", |w, _| {
        w.write_message(StudioCommand::ShowGame);
    });
    p.act(4, "perf: Play", |w, _| {
        w.write_message(StudioCommand::PlayLastGood);
    });
    p.until("perf: the game streams into the tab", 120, |w| {
        status(w) == EmbedStatus::Streaming && w.resource::<GameView>().showing()
    });
    p.until("perf: the profiler has a sample", 120, |w| {
        studio(w)
            .session()
            .and_then(|s| s.play().profile().map(|p| p.frame > 60))
            .unwrap_or(false)
    });
    // let it settle (the first seconds load the game), then measure
    p.act(240, "perf: settle", |_, _| {});
    p.act(1, "perf: measure", |w, _| {
        studio(w).session().unwrap().play().embed().reset_stats();
    });
    p.act(600, "perf: the embedded game against the standalone one", |w, r| {
        let Some(Ok(base)) = STANDALONE.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
            return;
        };
        let s = studio(w).session().unwrap();
        let want = s.play().embed().want().fps as f32;
        let game = s.play().profile().map_or(0.0, |p| p.fps);
        let st = s.play().embed().stats();
        let made = if st.frames > 0 {
            st.fps * (st.frames + st.skipped) as f32 / st.frames as f32
        } else {
            0.0
        };
        let goal = base.min(want);
        r.ok(
            want >= 30.0,
            format!("the stream is asked for {want:.0} fps (the display's rate)"),
        );
        r.ok(
            game >= 0.9 * goal,
            format!(
                "embedded game {game:.1} fps vs standalone {base:.1} (stream asks {want:.0}): {:.0} % of {goal:.0}",
                100.0 * game / goal.max(1.0)
            ),
        );
        r.ok(
            st.fps >= 0.8 * made.max(1.0),
            format!(
                "the Game tab shows {:.0} of the {made:.0} pictures a second the game made (delay {:.1} ms)",
                st.fps, st.frame_mean_ms
            ),
        );
        r.ok(
            st.frame_mean_ms < 40.0,
            "a picture is at most a couple of frames old",
        );
    });
    p.act(2, "perf: stop", |w, _| {
        w.write_message(StudioCommand::Stop);
    });
    p.until("perf: stopped", 60, |w| {
        !studio(w)
            .session()
            .is_some_and(|s| s.play().state().has_process())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_games_frame_rate_lines() {
        assert_eq!(
            parse_fps("[fps] game 119.8 fps, frame p50 8.3 p95 8.8 max 9.5 ms"),
            Some(119.8)
        );
        assert_eq!(parse_fps("INFO something else"), None);
    }

    #[test]
    fn the_median_skips_the_loading_second() {
        assert_eq!(
            median_after_warmup(vec![10.0, 60.0, 61.0, 59.0]),
            Some(60.0)
        );
        assert_eq!(median_after_warmup(vec![60.0, 60.0]), None);
    }
}
