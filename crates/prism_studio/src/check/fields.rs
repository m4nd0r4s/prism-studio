//! The scripted check of **UX2a, one visual system and the shared field widgets**, on a copy of the
//! fixture project.
//!
//! * At the narrowest right dock every number in Properties is readable: what shows is the value
//!   with the fewest decimals that fit, never cut by its box; a rounded one carries the whole value
//!   in its tooltip.
//! * Showing a rounded number never changes the file; editing one field leaves the others' exact
//!   values alone, and one undo step restores the exact old value.
//! * Nothing in Properties leaves the panel; friendly names, the raw path in the row's tooltip.
//! * Toasts sit at the bottom right above the status bar and above the bottom dock, never over its
//!   controls; routine news replaces itself; errors stack (three visible).
//! * The top bar at 864 px is compact: nothing leaves the window.
//!
//! `PRISM_STUDIO_CHECK_ONLY=fields` runs it alone; `PRISM_STUDIO_SHOTS=<dir>` keeps the pictures.

use bevy::ui::ComputedNode;
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::widgets::kit::expr::{format_display, format_edit};
use bevy_prism::inspector::widgets::kit::toast::ShowToast;
use bevy_prism::inspector::widgets::kit::tooltip::screen_rect;
use bevy_prism::inspector::widgets::kit::{NumberField, PropertyRow, Tooltip};
use prism_studio_core::dock::{Dock, Size};

use super::dock::{rect as rect_of, window};
use super::layout2::{cmd, settle};
use super::vpbar::{inside, overlap, resize};
use super::*;
use crate::details_ui;
use crate::dock::{DockCmd, DockState};
use crate::scene_model::SceneCmd;

const SCENE: &str = "assets/fields.scene.ron";

const TEXT: &str = r#"(
    version: 1,
    role: Level,
    name: "Fields",
    entities: [
        ( id: "rig", name: "Rig", components: {
            "PointLight": ( intensity: 1234.56789, range: 20.0 ),
            "Transform": ( translation: (0.123456789, 1234.5678, -0.5), scale: (1.0, 1.0, 1.0) ),
        } ),
        ( id: "cam", name: "Camera", components: { "Camera3d": (), "Transform": ( translation: (0.0, 0.0, 20.0) ) } ),
    ],
)
"#;

/// The entities under `root`, itself included.
fn below(w: &World, root: Entity) -> Vec<Entity> {
    let mut out = vec![root];
    let mut i = 0;
    while i < out.len() {
        if let Some(c) = w.get::<Children>(out[i]) {
            out.extend(c.iter());
        }
        i += 1;
    }
    out
}

fn body(w: &World) -> Option<Entity> {
    w.resource::<DockState>().body("studio.properties")
}

fn value_of(w: &World, id: &str, comp: &str, field: &str) -> Option<f64> {
    studio(w)
        .scene
        .scene
        .as_ref()?
        .get(id)?
        .component(comp)?
        .value
        .field(field)?
        .as_f64()
}

fn texts(w: &World, e: Entity) -> Vec<String> {
    below(w, e)
        .into_iter()
        .filter_map(|c| w.get::<Text>(c).map(|t| t.0.clone()))
        .filter(|t| !t.is_empty())
        .collect()
}

/// The field of the component `comp` at `path` in Properties.
fn field(w: &mut World, comp: &str, path: &[&str]) -> Option<Entity> {
    let mut q = w.query::<(Entity, &details_ui::SceneField)>();
    q.iter(w)
        .find(|(_, f)| f.comp == comp && f.path.iter().map(String::as_str).eq(path.iter().copied()))
        .map(|(e, _)| e)
}

fn change(w: &mut World, f: Entity, v: f32) {
    if let Some(mut n) = w.get_mut::<NumberField>(f) {
        n.value = v;
    }
    w.trigger(ValueChange {
        source: f,
        value: v,
        is_final: true,
    });
}

