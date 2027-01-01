//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use prism_dialogue::{Talk, read};
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_dialogue::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface");
}

const MILL: &str = "
== miller | day>=2, once
Miller: You saw it too.
* I did. -> truth
* [brave] It was me.
* Saw what?
Miller: Never mind.

== miller
Miller: Morning.
[!paid] Miller: You still owe me.

== truth
- set trusted
- tell door
Miller: Then come in.
";

#[test]
fn the_first_entry_that_holds_is_said_and_once_is_once() {
    let book = read(MILL).unwrap();
    let mut t = Talk::default();
    assert!(t.start(&book, "miller") && t.next(&book) && t.active());
    assert!(!t.next(&book) && !t.active());
    t.facts.insert("paid".into(), 1);
    assert!(t.start(&book, "miller") && !t.next(&book));
    t.facts.insert("day".into(), 2);
    assert!(t.start(&book, "miller"));
    // it waits for an answer, and the one that asks for courage is not there: the second is `Saw what?`
    assert!(t.next(&book) && t.choose(&book, 1) && !t.next(&book));
    let saved = t.saved();
    let mut again = Talk::default();
    again.restore(&saved);
    assert_eq!(again.facts, t.facts);
    // the entry of the second day was said
    assert!(again.start(&book, "miller") && !again.next(&book));
}

#[test]
fn a_choice_goes_to_its_topic_and_sets_facts() {
    let book = read(MILL).unwrap();
    let mut t = Talk::default();
    t.facts.insert("day".into(), 3);
    assert!(t.start(&book, "miller") && t.choose(&book, 0));
    assert_eq!(t.facts.get("trusted"), Some(&1));
    assert!(!t.next(&book));
    assert!(!t.can(&book, "nobody"));
}

#[test]
fn mistakes_name_their_line() {
    for (text, says) in [("Hello: you", "line 1"), ("== a\nno name", "line 2"), ("== a\nA: x\n* go -> b", "line 3"), ("== a | day>=x\nA: b", "line 1"), ("== a\n- jump", "line 2")] {
        let e = read(text).unwrap_err();
        assert!(e.contains(says), "{e}");
    }
    // round and round without a word: it ends
    let book = read("== a\n- go b\n== b\n- go a").unwrap();
    assert!(!Talk::default().start(&book, "a"));
}
