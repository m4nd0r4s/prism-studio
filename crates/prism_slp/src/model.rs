//! What crosses the link: log events, profiler samples, asset reloads and the hello.
//!
//! Plain structs with hand-written JSON (no serde derive: this crate builds in a second).

use serde_json::{Value, json};

/// Milliseconds since the Unix epoch.
pub fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// How loud a log event is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    /// Every level, quietest first.
    pub const ALL: [Level; 5] = [
        Level::Trace,
        Level::Debug,
        Level::Info,
        Level::Warn,
        Level::Error,
    ];

    /// `"INFO"`.
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Trace => "TRACE",
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }

    /// Reads `INFO`, `info`, `warning`, `err`…
    pub fn parse(s: &str) -> Option<Level> {
        Some(match s.trim().to_ascii_uppercase().as_str() {
            "TRACE" => Level::Trace,
            "DEBUG" => Level::Debug,
            "INFO" => Level::Info,
            "WARN" | "WARNING" => Level::Warn,
            "ERROR" | "ERR" => Level::Error,
            _ => return None,
        })
    }
}

/// One log event of the game.
#[derive(Clone, Debug, PartialEq)]
pub struct LogEvent {
    /// When the game made it (Unix ms).
    pub ts_ms: u64,
    pub level: Level,
    /// The `tracing` target (`volley::logic`, `gobo`).
    pub target: String,
    pub message: String,
    /// The Rust place, as `tracing` knows it (`src/logic.rs`, `line`).
    pub file: Option<String>,
    pub line: Option<u32>,
    /// The other fields (`script=scripts/game.gobo:17`), in order.
    pub fields: Vec<(String, String)>,
}

