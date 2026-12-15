//! The scripted check of **UX1b, the default layout, the Assets toolbar and what docks do when
//! space is short**, on a copy of Volley.
//!
//! * The default layout: Hierarchy left, the document centre, Properties right, Assets across the
//!   whole bottom as the open tab of the bottom dock, Console behind it.
//! * The Assets toolbar is one row at the bottom: every control is on screen, in order, inside the
//!   bar, not over each other, no text leaves its box and no slider number is drawn; every action
//!   works under a real pointer (New with its eleven rows and the data menu, Type with several
//!   types, the search, Grid and List, the thumbnail slider).
//! * Docked at a side the toolbar folds: two rows, the view controls in one `...` menu.
//! * At 864 px the left dock folds away (the centre stays 480 px or more), the saved sizes and the
//!   open state are untouched, a toggle on the folded dock brings it back and folds the other
//!   side, and a wide window gives the saved sizes back exactly.
//! * Tabs that do not fit go into a `...` menu in the bottom dock and in the document tabs; the
//!   active tab is always on screen; the document tabs stay on one row.
//!
//! `PRISM_STUDIO_CHECK_ONLY=layout2` runs it alone; `PRISM_STUDIO_SHOTS=<dir>` keeps the pictures.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::ui::ComputedNode;
use bevy_prism::inspector::widgets::kit::menu::{MenuItem, MenuRoot, MenuRow};
use prism_studio_core::dock::{Dock, Size};

use super::dock::{rect as rect_of, window};
use super::vpbar::{inside, overlap, resize};
use super::*;
use crate::assets_ui::probe;
use crate::dock::{DockCmd, DockState};
use crate::tabs::{StripTab, TabStrip};

pub(super) type Finder = Arc<dyn Fn(&mut World) -> Option<Entity> + Send + Sync>;

const NEW_ROWS: [&str; 11] = [
    "new:folder",
    "new:scene",
    "new:Prefab",
    "new:material",
    "new:graph",
    "new:post",
    "new:VFX",
    "new:script",
    "new:input",
    "new:UI document",
    "new:Style sheet",
];

static THUMB: AtomicU32 = AtomicU32::new(0);

pub(super) fn cmd(w: &mut World, c: DockCmd) {
    w.write_message(StudioCommand::Dock(c));
}

/// An entity by its test id, on screen.
pub(super) fn named(w: &mut World, id: &str) -> Option<Entity> {
    // (the widgets' `TestId`s exist only in the harness build: the toolbar carries `Name`s)
    if let Some(entry) = id.strip_prefix("menu.") {
        return menu_row(w, entry);
    }
    let mut q = w.query::<(Entity, &Name, &ComputedNode)>();
    q.iter(w)
        .find(|(_, n, c)| n.as_str() == id && c.size.x > 0.0 && c.size.y > 0.0)
        .map(|(e, ..)| e)
}

/// The row of an open menu that holds the entry `id` (the rows follow the items, separators
/// apart).
pub(super) fn menu_row(w: &mut World, id: &str) -> Option<Entity> {
    let roots: Vec<(Entity, Vec<String>)> = w
        .query::<(Entity, &MenuRoot)>()
        .iter(w)
        .map(|(e, m)| {
            let ids = m
                .items
                .iter()
                .filter_map(|i| match i {
                    MenuItem::Entry(e) => Some(e.id.to_string()),
                    _ => None,
                })
                .collect();
            (e, ids)
        })
        .collect();
    for (root, ids) in roots {
        let rows: Vec<Entity> = w
            .get::<Children>(root)
            .map(|c| {
                c.iter()
                    .filter(|k| w.get::<MenuRow>(*k).is_some())
                    .collect()
            })
            .unwrap_or_default();
        if let Some(i) = ids.iter().position(|x| x == id)
            && let Some(e) = rows.get(i)
            && w.get::<ComputedNode>(*e).is_some_and(|c| c.size.x > 0.0)
        {
            return Some(*e);
        }
    }
    None
}

/// Where a test id is, logical px.
fn at(w: &mut World, id: &str) -> Option<Rect> {
    named(w, id).map(|e| rect_of(w, e))
}

pub(super) fn finder(id: &'static str) -> Finder {
    Arc::new(move |w| named(w, id))
}

/// A real click: the cursor moves, the pointer is over it, down, up.
pub(super) fn click(p: &mut Prog, what: &str, find: Finder) {
    let (f1, f2) = (find.clone(), find);
    let (a, b) = (what.to_string(), what.to_string());
    p.act(
        4,
        &format!("UX1b: {what}: the pointer moves"),
        move |w, r| match f1(w).and_then(|e| super::i3::center_of(w, e)) {
            Some(at) => super::i3::mouse_to(w, at),
            None => r.ok(false, format!("{a}: the control is on screen")),
        },
    );
    p.act(2, &format!("UX1b: {what}: press"), move |w, r| {
        if let Some(e) = f2(w) {
            r.ok(
                super::i6::pointer_on(w, e),
                format!("{b}: the pointer is on it ({})", super::i3::hover(w)),
            );
        }
        super::i3::mouse(w, ButtonState::Pressed);
    });
    p.act(10, &format!("UX1b: {what}: release"), |w, _| {
        super::i3::mouse(w, ButtonState::Released);
    });
}

