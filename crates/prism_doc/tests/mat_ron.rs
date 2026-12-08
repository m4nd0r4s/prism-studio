//! `.mat.ron` files round-trip through `RonDoc`: the text is unchanged by reading it, by writing a
//! value back as it is, and a slider edit changes exactly one line.

use prism_doc::{Kind, Path, RonDoc, Seg, diff_lines};

const FILES: [(&str, &str); 5] = [
    ("rock", include_str!("fixtures/rock.mat.ron")),
    ("rock_mossy", include_str!("fixtures/rock_mossy.mat.ron")),
    ("dd_all", include_str!("fixtures/dd_all.mat.ron")),
    ("vfx_fire", include_str!("fixtures/vfx_fire.mat.ron")),
    (
        "moss_stone_mat",
        include_str!("fixtures/moss_stone_mat.mat.ron"),
    ),
];

/// Every leaf of the document, as a path.
fn leaves(doc: &RonDoc, path: &Path, out: &mut Vec<Path>) {
    let (kind, rows) = doc.entries(path).unwrap();
    if kind == Kind::Leaf {
        out.push(path.clone());
    }
    for r in rows {
        leaves(doc, &path.join(r.seg), out);
    }
}

#[test]
fn every_file_round_trips() {
    for (name, src) in FILES {
        let doc = RonDoc::parse(src).unwrap();
        assert_eq!(doc.text(), src, "{name}");
        let mut all = vec![];
        leaves(&doc, &Path::root(), &mut all);
        assert!(!all.is_empty(), "{name}");
        // Writing each value back as it is changes nothing, anywhere.
        let mut d = RonDoc::parse(src).unwrap();
        for p in &all {
            let text = d.get(p).unwrap().to_string();
            let e = d.set(p, &text).unwrap();
            assert!(e.is_noop(), "{name}: {p}");
        }
        assert_eq!(d.text(), src, "{name}");
    }
}

#[test]
fn a_slider_drag_is_one_line_and_keeps_the_comment() {
    let src = FILES[0].1;
    let mut d = RonDoc::parse(src).unwrap();
    let p: Path = "params/moss_amount".parse().unwrap();
    assert_eq!(d.get(&p), Some("0.6"));
    for v in ["0.61", "0.62", "0.7", "0.6"] {
        d.set(&p, v).unwrap();
        assert_eq!(
            diff_lines(src, d.text()),
            if v == "0.6" { (0, 0) } else { (1, 1) }
        );
    }
    assert_eq!(d.text(), src, "back to the first value is the first text");
    // The colour channel, in a named tuple, with its trailing comment.
    let tint: Path = "params/tint/#0".parse().unwrap();
    d.set(&tint, "0.5").unwrap();
    assert!(
        d.text()
            .contains("Srgba(0.5, 0.58, 0.52, 1.0),    // stone color")
    );
}

#[test]
fn adding_a_param_to_a_one_line_material_stays_on_the_line() {
    let src = FILES[1].1; // ( parent: "...", params: ( moss_amount: 0.9 ) )
    let mut d = RonDoc::parse(src).unwrap();
    d.set_entry(&"params".parse::<Path>().unwrap(), "uv_scale", "2.0")
        .unwrap();
    assert_eq!(diff_lines(src, d.text()), (1, 1));
    assert!(
        d.text()
            .contains("params: ( moss_amount: 0.9, uv_scale: 2.0 )"),
        "{}",
        d.text()
    );
    d.remove(&[Seg::key("params"), Seg::key("moss_amount")])
        .unwrap();
    assert!(
        d.text().contains("params: ( uv_scale: 2.0 )"),
        "{}",
        d.text()
    );
}

#[test]
fn a_material_without_params_gets_a_section_as_one_line() {
    let src = FILES[4].1;
    let mut d = RonDoc::parse(src).unwrap();
    d.set_entry(&[], "params", "( moss_amount: 0.5 )").unwrap();
    assert_eq!(diff_lines(src, d.text()), (0, 1));
    assert_eq!(
        d.get(&"params/moss_amount".parse::<Path>().unwrap()),
        Some("0.5")
    );
}
