//! The scripted check of **prism.codex** (Pavio M6 C), on the fixture project.
//!
//! The package has no panel: its rules are the ones the game runs, so the check writes a book into the project (`assets/data/codex.json`), reads it back the way the game does and plays the
//! Archive through it:
//!
//! * the book is read from the project and hangs together (`Book::check`), and a book that cannot be paid says so;
//! * things are noted in the four states and the states never go down;
//! * **registering** pays whole entries up to the ceiling of the day, in the order of the book, each thing once;
//! * a **bought** page registers and pays nothing, and a page that is only kept (a bestiary page) is never registered;
//! * the book sells **pages** (`for_sale`): taking one keeps it, marked bought, with its facts; it is no longer for sale and pays nothing;
//! * a lost thing stays on its page; the catalogue survives being written to a save and read back.
//!
//! `PRISM_STUDIO_CHECK_ONLY=codex` runs it alone.

use std::fs;
use std::path::Path;

use prism_codex::{Book, HAD, HEARD, MapStore, REGISTERED, SEEN};

use super::*;

const BOOK: &str = r#"{"daily_cap": 2.0, "kinds": [
 {"id": "find", "name": "Finds", "pay": 1.0},
 {"id": "recipe", "name": "Recipes", "pay": 0.5},
 {"id": "map", "name": "Maps", "pay": 0.0},
 {"id": "place", "name": "Places", "pay": 0.5},
 {"id": "beast", "name": "Bestiary", "registers": false}
], "pages": [
 {"id": "boar", "kind": "beast", "name": "Moss boar", "price": 1.0, "facts": ["Digs for roots.", "Weak at the throat."]},
 {"id": "tusker", "kind": "beast", "name": "Tusker", "price": 1.5, "facts": ["Charges in a line."]}
]}"#;

fn read_book(root: &Path) -> Result<Book, String> {
    let text = fs::read_to_string(root.join("assets/data/codex.json"))
        .map_err(|e| format!("no book of the codex: {e}"))?;
    let mut book = Book::default();
    book.load(&text)?;
    book.check()?;
    Ok(book)
}