pub(super) fn click_id(p: &mut Prog, what: &str, id: &'static str) {
    click(p, what, finder(id));
}

pub(super) fn open_menus(w: &mut World) -> usize {
    w.query::<&MenuRoot>().iter(w).count()
}

pub(super) fn escape(p: &mut Prog) {
    p.act(2, "UX1b: Esc", |w, _| {
        super::chord(w, &[], KeyCode::Escape, true)
    });
    p.act(6, "UX1b: Esc released", |w, r| {
        super::chord(w, &[], KeyCode::Escape, false);
        let n = open_menus(w);
        r.ok(n == 0, format!("Esc closed the menus ({n} open)"));
    });
}

fn saved(w: &World, d: Dock) -> Option<Size> {
    let s = w.resource::<DockState>();
    s.layout.size(s.layout.dock_path(d))
}

fn rect_visible(r: Rect) -> bool {
    r.width() > 1.0 && r.height() > 1.0
}

fn panel(w: &World, id: &str) -> Rect {
    w.resource::<DockState>()
        .body(id)
        .map_or(Rect::new(0.0, 0.0, 0.0, 0.0), |e| rect_of(w, e))
}

/// The four panel bodies never overlap.
fn no_overlap(w: &World, r: &mut Report, tag: &str) {
    let ids = [
        "studio.hierarchy",
        "studio.docs",
        "studio.properties",
        "studio.assets",
    ];
    let rects: Vec<(&str, Rect)> = ids
        .iter()
        .map(|i| (*i, panel(w, i)))
        .filter(|(_, r)| rect_visible(*r))
        .collect();
    for (i, (a, ra)) in rects.iter().enumerate() {
        for (b, rb) in &rects[i + 1..] {
            r.ok(
                !overlap(*ra, *rb),
                format!("{tag}: {a} {ra:?} and {b} {rb:?} do not overlap"),
            );
        }
    }
}

fn is_under(w: &World, mut e: Entity, ancestor: Entity) -> bool {
    loop {
        if e == ancestor {
            return true;
        }
        match w.get::<ChildOf>(e) {
            Some(p) => e = p.parent(),
            None => return false,
        }
    }
}

/// Every text drawn under `root` is inside every box it sits in, and no two texts overlap.
fn stray_text(w: &mut World, root: Entity) -> Vec<String> {
    let mut out = Vec::new();
    let texts: Vec<(Entity, String)> = w
        .query::<(Entity, &Text, &InheritedVisibility, &ComputedNode)>()
        .iter(w)
        .filter(|(e, _, v, c)| v.get() && c.size.x > 0.0 && *e != root)
        .map(|(e, t, ..)| (e, t.0.clone()))
        .collect();
    let texts: Vec<(Entity, String)> = texts
        .into_iter()
        .filter(|(e, _)| is_under(w, *e, root))
        .collect();
    let mut seen: Vec<(String, Rect)> = Vec::new();
    for (e, s) in texts {
        if s.trim().is_empty() {
            continue;
        }
        let r = rect_of(w, e);
        if s.len() >= 5
            && s.split('.').count() == 2
            && s.chars().all(|c| c.is_ascii_digit() || c == '.')
        {
            out.push(format!("a slider number is drawn ({s})"));
        }
        let mut up = w.get::<ChildOf>(e).map(|p| p.parent());
        while let Some(a) = up {
            let ar = rect_of(w, a);
            if rect_visible(ar) && !inside(r, ar) {
                out.push(format!("text '{s}' {r:?} leaves its box {ar:?}"));
                break;
            }
            if a == root {
                break;
            }
            up = w.get::<ChildOf>(a).map(|p| p.parent());
        }
        for (t, o) in &seen {
            if overlap(r, *o) {
                out.push(format!("text '{s}' overlaps '{t}'"));
            }
        }
        seen.push((s, r));
    }
    out
}

