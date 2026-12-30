//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with `UPDATE_GOBOI=1` to rewrite it.
//! The rest are the rules of the package: what is seen and what is heard, the 30% error and its three kinds, the bad deed that never changes owner, the effect on a name, the chronicler, the signs.
use prism_trama::{Book, MapStore, NewFact, Presence, HERO};
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_trama::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test rules");
}

const BOOK: &str = r#"{
 "error": 0.3, "reach": 12, "earshot": 20,
 "hearsay": {"dry": [", they say"], "kind": [", so I hear"], "sly": [", or that is the word"]},
 "numbers": ["one", "two", "three", "four", "five", "six"],
 "words": {"hero": ["you"], "guard": ["the guard"], "moss_boar": ["boar", "boars"], "gate": ["the gate"], "oven": ["oven"]},
 "kinds": {
  "kill": {"weight": 1.0, "numbers": true, "heralds": ["guard", "hunter"],
    "lines": {"dry": ["{count} {what}", "You took {count} {what}"], "kind": ["{count} {what}, bless you", "Careful with those {count} {what}"], "sly": ["{count} {what}, was it", "{count} {what}, not a bad day"]}},
  "order_late": {"bad": true, "weight": 2.0, "numbers": true, "effect": {"name": -1}, "notes": {"slow": ["dirty", "sloppy"]},
    "lines": {"dry": ["Your {note} work came late: {count}", "Late again, {note}, {count}"], "kind": ["I hear your kitchen is {note}, {count}", "Your order was late and {note}, {count}"], "sly": ["Late {count}, and {note}", "{note}, they say, that oven of yours, {count}"]}},
  "gate_held": {"weight": 3.0, "owners": ["guard"], "archive": true,
    "lines": {"dry": ["{owner} held the gate", "The gate held: {owner}"], "kind": ["{owner} saved us", "The gate stood, thanks to {owner}"], "sly": ["{owner} held the gate, did they", "Who held it? {owner}"]}},
  "secret": {"weight": 1.0,
    "lines": {"dry": ["You found the {note} way", "A {note} way, you found"], "kind": ["Mind the {note} way", "That {note} way is quiet"], "sly": ["The {note} way is yours", "Nobody knows the {note} way, but I do"]}}
 },
 "people": {
  "guard": {"name": "Odalis", "voice": "dry", "trade": ""},
  "hunter": {"name": "Tomas", "voice": "dry", "trade": "hunter"},
  "smith": {"name": "Pedoa Rular", "voice": "dry", "trade": "blacksmith"},
  "bram": {"name": "Bram", "voice": "kind", "trade": "cook"},
  "tibo": {"name": "Tibo Lark", "voice": "sly", "trade": "bard"},
  "ismar": {"name": "Ismar", "voice": "dry", "keeper": true}
 },
 "patterns": [
  {"id": "held_city", "kinds": ["gate_held"], "heard": true, "lines": {"dry": ["{owner} held the gate, they tell me"], "kind": ["Did you hold the gate?"], "sly": ["Heard who held the gate"]}},
  {"id": "dirty_name", "kinds": ["order_late"], "min": 2, "lines": {"dry": ["Twice late"], "kind": ["Twice late, dear"], "sly": ["Twice late"]}}
 ],
 "signs": [
  {"id": "calm", "below": 0.5, "tags": ["children_out"], "lines": ["The children play outside the wall."]},
  {"id": "uneasy", "below": 0.75, "tags": ["meat_up"], "lines": ["Animals have vanished."]},
  {"id": "cornered", "below": 9.0, "tags": ["bounty", "peddler_late"], "lines": ["A bounty on the tavern wall."]}
 ]}"#;

fn book() -> (Book, MapStore) {
    let mut b = Book::default();
    b.load(BOOK).unwrap();
    b.check().unwrap();
    (b, MapStore::default())
}