/// Every number in Properties is whole inside its box, and a rounded one has a tooltip with the
/// whole value.
fn numbers(w: &mut World, r: &mut Report, tag: &str) {
    let Some(b) = body(w) else {
        r.ok(false, format!("{tag}: Properties has a body"));
        return;
    };
    let mut seen = 0;
    let mut bad = Vec::new();
    for e in below(w, b) {
        let Some(n) = w.get::<NumberField>(e) else {
            continue;
        };
        let (value, precision, angle) = (f64::from(n.value), n.spec.precision, n.spec.angle);
        let area = rect_of(w, e);
        if area.width() < 1.0 {
            continue;
        }
        seen += 1;
        for c in below(w, e) {
            if w.get::<Text>(c).is_some_and(|t| !t.0.is_empty()) {
                let t = rect_of(w, c);
                if t.width() > 1.0 && !inside(t, area) {
                    bad.push(format!("text leaves its field {t:?} / {area:?}"));
                }
            }
        }
        let shown = format_display(value, precision, angle);
        let full = format_edit(value, angle);
        if shown.parse::<f64>().ok() != full.parse::<f64>().ok() {
            let tip = w.get::<Tooltip>(e).map(|t| t.title.to_string());
            if !tip.as_deref().is_some_and(|t| t.starts_with(&full)) {
                bad.push(format!(
                    "{shown} is rounded, its tooltip is {tip:?} (whole {full})"
                ));
            }
        }
    }
    r.ok(
        bad.is_empty() && seen >= 4,
        format!("{tag}: {seen} numbers, whole in their boxes, rounded ones with the whole value ({bad:?})"),
    );
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let dir = root.to_path_buf();
    p.act(2, "fields: write and open the scene", move |w, _| {
        let _ = fs::write(dir.join(SCENE), TEXT);
        w.write_message(StudioCommand::OpenDocument {
            rel: SCENE.into(),
            line: None,
        });
    });
    p.until("the scene is on screen", 120, |w| {
        studio(w).scene.current.as_deref() == Some(SCENE)
            && studio(w)
                .scene
                .scene
                .as_ref()
                .is_some_and(|s| s.get("rig").is_some())
    });
    p.act(2, "fields: Properties, the Rig selected", |w, _| {
        cmd(w, DockCmd::Open("studio.properties".into()));
        w.write_message(StudioCommand::Scene(SceneCmd::Select {
            id: "rig".into(),
            extend: false,
            range: false,
        }));
    });
    p.until("the Details page", 30, |w| {
        body(w).is_some_and(|b| {
            below(w, b)
                .iter()
                .any(|e| w.get::<NumberField>(*e).is_some())
        })
    });
    settle(p, 30);
    p.shot(shots, "fields_wide");

    // ---- the narrowest right dock -------------------------------------------------------------
    p.act(2, "fields: the right dock at its narrowest", |w, _| {
        let mut d = w.resource_mut::<DockState>();
        let at = d.layout.dock_path(Dock::Right);
        d.layout.set_size(at, Size::Px(Dock::Right.limits().0));
        d.mark(false);
    });
    settle(p, 40);
    p.act(
        4,
        "fields: every number is readable at that width",
        |w, r| {
            let width = body(w).map_or(0.0, |b| rect_of(w, b).width());
            r.ok(
                width > 100.0 && width < 400.0,
                format!("Properties is narrow ({width} px)"),
            );
            numbers(w, r, "narrow");
            let b = body(w).expect("a body");
            let area = rect_of(w, b);
            let mut out = Vec::new();
            for e in below(w, b) {
                if w.get::<Text>(e).is_some_and(|t| !t.0.is_empty()) {
                    let t = rect_of(w, e);
                    if t.width() > 1.0 && t.max.x > area.max.x + 1.0 {
                        out.push(texts(w, e));
                    }
                }
            }
            r.ok(
                out.is_empty(),
                format!("no text leaves Properties ({out:?})"),
            );
        },
    );
    p.shot(shots, "fields_narrow");

    // ---- friendly names and tooltips ----------------------------------------------------------
    p.act(
        4,
        "fields: friendly names, the raw path in the tooltip",
        |w, r| {
            let b = body(w).expect("a body");
            let all = texts(w, b);
            r.ok(
                all.iter().any(|t| t.eq_ignore_ascii_case("Point Light")),
                format!("the section reads Point Light ({all:?})"),
            );
            r.ok(
                all.iter().any(|t| t == "Intensity"),
                "the field reads Intensity",
            );
            let f = field(w, "PointLight", &["intensity"]).expect("the intensity field");
            // the label of the nearest property row carries the tooltip
            let mut up = Some(f);
            let mut row = None;
            while let Some(e) = up {
                if w.get::<PropertyRow>(e).is_some() {
                    row = Some(e);
                    break;
                }
                up = w.get::<ChildOf>(e).map(|c| c.parent());
            }
            let raw = row.is_some_and(|row| {
                below(w, row).into_iter().any(|e| {
                    w.get::<Tooltip>(e).is_some_and(|t| {
                        t.body
                            .as_deref()
                            .is_some_and(|b| b.contains("PointLight.intensity"))
                    })
                })
            });
            r.ok(
                raw,
                "a tooltip on the row names the raw path PointLight.intensity",
            );
        },
    );

    // ---- exactness ----------------------------------------------------------------------------
    p.act(
        4,
        "fields: showing a rounded number changes nothing",
        |w, r| {
            r.ok(
                value_of(w, "rig", "PointLight", "intensity") == Some(1234.56789),
                "the file still has 1234.56789",
            );
            r.ok(
                !studio(w).any_unsaved(),
                "nothing is unsaved after showing the numbers",
            );
            let f = field(w, "PointLight", &["range"]).expect("the range field");
            change(w, f, 25.0);
        },
    );
    settle(p, 10);
    p.act(
        4,
        "fields: editing the range leaves the intensity exact",
        |w, r| {
            r.ok(
                value_of(w, "rig", "PointLight", "range") == Some(25.0),
                "the range is 25",
            );
            r.ok(
                value_of(w, "rig", "PointLight", "intensity") == Some(1234.56789),
                "the intensity is still exactly 1234.56789",
            );
            let f = field(w, "PointLight", &["intensity"]).expect("the intensity field");
            change(w, f, 2000.0);
        },
    );
    settle(p, 10);
    p.act(4, "fields: editing the intensity", |w, r| {
        r.ok(
            value_of(w, "rig", "PointLight", "intensity") == Some(2000.0),
            "the intensity is 2000",
        );
    });
    p.keys(&[COMMAND], KeyCode::KeyZ, 3);
    p.until("fields: the undo ran", 30, |w| {
        value_of(w, "rig", "PointLight", "intensity") == Some(1234.56789)
    });
    p.act(
        4,
        "fields: one undo step restores the exact value",
        |w, r| {
            r.ok(
                value_of(w, "rig", "PointLight", "intensity") == Some(1234.56789),
                "Cmd+Z gives back exactly 1234.56789",
            );
            r.ok(
                value_of(w, "rig", "PointLight", "range") == Some(25.0),
                "and the range edit stays",
            );
        },
    );

    // ---- toasts -------------------------------------------------------------------------------
    p.act(2, "fields: an info, a success and four errors", |w, _| {
        crate::toasts::show(w, ShowToast::info("Info one", "first"));
        crate::toasts::show(w, ShowToast::success("Saved", "assets/a.mat.ron"));
        for i in 0..4 {
            crate::toasts::show(
                w,
                ShowToast::error(format!("Error {i}"), "something failed"),
            );
        }
    });
    settle(p, 30);
    p.act(4, "fields: where the toasts are", |w, r| {
        let win = window(w);
        let host = {
            let mut q = w.query::<(Entity, &Name, &ComputedNode)>();
            q.iter(w)
                .find(|(_, n, c)| n.as_str() == "toast host" && c.size.x > 0.0)
                .map(|(e, ..)| e)
        };
        let Some(host) = host else {
            r.ok(false, "the toast host is on screen");
            return;
        };
        let t = rect_of(w, host);
        r.ok(
            t.max.x > win.x * 0.5 && t.max.x <= win.x + 1.0,
            format!("the toasts are at the right ({t:?} in {win:?})"),
        );
        let slot = {
            let mut q = w.query::<(&crate::dock::DockSlot, &ComputedNode, &UiGlobalTransform)>();
            q.iter(w)
                .find(|(s, ..)| s.0 == Dock::Bottom)
                .map(|(_, c, tr)| screen_rect(c, tr))
        };
        if let Some(s) = slot {
            r.ok(
                !overlap(t, s),
                format!("the toasts are not over the bottom dock ({t:?} / {s:?})"),
            );
        }
        r.ok(t.max.y <= win.y - 36.0, "above the status bar");
        let all = texts(w, host);
        let cards = all.iter().filter(|t| t.starts_with("Error ")).count();
        r.ok(cards <= 3, format!("at most three errors show ({cards})"));
        r.ok(
            !all.iter().any(|t| t == "Info one"),
            "a new routine toast replaced the info one",
        );
        r.ok(
            !all.iter().any(|t| t.contains("Project opened")),
            "no \"Project opened\" toast",
        );
    });
    p.shot(shots, "fields_toasts");

    // ---- the top bar at 864 -------------------------------------------------------------------
    resize(p, "fields", 864.0, 985.0, false);
    settle(p, 40);
    p.act(4, "fields: the compact top bar", |w, r| {
        let win = window(w);
        let mut q = w.query::<(Entity, &Name, &ComputedNode)>();
        let bars: Vec<Entity> = q
            .iter(w)
            .filter(|(_, n, c)| n.as_str().starts_with("studio.top") && c.size.x > 0.0)
            .map(|(e, ..)| e)
            .collect();
        r.ok(!bars.is_empty(), "the top bar has named parts");
        let out: Vec<String> = bars
            .iter()
            .filter(|e| {
                let a = rect_of(w, **e);
                a.max.x > win.x + 1.0 || a.min.x < -1.0
            })
            .map(|e| w.get::<Name>(*e).map(|n| n.to_string()).unwrap_or_default())
            .collect();
        r.ok(
            out.is_empty(),
            format!("no part of the top bar leaves the window ({out:?})"),
        );
    });
    p.shot(shots, "fields_topbar_864");
    resize(p, "fields", 1728.0, 985.0, false);
    settle(p, 20);
}