/// The wide toolbar: every control in one row, in order, inside the bar.
fn wide_bar(w: &mut World, r: &mut Report, tag: &str) {
    let Some(bar) = named(w, "studio.assets.bar") else {
        r.ok(false, format!("{tag}: the toolbar is on screen"));
        return;
    };
    let br = rect_of(w, bar);
    r.ok(
        at(w, "studio.assets.bar.b").is_none(),
        format!("{tag}: the second toolbar row is not shown"),
    );
    let ids = [
        "studio.assets.new",
        "studio.assets.crumbs",
        "studio.assets.search",
        "studio.assets.type",
        "studio.assets.grid",
        "studio.assets.list",
        "studio.assets.thumb_size",
    ];
    let mut prev: Option<(&str, Rect)> = None;
    for id in ids {
        let Some(c) = at(w, id) else {
            r.ok(false, format!("{tag}: {id} is on screen"));
            continue;
        };
        r.ok(
            inside(c, br),
            format!("{tag}: {id} {c:?} is inside the bar {br:?}"),
        );
        if let Some((pid, pr)) = prev {
            r.ok(
                c.min.x >= pr.max.x - 1.0,
                format!("{tag}: {id} {c:?} is right of {pid} {pr:?}"),
            );
        }
        r.ok(
            (c.center().y - br.center().y).abs() < 14.0,
            format!("{tag}: {id} is on the bar's row"),
        );
        prev = Some((id, c));
    }
    if let Some(s) = at(w, "studio.assets.search") {
        r.ok(
            s.width() >= 160.0,
            format!("{tag}: the search field has room ({})", s.width()),
        );
    }
    if let Some(s) = at(w, "studio.assets.thumb_size") {
        r.ok(
            s.width() >= 60.0,
            format!("{tag}: the slider has width ({})", s.width()),
        );
    }
    for m in stray_text(w, bar) {
        r.ok(false, format!("{tag}: {m}"));
    }
}

/// The folded toolbar: two rows, one `...` for the view controls.
fn folded_bar(w: &mut World, r: &mut Report, tag: &str) {
    let Some(bar) = named(w, "studio.assets.bar") else {
        r.ok(false, format!("{tag}: the toolbar is on screen"));
        return;
    };
    let br = rect_of(w, bar);
    r.ok(
        at(w, "studio.assets.bar.b").is_some(),
        format!("{tag}: the second row is shown"),
    );
    for id in [
        "studio.assets.new",
        "studio.assets.search",
        "studio.assets.type",
        "studio.assets.view",
        "studio.assets.crumbs",
    ] {
        match at(w, id) {
            Some(c) => r.ok(
                inside(c, br),
                format!("{tag}: {id} {c:?} is inside the bar {br:?}"),
            ),
            None => r.ok(false, format!("{tag}: {id} is on screen")),
        }
    }
    for id in [
        "studio.assets.grid",
        "studio.assets.list",
        "studio.assets.thumb_size",
    ] {
        r.ok(
            at(w, id).is_none(),
            format!("{tag}: {id} is folded into the menu"),
        );
    }
    for m in stray_text(w, bar) {
        r.ok(false, format!("{tag}: {m}"));
    }
}

fn at_entity(w: &World, e: Entity) -> Option<Rect> {
    let r = rect_of(w, e);
    rect_visible(r).then_some(r)
}

/// Every tab strip: tabs inside, the active one shown, the `...` there when something is hidden,
/// one row. Returns how many tabs are folded away.
fn strips_ok(w: &mut World, r: &mut Report, tag: &str) -> usize {
    let strips: Vec<(Entity, Entity)> = w
        .query::<(Entity, &TabStrip)>()
        .iter(w)
        .map(|(e, s)| (e, s.more))
        .collect();
    let mut folded = 0;
    for (strip, more) in strips {
        let sr = rect_of(w, strip);
        if !rect_visible(sr) {
            continue;
        }
        let kids: Vec<Entity> = w
            .get::<Children>(strip)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        let mut shown: Vec<(String, Rect)> = Vec::new();
        let (mut hidden, mut active_shown, mut has_active) = (0, false, false);
        for k in kids {
            let Some(t) = w.get::<StripTab>(k).cloned() else {
                continue;
            };
            let on = w.get::<Node>(k).is_some_and(|n| n.display != Display::None);
            if on {
                shown.push((t.title.clone(), rect_of(w, k)));
            } else {
                hidden += 1;
            }
            if t.active {
                has_active = true;
                active_shown |= on;
            }
        }
        let names: Vec<&str> = shown.iter().map(|(t, _)| t.as_str()).collect();
        r.ok(
            shown.iter().all(|(_, t)| inside(*t, sr)),
            format!("{tag}: every shown tab is inside its strip {sr:?} ({shown:?})"),
        );
        if has_active {
            r.ok(
                active_shown,
                format!("{tag}: the active tab is shown ({names:?})"),
            );
        }
        let (lo, hi) = shown.iter().fold((f32::MAX, f32::MIN), |(l, h), (_, t)| {
            (l.min(t.min.y), h.max(t.min.y))
        });
        r.ok(
            shown.is_empty() || hi - lo < 3.0,
            format!("{tag}: the tabs are on one row ({lo}..{hi})"),
        );
        let btn = at_entity(w, more);
        r.ok(
            btn.is_some() == (hidden > 0),
            format!("{tag}: the `...` button shows exactly when tabs are hidden ({hidden} hidden)"),
        );
        if let Some(b) = btn {
            r.ok(
                inside(b, sr),
                format!("{tag}: the `...` button {b:?} is inside the strip {sr:?}"),
            );
        }
        folded += hidden;
    }
    folded
}

