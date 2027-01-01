//! The scripted check of **the Mercado panel** (Pavio M5 A), on the fixture project.
//!
//! A small market book (`assets/data/market/{goods,towns,shops}.json`: a stew, a map, a bread, a tavern buyer with a purse of 5, a scale, a bakery with
//! twelve loaves) is written into the project and the panel is driven with real clicks:
//!
//! * the **ledger**: the buyers with their purses (`5.00 / 5.00d`), the counters with their stock, day 1;
//! * the **calculator**: the stew's quote for Bram with every reason written, and the Market scale's 40%;
//! * **Sell 6**: the price falls a step each time, the purse runs out and the refusal is written ("Come back tomorrow");
//! * **+1 day**: the purse is full again and the buyer has eaten a quarter of what he held;
//! * a **fact**: with rain, the price rises and the reason is written;
//! * a project without a book says so; a book with a mistake says what.
//!
//! `PRISM_STUDIO_CHECK_ONLY=market PRISM_STUDIO_SHOTS=<dir>` runs it alone and keeps the pictures.

use std::fs;
use std::path::Path;

use bevy::ui::ComputedNode;

use super::layout2::{click, finder, named, settle};
use super::*;
use crate::economy_ui::{EconomyCmd, EconomyView};

const GOODS: &str = r#"{"goods": [
 {"id": "stew", "name": "Stew", "class": "basic", "trade": "cook", "clean": 1.0, "items": ["Stew bowl"]},
 {"id": "map", "name": "Map", "class": "craft", "trade": "scribe", "clean": 2.0},
 {"id": "bread", "name": "Bread", "class": "basic", "clean": 2.0}
]}"#;

const TOWNS: &str = r#"{"towns": [
 {"id": "casca", "name": "Casca", "place": {}, "need": [
   {"good": "stew", "days": [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
    "facts": [{"fact": "rain", "factor": 1.3, "why": "it is raining: everyone wants something hot"}]}
 ]}
]}"#;

const SHOPS: &str = r#"{
 "buyers": [
  {"id": "bram", "name": "Bram", "town": "casca", "place": "Tavern", "purse": 5.0, "wants": [{"good": "stew"}]},
  {"id": "ismar", "name": "Ismar", "town": "casca", "purse": 4.0, "wants": [{"good": "map"}]},
  {"id": "scale", "name": "The Market scale", "town": "casca", "place": "Market", "purse": 3.0, "any_basic": true, "pay": 0.4}
 ],
 "counters": [
  {"id": "bakery", "name": "Bakery", "town": "casca", "place": "Bakery", "goods": [{"good": "bread", "price": 2.0, "cap": 12}]}
 ]
}"#;

fn write_book(root: &Path) {
    let dir = root.join("assets/data/market");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("goods.json"), GOODS).unwrap();
    fs::write(dir.join("towns.json"), TOWNS).unwrap();
    fs::write(dir.join("shops.json"), SHOPS).unwrap();
}

fn view(w: &World) -> &EconomyView {
    &studio(w).economy
}