impl LogEvent {
    pub fn new(level: Level, target: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ts_ms: unix_ms(),
            level,
            target: target.into(),
            message: message.into(),
            file: None,
            line: None,
            fields: Vec::new(),
        }
    }

    pub fn to_json(&self, seq: u64) -> Value {
        let mut v = json!({
            "seq": seq,
            "ts_ms": self.ts_ms,
            "level": self.level.as_str(),
            "target": self.target,
            "message": self.message,
        });
        if let Some(f) = &self.file {
            v["file"] = json!(f);
        }
        if let Some(l) = self.line {
            v["line"] = json!(l);
        }
        if !self.fields.is_empty() {
            v["fields"] = Value::Array(self.fields.iter().map(|(k, x)| json!([k, x])).collect());
        }
        v
    }

    pub fn from_json(v: &Value) -> Option<LogEvent> {
        Some(LogEvent {
            ts_ms: v.get("ts_ms")?.as_u64()?,
            level: Level::parse(v.get("level")?.as_str()?)?,
            target: v.get("target")?.as_str()?.to_string(),
            message: v.get("message")?.as_str()?.to_string(),
            file: v.get("file").and_then(Value::as_str).map(str::to_string),
            line: v.get("line").and_then(Value::as_u64).map(|l| l as u32),
            fields: v
                .get("fields")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|p| {
                            let p = p.as_array()?;
                            Some((
                                p.first()?.as_str()?.to_string(),
                                p.get(1)?.as_str()?.to_string(),
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
    }
}

/// What the profiler strip shows: the last window of frames.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub ts_ms: u64,
    /// Frames since the game started.
    pub frame: u64,
    pub fps: f32,
    pub mean_ms: f32,
    pub p95_ms: f32,
    pub max_ms: f32,
    /// Entities in the world.
    pub entities: u64,
}

impl Sample {
    pub fn to_json(&self, seq: u64) -> Value {
        json!({
            "seq": seq, "ts_ms": self.ts_ms, "frame": self.frame, "fps": self.fps,
            "mean_ms": self.mean_ms, "p95_ms": self.p95_ms, "max_ms": self.max_ms,
            "entities": self.entities,
        })
    }

    pub fn from_json(v: &Value) -> Option<Sample> {
        let f = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        Some(Sample {
            ts_ms: v.get("ts_ms")?.as_u64()?,
            frame: v.get("frame").and_then(Value::as_u64).unwrap_or(0),
            fps: f("fps"),
            mean_ms: f("mean_ms"),
            p95_ms: f("p95_ms"),
            max_ms: f("max_ms"),
            entities: v.get("entities").and_then(Value::as_u64).unwrap_or(0),
        })
    }
}

/// An asset the game's file watcher reloaded.
#[derive(Clone, Debug, PartialEq)]
pub struct AssetReloaded {
    pub ts_ms: u64,
    /// The asset path as the asset server has it (relative to the asset root).
    pub path: String,
    /// What kind of asset (`Image`, `Shader`, a Prism type).
    pub kind: String,
}

impl AssetReloaded {
    pub fn to_json(&self, seq: u64) -> Value {
        json!({"seq": seq, "ts_ms": self.ts_ms, "path": self.path, "kind": self.kind})
    }

    pub fn from_json(v: &Value) -> Option<AssetReloaded> {
        Some(AssetReloaded {
            ts_ms: v.get("ts_ms")?.as_u64()?,
            path: v.get("path")?.as_str()?.to_string(),
            kind: v
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        })
    }
}

/// The answer to `prism.hello`: who the game is and what it can do.
#[derive(Clone, Debug, PartialEq)]
pub struct Hello {
    /// The protocol version (`slp/1`).
    pub slp: u32,
    /// The game's name (its Cargo package).
    pub game: String,
    pub pid: u32,
    /// The Bevy minor the game was built with (`0.20`).
    pub bevy: String,
    /// The Prism minor, when the game knows it.
    pub prism: Option<String>,
    /// The game's working directory (its project).
    pub project_path: String,
    /// What the game answers: `["logs", "profile", "world", "assets", "brp"]`.
    pub capabilities: Vec<String>,
    /// A hash of the game's type registry, if it computed one.
    pub schema_hash: Option<String>,
    /// When the game started (Unix ms).
    pub started_ms: u64,
}

impl Hello {
    pub fn to_json(&self) -> Value {
        json!({
            "slp": self.slp, "game": self.game, "pid": self.pid, "bevy": self.bevy,
            "prism": self.prism, "project_path": self.project_path,
            "capabilities": self.capabilities, "schema_hash": self.schema_hash,
            "started_ms": self.started_ms, "now_ms": unix_ms(),
        })
    }

    pub fn from_json(v: &Value) -> Option<Hello> {
        Some(Hello {
            slp: v.get("slp")?.as_u64()? as u32,
            game: v.get("game")?.as_str()?.to_string(),
            pid: v.get("pid").and_then(Value::as_u64).unwrap_or(0) as u32,
            bevy: v
                .get("bevy")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            prism: v.get("prism").and_then(Value::as_str).map(str::to_string),
            project_path: v
                .get("project_path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            capabilities: v
                .get("capabilities")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            schema_hash: v
                .get("schema_hash")
                .and_then(Value::as_str)
                .map(str::to_string),
            started_ms: v.get("started_ms").and_then(Value::as_u64).unwrap_or(0),
        })
    }
}

/// One entity of the world mirror.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityRow {
    /// `Entity::to_bits`.
    pub id: u64,
    pub name: Option<String>,
    pub parent: Option<u64>,
    /// The short names of its components.
    pub components: Vec<String>,
    /// Where it came from: a scene document, or `None` for an entity spawned by code (Rust or
    /// Gobo) that has no document counterpart.
    pub origin: Option<Origin>,
}

/// An entity `prism_scene::spawn` made from a scene document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    /// The scene's project-relative path, when the game knows it.
    pub scene: Option<String>,
    /// The entity's id in the document (`SceneEntityId`; `pedestal_a.crystal` inside an instance).
    pub id: String,
}

impl EntityRow {
    pub fn to_json(&self) -> Value {
        let mut v = json!({"id": self.id, "name": self.name, "parent": self.parent, "components": self.components});
        if let Some(o) = &self.origin {
            v["origin"] = json!({"scene": o.scene, "id": o.id});
        }
        v
    }

    pub fn from_json(v: &Value) -> Option<EntityRow> {
        Some(EntityRow {
            id: v.get("id")?.as_u64()?,
            name: v.get("name").and_then(Value::as_str).map(str::to_string),
            parent: v.get("parent").and_then(Value::as_u64),
            components: v
                .get("components")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            origin: v.get("origin").and_then(|o| {
                Some(Origin {
                    id: o.get("id")?.as_str()?.to_string(),
                    scene: o.get("scene").and_then(Value::as_str).map(str::to_string),
                })
            }),
        })
    }
}

/// `prism.world.snapshot`: the entities (capped) and how many there are in all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldSnapshot {
    pub total: u64,
    pub rows: Vec<EntityRow>,
    /// The game's time when it was taken (Unix ms).
    pub ts_ms: u64,
}

impl WorldSnapshot {
    pub fn to_json(&self) -> Value {
        json!({"total": self.total, "ts_ms": self.ts_ms, "rows": self.rows.iter().map(EntityRow::to_json).collect::<Vec<_>>()})
    }

    pub fn from_json(v: &Value) -> Option<WorldSnapshot> {
        Some(WorldSnapshot {
            total: v.get("total")?.as_u64()?,
            ts_ms: v.get("ts_ms").and_then(Value::as_u64).unwrap_or(0),
            rows: v
                .get("rows")?
                .as_array()?
                .iter()
                .filter_map(EntityRow::from_json)
                .collect(),
        })
    }
}

/// One component of an entity as the game reflects it.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentValue {
    /// The short name (`Transform`).
    pub name: String,
    /// The full type path.
    pub path: String,
    /// The value as reflection serialises it; `None` for a component that is not reflected.
    pub value: Option<Value>,
}

