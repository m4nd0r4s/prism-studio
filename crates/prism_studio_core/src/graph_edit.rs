//! The graph editor's model (I7): a `.pgraph` as boxes, pins and wires, and every edit of it as a
//! function from text to text.
//!
//! The format, the type rules and the palette are Prism's (`prism_nodes`, Bevy-free); this module
//! is the Studio's thin layer over them: [`snapshot`] turns a graph into what the canvas draws,
//! [`connect`] checks a wire with Prism's conversion rules before it makes it, and [`edit`] runs
//! one change on the text of a document (read, change, write canonically), so the document's own
//! history undoes it and `Cmd+S` saves it.
//!
//! No Bevy here.

pub use prism_nodes::Graph;
use prism_nodes::edit::{self, Accepts, InPort, OutPort, PaletteItem};
use prism_nodes::{GraphStore, Kind, Lit, Node, NodeLibrary, Op, Ty, Wire, node_types, type_check};

/// Is this document a shader graph?
pub fn is_graph(doc: &crate::document::Document) -> bool {
    doc.kind() == Some(&crate::kind::kinds::SHADER_GRAPH)
}

/// What the library and the store of the graphs know: the functions a `Call` node may name and the
/// subgraphs a `Subgraph` node may. Both empty until a project supplies them.
#[derive(Default)]
pub struct Know {
    pub lib: NodeLibrary,
    pub store: GraphStore,
}

/// A new graph of `name` (a surface graph with its output node), as the text of a file.
pub fn template(name: &str) -> String {
    let mut g = Graph::new(name, Kind::Surface);
    let mut out = Node::new("out", Op::SurfaceOutput);
    out.at = (640.0, 0.0);
    g.nodes.push(out);
    prism_nodes::write(&g)
}

/// A new **post** graph of `name` (the post pass of a camera): a `kind: Post` graph with its `PostOutput`, wired from the screen's colour so it
/// starts as "the image unchanged". `host` is the `PostProcessMaterial` type whose `#[param]`s it reads (`Fill from host` declares them);
/// it starts as the graph's own name. As the text of a file.
pub fn template_post(name: &str) -> String {
    let mut g = Graph::new(name, Kind::Post);
    g.host = Some(name.to_string());
    let mut colour = Node::new("screen", Op::Input("color".to_string()));
    colour.at = (0.0, 0.0);
    let mut out = Node::new("out", Op::PostOutput).with("color", Wire::from("screen"));
    out.at = (320.0, 0.0);
    g.nodes.push(colour);
    g.nodes.push(out);
    prism_nodes::write(&g)
}

/// Is this graph a post pass (`kind: Post`)?
pub fn is_post(g: &Graph) -> bool {
    matches!(g.kind, Kind::Post)
}

/// Reads the text of a `.pgraph`.
pub fn read(text: &str) -> Result<Graph, String> {
    prism_nodes::parse(text).map_err(|e| e.to_string())
}

/// One pin of a box: an input (what it takes, whether a wire feeds it) or an output (its type).
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub name: String,
    pub ty: Option<Ty>,
    /// An input: what it takes.
    pub accepts: Option<Accepts>,
    /// An input: a wire feeds it.
    pub wired: bool,
    /// An input: the constant it carries, as written (`0.5`).
    pub value: Option<String>,
}

/// One box of the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeBox {
    pub id: String,
    /// The label, or the op's name.
    pub title: String,
    /// The op's name (`Mul`).
    pub op: String,
    pub at: (f32, f32),
    pub ins: Vec<Pin>,
    pub outs: Vec<Pin>,
    pub mute: bool,
    /// A `Const` node's number.
    pub konst: Option<f32>,
    /// The type pass found an error on it.
    pub error: Option<String>,
}

/// One wire: output `from_port` of `from` into input `to_port` of `to`.
#[derive(Clone, Debug, PartialEq)]
pub struct WireView {
    pub from: String,
    pub from_port: String,
    pub to: String,
    pub to_port: String,
    pub ty: Option<Ty>,
    /// The wire's type fits the input (Prism's conversion rules).
    pub ok: bool,
}

