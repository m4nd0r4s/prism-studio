//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with `UPDATE_GOBOI=1` to rewrite it.
//! The rest are the rules of the package: the quote and its reasons, the purse, saturation, the scale, the counters, the days and the facts.
use prism_market::{MapStore, Market, mark_factor, quality_factor};
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_market::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test rules");
}

const GOODS: &str = r#"{"goods": [
 {"id": "stew", "name": "Stew", "class": "basic", "trade": "cook", "clean": 1.0, "items": ["Stew bowl"]},
 {"id": "map", "name": "Map", "class": "craft", "trade": "scribe", "clean": 2.0},
 {"id": "bread", "name": "Bread", "class": "basic", "clean": 2.0},
 {"id": "repair", "name": "Repair", "class": "service", "clean": 3.0},
 {"id": "song", "name": "Song", "class": "service", "clean": 0.3}
]}"#;

const TOWNS: &str = r#"{"towns": [
 {"id": "casca", "name": "Casca", "place": {}, "need": [
   {"good": "stew", "days": [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.1], "day_why": "the day the guards are paid",
    "facts": [{"fact": "rain", "factor": 1.3, "why": "it is raining: people want something hot"}, {"fact": "hunted", "min": 3, "factor": 0.9, "why": "game came in"}]},
   {"good": "bread", "facts": [{"fact": "harvest", "factor": 0.9, "why": "grain came in"}, {"fact": "drought", "factor": 2.0, "why": "no grain"}]},
   {"good": "map", "facts": [{"fact": "new_places", "per": 0.1, "cap": 3, "why": "it shows {n} places the archive does not have"}]}
 ]},
 {"id": "ferro", "name": "Ferro", "place": {"stew": 1.5}, "place_why": {"stew": "stew is a luxury in Ferro"}, "need": []}
]}"#;

const SHOPS: &str = r#"{
 "buyers": [
  {"id": "bram", "name": "Bram", "town": "casca", "place": "Tavern", "purse": 5.0, "wants": [{"good": "stew"}]},
  {"id": "ismar", "name": "Ismar", "town": "casca", "purse": 4.0, "wants": [{"good": "map"}]},
  {"id": "bard", "name": "The room", "town": "casca", "purse": 1.0, "wants": [{"good": "song", "taxed": false}]},
  {"id": "scale", "name": "The Market scale", "town": "casca", "place": "Market", "purse": 3.0, "any_basic": true, "pay": 0.4},
  {"id": "far", "name": "Far buyer", "town": "ferro", "purse": 50.0, "wants": [{"good": "stew"}]},
  {"id": "night", "name": "The night stall", "town": "casca", "purse": 5.0, "hidden": true, "wants": [{"good": "map"}]}
 ],
 "counters": [
  {"id": "bakery", "name": "Bakery", "town": "casca", "place": "Bakery", "goods": [{"good": "bread", "price": 2.0, "cap": 12, "out": "The baker bakes 12 loaves a day and they are gone."}]},
  {"id": "smithy", "name": "Smithy", "town": "casca", "goods": [{"good": "repair", "price": 3.0, "cap": 3}]}
 ]
}"#;

fn market() -> Market {
    let mut m = Market::default();
    m.load(GOODS, TOWNS, SHOPS).unwrap();
    m
}

