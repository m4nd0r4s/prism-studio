//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with `UPDATE_GOBOI=1` to rewrite it.
//! The rest are the rules of the package: states that never go down, registering whole entries up to a ceiling per day, a bought page that pays nothing, the book's own checks.
use prism_codex::{Book, HAD, HEARD, MapStore, REGISTERED, SEEN};
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_codex::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test rules");
}

const BOOK: &str = r##"{"daily_cap": 2.0, "kinds": [
 {"id": "find", "name": "Finds", "pay": 1.0},
 {"id": "recipe", "name": "Recipes", "pay": 0.5},
 {"id": "map", "name": "Maps", "pay": 0.0},
 {"id": "place", "name": "Places", "pay": 0.5},
 {"id": "beast", "name": "Bestiary", "registers": false}
], "pages": [
 {"id": "boar", "kind": "beast", "name": "Moss boar", "price": 1.0, "facts": ["Lives in the clearings.", "Fire dries its moss."], "data": "#7fb550"},
 {"id": "old_graft", "kind": "recipe", "name": "Old grafting", "price": 2.0, "facts": ["A sheet the Archive copied."]}
]}"##;

fn book() -> (Book, MapStore) {
    let mut b = Book::default();
    b.load(BOOK).unwrap();
    b.check().unwrap();
    (b, MapStore::default())
}

#[test]
fn a_state_goes_up_and_never_down() {
    let (b, mut s) = book();
    assert!(b.note(&mut s, "recipe", "graft", "Grafting", "taught by Mara", HEARD));
    assert_eq!(b.state(&s, "recipe", "graft"), Some(HEARD));
    assert!(b.note(&mut s, "recipe", "graft", "Grafting", "", HAD), "had is news after heard of");
    assert!(!b.note(&mut s, "recipe", "graft", "Grafting", "", SEEN), "seen after had is not news");
    assert_eq!(b.state(&s, "recipe", "graft"), Some(HAD));
    let e = b.get(&s, "recipe", "graft").unwrap();
    assert_eq!(e.origin, "taught by Mara", "the first origin stays");
    assert!(e.held, "had means in hand");
    assert_eq!(b.ids(&s, "recipe"), vec!["graft".to_string()], "one entry, not two");
}

#[test]
fn what_the_book_does_not_know_is_refused() {
    let (b, mut s) = book();
    assert!(!b.note(&mut s, "ghost", "x", "X", "", HAD), "no such kind");
    assert!(!b.note(&mut s, "find", "a,b", "X", "", HAD), "a comma would break the index");
    assert_eq!(b.state(&s, "find", "a,b"), None);
}

#[test]
fn registering_pays_whole_entries_up_to_the_ceiling() {
    let (b, mut s) = book();
    b.note(&mut s, "find", "cellar", "The cellar way", "", HAD);
    b.note(&mut s, "find", "stall", "The night stall", "", HAD);
    b.note(&mut s, "recipe", "graft", "Grafting", "", HAD);
    b.note(&mut s, "place", "mill", "The mill", "", HAD);
    assert_eq!(b.pending(&s).len(), 4);
    assert!((b.pending_pay(&s) - 3.0).abs() < 1e-5);
    // finds first (the order of the book), then recipes: 1 + 1 = 2, the recipe and the place wait
    let r = b.register(&mut s, 1);
    assert!((r.paid - 2.0).abs() < 1e-5, "paid {}", r.paid);
    assert_eq!(r.done.len(), 2);
    assert_eq!(r.left, 2);
    assert_eq!(b.state(&s, "find", "stall"), Some(REGISTERED));
    assert_eq!(b.state(&s, "recipe", "graft"), Some(HAD));
    assert!(b.left_today(&s, 1) < 1e-5);
    let again = b.register(&mut s, 1);
    assert_eq!(again.paid, 0.0, "the ceiling is spent today");
    assert_eq!(again.left, 2);
    // tomorrow the rest is paid
    assert!((b.left_today(&s, 2) - 2.0).abs() < 1e-5);
    let next = b.register(&mut s, 2);
    assert!((next.paid - 1.0).abs() < 1e-5);
    assert_eq!(b.pending(&s).len(), 0);
    // each thing pays once
    let last = b.register(&mut s, 3);
    assert_eq!(last.paid, 0.0);
}

#[test]
fn an_entry_that_does_not_fit_waits_and_a_smaller_one_after_it_goes_through() {
    let (b, mut s) = book();
    b.note(&mut s, "recipe", "a", "A", "", HAD);
    b.note(&mut s, "recipe", "b", "B", "", HAD);
    b.note(&mut s, "recipe", "c", "C", "", HAD);
    let first = b.register(&mut s, 1);
    assert!((first.paid - 1.5).abs() < 1e-5, "three recipes of 0.5 fit in 2: the first {}", first.paid);
    b.note(&mut s, "find", "x", "X", "", HAD);
    let second = b.register(&mut s, 1);
    assert_eq!(second.paid, 0.0, "a find is 1 day and 0.5 is left: it is not paid in part");
    assert_eq!(second.left, 1);
    assert_eq!(b.state(&s, "find", "x"), Some(HAD), "it stays for tomorrow");
    let third = b.register(&mut s, 2);
    assert!((third.paid - 1.0).abs() < 1e-5);
}

