//! A real Bevy + Prism + Gobo game (Volley, Halflight: any project with the link) played the way the
//! Studio plays it. Not part of the gate: it needs the game's folder, a window, and several minutes of
//! build time. It waits for what every game does (the hello, the profiler, the world), never for a
//! log line of one game.
//!
//! `PRISM_STUDIO_GAME=~/dev/.personal/halflight cargo test -p prism_studio_core --test game --release -- --ignored --nocapture`

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use prism_studio_core::console::{Filter, Source};
use prism_studio_core::play::{PlayState, ReloadOutcome};
use prism_studio_core::session::{Session, SessionEvent};

fn until(
    s: &mut Session,
    secs: u64,
    what: &str,
    mut done: impl FnMut(&Session) -> bool,
) -> Vec<SessionEvent> {
    let t = Instant::now();
    let mut all = Vec::new();
    loop {
        all.extend(s.poll());
        if done(s) {
            return all;
        }
        assert!(
            t.elapsed() < Duration::from_secs(secs),
            "timed out: {what}; play is {:?}; script lines: {:#?}; console tail: {:#?}",
            s.play().state(),
            s.play()
                .console()
                .iter()
                .filter(|e| {
                    (e.message.contains("script") || e.message.contains("reload"))
                        && !e.message.contains(".glb")
                        || e.source == Source::Studio
                })
                .map(|e| format!("{:?} {} {}", e.source, e.target, e.message))
                .collect::<Vec<_>>(),
            s.play()
                .console()
                .iter()
                .rev()
                .take(12)
                .map(|e| format!("{:?} {} {}", e.source, e.target, e.message))
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Removes the probe script even if the test fails.
struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[test]
#[ignore]
fn a_game_opens_plays_streams_logs_reloads_and_stops() {
    let root = PathBuf::from(
        std::env::var("PRISM_STUDIO_GAME").expect("PRISM_STUDIO_GAME=<path to a game project>"),
    );
    let mut s = Session::open(&root, None).expect("the game opens as a project");
    println!(
        "GAME opened {} (prism {}, bevy {})",
        s.name(),
        s.project()
            .manifest()
            .project
            .prism
            .as_deref()
            .unwrap_or("?"),
        s.project()
            .manifest()
            .project
            .bevy
            .as_deref()
            .unwrap_or("?")
    );
    let pressed = Instant::now();
    s.start_play().unwrap();
    until(&mut s, 900, "the game answers hello", |s| {
        matches!(s.play().state(), PlayState::Running { linked: true })
            || matches!(
                s.play().state(),
                PlayState::BuildFailed { .. } | PlayState::Crashed { .. }
            )
    });
    assert_eq!(
        *s.play().state(),
        PlayState::Running { linked: true },
        "console tail: {:?}",
        s.play().console().tail_text(20)
    );
    let t = *s.play().timings();
    println!(
        "GAME time to Play: press to hello {:.0} ms (build {:.0} ms, spawn to hello {:.0} ms); wall {:.0} ms",
        t.total.unwrap().as_secs_f64() * 1000.0,
        t.build.unwrap().as_secs_f64() * 1000.0,
        t.spawn_to_hello.unwrap().as_secs_f64() * 1000.0,
        pressed.elapsed().as_secs_f64() * 1000.0
    );
    let h = s.play().hello().unwrap().clone();
    println!(
        "GAME hello: game {} pid {} bevy {} prism {:?} caps {:?}",
        h.game, h.pid, h.bevy, h.prism, h.capabilities
    );
    s.play().set_live_wanted(true);
    until(&mut s, 60, "the profiler and the world", |s| {
        let p = s.play();
        p.profile().is_some() && p.snapshot().is_some()
    });
    let play = s.play();
    let f = Filter {
        levels: [true; 5],
        ..Filter::default()
    };
    let (rows, total) = play.console().visible(&f, 12);
    println!("GAME console: {total} lines; the last {}:", rows.len());
    for e in &rows {
        println!(
            "  {:?} {:?} {} | {} {}",
            e.source,
            e.level,
            e.target,
            e.message,
            e.at.as_ref()
                .map(|a| format!("[{}:{}]", a.rel, a.line))
                .unwrap_or_default()
        );
    }
    let p = play.profile().unwrap();
    println!(
        "GAME profiler: {:.0} fps, mean {:.1} ms, p95 {:.1}, max {:.1}, {} entities",
        p.fps, p.mean_ms, p.p95_ms, p.max_ms, p.entities
    );
    let snap = play.snapshot().unwrap();
    println!("GAME world: {} entities, first rows:", snap.total);
    for r in snap.rows.iter().take(8) {
        println!(
            "  {} {:?} parent {:?} {:?}",
            r.id,
            r.name,
            r.parent,
            r.components.iter().take(6).collect::<Vec<_>>()
        );
    }
    println!(
        "GAME log latency: mean {:?} ms, max {:?} ms over {}",
        play.timings().log_latency_mean_ms,
        play.timings().log_latency_max_ms,
        play.timings().log_latency_count
    );
    // hot reload: a new script file (a comment only), removed again afterwards; the game's own
    // scripts are not touched (the game has a `scripts` folder)
    let script = root.join("scripts/studio_probe.gobo");
    fs::write(
        &script,
        "// written by the Studio's game test, removed at its end\n",
    )
    .unwrap();
    let _cleanup = RemoveOnDrop(script.clone());
    let saved = Instant::now();
    let events = until(&mut s, 30, "the script reload is confirmed", |s| {
        s.play().console().iter().any(|e| {
            e.source == Source::Studio
                && (e.message.starts_with("✓ scripts/studio_probe.gobo")
                    || e.message
                        .starts_with("✗ the game rejected scripts/studio_probe.gobo"))
        })
    });
    let notes: Vec<_> = events
        .iter()
        .filter_map(|e| {
            if let SessionEvent::Play(c) = e {
                Some(c.notes.clone())
            } else {
                None
            }
        })
        .flatten()
        .collect();
    println!(
        "GAME hot reload notes: {notes:?} (saved to confirmed in {:.0} ms)",
        saved.elapsed().as_secs_f64() * 1000.0
    );
    assert!(
        notes
            .iter()
            .any(|n| matches!(n.outcome, ReloadOutcome::Reloaded { .. })),
        "{notes:?}"
    );
    // stop
    let pid = s.play().pid().unwrap();
    let t = Instant::now();
    s.stop_play();
    until(&mut s, 30, "stopped", |s| !s.play().state().is_active());
    println!(
        "GAME stop: {:?} in {:.0} ms",
        s.play().state(),
        t.elapsed().as_secs_f64() * 1000.0
    );
    assert_eq!(
        *s.play().state(),
        PlayState::Stopped {
            code: None,
            by_user: true
        }
    );
    assert!(
        !std::process::Command::new("kill")
            .arg("-0")
            .arg(pid.to_string())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success(),
        "the game is gone"
    );
}
