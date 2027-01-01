//! The scripted check of **the Segredos panel** (Pavio M6 B), on the fixture project.
//!
//! A small book of secrets (`assets/data/secrets.json`: a tunnel that a barrel line points to, a stall a small thing shows and the tunnel reveals, a stair a sheet lists,
//! a counter that waits for the stair) is written into the project and the panel is driven with real clicks:
//!
//! * the **list**: a card per secret with its state, its clues in words and what finding it points to; the walk says the order a player can know them;
//! * **Try** on a said clue makes a rumour; **Look** at the spot finds it and the next one becomes a rumour; a clue that waits for another secret says so;
//! * **Reset** forgets it all;
//! * a book that cannot be walked says what is wrong, and a project without a book says so.
//!
//! `PRISM_STUDIO_CHECK_ONLY=secrets PRISM_STUDIO_SHOTS=<dir>` runs it alone and keeps the pictures.

use std::fs;
use std::path::Path;

use bevy::ui::ComputedNode;
use prism_secrets::{FOUND, RUMOUR, UNKNOWN};

use super::layout2::{click, finder, named, settle};
use super::*;
use crate::secrets_ui::{SecretsCmd, SecretsView};

const BOOK: &str = r#"{"secrets": [
 {"id": "cellar", "name": "The cellar way", "kind": "tunnel", "at": [10.0, 10.0], "reveals": ["stall"],
  "clues": [{"how": "said", "who": "innkeeper", "words": ["barrels"], "text": "The barrels come up from somewhere colder."}]},
 {"id": "stall", "name": "The night stall", "kind": "shop", "at": [50.0, 50.0],
  "clues": [{"how": "seen", "at": [48.0, 48.0], "text": "A lamp in the bushes.", "art": "lamp"}]},
 {"id": "stair", "name": "The archive stair", "kind": "tunnel", "at": [-30.0, 20.0], "reveals": ["counter"],
  "clues": [{"how": "sheet", "words": ["secret.stair"]}, {"how": "craft", "trade": "cartographer", "rank": 2, "text": "The street does not add up."}]},
 {"id": "counter", "name": "The back counter", "kind": "shop", "at": [-32.0, 22.0], "needs": ["stair"]}
]}"#;

fn write_book(root: &Path) {
    let dir = root.join("assets/data");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("secrets.json"), BOOK).unwrap();
}

fn view(w: &World) -> &SecretsView {
    &studio(w).secrets
}

fn cmd(w: &mut World, c: SecretsCmd) {
    w.write_message(StudioCommand::Secrets(c));
}

fn text_of(w: &mut World, id: &str) -> String {
    named(w, id)
        .and_then(|e| w.get::<Text>(e).map(|t| t.0.clone()))
        .unwrap_or_default()
}

