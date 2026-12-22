//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use prism_map_reader::*;
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_map_reader::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface");
}

#[test]
fn a_sheet_lists_places_with_how_far_out_each_is() {
    let e = parse("temple,mill@12, well@31 ,");
    assert_eq!(e.len(), 3);
    assert_eq!(e[0], Entry { id: "temple".into(), error: 0.0 });
    assert_eq!(e[1].error, 12.0);
    assert_eq!(write(&e), "temple,mill@12,well@31");
}

#[test]
fn a_reader_makes_out_only_what_is_fixed_well_enough() {
    let sheet = "temple,mill@12,well@31";
    assert_eq!(readable(sheet, 15.0).len(), 2);
    assert_eq!(readable(sheet, 40.0).len(), 3);
    assert_eq!(readable(sheet, 0.0).len(), 1);
}

#[test]
fn only_the_places_not_known_are_news() {
    let n = news("temple,mill@12,well@31", 40.0, "temple,market");
    assert_eq!(n.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["mill", "well"]);
}

#[test]
fn merging_keeps_the_better_fix() {
    assert_eq!(merge("mill@12,well@31", "well@8,temple"), "mill@12,well@8,temple");
    assert_eq!(merge("", "a@5"), "a@5");
}

#[test]
fn a_sheet_is_told_in_a_line() {
    assert_eq!(summary("temple,mill"), "2 places, drawn from memory");
    assert_eq!(summary("mill@12,well@31"), "2 places, measured, none out by more than 31 m");
    assert_eq!(summary(""), "an empty sheet");
}