#[test]
fn a_bought_page_registers_and_pays_nothing() {
    let (b, mut s) = book();
    b.note(&mut s, "recipe", "old", "An old recipe", "bought at the Archive", HAD);
    b.set_bought(&mut s, "recipe", "old", true);
    assert_eq!(b.pay_of(&s, "recipe", "old"), 0.0);
    let r = b.register(&mut s, 1);
    assert_eq!(r.paid, 0.0);
    assert_eq!(r.done.len(), 1, "it is kept all the same");
    assert_eq!(b.state(&s, "recipe", "old"), Some(REGISTERED));
}

#[test]
fn heard_of_and_seen_are_not_registered_and_pages_that_are_only_kept_never_are() {
    let (b, mut s) = book();
    b.note(&mut s, "recipe", "far", "Far", "", HEARD);
    b.note(&mut s, "find", "near", "Near", "", SEEN);
    b.note(&mut s, "beast", "boar", "Moss boar", "bought", HAD);
    assert_eq!(b.pending(&s).len(), 0);
    assert_eq!(b.register(&mut s, 1).paid, 0.0);
    assert_eq!(b.state(&s, "beast", "boar"), Some(HAD));
}

#[test]
fn a_lost_thing_stays_on_its_page() {
    let (b, mut s) = book();
    b.note(&mut s, "recipe", "graft", "Grafting", "found in the far ruin", HAD);
    b.hold(&mut s, "recipe", "graft", false);
    b.fact_add(&mut s, "recipe", "graft", "needs a knife");
    b.fact_add(&mut s, "recipe", "graft", "needs a knife");
    let e = b.get(&s, "recipe", "graft").unwrap();
    assert!(!e.held);
    assert_eq!(e.facts, vec!["needs a knife".to_string()], "a fact is written once");
    b.set_facts(&mut s, "recipe", "graft", "one\ntwo");
    assert_eq!(b.get(&s, "recipe", "graft").unwrap().facts.len(), 2);
    assert_eq!(b.pending(&s).len(), 1, "a lost one still waits to be written down");
}

#[test]
fn unregistered_counts_what_the_keeper_does_not_have() {
    let (b, mut s) = book();
    b.note(&mut s, "place", "mill", "Mill", "", HAD);
    b.register(&mut s, 1);
    assert_eq!(b.unregistered(&s, "place", "mill,forge,temple"), vec!["forge".to_string(), "temple".to_string()]);
}

#[test]
fn forget_clears_everything_and_the_ceiling() {
    let (b, mut s) = book();
    b.note(&mut s, "find", "a", "A", "", HAD);
    b.register(&mut s, 1);
    b.forget(&mut s);
    assert_eq!(b.count(&s, "find"), 0);
    assert!((b.left_today(&s, 1) - 2.0).abs() < 1e-5);
}

#[test]
fn the_book_is_checked() {
    let load = |json: &str| {
        let mut b = Book::default();
        b.load(json).unwrap();
        b.check()
    };
    assert!(load(r#"{"daily_cap": 2, "kinds": [{"id": "a", "name": "A", "pay": 3}]}"#).unwrap_err().contains("could never be paid"));
    assert!(load(r#"{"daily_cap": 2, "kinds": [{"id": "a", "name": "A"}, {"id": "a", "name": "B"}]}"#).unwrap_err().contains("repeated"));
    assert!(load(r#"{"daily_cap": 2, "kinds": [{"id": "a", "name": "A", "pay": 1, "registers": false}]}"#).unwrap_err().contains("never registered"));
    assert!(load(r#"{"daily_cap": 2, "kinds": [{"id": "a.b", "name": "A"}]}"#).is_err());
    assert!(load(r#"{"daily_cap": 2, "kinds": []}"#).is_err());
}

#[test]
fn a_page_is_for_sale_until_it_is_bought_and_then_pays_nothing() {
    let (b, mut s) = book();
    let ids: Vec<&str> = b.for_sale(&s).iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["boar", "old_graft"]);
    assert!(b.take_page(&mut s, "boar"));
    assert!(!b.take_page(&mut s, "boar"), "a page is bought once");
    assert!(!b.take_page(&mut s, "ghost"));
    let e = b.get(&s, "beast", "boar").unwrap();
    assert!(e.bought && e.state == HAD && e.origin == "bought at the Archive" && e.data == "#7fb550");
    assert_eq!(e.facts.len(), 2);
    assert_eq!(b.for_sale(&s).len(), 1, "it is not offered again");
    // a recipe page is bought, registers, and pays nothing
    assert!(b.take_page(&mut s, "old_graft"));
    let r = b.register(&mut s, 1);
    assert_eq!(r.paid, 0.0);
    assert_eq!(b.state(&s, "recipe", "old_graft"), Some(REGISTERED));
    assert_eq!(b.state(&s, "beast", "boar"), Some(HAD), "a page that is only kept stays had");
}

#[test]
fn a_thing_known_another_way_is_not_sold_as_a_page() {
    let (b, mut s) = book();
    b.note(&mut s, "recipe", "old_graft", "Old grafting", "found", HAD);
    assert_eq!(b.for_sale(&s).len(), 1, "the recipe is had already");
    assert!(!b.take_page(&mut s, "old_graft"));
    let mut bad = Book::default();
    bad.load(r#"{"daily_cap": 2, "kinds": [{"id": "a", "name": "A"}], "pages": [{"id": "p", "kind": "ghost", "name": "P", "facts": ["x"]}]}"#).unwrap();
    assert!(bad.check().unwrap_err().contains("not in the book"));
}
