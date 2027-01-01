//! The scripted check of **the Moradores panel** and of **prism.residents** (Pavio V3), on the fixture project.
//!
//! A small book of residents (`assets/data/residents.json`: a smith with a day, a guard who patrols the yard by day and the gate by night, an innkeeper who sleeps in the morning, a peddler who
//! comes every sixth day) is written into the project and the panel is driven with real clicks:
//!
//! * the **list**: a card per resident with where they are at the clock, their day in words, and who is together at that hour;
//! * the **clock**: the hours move the residents (the forge at nine, the tavern at twenty, bed at two), a day that is not the peddler's keeps him out of the world;
//! * **Hurt** puts a resident to rest all day in the bed and **Away** takes them out of the world; **Well** gives them back;
//! * the **rules** the game runs are the crate's own: the book hangs together, a passing resident leaves by the gate he came in by, who is together is outdoors only;
//! * a book that does not hang together says what is wrong, and a project without a book says so.
//!
//! `PRISM_STUDIO_CHECK_ONLY=residents PRISM_STUDIO_SHOTS=<dir>` runs it alone and keeps the pictures.

use std::fs;
use std::path::Path;

use bevy::ui::ComputedNode;
use prism_residents::{Book, MapStore};

use super::layout2::{click, finder, named, settle};
use super::*;
use crate::residents_ui::{ResidentsCmd, ResidentsView};

const BOOK: &str = r#"{"places": [
  {"id": "forge", "name": "the forge", "at": [10.0, 10.0], "heading": 1.5},
  {"id": "tavern", "name": "the tavern", "at": [30.0, 10.0]},
  {"id": "smith_door", "name": "the smith's door", "at": [11.0, 12.0], "indoors": true},
  {"id": "bar_door", "name": "the tavern door", "at": [31.0, 12.0], "indoors": true},
  {"id": "yard", "name": "the yard", "at": [0.0, 0.0]},
  {"id": "gate", "name": "the gate", "at": [90.0, 0.0]},
  {"id": "cart", "name": "the cart", "at": [5.0, -30.0]},
  {"id": "market_gate", "name": "the Market gate", "at": [1.0, -60.0]}
 ],
 "residents": [
  {"id": "smith", "name": "Pedoa", "job": "smith", "age": 53, "post": "forge", "lines": ["Iron remembers."],
   "day": [{"from": 0, "at": "smith_door", "doing": "sleeping"}, {"from": 7, "at": "forge", "doing": "beating iron"}, {"from": 13, "at": "tavern", "doing": "having lunch"},
           {"from": 14, "at": "forge", "doing": "beating iron"}, {"from": 19, "at": "tavern", "doing": "drinking"}, {"from": 22, "at": "smith_door", "doing": "sleeping"}]},
  {"id": "innkeeper", "name": "Bram", "job": "cook", "post": "tavern",
   "day": [{"from": 0, "at": "tavern", "doing": "wiping the bar"}, {"from": 2, "at": "bar_door", "doing": "sleeping"}, {"from": 10, "at": "tavern", "doing": "wiping the bar"}]},
  {"id": "guard", "name": "Odalis", "job": "guard", "post": "yard",
   "day": [{"from": 0, "at": "gate", "doing": "keeping the gate"}, {"from": 6, "at": "yard", "doing": "standing guard"}, {"from": 20, "at": "gate", "doing": "keeping the gate"}]},
  {"id": "peddler", "name": "Hesk", "job": "peddler", "post": "cart", "enters": "market_gate", "days": {"every": 6, "is": 3},
   "day": [{"from": 0, "at": "gone"}, {"from": 9, "at": "cart", "doing": "selling"}, {"from": 17, "at": "market_gate", "doing": "leaving", "leaves": true}, {"from": 17.5, "at": "gone"}]}
 ]}"#;

fn write_book(root: &Path) {
    let dir = root.join("assets/data");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("residents.json"), BOOK).unwrap();
}

fn view(w: &World) -> &ResidentsView {
    &studio(w).residents
}

