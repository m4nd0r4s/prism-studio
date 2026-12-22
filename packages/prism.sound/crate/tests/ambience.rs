//! The rules of the spaces and the ambience that need no engine: reading the data, when a condition holds, what the walls hold back, and what the check finds.
use bevy::prelude::*;
use prism_sound::ambience::{holds, hour_in, place_of};
use prism_sound::data::*;
use prism_sound::{SoundBanks, SoundContext, SoundVolume, SpaceField};

fn ambience(text: &str) -> Ambience {
    read_ambience(&format!("(version: 1, type: \"Ambience\", values: ({text}))")).unwrap()
}

fn space(text: &str) -> Space {
    read_space(&format!("(version: 1, type: \"Space\", values: ({text}))")).unwrap()
}

fn bank(text: &str) -> SoundBank {
    read_bank(&format!("(version: 1, type: \"SoundBank\", values: ({text}))")).unwrap()
}

#[test]
fn an_ambience_is_read_from_its_data_file_and_a_bad_one_says_what_is_wrong() {
    let a = ambience(
        r#"id: "zone.clearings", when: (zones: ["clearings"], hours: Some((6.0, 21.0))), beds: [(bank: "amb.bed.meadow", ring_db: [0.0, -2.0], drive: [("intensity", "rain")])], spots: [(bank: "amb.spot.bird", every: (5.0, 12.0), distance: (8.0, 32.0), ring_scale: [1.0, 0.5], silent_above: 0.55)], fade_in: 3.0"#,
    );
    assert_eq!(a.id, "zone.clearings");
    assert_eq!(a.when.hours, Some((6.0, 21.0)));
    assert_eq!(a.beds[0].ring_db, vec![0.0, -2.0]);
    assert_eq!(a.spots[0].silent_above, 0.55);
    assert_eq!(a.fade_out, Ambience::default().fade_out, "what is not said keeps its default");
    let bad = |t: &str| read_ambience(&format!("(version: 1, type: \"Ambience\", values: ({t}))")).unwrap_err();
    assert!(bad(r#"when: (zones: ["a"])"#).contains("needs an id"));
    assert!(bad(r#"id: "x""#).contains("nothing"));
    assert!(bad(r#"id: "x", beds: [(gain_db: 1.0)]"#).contains("no bank"));
    assert!(bad(r#"id: "x", spots: [(bank: "b", every: (9.0, 2.0))]"#).contains("0 < from <= to"));
    assert!(bad(r#"id: "x", spots: [(bank: "b", chance: 2.0)]"#).contains("chance"));
    assert!(bad(r#"id: "x", spots: [(bank: "b", distance: (30.0, 5.0))]"#).contains("far to near"));
}

#[test]
fn a_space_is_read_with_what_it_holds_back_and_what_it_covers() {
    let s = space(r#"id: "forge", echo: (room_size: 0.22, level_db: -15.0), enclosed: true, outside_db: -9.0, outside_cutoff_hz: 2400.0, ambience_in: 0.4, buildings: ["smithy"], zones: []"#);
    assert!(s.enclosed && s.buildings == ["smithy"] && s.ambience_in == 0.4);
    let open = space(r#"id: "meadow", zones: ["clearings"]"#);
    assert!(!open.enclosed && open.outside_db == 0.0 && open.ambience_in == 1.0, "an open space holds nothing back");
}

#[test]
fn an_hour_span_can_go_past_midnight() {
    assert!(hour_in(7.0, (6.0, 21.0)) && !hour_in(21.0, (6.0, 21.0)) && !hour_in(5.9, (6.0, 21.0)));
    assert!(hour_in(23.0, (21.0, 6.0)) && hour_in(2.0, (21.0, 6.0)) && !hour_in(12.0, (21.0, 6.0)));
}

#[test]
fn a_condition_holds_only_when_every_part_of_it_does() {
    let mut ctx = SoundContext::default();
    let a = ambience(r#"id: "x", when: (zones: ["undergrowth"], rings: [1, 2], places: [], raining: Some(true), hours: Some((6.0, 21.0)), danger_below: Some(0.5)), spots: [(bank: "b")]"#);
    ctx.tell("zone", "undergrowth").unwrap();
    ctx.tell("ring", "1").unwrap();
    ctx.tell("hour", "12").unwrap();
    ctx.rain = 1.0;
    assert!(holds(&a.when, &ctx));
    for (what, change) in [("zone", "swamp"), ("ring", "0"), ("hour", "23"), ("danger", "0.9")] {
        let mut c = ctx.clone();
        c.tell(what, change).unwrap();
        assert!(!holds(&a.when, &c), "{what}={change}");
    }
    let mut dry = ctx.clone();
    dry.rain = 0.0;
    assert!(!holds(&a.when, &dry), "it does not rain");
    let mut patter = ctx.clone();
    patter.rain = 0.04;
    assert!(!holds(&a.when, &patter), "a hair of rain is not rain yet");
    let mut place = ctx.clone();
    place.place = "forge".into();
    assert!(holds(&a.when, &place), "no `places` named: any place");
    let inside = ambience(r#"id: "i", when: (places: ["forge", "house"]), beds: [(bank: "b")]"#);
    assert!(holds(&inside.when, &place) && !holds(&inside.when, &ctx));
}

#[test]
fn the_place_of_the_ears_is_the_told_space_or_the_space_of_the_zone() {
    let mut b = SoundBanks::seeded(1);
    b.add_data(prism_sound::SoundData::Space(space(r#"id: "wood", zones: ["undergrowth"]"#)));
    b.add_data(prism_sound::SoundData::Space(space(r#"id: "forge", enclosed: true, buildings: ["smithy"]"#)));
    let mut ctx = SoundContext::default();
    assert_eq!(place_of(&b, &ctx), "");
    ctx.tell("zone", "undergrowth").unwrap();
    assert_eq!(place_of(&b, &ctx), "wood");
    ctx.tell("space", "forge").unwrap();
    assert_eq!(place_of(&b, &ctx), "forge", "a space the game tells wins over the zone");
}

fn field() -> SpaceField {
    let f = SpaceField::default();
    f.set_spaces(
        [
            space(r#"id: "forge", enclosed: true, outside_db: -9.0, outside_cutoff_hz: 2400.0"#),
            space(r#"id: "house", enclosed: true, outside_db: -6.0, outside_cutoff_hz: 3000.0"#),
            space(r#"id: "meadow", zones: ["clearings"]"#),
        ]
        .iter(),
    );
    f
}

fn volumes(f: &SpaceField, list: &[(SoundVolume, Vec3, f32)]) {
    let owned: Vec<(SoundVolume, GlobalTransform)> = list.iter().map(|(v, at, yaw)| (v.clone(), GlobalTransform::from(Transform::from_translation(*at).with_rotation(Quat::from_rotation_y(*yaw))))).collect();
    f.set_volumes(owned.iter().map(|(v, t)| (v, t)));
}

#[test]
fn a_sound_inside_a_forge_is_held_back_in_the_street_and_not_inside_it() {
    let f = field();
    volumes(&f, &[(SoundVolume::new("forge", Vec2::new(4.0, 4.0), 6.0), Vec3::new(20.0, 0.0, 0.0), 0.0)]);
    let fire = Vec3::new(21.0, 1.0, 1.0);
    assert_eq!(f.space_at(fire), "forge");
    assert_eq!(f.space_at(Vec3::new(40.0, 1.0, 0.0)), "", "the open");
    assert_eq!(f.space_at(Vec3::new(21.0, 9.0, 1.0)), "", "above the roof");
    let outside = f.held_back("", fire);
    assert_eq!((outside.db, outside.hz), (-9.0, 2400.0));
    assert!(f.held_back("forge", fire).is_none(), "the hero is in the forge: nothing is in the way");
    assert!(f.held_back("", Vec3::new(40.0, 1.0, 0.0)).is_none(), "the open air holds nothing back");
}

#[test]
fn a_sound_from_the_street_heard_inside_a_forge_loses_the_wall_of_the_forge() {
    let f = field();
    volumes(&f, &[]);
    let heard = f.held_back("forge", Vec3::new(30.0, 1.0, 0.0));
    assert_eq!((heard.db, heard.hz), (-9.0, 2400.0));
    f.set_listener("forge");
    assert_eq!(f.listener(), "forge");
    assert_eq!(f.outside_of("forge").db, -9.0);
    assert!(f.outside_of("meadow").is_none(), "an open space holds nothing back");
}

#[test]
fn between_two_closed_places_the_losses_add_up_and_the_lower_cutoff_wins() {
    let f = field();
    volumes(&f, &[(SoundVolume::new("house", Vec2::new(3.0, 3.0), 5.0), Vec3::ZERO, 0.0)]);
    let heard = f.held_back("forge", Vec3::new(0.5, 1.0, 0.5));
    assert_eq!((heard.db, heard.hz), (-15.0, 2400.0));
}

#[test]
fn a_box_is_turned_with_its_entity() {
    let f = field();
    // 10 m long on x, 2 m wide on z, turned a quarter: it is long on z now
    volumes(&f, &[(SoundVolume::new("house", Vec2::new(5.0, 1.0), 4.0), Vec3::ZERO, std::f32::consts::FRAC_PI_2)]);
    assert_eq!(f.space_at(Vec3::new(0.0, 1.0, 4.0)), "house");
    assert_eq!(f.space_at(Vec3::new(4.0, 1.0, 0.0)), "");
}

#[test]
fn an_open_door_lets_half_of_the_wall_through() {
    let f = field();
    let mut door = SoundVolume::new("forge", Vec2::new(4.0, 4.0), 6.0);
    volumes(&f, &[(door.clone(), Vec3::ZERO, 0.0)]);
    let shut = f.held_back("", Vec3::new(0.0, 1.0, 0.0));
    door.open = 1.0;
    volumes(&f, &[(door, Vec3::ZERO, 0.0)]);
    let open = f.held_back("", Vec3::new(0.0, 1.0, 0.0));
    assert_eq!(shut.db, -9.0);
    assert!((open.db + 4.5).abs() < 1e-4, "half of the loss: {}", open.db);
    assert!(open.hz > shut.hz + 1000.0, "and the highs come through: {} Hz against {} Hz", open.hz, shut.hz);
}

#[test]
fn the_filter_target_gives_a_cutoff_in_hertz_from_its_curve() {
    let b = bank(r#"id: "amb.rain", variations: [(file: "audio/ambient/amb_rain.wav")], looping: true, params: [(name: "intensity", target: Filter, curve: [(0.0, 2600.0), (0.5, 5200.0), (1.0, 11000.0)])]"#);
    let rule = &b.params[0];
    assert_eq!(rule.target, ParamTarget::Filter);
    assert_eq!(rule.at(0.0), 2600.0);
    assert_eq!(rule.at(0.25), 3900.0);
    assert_eq!(rule.at(2.0), 11000.0, "held at the end");
}

#[test]
fn the_context_has_the_place_the_rain_and_the_depth() {
    let mut c = SoundContext::default();
    c.set("rain", "0.5").unwrap();
    c.set("depth", "0.8").unwrap();
    c.set("place", "mine").unwrap();
    assert_eq!((c.get("rain").as_str(), c.get("depth").as_str(), c.get("place").as_str()), ("0.50", "0.80", "mine"));
    assert_eq!((c.number("rain"), c.number("depth")), (0.5, 0.8));
    assert!(c.set("depth", "deep").unwrap_err().contains("not a number"));
}

fn banks() -> SoundBanks {
    let mut b = SoundBanks::seeded(3);
    for t in [
        r#"id: "bed", variations: [(file: "a.wav")], looping: true, params: [(name: "intensity", curve: [(0.0, 0.0)])]"#,
        r#"id: "flat", variations: [(file: "a.wav")]"#,
        r#"id: "spot", variations: [(file: "a.wav")]"#,
    ] {
        b.add(bank(t));
    }
    b.add_data(prism_sound::SoundData::Space(space(r#"id: "forge", enclosed: true, buildings: ["smithy"], zones: ["z"]"#)));
    b
}

#[test]
fn the_check_finds_what_an_ambience_names_wrongly() {
    let mut b = banks();
    b.add_data(prism_sound::SoundData::Ambience(ambience(
        r#"id: "a", when: (places: ["nowhere"]), beds: [(bank: "ghost"), (bank: "flat"), (bank: "bed", drive: [("nope", "rain"), ("intensity", "mood")])], spots: [(bank: "bed"), (bank: "ghost2")]"#,
    )));
    let problems = b.problems(&|_| true);
    for want in ["the place `nowhere` is no space", "no bank `ghost` for its bed", "`flat` is not a loop", "no parameter `nope`", "`mood` is no fact", "`bed` is a loop", "no bank `ghost2` for its spot"] {
        assert!(problems.iter().any(|p| p.contains(want)), "`{want}` is not in {problems:?}");
    }
    assert_eq!(problems.len(), 7, "{problems:?}");
}

#[test]
fn a_good_ambience_and_a_zone_in_one_space_pass_the_check() {
    let mut b = banks();
    b.add_data(prism_sound::SoundData::Ambience(ambience(r#"id: "ok", when: (places: ["forge"]), beds: [(bank: "bed", drive: [("intensity", "rain")])], spots: [(bank: "spot")]"#)));
    assert_eq!(b.problems(&|_| true), Vec::<String>::new());
}

#[test]
fn a_zone_or_a_building_in_two_spaces_is_found() {
    let mut b = banks();
    b.add_data(prism_sound::SoundData::Space(space(r#"id: "house", buildings: ["smithy"], zones: ["z"]"#)));
    let problems = b.problems(&|_| true);
    assert!(problems.iter().any(|p| p.contains("zone `z` is in two spaces")), "{problems:?}");
    assert!(problems.iter().any(|p| p.contains("building `smithy` is in two spaces")), "{problems:?}");
}
