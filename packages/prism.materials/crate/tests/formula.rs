//! The durability formula, the hand, the wear rules and the data of the game's materials.
use prism_materials::{Factors, Props, Table, hand_factor, material_factor, tool_factor, wear, work_factor};

fn iron() -> Props {
    Props { density: 7.8, hardness: 8.0, toughness: 8.5, elasticity: 5.0, window: 7.0, corrosion: 5.0, affinity: 4.0, purity: 6.0 }
}
fn ash() -> Props {
    Props { density: 0.7, hardness: 3.0, toughness: 5.0, elasticity: 8.0, window: 6.0, corrosion: 3.0, affinity: 4.0, purity: 5.0 }
}

#[test]
fn the_reference_piece_is_its_base() {
    let m = material_factor(&iron(), Some(&ash()), &iron(), &ash());
    assert!((m - 1.0).abs() < 1e-5);
    let f = Factors { material: m, ..Factors::new(100.0) };
    assert!((f.integrity() - 100.0).abs() < 1e-3);
}

#[test]
fn the_work_weighs_most() {
    // a careful apprentice against a hurried master: work 1.3 against 0.5 is a factor of 2.6, the hand only 1.15 against 0.9
    let careful = Factors { work: work_factor(1.0), hand: hand_factor(1.0, 1), ..Factors::new(100.0) };
    let hurried = Factors { work: work_factor(0.0), hand: hand_factor(2.0, 4), ..Factors::new(100.0) };
    assert!(careful.integrity() > hurried.integrity() * 1.8);
}

#[test]
fn the_hand_is_at_most_fifteen_per_cent() {
    assert!((hand_factor(5.0, 9) - 1.15).abs() < 1e-5);
    assert!((hand_factor(0.0, 0) - 0.9).abs() < 1e-5);
    assert!(hand_factor(1.0, 0) > 0.9 && hand_factor(1.0, 0) < 1.0);
}

#[test]
fn the_tool_stays_in_its_range() {
    assert!((0.85..=1.1).contains(&tool_factor(0.0, 0.0)));
    assert!((0.85..=1.1).contains(&tool_factor(1.0, 1.0)));
    assert!(tool_factor(1.0, 0.5) > tool_factor(0.2, 0.5));
}

#[test]
fn a_factor_is_kept_inside_its_range() {
    let mut f = Factors::new(80.0);
    assert!(f.set("hand", 3.0));
    assert!((f.hand - 1.15).abs() < 1e-5);
    assert!(f.set("layers", 0.0));
    assert!((f.layers - 0.3).abs() < 1e-5);
    assert!(!f.set("colour", 1.0));
}

#[test]
fn hard_targets_wear_more() {
    let hide = wear::blow(8.0, 3.0, false, true);
    let bone = wear::blow(8.0, 6.0, false, true);
    let plate = wear::blow(8.0, 8.0, false, true);
    assert!(hide.integrity < bone.integrity && bone.integrity < plate.integrity);
    assert!(hide.edge < bone.edge && bone.edge < plate.edge);
    let heavy = wear::blow(8.0, 6.0, true, true);
    assert!(heavy.integrity > bone.integrity * 1.9);
    // a blunt head keeps its edge
    assert!(wear::blow(8.0, 6.0, false, false).edge < bone.edge / 2.0);
}

#[test]
fn rust_follows_the_corrosion_and_the_wet() {
    let iron_wet = wear::rust(5.0, 0.8, 1.0, 10.0);
    let bronze_wet = wear::rust(1.5, 0.8, 1.0, 10.0);
    assert!(iron_wet > bronze_wet * 3.0);
    assert_eq!(wear::rust(5.0, 0.0, 1.0, 10.0), 0.0);
    assert!(wear::rust(5.0, 0.8, 1.5, 10.0) > iron_wet);
    // copper does not eat through, iron does
    assert_eq!(wear::rot(1.0, 1.0, 1.0, 100.0), 0.0);
    assert!(wear::rot(5.0, 1.0, 1.0, 100.0) > 0.0);
}

#[test]
fn a_dull_blade_cuts_less() {
    assert!(wear::edge_power(0.0) < wear::edge_power(1.0));
    assert!((wear::edge_power(1.0) - 1.0).abs() < 1e-6);
    assert_eq!(wear::edge_word(0.9, true), "keen");
    assert_eq!(wear::edge_word(0.1, false), "pitted");
}

/// The materials of the game (Pavio keeps them in its own `assets/data/materials`); only runs where that folder is next to this one.
#[test]
fn the_games_materials_are_inside_the_scale() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../pavio/assets/data/materials");
    let Ok(table) = Table::read_dir(&dir) else { return };
    assert!(table.len() > 30, "the table is too small: {}", table.len());
    for m in table.iter() {
        assert!(m.props.is_valid(), "{} has a property outside 0 to 10", m.id);
        assert!(!m.name.is_empty() && !m.category.is_empty(), "{} needs a name and a category", m.id);
    }
    // the spec: copper and bronze do not rust, bog iron does and has a wide window, steel a narrow one
    assert!(table.props("copper").corrosion < 2.0 && table.props("bronze").corrosion < 2.0);
    assert!(table.props("bog_iron").corrosion > table.props("iron").corrosion);
    assert!(table.props("steel").window < table.props("iron").window);
    assert!(table.props("sun_glass").hardness >= 9.5 && table.props("sun_glass").toughness < 2.0);
}