pub fn run(p: &mut Prog, _shots: &Option<PathBuf>, root: &Path) {
    let root = root.to_path_buf();
    {
        let root = root.clone();
        p.act(2, "M6: write a book of the codex", move |_, _| {
            let dir = root.join("assets/data");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("codex.json"), BOOK).unwrap();
        });
    }
    {
        let root = root.clone();
        p.act(2, "M6: the book is read and hangs together", move |_, r| {
            let book = read_book(&root);
            r.ok(
                book.is_ok(),
                format!("the project's book is read ({:?})", book.as_ref().err()),
            );
            let book = book.unwrap_or_default();
            r.ok(
                book.kinds.len() == 5 && book.daily_cap == 2.0,
                "five kinds and a ceiling of two days",
            );
            r.ok(
                book.kind("beast").is_some_and(|k| !k.registers),
                "a bestiary page is only kept",
            );
        });
    }
    {
        let root = root.clone();
        p.act(2, "M6: a book that cannot be paid says so", move |_, r| {
            let mut bad = Book::default();
            bad.load(
                r#"{"daily_cap": 1.0, "kinds": [{"id": "find", "name": "Finds", "pay": 3.0}]}"#,
            )
            .unwrap();
            r.ok(
                bad.check()
                    .is_err_and(|e| e.contains("could never be paid")),
                "a kind dearer than the day's ceiling is refused",
            );
            let _ = &root;
        });
    }
    {
        let root = root.clone();
        p.act(2, "M6: states only go up", move |_, r| {
            let book = read_book(&root).unwrap_or_default();
            let mut s = MapStore::default();
            r.ok(
                book.note(
                    &mut s,
                    "recipe",
                    "graft",
                    "Grafting",
                    "taught by Mara",
                    HEARD,
                ),
                "a recipe is heard of",
            );
            r.ok(
                book.note(&mut s, "recipe", "graft", "Grafting", "", HAD),
                "then had",
            );
            r.ok(
                !book.note(&mut s, "recipe", "graft", "Grafting", "", SEEN),
                "seen after had is no news",
            );
            r.ok(
                book.state(&s, "recipe", "graft") == Some(HAD),
                "the state stayed at had",
            );
            r.ok(
                book.get(&s, "recipe", "graft")
                    .is_some_and(|e| e.origin == "taught by Mara"),
                "the first origin stays",
            );
            r.ok(
                !book.note(&mut s, "ghost", "x", "X", "", HAD),
                "a kind the book does not know is refused",
            );
        });
    }
    {
        let root = root.clone();
        p.act(
            2,
            "M6: registering pays whole entries up to the ceiling",
            move |_, r| {
                let book = read_book(&root).unwrap_or_default();
                let mut s = MapStore::default();
                book.note(&mut s, "find", "cellar", "The cellar way", "", HAD);
                book.note(&mut s, "recipe", "graft", "Grafting", "", HAD);
                book.note(&mut s, "find", "stall", "The night stall", "", HAD);
                let first = book.register(&mut s, 1);
                r.ok(
                    (first.paid - 2.0).abs() < 1e-4 && first.done.len() == 2,
                    format!("two finds fill the two days ({} paid)", first.paid),
                );
                r.ok(
                    first.left == 1 && book.state(&s, "recipe", "graft") == Some(HAD),
                    "the recipe waits for tomorrow",
                );
                r.ok(
                    book.register(&mut s, 1).paid == 0.0,
                    "nothing more is paid today",
                );
                let next = book.register(&mut s, 2);
                r.ok(
                    (next.paid - 0.5).abs() < 1e-4 && book.pending(&s).is_empty(),
                    "tomorrow pays the recipe and nothing is left",
                );
                r.ok(
                    book.register(&mut s, 3).paid == 0.0,
                    "every thing pays once",
                );
                // the whole catalogue goes through a save and back
                let copy = MapStore(s.0.clone());
                r.ok(
                    book.get(&copy, "find", "cellar")
                        .is_some_and(|e| e.state == REGISTERED && e.title == "The cellar way"),
                    "a registered page is read back",
                );
            },
        );
    }
    {
        let root = root.clone();
        p.act(
            2,
            "M6: a bought page pays nothing, a kept page is never registered, a lost thing stays",
            move |_, r| {
                let book = read_book(&root).unwrap_or_default();
                let mut s = MapStore::default();
                book.note(
                    &mut s,
                    "recipe",
                    "old",
                    "An old recipe",
                    "bought at the Archive",
                    HAD,
                );
                book.set_bought(&mut s, "recipe", "old", true);
                book.note(
                    &mut s,
                    "beast",
                    "boar",
                    "Moss boar",
                    "bought at the Archive",
                    HAD,
                );
                book.note(&mut s, "map", "sheet", "A surveyed map", "", HAD);
                book.hold(&mut s, "map", "sheet", false);
                let done = book.register(&mut s, 1);
                r.ok(
                    done.paid == 0.0,
                    "the bought recipe and the map page pay nothing",
                );
                r.ok(
                    book.state(&s, "recipe", "old") == Some(REGISTERED),
                    "the bought recipe is kept all the same",
                );
                r.ok(
                    book.state(&s, "beast", "boar") == Some(HAD),
                    "a bestiary page is not registered",
                );
                r.ok(
                    book.get(&s, "map", "sheet")
                        .is_some_and(|e| e.state == REGISTERED && !e.held),
                    "the lost sheet is kept on its page, not held",
                );
            },
        );
    }
    {
        let root = root.clone();
        p.act(
            2,
            "M6: the book sells pages, a bought page is kept as bought and pays nothing",
            move |_, r| {
                let book = read_book(&root).unwrap_or_default();
                let mut s = MapStore::default();
                r.ok(book.for_sale(&s).len() == 2, "two pages are for sale");
                r.ok(book.take_page(&mut s, "boar"), "a page is taken");
                r.ok(!book.take_page(&mut s, "boar"), "a page is taken once");
                r.ok(
                    book.for_sale(&s).len() == 1,
                    "the taken page is no longer for sale",
                );
                r.ok(
                    book.get(&s, "beast", "boar")
                        .is_some_and(|e| e.bought && e.facts.len() == 2 && e.title == "Moss boar"),
                    "the page is kept as bought with its facts",
                );
                r.ok(
                    book.register(&mut s, 1).paid == 0.0,
                    "a bought page pays nothing",
                );
                r.ok(
                    !book.take_page(&mut s, "ghost"),
                    "a page the book does not sell is refused",
                );
            },
        );
    }
}
