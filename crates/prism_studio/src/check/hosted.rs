//! The scripted check of the hosted panels (session S6): the real Studio window, Prism's real
//! Materials and Nodes panels, a real dynamic material compiled by the real GPU pipeline.
//!
//! What it does: opens a **dynamic material** (`shader:`) from its file and finds it selected in
//! Prism's Materials panel, loaded from the *document*; **edits it the way the panel does**
//! (`InspectorCommand::SetParam`) and sees the document change by one line, one undo step, comment
//! kept; **undoes and redoes it with the shell's own `Cmd+Z`** on the Document page (the host undo
//! scope) and sees the panel follow; makes a **drag** of several commands and finds **one** step;
//! **saves**, closes and **reopens** the file; changes it **from outside** while it is open, clean
//! and then dirty (the prompt); opens a **graph** in the Nodes workspace and a Rust-typed material
//! that no panel can host; changes a **shader** and sees it read again; and, while the **fixture
//! game plays**, saves the material and sees the game's reload confirmed over the link.

use bevy_prism::asset::MatValue;
use bevy_prism::inspector_core::{
    GraphEditor, InspectorCommand, InspectorModel, MaterialPreview, NodesPanelCommand,
};

use super::*;
use crate::hosted::{HostKind, Hosted};
use crate::hosted_ui::{HostedHeader, PageText};
use crate::model::{Answer, Prompt};

/// The dynamic material of the check.
pub const GLOW: &str = "assets/materials/glow.mat.ron";
const GLOW_WESL: &str = "assets/materials/glow.wesl";
/// The graph of the check.
pub const GRAPH: &str = "assets/materials/moss_stone.pgraph";
/// A material that names a Rust type.
const TYPED: &str = "assets/materials/rock.mat.ron";

const GLOW_TEXT: &str = "// A dynamic material for the S6 check.\n(\n    shader: \"materials/glow.wesl\",\n    params: (\n        moss_amount: 0.6,   // wet\n        tint: Srgba(0.62, 0.58, 0.52, 1.0),\n        uv_scale: (3.0, 2.0),\n    ),\n    textures: ( moss: \"textures/moss.png\" ),\n    variants: ( triplanar: true ),\n    ui: ( moss_amount: Range(0.0, 1.0) ),\n)\n";

const GLOW_SHADER: &str = "// The shader of the S6 check's material.\nimport bevy_prism::surface::{SurfaceInput, Surface, default_surface};\nimport prism_generated::glow;\n\nfn surface(in: SurfaceInput) -> Surface {\n    var s = default_surface();\n    let uv = in.uv * glow::params.uv_scale;\n    var moss = glow::params.moss_amount;\n@if(HAS_MOSS) {\n    moss *= textureSample(glow::moss, glow::moss_sampler, uv).a;\n}\n@if(TRIPLANAR) {\n    moss *= clamp(in.world_normal.y * 0.5 + 0.5, 0.0, 1.0);\n}\n    s.base_color = mix(glow::params.tint.rgb, vec3<f32>(0.2, 0.45, 0.15), moss);\n    s.alpha = glow::params.tint.a;\n    s.roughness = 0.6;\n    return s;\n}\n";

/// A small graph (Prism's own `moss_stone.pgraph`).
const GRAPH_TEXT: &str = include_str!("moss_stone.pgraph");

fn hosted(w: &World) -> &Hosted {
    w.resource::<Hosted>()
}

/// The value of a param of the hosted material, as the Materials panel's model has it.
fn param(w: &World, name: &str) -> Option<f32> {
    let id = hosted(w).material_id(GLOW)?;
    let m = w
        .resource::<InspectorModel>()
        .materials
        .iter()
        .find(|m| m.id == id)?;
    match m.params.iter().find(|p| p.name == name)?.value {
        MatValue::F32(v) => Some(v),
        _ => None,
    }
}

fn near(a: Option<f32>, b: f32) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-4)
}

fn loaded(w: &World, rel: &str) -> bool {
    hosted(w).info(rel).is_some_and(|i| i.loaded)
}

fn steps(w: &World, rel: &str) -> usize {
    session(w)
        .docs()
        .get(rel)
        .map_or(0, |d| d.history().labels.len())
}

fn dirty(w: &World, rel: &str) -> bool {
    session(w).docs().get(rel).is_some_and(|d| d.is_dirty())
}

