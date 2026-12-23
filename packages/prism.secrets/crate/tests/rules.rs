//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with `UPDATE_GOBOI=1` to rewrite it.
//! The rest are the rules of the package: the three states, the four ways a clue comes, looking, what a find reveals, the book's own checks.
use prism_secrets::{Book, FOUND, MapStore, RUMOUR, UNKNOWN};
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_secrets::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test rules");
}

const BOOK: &str = r#"{"secrets": [
 {"id": "cellar", "name": "The cellar way", "kind": "tunnel", "at": [100.0, 50.0], "rumour": 40, "reach": 3, "sign": "a draught on the wall", "found": "A hatch.",
  "data": {"to": [260.0, 50.0], "pay": {"days": 2}},
  "clues": [
    {"how": "said", "who": "innkeeper", "words": ["colder than the cellar"], "text": "The barrels come up from somewhere colder than the cellar."},
    {"how": "seen", "at": [90.0, 48.0], "reach": 2.5, "text": "A thin cold draught comes through the wall."},
    {"how": "craft", "trade": "cartographer", "rank": 2, "text": "Your two stations do not agree with the street."}
  ],
  "reveals": ["stall"]},
 {"id": "stall", "name": "The night stall", "kind": "shop", "at": [250.0, 60.0],
  "clues": [{"how": "said", "who": "hunter", "words": ["pelt"], "text": "What is left of a pelt does not go to the tannery."}]},
 {"id": "stairs", "name": "The archive stair", "kind": "tunnel", "at": [-80.0, -20.0], "reveals": ["counter"],
  "clues": [{"how": "said", "who": "digger", "words": ["under the arch"], "when": "plate_read", "text": "My grandfather went up from under the arch."}]},
 {"id": "counter", "name": "The back counter", "kind": "shop", "at": [-75.0, -30.0], "needs": ["stairs"],
  "clues": [{"how": "seen", "at": [-76.0, -29.0], "text": "A counter's mark is cut into the wall."}], "reveals": ["mapper"]},
 {"id": "mapper", "name": "The Old Mapper", "kind": "master", "at": [20.0, 300.0], "needs": ["counter"],
  "clues": [{"how": "sheet", "words": ["secret.counter"], "text": "His sign is on the sheet."}]}
]}"#;

fn book() -> (Book, MapStore) {
    let mut b = Book::default();
    b.load(BOOK).unwrap();
    b.check().unwrap();
    (b, MapStore::default())
}

#[test]
fn everything_starts_unknown() {
    let (b, s) = book();
    assert_eq!(b.count_in(&s, UNKNOWN), 5);
    assert_eq!(b.list(&s), "cellar=0 stall=0 stairs=0 counter=0 mapper=0");
}

#[test]
fn a_said_clue_makes_a_rumour_by_its_words() {
    let (b, mut s) = book();
    assert!(b.hear(&mut s, "Good morning.").is_empty());
    let news = b.hear(&mut s, "Funny thing: the barrels come up from somewhere COLDER than the cellar.");
    assert_eq!(news, ["cellar"]);
    assert_eq!(b.state(&s, "cellar"), RUMOUR);
    assert!(b.hear(&mut s, "colder than the cellar").is_empty(), "no news the second time");
}

#[test]
fn a_secret_that_needs_another_hears_nothing_before() {
    let (b, mut s) = book();
    // the old mapper waits for the counter: a sheet that lists it means nothing yet
    assert!(b.sheet(&mut s, &["secret.counter"]).is_empty());
    assert_eq!(b.state(&s, "mapper"), UNKNOWN);
    // and the counter's own clue only counts once the stairs are found
    assert!(b.see(&mut s, -76.0, -29.0).is_none());
}

