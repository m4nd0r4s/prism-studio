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
//! * `spawn.flag`: while it exists the world has a `Bullet 1` (no origin: spawned by code); delete the
//!   file and it despawns (the Hierarchy's diff, PM1);
//! * `FIXTURE_NO_LINK=1` in the environment: runs without the link.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use prism_slp::watch::{WorldMirror, entity_delta};
use prism_slp::{
    AssetReloaded, ComponentValue, EntityRow, EntityValues, Hello, Level, LogEvent, Origin,
    RpcError, Sample, WorldSnapshot, hub, unix_ms,
};
use serde_json::{Value, json};

/// What `world.mutate_components` changed: `(entity, component path, field path) -> value`.
static EDITS: Mutex<Vec<(u64, String, String, Value)>> = Mutex::new(Vec::new());
static MIRROR: Mutex<Option<WorldMirror>> = Mutex::new(None);

fn tree() -> Vec<EntityRow> {
    let row = |id, name: &str, parent, comps: &[&str], scene: bool| EntityRow {
        id,
        name: Some(name.into()),
        parent,
        components: comps.iter().map(|c| c.to_string()).collect(),
        origin: scene.then(|| Origin {
            scene: Some("scenes/arena.scene.ron".into()),
            id: name.to_lowercase(),
        }),
    };
    let mut rows = vec![
        row(1, "World", None, &["Name", "Transform"], true),
        row(2, "Player", Some(1), &["Name", "Transform", "Health"], true),
        row(3, "Enemy", Some(1), &["Name", "Transform", "Health"], true),
    ];
    if std::path::Path::new("spawn.flag").exists() {
        rows.push(row(4, "Bullet 1", Some(1), &["Name", "Transform"], false));
    }
    rows
}

/// A field path of BRP's `mutate_components` (`.translation.x`, `.translation[0]`) applied to JSON.
fn set_path(v: &mut Value, path: &str, new: Value) {
    let mut cur = v;
    let parts: Vec<String> = path
        .replace('[', ".")
        .replace(']', "")
        .split('.')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect();
    for (i, p) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let next = match p.parse::<usize>() {
            Ok(n) => cur.get_mut(n),
            Err(_) => match p.as_str() {
                // a Vec3 is `[x, y, z]` in reflection's JSON
                "x" if cur.is_array() => cur.get_mut(0),
                "y" if cur.is_array() => cur.get_mut(1),
                "z" if cur.is_array() => cur.get_mut(2),
                k => cur.get_mut(k),
            },
        };
        let Some(next) = next else { return };
        if last {
            *next = new;
            return;
        }
        cur = next;
    }
}

fn values(id: u64) -> Option<EntityValues> {
    let row = tree().into_iter().find(|r| r.id == id)?;
    let mut e = base_values(id, &row);
    for (eid, comp, path, v) in EDITS.lock().unwrap().iter() {
        if *eid != id {
            continue;
        }
        if let Some(c) = e.components.iter_mut().find(|c| &c.path == comp)
            && let Some(val) = c.value.as_mut()
        {
            set_path(val, path, v.clone());
        }
    }
    Some(e)
}

fn base_values(id: u64, row: &EntityRow) -> EntityValues {
    EntityValues {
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
    }
}

fn modified(path: &str) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn main() {
    let started = Instant::now();
    // `FIXTURE_ENV_DUMP=<file>`: the Studio's variables as the game sees them (Run Standalone has none)
    if let Some(path) = std::env::var_os("FIXTURE_ENV_DUMP") {
        let mut out = String::new();
        for k in [
            "PRISM_STUDIO",
            "PRISM_EMBED",
            "PRISM_STUDIO_GOBO_DEBUG",
            "PRISM_SLP_PARENT",
        ] {
            out.push_str(&format!("{k}={}\n", std::env::var(k).is_ok()));
        }
        let _ = std::fs::write(path, out);
    }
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
            capabilities: [
                "logs",
                "profile",
                "world",
                "world.watch",
                "assets",
                "play.control",
            ]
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
            "prism.world.watch" => {
                let rows = tree();
                let total = rows.len() as u64;
                let cursor = p.get("cursor").and_then(Value::as_u64);
                let mut g = MIRROR.lock().unwrap();
                let m = g.get_or_insert_with(WorldMirror::default);
                Some(Ok(m.advance(cursor, rows, total, unix_ms())))
            }
            "prism.world.entity.watch" => {
                let id = p.get("id").and_then(Value::as_u64).unwrap_or(0);
                let wanted: Option<HashSet<String>> =
                    p.get("components").and_then(Value::as_array).map(|a| {
                        a.iter()
                            .filter_map(|c| c.as_str().map(str::to_string))
                            .collect()
                    });
                let known: HashMap<String, u64> = p
                    .get("known")
                    .and_then(Value::as_object)
                    .map(|o| {
                        o.iter()
                            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.parse().ok()?)))
                            .collect()
                    })
                    .unwrap_or_default();
                Some(
                    values(id)
                        .map(|e| entity_delta(&e, wanted.as_ref(), &known))
                        .ok_or_else(|| RpcError::new(-32000, "no such entity")),
                )
            }
            // what BRP does behind the token in a real game
            "world.mutate_components" => {
                let (Some(e), Some(c), Some(path), Some(v)) = (
                    p.get("entity").and_then(Value::as_u64),
                    p.get("component").and_then(Value::as_str),
                    p.get("path").and_then(Value::as_str),
                    p.get("value"),
                ) else {
                    return Some(Err(RpcError::invalid_params(
                        "entity, component, path, value",
                    )));
                };
                EDITS
                    .lock()
                    .unwrap()
                    .push((e, c.to_string(), path.to_string(), v.clone()));
                Some(Ok(Value::Null))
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
    // (a game's log does not fail when nobody reads it any more)
    let _ = std::io::Write::write_all(&mut std::io::stderr(), b"fixture: a warning on stderr\n");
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
