//! The text of a seal: every seal of the examples survives writing and reading, a scribed seal keeps its quality, bad text says why.
use prism_runes::lang::*;
use prism_runes::text::{self, Scribed};
use serde_json::Value;

fn example_seals() -> Vec<(String, String)> {
    let v: Value = serde_json::from_str(include_str!("fixtures/engine.json")).unwrap();
    v["examples"].as_array().unwrap().iter().map(|e| (e["name"].as_str().unwrap().to_string(), e["seal"].as_str().unwrap().to_string())).collect()
}

#[test]
fn every_example_survives_writing_and_reading() {
    for (name, text) in example_seals() {
        let seal = text::parse(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(text::write(&seal), text, "{name}");
        assert_eq!(text::parse(&text::write(&seal)).unwrap(), seal, "{name}");
    }
}

#[test]
fn a_chain_keeps_its_links_in_order() {
    let seal = text::parse("hour=halt;grade=strong;form=sphere;anchor=self;spark=hurt;>end(hour=haste;form=mantle;anchor=self;wick=short)").unwrap();
    assert_eq!(seal.chain().len(), 2);
    assert_eq!(seal.links[0].kind, LinkKind::End);
    assert_eq!(seal.links[0].seal.hour, Hour::Haste);
    assert_eq!(seal.links[0].seal.wick, Wick::Short);
}

#[test]
fn a_scribed_seal_keeps_how_well_it_was_drawn() {
    let s = Scribed::parse("quality=87;hour=vigour;form=mantle;anchor=self;wick=short").unwrap();
    assert_eq!(s.quality, Some(0.87));
    assert_eq!(s.seal.hour, Hour::Vigour);
    assert_eq!(s.to_text(), "quality=87;hour=vigour;form=mantle;wick=short;anchor=self");
    assert_eq!(Scribed::parse("hour=ember").unwrap().quality, None);
    assert_eq!(Scribed::parse("hour=ember").unwrap().quality_or_default(), 0.7);
}

#[test]
fn a_path_that_was_not_drawn_is_the_path_of_the_form() {
    let mantle = text::parse("hour=vigour;form=mantle").unwrap();
    assert_eq!(mantle.path, None);
    assert_eq!(mantle.path(), Path::Follow);
    assert_eq!(text::parse("hour=lodo").is_err(), true);
    assert_eq!(text::parse("hour=mire;form=disc").unwrap().path(), Path::Still);
    assert_eq!(text::parse("hour=ember").unwrap().path(), Path::Straight);
}

#[test]
fn bad_text_says_what_is_wrong() {
    for (text, part) in [
        ("form=point", "needs its hour"),
        ("hour=ember;form=cube", "unknown form"),
        ("hour=ember;nonsense=1", "unknown key"),
        ("hour=ember;>end(hour=mire", "without its `)`"),
        ("hour=ember;>soon(hour=mire)", "unknown link"),
        ("hour=ember;wick", "key=value"),
        ("quality=abc;hour=ember", "not a number"),
    ] {
        let e = Scribed::parse(text).unwrap_err();
        assert!(e.contains(part), "`{text}` gave `{e}`, wanted `{part}`");
    }
}
