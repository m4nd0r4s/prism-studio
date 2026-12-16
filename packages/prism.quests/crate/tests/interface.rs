//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use prism_quests::{Progress, read};
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_quests::interface();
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

const HUNT: &str = r#"( version: 1, type: "Quest", values: ( title: "Hunt", steps: [
    ( text: "Talk", goal: "talk" ),
    ( text: "Strike", goal: "strike", count: 2 ),
    ( text: "Defeat", goal: "defeat", shortcut: true ),
    ( text: "Return", goal: "talk", reward: 5 ),
] ) )"#;

#[test]
fn steps_end_in_order_and_count() {
    let quest = read(HUNT).unwrap();
    let mut at = Progress::default();
    assert!(!at.tell(&quest, "strike"));
    assert!(at.tell(&quest, "talk"));
    assert!(!at.tell(&quest, "strike"));
    assert!(at.tell(&quest, "strike"));
    assert_eq!(at, Progress { step: 2, told: 0 });
    assert!(at.tell(&quest, "defeat") && at.tell(&quest, "talk"));
    assert!(!at.tell(&quest, "talk"));
}

#[test]
fn a_shortcut_ends_the_steps_before_it() {
    let quest = read(HUNT).unwrap();
    let mut at = Progress::default();
    assert!(at.tell(&quest, "defeat"));
    assert_eq!(at.step, 3);
}

#[test]
fn other_data_is_refused() {
    assert!(read(&HUNT.replace("\"Quest\"", "\"Wave\"")).is_err());
}