#[test]
fn looking_needs_a_rumour_and_the_spot() {
    let (mut b, mut s) = book();
    assert!(b.look(&mut s, 100.0, 50.0).is_none(), "no rumour: one does not know to look");
    b.hear(&mut s, "colder than the cellar");
    assert!(b.look(&mut s, 120.0, 50.0).is_none(), "twenty metres off");
    assert!(b.at_hand(&s, 101.5, 50.0).is_some());
    assert_eq!(b.look(&mut s, 101.5, 50.0).as_deref(), Some("cellar"));
    assert_eq!(b.state(&s, "cellar"), FOUND);
    assert_eq!(b.order(&s, "cellar"), 1);
}

#[test]
fn a_find_gives_the_clue_to_the_next() {
    let (mut b, mut s) = book();
    b.hear(&mut s, "colder than the cellar");
    b.look(&mut s, 100.0, 50.0);
    assert_eq!(b.revealed, ["stall"]);
    assert_eq!(b.state(&s, "stall"), RUMOUR);
    // a find that reveals what is already a rumour or found says nothing new
    let again = b.find(&mut s, "cellar");
    assert!(again.is_empty());
}

#[test]
fn a_small_thing_seen_is_a_clue_and_says_what_it_is_again() {
    let (b, mut s) = book();
    let seen = b.see(&mut s, 91.0, 47.0).unwrap();
    assert_eq!((seen.id.as_str(), seen.news), ("cellar", true));
    assert!(seen.text.contains("draught"));
    assert_eq!(b.state(&s, "cellar"), RUMOUR);
    let again = b.see(&mut s, 91.0, 47.0).unwrap();
    assert!(!again.news);
    assert!(b.see(&mut s, 0.0, 0.0).is_none());
}

#[test]
fn a_sign_can_be_asked_about_without_being_looked_at() {
    let (b, mut s) = book();
    assert_eq!(b.sign_at(&s, 91.0, 47.0).map(|v| (v.id, v.news)), Some(("cellar".to_string(), true)));
    assert_eq!(b.state(&s, "cellar"), UNKNOWN, "asking changes nothing");
    assert!(b.sign_at(&s, 0.0, 0.0).is_none());
    b.see(&mut s, 91.0, 47.0);
    assert_eq!(b.sign_at(&s, 91.0, 47.0).map(|v| v.news), Some(false));
}

#[test]
fn a_trade_that_knows_makes_a_rumour_from_its_rank() {
    let (b, mut s) = book();
    assert!(b.craft(&mut s, "cartographer", 1).is_empty());
    assert!(b.craft(&mut s, "scribe", 4).is_empty());
    assert_eq!(b.craft(&mut s, "cartographer", 2), ["cellar"]);
}

#[test]
fn the_chain_runs_from_the_stairs_to_the_mapper() {
    let (mut b, mut s) = book();
    assert_eq!(b.hear(&mut s, "he went up from under the arch"), ["stairs"]);
    b.look(&mut s, -80.0, -20.0);
    assert_eq!(b.revealed, ["counter"]);
    // now the counter is open: its small thing counts, looking at its spot finds it, and it reveals the mapper
    assert!(b.see(&mut s, -76.0, -29.0).is_some());
    b.look(&mut s, -75.0, -30.0);
    assert_eq!(b.state(&s, "counter"), FOUND);
    assert_eq!(b.state(&s, "mapper"), RUMOUR);
    assert_eq!(b.found_order(&s), vec!["stairs", "counter"]);
}

#[test]
fn a_rumour_mark_is_inside_the_circle_and_off_the_spot() {
    let (b, _) = book();
    for id in ["cellar", "stall", "stairs", "counter", "mapper"] {
        let sec = b.get(id).unwrap();
        let (x, z) = b.rumour_at(id);
        let d = (x - sec.at[0]).hypot(z - sec.at[1]);
        assert!(d > sec.reach * 3.0 && d < sec.rumour * 0.7, "{id}: {d}");
        assert_eq!(b.rumour_at(id), (x, z), "the same each time");
    }
}