fn cmd(w: &mut World, c: ResidentsCmd) {
    w.write_message(StudioCommand::Residents(c));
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
        p.act(2, "V3: write a small book of residents", move |_, _| {
            write_book(&root)
        });
    }
    p.act(4, "V3: open the Moradores panel", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.residents".into(),
        )));
    });
    p.until("V3: the book is read", 120, |w| {
        view(w).loaded && named(w, "studio.residents.sum").is_some()
    });
    settle(p, 30);
    click(p, "Wide", finder("studio.residents.maximise"));
    settle(p, 30);

    // ---- the list and the clock ---------------------------------------------------------------------------
    p.act(2, "V3: the list", |w, r| {
        let v = view(w);
        r.ok(
            v.book.residents.len() == 4 && v.book.places.len() == 8,
            "four residents and eight places were read",
        );
        r.ok(
            count_named(w, "studio.residents.card") == 4,
            "a card per resident",
        );
        r.ok(
            text_of(w, "studio.residents.sum")
                .contains("4 residents · 8 places · 3 in the world now"),
            format!(
                "the sum is on screen ({})",
                text_of(w, "studio.residents.sum")
            ),
        );
        r.ok(
            text_of(w, "studio.residents.clock") == "day 1, 9:00",
            format!(
                "the clock starts at nine ({})",
                text_of(w, "studio.residents.clock")
            ),
        );
        r.ok(
            text_of(w, "studio.residents.where.smith").contains("the forge"),
            format!(
                "the smith is at the forge at nine ({})",
                text_of(w, "studio.residents.where.smith")
            ),
        );
        r.ok(
            count_named(w, "studio.residents.leg") >= 12,
            format!(
                "the days are written ({})",
                count_named(w, "studio.residents.leg")
            ),
        );
    });
    p.shot(shots, "residents_nine");
    click(p, "20h", finder("studio.residents.at.20"));
    settle(p, 20);
    p.act(2, "V3: at twenty", |w, r| {
        r.ok(view(w).hour == 20.0, "the clock moved to twenty");
        r.ok(
            text_of(w, "studio.residents.where.smith").contains("the tavern"),
            format!(
                "the smith drinks at the tavern ({})",
                text_of(w, "studio.residents.where.smith")
            ),
        );
        r.ok(
            text_of(w, "studio.residents.where.guard").contains("the gate"),
            format!(
                "the guard keeps the gate by night ({})",
                text_of(w, "studio.residents.where.guard")
            ),
        );
        r.ok(
            count_named(w, "studio.residents.meeting") >= 1,
            "the panel says who is together",
        );
    });
    click(p, "2h", finder("studio.residents.at.2"));
    settle(p, 20);
    p.act(2, "V3: at two", |w, r| {
        let said = text_of(w, "studio.residents.where.smith");
        r.ok(
            said.contains("smith's door") && said.contains("sleeping"),
            format!("the smith is in bed ({said})"),
        );
        r.ok(
            text_of(w, "studio.residents.where.innkeeper").contains("the tavern door"),
            "Bram goes to bed at two",
        );
    });
    p.shot(shots, "residents_two");

    // ---- the days of the peddler ------------------------------------------------------------------------------
    click(p, "13h", finder("studio.residents.at.13"));
    settle(p, 20);
    p.act(2, "V3: not his day", |w, r| {
        let said = text_of(w, "studio.residents.where.peddler");
        r.ok(
            !view(w).present("peddler"),
            format!("the peddler is out of the world on day 1 ({said})"),
        );
        r.ok(
            view(w).mode_word("peddler") == "passing",
            "the panel calls him passing",
        );
    });
    click(p, "Day +", finder("studio.residents.day_fwd"));
    settle(p, 10);
    click(p, "Day +", finder("studio.residents.day_fwd"));
    settle(p, 20);
    p.act(2, "V3: his day", |w, r| {
        let said = text_of(w, "studio.residents.where.peddler");
        r.ok(
            view(w).day == 3 && view(w).present("peddler"),
            format!("the peddler is in on day 3 ({said})"),
        );
        r.ok(
            said.contains("the cart") && said.contains("selling"),
            format!("he sells at the cart ({said})"),
        );
    });
    p.shot(shots, "residents_peddler");
    click(p, "17h", finder("studio.residents.at.17"));
    settle(p, 20);
    p.act(2, "V3: he leaves by the gate", |w, r| {
        let said = text_of(w, "studio.residents.where.peddler");
        r.ok(
            said.contains("the Market gate") && said.contains("leaving"),
            format!("at five he walks to the gate ({said})"),
        );
    });
    click(p, "Hour +", finder("studio.residents.hour_fwd"));
    settle(p, 10);
    click(p, "Hour +", finder("studio.residents.hour_fwd"));
    settle(p, 20);
    p.act(2, "V3: gone", |w, r| {
        r.ok(
            view(w).hour == 19.0 && !view(w).present("peddler"),
            "by seven he is out of the world",
        );
    });

    // ---- hurt and away -------------------------------------------------------------------------------------------
    click(p, "9h", finder("studio.residents.at.9"));
    settle(p, 10);
    click(
        p,
        "Hurt the smith",
        finder("studio.residents.state.smith.hurt"),
    );
    settle(p, 20);
    p.act(2, "V3: hurt", |w, r| {
        let said = text_of(w, "studio.residents.where.smith");
        r.ok(
            said.contains("smith's door") && said.contains("hurt"),
            format!("a hurt smith rests in the bed all day ({said})"),
        );
    });
    click(
        p,
        "Away the smith",
        finder("studio.residents.state.smith.away"),
    );
    settle(p, 20);
    p.act(2, "V3: away", |w, r| {
        r.ok(
            !view(w).present("smith"),
            "an away smith is out of the world",
        )
    });
    click(
        p,
        "Well the smith",
        finder("studio.residents.state.smith.normal"),
    );
    settle(p, 20);
    p.act(2, "V3: well", |w, r| {
        r.ok(
            text_of(w, "studio.residents.where.smith").contains("the forge"),
            "a well smith is at the forge again",
        )
    });
    p.act(2, "V3: over midnight", |w, _| {
        cmd(w, ResidentsCmd::Hour(23.0));
        cmd(w, ResidentsCmd::Step(2.0));
    });
    settle(p, 10);
    p.act(2, "V3: the next day at one", |w, r| {
        let v = view(w);
        r.ok(
            v.day == 4 && v.hour == 1.0,
            format!("23h and two hours is the next day at one ({})", v.clock()),
        );
    });
    click(p, "Reset", finder("studio.residents.reset"));
    settle(p, 20);
    p.act(2, "V3: reset", |w, r| {
        r.ok(
            text_of(w, "studio.residents.clock") == "day 1, 9:00",
            "the clock is at day one, nine again",
        )
    });

    // ---- the rules the game runs are the crate's own -----------------------------------------------------------------
    p.act(2, "V3: the rules", |_, r| {
        let mut book = Book::default();
        book.load(BOOK).unwrap();
        r.ok(book.check().is_ok(), "the book hangs together");
        let s = MapStore::default();
        let at = |id: &str, day: i64, hour: f32| book.here(&s, id, day, hour).map(|st| st.place);
        r.ok(
            at("peddler", 3, 8.9).is_none()
                && at("peddler", 3, 9.0).as_deref() == Some("cart")
                && at("peddler", 3, 17.0).as_deref() == Some("market_gate"),
            "he comes at nine and leaves at five by the gate",
        );
        r.ok(
            at("peddler", 4, 12.0).is_none() && at("peddler", 9, 12.0).as_deref() == Some("cart"),
            "every sixth day, not the others",
        );
        r.ok(
            book.entrance("peddler")
                .is_some_and(|e| e.id == "market_gate"),
            "he comes in at the Market gate",
        );
        r.ok(
            at("guard", 1, 3.0).as_deref() == Some("gate")
                && at("guard", 1, 12.0).as_deref() == Some("yard"),
            "the guard keeps the gate by night and the yard by day",
        );
        r.ok(
            book.meetings(&s, 1, 2.0)
                .iter()
                .all(|m| m.place != "smith_door" && m.place != "bar_door"),
            "nobody is together indoors",
        );
    });

    // ---- a book with a mistake, and a project without a book ---------------------------------------------------------
    {
        let root = root.clone();
        p.act(2, "V3: break the book", move |_, _| {
            fs::write(root.join("assets/data/residents.json"), r#"{"places": [{"id": "home", "name": "home", "at": [0.0, 0.0], "indoors": true}], "residents": [{"id": "lost", "name": "Lost", "post": "home", "day": [{"from": 0, "at": "home"}]}]}"#).unwrap();
        });
    }
    click(p, "Read again", finder("studio.residents.reload"));
    settle(p, 20);
    p.act(2, "V3: the mistake is said", |w, r| {
        let v = view(w);
        r.ok(
            !v.loaded && v.error.contains("post in a house"),
            format!("the panel says what is wrong ({})", v.error),
        );
        r.ok(
            named(w, "studio.residents.error").is_some(),
            "the message is on screen",
        );
    });
    {
        let root = root.clone();
        p.act(2, "V3: take the book away", move |_, _| {
            fs::remove_file(root.join("assets/data/residents.json")).unwrap();
        });
    }
    p.act(2, "V3: read again", |w, _| cmd(w, ResidentsCmd::Reload));
    settle(p, 20);
    p.act(2, "V3: no book", |w, r| {
        let v = view(w);
        r.ok(
            !v.loaded && v.error.contains("no book of residents"),
            format!("the panel says the project has none ({})", v.error),
        );
    });
    p.shot(shots, "residents_none");
}
