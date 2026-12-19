use prism_runes::{glyph_text, head_items, rune_ids_of};

#[test]
fn a_seal_gives_its_fields_and_its_runes() {
    let seal = "quality=87;hour=ember;matter=ash;form=sphere;wick=medium;force=spread+settle;anchor=nearest;filter=enemies;>end(hour=vigour;form=mantle;anchor=self)";
    assert_eq!(head_items(seal).iter().find(|(k, _)| *k == "form").map(|(_, v)| *v), Some("sphere"));
    assert!(head_items(seal).iter().all(|(k, _)| *k != "quality" && *k != "anchor" || *k == "anchor"));
    assert_eq!(rune_ids_of(seal), ["hour:ember", "verb:give", "form:sphere", "matter:ash", "wick:medium", "anchor:nearest", "filter:enemies", "force:spread", "force:settle"]);
    // the plain verb and the point are runes too
    assert_eq!(rune_ids_of("quality=90;hour=ember"), ["hour:ember", "verb:give", "form:point"]);
    assert!(rune_ids_of("nothing").is_empty());
}

#[test]
fn a_rune_can_be_drawn_again() {
    for (kind, id) in [("hour", "ember"), ("hour", "vigour"), ("verb", "take"), ("form", "disc"), ("foot", "self"), ("foot", "enemies"), ("wick", "short"), ("wick", "medium")] {
        let text = glyph_text(kind, id);
        assert!(!text.is_empty(), "{kind} {id} has no drawing");
        for point in text.split([';', ' ']).filter(|p| !p.is_empty()) {
            let (x, y) = point.split_once(',').expect("x,y");
            assert!(x.parse::<f32>().unwrap().abs() <= 1.01 && y.parse::<f32>().unwrap().abs() <= 1.01, "{kind} {id}: {point}");
        }
    }
    assert!(glyph_text("hour", "nonsense").is_empty());
}