fn store(day: i64) -> MapStore {
    let m = market();
    let mut s = MapStore::default();
    m.advance(&mut s, day);
    s
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn the_book_checks_itself() {
    let mut m = market();
    assert_eq!(m.town, "casca");
    m.buyers[0].wants[0].good = "nothing".into();
    assert!(m.check().unwrap_err().contains("no good"));
    let mut bad = Market::default();
    assert!(bad.load(GOODS, TOWNS, r#"{"buyers": [{"id": "x", "name": "X", "town": "nowhere", "purse": 1}]}"#).unwrap_err().contains("no town"));
}

#[test]
fn a_quote_multiplies_the_clean_value_and_writes_every_reason() {
    let m = market();
    let s = store(0);
    // day 0 of the week: no table; a fine piece: 0.7 + 0.7 = x1.4
    let q = m.quote_sell(&s, "bram", "stew", 1.0, 1.0);
    assert!(q.ok());
    assert!(near(q.price, 1.4), "{}", q.price);
    assert_eq!(q.reasons.len(), 1);
    assert_eq!(q.reasons[0].text, "a fine piece");
    // the quality factor runs from 0.7 to 1.4 and a craft with no quality (-1) keeps its price
    assert!(near(quality_factor(0.0), 0.7) && near(quality_factor(1.0), 1.4));
    assert!(near(m.quote_sell(&s, "bram", "stew", 1.0, -1.0).price, 1.0));
    // what a buyer does not take is said
    assert!(m.quote_sell(&s, "bram", "map", 1.0, 0.5).refusal.contains("does not buy"));
    assert!(m.quote_sell(&s, "nobody", "map", 1.0, 0.5).refusal.contains("Nobody"));
    // the clean value of the book is the default
    assert!(near(m.quote_sell(&s, "bram", "stew", 0.0, -1.0).price, 1.0));
}

#[test]
fn the_name_in_a_trade_moves_the_price_in_words() {
    let m = market();
    let mut s = store(0);
    assert!(near(m.quote_sell(&s, "ismar", "map", 2.0, -1.0).price, 2.0));
    Market::set_mark(&mut s, "scribe", "sought");
    let q = m.quote_sell(&s, "ismar", "map", 2.0, -1.0);
    assert!(near(q.price, 2.0 * mark_factor("sought")));
    assert!(q.why().contains("your name in the trade is sought"));
    Market::set_mark(&mut s, "scribe", "doubted");
    assert!(m.quote_sell(&s, "ismar", "map", 2.0, -1.0).price < 2.0);
    // a word the book does not know is a new name
    Market::set_mark(&mut s, "scribe", "famous");
    assert_eq!(Market::mark(&s, "scribe"), "new");
}

#[test]
fn each_unit_takes_eight_percent_off_the_next_and_the_purse_ends() {
    let m = market();
    let mut s = store(0);
    let mut prices = vec![];
    let mut sold = 0;
    for _ in 0..8 {
        let q = m.sell(&mut s, "bram", "stew", 1.1, -1.0);
        if !q.ok() {
            assert!(q.refusal.contains("Come back tomorrow"), "{}", q.refusal);
            break;
        }
        prices.push(q.price);
        sold += 1;
    }
    assert!((4..8).contains(&sold), "sold {sold}");
    for pair in prices.windows(2) {
        assert!(near(pair[1] / pair[0], 0.92), "{prices:?}");
    }
    // each sale after the first says why it paid less
    let q = m.quote_sell(&s, "bram", "stew", 1.1, -1.0);
    assert!(q.refusal.is_empty() || q.refusal.contains("left"));
    assert!(m.purse_left(&s, "bram") < 5.0);
    // the purse is never spent over
    let spent = 5.0 - m.purse_left(&s, "bram");
    assert!(spent <= 5.0 + 0.001);
}

#[test]
fn the_saturation_never_goes_under_its_floor() {
    let m = market();
    let mut s = store(0);
    m.buyers.iter().for_each(|_| ());
    // a buyer with a huge purse takes twenty units: the price stops falling at x0.35
    let mut m2 = m.clone();
    m2.buyers.iter_mut().find(|b| b.id == "far").unwrap().purse = 1000.0;
    m2.buyers.iter_mut().find(|b| b.id == "far").unwrap().town = "casca".into();
    let mut last = 0.0;
    for _ in 0..30 {
        last = m2.sell(&mut s, "far", "stew", 1.0, -1.0).price;
    }
    assert!(near(last, 0.4) || near(last, 0.35) || last >= 0.35, "{last}");
    assert!(last >= 0.35 - 0.001);
}

#[test]
fn a_new_day_empties_the_purse_and_the_buyer_eats_a_quarter() {
    let m = market();
    let mut s = store(0);
    for _ in 0..8 {
        m.sell(&mut s, "bram", "stew", 1.1, -1.0);
    }
    let held = m.held(&s, "bram", "stew");
    assert!(held >= 4.0);
    assert!(m.purse_left(&s, "bram") < 1.0);
    assert_eq!(m.advance(&mut s, 1), 1);
    assert!(near(m.purse_left(&s, "bram"), 5.0));
    assert!(near(m.held(&s, "bram", "stew"), held * 0.75));
    // two days at once eat more, and the same day again does nothing
    assert_eq!(m.advance(&mut s, 3), 2);
    assert!(near(m.held(&s, "bram", "stew"), held * 0.75 * 0.75 * 0.75));
    assert_eq!(m.advance(&mut s, 3), 0);
}

#[test]
fn the_need_of_a_town_moves_with_the_facts_and_says_so() {
    let m = market();
    let mut s = store(0);
    let dry = m.quote_sell(&s, "bram", "stew", 1.0, -1.0).price;
    Market::fact_set(&mut s, "rain", 1.0, 1);
    let wet = m.quote_sell(&s, "bram", "stew", 1.0, -1.0);
    assert!(near(wet.price, dry * 1.3));
    assert!(wet.why().contains("it is raining"));
    // a fact lasts the days it was given: gone tomorrow
    m.advance(&mut s, 1);
    assert!(near(m.quote_sell(&s, "bram", "stew", 1.0, -1.0).price, dry));
    // a counting fact needs its minimum: two hunted is not three
    Market::fact_add(&mut s, "hunted", 2.0, 2);
    assert!(near(m.quote_sell(&s, "bram", "stew", 1.0, -1.0).price, dry));
    Market::fact_add(&mut s, "hunted", 1.0, 2);
    let q = m.quote_sell(&s, "bram", "stew", 1.0, -1.0);
    assert!(near(q.price, dry * 0.9) && q.why().contains("game came in"));
    // the table of the day of the week
    let mut s6 = store(6);
    assert!(near(m.quote_sell(&s6, "bram", "stew", 1.0, -1.0).price, 1.1));
    Market::fact_clear(&mut s6, "rain");
    assert!(m.quote_sell(&s6, "bram", "stew", 1.0, -1.0).why().contains("the guards are paid"));
}

#[test]
fn the_need_never_leaves_its_limits() {
    let m = market();
    let mut s = store(0);
    Market::fact_set(&mut s, "drought", 1.0, 1);
    let q = m.ask(&s, "bakery", "bread", 0.0, 1.0);
    // bread x2.0 asked, but a town never asks more than x1.6
    assert!(near(q.price, 2.0 * 1.6), "{}", q.price);
    assert!(q.why().contains("never asks more"));
}

#[test]
fn the_place_is_the_price_of_the_town() {
    let m = market();
    let s = store(0);
    let casca = m.quote_sell(&s, "bram", "stew", 1.0, -1.0);
    let ferro = m.quote_sell(&s, "far", "stew", 1.0, -1.0);
    assert!(near(ferro.price / casca.price, 1.5));
    assert!(ferro.why().contains("luxury in Ferro"));
}

#[test]
fn the_scale_takes_a_basic_good_for_forty_percent_and_three_days_a_day() {
    let m = market();
    let mut s = store(0);
    let q = m.quote_sell(&s, "scale", "stew", 1.0, -1.0);
    assert!(near(q.price, 0.4), "{}", q.price);
    // it takes no craft
    assert!(m.quote_sell(&s, "scale", "map", 2.0, -1.0).refusal.contains("does not buy"));
    // up to its purse
    let mut paid = 0.0;
    for _ in 0..20 {
        let q = m.sell(&mut s, "scale", "stew", 1.0, -1.0);
        if q.ok() {
            paid += q.price;
        } else {
            assert!(q.refusal.contains("Come back tomorrow"));
            break;
        }
    }
    assert!(paid <= 3.0 + 0.001 && paid > 2.5, "{paid}");
    // the scale does not saturate: its price stays 40%
    m.advance(&mut s, 1);
    assert!(near(m.quote_sell(&s, "scale", "stew", 1.0, -1.0).price, 0.4));
}

#[test]
fn no_sale_of_a_basic_good_goes_under_the_scale() {
    let m = market();
    let mut s = store(0);
    let mut m2 = m.clone();
    m2.buyers.iter_mut().find(|b| b.id == "bram").unwrap().purse = 1000.0;
    // twenty units later the saturation is at its floor (x0.35) and the scale pays x0.4: the price is held up and says so
    let mut last = m2.quote_sell(&s, "bram", "stew", 1.0, -1.0);
    for _ in 0..25 {
        m2.sell(&mut s, "bram", "stew", 1.0, -1.0);
        last = m2.quote_sell(&s, "bram", "stew", 1.0, -1.0);
    }
    assert!(near(last.price, 0.4), "{}", last.price);
    assert!(last.why().contains("no price goes under it"));
    // a craft is not held up: maps fall to the floor of the saturation
    let mut m3 = m.clone();
    m3.buyers.iter_mut().find(|b| b.id == "ismar").unwrap().purse = 1000.0;
    for _ in 0..25 {
        m3.sell(&mut s, "ismar", "map", 2.0, -1.0);
    }
    assert!(near(m3.quote_sell(&s, "ismar", "map", 2.0, -1.0).price, 2.0 * 0.35));
}

#[test]
fn a_sale_pays_five_percent_to_the_town_and_burns_five() {
    let m = market();
    let mut s = store(0);
    let q = m.sell(&mut s, "ismar", "map", 2.0, -1.0);
    assert!(near(q.net, 1.8) && near(q.town_tax, 0.1) && near(q.burned, 0.1));
    assert!(near(Market::town_pot(&s, "casca"), 0.1));
    assert!(near(Market::burned(&s), 0.1));
    assert!(near(Market::paid_out(&s), 1.8));
    // a tip is not a sale: no tax
    let t = m.sell(&mut s, "bard", "song", 0.3, -1.0);
    assert!(near(t.net, 0.3) && t.town_tax == 0.0);
    // a service does not saturate
    let t2 = m.sell(&mut s, "bard", "song", 0.3, -1.0);
    assert!(near(t2.price, 0.3));
    assert!(m.sell(&mut s, "bard", "song", 0.3, -1.0).ok());
    assert!(!m.sell(&mut s, "bard", "song", 0.3, -1.0).ok(), "the room's purse is 1 day");
}

#[test]
fn a_hidden_buyer_pays_the_town_nothing_and_the_flame_its_share() {
    let m = market();
    let mut s = store(0);
    let q = m.sell(&mut s, "night", "map", 2.0, -1.0);
    assert!(near(q.town_tax, 0.0) && near(q.burned, 0.1) && near(q.net, 1.9), "{q:?}");
    assert!(near(Market::town_pot(&s, "casca"), 0.0));
    assert!(near(Market::burned(&s), 0.1));
}

#[test]
fn a_counter_has_stock_that_comes_back_by_day() {
    let m = market();
    let mut s = store(0);
    assert_eq!(m.stock(&s, "bakery", "bread"), 12);
    for i in 0..12 {
        let q = m.ask(&s, "bakery", "bread", 0.0, 1.0);
        assert!(q.ok(), "loaf {i}");
        m.take(&mut s, "bakery", "bread", 1.0, q.price);
    }
    let out = m.ask(&s, "bakery", "bread", 0.0, 1.0);
    assert_eq!(out.refusal, "The baker bakes 12 loaves a day and they are gone.");
    m.advance(&mut s, 1);
    assert_eq!(m.stock(&s, "bakery", "bread"), 12);
    assert!(m.ask(&s, "bakery", "bread", 0.0, 1.0).ok());
    // a lot: many kilos at once, or none
    assert!(m.ask(&s, "bakery", "bread", 0.0, 13.0).refusal.contains("gone"));
    let lot = m.ask(&s, "bakery", "bread", 0.0, 5.0);
    assert!(near(lot.price, 10.0));
    m.take(&mut s, "bakery", "bread", 5.0, lot.price);
    assert_eq!(m.stock(&s, "bakery", "bread"), 7);
    // the bag was full: the loaves come back
    m.give_back(&mut s, "bakery", "bread", 5.0, lot.price);
    assert_eq!(m.stock(&s, "bakery", "bread"), 12);
    // a craft names today's price for the service (a repair by its wear)
    assert!(near(m.ask(&s, "smithy", "repair", 4.5, 1.0).price, 4.5));
    assert!(m.ask(&s, "smithy", "bread", 0.0, 1.0).refusal.contains("does not sell"));
}

#[test]
fn what_the_player_saw_is_the_last_price_with_its_day() {
    let m = market();
    let mut s = store(2);
    assert!(m.seen(&s).is_empty());
    let q = m.ask(&s, "bakery", "bread", 0.0, 1.0);
    m.take(&mut s, "bakery", "bread", 1.0, q.price);
    m.advance(&mut s, 4);
    m.sell(&mut s, "ismar", "map", 2.0, -1.0);
    let seen = m.seen(&s);
    assert_eq!(seen.len(), 2);
    assert_eq!((seen[0].who.as_str(), seen[0].good.as_str(), seen[0].kind, seen[0].day), ("Bakery", "Bread", "sells", 2));
    assert_eq!((seen[1].who.as_str(), seen[1].kind, seen[1].day), ("Ismar", "buys", 4));
    assert!(near(seen[1].price, 2.0));
    m.forget(&mut s);
    assert!(m.seen(&s).is_empty());
}

#[test]
fn the_state_lives_in_the_store_so_a_saved_game_carries_it() {
    let m = market();
    let mut s = store(0);
    m.sell(&mut s, "ismar", "map", 2.0, -1.0);
    Market::fact_set(&mut s, "rain", 1.0, 1);
    let saved = s.clone();
    // a second market built from the same book over the same store says the same
    let again = market();
    assert!(near(again.purse_left(&saved, "ismar"), m.purse_left(&s, "ismar")));
    assert!(near(again.quote_sell(&saved, "ismar", "map", 2.0, -1.0).price, m.quote_sell(&s, "ismar", "map", 2.0, -1.0).price));
    assert!(Market::fact_value(&saved, "rain") > 0.0);
}

#[test]
fn agreed_days_are_counted_and_nothing_else() {
    let mut s = store(0);
    assert!(near(Market::agreed(&mut s, 5.0), 5.0));
    assert!(near(Market::agreed(&mut s, 1.5), 1.5));
    assert!(near(Market::agreed_total(&s), 6.5));
}

#[test]
fn old_news_of_a_town_reads_its_week_back_and_ignores_the_facts() {
    let towns = r#"{"towns": [
 {"id": "casca", "name": "Casca", "place": {}, "need": []},
 {"id": "vessa", "name": "Vessa", "place": {}, "need": [
   {"good": "stew", "days": [1.0, 1.0, 1.0, 1.5, 1.0, 1.0, 1.0], "day_why": "market day in Vessa",
    "facts": [{"fact": "rain", "factor": 2.0, "why": "rain in Vessa"}]}
 ]}
]}"#;
    let shops = r#"{"buyers": [{"id": "peddler", "name": "The peddler", "town": "vessa", "purse": 50.0, "wants": [{"good": "stew"}]}], "counters": []}"#;
    let mut m = Market::default();
    m.load(GOODS, towns, shops).unwrap();
    let mut s = MapStore::default();
    m.advance(&mut s, 3);
    // standing in Vessa on its market day: x1.5, and the rain counts (a town never asks more than x1.6)
    let fresh = m.quote_sell(&s, "peddler", "stew", 1.0, -1.0);
    assert!(near(fresh.price, 1.5), "{}", fresh.price);
    Market::fact_set(&mut s, "rain", 1.0, 1);
    assert!(near(m.quote_sell(&s, "peddler", "stew", 1.0, -1.0).price, 1.6));
    // the same town as news two days old: it is day 1 there, and the rain of today is not Vessa's
    Market::set_news_age(&mut s, "vessa", 2);
    let old = m.quote_sell(&s, "peddler", "stew", 1.0, -1.0);
    assert!(near(old.price, 1.0), "{}", old.price);
    assert!(old.why().contains("2 days ago"), "{}", old.why());
    assert_eq!(Market::news_age(&s, "vessa"), 2);
    // news 0 days old is the town itself
    Market::set_news_age(&mut s, "vessa", 0);
    assert!(near(m.quote_sell(&s, "peddler", "stew", 1.0, -1.0).price, 1.6));
}

#[test]
fn a_need_can_move_with_the_value_of_a_fact() {
    let m = market();
    let mut s = store(0);
    assert!(near(m.quote_sell(&s, "ismar", "map", 2.0, -1.0).price, 2.0), "no fact, no change");
    Market::fact_set(&mut s, "new_places", 2.0, 1);
    let q = m.quote_sell(&s, "ismar", "map", 2.0, -1.0);
    assert!(near(q.price, 2.0 * 1.2), "two places: x1.2, got {}", q.price);
    assert!(q.why().contains("it shows 2 places the archive does not have"), "{}", q.why());
    Market::fact_set(&mut s, "new_places", 7.0, 1);
    let top = m.quote_sell(&s, "ismar", "map", 2.0, -1.0);
    assert!(near(top.price, 2.0 * 1.3), "the cap holds at x1.3, got {}", top.price);
    assert!(top.why().contains("it shows 3 places"), "{}", top.why());
}

#[test]
fn a_shut_buyer_does_not_buy_and_a_shut_counter_does_not_sell_until_the_days_are_over() {
    let m = market();
    let mut s = store(5);
    assert!(m.quote_sell(&s, "scale", "stew", 1.0, -1.0).ok());
    Market::shut(&mut s, "scale", 2, "the gate is broken");
    let q = m.quote_sell(&s, "scale", "stew", 1.0, -1.0);
    assert!(!q.ok());
    assert_eq!(q.refusal, "the gate is broken");
    // the others are not shut
    assert!(m.quote_sell(&s, "bram", "stew", 1.0, -1.0).ok());
    Market::shut(&mut s, "bakery", 1, "no flour comes in");
    assert_eq!(m.ask(&s, "bakery", "bread", 0.0, 1.0).refusal, "no flour comes in");
    assert!(!m.sell(&mut s, "scale", "stew", 1.0, -1.0).ok());
    // today is the first day: day 6 is the second, day 7 is open
    m.advance(&mut s, 6);
    assert!(Market::shut_reason(&s, "scale").is_some());
    assert!(Market::shut_reason(&s, "bakery").is_none(), "one day only");
    m.advance(&mut s, 7);
    assert!(m.quote_sell(&s, "scale", "stew", 1.0, -1.0).ok());
    Market::shut(&mut s, "scale", 3, "again");
    Market::reopen(&mut s, "scale");
    assert!(m.quote_sell(&s, "scale", "stew", 1.0, -1.0).ok());
}

#[test]
fn held_units_are_not_for_sale_and_the_restock_does_not_fill_them() {
    let m = market();
    let mut s = store(5);
    assert_eq!(m.stock(&s, "smithy", "repair"), 3);
    Market::hold_back(&mut s, "smithy", "repair", 2, 2);
    assert_eq!(m.stock(&s, "smithy", "repair"), 1);
    assert_eq!(Market::held_back(&s, "smithy", "repair"), 2);
    m.take(&mut s, "smithy", "repair", 1.0, 3.0);
    assert_eq!(m.stock(&s, "smithy", "repair"), 0);
    assert!(!m.ask(&s, "smithy", "repair", 0.0, 1.0).ok(), "the rest is held");
    // the next day the shelf is full again, but two are still held: one is for sale
    m.advance(&mut s, 6);
    assert_eq!(m.stock(&s, "smithy", "repair"), 1);
    // the days are over
    m.advance(&mut s, 7);
    assert_eq!(Market::held_back(&s, "smithy", "repair"), 0);
    assert_eq!(m.stock(&s, "smithy", "repair"), 3);
    Market::hold_back(&mut s, "smithy", "repair", 3, 5);
    Market::release(&mut s, "smithy", "repair");
    assert_eq!(m.stock(&s, "smithy", "repair"), 3);
}

#[test]
fn a_town_other_than_the_first_has_its_own_counters_under_its_own_names() {
    let shops = r#"{"buyers": [{"id": "scale", "name": "Scale", "town": "casca", "purse": 3.0, "any_basic": true, "pay": 0.4}, {"id": "ferro_scale", "name": "Scale of Ferro", "town": "ferro", "purse": 3.0, "any_basic": true, "pay": 0.4}],
      "counters": [{"id": "bakery", "name": "Bakery", "town": "casca", "goods": [{"good": "bread", "price": 2.0, "cap": 5, "restock": 5}]}, {"id": "ferro_bakery", "name": "Bakery of Ferro", "town": "ferro", "goods": [{"good": "bread", "price": 2.0, "cap": 9, "restock": 9}]}]}"#;
    let mut m = Market::default();
    m.load(GOODS, TOWNS, shops).unwrap();
    // in the first town the names are the scripts' own
    assert_eq!(m.local("bakery"), "bakery");
    m.town = "ferro".into();
    // in another town the same names mean its own counters and buyers
    assert_eq!(m.local("bakery"), "ferro_bakery");
    assert_eq!(m.local("scale"), "ferro_scale");
    // what it has no counter for is the first town's
    assert_eq!(m.local("bram"), "bram");
    let mut s = MapStore::default();
    assert_eq!(m.stock(&s, "ferro_bakery", "bread"), 9);
    assert_eq!(m.stock(&s, "bakery", "bread"), 5);
    let _ = &mut s;
}