fn fact(kind: &str, actor: &str, what: &str, count: i32, witnesses: &[&str]) -> NewFact {
    NewFact { kind: kind.into(), actor: actor.into(), what: what.into(), count, place: "gate".into(), day: 1, hour: 9.0, witnesses: witnesses.iter().map(|w| w.to_string()).collect(), cause: "a test".into(), ..Default::default() }
}

fn near(ids: &[&str]) -> Vec<Presence> {
    ids.iter().map(|i| Presence { id: (*i).into(), place: "tavern".into(), at: [0.0, 0.0] }).collect()
}

#[test]
fn the_book_is_checked() {
    let (b, _) = book();
    assert!(b.check().is_ok());
    let mut bad = b.clone();
    bad.kinds.get_mut("kill").unwrap().lines.get_mut("sly").unwrap().pop();
    assert!(bad.check().unwrap_err().contains("fewer than 2 lines"));
    let mut bad = b.clone();
    bad.kinds.get_mut("order_late").unwrap().owners = vec!["guard".into()];
    assert!(bad.check().unwrap_err().contains("never names the wrong culprit"));
    let mut bad = b.clone();
    bad.kinds.get_mut("kill").unwrap().lines.get_mut("dry").unwrap()[0] = "Full stop.".into();
    assert!(bad.check().unwrap_err().contains("full stop"));
    let mut bad = b.clone();
    bad.people.get_mut("smith").unwrap().voice = "grumpy".into();
    assert!(bad.check().unwrap_err().contains("grumpy"));
    let mut bad = b;
    bad.signs[1].below = 0.4;
    assert!(bad.check().unwrap_err().contains("climb"));
}

#[test]
fn who_saw_it_believes_it_exact_and_the_keeper_holds_the_truth() {
    let (b, mut s) = book();
    let id = b.record(&mut s, fact("gate_held", HERO, "gate", 1, &["smith", "bram"])).unwrap();
    assert_eq!(id, 1);
    for p in ["smith", "bram"] {
        let bel = b.beliefs(&s, p);
        assert_eq!(bel.len(), 1);
        assert_eq!((bel[0].how.as_str(), bel[0].actor.as_str(), bel[0].trust), ("saw", HERO, 1.0));
    }
    // Ismar keeps it, and tells nobody
    assert_eq!(b.beliefs(&s, "ismar")[0].how, "archive");
    assert!(b.tell_with(&mut s, "ismar", "tibo", 1, 12.0, 0.0).is_none());
    // somebody who was not there knows nothing
    assert!(b.beliefs(&s, "tibo").is_empty());
    assert!(b.record(&mut s, fact("nope", HERO, "x", 1, &[])).is_err());
}

#[test]
fn a_hunt_nobody_saw_is_brought_to_the_heralds_and_told() {
    let (b, mut s) = book();
    b.record(&mut s, fact("kill", HERO, "moss_boar", 3, &[])).unwrap();
    assert!(b.beliefs(&s, "guard").is_empty());
    // the hunter is not in the world: only the guard hears it, exact
    let heard = b.report(&mut s, 1, &["guard".to_string(), "smith".to_string()]);
    assert_eq!(heard, vec![(1, "guard".to_string())]);
    assert_eq!(b.beliefs(&s, "guard")[0].how, "told");
    // the hunter arrives later: the news was brought to one herald, it is not brought again
    assert!(b.report(&mut s, 1, &["hunter".to_string()]).is_empty());
    // the guard tells Pedoa and Bram when they are together, and what they believe is a copy
    let told = b.spread_with(&mut s, 1, 13.0, &near(&["guard", "smith"]), 0.0);
    assert_eq!(told.len(), 1);
    assert_eq!((told[0].from.as_str(), told[0].to.as_str(), told[0].changed.as_str()), ("guard", "smith", ""));
    let bel = &b.beliefs(&s, "smith")[0];
    assert_eq!((bel.how.as_str(), bel.from.as_str(), bel.count), ("heard", "guard", 3));
    assert!(bel.trust < 1.0);
    // nobody tells what the other already knows
    assert!(b.spread_with(&mut s, 1, 14.0, &near(&["guard", "smith"]), 0.0).iter().all(|t| t.fact != 1));
}

