//! The scripted check of **the Trama panel** and of **prism.trama** (Pavio V7), on the fixture project.
//!
//! A small book (`assets/data/trama.json`: a cook, a guard, a smith, a bard and a keeper; a kill and a late order) is written into the project and the panel is driven with real clicks:
//!
//! * the **deeds**: a click makes one, seen by the first person of the book, who believes it exactly;
//! * **talk**: with the error "always wrong" a day of talk leaves people with a version that is not the truth, the card shows it with the Archive's version beside it; with "never wrong" nobody
//!   ends up with a version that differs;
//! * a bad deed told in another trade moves the name there (the opinion of the smith is below zero after the talk);
//! * the **signs** follow the pressure (calm, cornered);
//! * the **rules** the game runs are the crate's own (the book hangs together, a bad deed never changes owner);
//! * a book that does not hang together says what is wrong, and a project without a book says so.
//!
//! `PRISM_STUDIO_CHECK_ONLY=trama PRISM_STUDIO_SHOTS=<dir>` runs it alone and keeps the pictures.

use std::fs;
use std::path::Path;

use bevy::ui::ComputedNode;
use prism_trama::{Book, MapStore};

use super::layout2::{click, finder, named, settle};
use super::*;
use crate::trama_ui::{TramaCmd, TramaView};

const BOOK: &str = r#"{
 "error": 0.3, "reach": 12, "earshot": 20,
 "hearsay": {"dry": [", they say"], "kind": [", so I hear"], "sly": [", or that is the word"]},
 "numbers": ["one", "two", "three", "four", "five", "six"],
 "words": {"hero": ["you"], "guard": ["the guard"], "moss_boar": ["boar", "boars"], "gate": ["the gate"], "late_order": ["order"]},
 "kinds": {
  "kill": {"weight": 1.0, "numbers": true, "heralds": ["guard"],
    "lines": {"dry": ["{count} {what}", "You took {count} {what}"], "kind": ["{count} {what}, bless you", "Careful with those {count} {what}"], "sly": ["{count} {what}, was it", "{count} {what}, not a bad day"]}},
  "order_late": {"bad": true, "weight": 2.0, "numbers": true, "effect": {"name": -1}, "notes": {"slow": ["dirty", "sloppy"]},
    "lines": {"dry": ["Your {note} work came late: {count}", "Late again, {note}, {count}"], "kind": ["I hear your kitchen is {note}, {count}", "Your order was late and {note}, {count}"], "sly": ["Late {count}, and {note}", "{note}, they say, that oven of yours, {count}"]}}
 },
 "people": {
  "bram": {"name": "Bram", "voice": "kind", "trade": "cook"},
  "guard": {"name": "Odalis", "voice": "dry", "trade": ""},
  "smith": {"name": "Pedoa Rular", "voice": "dry", "trade": "blacksmith"},
  "tibo": {"name": "Tibo Lark", "voice": "sly", "trade": "bard"},
  "ismar": {"name": "Ismar", "voice": "dry", "keeper": true}
 },
 "patterns": [],
 "signs": [
  {"id": "calm", "below": 0.5, "tags": ["children_out"], "lines": ["The children play outside the wall."]},
  {"id": "uneasy", "below": 0.75, "tags": ["meat_up"], "lines": ["Animals have vanished."]},
  {"id": "cornered", "below": 9.0, "tags": ["bounty", "peddler_late"], "lines": ["A bounty on the tavern wall."]}
 ]}"#;

fn write_book(root: &Path) {
    let dir = root.join("assets/data");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("trama.json"), BOOK).unwrap();
}

fn view(w: &World) -> &TramaView {
    &studio(w).trama
}

