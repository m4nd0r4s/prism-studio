//! The step director without an engine: which banks a footfall plays, how it is asked, how loud the body is.
use bevy::prelude::*;
use prism_sound::data::*;
use prism_sound::steps::{action_gaits, footfall, Footfall, Gait, Stepper};
use prism_sound::{SoundBanks, SoundContext};

fn wrap(kind: &str, text: &str) -> String {
    format!("(version: 1, type: \"{kind}\", values: ({text}))")
}

fn bank(id: &str) -> SoundBank {
    read_bank(&wrap("SoundBank", &format!(r#"id: "{id}", variations: [(file: "audio/x.wav")]"#))).unwrap()
}

fn world() -> SoundBanks {
    let mut b = SoundBanks::seeded(3);
    for id in [
        "step.stone", "run.stone", "land.stone", "drag.stone", "step.stone_wet", "step.mud", "run.mud", "land.mud", "drag.mud", "step.grass", "run.grass", "land.grass", "drag.grass", "gear.cloth",
        "gear.plate", "gear.mail", "gear.bag", "gear.belt", "creature.boar.step",
    ] {
        b.add(bank(id));
    }
    let surface = |text: &str| read_surface(&wrap("Surface", text)).unwrap();
    for s in [
        r#"id: "stone", matter: "stone", step: "step.stone", run: "run.stone", land: "land.stone", drag: "drag.stone", wet_step: "step.stone_wet", noise: 1.0"#,
        r#"id: "mud", matter: "clay", step: "step.mud", run: "run.mud", land: "land.mud", drag: "drag.mud", feature: "mud", noise: 0.55"#,
        r#"id: "grass", matter: "compost", step: "step.grass", run: "run.grass", land: "land.grass", drag: "drag.grass", noise: 0.45"#,
        r#"id: "water", matter: "", step: "step.mud", feature: "water", noise: 0.9"#,
        r#"id: "default", matter: "dust", step: "step.grass", run: "run.grass", land: "land.grass", drag: "drag.grass", noise: 0.75"#,
    ] {
        let s = surface(s);
        b.surfaces.insert(s.id.clone(), s);
    }
    for f in [
        r#"id: "bare", hard: 0.08, gain_db: -4.0, muffle: 0.35, quiet: 0.25"#,
        r#"id: "leather", hard: 0.5"#,
        r#"id: "iron", hard: 1.0, gain_db: 3.0"#,
        r#"id: "felt", hard: 0.15, gain_db: -2.0, muffle: 0.5, quiet: 0.45"#,
    ] {
        let f = read_footwear(&wrap("Footwear", f)).unwrap();
        b.footwear.insert(f.id.clone(), f);
    }
    for (id, floor) in [("street", "stone"), ("meadow", "grass")] {
        let mut s = read_space(&wrap("Space", &format!(r#"id: "{id}""#))).unwrap();
        s.floor = floor.into();
        b.spaces.insert(id.into(), s);
    }
    b
}

fn on(ground: &str) -> SoundContext {
    SoundContext { surface: ground.into(), ..SoundContext::default() }
}

fn banks_of(f: &Footfall) -> Vec<&str> {
    f.banks.iter().map(|(b, _)| b.as_str()).collect()
}

fn param(f: &Footfall, bank: &str, name: &str) -> f32 {
    f.banks.iter().find(|(b, _)| b == bank).and_then(|(_, p)| p.params.iter().find(|(n, _)| n == name)).map_or(f32::NAN, |(_, v)| *v)
}

fn volume(f: &Footfall, bank: &str) -> f32 {
    f.banks.iter().find(|(b, _)| b == bank).map_or(f32::NAN, |(_, p)| p.volume)
}

fn step(b: &SoundBanks, ctx: &SoundContext, who: &Stepper, gait: Gait, speed: f32) -> Footfall {
    footfall(b, ctx, who, gait, speed, Vec3::ZERO).unwrap()
}

#[test]
fn the_ground_is_a_feature_of_the_map_first_and_the_floor_of_the_place_after() {
    let b = world();
    assert_eq!(b.ground("street", &[]).unwrap().id, "stone");
    assert_eq!(b.ground("meadow", &[]).unwrap().id, "grass");
    assert_eq!(b.ground("meadow", &["mud"]).unwrap().id, "mud", "a painted feature wins over the floor");
    assert_eq!(b.ground("street", &["water", "mud"]).unwrap().id, "water", "the first feature that has a surface wins");
    assert_eq!(b.ground("street", &["lume"]).unwrap().id, "stone", "a feature with no surface is passed over");
    assert!(b.ground("nowhere", &[]).is_none());
}

#[test]
fn the_footwear_is_found_by_its_id_or_by_the_material_of_the_item() {
    let b = world();
    assert_eq!(b.footwear_of("iron").unwrap().id, "iron");
    assert_eq!(b.footwear_of("felt").unwrap().id, "felt");
    assert!(b.footwear_of("sandals").is_none());
}

#[test]
fn a_run_plays_the_run_bank_and_is_louder_than_a_walk() {
    let b = world();
    let who = Stepper::hero();
    let walk = step(&b, &on("stone"), &who, Gait::Step, 3.2);
    let run = step(&b, &on("stone"), &who, Gait::Run, 6.2);
    assert_eq!(banks_of(&walk)[0], "step.stone");
    assert_eq!(banks_of(&run)[0], "run.stone");
    assert!(param(&run, "run.stone", "pace") > param(&walk, "step.stone", "pace"), "the pace the banks read grows with the speed");
    assert!(run.noise > walk.noise);
    assert_eq!(banks_of(&step(&b, &on("stone"), &who, Gait::Land, 3.0))[0], "land.stone");
    assert_eq!(banks_of(&step(&b, &on("stone"), &who, Gait::Drag, 3.0))[0], "drag.stone");
}

#[test]
fn wet_ground_plays_the_wet_bank_only_where_there_is_one() {
    let b = world();
    let who = Stepper::hero();
    let dry = SoundContext { wet: 0.2, ..on("stone") };
    let wet = SoundContext { wet: 0.8, ..on("stone") };
    assert_eq!(banks_of(&step(&b, &dry, &who, Gait::Step, 3.2))[0], "step.stone");
    assert_eq!(banks_of(&step(&b, &wet, &who, Gait::Step, 3.2))[0], "step.stone_wet");
    assert_eq!(banks_of(&step(&b, &SoundContext { wet: 0.8, ..on("grass") }, &who, Gait::Step, 3.2))[0], "step.grass", "no wet bank: the dry one");
    assert!(step(&b, &wet, &who, Gait::Step, 3.2).noise > step(&b, &dry, &who, Gait::Step, 3.2).noise);
}

#[test]
fn an_unknown_ground_falls_back_to_the_default_surface() {
    let b = world();
    assert_eq!(step(&b, &on("lava"), &Stepper::hero(), Gait::Step, 3.2).ground, "default");
    assert_eq!(step(&b, &SoundContext::default(), &Stepper::hero(), Gait::Step, 3.2).ground, "default", "no ground told yet");
}

#[test]
fn what_is_on_the_feet_changes_the_level_and_the_noise() {
    let b = world();
    let ctx = on("stone");
    let mut who = Stepper::hero();
    let mut at = |sole: &str| {
        who.outfit.sole = sole.into();
        step(&b, &ctx, &who, Gait::Step, 3.2)
    };
    let (bare, leather, iron, felt) = (at(""), at("leather"), at("iron"), at("felt"));
    assert!(volume(&iron, "step.stone") > volume(&leather, "step.stone"));
    assert!(volume(&leather, "step.stone") > volume(&bare, "step.stone"));
    assert!(volume(&felt, "step.stone") < volume(&bare, "step.stone"));
    assert!(iron.noise > leather.noise && leather.noise > bare.noise && bare.noise > felt.noise);
    assert!(param(&iron, "step.stone", "hard") > param(&leather, "step.stone", "hard"));
    assert!(param(&felt, "step.stone", "muffled") > 0.0);
}

#[test]
fn plates_mail_and_the_bag_add_their_layers_and_their_noise() {
    let b = world();
    let ctx = on("stone");
    let mut who = Stepper::hero();
    who.outfit.sole = "leather".into();
    let plain = step(&b, &ctx, &who, Gait::Step, 3.2);
    assert_eq!(banks_of(&plain), vec!["step.stone"]);
    who.outfit.plate = 1.0;
    who.outfit.mail = 0.8;
    who.outfit.bag = 0.7;
    who.outfit.belt = 0.6;
    who.outfit.cloth = 0.5;
    let loaded = step(&b, &ctx, &who, Gait::Step, 3.2);
    for gear in ["gear.plate", "gear.mail", "gear.bag", "gear.belt", "gear.cloth"] {
        assert!(banks_of(&loaded).contains(&gear), "{gear} is played");
    }
    assert!(param(&loaded, "gear.plate", "level") > 0.5);
    assert!(loaded.noise > plain.noise * 1.4, "metal and load are heard");
    assert!(param(&loaded, "step.stone", "weight") > param(&plain, "step.stone", "weight"), "the ground bank reads the load as weight");
    let run = step(&b, &ctx, &who, Gait::Run, 6.2);
    assert!(param(&run, "gear.bag", "level") > param(&loaded, "gear.bag", "level"), "the gear is louder at a run");
    who.outfit = Default::default();
    assert_eq!(banks_of(&step(&b, &ctx, &who, Gait::Step, 3.2)), vec!["step.stone"], "nothing worn plays nothing");
}

#[test]
fn the_bag_scales_with_the_load() {
    let b = world();
    let ctx = on("stone");
    let mut who = Stepper::hero();
    let mut level = |bag: f32| {
        who.outfit.bag = bag;
        let f = step(&b, &ctx, &who, Gait::Step, 3.2);
        let l = param(&f, "gear.bag", "level");
        if l.is_nan() { 0.0 } else { l }
    };
    assert_eq!(level(0.0), 0.0, "an empty bag is silent");
    assert!(level(0.3) < level(0.9));
}

#[test]
fn a_person_of_the_crowd_stands_on_its_own_ground_and_is_quieter_than_the_hero() {
    let b = world();
    let mut person = Stepper::person();
    person.ground = "grass".into();
    let f = step(&b, &on("stone"), &person, Gait::Step, 3.2);
    assert_eq!(f.ground, "grass", "the person ignores the context's ground");
    let mut hero = Stepper::hero();
    hero.outfit = person.outfit.clone();
    let loud = step(&b, &on("grass"), &hero, Gait::Step, 3.2);
    assert!(volume(&f, "step.grass") < volume(&loud, "step.grass"));
}

#[test]
fn a_held_ground_beats_what_the_context_says_until_it_is_let_go() {
    let b = world();
    let mut who = Stepper::hero();
    who.tell("ground", "mud").unwrap();
    assert_eq!(step(&b, &on("stone"), &who, Gait::Step, 3.2).ground, "mud");
    who.tell("ground", "auto").unwrap();
    assert_eq!(step(&b, &on("stone"), &who, Gait::Step, 3.2).ground, "stone");
    assert!(who.tell("sole", "iron").is_ok() && who.outfit.sole == "iron");
    assert!(who.tell("plate", "lots").is_err() && who.tell("nothing", "1").is_err());
}

#[test]
fn a_beast_steps_by_its_own_bank_and_the_ground_and_heavier_with_its_grade() {
    let b = world();
    let mut boar = Stepper::beast("boar", 1.6, 0.45, 0.45);
    boar.ground = "grass".into();
    let ctx = SoundContext::default();
    let low = step(&b, &ctx, &boar, Gait::Step, 3.0);
    assert_eq!(banks_of(&low), vec!["creature.boar.step", "step.grass"]);
    boar.set_grade(1.0);
    assert!((boar.weight - 0.9).abs() < 1e-5);
    let high = step(&b, &ctx, &boar, Gait::Step, 3.0);
    assert!(param(&high, "creature.boar.step", "weight") > param(&low, "creature.boar.step", "weight"));
    assert!(high.noise > low.noise, "a higher grade is heavier on the ground");
    boar.voice = "unknown".into();
    assert_eq!(banks_of(&step(&b, &ctx, &boar, Gait::Step, 3.0)), vec!["step.grass"], "a voice without a bank still steps on the ground");
}

#[test]
fn the_noise_is_a_number_a_creature_could_read() {
    let b = world();
    let ctx = on("stone");
    let mut who = Stepper::hero();
    who.outfit.sole = "leather".into();
    let n = |who: &Stepper, gait, speed| step(&b, &ctx, who, gait, speed).noise;
    let walk = n(&who, Gait::Step, 3.2);
    assert!(walk > 0.0 && walk <= 2.0);
    assert!(n(&who, Gait::Step, 0.5) < walk, "slow is quieter");
    assert!(n(&who, Gait::Land, 3.2) > walk, "landing is louder than a step");
    let mut soft = Stepper::hero();
    soft.outfit.sole = "felt".into();
    assert!(n(&soft, Gait::Step, 3.2) < walk * 0.7, "soft soles sneak");
    let mut mud = Stepper::hero();
    mud.tell("ground", "mud").unwrap();
    assert!(n(&mud, Gait::Step, 3.2) < walk, "mud is quieter than stone");
    let mut clad = Stepper::hero();
    clad.outfit.plate = 1.0;
    clad.weight = 1.0;
    assert!(n(&clad, Gait::Land, 6.5) <= 2.0, "clamped");
}

#[test]
fn a_roll_scrapes_and_lands_and_a_jump_pushes_and_lands() {
    assert_eq!(action_gaits("Roll"), (Some(Gait::Drag), Some(Gait::Land)));
    assert_eq!(action_gaits("Slide_Start"), (Some(Gait::Drag), None));
    assert_eq!(action_gaits("SlideExit"), (Some(Gait::Land), None));
    assert_eq!(action_gaits("JumpStart"), (Some(Gait::Run), None));
    assert_eq!(action_gaits("JumpLand"), (Some(Gait::Land), None));
    assert_eq!(action_gaits("Idle"), (None, None));
}