/// What the canvas draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub name: String,
    pub kind: String,
    pub nodes: Vec<NodeBox>,
    pub wires: Vec<WireView>,
    /// Errors of the type pass, one line each.
    pub problems: Vec<String>,
}

impl Snapshot {
    pub fn node(&self, id: &str) -> Option<&NodeBox> {
        self.nodes.iter().find(|n| n.id == id)
    }
}

fn lit_text(l: &Lit) -> String {
    match l {
        Lit::F32(v) => prism_nodes::write_f32(*v),
        Lit::I32(v) => v.to_string(),
        Lit::U32(v) => v.to_string(),
        Lit::Bool(v) => v.to_string(),
        Lit::Vec(v) => format!(
            "({})",
            v.iter()
                .map(|f| prism_nodes::write_f32(*f))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        other => format!("{other:?}"),
    }
}

/// The input ports of `node`: Prism's when it knows the op, else the wires the node has.
fn ins_of(g: &Graph, n: &Node, k: &Know) -> Vec<InPort> {
    let ports = edit::input_ports(g, n, &k.lib, &k.store);
    if !ports.is_empty() || n.inputs.is_empty() {
        return ports;
    }
    n.inputs
        .0
        .iter()
        .map(|p| InPort {
            name: p.name.clone(),
            accepts: Accepts::Any,
            default: None,
            optional: true,
            hidden: false,
            range: None,
            ui: None,
        })
        .collect()
}

fn outs_of(g: &Graph, n: &Node, k: &Know, types: &edit::Types) -> Vec<OutPort> {
    edit::output_ports(g, n, &k.lib, &k.store, types)
}

/// The boxes, pins and wires of `g`.
pub fn snapshot(g: &Graph, k: &Know) -> Snapshot {
    let (types, diags) = type_check(g, &k.lib, &k.store);
    let mut snap = Snapshot {
        name: g.name.clone(),
        kind: g.kind.name().to_string(),
        ..Snapshot::default()
    };
    for d in &diags {
        snap.problems.push(d.message.clone());
    }
    for n in &g.nodes {
        let ins: Vec<Pin> = ins_of(g, n, k)
            .into_iter()
            .filter(|p| !p.hidden)
            .map(|p| {
                let wire = n.inputs.get(&p.name).map(|w| &w.wire);
                Pin {
                    value: match wire {
                        Some(Wire::Const(l)) => Some(lit_text(l)),
                        Some(Wire::From(..)) => None,
                        None => p.default.as_ref().map(lit_text),
                    },
                    wired: matches!(wire, Some(Wire::From(..))),
                    ty: None,
                    accepts: Some(p.accepts),
                    name: p.name,
                }
            })
            .collect();
        let outs = outs_of(g, n, k, &types)
            .into_iter()
            .map(|o| Pin {
                name: o.name,
                ty: o.ty,
                accepts: None,
                wired: false,
                value: None,
            })
            .collect();
        let title = n.label.clone().unwrap_or_else(|| match &n.op {
            Op::Input(f) | Op::Property(f) => f.clone(),
            op => op.name().to_string(),
        });
        let error = diags
            .iter()
            .find(|d| d.node.as_deref() == Some(n.id.as_str()))
            .map(|d| d.message.clone());
        snap.nodes.push(NodeBox {
            id: n.id.clone(),
            title,
            op: n.op.name().to_string(),
            at: n.at,
            ins,
            outs,
            mute: n.mute,
            konst: match &n.op {
                Op::Const(Lit::F32(v)) => Some(*v),
                _ => None,
            },
            error,
        });
    }
    for n in &g.nodes {
        let to_ports = ins_of(g, n, k);
        for p in &n.inputs.0 {
            let Wire::From(src, port) = &p.wire else {
                continue;
            };
            let Some(s) = g.node(src) else { continue };
            let outs = outs_of(g, s, k, &types);
            let Some(out) = edit::wire_output(&outs, port) else {
                continue;
            };
            let ok = match (to_ports.iter().find(|i| i.name == p.name), out.ty) {
                (Some(i), Some(t)) => i.accepts.conv(t).is_some(),
                _ => true,
            };
            snap.wires.push(WireView {
                from: src.clone(),
                from_port: out.name.clone(),
                to: n.id.clone(),
                to_port: p.name.clone(),
                ty: out.ty,
                ok,
            });
        }
    }
    snap
}

/// The width of a box on the canvas at zoom 1.
pub const NODE_W: f32 = 200.0;
/// The height of a box's title.
pub const HEAD_H: f32 = 26.0;
/// The height of a row of pins.
pub const ROW_H: f32 = 22.0;

/// The height of a box: the title and the taller of its two columns of pins.
pub fn node_height(b: &NodeBox) -> f32 {
    HEAD_H + ROW_H * b.ins.len().max(b.outs.len()).max(1) as f32 + 6.0
}

/// The palette: every node the graph can add.
pub fn palette(g: &Graph, k: &Know) -> Vec<PaletteItem> {
    edit::palette_items(g, &k.lib, &k.store)
}

/// The entries of `items` that match `query`, best first.
pub fn search(items: &[PaletteItem], query: &str) -> Vec<usize> {
    edit::search(items, query, None)
}

/// A short type name (`f32`, `vec3`).
pub fn short_ty(t: Ty) -> String {
    edit::short_ty(t)
}

/// Adds the palette entry `key` at `at`; the id of the new node.
pub fn add_node(g: &mut Graph, k: &Know, key: &str, at: (f32, f32)) -> Result<String, String> {
    let items = palette(g, k);
    let item = items
        .iter()
        .find(|i| i.key == key)
        .ok_or_else(|| format!("the palette has no `{key}`"))?;
    let node = edit::new_node(g, item, at);
    let id = node.id.clone();
    g.nodes.push(node);
    Ok(id)
}

/// Connects output `out` of `from` to input `inp` of `to`, checking the cycle and the type the way
/// Prism does (the conversions of its type rules); the wire replaces the one the input had.
pub fn connect(
    g: &mut Graph,
    k: &Know,
    from: &str,
    out: &str,
    to: &str,
    inp: &str,
) -> Result<(), String> {
    let src = g.node(from).ok_or_else(|| format!("no node `{from}`"))?;
    let dst = g.node(to).ok_or_else(|| format!("no node `{to}`"))?;
    if edit::would_cycle(g, from, to) {
        return Err(format!("`{from}` and `{to}` would feed each other"));
    }
    let types = node_types(g, &k.lib, &k.store);
    let outs = outs_of(g, src, k, &types);
    let o = outs
        .iter()
        .find(|o| o.name == out)
        .ok_or_else(|| format!("`{from}` has no output `{out}`"))?;
    let port = ins_of(g, dst, k)
        .into_iter()
        .find(|p| p.name == inp)
        .ok_or_else(|| format!("`{to}` has no input `{inp}`"))?;
    if let Some(t) = o.ty
        && port.accepts.conv(t).is_none()
    {
        return Err(format!(
            "`{from}.{out}` is a {}: `{to}.{inp}` does not take it",
            short_ty(t)
        ));
    }
    let wire = edit::wire_from(from, &outs, out);
    let dst = g.nodes.iter_mut().find(|n| n.id == to).expect("checked");
    dst.inputs.set(inp, wire);
    Ok(())
}

/// Cuts the wire into input `inp` of `to`.
pub fn disconnect(g: &mut Graph, to: &str, inp: &str) -> Result<(), String> {
    let n = g
        .nodes
        .iter_mut()
        .find(|n| n.id == to)
        .ok_or_else(|| format!("no node `{to}`"))?;
    let before = n.inputs.0.len();
    n.inputs.0.retain(|p| p.name != inp);
    if n.inputs.0.len() == before {
        return Err(format!("`{to}.{inp}` has no wire"));
    }
    Ok(())
}

/// Moves `id` to `at`.
pub fn move_node(g: &mut Graph, id: &str, at: (f32, f32)) -> Result<(), String> {
    let n = g
        .nodes
        .iter_mut()
        .find(|n| n.id == id)
        .ok_or_else(|| format!("no node `{id}`"))?;
    n.at = at;
    Ok(())
}

/// Deletes `id` and every wire that read it.
pub fn remove_node(g: &mut Graph, id: &str) -> Result<(), String> {
    if g.node(id).is_none() {
        return Err(format!("no node `{id}`"));
    }
    g.nodes.retain(|n| n.id != id);
    for n in &mut g.nodes {
        n.inputs
            .0
            .retain(|p| !matches!(&p.wire, Wire::From(s, _) if s == id));
    }
    Ok(())
}

/// Sets the constant on input `inp` of `id` (a `Const` node's own value when `inp` is empty).
pub fn set_value(g: &mut Graph, id: &str, inp: &str, v: f32) -> Result<(), String> {
    let n = g
        .nodes
        .iter_mut()
        .find(|n| n.id == id)
        .ok_or_else(|| format!("no node `{id}`"))?;
    if inp.is_empty() {
        return match &mut n.op {
            Op::Const(l) => {
                *l = Lit::F32(v);
                Ok(())
            }
            _ => Err(format!("`{id}` is not a constant")),
        };
    }
    n.inputs.set(inp, Wire::Const(Lit::F32(v)));
    Ok(())
}

/// Runs one change on the text of a graph: read, change, write canonically. The error is a
/// sentence for the user; the text is untouched when it fails.
pub fn edit(
    text: &str,
    f: impl FnOnce(&mut Graph) -> Result<(), String>,
) -> Result<String, String> {
    let mut g = read(text)?;
    f(&mut g)?;
    Ok(prism_nodes::write(&g))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph() -> (String, Know) {
        (template("t"), Know::default())
    }

    #[test]
    fn a_new_graph_reads_and_has_its_output() {
        let g = read(&template("glow")).unwrap();
        assert_eq!(g.name, "glow");
        assert!(g.node("out").is_some());
        let snap = snapshot(&g, &Know::default());
        assert_eq!(snap.nodes.len(), 1);
        assert!(!snap.node("out").unwrap().ins.is_empty());
    }

    #[test]
    fn nodes_connect_with_the_type_rules_and_disconnect() {
        let (text, k) = graph();
        let mut g = read(&text).unwrap();
        let t = add_node(&mut g, &k, "op:Time", (0.0, 0.0)).unwrap();
        let m = add_node(&mut g, &k, "op:Mul", (200.0, 0.0)).unwrap();
        connect(&mut g, &k, &t, "out", &m, "a").unwrap();
        let snap = snapshot(&g, &k);
        assert_eq!(snap.wires.len(), 1);
        assert!(snap.wires[0].ok);
        let text = prism_nodes::write(&g);
        let cut = edit(&text, |g| disconnect(g, &m, "a")).unwrap();
        assert!(snapshot(&read(&cut).unwrap(), &k).wires.is_empty());
        assert!(edit(&text, |g| disconnect(g, &m, "b")).is_err());
    }

    #[test]
    fn a_wire_that_loops_or_names_nothing_is_refused() {
        let (text, k) = graph();
        let mut g = read(&text).unwrap();
        let a = add_node(&mut g, &k, "op:Add", (0.0, 0.0)).unwrap();
        let b = add_node(&mut g, &k, "op:Add", (200.0, 0.0)).unwrap();
        connect(&mut g, &k, &a, "out", &b, "a").unwrap();
        let e = connect(&mut g, &k, &b, "out", &a, "a").unwrap_err();
        assert!(e.contains("feed each other"), "{e}");
        assert!(connect(&mut g, &k, &a, "nope", &b, "b").is_err());
        assert!(connect(&mut g, &k, &a, "out", &b, "nope").is_err());
    }

    #[test]
    fn a_wire_of_a_type_the_port_does_not_take_is_refused() {
        let (text, k) = graph();
        let mut g = read(&text).unwrap();
        // a boolean does not become a color
        let node = edit::node_for_op(&g, Op::Const(Lit::Bool(true)), None, (0.0, 0.0));
        let id = node.id.clone();
        g.nodes.push(node);
        let snap = snapshot(&g, &k);
        let color = snap
            .node("out")
            .unwrap()
            .ins
            .iter()
            .find(|p| matches!(p.accepts, Some(Accepts::Fixed(t)) if t.width() == Some(3)))
            .map(|p| p.name.clone())
            .expect("the surface output has a vec3 input");
        let e = connect(&mut g, &k, &id, "out", "out", &color).unwrap_err();
        assert!(e.contains("does not take it"), "{e}");
        assert!(g.node("out").unwrap().inputs.get(&color).is_none());
    }

    #[test]
    fn move_delete_and_set_value_round_trip() {
        let (text, k) = graph();
        let mut g = read(&text).unwrap();
        let m = add_node(&mut g, &k, "op:Mul", (0.0, 0.0)).unwrap();
        move_node(&mut g, &m, (120.0, 40.0)).unwrap();
        set_value(&mut g, &m, "b", 2.0).unwrap();
        let again = read(&prism_nodes::write(&g)).unwrap();
        assert_eq!(again.node(&m).unwrap().at, (120.0, 40.0));
        let snap = snapshot(&again, &k);
        let pin = snap
            .node(&m)
            .unwrap()
            .ins
            .iter()
            .find(|p| p.name == "b")
            .unwrap();
        assert_eq!(pin.value.as_deref(), Some("2.0"));
        remove_node(&mut g, &m).unwrap();
        assert!(g.node(&m).is_none());
    }

    #[test]
    fn the_palette_is_searchable() {
        let (text, k) = graph();
        let g = read(&text).unwrap();
        let items = palette(&g, &k);
        assert!(!items.is_empty());
        let hits = search(&items, "multiply");
        assert!(
            hits.iter().any(|i| items[*i].key == "op:Mul"),
            "{} hits",
            hits.len()
        );
        assert!(search(&items, "zzzzqqq").is_empty());
    }

    #[test]
    fn a_new_post_graph_is_a_post_pass_that_passes_the_screen_through() {
        let g = read(&template_post("grade")).unwrap();
        assert!(is_post(&g) && !is_post(&read(&template("x")).unwrap()));
        assert_eq!(g.name, "grade");
        assert_eq!(
            g.host.as_deref(),
            Some("grade"),
            "the host is the PostProcessMaterial of the same name"
        );
        let k = Know::default();
        let snap = snapshot(&g, &k);
        assert_eq!(snap.nodes.len(), 2, "the screen colour and the output");
        assert_eq!(snap.wires.len(), 1);
        assert!(
            snap.wires[0].ok && snap.nodes.iter().all(|n| n.error.is_none()),
            "{:?}",
            snap.nodes
        );
        // the palette of a post graph has its own output and the screen's nodes, and no surface output
        let items = palette(&g, &k);
        assert!(
            !items.iter().any(|i| i.key.contains("SurfaceOutput")),
            "a surface output in a post graph"
        );
        assert!(
            items.iter().any(|i| i.key == "op:Mix"),
            "the basic nodes are there (the screen's own come from the library the editor loads)"
        );
        // an edit round-trips: a mix of two colours into the output
        let mut g = g;
        let m = add_node(&mut g, &k, "op:Mix", (160.0, 0.0)).unwrap();
        connect(&mut g, &k, "screen", "out", &m, "a").unwrap();
        connect(&mut g, &k, "screen", "out", &m, "b").unwrap();
        let again = read(&prism_nodes::write(&g)).unwrap();
        assert!(is_post(&again) && again.node(&m).is_some());
    }
}