fn count_named(w: &mut World, id: &str) -> usize {
    w.query::<(&Name, &ComputedNode)>()
        .iter(w)
        .filter(|(n, c)| n.as_str() == id && c.size.x > 0.0)
        .count()
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let root = root.to_path_buf();
    {
        let root = root.clone();
        p.act(2, "M6: write a small book of secrets", move |_, _| {
            write_book(&root)
        });
    }
    p.act(4, "M6: open the Segredos panel", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.secrets".into(),
        )));
    });
    p.until("M6: the book is read", 120, |w| {
        view(w).loaded && named(w, "studio.secrets.sum").is_some()
    });
    settle(p, 30);
    click(p, "Wide", finder("studio.secrets.maximise"));
    settle(p, 30);

    // ---- the list ---------------------------------------------------------------------------------------
    p.act(2, "M6: the list", |w, r| {
        let v = view(w);
        r.ok(v.book.secrets.len() == 4, "four secrets were read");
        r.ok(
            count_named(w, "studio.secrets.card") == 4,
            "a card per secret",
        );
        r.ok(
            text_of(w, "studio.secrets.sum").contains("4 secrets · 4 unknown"),
            format!(
                "the sum is on screen ({})",
                text_of(w, "studio.secrets.sum")
            ),
        );
        r.ok(
            count_named(w, "studio.secrets.clue") >= 6,
            format!(
                "the clues are written ({})",
                count_named(w, "studio.secrets.clue")
            ),
        );
        r.ok(
            count_named(w, "studio.secrets.reveals") == 2,
            "what a find points to is written",
        );
        let walk = text_of(w, "studio.secrets.walk");
        r.ok(
            walk.contains("The cellar way") && walk.contains("The back counter"),
            format!("the walk names them all ({walk})"),
        );
        let at = |name: &str| walk.find(name).unwrap_or(usize::MAX);
        r.ok(
            at("The archive stair") < at("The back counter"),
            "the stair comes before the counter that waits for it",
        );
    });
    p.shot(shots, "secrets_list");

    // ---- a said clue, then looking at the spot -------------------------------------------------------------
    click(p, "Try the barrels", finder("studio.secrets.try.cellar.0"));
    settle(p, 20);
    p.act(2, "M6: a rumour", |w, r| {
        let (card, sum) = (
            text_of(w, "studio.secrets.state.cellar"),
            text_of(w, "studio.secrets.sum"),
        );
        let v = view(w);
        r.ok(
            v.state("cellar") == RUMOUR,
            "the barrel line makes a rumour",
        );
        r.ok(card == "rumour", "the card says rumour");
        r.ok(
            v.says
                .last()
                .is_some_and(|s| s.contains("The cellar way is a rumour now")),
            format!("the panel said it ({:?})", v.says.last()),
        );
        r.ok(v.state("stall") == UNKNOWN, "the next one is still unknown");
        r.ok(sum.contains("1 rumour"), "the sum moved");
    });
    click(
        p,
        "Look at the stall (it is not a rumour yet)",
        finder("studio.secrets.look.stall"),
    );
    settle(p, 20);
    p.act(2, "M6: nothing to look at", |w, r| {
        r.ok(
            view(w)
                .says
                .last()
                .is_some_and(|s| s.contains("not a rumour yet")),
            format!(
                "looking before a rumour finds nothing ({:?})",
                view(w).says.last()
            ),
        );
        r.ok(
            view(w).state("stall") == UNKNOWN,
            "the stall is still unknown",
        );
    });
    click(
        p,
        "Look at the cellar",
        finder("studio.secrets.look.cellar"),
    );
    settle(p, 20);
    p.act(2, "M6: found, and it points on", |w, r| {
        let card = text_of(w, "studio.secrets.state.cellar");
        let v = view(w);
        r.ok(v.state("cellar") == FOUND, "looking closely finds it");
        r.ok(v.state("stall") == RUMOUR, "and the stall is a rumour now");
        r.ok(
            v.says
                .last()
                .is_some_and(|s| s.contains("points to The night stall")),
            format!("the panel says what it points to ({:?})", v.says.last()),
        );
        r.ok(card == "found", "the card says found");
    });
    p.shot(shots, "secrets_found");

    // ---- a clue that waits ----------------------------------------------------------------------------------
    p.act(2, "M6: the counter waits for the stair", |w, _| {
        cmd(w, SecretsCmd::Try("counter".into(), 0))
    });
    p.act(2, "M6: a book where it has no clue", |w, r| {
        r.ok(
            view(w).state("counter") == UNKNOWN,
            "the counter stays unknown",
        );
        r.ok(
            view(w)
                .book
                .get("counter")
                .is_some_and(|s| s.clues.is_empty()),
            "the counter has no clue of its own",
        );
    });
    click(p, "Try the sheet", finder("studio.secrets.try.stair.0"));
    settle(p, 20);
    click(p, "Find the stair", finder("studio.secrets.find.stair"));
    settle(p, 20);
    p.act(2, "M6: the stair opens the counter", |w, r| {
        let v = view(w);
        r.ok(
            v.state("stair") == FOUND && v.state("counter") == RUMOUR,
            "the stair is found and the counter is a rumour",
        );
        r.ok(
            v.book.found_order(&v.store) == vec!["cellar".to_string(), "stair".to_string()],
            format!(
                "the finds are in the order they came ({:?})",
                v.book.found_order(&v.store)
            ),
        );
    });

    // ---- reset ----------------------------------------------------------------------------------------------
    click(p, "Reset", finder("studio.secrets.reset"));
    settle(p, 20);
    p.act(2, "M6: reset", |w, r| {
        r.ok(
            view(w).book.count_in(&view(w).store, UNKNOWN) == 4,
            "everything is unknown again",
        );
        r.ok(
            text_of(w, "studio.secrets.sum").contains("4 unknown"),
            "the sum says so",
        );
        r.ok(
            count_named(w, "studio.secrets.said") == 0,
            "the tries are gone",
        );
    });

    // ---- a book with a mistake, and a project without a book -------------------------------------------------------
    {
        let root = root.clone();
        p.act(2, "M6: break the book", move |_, _| {
            fs::write(
                root.join("assets/data/secrets.json"),
                r#"{"secrets": [{"id": "lost", "name": "Lost", "at": [0.0, 0.0]}]}"#,
            )
            .unwrap();
        });
    }
    click(p, "Read again", finder("studio.secrets.reload"));
    settle(p, 20);
    p.act(2, "M6: the mistake is said", |w, r| {
        let v = view(w);
        r.ok(
            !v.loaded && v.error.contains("can never be known"),
            format!("the panel says what is wrong ({})", v.error),
        );
        r.ok(
            named(w, "studio.secrets.error").is_some(),
            "the message is on screen",
        );
    });
    {
        let root = root.clone();
        p.act(2, "M6: take the book away", move |_, _| {
            fs::remove_file(root.join("assets/data/secrets.json")).unwrap();
        });
    }
    p.act(2, "M6: read again", |w, _| cmd(w, SecretsCmd::Reload));
    settle(p, 20);
    p.act(2, "M6: no book", |w, r| {
        let v = view(w);
        r.ok(
            !v.loaded && v.error.contains("no book of secrets"),
            format!("the panel says the project has none ({})", v.error),
        );
    });
    p.shot(shots, "secrets_none");
}