#[test]
fn people_far_apart_tell_nothing_and_people_within_earshot_do() {
    let (b, mut s) = book();
    b.record(&mut s, fact("kill", HERO, "moss_boar", 1, &["bram"])).unwrap();
    let far = vec![
        Presence { id: "bram".into(), place: "tavern".into(), at: [0.0, 0.0] },
        Presence { id: "tibo".into(), place: "stage".into(), at: [50.0, 0.0] },
    ];
    assert!(b.spread_with(&mut s, 1, 20.0, &far, 0.0).is_empty());
    let close = vec![
        Presence { id: "bram".into(), place: "tavern".into(), at: [0.0, 0.0] },
        Presence { id: "tibo".into(), place: "stage".into(), at: [15.0, 0.0] },
    ];
    assert_eq!(b.spread_with(&mut s, 1, 20.0, &close, 0.0).len(), 1);
    assert_eq!(b.beliefs(&s, "tibo").len(), 1);
}

#[test]
fn a_telling_is_wrong_about_thirty_times_in_a_hundred_and_three_ways() {
    let (b, _) = book();
    let (mut wrong, mut kinds) = (0, std::collections::BTreeSet::new());
    let n = 2000;
    for i in 0..n {
        let mut s = MapStore::default();
        // a good deed with a number, an owner and no note, then a bad one with a number and a note
        let mut f = fact("gate_held", HERO, "moss_boar", 1, &["smith"]);
        f.day = 1;
        b.record(&mut s, f).unwrap();
        let told = b.tell(&mut s, "smith", "bram", 1 + i64::from(i), 10.0 + (i % 13) as f32 * 0.5).unwrap();
        if !told.changed.is_empty() {
            wrong += 1;
            kinds.insert(told.changed.split(' ').next().unwrap().to_string());
        }
    }
    let rate = wrong as f32 / n as f32;
    assert!((0.26..0.34).contains(&rate), "the telling went wrong {rate} of the time, not about 0.3");
    // the good deed can change its owner, and only that (it has no number or note to change)
    assert_eq!(kinds.into_iter().collect::<Vec<_>>(), vec!["owner".to_string()]);
}

#[test]
fn a_belief_can_change_its_number_its_owner_or_its_note() {
    let (b, _) = book();
    let mut seen = std::collections::BTreeSet::new();
    for i in 0..300 {
        let mut s = MapStore::default();
        let mut f = fact("order_late", HERO, "oven", 2, &["bram"]);
        f.note = "slow".into();
        b.record(&mut s, f).unwrap();
        if let Some(t) = b.tell_with(&mut s, "bram", "tibo", 2 + i, 9.0, 1.0) {
            seen.insert(t.changed.split(' ').next().unwrap().to_string());
        }
        let mut f = fact("gate_held", HERO, "gate", 1, &["bram"]);
        f.day = 2 + i;
        b.record(&mut s, f).unwrap();
        // the kill: a number can only grow
        let mut k = fact("kill", HERO, "moss_boar", 1, &["bram"]);
        k.day = 2 + i;
        let kid = b.record(&mut s, k).unwrap();
        let t = b.tell_with(&mut s, "bram", "smith", 2 + i, 9.5, 1.0).unwrap();
        if t.kind == "kill" {
            assert!(b.beliefs(&s, "smith").iter().find(|x| x.fact == kid).unwrap().count > 1);
            seen.insert(t.changed.split(' ').next().unwrap().to_string());
        } else if t.kind == "gate_held" {
            seen.insert(t.changed.split(' ').next().unwrap().to_string());
        }
    }
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), vec!["count".to_string(), "note".to_string(), "owner".to_string()]);
}