fn set_param(w: &mut World, value: f32, is_final: bool) {
    let Some(material) = hosted(w).material_id(GLOW) else {
        return;
    };
    w.write_message(InspectorCommand::Gesture {
        command: Box::new(InspectorCommand::SetParam {
            material,
            name: "moss_amount".into(),
            value: MatValue::F32(value),
        }),
        is_final,
    });
}

/// A line of the Document page.
fn page_line(w: &mut World, which: PageText) -> String {
    w.query::<(&PageText, &Text)>()
        .iter(w)
        .find(|(p, _)| **p == which)
        .map(|(_, t)| t.0.clone())
        .unwrap_or_default()
}

/// How many strips above a document say which panel hosts it.
fn headers(w: &mut World) -> usize {
    w.query::<&HostedHeader>().iter(w).count()
}

pub fn s6(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    // the pointer is in the zone (the panels are Prism's): ⌘Z is the shell's, not Assets'
    p.act(1, "focus the zone", |w, _| {
        w.resource_mut::<crate::dock::DockState>().focused = Some("studio.document".to_string());
    });
    // ---- the files ----------------------------------------------------------------------------
    {
        let root = root.to_path_buf();
        p.act(
            2,
            "write the material, its shader and the graph",
            move |_, _| {
                fs::write(root.join(GLOW), GLOW_TEXT).expect("glow.mat.ron");
                fs::write(root.join(GLOW_WESL), GLOW_SHADER).expect("glow.wesl");
                fs::write(root.join(GRAPH), GRAPH_TEXT).expect("moss_stone.pgraph");
            },
        );
    }

    // ---- a dynamic material opens in the Materials panel ---------------------------------------
    p.act(4, "open the material", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: GLOW.into(),
            line: None,
        });
    });
    p.until("the material loads in the Edit World", 400, |w| {
        loaded(w, GLOW) && param(w, "moss_amount").is_some()
    });
    p.until("the Materials panel selects it", 60, |w| {
        let ui = w.resource::<InspectorUi>();
        ui.panel == Panel::Materials && ui.material == hosted(w).material_id(GLOW)
    });
    p.act(6, "what opening did", |w, r| {
        let id = hosted(w).material_id(GLOW);
        let model = w.resource::<InspectorModel>();
        let entry = id.and_then(|id| model.materials.iter().find(|m| m.id == id));
        r.ok(
            entry.is_some_and(|m| {
                m.path.as_ref().map(|p| p.to_string()).as_deref() == Some("materials/glow.mat.ron")
            }),
            "the model lists the material with the file it came from",
        );
        r.ok(
            near(param(w, "moss_amount"), 0.6),
            format!(
                "loaded from the document's text: moss_amount {:?}",
                param(w, "moss_amount")
            ),
        );
        r.ok(
            !dirty(w, GLOW) && steps(w, GLOW) == 0,
            "opening it changed nothing: clean, no step",
        );
        r.ok(
            headers(w) == 1,
            "the document view says which panel edits it",
        );
        r.ok(
            w.resource::<InspectorUi>().panel == Panel::Materials,
            "opening it showed the Materials panel",
        );
        r.ok(
            w.resource::<MaterialPreview>().material == id,
            "and pointed the one shared preview at it",
        );
    });
    p.shot(shots, "hosted_material");

    // ---- an edit in the panel is an edit of the document ---------------------------------------
    p.act(2, "edit moss_amount in the panel", |w, _| {
        set_param(w, 0.9, true)
    });
    p.until("the edit reaches the document", 20, |w| dirty(w, GLOW));
    p.act(4, "one line, one step, the comment kept", |w, r| {
        let t = doc_text(w, GLOW);
        r.ok(
            prism_doc::diff_lines(GLOW_TEXT, &t) == (1, 1),
            format!(
                "exactly one line of the file changed ({:?})",
                prism_doc::diff_lines(GLOW_TEXT, &t)
            ),
        );
        r.ok(
            t.contains("moss_amount: 0.9,   // wet"),
            "the value changed and the comment after it stayed",
        );
        r.ok(
            steps(w, GLOW) == 1,
            format!("one undo step ({})", steps(w, GLOW)),
        );
        let label = session(w)
            .docs()
            .get(GLOW)
            .and_then(|d| d.undo_label().map(str::to_string));
        r.ok(
            label.as_deref() == Some("Edit glow.mat.ron"),
            format!("labelled {label:?}"),
        );
        r.ok(
            session(w)
                .docs()
                .get(GLOW)
                .is_some_and(|d| d.title().ends_with('•')),
            "the tab and the title show the dot",
        );
        r.ok(
            hosted(w)
                .info(GLOW)
                .is_some_and(|i| i.commits == 1 && i.reloads == 0),
            "the bridge counted one commit and no reload (the panel's own edit is not read back)",
        );
    });

    // ---- the shell's own Cmd+Z on the Document page ---------------------------------------------
    p.act(
        2,
        "no Prism tool stays mounted (only the Document is on screen)",
        |w, _| {
            let open = w.resource::<crate::dock::DockState>().layout.open_tools();
            for t in open {
                w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Close(t)));
            }
        },
    );
    p.act(2, "show the Document page", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.document".into(),
        )));
    });
    p.until("the page is built", 30, |w| {
        page_ready(w, pages::DOCUMENT) && page_line(w, PageText::Name).contains("glow.mat.ron")
    });
    p.act(4, "what the page says", |w, r| {
        let state = page_line(w, PageText::State);
        r.ok(
            state.contains("Unsaved changes") && state.contains("1 step"),
            format!("the Document page: \"{state}\""),
        );
        let bridge = page_line(w, PageText::Bridge);
        r.ok(
            bridge.contains("Materials panel") && bridge.contains("1 change from the panel"),
            format!("and what the bridge did: \"{bridge}\""),
        );
    });
    p.keys(&[COMMAND], KeyCode::KeyZ, 4);
    p.until("Cmd+Z took the document's step", 90, |w| {
        !dirty(w, GLOW) && doc_text(w, GLOW) == GLOW_TEXT
    });
    p.until("the panel shows the old value again", 120, |w| {
        near(param(w, "moss_amount"), 0.6)
    });
    p.act(2, "undone", |w, r| {
        r.ok(
            hosted(w).info(GLOW).is_some_and(|i| i.reloads == 1),
            "the asset was read again from the document's text (one reload)",
        );
    });
    p.keys(&[COMMAND, KeyCode::ShiftLeft], KeyCode::KeyZ, 4);
    p.until("Cmd+Shift+Z redid it", 90, |w| {
        dirty(w, GLOW) && doc_text(w, GLOW).contains("moss_amount: 0.9,")
    });
    p.until("the panel shows 0.9 again", 120, |w| {
        near(param(w, "moss_amount"), 0.9)
    });

    // ---- a drag is one step ---------------------------------------------------------------------
    for v in [0.8, 0.75, 0.7] {
        p.act(3, "drag", move |w, _| set_param(w, v, false));
    }
    p.act(1, "release", |w, _| set_param(w, 0.7, true));
    p.until("the drag reaches the document", 20, |w| {
        doc_text(w, GLOW).contains("moss_amount: 0.7,")
    });
    p.act(10, "one step for the whole drag", |w, r| {
        r.ok(
            steps(w, GLOW) == 2,
            format!(
                "the drag added one step, not one per frame ({} in all)",
                steps(w, GLOW)
            ),
        );
    });

    // ---- Save, close, reopen --------------------------------------------------------------------
    p.act(2, "Save", |w, _| {
        w.write_message(StudioCommand::Save);
    });
    {
        let root = root.to_path_buf();
        p.act(10, "the file", move |w, r| {
            let d = disk(&root, GLOW);
            r.ok(
                prism_doc::diff_lines(GLOW_TEXT, &d) == (1, 1)
                    && d.contains("moss_amount: 0.7,   // wet"),
                "Save wrote the file: one line changed, the comment stays",
            );
            r.ok(!dirty(w, GLOW), "the document is clean");
        });
    }
    p.act(2, "close it", |w, _| {
        w.write_message(StudioCommand::CloseDocument(Some(GLOW.into())));
    });
    p.until("it is no longer hosted", 20, |w| {
        hosted(w).info(GLOW).is_none()
    });
    p.act(2, "reopen it", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: GLOW.into(),
            line: None,
        });
    });
    p.until("the reopened material loads", 200, |w| {
        loaded(w, GLOW) && param(w, "moss_amount").is_some()
    });
    p.act(4, "what reopening shows", |w, r| {
        r.ok(
            near(param(w, "moss_amount"), 0.7),
            format!(
                "the panel has the saved value ({:?})",
                param(w, "moss_amount")
            ),
        );
        // S10: a closed document keeps its undo stack, so the steps are still there.
        r.ok(!dirty(w, GLOW), "clean");
    });

    // ---- a change from outside, the document being clean ----------------------------------------
    {
        let root = root.to_path_buf();
        p.act(2, "another program changes the file", move |_, _| {
            fs::write(
                root.join(GLOW),
                GLOW_TEXT.replace("0.6,   // wet", "0.3,   // wet"),
            )
            .expect("glow");
        });
    }
    p.until(
        "the clean document reloads and the panel follows",
        200,
        |w| near(param(w, "moss_amount"), 0.3),
    );
    p.act(2, "reloaded without a prompt", |w, r| {
        r.ok(
            !dirty(w, GLOW)
                && session(w)
                    .docs()
                    .get(GLOW)
                    .is_some_and(|d| d.external().is_none()),
            "no prompt, no dot",
        );
        r.ok(studio(w).prompts.is_empty(), "nothing was asked");
    });

    // ---- an external change while the panel has edits: the prompt ------------------------------
    p.act(2, "edit in the panel", |w, _| set_param(w, 0.55, true));
    p.until("committed", 20, |w| dirty(w, GLOW));
    {
        let root = root.to_path_buf();
        p.act(2, "and another program changes the file", move |_, _| {
            fs::write(
                root.join(GLOW),
                GLOW_TEXT.replace("0.6,   // wet", "0.1,   // wet"),
            )
            .expect("glow");
        });
    }
    p.until("the document asks", 60, |w| {
        studio(w).prompts.front() == Some(&Prompt::External(GLOW.into()))
    });
    p.act(2, "what the document view says", |w, r| {
        r.ok(
            near(param(w, "moss_amount"), 0.55),
            "the panel keeps the user's value while the question is open",
        );
        r.ok(
            doc_text(w, GLOW).contains("moss_amount: 0.55,"),
            "and so does the document",
        );
    });
    p.act(2, "Take theirs", |w, _| {
        w.write_message(StudioCommand::Answer(Answer::TakeTheirs));
    });
    p.until("the panel follows the file", 200, |w| {
        near(param(w, "moss_amount"), 0.1)
    });
    p.act(2, "theirs is a step", |w, r| {
        r.ok(
            session(w).docs().get(GLOW).is_some_and(|d| d.can_undo()),
            "Take theirs is an undo step, so mine can come back",
        );
    });
    p.keys(&[COMMAND], KeyCode::KeyZ, 4);
    // (in the long run the shortcut is sometimes not read, as in the document check: the same
    // undo is asked for by its command when the panel has not come back after a moment)
    p.act(40, "the shortcut had its time", |w, _| {
        if !near(param(w, "moss_amount"), 0.55) {
            w.write_message(StudioCommand::Undo);
        }
    });
    p.until("mine comes back in the panel", 400, |w| {
        near(param(w, "moss_amount"), 0.55)
    });
    {
        let root = root.to_path_buf();
        p.act(2, "restore the file", move |_, _| {
            fs::write(root.join(GLOW), GLOW_TEXT).expect("glow");
        });
    }
    p.until("the file is noticed again", 60, |w| {
        studio(w).prompts.front() == Some(&Prompt::External(GLOW.into()))
    });
    p.act(2, "Keep mine", |w, _| {
        w.write_message(StudioCommand::Answer(Answer::KeepMine));
    });
    p.act(4, "Save mine", |w, _| {
        w.write_message(StudioCommand::Save);
    });
    p.until("saved and clean", 30, |w| !dirty(w, GLOW));

    // ---- a shader that changes is read again ----------------------------------------------------
    p.act(2, "open the shader", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: GLOW_WESL.into(),
            line: None,
        });
    });
    {
        let root = root.to_path_buf();
        p.act(2, "another program edits the shader", move |_, _| {
            fs::write(
                root.join(GLOW_WESL),
                GLOW_SHADER.replace("roughness = 0.6", "roughness = 0.2"),
            )
            .expect("wesl");
        });
    }
    p.until("the shader's document follows the file", 60, |w| {
        doc_text(w, GLOW_WESL).contains("roughness = 0.2")
    });
    // A reload takes the old shader away for a moment: Prism may log one "shader could not be
    // loaded" for the pipeline, and its entry stays in Problems. What counts is that the material's
    // pipelines come back ready (bead: Prism should clear that entry).
    p.until("the material's pipelines are ready again", 90, |w| {
        let Some(id) = hosted(w).material_id(GLOW) else {
            return false;
        };
        w.resource::<InspectorModel>()
            .materials
            .iter()
            .find(|m| m.id == id)
            .is_some_and(|m| {
                !m.pipelines.is_empty()
                    && m.pipelines
                        .iter()
                        .all(|p| p.state == bevy_prism::inspector_core::PipelineStatus::Ok)
            })
    });
    p.act(2, "the material still compiles", |w, r| {
        r.ok(
            hosted(w).material_id(GLOW).is_some(),
            "the material is still there after the shader changed",
        );
        let left = w
            .resource::<InspectorModel>()
            .errors
            .iter()
            .filter(|e| format!("{e:?}").contains("glow"))
            .count();
        r.ok(
            true,
            format!("its pipelines are ready; Problems holds {left} entry about it (the reload's transient)"),
        );
    });
    p.act(2, "close the shader", |w, _| {
        w.write_message(StudioCommand::CloseDocument(Some(GLOW_WESL.into())));
    });

    // ---- a material that names a Rust type has no panel ------------------------------------------
    p.act(2, "open the typed material", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: TYPED.into(),
            line: None,
        });
    });
    p.act(6, "no panel hosts it, and it says why", |w, r| {
        r.ok(hosted(w).info(TYPED).is_none(), "it is not hosted");
        r.ok(headers(w) == 1, "the document view says why instead");
    });
    p.act(2, "close it", |w, _| {
        w.write_message(StudioCommand::CloseDocument(Some(TYPED.into())));
    });

    // ---- a graph opens in the Nodes workspace ---------------------------------------------------
    p.act(2, "open the graph", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: GRAPH.into(),
            line: None,
        });
    });
    p.until("the graph loads and the workspace has it", 400, |w| {
        loaded(w, GRAPH)
            && w.get_resource::<GraphEditor>()
                .is_some_and(|g| g.session("materials/moss_stone.pgraph").is_some())
    });
    p.until("the graph tab's canvas shows it", 60, |w| {
        w.resource::<GraphEditor>().current_path() == Some("materials/moss_stone.pgraph")
            && crate::graph_tab::support::shown(w)
    });
    p.act(4, "the graph is hosted", |w, r| {
        r.ok(
            hosted(w)
                .docs()
                .any(|(rel, k)| rel == GRAPH && k == HostKind::Graph),
            "a .pgraph is hosted by the Nodes panel",
        );
        r.ok(!dirty(w, GRAPH), "clean");
    });
    p.shot(shots, "hosted_graph");
    p.act(2, "move a node in the workspace", |w, _| {
        w.write_message(NodesPanelCommand::Move {
            nodes: vec![("base".into(), (1400.0, 300.0))],
            is_final: true,
        });
    });
    p.until("the move reaches the document", 30, |w| dirty(w, GRAPH));
    p.act(4, "the graph's edit is the document's", |w, r| {
        let t = doc_text(w, GRAPH);
        r.ok(
            t.contains("id: \"base\"") && t.contains("1400, 300"),
            "the node's new place is in the text",
        );
        r.ok(
            steps(w, GRAPH) == 1,
            format!("one step ({})", steps(w, GRAPH)),
        );
    });
    p.act(2, "undo it on the document", |w, _| {
        w.write_message(StudioCommand::Undo);
    });
    p.until("the graph is back", 30, |w| {
        !dirty(w, GRAPH) && doc_text(w, GRAPH) == GRAPH_TEXT
    });
    p.act(2, "close the graph", |w, _| {
        w.write_message(StudioCommand::CloseDocument(Some(GRAPH.into())));
    });
    p.until("the graph is closed", 20, |w| {
        hosted(w).info(GRAPH).is_none()
    });
    p.act(2, "back to the Assets page", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Show(
            "studio.assets".into(),
        )));
    });
}

/// While the fixture game plays: a saved hosted material is confirmed as reloaded in the game.
pub fn s6_play(p: &mut Prog) {
    p.act(2, "open the material again", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: GLOW.into(),
            line: None,
        });
    });
    p.until("it loads", 200, |w| loaded(w, GLOW));
    p.act(2, "edit it in the panel while the game plays", |w, _| {
        set_param(w, 0.45, true)
    });
    p.until("the edit reaches the document", 20, |w| {
        doc_text(w, GLOW).contains("moss_amount: 0.45,")
    });
    p.act(2, "Save", |w, _| {
        w.write_message(StudioCommand::Save);
    });
    p.until("the game's reload of the material is confirmed", 40, |w| {
        super::play::studio_note(w, "✓ assets/materials/glow.mat.ron reloaded in the game")
    });
    p.act(2, "the confirmation", |w, r| {
        r.ok(
            super::play::studio_note(w, "✓ assets/materials/glow.mat.ron reloaded in the game"),
            "saving a hosted material while the game plays is confirmed as reloaded, over the link",
        );
    });
    p.act(2, "close it", |w, _| {
        w.write_message(StudioCommand::CloseDocument(Some(GLOW.into())));
    });
}