fn cmd(w: &mut World, c: EconomyCmd) {
    w.write_message(StudioCommand::Economy(c));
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

/// What Bram would pay for a fine stew now.
fn price(w: &World) -> f32 {
    let v = view(w);
    v.market
        .quote_sell(&v.store, "bram", "stew", 1.0, v.quality_value())
        .price
}

#[derive(Resource)]
struct Before(f32);

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let root = root.to_path_buf();
    {
        let root = root.clone();
        p.act(2, "M5: write a small market book", move |_, _| {
            write_book(&root)
        });
    }
    p.act(4, "M5: open the Mercado panel", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.economy".into(),
        )));
    });
    p.until("M5: the book is read", 120, |w| {
        view(w).loaded && named(w, "studio.economy.day").is_some()
    });
    settle(p, 30);
    // the bottom dock is short: the panel is made wide, as a person with a small screen would
    click(p, "Wide", finder("studio.economy.maximise"));
    settle(p, 30);

    // ---- the ledger ------------------------------------------------------------------------------------
    p.act(2, "M5: the ledger", |w, r| {
        let v = view(w);
        r.ok(
            v.market.buyers.len() == 3 && v.market.counters.len() == 1,
            "three buyers and a counter were read",
        );
        r.ok(
            v.today() == 1,
            format!("the ledger starts on day 1 ({})", v.today()),
        );
        r.ok(
            count_named(w, "studio.economy.buyer") == 3,
            "a row per buyer",
        );
        r.ok(
            text_of(w, "studio.economy.purse.bram").contains("5.00 / 5.00"),
            format!(
                "Bram's purse is full ({})",
                text_of(w, "studio.economy.purse.bram")
            ),
        );
        r.ok(
            count_named(w, "studio.economy.counter") == 1,
            "a row for the bakery",
        );
        r.ok(
            view(w).good == "stew",
            format!("the calculator starts on the stew ({})", view(w).good),
        );
    });
    p.act(2, "M5: the calculator says why", |w, r| {
        let reasons = count_named(w, "studio.economy.reason");
        let shown = text_of(w, "studio.economy.price.bram");
        let v = view(w);
        let q = v.market.quote_sell(&v.store, "bram", "stew", 1.0, v.quality_value());
        r.ok(q.ok() && q.price > 1.0, format!("Bram pays more than the clean value for a fine stew ({:.2})", q.price));
        r.ok(reasons >= 1, "the reasons are written on the card");
        r.ok(shown.contains("pays"), format!("the price is on screen ({shown})"));
        let scale = v.market.quote_sell(&v.store, "scale", "stew", 1.0, v.quality_value());
        let want = 0.4 * prism_market::quality_factor(v.quality_value());
        r.ok((scale.price - want).abs() < 0.001, format!("the Market scale pays 40% of the clean value, by the piece's quality ({:.2}, wanted {want:.2})", scale.price));
    });
    settle(p, 10);
    p.shot(shots, "market_ledger");

    // ---- sell six: the price falls, the purse runs out ---------------------------------------------------
    p.act(2, "M5: the price before", |w, _| {
        let at = price(w);
        w.insert_resource(Before(at));
    });
    click(p, "Sell 6 to Bram", finder("studio.economy.sell6.bram"));
    settle(p, 20);
    p.act(2, "M5: six sales", |w, r| {
        let before = w.resource::<Before>().0;
        let v = view(w);
        r.ok(
            v.says.len() == 6,
            format!("six sales were said ({})", v.says.len()),
        );
        r.ok(
            v.says.first().is_some_and(|s| s.contains("Bram pays")),
            "the first one was paid",
        );
        r.ok(
            v.says.iter().any(|s| s.contains("Come back tomorrow")),
            format!("the purse ran out and it is written ({:?})", v.says.last()),
        );
        let now = v
            .market
            .quote_sell(&v.store, "bram", "stew", 1.0, v.quality_value());
        r.ok(
            !now.ok() || now.price < before * 0.8,
            format!("the price fell ({before:.2} then {:.2})", now.price),
        );
        r.ok(
            v.market.purse_left(&v.store, "bram") < 1.0,
            format!(
                "the purse is nearly gone ({:.2})",
                v.market.purse_left(&v.store, "bram")
            ),
        );
        let held = v.market.held(&v.store, "bram", "stew");
        r.ok(
            held >= 3.0,
            format!("Bram holds what he bought ({held:.1})"),
        );
        r.ok(
            count_named(w, "studio.economy.said") == 6,
            "the sales are listed on the panel",
        );
        r.ok(
            text_of(w, "studio.economy.purse.bram").contains("/ 5.00"),
            "the purse is on screen",
        );
    });
    p.shot(shots, "market_sold");

    // ---- a day goes by ----------------------------------------------------------------------------------
    click(p, "+1 day", finder("studio.economy.day1"));
    settle(p, 20);
    p.act(2, "M5: the next day", |w, r| {
        let v = view(w);
        r.ok(v.today() == 2, format!("it is day 2 ({})", v.today()));
        r.ok(
            (v.market.purse_left(&v.store, "bram") - 5.0).abs() < 0.001,
            "the purse is full again",
        );
        let held = v.market.held(&v.store, "bram", "stew");
        r.ok(
            held > 2.0 && held < 4.5,
            format!("he ate a quarter of what he held ({held:.2})"),
        );
        r.ok(
            text_of(w, "studio.economy.day").contains("day 2"),
            "the day is on screen",
        );
    });

    // ---- a fact: rain -----------------------------------------------------------------------------------
    p.act(2, "M5: the price without rain", |w, _| {
        let at = price(w);
        w.insert_resource(Before(at));
    });
    click(p, "rain", finder("studio.economy.fact.rain"));
    settle(p, 20);
    p.act(2, "M5: with rain", |w, r| {
        let before = w.resource::<Before>().0;
        let v = view(w);
        let q = v
            .market
            .quote_sell(&v.store, "bram", "stew", 1.0, v.quality_value());
        r.ok(v.fact_on("rain"), "rain is on");
        r.ok(
            q.price > before * 1.2,
            format!("the stew is dearer ({before:.2} to {:.2})", q.price),
        );
        r.ok(
            q.why().contains("raining"),
            format!("the reason is written ({})", q.why()),
        );
        r.ok(
            count_named(w, "studio.economy.reason") >= 2,
            "the reason is on the card",
        );
    });
    p.shot(shots, "market_rain");

    // ---- the counter and the scale ------------------------------------------------------------------------
    p.act(2, "M5: choose the bread", |w, _| {
        cmd(w, EconomyCmd::Good("bread".into()))
    });
    settle(p, 20);
    p.act(2, "M5: the bread is bought by the scale only", |w, r| {
        let v = view(w);
        r.ok(
            v.buyers_of("bread") == vec!["scale".to_string()],
            format!("only the scale takes bread ({:?})", v.buyers_of("bread")),
        );
        let q = v.market.ask(&v.store, "bakery", "bread", 0.0, 1.0);
        r.ok(
            (q.price - 2.0).abs() < 0.001 && v.market.stock(&v.store, "bakery", "bread") == 12,
            "the bakery asks 2d and has twelve loaves",
        );
    });

    // ---- a book with a mistake, and a project without a book ---------------------------------------------
    {
        let root = root.clone();
        p.act(2, "M5: break the book", move |_, _| {
            fs::write(root.join("assets/data/market/shops.json"), r#"{"buyers": [{"id": "x", "name": "X", "town": "nowhere", "purse": 1.0}], "counters": []}"#).unwrap();
        });
    }
    click(p, "Read again", finder("studio.economy.reload"));
    settle(p, 20);
    p.act(2, "M5: the mistake is said", |w, r| {
        let v = view(w);
        r.ok(
            !v.loaded && v.error.contains("no town"),
            format!("the panel says what is wrong ({})", v.error),
        );
        r.ok(
            named(w, "studio.economy.error").is_some(),
            "the message is on screen",
        );
    });
    {
        let root = root.clone();
        p.act(2, "M5: take the book away", move |_, _| {
            fs::remove_dir_all(root.join("assets/data/market")).unwrap();
        });
    }
    p.act(2, "M5: read again", |w, _| cmd(w, EconomyCmd::Reload));
    settle(p, 20);
    p.act(2, "M5: no book", |w, r| {
        let v = view(w);
        r.ok(
            !v.loaded && v.error.contains("no market book"),
            format!("the panel says the project has none ({})", v.error),
        );
    });
    p.shot(shots, "market_none");
}
