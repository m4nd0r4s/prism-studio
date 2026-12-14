//! The profiler's detail (session I8): what the Studio can ask a running app to measure, and what
//! comes back.
//!
//! The 250 ms [`Sample`](crate::Sample) of the event stream stays (it feeds the status bar and is
//! nearly free). Everything here is **opt-in**: the Studio sends `prism.profile.config` with the
//! analyses it wants, the app measures only those, and `prism.profile.poll` returns what was
//! measured since the last poll. With nothing on, the app collects nothing (the marks are not even
//! in its schedule).
//!
//! | Analysis | What it measures | Cost |
//! |---|---|---|
//! | [`Analysis::Breakdown`] | the frame's time per main schedule (`First` … `Last`) and the rest (render, waiting) | nine timestamps a frame |
//! | [`Analysis::Systems`] | time per system | needs a build with Bevy's `trace` feature |
//! | [`Analysis::Sets`] | time per system set the app registered (Gobo's scripts) | two timestamps a set |
//! | [`Analysis::Gpu`] | time per render pass | needs timestamp queries |
//! | [`Analysis::Archetypes`] | entities per archetype | a scan of the archetypes, per poll |
//! | [`Analysis::Memory`] | the process's resident memory and the loaded assets | a scan of the asset stores, per poll |
//! | [`Analysis::Flame`] | one captured frame as nested spans | one frame's timestamps |

use serde_json::{Value, json};

/// A measurement the Studio can turn on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Analysis {
    Breakdown,
    Systems,
    Sets,
    Gpu,
    Archetypes,
    Memory,
    Flame,
}

impl Analysis {
    pub const ALL: [Analysis; 7] = [
        Self::Breakdown,
        Self::Systems,
        Self::Sets,
        Self::Gpu,
        Self::Archetypes,
        Self::Memory,
        Self::Flame,
    ];

    /// The key on the wire and in test ids.
    pub fn key(self) -> &'static str {
        match self {
            Self::Breakdown => "breakdown",
            Self::Systems => "systems",
            Self::Sets => "sets",
            Self::Gpu => "gpu",
            Self::Archetypes => "archetypes",
            Self::Memory => "memory",
            Self::Flame => "flame",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Breakdown => "Frame breakdown",
            Self::Systems => "System timings",
            Self::Sets => "Script and set time",
            Self::Gpu => "GPU passes",
            Self::Archetypes => "Entities per archetype",
            Self::Memory => "Memory and assets",
            Self::Flame => "Frame flame graph",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == k)
    }

    /// On when a profiler is first switched on: only the one that costs a few timestamps.
    pub fn default_on(self) -> bool {
        self == Self::Breakdown
    }

    fn idx(self) -> usize {
        Self::ALL.iter().position(|a| *a == self).unwrap_or(0)
    }
}

/// What to measure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileConfig {
    /// The profiler is on at all: the frame ring is kept. Off is zero cost.
    pub active: bool,
    on: [bool; 7],
}

impl Default for ProfileConfig {
    fn default() -> Self {
        let mut on = [false; 7];
        for a in Analysis::ALL {
            on[a.idx()] = a.default_on();
        }
        Self { active: false, on }
    }
}

impl ProfileConfig {
    /// The analysis runs now: the profiler is active and its toggle is on.
    pub fn is_on(&self, a: Analysis) -> bool {
        self.active && self.on[a.idx()]
    }

    /// The analysis's own toggle (whether the profiler is active or not).
    pub fn wants(&self, a: Analysis) -> bool {
        self.on[a.idx()]
    }

    pub fn set(&mut self, a: Analysis, on: bool) {
        self.on[a.idx()] = on;
    }

    pub fn to_json(&self) -> Value {
        let mut m = serde_json::Map::new();
        for a in Analysis::ALL {
            m.insert(a.key().into(), json!(self.on[a.idx()]));
        }
        json!({"active": self.active, "analyses": Value::Object(m)})
    }

    pub fn from_json(v: &Value) -> Self {
        let mut c = Self {
            active: v.get("active").and_then(Value::as_bool).unwrap_or(false),
            ..Self::default()
        };
        if let Some(m) = v.get("analyses").and_then(Value::as_object) {
            for a in Analysis::ALL {
                if let Some(b) = m.get(a.key()).and_then(Value::as_bool) {
                    c.on[a.idx()] = b;
                }
            }
        }
        c
    }
}

