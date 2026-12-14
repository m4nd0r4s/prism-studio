//! The profiler's collector (session I8), shared by a game over the link and by the Studio itself.
//!
//! **Off costs (next to) nothing.** The collector is a set of tiny *mark* schedules. Bevy's `Main`
//! holds the [`MainScheduleOrder`] while it runs, so the labels are placed in it once, when the
//! plugin is built; while the profiler is off there is no schedule behind a label (`Main` pays one
//! failed lookup per label, nine in all) and nothing is measured; turning an analysis on gives the
//! marks their schedules, turning everything off removes them again. The archetype scan and the memory read run only inside a poll, which the Studio sends only
//! while its Profiler tab shows an analysis that needs them.
//!
//! What is measured (see [`prism_slp::profile`] for the wire form):
//!
//! * **Breakdown**: a mark before each main schedule and one after `Last` time every schedule; what
//!   is left of the frame (`Time<Real>` delta) is "Render and wait". With the breakdown off but the
//!   profiler on, only the last mark stays and the ring holds frame times.
//! * **Flame**: the marks of one frame (plus the sets) as nested spans, captured on request.
//! * **Sets**: [`ProfilerExt::profile_set`] times a system set the app names (Gobo's script stage)
//!   with two systems that run only while the analysis is on.
//! * **Archetypes**, **Memory**: read at poll time.
//! * **GPU**: Bevy's render diagnostics, when the app added `RenderDiagnosticsPlugin`.
//! * **Systems**: needs Bevy's `trace` feature, which this build does not have: the analysis says so.
//!
//! **Overhead** is what the collector measures of its own code (the mark systems, the scans),
//! in milliseconds per frame. It does not include the schedule executor's own dispatch of the
//! marks (microseconds).

use std::collections::{HashMap, VecDeque};
use std::time::Instant;

use bevy::app::MainScheduleOrder;
use bevy::diagnostic::DiagnosticsStore;
use bevy::ecs::component::ComponentId;
use bevy::ecs::schedule::{IntoScheduleConfigs, Schedule, ScheduleLabel, SystemSet};
use bevy::prelude::*;
use prism_slp::profile::{
    Analysis, ArchetypeRow, AssetRow, Detail, FrameRec, ProfileConfig, Span, Timing,
};
use prism_slp::unix_ms;

/// How many frames the ring keeps.
pub const RING: usize = 600;
/// How many frames the means are taken over.
const WINDOW: usize = 120;

/// The schedules the marks sit before, in order, and the mark after the last.
const PARTS: [&str; 8] = [
    "First",
    "PreUpdate",
    "StateTransition",
    "RunFixedMainLoop",
    "Update",
    "SpawnScene",
    "PostUpdate",
    "Last",
];
const MARKS: usize = PARTS.len() + 1;

#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
struct Mark(u8);

/// What the collector keeps.
#[derive(Resource)]
pub struct Profiler {
    cfg: ProfileConfig,
    installed: [bool; MARKS],
    stamps: [Option<Instant>; MARKS],
    ring: VecDeque<FrameRec>,
    frame: u64,
    own_ns: HashMap<&'static str, (u128, u64)>,
    sets: HashMap<&'static str, SetAcc>,
    flame_armed: bool,
    flame: Vec<Span>,
    flame_frame: u64,
    rss: Option<(Instant, f32)>,
}

#[derive(Default)]
struct SetAcc {
    begin: Option<Instant>,
    frames: VecDeque<f32>,
    this_frame_ns: u128,
    spans: Vec<(Instant, Instant)>,
}

impl Default for Profiler {
    fn default() -> Self {
        Self {
            cfg: ProfileConfig::default(),
            installed: [false; MARKS],
            stamps: [None; MARKS],
            ring: VecDeque::new(),
            frame: 0,
            own_ns: HashMap::new(),
            sets: HashMap::new(),
            flame_armed: false,
            flame: Vec::new(),
            flame_frame: 0,
            rss: None,
        }
    }
}

impl Profiler {
    /// What the profiler is set to.
    pub fn config(&self) -> &ProfileConfig {
        &self.cfg
    }

    /// Marks that are in the schedule now.
    pub fn marks_installed(&self) -> usize {
        self.installed.iter().filter(|b| **b).count()
    }

    /// The frames kept.
    pub fn ring(&self) -> &VecDeque<FrameRec> {
        &self.ring
    }

    /// Frames recorded since it was turned on.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    fn own(&mut self, key: &'static str, ns: u128) {
        let e = self.own_ns.entry(key).or_default();
        e.0 += ns;
        e.1 += 1;
    }
}