#[test]
fn near_lists_what_lies_within_a_radius() {
    let (b, _) = book();
    let ids: Vec<&str> = b.near(98.0, 50.0, 4.0).iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["cellar"]);
    assert!(b.near(98.0, 50.0, 1.0).is_empty());
    assert_eq!(b.near(100.0, 50.0, 400.0).len(), 5);
}

#[test]
fn the_game_data_is_kept_for_the_game() {
    let (b, _) = book();
    let cellar = b.get("cellar").unwrap();
    assert_eq!(prism_secrets::field_of(cellar, "to.0"), "260.0");
    assert_eq!(prism_secrets::field_of(cellar, "to.1"), "50.0");
    assert_eq!(prism_secrets::field_of(cellar, "pay.days"), "2");
    assert_eq!(cellar.data["to"][0].as_f64(), Some(260.0));
}

#[test]
fn the_state_lives_in_the_store_and_can_be_forgotten() {
    let (mut b, mut s) = book();
    b.hear(&mut s, "colder than the cellar");
    b.look(&mut s, 100.0, 50.0);
    assert_eq!(s.0.get("secret.cellar").map(String::as_str), Some("2"));
    assert_eq!(s.0.get("secret.count").map(String::as_str), Some("1"));
    b.forget(&mut s);
    assert_eq!(b.list(&s), "cellar=0 stall=0 stairs=0 counter=0 mapper=0");
}

#[test]
fn the_clues_are_told_in_words_for_the_panel() {
    let (b, _) = book();
    let lines = b.clue_lines("cellar");
    assert_eq!(lines.len(), 3);
    assert!(lines[0].contains("innkeeper") && lines[0].contains("colder than the cellar"));
    assert!(b.clue_lines("stall").iter().any(|l| l.contains("finding The cellar way points here")));
    assert!(b.clue_lines("stairs")[0].contains("[plate_read]"));
}

fn bad(json: &str) -> String {
    let mut b = Book::default();
    b.load(json).unwrap();
    b.check().unwrap_err()
}

#[test]
fn a_book_with_a_mistake_says_what() {
    assert!(bad(r#"{"secrets": [{"id": "a", "name": "A", "at": [0,0], "clues": [{"how": "said", "words": ["x"]}]}, {"id": "a", "name": "B", "at": [0,0]}]}"#).contains("repeated"));
    assert!(bad(r#"{"secrets": [{"id": "a", "name": "A", "at": [0,0], "reveals": ["zz"], "clues": [{"how": "said", "words": ["x"]}]}]}"#).contains("not in the book"));
    assert!(bad(r#"{"secrets": [{"id": "a", "name": "A", "at": [0,0], "clues": [{"how": "dreamt", "words": ["x"]}]}]}"#).contains("dreamt"));
    assert!(bad(r#"{"secrets": [{"id": "a", "name": "A", "at": [0,0], "clues": [{"how": "said"}]}]}"#).contains("no words"));
    assert!(bad(r#"{"secrets": [{"id": "a", "name": "A", "at": [0,0], "clues": [{"how": "seen"}]}]}"#).contains("no place"));
    assert!(bad(r#"{"secrets": [{"id": "a", "name": "A", "at": [0,0], "rumour": 2, "reach": 3, "clues": [{"how": "said", "words": ["x"]}]}]}"#).contains("smaller than the reach"));
    // nothing says it and no find reveals it
    assert!(bad(r#"{"secrets": [{"id": "a", "name": "A", "at": [0,0]}]}"#).contains("can never be known"));
    // two that wait for each other can never be known either
    assert!(bad(r#"{"secrets": [{"id": "a", "name": "A", "at": [0,0], "needs": ["b"], "clues": [{"how": "said", "words": ["x"]}]}, {"id": "b", "name": "B", "at": [5,5], "needs": ["a"], "clues": [{"how": "said", "words": ["y"]}]}]}"#).contains("can never be known"));
}
