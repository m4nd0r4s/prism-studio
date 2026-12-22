//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use prism_hints::{Hintbook, Row, caps_of_spec};
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_hints::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(
        have, want,
        "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface"
    );
}

fn row(id: &str, topic: &str, bindings: &[&str]) -> Row {
    Row {
        id: id.into(),
        topic: topic.into(),
        group: "G".into(),
        text: id.into(),
        bindings: bindings.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn the_names_of_the_keys_come_from_the_input_map_spelling() {
    assert_eq!(caps_of_spec("key:Tab"), ["Tab"]);
    assert_eq!(caps_of_spec("key:KeyG"), ["G"]);
    assert_eq!(caps_of_spec("key:1"), ["1"]);
    assert_eq!(caps_of_spec("key:Digit2"), ["2"]);
    assert_eq!(caps_of_spec("key:ShiftLeft"), ["Shift"]);
    assert_eq!(caps_of_spec("key:BracketLeft"), ["["]);
    assert_eq!(caps_of_spec("mouse:Left"), ["LMB"]);
    assert_eq!(caps_of_spec("mouse:Right"), ["RMB"]);
    assert_eq!(caps_of_spec("pad:South"), ["A"]);
    assert_eq!(
        caps_of_spec("keys:KeyW,ArrowUp/KeyS,ArrowDown/KeyA,ArrowLeft/KeyD,ArrowRight"),
        ["WASD"]
    );
    assert_eq!(caps_of_spec("chord:ShiftLeft+KeyW"), ["Shift+W"]);
    assert_eq!(caps_of_spec("padchord:LeftTrigger+DPadLeft"), ["LB+D-pad left"]);
}

#[test]
fn a_row_prefers_the_keyboard_and_a_connected_pad() {
    let attack = row("attack", "attack", &["mouse:Left", "key:KeyJ", "pad:West"]);
    assert_eq!(attack.caps(false), ["LMB"]);
    assert_eq!(attack.caps(true), ["X"]);
    let only_keys = row("map", "map", &["key:KeyM"]);
    assert_eq!(only_keys.caps(true), ["M"], "no pad binding: the key");
}

#[test]
fn slots_make_a_row_of_several_keys() {
    let camera = row("camera", "camera", &["key:BracketLeft", "pad:DPadLeft", "|", "key:BracketRight", "pad:DPadRight"]);
    assert_eq!(camera.caps(false), ["[", "]"]);
    assert_eq!(camera.caps(true), ["D-pad left", "D-pad right"]);
    assert!(camera.is_pressed("key:BracketRight"));
}

#[test]
fn a_prompt_is_taught_once_and_waits_its_turn() {
    let mut book = Hintbook::default();
    book.define(row("move", "move", &["keys:KeyW/KeyS/KeyA/KeyD"]));
    book.define(row("run", "run", &["key:ShiftLeft"]));
    book.teach("move");
    book.teach("run");
    book.teach("nothing");
    book.teach("move");
    book.tick(0.1, "");
    assert_eq!(book.saved(), "move", "met when it comes up");
    assert!(book.take_changed());
    assert!(!book.take_changed());
    // the key of the prompt takes it away; the next waits a moment
    book.tick(0.1, "key:KeyW");
    book.tick(0.1, "");
    assert!(book.rows_of("run").len() == 1);
    book.tick(1.0, "");
    assert_eq!(book.saved(), "move,run");
    // a topic met is not taught again
    book.tick(20.0, "");
    book.teach("move");
    book.teach("run");
    book.tick(5.0, "");
    assert_eq!(book.saved(), "move,run");
}

#[test]
fn a_key_that_does_its_action_early_skips_the_prompt_unless_it_is_manual() {
    let mut book = Hintbook::default();
    book.define(row("map", "map", &["key:KeyM"]));
    book.define(row("pickup", "pickup", &["key:KeyG"]));
    book.set_manual("pickup");
    book.teach("map");
    book.teach("pickup");
    book.tick(0.0, "key:KeyM"); // M pressed while "map" waits: met, never shown
    book.tick(0.0, "key:KeyG"); // G is for talking too: "pickup" waits for the game
    book.tick(0.1, "");
    assert_eq!(book.saved(), "map,pickup", "pickup comes up (met) after map was skipped");
    book.tick(0.1, "key:KeyG"); // the manual one stays showing
    book.tick(0.1, "");
    book.done("pickup");
    assert!(book.is_met("pickup"));
}

#[test]
fn done_takes_the_prompt_away_and_counts_as_met() {
    let mut book = Hintbook::default();
    book.define(row("bag", "bag", &["key:Tab"]));
    book.teach("bag");
    book.tick(0.1, "");
    book.done("bag");
    book.tick(1.0, "");
    assert!(book.is_met("bag"));
    // done before it was ever taught: it is met and never shows
    book.define(row("map", "map", &["key:KeyM"]));
    book.teach("map");
    book.done("map");
    book.tick(2.0, "");
    assert_eq!(book.saved(), "bag,map");
}

#[test]
fn expand_writes_the_keys_of_the_map_into_a_text() {
    let mut book = Hintbook::default();
    book.define(row("talk", "talk", &["key:KeyG", "pad:South"]));
    assert_eq!(book.expand("then press <talk>", false), "then press G");
    assert_eq!(book.expand("then press <talk>", true), "then press A");
    assert_eq!(book.expand("a < b", false), "a < b");
}

#[test]
fn a_row_of_a_topic_with_no_heading_joins_the_last_group() {
    let mut book = Hintbook::default();
    book.set_heading("bag", "Bag and notebook");
    book.define_in_topic("bag".into(), "bag".into(), "open".into(), vec!["key:Tab".into()]);
    book.define_in_topic("bag_use".into(), "bag_keys".into(), "use".into(), vec!["key:KeyU".into()]);
    book.set_heading("book", "Notes");
    book.define_in_topic("book".into(), "book".into(), "open".into(), vec!["key:KeyI".into()]);
    book.define_in_topic("book_close".into(), "book_keys".into(), "close".into(), vec!["key:KeyI".into()]);
    assert_eq!(book.group_of("bag"), "Bag and notebook");
    assert_eq!(book.group_of("bag_use"), "Bag and notebook");
    assert_eq!(book.group_of("book_close"), "Notes");
}
