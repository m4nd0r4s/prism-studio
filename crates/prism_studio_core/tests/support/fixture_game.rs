//! A small game for the tests and the scripted check: it needs nothing but `prism_slp`.
//!
//! It links to the Studio when launched by it, logs on every channel, answers the world methods
//! with a made-up tree, and misbehaves on request (files in its working directory):
//!
//! * `crash.flag`: panics 1.2 s after it starts (exit code 101, a message on stderr);
//! * `abort.flag`: aborts (a signal);
//! * `assets/hot.txt`: when its modification time changes it reports an asset reload of `hot.txt`
//!   (a path relative to the asset root, as Bevy's asset server has it);
//! * `assets/materials/glow.mat.ron`: the same for a material (S6), kind `DynamicSurfaceMaterial`;
//! * `FIXTURE_NO_LINK=1` in the environment: runs without the link.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use prism_slp::{
    AssetReloaded, ComponentValue, EntityRow, EntityValues, Hello, Level, LogEvent, RpcError,
    Sample, WorldSnapshot, hub, unix_ms,
};
use serde_json::json;

fn tree() -> Vec<EntityRow> {
    let row = |id, name: &str, parent, comps: &[&str]| EntityRow {
        id,
        name: Some(name.into()),
        parent,
        components: comps.iter().map(|c| c.to_string()).collect(),
    };
    vec![
        row(1, "World", None, &["Name", "Transform"]),
        row(2, "Player", Some(1), &["Name", "Transform", "Health"]),
        row(3, "Enemy", Some(1), &["Name", "Transform", "Health"]),
    ]
}

fn values(id: u64) -> Option<EntityValues> {
    let row = tree().into_iter().find(|r| r.id == id)?;
    Some(EntityValues {
        id,
        name: row.name.clone(),
        components: vec![
            ComponentValue {
                name: "Transform".into(),
                path: "bevy_transform::components::transform::Transform".into(),
                value: Some(
                    json!({"translation": [id as f64, 0.5, 0.0], "scale": [1.0, 1.0, 1.0]}),
                ),
            },
            ComponentValue {
                name: "Health".into(),
                path: "fixture::Health".into(),
                value: Some(json!({"current": 80.0, "max": 100.0})),
            },
        ],
    })
}

fn modified(path: &str) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn main() {
    let started = Instant::now();
    let _server = if std::env::var_os("FIXTURE_NO_LINK").is_some() {
        None
    } else {
        let hello = Hello {
            slp: prism_slp::PROTOCOL,
            game: "fixture".into(),
            pid: std::process::id(),
            bevy: "0.20".into(),
            prism: None,
            project_path: std::env::current_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            capabilities: ["logs", "profile", "world", "assets", "play.control"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            schema_hash: None,
            started_ms: unix_ms(),
        };
        let handler: prism_slp::Handler = Arc::new(|m, p| match m {
            "prism.world.snapshot" => {
                let rows = tree();
                Some(Ok(WorldSnapshot {
                    total: rows.len() as u64,
                    rows,
                    ts_ms: unix_ms(),
                }
                .to_json()))
            }
            "prism.world.entity" => {
                let id = p.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
                Some(
                    values(id)
                        .map(|e| e.to_json())
                        .ok_or_else(|| RpcError::new(-32000, "no such entity")),
                )
            }
            "prism.play.control" => {
                let paused = match p.get("action").and_then(|v| v.as_str()) {
                    Some("pause") | Some("step") => true,
                    Some("resume") => false,
                    _ => return Some(Err(RpcError::invalid_params("action"))),
                };
                Some(Ok(serde_json::json!({ "paused": paused })))
            }
            _ => None,
        });
        prism_slp::start_from_env(hello, handler, None)
    };
    println!("fixture: hello from stdout");
    eprintln!("fixture: a warning on stderr");
    let hub = hub();
    if hub.enabled() {
        let mut e = LogEvent::new(Level::Info, "fixture", "fixture started");
        e.file = Some("src/main.rs".into());
        e.line = Some(1);
        hub.log(e);
        hub.log(LogEvent::new(Level::Warn, "fixture::fuel", "low fuel"));
    }
    let crash = std::path::Path::new("crash.flag").exists();
    let abort = std::path::Path::new("abort.flag").exists();
    let mut hot_seen = modified("assets/hot.txt");
    // What a Bevy game with Bevy's file watcher and `studio_watch_asset::<DynamicSurfaceMaterial>()`
    // would say when a material of the project is saved (S6): the fixture is not a Bevy app, so it
    // watches the file itself.
    let mut mat_seen = modified("assets/materials/glow.mat.ron");
    let mut frame = 0u64;
    let mut last_sample = Instant::now();
    let mut last_second = Instant::now();
    let mut ticks = 0u64;
    loop {
        std::thread::sleep(Duration::from_millis(16));
        frame += 1;
        if last_sample.elapsed() >= Duration::from_millis(250) {
            last_sample = Instant::now();
            hub.profile(Sample {
                ts_ms: unix_ms(),
                frame,
                fps: 62.5,
                mean_ms: 16.0,
                p95_ms: 17.0,
                max_ms: 19.0,
                entities: 3,
            });
        }
        if last_second.elapsed() >= Duration::from_secs(1) {
            last_second = Instant::now();
            ticks += 1;
            hub.log(LogEvent::new(
                Level::Debug,
                "fixture",
                format!("tick {ticks}"),
            ));
            println!("fixture: tick {ticks}");
        }
        let now = modified("assets/hot.txt");
        if now != hot_seen {
            hot_seen = now;
            hub.asset_reloaded(AssetReloaded {
                ts_ms: unix_ms(),
                path: "hot.txt".into(),
                kind: "Text".into(),
            });
        }
        let now = modified("assets/materials/glow.mat.ron");
        if now != mat_seen {
            mat_seen = now;
            hub.asset_reloaded(AssetReloaded {
                ts_ms: unix_ms(),
                path: "materials/glow.mat.ron".into(),
                kind: "DynamicSurfaceMaterial".into(),
            });
        }
        if crash && started.elapsed() > Duration::from_millis(1200) {
            panic!("fixture crash on purpose");
        }
        if abort && started.elapsed() > Duration::from_millis(1200) {
            std::process::abort();
        }
        if started.elapsed() > Duration::from_secs(120) {
            return;
        }
    }
}