#[test]
fn a_bad_deed_never_names_the_wrong_culprit() {
    let (b, _) = book();
    for i in 0..1500 {
        let mut s = MapStore::default();
        let mut f = fact("order_late", HERO, "oven", 3, &["bram"]);
        f.note = "slow".into();
        f.day = i;
        b.record(&mut s, f).unwrap();
        // pass it along the whole tavern with every telling wrong
        for (from, to) in [("bram", "tibo"), ("tibo", "smith"), ("smith", "guard")] {
            b.tell_with(&mut s, from, to, i, 9.0, 1.0).unwrap();
        }
        for p in ["bram", "tibo", "smith", "guard"] {
            for x in b.beliefs(&s, p) {
                assert_eq!(x.actor, HERO, "{p} was told a wrong culprit");
            }
        }
    }
}

#[test]
fn every_version_has_a_way_to_the_truth() {
    let (b, mut s) = book();
    let mut f = fact("order_late", HERO, "oven", 3, &["bram"]);
    f.note = "slow".into();
    b.record(&mut s, f).unwrap();
    // one telling, always wrong: the person's version differs, and the thought keeps the true one next to it
    b.tell_with(&mut s, "bram", "smith", 1, 9.0, 1.0).unwrap();
    let t = b.thinks(&s, "smith");
    assert_eq!(t.len(), 1);
    assert!(t[0].differs);
    assert_ne!(t[0].text, t[0].truth);
    assert!(t[0].truth.contains("slow"), "{}", t[0].truth);
    assert_eq!(b.truth(&s, "smith"), t[0].truth);
    // a witness is not wrong
    let w = b.thinks(&s, "bram");
    assert!(!w[0].differs && w[0].how == "saw");
    // the world's own list does not change
    assert_eq!(b.facts(&s)[0].count, 3);
    assert!(b.archive_lines(&s)[0].contains("because a test"));
}

#[test]
fn what_a_person_says_is_their_voice_and_second_hand_when_heard() {
    let (b, mut s) = book();
    b.record(&mut s, fact("kill", HERO, "moss_boar", 3, &["bram", "smith"])).unwrap();
    b.tell_with(&mut s, "bram", "tibo", 1, 20.0, 0.0).unwrap();
    let saw = b.says(&mut s, "smith", 1).unwrap();
    assert!(!saw.text.contains("they say") && !saw.differs && saw.how == "saw", "{}", saw.text);
    assert!(saw.text.contains("three boars"), "{}", saw.text);
    let heard = b.says(&mut s, "tibo", 1).unwrap();
    assert!(heard.text.contains("or that is the word"), "{}", heard.text);
    assert!(heard.text.ends_with('.'));
    // a person who knows nothing says nothing
    assert!(b.says(&mut s, "guard", 1).is_none());
    // the same thing is not said twice in a row when there is something else
    b.record(&mut s, fact("gate_held", HERO, "gate", 1, &["smith"])).unwrap();
    let a = b.says(&mut s, "smith", 1).unwrap();
    let c = b.says(&mut s, "smith", 1).unwrap();
    assert_ne!(a.fact, c.fact);
}

#[test]
fn a_belief_heard_from_another_trade_moves_the_name_there() {
    let (b, mut s) = book();
    let mut f = fact("order_late", HERO, "oven", 1, &["bram"]);
    f.trade = "cook".into();
    f.note = "slow".into();
    b.record(&mut s, f).unwrap();
    // Pedoa, a smith, hears it from Bram: the name of the player falls among smiths
    b.tell_with(&mut s, "bram", "smith", 1, 13.0, 0.0).unwrap();
    assert_eq!(b.take_effects(&mut s), vec!["name|blacksmith|-1|smith|1".to_string()]);
    // once only
    assert!(b.take_effects(&mut s).is_empty());
    // a cook who hears it of a cook order is no news to the trade: nothing moves
    b.tell_with(&mut s, "bram", "hunter", 1, 13.0, 0.0).unwrap();
    assert_eq!(b.take_effects(&mut s), vec!["name|hunter|-1|hunter|1".to_string()]);
    let mut f2 = fact("order_late", HERO, "oven", 1, &["tibo"]);
    f2.trade = "bard".into();
    b.record(&mut s, f2).unwrap();
    b.tell_with(&mut s, "tibo", "bram", 1, 14.0, 0.0).unwrap();
    assert_eq!(b.take_effects(&mut s), vec!["name|cook|-1|bram|2".to_string()]);
    // a wrong credit moves nothing: who is told that the guard held the gate does not give the player a name
    let mut g = fact("gate_held", HERO, "gate", 1, &["tibo"]);
    g.day = 2;
    b.record(&mut s, g).unwrap();
    b.tell_with(&mut s, "tibo", "smith", 2, 9.0, 1.0).unwrap();
    assert!(b.take_effects(&mut s).is_empty());
}