/// `prism.world.entity`: the live values of one entity (read-only).
#[derive(Clone, Debug, PartialEq)]
pub struct EntityValues {
    pub id: u64,
    pub name: Option<String>,
    pub components: Vec<ComponentValue>,
}

impl EntityValues {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "name": self.name,
            "components": self.components.iter().map(|c| json!({"name": c.name, "path": c.path, "value": c.value})).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(v: &Value) -> Option<EntityValues> {
        Some(EntityValues {
            id: v.get("id")?.as_u64()?,
            name: v.get("name").and_then(Value::as_str).map(str::to_string),
            components: v
                .get("components")?
                .as_array()?
                .iter()
                .filter_map(|c| {
                    Some(ComponentValue {
                        name: c.get("name")?.as_str()?.to_string(),
                        path: c
                            .get("path")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        value: c.get("value").filter(|v| !v.is_null()).cloned(),
                    })
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_round_trip_through_json() {
        let mut e = LogEvent::new(Level::Warn, "volley::logic", "hit");
        e.file = Some("src/logic.rs".into());
        e.line = Some(12);
        e.fields
            .push(("script".into(), "scripts/game.gobo:17".into()));
        assert_eq!(LogEvent::from_json(&e.to_json(3)), Some(e));
        let s = Sample {
            ts_ms: 5,
            frame: 9,
            fps: 60.0,
            mean_ms: 16.5,
            p95_ms: 17.0,
            max_ms: 20.0,
            entities: 12,
        };
        assert_eq!(Sample::from_json(&s.to_json(1)), Some(s));
        let a = AssetReloaded {
            ts_ms: 1,
            path: "materials/rock.mat.ron".into(),
            kind: "Material".into(),
        };
        assert_eq!(AssetReloaded::from_json(&a.to_json(1)), Some(a));
    }

    #[test]
    fn levels_parse_in_any_case() {
        assert_eq!(Level::parse("warning"), Some(Level::Warn));
        assert_eq!(Level::parse(" Err "), Some(Level::Error));
        assert_eq!(Level::parse("loud"), None);
        assert!(Level::Error > Level::Info);
    }

    #[test]
    fn a_hello_and_a_snapshot_round_trip() {
        let h = Hello {
            slp: 1,
            game: "volley".into(),
            pid: 7,
            bevy: "0.20".into(),
            prism: None,
            project_path: "/p".into(),
            capabilities: vec!["logs".into()],
            schema_hash: None,
            started_ms: 3,
        };
        assert_eq!(Hello::from_json(&h.to_json()), Some(h));
        let w = WorldSnapshot {
            total: 2,
            ts_ms: 4,
            rows: vec![EntityRow {
                id: 1,
                name: Some("a".into()),
                parent: None,
                components: vec!["Transform".into()],
                origin: Some(Origin {
                    scene: Some("scenes/arena.scene.ron".into()),
                    id: "ship".into(),
                }),
            }],
        };
        assert_eq!(WorldSnapshot::from_json(&w.to_json()), Some(w));
    }
}
