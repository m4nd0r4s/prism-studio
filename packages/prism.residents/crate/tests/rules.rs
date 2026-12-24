//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with `UPDATE_GOBOI=1` to rewrite it.
//! The rest are the rules of the package: the plan of a day by hour, the states (normal, hurt, away, passing), who is near and together, the book's own checks.
use prism_residents::{Book, MapStore, Mode};
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_residents::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test rules");
}

const BOOK: &str = r#"{
 "places": [
  {"id": "forge", "name": "the forge", "at": [10.0, 10.0], "heading": 1.5},
  {"id": "tavern", "name": "the tavern", "at": [30.0, 10.0]},
  {"id": "smith_door", "name": "the smith's door", "at": [11.0, 12.0], "indoors": true},
  {"id": "bar_door", "name": "the tavern door", "at": [31.0, 12.0], "indoors": true},
  {"id": "gate", "name": "the gate", "at": [100.0, 0.0]},
  {"id": "cart", "name": "the cart", "at": [32.0, 14.0]}
 ],
 "residents": [
  {"id": "smith", "name": "Pedoa", "job": "smith", "age": 53, "post": "forge", "lines": ["Iron remembers.", "The bench is yours."],
   "day": [
    {"from": 0, "at": "smith_door", "doing": "asleep"},
    {"from": 7, "at": "forge", "doing": "beating iron"},
    {"from": 13, "at": "tavern", "doing": "eating", "seated": true},
    {"from": 14, "at": "forge", "doing": "beating iron"},
    {"from": 19, "at": "smith_door", "doing": "asleep"}
  ]},
  {"id": "bram", "name": "Bram", "job": "cook", "post": "tavern",
   "day": [
    {"from": 0, "at": "bar_door", "doing": "asleep"},
    {"from": 10, "at": "tavern", "doing": "wiping the bar"}
  ]},
  {"id": "guard", "name": "Odalis", "post": "forge",
   "day": [{"from": 0, "at": "gate", "doing": "keeping the gate"}, {"from": 6, "at": "forge", "doing": "standing guard"}, {"from": 20, "at": "gate", "doing": "keeping the gate"}]},
  {"id": "peddler", "name": "Orlo", "job": "peddler", "post": "cart", "enters": "gate", "days": {"every": 6, "is": 3},
   "day": [
    {"from": 0, "at": "gone"},
    {"from": 9, "at": "cart", "doing": "selling"},
    {"from": 17, "at": "gate", "doing": "leaving", "leaves": true},
    {"from": 17.5, "at": "gone"}
  ]}
 ]}"#;

fn book() -> (Book, MapStore) {
    let mut b = Book::default();
    b.load(BOOK).unwrap();
    b.check().unwrap();
    (b, MapStore::default())
}

fn place(b: &Book, s: &MapStore, id: &str, day: i64, hour: f32) -> String {
    b.here(s, id, day, hour).map_or_else(|| "-".to_string(), |st| st.place)
}

#[test]
fn a_day_is_the_plan_by_hour() {
    let (b, s) = book();
    assert_eq!(place(&b, &s, "smith", 1, 9.0), "forge");
    assert_eq!(place(&b, &s, "smith", 1, 13.5), "tavern");
    assert_eq!(place(&b, &s, "smith", 1, 20.0), "smith_door");
    assert_eq!(place(&b, &s, "smith", 1, 2.0), "smith_door");
    let st = b.here(&s, "smith", 1, 2.0).unwrap();
    assert!(st.indoors && st.doing == "asleep", "in bed: {st:?}");
    // the hour goes round
    assert_eq!(place(&b, &s, "smith", 1, 31.0), "forge");
    assert_eq!(b.here(&s, "smith", 1, 9.0).unwrap().at, [10.0, 10.0]);
}

#[test]
fn the_leg_changes_only_when_the_plan_does() {
    let (b, s) = book();
    let leg = |h: f32| b.here(&s, "smith", 1, h).unwrap().leg;
    assert_eq!(leg(8.0), leg(12.9));
    assert_ne!(leg(12.9), leg(13.0));
    assert_eq!(leg(2.0), leg(6.9));
}

#[test]
fn a_hurt_resident_rests_all_day_in_the_bed() {
    let (b, mut s) = book();
    b.set_state(&mut s, "smith", "hurt");
    for hour in [3.0, 9.0, 15.0, 22.0] {
        let st = b.here(&s, "smith", 1, hour).unwrap();
        assert_eq!((st.place.as_str(), st.mode), ("smith_door", Mode::Hurt), "hour {hour}");
    }
    b.set_state(&mut s, "smith", "normal");
    assert_eq!(place(&b, &s, "smith", 1, 9.0), "forge");
}

#[test]
fn an_away_resident_is_out_of_the_world_until_they_are_back() {
    let (b, mut s) = book();
    b.set_state(&mut s, "bram", "away");
    assert!(b.here(&s, "bram", 1, 12.0).is_none());
    assert_eq!(b.state(&s, "bram"), Mode::Away);
    assert!(b.together(&s, "bram", 1, 12.0).is_empty());
    b.set_state(&mut s, "bram", "");
    assert_eq!(place(&b, &s, "bram", 1, 12.0), "tavern");
}