#[test]
fn the_chronicler_brings_one_story_a_day() {
    let (b, mut s) = book();
    // nothing to tell yet
    assert!(b.chronicle(&mut s, 1).is_none());
    let mut f = fact("order_late", HERO, "oven", 1, &["bram"]);
    f.note = "slow".into();
    b.record(&mut s, f.clone()).unwrap();
    assert!(b.chronicle(&mut s, 1).is_none(), "one late order is not a dirty name");
    b.record(&mut s, f).unwrap();
    let a = b.chronicle(&mut s, 1).unwrap();
    assert_eq!((a.person.as_str(), a.pattern.as_str()), ("bram", "dirty_name"));
    assert!(a.text.contains("Twice late"));
    // one a day: nothing else today, even with a story that is better
    b.record(&mut s, fact("gate_held", HERO, "gate", 1, &["smith"])).unwrap();
    b.tell_with(&mut s, "smith", "tibo", 1, 12.0, 0.0).unwrap();
    assert!(b.chronicle(&mut s, 1).is_none());
    assert_eq!(b.approach(&s).unwrap().pattern, "dirty_name");
    b.delivered(&mut s);
    assert!(b.approach(&s).unwrap().text.is_empty());
    // the next day the held gate is the story: a person who heard it comes with it
    let a = b.chronicle(&mut s, 2).unwrap();
    assert_eq!((a.person.as_str(), a.pattern.as_str()), ("tibo", "held_city"));
}

#[test]
fn the_signs_follow_the_number() {
    let (b, _) = book();
    assert_eq!(b.sign(0.1).unwrap().id, "calm");
    assert_eq!(b.sign(0.5).unwrap().id, "uneasy");
    assert_eq!(b.sign(0.74).unwrap().id, "uneasy");
    assert_eq!(b.sign(0.75).unwrap().id, "cornered");
    assert_eq!(b.sign(1.0).unwrap().tags, vec!["bounty".to_string(), "peddler_late".to_string()]);
}

#[test]
fn the_same_day_rolls_the_same_dice() {
    let (b, _) = book();
    let run = || {
        let mut s = MapStore::default();
        b.record(&mut s, fact("kill", HERO, "moss_boar", 2, &["bram"])).unwrap();
        (0..24).flat_map(|h| b.spread(&mut s, 1, h as f32, &near(&["bram", "tibo", "smith"]))).map(|t| t.line()).collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}

#[test]
fn forgetting_clears_everything() {
    let (b, mut s) = book();
    b.record(&mut s, fact("kill", HERO, "moss_boar", 2, &["bram"])).unwrap();
    b.tell_with(&mut s, "bram", "tibo", 1, 9.0, 0.0).unwrap();
    b.forget(&mut s);
    assert!(s.0.is_empty(), "{:?}", s.0);
}

#[test]
fn what_a_person_thinks_of_the_player_counts_good_against_bad() {
    let (b, mut s) = book();
    assert_eq!(b.opinion(&s, "bram"), 0);
    let mut late = fact("order_late", HERO, "oven", 1, &["bram"]);
    late.note = "slow".into();
    b.record(&mut s, late.clone()).unwrap();
    b.record(&mut s, late).unwrap();
    assert_eq!(b.opinion(&s, "bram"), -2);
    // a gate the guard held is no credit (or blame) to the player
    b.record(&mut s, fact("gate_held", HERO, "gate", 1, &["bram"])).unwrap();
    assert_eq!(b.opinion(&s, "bram"), -2);
    assert_eq!(b.opinion(&s, "smith"), 0);
}