/// Adds the collector's resource and puts the marks' labels in the main schedule's order.
///
/// Bevy's `Main` takes the order out of the world while it runs, so the order cannot change
/// mid-frame: the labels are placed once, here, and what an analysis turns on and off is the
/// **schedule behind a label** ([`apply`] adds it to, or removes it from, `Schedules`). A label
/// without a schedule costs `Main` one failed lookup (a hash probe).
pub struct ProfilerPlugin;

impl Plugin for ProfilerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Profiler>();
        let mut order = app.world_mut().resource_mut::<MainScheduleOrder>();
        #[allow(clippy::needless_range_loop)] // `i` is the mark's number too
        for i in 0..MARKS {
            let label = Mark(i as u8).intern();
            if order.labels.contains(&label) {
                continue;
            }
            if i < PARTS.len() {
                if let Some(at) = order.labels.iter().position(|l| label_is(l, PARTS[i])) {
                    order.labels.insert(at, label);
                }
            } else if let Some(at) = order
                .labels
                .iter()
                .position(|l| label_is(l, PARTS[PARTS.len() - 1]))
            {
                order.labels.insert(at + 1, label);
            }
        }
    }
}

/// Which marks a configuration needs: none when off, the last one (frame times) when only the ring
/// is wanted, all of them for the breakdown or a flame graph.
fn wanted(cfg: &ProfileConfig) -> [bool; MARKS] {
    let mut w = [false; MARKS];
    if !cfg.active {
        return w;
    }
    w[MARKS - 1] = true;
    if cfg.is_on(Analysis::Breakdown) || cfg.is_on(Analysis::Flame) {
        w = [true; MARKS];
    }
    w
}

fn label_is(l: &bevy::ecs::schedule::InternedScheduleLabel, name: &str) -> bool {
    format!("{l:?}") == name
}

/// Applies a configuration: gives each mark its schedule, or takes it away (off runs nothing).
pub fn apply(world: &mut World, cfg: ProfileConfig) {
    let want = wanted(&cfg);
    let mut p = world.remove_resource::<Profiler>().unwrap_or_default();
    let was_active = p.cfg.active;
    p.cfg = cfg;
    {
        let mut schedules = world.resource_mut::<Schedules>();
        for (i, want) in want.iter().enumerate() {
            let label = Mark(i as u8);
            let has = schedules.contains(label.clone());
            if *want && !has {
                let mut schedule = Schedule::new(label);
                schedule.add_systems(mark(i));
                schedules.insert(schedule);
            } else if !*want && has {
                schedules.remove(label);
            }
        }
    }
    p.installed = want;
    if !p.cfg.active || !was_active {
        p.ring.clear();
        p.own_ns.clear();
        p.stamps = [None; MARKS];
    }
    if !p.cfg.is_on(Analysis::Sets) {
        for s in p.sets.values_mut() {
            *s = SetAcc::default();
        }
    }
    world.insert_resource(p);
}