/// A named duration: a schedule, a system, a set, a render pass.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Timing {
    pub name: String,
    /// Mean milliseconds per frame.
    pub ms: f32,
    /// Times it ran per frame, when that is more than the frame's one.
    pub calls: f32,
}

/// Entities that share an archetype.
#[derive(Clone, Debug, PartialEq)]
pub struct ArchetypeRow {
    /// The component types, short names, joined by `, `.
    pub label: String,
    pub components: u32,
    pub entities: u64,
}

/// What an asset store holds.
#[derive(Clone, Debug, PartialEq)]
pub struct AssetRow {
    pub kind: String,
    pub count: u64,
    /// An estimate of the bytes, 0 when the type has no cheap size.
    pub bytes: u64,
}

/// A span of the captured frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub name: String,
    /// Nesting: 0 is the frame, 1 a schedule, 2 a set or a system.
    pub depth: u8,
    pub start_us: u32,
    pub dur_us: u32,
}

/// One frame of the ring.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameRec {
    pub frame: u64,
    /// The whole frame.
    pub ms: f32,
    /// The schedules' share, in [`Detail::parts`] order (empty when the breakdown is off).
    pub parts: Vec<f32>,
}

/// The answer to `prism.profile.poll`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Detail {
    pub frame: u64,
    pub ts_ms: u64,
    /// The names of [`FrameRec::parts`].
    pub parts: Vec<String>,
    /// The frames since the cursor the poll gave.
    pub frames: Vec<FrameRec>,
    pub breakdown: Vec<Timing>,
    pub systems: Vec<Timing>,
    pub sets: Vec<Timing>,
    pub gpu: Vec<Timing>,
    pub archetypes: Vec<ArchetypeRow>,
    pub rss_mb: Option<f32>,
    pub assets: Vec<AssetRow>,
    pub flame: Vec<Span>,
    /// The frame the flame graph was captured on.
    pub flame_frame: u64,
    /// What each analysis costs, in milliseconds per frame, as the app measured its own code.
    pub overhead: Vec<(String, f32)>,
    /// Why an analysis has nothing to show (`(key, text)`).
    pub notes: Vec<(String, String)>,
    /// The configuration the app is running.
    pub config: ProfileConfig,
}

fn timings(v: &[Timing]) -> Value {
    Value::Array(
        v.iter()
            .map(|t| json!([t.name, t.ms, t.calls]))
            .collect::<Vec<_>>(),
    )
}