#[test]
fn a_passing_resident_is_in_the_world_on_their_days_only() {
    let (b, mut s) = book();
    assert!(b.here(&s, "peddler", 2, 10.0).is_none(), "day 2 is not one of his");
    let st = b.here(&s, "peddler", 3, 10.0).unwrap();
    assert_eq!((st.place.as_str(), st.mode), ("cart", Mode::Passing));
    assert!(b.here(&s, "peddler", 9, 10.0).is_some(), "every sixth day");
    assert!(b.here(&s, "peddler", 3, 8.0).is_none(), "not yet in at 8");
    let leaving = b.here(&s, "peddler", 3, 17.2).unwrap();
    assert!(leaving.leaves && leaving.place == "gate", "walking out by the gate: {leaving:?}");
    assert!(b.here(&s, "peddler", 3, 18.0).is_none(), "gone at 17.5");
    // called for a day that is not his
    b.call(&mut s, "peddler", 4);
    assert!(b.here(&s, "peddler", 4, 10.0).is_some());
    assert!(b.here(&s, "peddler", 5, 10.0).is_none(), "only that day");
    b.dismiss(&mut s, "peddler");
    assert!(b.here(&s, "peddler", 4, 10.0).is_none());
    assert_eq!(b.entrance("peddler").unwrap().id, "gate");
}

#[test]
fn who_is_together_is_who_is_in_one_place_at_one_hour_outdoors() {
    let (b, s) = book();
    // 13.5: Pedoa eats at the tavern, Bram wipes the bar there
    let m = b.meetings(&s, 1, 13.5);
    assert_eq!(m.len(), 1);
    assert_eq!((m[0].place.as_str(), m[0].ids.clone()), ("tavern", vec!["smith".to_string(), "bram".to_string()]));
    assert_eq!(b.together(&s, "smith", 1, 13.5), vec!["bram".to_string()]);
    // 9: the smith and the guard are both at the forge in this book
    assert_eq!(b.meetings(&s, 1, 9.0)[0].place, "forge");
    // 2: two in bed in different houses, and a house is private
    assert!(b.meetings(&s, 1, 2.0).is_empty());
    // somebody on the way out is not a meeting
    assert!(b.meetings(&s, 3, 17.2).iter().all(|m| !m.ids.contains(&"peddler".to_string())));
}

#[test]
fn who_is_near_is_by_the_plan() {
    let (b, s) = book();
    assert_eq!(b.near(&s, "smith", 1, 13.5, 5.0), vec!["bram".to_string()]);
    assert_eq!(b.near(&s, "smith", 1, 9.0, 5.0), vec!["guard".to_string()], "the guard stands at the same spot");
    assert!(b.near(&s, "smith", 1, 15.0, 5.0).iter().all(|o| o != "bram"), "Bram is 20 m away");
}

#[test]
fn a_resident_is_found_by_id_or_by_name_whatever_the_case() {
    let (b, _) = book();
    assert_eq!(b.find("smith"), "smith");
    assert_eq!(b.find("PEDOA"), "smith");
    assert_eq!(b.find(" odalis "), "guard");
    assert_eq!(b.find("orlo"), "peddler");
    assert_eq!(b.find("nobody"), "");
}

#[test]
fn they_say_what_the_book_says() {
    let (b, _) = book();
    assert_eq!(b.line("smith", 0), "Iron remembers.");
    assert_eq!(b.line("smith", 5), "");
    assert_eq!(b.line("nobody", 0), "");
    assert_eq!(b.day_lines("smith")[1], " 7.0h the forge, beating iron");
}

#[test]
fn a_book_that_does_not_hang_together_says_what_is_wrong() {
    let bad = |from: &str, to: &str| {
        let mut b = Book::default();
        b.load(&BOOK.replace(from, to)).unwrap();
        b.check().unwrap_err()
    };
    assert!(bad(r#""post": "forge", "lines""#, r#""post": "nowhere", "lines""#).contains("not a place"));
    assert!(bad(r#""post": "forge", "lines""#, r#""post": "smith_door", "lines""#).contains("post in a house"));
    assert!(bad(r#"{"from": 7, "at": "forge""#, r#"{"from": 7, "at": "mine""#).contains("not a place"));
    assert!(bad(r#"{"from": 13, "at": "tavern""#, r#"{"from": 6, "at": "tavern""#).contains("does not go forward"));
    assert!(bad(r#"{"from": 0, "at": "smith_door""#, r#"{"from": 1, "at": "smith_door""#).contains("start at hour 0"));
    assert!(bad(r#""enters": "gate", "#, "").contains("nowhere to come in"));
    assert!(bad(r#""every": 6, "is": 3"#, r#""every": 6, "is": 6"#).contains("never come"));
    assert!(bad(r#"{"id": "bram""#, r#"{"id": "smith""#).contains("repeated"));
    assert!(bad(r#""from": 17, "at": "gate""#, r#""from": 17, "at": "bar_door""#).contains("outdoors"));
}