fn mark(i: usize) -> impl FnMut(&mut World) {
    move |world: &mut World| {
        let t0 = Instant::now();
        let delta = world.get_resource::<Time<Real>>().map(|t| t.delta_secs());
        let Some(mut p) = world.get_resource_mut::<Profiler>() else {
            return;
        };
        p.stamps[i] = Some(t0);
        if i == MARKS - 1 {
            p.frame += 1;
            let ms = delta.unwrap_or(0.0) * 1000.0;
            let breakdown = p.installed[0];
            let mut parts = Vec::new();
            if breakdown {
                let mut sum = 0.0;
                for k in 0..PARTS.len() {
                    // a schedule the app does not have (no `SpawnScene` without scenes) has no
                    // mark: its neighbour's span runs to the next mark that exists
                    let next = p.stamps[k + 1..].iter().flatten().next();
                    let d = match (p.stamps[k], next) {
                        (Some(a), Some(b)) => b.duration_since(a).as_secs_f32() * 1000.0,
                        _ => 0.0,
                    };
                    sum += d;
                    parts.push(d);
                }
                parts.push((ms - sum).max(0.0));
            }
            let frame = p.frame;
            if p.ring.len() == RING {
                p.ring.pop_front();
            }
            p.ring.push_back(FrameRec { frame, ms, parts });
            for s in p.sets.values_mut() {
                let ms = s.this_frame_ns as f32 / 1.0e6;
                s.this_frame_ns = 0;
                if s.frames.len() == WINDOW {
                    s.frames.pop_front();
                }
                s.frames.push_back(ms);
            }
            if p.flame_armed && breakdown {
                p.flame_armed = false;
                let origin = p.stamps[0].unwrap_or(t0);
                let us = |t: Instant| t.saturating_duration_since(origin).as_micros() as u32;
                let mut spans = vec![Span {
                    name: "Frame".into(),
                    depth: 0,
                    start_us: 0,
                    dur_us: us(t0),
                }];
                #[allow(clippy::needless_range_loop)] // `k` indexes the stamps
                for k in 0..PARTS.len() {
                    if let (Some(a), Some(b)) = (
                        p.stamps[k],
                        p.stamps[k + 1..].iter().flatten().next().copied(),
                    ) {
                        spans.push(Span {
                            name: PARTS[k].into(),
                            depth: 1,
                            start_us: us(a),
                            dur_us: b.duration_since(a).as_micros() as u32,
                        });
                    }
                }
                let sets: Vec<(&'static str, Vec<(Instant, Instant)>)> =
                    p.sets.iter().map(|(n, s)| (*n, s.spans.clone())).collect();
                for (name, list) in sets {
                    for (a, b) in list {
                        spans.push(Span {
                            name: name.into(),
                            depth: 2,
                            start_us: us(a),
                            dur_us: b.duration_since(a).as_micros() as u32,
                        });
                    }
                }
                p.flame = spans;
                p.flame_frame = frame;
            }
            for s in p.sets.values_mut() {
                s.spans.clear();
            }
        }
        let own = t0.elapsed().as_nanos();
        let key = if p.cfg.wants(Analysis::Breakdown) {
            "breakdown"
        } else {
            "ring"
        };
        p.own(key, own);
    }
}

/// Names a system set to time: its time shows under *Script and set time*.
pub trait ProfilerExt {
    fn profile_set<S: SystemSet + Clone>(&mut self, set: S, name: &'static str) -> &mut Self;
}

impl ProfilerExt for App {
    fn profile_set<S: SystemSet + Clone>(&mut self, set: S, name: &'static str) -> &mut Self {
        fn on(p: Option<Res<Profiler>>) -> bool {
            p.is_some_and(|p| p.cfg.is_on(Analysis::Sets))
        }
        self.add_systems(
            Update,
            (
                (move |mut p: ResMut<Profiler>| {
                    p.sets.entry(name).or_default().begin = Some(Instant::now());
                })
                .before(set.clone())
                .run_if(on),
                (move |mut p: ResMut<Profiler>| {
                    let end = Instant::now();
                    let s = p.sets.entry(name).or_default();
                    if let Some(b) = s.begin.take() {
                        s.this_frame_ns += end.duration_since(b).as_nanos();
                        s.spans.push((b, end));
                    }
                    let own = end.elapsed().as_nanos();
                    p.own("sets", own);
                })
                .after(set)
                .run_if(on),
            ),
        )
    }
}

fn mean(v: &VecDeque<f32>) -> f32 {
    if v.is_empty() {
        0.0
    } else {
        v.iter().sum::<f32>() / v.len() as f32
    }
}

/// Answers a poll: the frames since `since`, and whatever each analysis that is on measured.
pub fn poll(world: &mut World, since: u64, capture: bool) -> Detail {
    let t_poll = Instant::now();
    let mut p = world.remove_resource::<Profiler>().unwrap_or_default();
    if capture && p.cfg.is_on(Analysis::Flame) {
        p.flame_armed = true;
    }
    let cfg = p.cfg.clone();
    let mut d = Detail {
        frame: p.frame,
        ts_ms: unix_ms(),
        config: cfg.clone(),
        ..Detail::default()
    };
    if cfg.active {
        d.frames = p.ring.iter().filter(|f| f.frame > since).cloned().collect();
    }
    if cfg.is_on(Analysis::Breakdown) {
        d.parts = PARTS
            .iter()
            .map(|s| s.to_string())
            .chain(["Render and wait".to_string()])
            .collect();
        let last: Vec<&FrameRec> = p.ring.iter().rev().take(WINDOW).collect();
        let n = last.iter().filter(|f| !f.parts.is_empty()).count().max(1) as f32;
        d.breakdown = d
            .parts
            .iter()
            .enumerate()
            .map(|(i, name)| Timing {
                name: name.clone(),
                ms: last.iter().filter_map(|f| f.parts.get(i)).sum::<f32>() / n,
                calls: 0.0,
            })
            .collect();
    }
    if cfg.is_on(Analysis::Sets) {
        d.sets = p
            .sets
            .iter()
            .map(|(n, s)| Timing {
                name: n.to_string(),
                ms: mean(&s.frames),
                calls: 0.0,
            })
            .collect();
        d.sets.sort_by(|a, b| b.ms.total_cmp(&a.ms));
        if d.sets.is_empty() {
            d.notes.push((
                "sets".into(),
                "The app named no set to time (`App::profile_set`). Gobo's script stage is the one a game names.".into(),
            ));
        }
    }
    if cfg.is_on(Analysis::Systems) {
        d.notes.push((
            "systems".into(),
            "Per-system timings need Bevy's `trace` feature, which this build does not have."
                .into(),
        ));
    }
    if cfg.is_on(Analysis::Flame) {
        d.flame = p.flame.clone();
        d.flame_frame = p.flame_frame;
    }
    if cfg.is_on(Analysis::Gpu) {
        match world.get_resource::<DiagnosticsStore>() {
            Some(store) => {
                d.gpu = store
                    .iter()
                    .filter(|x| x.path().as_str().starts_with("render/"))
                    .filter(|x| x.path().as_str().ends_with("elapsed_gpu"))
                    .filter_map(|x| {
                        Some(Timing {
                            name: x
                                .path()
                                .as_str()
                                .trim_start_matches("render/")
                                .trim_end_matches("/elapsed_gpu")
                                .to_string(),
                            ms: x.average()? as f32,
                            calls: 0.0,
                        })
                    })
                    .collect();
                d.gpu.sort_by(|a, b| b.ms.total_cmp(&a.ms));
                if d.gpu.is_empty() {
                    d.notes.push((
                        "gpu".into(),
                        "No GPU pass timings: the app did not add `RenderDiagnosticsPlugin`, or the adapter has no timestamp queries.".into(),
                    ));
                }
            }
            None => d.notes.push((
                "gpu".into(),
                "No diagnostics store: the app did not add `DiagnosticsPlugin`.".into(),
            )),
        }
    }
    if cfg.is_on(Analysis::Archetypes) {
        let t = Instant::now();
        d.archetypes = archetypes(world);
        p.own("archetypes", t.elapsed().as_nanos());
    }
    if cfg.is_on(Analysis::Memory) {
        let t = Instant::now();
        d.rss_mb = resident_mb(&mut p);
        d.assets = assets(world);
        p.own("memory", t.elapsed().as_nanos());
    }
    for (key, per_frame) in [
        ("breakdown", true),
        ("ring", true),
        ("sets", true),
        ("archetypes", false),
        ("memory", false),
    ] {
        if let Some((ns, n)) = p.own_ns.get(key) {
            let ms = *ns as f32 / 1.0e6 / (*n).max(1) as f32;
            // a poll's cost is paid four times a second: shown per frame at 60 fps
            d.overhead.push((
                key.to_string(),
                if per_frame { ms } else { ms * 4.0 / 60.0 },
            ));
        }
    }
    p.own("poll", t_poll.elapsed().as_nanos());
    world.insert_resource(p);
    d
}

fn bookkeeping(world: &World) -> Vec<ComponentId> {
    const BOOKKEEPING: [&str; 4] = ["IsResource", "Observer", "ObserverState", "Resource"];
    world
        .components()
        .iter_registered()
        .filter(|(_, i)| BOOKKEEPING.contains(&i.name().shortname().to_string().as_str()))
        .map(|(id, _)| id)
        .collect()
}

fn archetypes(world: &World) -> Vec<ArchetypeRow> {
    let skip = bookkeeping(world);
    let mut rows: Vec<ArchetypeRow> = world
        .archetypes()
        .iter()
        .filter(|a| !a.is_empty() && !skip.iter().any(|c| a.contains(*c)))
        .map(|a| {
            let mut names: Vec<String> = a
                .components()
                .iter()
                .filter_map(|id| world.components().get_info(*id))
                .map(|i| i.name().shortname().to_string())
                .collect();
            names.sort();
            let n = names.len() as u32;
            let label = if names.len() > 6 {
                format!("{}, +{} more", names[..6].join(", "), names.len() - 6)
            } else {
                names.join(", ")
            };
            ArchetypeRow {
                label,
                components: n,
                entities: a.len() as u64,
            }
        })
        .collect();
    rows.sort_by_key(|a| std::cmp::Reverse(a.entities));
    rows.truncate(60);
    rows
}

/// The process's resident memory, read at most once a second (`ps` is a process of its own).
fn resident_mb(p: &mut Profiler) -> Option<f32> {
    if let Some((at, mb)) = p.rss
        && at.elapsed().as_millis() < 1000
    {
        return Some(mb);
    }
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    let kb: f32 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
    let mb = kb / 1024.0;
    p.rss = Some((Instant::now(), mb));
    Some(mb)
}

/// The asset stores the app registered for reflection, with a size where it is cheap to know.
fn assets(world: &World) -> Vec<AssetRow> {
    use bevy::asset::ReflectAsset;
    let Some(registry) = world.get_resource::<AppTypeRegistry>() else {
        return Vec::new();
    };
    let registry = registry.read();
    let mut rows: Vec<AssetRow> = registry
        .iter_with_data::<ReflectAsset>()
        .map(|(reg, data)| AssetRow {
            kind: reg.type_info().ty().short_path().to_string(),
            count: data.len(world) as u64,
            bytes: 0,
        })
        .filter(|r| r.count > 0)
        .collect();
    if let Some(images) = world.get_resource::<Assets<Image>>() {
        let bytes: u64 = images
            .iter()
            .map(|(_, i)| i.data.as_ref().map_or(0, |d| d.len() as u64))
            .sum();
        match rows.iter_mut().find(|r| r.kind == "Image") {
            Some(r) => r.bytes = bytes,
            None => rows.push(AssetRow {
                kind: "Image".into(),
                count: images.len() as u64,
                bytes,
            }),
        }
    }
    rows.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(b.count.cmp(&a.count)));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(bevy::app::TaskPoolPlugin::default());
        app.add_plugins(ProfilerPlugin);
        app.insert_resource(Time::<Real>::default());
        app
    }

    /// The marks that have a schedule behind their label (the ones that run).
    fn marks_in_order(app: &App) -> usize {
        let schedules = app.world().resource::<Schedules>();
        (0..MARKS)
            .filter(|i| schedules.contains(Mark(*i as u8)))
            .count()
    }

    #[test]
    fn off_has_no_marks_and_on_puts_them_in_and_out_again() {
        let mut app = app();
        assert_eq!(marks_in_order(&app), 0, "a fresh app runs no mark");
        let labels = app.world().resource::<MainScheduleOrder>().labels.len();
        let mut cfg = ProfileConfig::default();
        cfg.active = true;
        apply(app.world_mut(), cfg.clone());
        assert!(
            marks_in_order(&app) >= PARTS.len(),
            "a mark before every schedule there is"
        );
        app.update();
        app.update();
        let p = app.world().resource::<Profiler>();
        assert!(p.ring().len() >= 2, "frames are recorded");
        assert_eq!(p.ring().back().unwrap().parts.len(), PARTS.len() + 1);
        // the ring alone: one mark
        cfg.set(Analysis::Breakdown, false);
        apply(app.world_mut(), cfg.clone());
        assert_eq!(marks_in_order(&app), 1);
        // everything off: none, and no frame is recorded any more
        cfg.active = false;
        apply(app.world_mut(), cfg);
        assert_eq!(marks_in_order(&app), 0);
        assert_eq!(app.world().resource::<Profiler>().marks_installed(), 0);
        let before = app.world().resource::<Profiler>().frame();
        app.update();
        assert_eq!(app.world().resource::<Profiler>().frame(), before);
        // the order itself never moved (`Main` holds it while it runs)
        assert_eq!(
            app.world().resource::<MainScheduleOrder>().labels.len(),
            labels
        );
    }

    #[test]
    fn a_system_can_turn_it_on_while_the_main_schedule_runs() {
        let mut app = app();
        app.add_systems(Update, |world: &mut World| {
            let mut cfg = ProfileConfig::default();
            cfg.active = true;
            apply(world, cfg);
        });
        app.update();
        app.update();
        assert!(
            app.world().resource::<Profiler>().frame() >= 1,
            "the marks ran on the next frame"
        );
    }

    #[test]
    fn archetypes_and_a_flame_frame_come_back_from_a_poll() {
        let mut app = app();
        app.world_mut().spawn(Name::new("a"));
        app.world_mut().spawn(Name::new("b"));
        let mut cfg = ProfileConfig::default();
        cfg.active = true;
        cfg.set(Analysis::Archetypes, true);
        cfg.set(Analysis::Flame, true);
        apply(app.world_mut(), cfg);
        app.update();
        let d = poll(app.world_mut(), 0, true);
        assert!(
            d.archetypes
                .iter()
                .any(|a| a.label.contains("Name") && a.entities == 2),
            "{:?}",
            d.archetypes
        );
        app.update();
        let d = poll(app.world_mut(), 0, false);
        assert!(d.flame.iter().any(|s| s.name == "Update" && s.depth == 1));
        assert!(d.overhead.iter().any(|(k, _)| k == "breakdown"));
    }
}