/// The `...` button of the strip that holds a tab titled `title`.
fn more_of(w: &mut World, title: &str) -> Option<Entity> {
    let strips: Vec<(Entity, Entity)> = w
        .query::<(Entity, &TabStrip)>()
        .iter(w)
        .map(|(e, s)| (e, s.more))
        .collect();
    for (strip, more) in strips {
        let has = w
            .get::<Children>(strip)
            .into_iter()
            .flat_map(|c| c.iter())
            .any(|k| w.get::<StripTab>(k).is_some_and(|t| t.title == title));
        if has && at_entity(w, more).is_some() {
            return Some(more);
        }
    }
    None
}

fn menu_inside_window(w: &mut World, r: &mut Report, tag: &str) {
    let win = window(w);
    let menus: Vec<Entity> = w
        .query_filtered::<Entity, With<MenuRoot>>()
        .iter(w)
        .collect();
    r.ok(!menus.is_empty(), format!("{tag}: a menu is open"));
    for m in menus {
        let mr = rect_of(w, m);
        r.ok(
            inside(mr, Rect::new(0.0, 0.0, win.x, win.y)),
            format!("{tag}: the menu {mr:?} is inside the window {win:?}"),
        );
    }
}

pub(super) fn settle(p: &mut Prog, frames: u32) {
    p.act(frames, "UX1b: settle", |_, _| {});
}

/// The Type menu's row for the `n`th type of the project.
fn kind_row(w: &mut World, n: usize) -> Option<Entity> {
    let k = studio(w).browser.counts.get(n).map(|(k, _)| k.clone())?;
    named(w, &format!("menu.kind:{k}"))
}

fn type_label(w: &mut World) -> String {
    let Some(b) = named(w, "studio.assets.type") else {
        return String::new();
    };
    let mut q = w.query::<(Entity, &Text)>();
    let texts: Vec<(Entity, String)> = q.iter(w).map(|(e, t)| (e, t.0.clone())).collect();
    texts
        .into_iter()
        .filter(|(e, _)| is_under(w, *e, b))
        .map(|(_, t)| t)
        .collect()
}

fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let path = e.path();
        if path.is_dir() {
            walk(base, &path, out);
        } else if let Some(ext) = path.extension().and_then(|x| x.to_str())
            && ["gobo", "ron", "toml", "wgsl", "txt", "md"].contains(&ext)
            && let Ok(rel) = path.strip_prefix(base)
        {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    p.act(0, "close the fixture project", |w, _| {
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("back at the hub", 20, |w| !studio(w).is_open());
    let tmp = root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or(root.to_path_buf());
    super::i3::open_volley(p, &tmp);
    let project = tmp.join("i3volley");

    // ---- 1728 wide: the default layout -------------------------------------------------------------
    resize(p, "wide", 1728.0, 957.0, true);
    p.act(6, "UX1b: the default layout", |w, _| {
        cmd(w, DockCmd::Reset);
        cmd(w, DockCmd::Open("studio.assets".into()));
    });
    p.until("UX1b: the toolbar is on screen", 60, |w| {
        at(w, "studio.assets.bar").is_some() && at(w, "studio.assets.thumb_size").is_some()
    });
    settle(p, 40);
    p.act(4, "UX1b 1728: the default layout", |w, r| {
        let win = window(w);
        let (h, d, z, a) = (
            panel(w, "studio.hierarchy"),
            panel(w, "studio.docs"),
            panel(w, "studio.properties"),
            panel(w, "studio.assets"),
        );
        {
            let s = w.resource::<DockState>();
            r.ok(
                h.min.x < 2.0 && h.width() > 200.0 && h.max.x <= d.min.x + 1.5,
                format!("Hierarchy is the left dock ({h:?})"),
            );
            r.ok(
                d.width() >= 480.0,
                format!("the document is the centre ({d:?})"),
            );
            r.ok(
                z.max.x > win.x - 2.0 && z.min.x >= d.max.x - 1.5,
                format!("Properties is the right dock ({z:?}, window {win:?})"),
            );
            r.ok(
                a.min.x < 2.0 && a.max.x > win.x - 2.0,
                format!("Assets spans the whole window's width ({a:?}, window {win:?})"),
            );
            r.ok(
                a.min.y >= h.max.y - 1.5 && a.min.y >= d.max.y - 1.5 && a.min.y >= z.max.y - 1.5,
                format!("Assets is below the three docks ({a:?})"),
            );
            r.ok(
                s.shown("studio.assets"),
                "Assets is the open tab of the bottom dock",
            );
            r.ok(!s.shown("studio.console"), "Console is a tab behind it");
            r.ok(
                s.layout.find("studio.console") == s.layout.find("studio.assets"),
                "Console is in the same dock",
            );
        }
        r.ok(
            saved(w, Dock::Left) == Some(Size::Px(280.0))
                && saved(w, Dock::Right) == Some(Size::Px(372.0))
                && saved(w, Dock::Bottom) == Some(Size::Px(252.0)),
            format!(
                "the saved sizes are 280, 372 and 252 ({:?} {:?} {:?})",
                saved(w, Dock::Left),
                saved(w, Dock::Right),
                saved(w, Dock::Bottom)
            ),
        );
        no_overlap(w, r, "1728");
        wide_bar(w, r, "1728");
        strips_ok(w, r, "1728");
    });
    p.shot(shots, "ux1b_default_1728");

    // ---- the toolbar under a real pointer -----------------------------------------------------------
    click_id(p, "New", "studio.assets.new");
    p.act(8, "UX1b: the New menu", |w, r| {
        menu_inside_window(w, r, "New");
        for id in NEW_ROWS.iter().chain(["new:data"].iter()) {
            r.ok(
                named(w, &format!("menu.{id}")).is_some(),
                format!("New lists {id}"),
            );
        }
    });
    p.shot(shots, "ux1b_new_menu");
    escape(p);
    for id in NEW_ROWS {
        click_id(p, "New", "studio.assets.new");
        p.act(6, "UX1b: the New menu is open", |w, r| {
            r.ok(open_menus(w) > 0, "the New menu opened");
        });
        let row: Finder = Arc::new(move |w| named(w, &format!("menu.{id}")));
        click(p, &format!("New > {id}"), row);
        p.act(6, &format!("UX1b: {id} asks for a name"), move |w, r| {
            r.ok(
                matches!(studio(w).prompts.front(), Some(Prompt::Name)),
                format!("{id} asks for a name"),
            );
            acmd(w, AssetCmd::CancelPrompt);
        });
        p.act(4, "UX1b: the prompt is gone", |w, r| {
            r.ok(studio(w).prompts.is_empty(), "the prompt is closed");
        });
    }
    click_id(p, "New", "studio.assets.new");
    click(p, "New > Data asset", finder("menu.new:data"));
    p.act(8, "UX1b: Data asset opens the type list", |w, r| {
        r.ok(open_menus(w) > 0, "the list of data types is a menu");
        menu_inside_window(w, r, "Data types");
    });
    escape(p);

    // Type: several types on, the label says how many, All types clears
    click_id(p, "Type", "studio.assets.type");
    p.act(8, "UX1b: the Type menu", |w, r| {
        menu_inside_window(w, r, "Type");
        let kinds: Vec<String> = studio(w)
            .browser
            .counts
            .iter()
            .map(|(k, _)| k.to_string())
            .collect();
        r.ok(
            kinds.len() >= 3,
            format!("Volley has several types of asset ({kinds:?})"),
        );
        for k in &kinds {
            r.ok(
                named(w, &format!("menu.kind:{k}")).is_some(),
                format!("Type lists {k}"),
            );
        }
    });
    p.shot(shots, "ux1b_type_menu");
    click(p, "Type > first type", Arc::new(|w| kind_row(w, 0)));
    p.act(
        10,
        "UX1b: the menu opened again with the type on",
        |w, r| {
            r.ok(studio(w).browser.kinds.len() == 1, "one type is on");
            r.ok(
                open_menus(w) > 0,
                "the Type menu is open again for the next one",
            );
        },
    );
    click(p, "Type > second type", Arc::new(|w| kind_row(w, 1)));
    p.act(10, "UX1b: two types are on", |w, r| {
        r.ok(
            studio(w).browser.kinds.len() == 2,
            "two types are on (multi-select)",
        );
    });
    escape(p);
    p.act(6, "UX1b: the button says how many", |w, r| {
        let lab = type_label(w);
        r.ok(
            lab.contains('2'),
            format!("the Type button counts the types ({lab})"),
        );
        no_overlap(w, r, "types");
        wide_bar(w, r, "types on");
    });
    p.shot(shots, "ux1b_assets_bottom_filtered");
    click_id(p, "Type", "studio.assets.type");
    click(p, "Type > All types", finder("menu.kind:all"));
    p.act(8, "UX1b: All types clears", |w, r| {
        r.ok(
            studio(w).browser.kinds.is_empty(),
            "All types clears the filter",
        );
    });
    escape(p);

    // search
    p.act(3, "UX1b: type in the search", |w, r| {
        r.ok(probe::set_search(w, "ship"), "the search field takes text");
    });
    p.until("UX1b: the search ran", 10, |w| {
        studio(w).browser.query == "ship"
    });
    p.act(8, "UX1b: the search kept the bar", |w, r| {
        wide_bar(w, r, "search text");
        probe::set_search(w, "");
    });

    // Grid and List
    click_id(p, "List", "studio.assets.list");
    p.act(8, "UX1b: List", |w, r| {
        r.ok(
            studio(w).browser.mode == Mode::List,
            "List switched the view",
        );
    });
    p.shot(shots, "ux1b_assets_bottom_list");
    click_id(p, "Grid", "studio.assets.grid");
    p.act(8, "UX1b: Grid", |w, r| {
        r.ok(
            studio(w).browser.mode == Mode::Grid,
            "Grid switched the view",
        );
    });

    // the thumbnail slider: press on the left, drag to the right
    p.act(3, "UX1b: remember the size", |w, _| {
        THUMB.store(
            (studio(w).browser.thumb_size() * 100.0) as u32,
            Ordering::Relaxed,
        );
    });
    p.act(
        4,
        "UX1b: the pointer moves onto the slider",
        |w, r| match at(w, "studio.assets.thumb_size") {
            Some(s) => super::i3::mouse_to(w, Vec2::new(s.min.x + s.width() * 0.15, s.center().y)),
            None => r.ok(false, "the slider is on screen"),
        },
    );
    p.act(2, "UX1b: press on the slider", |w, _| {
        super::i3::mouse(w, ButtonState::Pressed);
    });
    for share in [0.5, 0.9] {
        p.act(3, "UX1b: drag", move |w, _| {
            if let Some(s) = at(w, "studio.assets.thumb_size") {
                super::i3::mouse_to(w, Vec2::new(s.min.x + s.width() * share, s.center().y));
            }
        });
    }
    p.act(6, "UX1b: release", |w, _| {
        super::i3::mouse(w, ButtonState::Released);
    });
    p.act(8, "UX1b: the thumbnails grew", |w, r| {
        let was = THUMB.load(Ordering::Relaxed) as f32 / 100.0;
        let now = studio(w).browser.thumb_size();
        r.ok(
            now > was + 10.0,
            format!("dragging the slider changed the size ({was} -> {now})"),
        );
        wide_bar(w, r, "slider");
    });

    // the bottom dock on another tab
    p.act(4, "UX1b: Console", |w, _| {
        cmd(w, DockCmd::Open("studio.console".into()));
    });
    settle(p, 12);
    p.act(4, "UX1b: Console is the open tab", |w, r| {
        {
            let s = w.resource::<DockState>();
            r.ok(
                s.shown("studio.console") && !s.shown("studio.assets"),
                "Console is the open tab of the bottom dock",
            );
        }
        let c = panel(w, "studio.console");
        let win = window(w);
        r.ok(
            c.min.x < 2.0 && c.max.x > win.x - 2.0,
            format!("Console spans the window too ({c:?})"),
        );
        strips_ok(w, r, "console");
    });
    p.shot(shots, "ux1b_bottom_console");
    p.act(4, "UX1b: back to Assets", |w, _| {
        cmd(w, DockCmd::Open("studio.assets".into()));
    });
    settle(p, 10);

    // ---- 1100 wide: the side docks shrink ---------------------------------------------------------------
    resize(p, "middle", 1100.0, 957.0, false);
    settle(p, 30);
    p.act(
        4,
        "UX1b 1100: the docks give way, the centre stays",
        |w, r| {
            let (h, d, z) = (
                panel(w, "studio.hierarchy"),
                panel(w, "studio.docs"),
                panel(w, "studio.properties"),
            );
            r.ok(
                d.width() >= 479.0,
                format!("the centre is {} px, 480 or more", d.width()),
            );
            r.ok(
                h.width() < 279.0 || z.width() < 371.0 || !rect_visible(h) || !rect_visible(z),
                format!(
                    "a side dock gave way (left {}, right {})",
                    h.width(),
                    z.width()
                ),
            );
            r.ok(
                saved(w, Dock::Left) == Some(Size::Px(280.0))
                    && saved(w, Dock::Right) == Some(Size::Px(372.0)),
                "the saved sizes did not change",
            );
            let s = w.resource::<DockState>();
            r.ok(
                s.layout.shows(Dock::Left) && s.layout.shows(Dock::Right),
                "both side docks are still open in the layout",
            );
            no_overlap(w, r, "1100");
            wide_bar(w, r, "1100");
            strips_ok(w, r, "1100");
        },
    );

    // ---- 864 wide ------------------------------------------------------------------------------------------
    resize(p, "narrow", 864.0, 957.0, false);
    settle(p, 30);
    p.act(4, "UX1b 864: the left dock folds away", |w, r| {
        let (h, d, z, a) = (
            panel(w, "studio.hierarchy"),
            panel(w, "studio.docs"),
            panel(w, "studio.properties"),
            panel(w, "studio.assets"),
        );
        let win = window(w);
        r.ok(
            !rect_visible(h),
            format!("the left dock folded away ({h:?})"),
        );
        r.ok(
            d.width() >= 479.0,
            format!("the centre is {} px, 480 or more", d.width()),
        );
        r.ok(
            z.max.x > win.x - 2.0 && z.width() >= 279.0,
            format!("the right dock stays ({z:?})"),
        );
        r.ok(
            a.min.x < 2.0 && a.max.x > win.x - 2.0,
            format!("Assets still spans the window ({a:?})"),
        );
        r.ok(
            w.resource::<DockState>().layout.shows(Dock::Left),
            "the layout still has the left dock open",
        );
        r.ok(
            saved(w, Dock::Left) == Some(Size::Px(280.0))
                && saved(w, Dock::Right) == Some(Size::Px(372.0)),
            "the saved sizes are the same",
        );
        no_overlap(w, r, "864");
        wide_bar(w, r, "864");
        strips_ok(w, r, "864");
    });
    p.shot(shots, "ux1b_default_864");
    // the fold button: bring the folded dock back (the other side gives way)
    p.act(4, "UX1b 864: the left dock's button", |w, _| {
        cmd(w, DockCmd::Toggle(Dock::Left));
    });
    settle(p, 20);
    p.act(4, "UX1b 864: Left is back, Right folds", |w, r| {
        let (h, d, z) = (
            panel(w, "studio.hierarchy"),
            panel(w, "studio.docs"),
            panel(w, "studio.properties"),
        );
        r.ok(h.width() >= 199.0, format!("the left dock is back ({h:?})"));
        r.ok(!rect_visible(z), format!("the right dock gave way ({z:?})"));
        r.ok(
            d.width() >= 479.0,
            format!("the centre is {} px", d.width()),
        );
        r.ok(
            w.resource::<DockState>().layout.shows(Dock::Right),
            "the layout still has the right dock open",
        );
        r.ok(
            saved(w, Dock::Left) == Some(Size::Px(280.0))
                && saved(w, Dock::Right) == Some(Size::Px(372.0)),
            "the saved sizes are the same",
        );
        no_overlap(w, r, "864 left");
    });
    p.shot(shots, "ux1b_864_left_back");
    p.act(4, "UX1b 864: the right dock's button", |w, _| {
        cmd(w, DockCmd::Toggle(Dock::Right));
    });
    settle(p, 20);
    p.act(4, "UX1b 864: Right is back, Left folds", |w, r| {
        let (h, z) = (panel(w, "studio.hierarchy"), panel(w, "studio.properties"));
        r.ok(
            z.width() >= 279.0,
            format!("the right dock is back ({z:?})"),
        );
        r.ok(
            !rect_visible(h),
            format!("the left dock folded again ({h:?})"),
        );
    });

    // document tabs: many documents, one row, the active one shown
    p.act(2, "UX1b 864: open many documents", move |w, _| {
        let mut rels: Vec<String> = Vec::new();
        for sub in ["scripts", "assets"] {
            walk(&project, &project.join(sub), &mut rels);
        }
        for rel in rels.into_iter().take(12) {
            w.write_message(StudioCommand::OpenDocument { rel, line: None });
        }
    });
    settle(p, 40);
    p.act(4, "UX1b 864: the document tabs fold", |w, r| {
        let folded = strips_ok(w, r, "documents");
        r.ok(
            folded > 0,
            format!("document tabs went into the `...` menu ({folded})"),
        );
        r.ok(
            more_of(w, "Game").is_some(),
            "the document strip has a `...` button",
        );
    });
    click(p, "the documents' `...`", Arc::new(|w| more_of(w, "Game")));
    p.act(8, "UX1b: the documents' menu", |w, r| {
        menu_inside_window(w, r, "documents overflow");
    });
    p.shot(shots, "ux1b_tab_overflow");
    click(p, "the first hidden document", finder("menu.tab:0"));
    p.act(
        12,
        "UX1b: that document is active and its tab shown",
        |w, r| {
            strips_ok(w, r, "document chosen");
            no_overlap(w, r, "documents");
        },
    );

    // ---- 520 wide: the bottom dock's tabs fold, the toolbar folds at the bottom too ----------------------
    resize(p, "tiny", 520.0, 957.0, false);
    settle(p, 30);
    p.act(4, "UX1b 520: the toolbar folds at the bottom", |w, r| {
        let win = window(w);
        let (h, d, z, a) = (
            panel(w, "studio.hierarchy"),
            panel(w, "studio.docs"),
            panel(w, "studio.properties"),
            panel(w, "studio.assets"),
        );
        r.ok(
            !rect_visible(h) && !rect_visible(z),
            format!("both side docks are folded away ({h:?} {z:?})"),
        );
        r.ok(
            d.width() >= 479.0,
            format!("the centre is {} px", d.width()),
        );
        r.ok(
            a.min.x < 2.0 && a.max.x > win.x - 2.0,
            format!("Assets spans the window ({a:?})"),
        );
        folded_bar(w, r, "520");
        no_overlap(w, r, "520");
    });
    p.shot(shots, "ux1b_default_520");
    p.act(4, "UX1b 520: the bottom dock folds tabs", |w, r| {
        let folded = strips_ok(w, r, "520 tabs");
        r.ok(
            folded > 0,
            format!("tabs went into the `...` menu ({folded} hidden)"),
        );
        r.ok(
            more_of(w, "Assets").is_some(),
            "the bottom dock has a `...` button",
        );
    });
    click(
        p,
        "the bottom dock's `...`",
        Arc::new(|w| more_of(w, "Assets")),
    );
    p.act(8, "UX1b: the overflow menu", |w, r| {
        menu_inside_window(w, r, "bottom overflow");
        r.ok(
            named(w, "menu.tab:0").is_some(),
            "the menu lists the hidden tabs",
        );
    });
    p.shot(shots, "ux1b_bottom_overflow");
    click(p, "the first hidden tab", finder("menu.tab:0"));
    p.act(10, "UX1b: the chosen tab is open", |w, r| {
        r.ok(
            !w.resource::<DockState>().shown("studio.assets"),
            "choosing a hidden tab opened it (Assets is behind it now)",
        );
        strips_ok(w, r, "after the choice");
        cmd(w, DockCmd::Open("studio.assets".into()));
    });

    escape(p);
    p.act(4, "UX1b 520: Assets again", |w, _| {
        cmd(w, DockCmd::Open("studio.assets".into()));
    });

    // ---- back to 1728: the saved sizes return --------------------------------------------------------------
    resize(p, "wide again", 1728.0, 957.0, true);
    settle(p, 30);
    p.act(4, "UX1b 1728 again: the sizes are back", |w, r| {
        let (h, z) = (panel(w, "studio.hierarchy"), panel(w, "studio.properties"));
        r.ok(
            (h.width() - 280.0).abs() < 3.0 && (z.width() - 372.0).abs() < 3.0,
            format!(
                "the docks have their saved sizes again ({} and {})",
                h.width(),
                z.width()
            ),
        );
        r.ok(
            saved(w, Dock::Left) == Some(Size::Px(280.0))
                && saved(w, Dock::Right) == Some(Size::Px(372.0))
                && saved(w, Dock::Bottom) == Some(Size::Px(252.0)),
            "and the saved sizes were never touched",
        );
        strips_ok(w, r, "1728 again");
    });
    p.shot(shots, "ux1b_documents_1728");

    // ---- Assets at a side: the toolbar folds -----------------------------------------------------------------
    p.act(4, "UX1b: Assets left", |w, _| {
        cmd(w, DockCmd::Preset("Assets left".into()));
    });
    settle(p, 40);
    p.act(4, "UX1b: Assets docked at the left", |w, r| {
        let (h, a) = (panel(w, "studio.hierarchy"), panel(w, "studio.assets"));
        r.ok(
            a.width() < 560.0 && a.width() > 150.0,
            format!("Assets is narrow ({a:?})"),
        );
        r.ok(
            a.min.x < 2.0 && h.min.x < 2.0,
            "Assets and Hierarchy share the left dock",
        );
        folded_bar(w, r, "side");
        no_overlap(w, r, "side");
    });
    p.shot(shots, "ux1b_assets_side");
    click_id(p, "the folded `...`", "studio.assets.view");
    p.act(8, "UX1b: the view menu", |w, r| {
        menu_inside_window(w, r, "view menu");
        for id in ["view:grid", "view:list", "size:56", "size:92", "size:140"] {
            r.ok(
                named(w, &format!("menu.{id}")).is_some(),
                format!("the menu has {id}"),
            );
        }
    });
    p.shot(shots, "ux1b_assets_side_menu");
    click(p, "List in the menu", finder("menu.view:list"));
    p.act(8, "UX1b: List", |w, r| {
        r.ok(
            studio(w).browser.mode == Mode::List,
            "List from the folded menu",
        );
    });
    click_id(p, "the folded `...`", "studio.assets.view");
    click(p, "Grid in the menu", finder("menu.view:grid"));
    click_id(p, "the folded `...`", "studio.assets.view");
    click(p, "Large in the menu", finder("menu.size:140"));
    p.act(8, "UX1b: Grid and Large", |w, r| {
        r.ok(
            studio(w).browser.mode == Mode::Grid,
            "Grid from the folded menu",
        );
        r.ok(
            (studio(w).browser.thumb_size() - 140.0).abs() < 1.0,
            "Large thumbnails from the folded menu",
        );
    });
    click_id(p, "the folded New", "studio.assets.new");
    p.act(8, "UX1b: New in the folded bar", |w, r| {
        menu_inside_window(w, r, "folded New");
    });
    escape(p);
    click_id(p, "the folded Type", "studio.assets.type");
    p.act(8, "UX1b: Type in the folded bar", |w, r| {
        menu_inside_window(w, r, "folded Type");
    });
    escape(p);

    // ---- back to the usual ----------------------------------------------------------------------------------------
    p.act(4, "UX1b: the usual layout and size", |w, _| {
        cmd(w, DockCmd::Reset);
        let mut q = w.query_filtered::<&mut Window, With<PrimaryWindow>>();
        if let Ok(mut win) = q.single_mut(w) {
            win.set_maximized(false);
            win.resolution.set(1440.0, 900.0);
        }
    });
}
