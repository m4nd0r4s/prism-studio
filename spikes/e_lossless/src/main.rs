//! Spike (e) demo: `cargo run -p spike_e_lossless --release` prints the edits and their diffs.
use spike_e_lossless::{DocError, RonDoc, Seg, diff_lines};

fn show(title: &str, before: &str, after: &str) {
    let (rm, add) = diff_lines(before, after);
    println!("### {title}: -{rm} +{add} lines");
    let (a, b): (Vec<_>, Vec<_>) = (before.lines().collect(), after.lines().collect());
    // A tiny unified diff: print lines that are not in the other side, with their neighbours omitted.
    for l in &a {
        if !b.contains(l) {
            println!("-{l}");
        }
    }
    for l in &b {
        if !a.contains(l) {
            println!("+{l}");
        }
    }
    println!();
}

fn main() -> Result<(), DocError> {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/hall.scene.ron")).unwrap();
    let mut doc = RonDoc::parse(&src)?;
    assert_eq!(doc.text(), src);
    println!("round trip: byte identical ({} bytes)\n", src.len());

    let ped = [Seg::k("entities"), Seg::id("pedestal_a")];
    let path = |extra: &[Seg]| -> Vec<Seg> { ped.iter().cloned().chain(extra.iter().cloned()).collect() };

    let before = doc.text().to_string();
    doc.set(&path(&[Seg::k("overrides"), Seg::k("crystal:Pulse.period")]), "2.0")?;
    show("set an override (1 slider drag)", &before, doc.text());

    let before = doc.text().to_string();
    doc.set_entry(&[Seg::k("entities"), Seg::id("door_hall"), Seg::k("overrides")], "leaf:Door.speed", "3.5")?;
    show("add an override to an inline map", &before, doc.text());

    let before = doc.text().to_string();
    doc.set_entry(&path(&[Seg::k("overrides")]), "crystal:Pulse.phase", "0.25")?;
    show("add an override to a multi-line map", &before, doc.text());

    let before = doc.text().to_string();
    doc.remove(&path(&[Seg::k("overrides"), Seg::k("crystal:Material.instance.wetness")]))?;
    show("revert an override (unset)", &before, doc.text());

    let before = doc.text().to_string();
    doc.push_item(
        &[Seg::k("entities")],
        "( id: \"torch_1\", name: \"Torch\", of: \"scenes/prefabs/torch.scene.ron\", at: ( translation: (2.0, 0.0, 1.0) ) )",
    )?;
    show("add an entity", &before, doc.text());

    let before = doc.text().to_string();
    doc.remove(&[Seg::k("entities"), Seg::id("sun")])?;
    show("delete an entity", &before, doc.text());

    let before = doc.text().to_string();
    doc.set(&[Seg::k("settings"), Seg::k("gravity")], "(0.0, -3.7, 0.0)")?;
    show("change a tuple in settings", &before, doc.text());

    // The comments are all still there (only the deleted entity's own-line comment went with it).
    for needle in ["// assets/scenes/levels/hall.scene.ron", "// an instance of a variant", "/* the door keeps its own look */", "// an exposed parameter"] {
        println!("comment kept: {:<55} {}", needle, doc.text().contains(needle));
    }

    // What `ron_doc` gives on its own: a `.mat.ron` yes, a scene no.
    let mat = "// base rock\n(\n    type: \"game::Rock\",\n    params: (\n        moss_amount: 0.3, // moss\n    ),\n)\n";
    let mut m = prism_asset::MatDocEdit::parse(mat).unwrap();
    m.set(prism_asset::value::Section::Params, "moss_amount", "0.5").unwrap();
    println!("\nron_doc on a .mat.ron: ok ({} line changed)", diff_lines(mat, m.text()).0);
    match prism_asset::MatDocEdit::parse(&src) {
        Ok(_) => println!("ron_doc on the scene: parsed (unexpected)"),
        Err(e) => println!("ron_doc on a .scene.ron: rejected as expected: {e}"),
    }
    Ok(())
}
