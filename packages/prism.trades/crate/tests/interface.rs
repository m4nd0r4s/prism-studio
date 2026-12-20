//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with `UPDATE_GOBOI=1` to rewrite it.
//! The rest are the rules of the package: the spark, the notice, the measured gestures and the unlocks.
use prism_trades::{MapStore, Store, TradeBook};
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_trades::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface");
}

const BOOK: &str = r#"{
 "trades": [
  {"id": "smith", "name": "Smith", "master": {"name": "Pedoa", "key": "smith", "place": "the smithy", "notice_event": "work", "notice_count": 3, "how": "forges alone", "exists": true,
    "watch": "I have been watching.", "offer": "Come, I will teach you.", "ask": "So you want the trade.", "teach": "Good, you are mine now."}},
  {"id": "miner", "name": "Miner", "master": {"name": "Old Tomo", "place": "the mine", "watch": "w", "offer": "o", "ask": "a", "teach": "t"}}
 ],
 "gestures": [
  {"trade": "smith", "id": "heat", "name": "Colour", "right": "Right colour.", "master_right": "That is the colour.",
   "mistakes": [{"id": "cold", "said": "Struck cold", "master": "Orange, not red."}, {"id": "burnt", "said": "Burnt", "master": "Too white."}]}
 ],
 "techniques": [
  {"id": "hammer", "trade": "smith", "name": "Hammer", "text": "t", "icon": "i", "kind": "active", "side": "fight", "post": "spark", "unlock": "spark"},
  {"id": "steady", "trade": "smith", "name": "Steady", "text": "t", "icon": "i", "kind": "passive", "side": "work", "post": "craft", "unlock": "rank:2", "hint": "Do more orders."},
  {"id": "arm", "trade": "smith", "name": "Arm", "text": "t", "icon": "i", "kind": "passive", "side": "fight", "post": "craft", "unlock": "event:fold", "hint": "Fold steel."},
  {"id": "ember", "trade": "smith", "name": "Ember", "text": "t", "icon": "i", "kind": "active", "side": "fight", "post": "turn", "unlock": "direction", "live": false}
 ]
}"#;

fn book() -> TradeBook {
    let mut b = TradeBook::default();
    b.load_json(BOOK).unwrap();
    b
}

#[test]
fn asking_the_master_takes_the_player_in_and_teaches_the_first_techniques() {
    let (mut b, mut s) = (book(), MapStore::default());
    assert!(!b.entered(&s, "smith"));
    assert_eq!(b.talk(&mut s, "smith"), "So you want the trade.");
    assert!(b.entered(&s, "smith"));
    assert_eq!(b.known(&s, "smith"), ["hammer"]);
    assert_eq!(b.take_learned(), ["hammer"]);
    assert_eq!(b.next_news(), "Pedoa teaches you Hammer.");
    // asking again says nothing new
    assert_eq!(b.talk(&mut s, "smith"), "");
}

#[test]
fn working_alone_makes_the_master_notice_after_enough_of_it_and_the_offer_is_answered_by_talking() {
    let (mut b, mut s) = (book(), MapStore::default());
    assert!(!b.event(&mut s, "smith", "work"));
    assert!(!b.event(&mut s, "smith", "work"));
    assert!(!b.watching(&s, "smith"));
    b.measure(&mut s, "smith", "heat", "cold", "");
    assert!(b.event(&mut s, "smith", "work"), "the third time the master notices");
    assert!(b.noticed(&s, "smith") && !b.entered(&s, "smith"));
    // the master said what was seen and made the offer
    assert_eq!(b.voice.who, "Pedoa");
    assert_eq!(b.voice.line, "I have been watching. Orange, not red. Come, I will teach you.");
    // the offer is answered by talking: the master takes the player in with the teaching words
    assert_eq!(b.talk(&mut s, "smith"), "Good, you are mine now.");
    assert_eq!(b.known(&s, "smith"), ["hammer"]);
    // noticing happens once
    assert!(!b.event(&mut s, "smith", "work"));
}