fn cmd(w: &mut World, c: TramaCmd) {
    w.write_message(StudioCommand::Trama(c));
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

fn count_prefixed(w: &mut World, prefix: &str) -> usize {
    w.query::<(&Name, &ComputedNode)>()
        .iter(w)
        .filter(|(n, c)| n.as_str().starts_with(prefix) && c.size.x > 0.0)
        .count()
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let root = root.to_path_buf();
    {
        let root = root.clone();
        p.act(2, "V7: write a small book of the Trama", move |_, _| {
            write_book(&root)
        });
    }
    p.act(4, "V7: open the Trama panel", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.trama".into(),
        )));
    });
    p.until("V7: the book is read", 120, |w| {
        view(w).loaded && named(w, "studio.trama.sum").is_some()
    });
    settle(p, 30);
    click(p, "Wide", finder("studio.trama.maximise"));
    settle(p, 30);

    // ---- the book and a deed ------------------------------------------------------------------------------
    p.act(2, "V7: the list", |w, r| {
        let v = view(w);
        r.ok(
            v.book.people.len() == 5 && v.book.kinds.len() == 2,
            "five people and two kinds were read",
        );
        r.ok(
            count_named(w, "studio.trama.card") == 5,
            "a card per person",
        );
        r.ok(
            text_of(w, "studio.trama.rate").contains("30%"),
            format!(
                "the error rate of the book is on screen ({})",
                text_of(w, "studio.trama.rate")
            ),
        );
    });
    click(p, "order late", finder("studio.trama.deed.order_late"));
    settle(p, 20);
    p.act(2, "V7: a late order", |w, r| {
        r.ok(
            view(w).book.facts(&view(w).store).len() == 1,
            "a deed was made",
        );
        r.ok(
            count_named(w, "studio.trama.fact") == 1,
            "the Archive's line is on screen",
        );
        r.ok(
            count_named(w, "studio.trama.right.bram") == 1,
            "who saw it believes it exactly",
        );
        r.ok(
            count_named(w, "studio.trama.right.tibo") == 0,
            "the bard knows nothing yet",
        );
    });
    p.shot(shots, "trama_deed");

    // ---- talk, always wrong ---------------------------------------------------------------------------------
    click(p, "Always wrong", finder("studio.trama.error.always"));
    settle(p, 10);
    click(p, "A day of talk", finder("studio.trama.talk"));
    settle(p, 30);
    p.act(2, "V7: always wrong", |w, r| {
        r.ok(
            text_of(w, "studio.trama.rate").contains("100%"),
            "the rate says a hundred",
        );
        r.ok(
            count_named(w, "studio.trama.told") >= 1,
            format!(
                "the tellings are listed ({})",
                count_named(w, "studio.trama.told")
            ),
        );
        r.ok(
            count_prefixed(w, "studio.trama.wrong.") >= 1,
            "somebody has a version that is not the truth",
        );
        r.ok(
            count_prefixed(w, "studio.trama.right.") >= 1,
            "who saw it still has it exact",
        );
        r.ok(view(w).day == 2, "a day of talk is a day");
        r.ok(
            view(w).book.opinion(&view(w).store, "smith") <= 0,
            "the smith never thinks better of the player for a late order",
        );
    });
    p.shot(shots, "trama_wrong");

    // ---- talk, never wrong ----------------------------------------------------------------------------------
    click(p, "Reset", finder("studio.trama.reset"));
    settle(p, 10);
    click(p, "order late", finder("studio.trama.deed.order_late"));
    settle(p, 10);
    click(p, "Never wrong", finder("studio.trama.error.never"));
    settle(p, 10);
    click(p, "A day of talk", finder("studio.trama.talk"));
    settle(p, 30);
    p.act(2, "V7: never wrong", |w, r| {
        r.ok(
            count_prefixed(w, "studio.trama.wrong.") == 0,
            "nobody has a version that differs when nobody errs",
        );
        r.ok(
            count_prefixed(w, "studio.trama.right.") >= 3,
            format!(
                "the news reached others, exact ({})",
                count_prefixed(w, "studio.trama.right.")
            ),
        );
    });

    // ---- the signs --------------------------------------------------------------------------------------------
    click(p, "90%", finder("studio.trama.level.90"));
    settle(p, 20);
    p.act(2, "V7: cornered", |w, r| {
        let s = text_of(w, "studio.trama.sign");
        r.ok(
            s.contains("cornered") && s.contains("bounty"),
            format!("a high pressure is cornered ({s})"),
        );
    });
    click(p, "10%", finder("studio.trama.level.10"));
    settle(p, 20);
    p.act(2, "V7: calm", |w, r| {
        let s = text_of(w, "studio.trama.sign");
        r.ok(
            s.contains("calm") && s.contains("children_out"),
            format!("a low pressure is calm ({s})"),
        );
    });
    p.shot(shots, "trama_signs");

    // ---- the rules the game runs are the crate's own -------------------------------------------------------------
    p.act(2, "V7: the rules", |_, r| {
        let mut book = Book::default();
        book.load(BOOK).unwrap();
        r.ok(book.check().is_ok(), "the book hangs together");
        let mut s = MapStore::default();
        let mut mistaken = 0;
        let late = prism_trama::NewFact {
            kind: "order_late".into(),
            actor: prism_trama::HERO.into(),
            what: "late_order".into(),
            count: 2,
            place: "square".into(),
            day: 1,
            hour: 9.0,
            witnesses: vec!["bram".into()],
            cause: "check".into(),
            note: "slow".into(),
            trade: "cook".into(),
        };
        book.record(&mut s, late).unwrap();
        for day in 1..60 {
            for t in book.spread_with(
                &mut s,
                day,
                10.0,
                &[
                    prism_trama::Presence {
                        id: "bram".into(),
                        place: "sq".into(),
                        at: [0.0, 0.0],
                    },
                    prism_trama::Presence {
                        id: "tibo".into(),
                        place: "sq".into(),
                        at: [1.0, 0.0],
                    },
                ],
                1.0,
            ) {
                if t.line().contains("changed: owner") {
                    mistaken += 1;
                }
            }
            book.forget(&mut s);
            let again = prism_trama::NewFact {
                kind: "order_late".into(),
                actor: prism_trama::HERO.into(),
                what: "late_order".into(),
                count: 2,
                place: "square".into(),
                day,
                hour: 9.0,
                witnesses: vec!["bram".into()],
                cause: "check".into(),
                note: "slow".into(),
                trade: "cook".into(),
            };
            book.record(&mut s, again).unwrap();
        }
        r.ok(
            mistaken == 0,
            "a bad deed never changes owner, however often it is told",
        );
    });

    // ---- a book with a mistake, and a project without a book ---------------------------------------------------------
    {
        let root = root.clone();
        p.act(2, "V7: break the book", move |_, _| {
            let broken = BOOK.replacen(
                "\"Late again, {note}, {count}\"",
                "\"Late again, {count}.\"",
                1,
            );
            fs::write(root.join("assets/data/trama.json"), broken).unwrap();
        });
    }
    click(p, "Read again", finder("studio.trama.reload"));
    settle(p, 20);
    p.act(2, "V7: the mistake is said", |w, r| {
        let v = view(w);
        r.ok(
            !v.loaded && v.problem.contains("wrong"),
            format!("the panel says what is wrong ({})", v.problem),
        );
        r.ok(
            named(w, "studio.trama.error").is_some(),
            "the message is on screen",
        );
    });
    {
        let root = root.clone();
        p.act(2, "V7: take the book away", move |_, _| {
            fs::remove_file(root.join("assets/data/trama.json")).unwrap();
        });
    }
    p.act(2, "V7: read again", |w, _| cmd(w, TramaCmd::Reload));
    settle(p, 20);
    p.act(2, "V7: no book", |w, r| {
        let v = view(w);
        r.ok(
            !v.loaded && v.problem.contains("no book of the Trama"),
            format!("the panel says the project has none ({})", v.problem),
        );
    });
    p.shot(shots, "trama_none");
}