fn read_timings(v: Option<&Value>) -> Vec<Timing> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    let r = r.as_array()?;
                    Some(Timing {
                        name: r.first()?.as_str()?.to_string(),
                        ms: r.get(1)?.as_f64()? as f32,
                        calls: r.get(2).and_then(Value::as_f64).unwrap_or(0.0) as f32,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

impl Detail {
    pub fn to_json(&self) -> Value {
        json!({
            "frame": self.frame,
            "ts_ms": self.ts_ms,
            "parts": self.parts,
            "frames": self.frames.iter().map(|f| json!([f.frame, f.ms, f.parts])).collect::<Vec<_>>(),
            "breakdown": timings(&self.breakdown),
            "systems": timings(&self.systems),
            "sets": timings(&self.sets),
            "gpu": timings(&self.gpu),
            "archetypes": self.archetypes.iter().map(|a| json!([a.label, a.components, a.entities])).collect::<Vec<_>>(),
            "rss_mb": self.rss_mb,
            "assets": self.assets.iter().map(|a| json!([a.kind, a.count, a.bytes])).collect::<Vec<_>>(),
            "flame": self.flame.iter().map(|s| json!([s.name, s.depth, s.start_us, s.dur_us])).collect::<Vec<_>>(),
            "flame_frame": self.flame_frame,
            "overhead": self.overhead.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
            "notes": self.notes.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
            "config": self.config.to_json(),
        })
    }

    pub fn from_json(v: &Value) -> Detail {
        let arr = |k: &str| {
            v.get(k)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        let s = |x: &Value| x.as_str().unwrap_or("").to_string();
        Detail {
            frame: v.get("frame").and_then(Value::as_u64).unwrap_or(0),
            ts_ms: v.get("ts_ms").and_then(Value::as_u64).unwrap_or(0),
            parts: arr("parts").iter().map(s).collect(),
            frames: arr("frames")
                .iter()
                .filter_map(|r| {
                    let r = r.as_array()?;
                    Some(FrameRec {
                        frame: r.first()?.as_u64()?,
                        ms: r.get(1)?.as_f64()? as f32,
                        parts: r
                            .get(2)
                            .and_then(Value::as_array)
                            .map(|p| {
                                p.iter()
                                    .filter_map(|x| x.as_f64())
                                    .map(|x| x as f32)
                                    .collect()
                            })
                            .unwrap_or_default(),
                    })
                })
                .collect(),
            breakdown: read_timings(v.get("breakdown")),
            systems: read_timings(v.get("systems")),
            sets: read_timings(v.get("sets")),
            gpu: read_timings(v.get("gpu")),
            archetypes: arr("archetypes")
                .iter()
                .filter_map(|r| {
                    let r = r.as_array()?;
                    Some(ArchetypeRow {
                        label: s(r.first()?),
                        components: r.get(1)?.as_u64()? as u32,
                        entities: r.get(2)?.as_u64()?,
                    })
                })
                .collect(),
            rss_mb: v.get("rss_mb").and_then(Value::as_f64).map(|x| x as f32),
            assets: arr("assets")
                .iter()
                .filter_map(|r| {
                    let r = r.as_array()?;
                    Some(AssetRow {
                        kind: s(r.first()?),
                        count: r.get(1)?.as_u64()?,
                        bytes: r.get(2)?.as_u64()?,
                    })
                })
                .collect(),
            flame: arr("flame")
                .iter()
                .filter_map(|r| {
                    let r = r.as_array()?;
                    Some(Span {
                        name: s(r.first()?),
                        depth: r.get(1)?.as_u64()? as u8,
                        start_us: r.get(2)?.as_u64()? as u32,
                        dur_us: r.get(3)?.as_u64()? as u32,
                    })
                })
                .collect(),
            flame_frame: v.get("flame_frame").and_then(Value::as_u64).unwrap_or(0),
            overhead: arr("overhead")
                .iter()
                .filter_map(|r| {
                    let r = r.as_array()?;
                    Some((s(r.first()?), r.get(1)?.as_f64()? as f32))
                })
                .collect(),
            notes: arr("notes")
                .iter()
                .filter_map(|r| {
                    let r = r.as_array()?;
                    Some((s(r.first()?), s(r.get(1)?)))
                })
                .collect(),
            config: v
                .get("config")
                .map(ProfileConfig::from_json)
                .unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_and_detail_round_trip() {
        let mut c = ProfileConfig::default();
        assert!(
            !c.is_on(Analysis::Breakdown),
            "inactive means nothing is on"
        );
        c.active = true;
        c.set(Analysis::Memory, true);
        assert!(c.is_on(Analysis::Breakdown) && c.is_on(Analysis::Memory));
        assert!(!c.is_on(Analysis::Systems));
        assert_eq!(ProfileConfig::from_json(&c.to_json()), c);
        let d = Detail {
            frame: 9,
            parts: vec!["Update".into()],
            frames: vec![FrameRec {
                frame: 8,
                ms: 4.5,
                parts: vec![1.0],
            }],
            breakdown: vec![Timing {
                name: "Update".into(),
                ms: 1.0,
                calls: 0.0,
            }],
            archetypes: vec![ArchetypeRow {
                label: "Transform".into(),
                components: 1,
                entities: 3,
            }],
            flame: vec![Span {
                name: "Update".into(),
                depth: 1,
                start_us: 5,
                dur_us: 100,
            }],
            overhead: vec![("breakdown".into(), 0.01)],
            notes: vec![("gpu".into(), "no timestamp queries".into())],
            config: c,
            ..Detail::default()
        };
        assert_eq!(Detail::from_json(&d.to_json()), d);
    }
}