#[test]
fn a_mistake_is_commented_once_until_the_gesture_is_right() {
    let (mut b, mut s) = (book(), MapStore::default());
    // nobody watches yet: the words show, the master is silent
    b.measure(&mut s, "smith", "heat", "cold", "");
    assert_eq!(b.feedback.text, "Struck cold");
    assert!(!b.feedback.ok);
    assert_eq!(b.voice.line, "");
    b.enter(&mut s, "smith", true);
    b.measure(&mut s, "smith", "heat", "cold", "");
    assert_eq!(b.voice.line, "Orange, not red.");
    // the same mistake again: the words, no new comment
    b.tick(30.0);
    b.measure(&mut s, "smith", "heat", "cold", "Struck cold again");
    assert_eq!(b.feedback.text, "Struck cold again");
    assert_eq!(b.voice.line, "");
    // another mistake is another comment
    b.measure(&mut s, "smith", "heat", "burnt", "");
    assert_eq!(b.voice.line, "Too white.");
    b.tick(30.0);
    // right, after being commented: the master says so once, and stops commenting this gesture
    b.measure(&mut s, "smith", "heat", "", "");
    assert!(b.feedback.ok);
    assert_eq!(b.feedback.text, "Right colour.");
    assert_eq!(b.voice.line, "That is the colour.");
    b.tick(30.0);
    b.measure(&mut s, "smith", "heat", "cold", "");
    b.measure(&mut s, "smith", "heat", "", "");
    assert_eq!(b.voice.line, "");
}

#[test]
fn techniques_unlock_by_the_spark_the_rank_an_experience_or_a_grant() {
    let (mut b, mut s) = (book(), MapStore::default());
    b.set_rank(&mut s, "smith", 2);
    assert!(b.known(&s, "smith").is_empty(), "nothing before the master takes the player in");
    b.enter(&mut s, "smith", true);
    assert_eq!(b.known(&s, "smith"), ["hammer", "steady"], "the rank was waiting");
    assert_eq!(b.next_hint(&s, "smith"), "Fold steel.");
    b.event(&mut s, "smith", "fold");
    assert_eq!(b.known(&s, "smith"), ["hammer", "steady", "arm"]);
    assert!(b.is_known(&s, "arm") && !b.is_known(&s, "ember"));
    // a direction is not chosen by anything yet
    b.set_rank(&mut s, "smith", 4);
    assert!(!b.is_known(&s, "ember"));
    assert!(b.grant(&mut s, "ember"));
    assert!(!b.grant(&mut s, "ember"));
    // the rank only goes up
    b.set_rank(&mut s, "smith", 1);
    assert_eq!(b.rank(&s, "smith"), 4);
}

#[test]
fn the_state_is_in_the_profile_and_can_be_forgotten() {
    let (mut b, mut s) = (book(), MapStore::default());
    b.enter(&mut s, "smith", true);
    b.event(&mut s, "smith", "fold");
    assert!(s.int("trade.smith.spark") == 1 && s.text("trade.smith.known").contains("|arm|"));
    b.forget(&mut s, "smith");
    assert!(!b.entered(&s, "smith") && b.known(&s, "smith").is_empty() && b.count_of(&s, "smith", "fold") == 0);
}

#[test]
fn a_master_of_the_book_is_in_the_world_only_when_the_data_says_so() {
    let b = book();
    assert!(b.trade("smith").unwrap().master.exists);
    assert!(!b.trade("miner").unwrap().master.exists);
    assert!(b.trade("nothing").is_none());
}

#[test]
fn a_book_with_a_broken_row_is_refused() {
    let mut b = TradeBook::default();
    let bad = BOOK.replace("\"unlock\": \"rank:2\"", "\"unlock\": \"someday\"");
    assert!(b.load_json(&bad).is_err());
    let alone = BOOK.replace("\"trade\": \"smith\", \"name\": \"Hammer\"", "\"trade\": \"ghost\", \"name\": \"Hammer\"");
    assert!(b.load_json(&alone).is_err());
}

#[test]
fn a_line_stays_longer_when_it_is_longer_and_waits_behind_the_one_on_screen() {
    let mut b = book();
    b.say("Pedoa", "Short.");
    b.say("Pedoa", "Second line, said after the first has gone.");
    assert_eq!(b.voice.line, "Short.");
    b.tick(prism_trades::voice_seconds("Short.") + 0.1);
    assert_eq!(b.voice.line, "Second line, said after the first has gone.");
    assert!(prism_trades::voice_seconds(&"x".repeat(200)) <= 11.0);
}
