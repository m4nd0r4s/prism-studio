//! `scripts/host.goboi` is what the language server reads: it must match the crate (`UPDATE_GOBOI=1` rewrites it); and the example book of the package must be a good one.
use prism_buildings::Book;
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_buildings::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface");
}

const BOOK: &str = r####"{
  "colours": { "ink": "2a2622", "rust": "c8583a" },
  "shells": {
    "stone": { "climate": "cold", "tokens": { "stone": "8a8f94", "wood": "6b4a2b" }, "pieces": [
      { "shape": "box", "at": [0, 0.2, "d/2 + 0.4"], "size": ["w*0.5", 0.4, 0.8], "colour": "$stone" } ] }
  },
  "regions": { "geada": "stone" },
  "default_shell": "stone",
  "symbols": { "anvil": { "grid": ["###", ".#."], "key": { "#": "ink" } } },
  "kits": {
    "smithy": { "accent": "rust",
      "pieces": [ { "shape": "box", "at": ["w*0.25", "roof(w*0.25, 0) + 1", 0], "size": [1.6, 3, 1.6], "colour": "$stone" } ],
      "sign": { "symbol": "anvil", "at": ["w/2 + 1", 4, "d/2"], "size": 2 },
      "smoke": [ { "at": ["w*0.25", "top + 2", 0], "colour": "ink", "rate": 2, "rise": 2, "size": 1, "life": 3, "when": "working" } ],
      "lamps": [ { "at": [0, 2, "d/2 + 1"], "colour": "rust", "power": 4000, "range": 8, "when": "night" } ] },
    "forge": { "extends": "smithy", "pieces": [ { "shape": "dome", "at": [0, 5, 0], "size": [2, 1, 2], "colour": "$accent", "mirror": true } ] }
  }
}"####;

#[test]
fn a_book_is_read_and_checked() {
    let book = Book::from_json(BOOK).unwrap();
    assert_eq!(book.shell_of("geada"), "stone");
    assert_eq!(book.shell_of("anywhere"), "stone");
    let forge = book.kit("forge").unwrap();
    assert_eq!(forge.pieces.len(), 2, "it extends the smithy: its pieces come first");
    assert!(forge.sign.is_some() && forge.smoke.len() == 1);
}

#[test]
fn a_bad_book_says_what_is_wrong() {
    let bad = BOOK.replace("\"anvil\", \"at\"", "\"hammer\", \"at\"").replace("\"colour\": \"$stone\" } ] }\n  },", "\"colour\": \"$nothing\" } ] }\n  },");
    let error = Book::from_json(&bad).unwrap_err();
    assert!(error.contains("hammer"), "{error}");
    assert!(error.contains("$nothing") || error.contains("not a colour"), "{error}");
}

#[test]
fn solids_make_triangles_and_the_roof_is_found() {
    use bevy::prelude::*;
    use prism_buildings::bake::{Mesher, RoofMap, place, vertex_colour};
    use prism_buildings::{Look, Shape};
    let mut m = Mesher::default();
    for shape in [Shape::Box, Shape::Cylinder, Shape::Cone, Shape::Pyramid, Shape::Dome, Shape::Ball, Shape::Prism, Shape::Disc] {
        let before = m.triangles();
        m.solid(shape, 0, &place(Vec3::new(0.0, 2.0, 0.0), Vec3::new(2.0, 2.0, 2.0), [0.0; 3], false), vertex_colour([200, 100, 50], Look::Plain));
        assert!(m.triangles() > before, "{shape:?} made nothing");
    }
    let mesh = m.clone().into_mesh();
    let roof = RoofMap::of(&mesh);
    assert!(roof.height(0.0, 0.0).unwrap() >= 2.9, "the highest of the stack at the middle: {:?}", roof.height(0.0, 0.0));
    assert!(roof.height(40.0, 40.0).is_none());
    let glow = vertex_colour([255, 128, 0], Look::Glow);
    assert_eq!(glow[3], 0.5);
}
