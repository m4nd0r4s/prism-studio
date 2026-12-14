//! The graph editor's state and what each command does to the document (I7).
//!
//! Every edit is `prism_studio_core::graph_edit::edit` on the document's text: one undo step, the
//! dirty dot, `Cmd+S`. The view (pan, zoom, the selection, the open menu) is not part of the
//! document and has no undo.

use bevy::math::{Rect, Vec2};
use bevy_prism::inspector::widgets::node_canvas::geom;
use prism_studio_core::graph_edit as ge;
use prism_studio_core::kind::kinds;

use crate::commands::{Effect, toast_err};
use crate::model::Studio;

/// The editor's state.
#[derive(Default)]
pub struct GraphState {
    /// The selected nodes; the last is the primary (the one Properties shows).
    pub sel: Vec<String>,
    /// Where the canvas origin is in the view, px.
    pub pan: Vec2,
    /// The zoom; 0 until the first fit.
    pub zoom: f32,
    /// The size of the canvas, px (the view measures it).
    pub view: Vec2,
    /// The add-node menu is open: the canvas position a new node goes at.
    pub menu: Option<(f32, f32)>,
    /// The menu's search text.
    pub query: String,
    /// Why the last edit was refused (a wire that does not type), until the next edit.
    pub notice: Option<String>,
    /// Grows with every change the canvas must be built again for.
    pub rev: u64,
    /// The document the view was fitted for.
    pub fitted: Option<String>,
    /// The functions and subgraphs the palette offers beyond the compiler's own.
    pub know: ge::Know,
}

impl GraphState {
    /// The zoom in use.
    pub fn zoom(&self) -> f32 {
        if self.zoom <= 0.0 { 1.0 } else { self.zoom }
    }

    /// The primary selected node.
    pub fn primary(&self) -> Option<&str> {
        self.sel.last().map(String::as_str)
    }
}

/// What the canvas and its menu do.
#[derive(Clone, Debug, PartialEq)]
pub enum GraphCmd {
    /// Select a node (`None`: none); `extend` adds or removes it.
    Select { id: Option<String>, extend: bool },
    /// Moves the canvas by `delta` px.
    Pan(Vec2),
    /// Zooms by `factor` around the view point `at`.
    Zoom { factor: f32, at: Vec2 },
    /// Fits every node in the view.
    Fit,
    /// Opens the add-node menu at a canvas position (`Some(None)`: the middle of the view), or
    /// closes it (`None`).
    Menu(Option<Option<(f32, f32)>>),
    /// The menu's search text.
    Query(String),
    /// Adds the palette entry `key` at the menu's position.
    Add { key: String },
    /// Connects an output to an input.
    Connect {
        from: String,
        out: String,
        to: String,
        inp: String,
    },
    /// Cuts the wire into an input.
    Disconnect { to: String, inp: String },
    /// Moves nodes to canvas positions (one undo step).
    Move(Vec<(String, (f32, f32))>),
    /// Deletes the selection.
    Delete,
    /// Sets the constant on an input (a `Const` node's own value when `inp` is empty).
    SetValue { id: String, inp: String, value: f32 },
}

impl Studio {
    /// The active document when it is a shader graph.
    pub fn graph_doc(&self) -> Option<String> {
        let d = self.session.as_ref()?.docs().active_doc()?;
        (d.kind() == Some(&kinds::SHADER_GRAPH)).then(|| d.rel().to_string())
    }

    /// The graph of the active document as it says now.
    pub fn graph(&self) -> Option<Result<ge::Graph, String>> {
        let rel = self.graph_doc()?;
        let d = self.session.as_ref()?.docs().get(&rel)?;
        Some(ge::read(d.text()))
    }

    /// What the canvas draws.
    pub fn graph_snapshot(&self) -> Option<Result<ge::Snapshot, String>> {
        Some(
            self.graph()?
                .map(|g| ge::snapshot(&g, &self.graph_state.know)),
        )
    }

    fn graph_changed(&mut self) {
        self.revs.bar += 1;
        self.revs.doc += 1;
        self.graph_state.rev += 1;
        self.scene.revs.details += 1;
    }

    /// Applies one change of the graph as one undo step.
    fn edit_graph(
        &mut self,
        label: &str,
        fx: &mut Vec<Effect>,
        f: impl FnOnce(&mut ge::Graph, &ge::Know) -> Result<(), String>,
    ) -> bool {
        let Some(rel) = self.graph_doc() else {
            return false;
        };
        let know = std::mem::take(&mut self.graph_state.know);
        let text = self
            .session
            .as_ref()
            .and_then(|s| s.docs().get(&rel))
            .map(|d| d.text().to_string());
        let Some(text) = text else {
            self.graph_state.know = know;
            return false;
        };
        let result = ge::edit(&text, |g| f(g, &know));
        self.graph_state.know = know;
        match result {
            Ok(new) if new == text => false,
            Ok(new) => {
                let doc = self
                    .session
                    .as_mut()
                    .and_then(|s| s.docs_mut().get_mut(&rel))
                    .expect("the document is open");
                match doc.replace_text(&new, label) {
                    Ok(()) => {
                        self.graph_state.notice = None;
                        self.graph_changed();
                        true
                    }
                    Err(e) => {
                        fx.push(toast_err("Could not change the graph", e.to_string()));
                        false
                    }
                }
            }
            Err(e) => {
                self.graph_state.notice = Some(e.clone());
                self.graph_state.rev += 1;
                self.revs.doc += 1;
                fx.push(toast_err("Could not change the graph", e));
                false
            }
        }
    }

