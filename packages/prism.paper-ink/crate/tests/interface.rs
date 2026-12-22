//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use prism_paper_ink::*;
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_paper_ink::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface");
}

#[test]
fn the_own_page_is_always_whole() {
    assert_eq!(legible_share(0.0, 0, 0.0), 1.0);
    assert_eq!(legible_share(0.2, 0, 0.0), 1.0);
}

#[test]
fn a_page_that_leaves_a_poor_hand_loses_more_than_one_from_a_fine_hand() {
    let poor = legible_share(0.2, 1, 0.0);
    let fine = legible_share(0.9, 1, 0.0);
    assert!(poor < fine, "{poor} {fine}");
    assert!(poor > 0.5 && fine > 0.9);
}

#[test]
fn every_copy_and_every_season_takes_more() {
    let a = legible_share(0.6, 1, 0.0);
    let b = legible_share(0.6, 2, 0.0);
    let c = legible_share(0.6, 2, 60.0);
    assert!(a > b && b > c, "{a} {b} {c}");
}

#[test]
fn the_same_seed_loses_the_same_parts_and_a_better_share_loses_fewer() {
    assert_eq!(lost(20, 0.6, 7), lost(20, 0.6, 7));
    assert!(lost(200, 0.9, 7).len() < lost(200, 0.5, 7).len());
    assert!(lost(20, 1.0, 7).is_empty());
}

#[test]
fn blotted_words_keep_their_length() {
    let text = "the river bends north of the old mill";
    let blotted = blot_text(text, 0.4, 3);
    assert_eq!(blotted.len(), text.len());
    assert!(blotted.contains('~'));
    assert_eq!(blot_text(text, 1.0, 3), text);
}

#[test]
fn practice_is_slow_near_the_top_and_writing_gives_art_but_art_does_not_give_writing() {
    assert!(train(0.2, 1.0) - 0.2 > train(0.9, 1.0) - 0.9);
    let hand = train(0.2, 1.0);
    let art = spill(0.2, 0.2, hand);
    assert!(art > 0.2 && art < 0.2 + (hand - 0.2));
    assert_eq!(spill(0.2, 0.5, 0.5), 0.2, "no gain, no spill");
    assert_eq!(spill(0.2, 0.5, 0.3), 0.2, "art never takes from the hand and the hand never loses to it");
}

#[test]
fn a_fine_page_is_worth_more() {
    assert!(value_factor(0.9, 0.8) > 1.8);
    assert!(value_factor(0.2, 0.2) > 0.8 && value_factor(0.2, 0.2) < 1.0);
    assert_eq!(grade(0.1), "scrawled");
    assert_eq!(grade(0.95), "masterly");
    assert!((effect(0.5, 0.2) - 0.305).abs() < 1e-4);
}