    /// The canvas rectangle of every node.
    fn graph_bounds(&self) -> Option<Rect> {
        let snap = self.graph_snapshot()?.ok()?;
        let mut rect: Option<Rect> = None;
        for n in &snap.nodes {
            let r = Rect::from_corners(
                Vec2::new(n.at.0, n.at.1),
                Vec2::new(n.at.0 + ge::NODE_W, n.at.1 + ge::node_height(n)),
            );
            rect = Some(rect.map_or(r, |a| a.union(r)));
        }
        rect
    }

    /// Fits every node in the view (when the view has a size).
    pub fn graph_fit(&mut self) {
        let view = self.graph_state.view;
        if view.x < 50.0 || view.y < 50.0 {
            return;
        }
        match self.graph_bounds() {
            Some(rect) => {
                let (z, o) = geom::frame(rect, view, 40.0, 1.0);
                self.graph_state.zoom = z.clamp(0.5, 1.6);
                self.graph_state.pan = if z < 0.5 {
                    // the zoom stopped at its floor: keep the top left corner in view
                    Vec2::new(40.0, 40.0) - rect.min * 0.5
                } else {
                    o
                };
            }
            None => {
                self.graph_state.pan = Vec2::new(40.0, 40.0);
                self.graph_state.zoom = 1.0;
            }
        }
        self.graph_state.rev += 1;
        self.revs.doc += 1;
    }

    /// The graph editor's commands.
    pub fn run_graph(&mut self, cmd: GraphCmd, fx: &mut Vec<Effect>) {
        match cmd {
            GraphCmd::Select { id, extend } => {
                let sel = &mut self.graph_state.sel;
                match id {
                    None => sel.clear(),
                    Some(id) if extend => {
                        if let Some(i) = sel.iter().position(|s| *s == id) {
                            sel.remove(i);
                        } else {
                            sel.push(id);
                        }
                    }
                    Some(id) => {
                        // a node of a selection that is dragged stays in it
                        if !sel.contains(&id) {
                            *sel = vec![id];
                        } else if sel.last() != Some(&id) {
                            sel.retain(|s| *s != id);
                            sel.push(id);
                        }
                    }
                }
                // the canvas is not rebuilt: the boxes repaint their border (a press that selects
                // must not remove the box being dragged)
                self.graph_state.rev += 1;
                self.scene.revs.details += 1;
            }
            GraphCmd::Pan(d) => {
                self.graph_state.pan += d;
            }
            GraphCmd::Zoom { factor, at } => {
                let g = &mut self.graph_state;
                let (z, o) = geom::zoom_about(g.zoom(), g.pan, factor, at, 1.6);
                if z >= 0.5 {
                    g.zoom = z;
                    g.pan = o;
                    g.rev += 1;
                    self.revs.doc += 1;
                }
            }
            GraphCmd::Fit => self.graph_fit(),
            GraphCmd::Menu(open) => {
                match open {
                    Some(at) => {
                        let g = &self.graph_state;
                        let at = at.unwrap_or_else(|| {
                            let p = geom::to_canvas(g.view * 0.5, g.zoom(), g.pan);
                            (p.x - ge::NODE_W * 0.5, p.y - 30.0)
                        });
                        self.graph_state.menu = Some(at);
                    }
                    None => self.graph_state.menu = None,
                }
                self.graph_state.query.clear();
                self.graph_state.rev += 1;
                self.revs.doc += 1;
            }
            // the menu's list follows the text without the canvas being built again (the field
            // keeps its focus)
            GraphCmd::Query(q) => self.graph_state.query = q,
            GraphCmd::Add { key } => {
                let at = self.graph_state.menu.unwrap_or((0.0, 0.0));
                let mut made = String::new();
                let label = format!("Add {}", key.rsplit(':').next().unwrap_or(&key));
                let ok = self.edit_graph(&label, fx, |g, k| {
                    made = ge::add_node(g, k, &key, at)?;
                    Ok(())
                });
                self.graph_state.menu = None;
                self.graph_state.query.clear();
                if ok {
                    self.graph_state.sel = vec![made];
                }
                self.graph_changed();
            }
            GraphCmd::Connect { from, out, to, inp } => {
                self.edit_graph("Connect", fx, |g, k| {
                    ge::connect(g, k, &from, &out, &to, &inp)
                });
            }
            GraphCmd::Disconnect { to, inp } => {
                self.edit_graph("Disconnect", fx, |g, _| ge::disconnect(g, &to, &inp));
            }
            GraphCmd::Move(moves) => {
                self.edit_graph("Move", fx, |g, _| {
                    for (id, at) in &moves {
                        ge::move_node(g, id, *at)?;
                    }
                    Ok(())
                });
            }
            GraphCmd::Delete => {
                let ids = self.graph_state.sel.clone();
                if ids.is_empty() {
                    return;
                }
                let done = self.edit_graph("Delete", fx, |g, _| {
                    for id in &ids {
                        // the graph's output stays: a graph without one compiles to nothing
                        if g.node(id).is_some_and(|n| n.op.is_output()) {
                            continue;
                        }
                        ge::remove_node(g, id)?;
                    }
                    Ok(())
                });
                if done {
                    self.graph_state.sel.clear();
                    self.graph_changed();
                }
            }
            GraphCmd::SetValue { id, inp, value } => {
                self.edit_graph("Set value", fx, |g, _| ge::set_value(g, &id, &inp, value));
            }
        }
    }
}
