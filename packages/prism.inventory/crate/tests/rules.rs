use prism_inventory::{Action, Added, Inventory, ItemDef, Meta, Place, Strap, Worn, cells, extent, read};

fn def(text: &str) -> ItemDef {
    read(&format!("( version: 1, type: \"Item\", values: ( {text} ) )")).unwrap()
}

fn bag() -> Inventory {
    let mut b = Inventory::default();
    for d in [
        def("name: \"Salt\", shape: \"X\", weight: 0.2, stack: 5, hip: 1, belt: 1"),
        def("name: \"Long thing\", shape: \"XXXX\", weight: 1.0"),
        def("name: \"Bulk\", shape: \"XX/XX\", weight: 2.0, flags: [\"hard\"]"),
        def("name: \"Knife\", shape: \"XX\", weight: 0.3, flags: [\"cuts\", \"bare\"]"),
        def("name: \"Hide roll\", kind: \"hide\", shape: \"XXX\", weight: 1.2, back: 2, hands: 2, wear_minute: 60.0"),
        def("name: \"Anvil\", shape: \"X\", weight: 30.0"),
        def("name: \"material\", shape: \"X\", weight: 0.1"),
        def("name: \"Hat\", shape: \"XX\", weight: 0.2, wear: \"head\""),
        def("name: \"Hood\", shape: \"XX\", weight: 0.2, wear: \"head\""),
        def("name: \"Bread\", kind: \"food\", shape: \"XX\", weight: 0.3, stack: 3, belt: 1"),
        def("name: \"Sword\", kind: \"weapon\", shape: \"XXXX\", weight: 1.0, belt: 2, back: 2, durability: 4.0, flags: [\"cuts\", \"bare\"]"),
        def("name: \"Jerkin\", kind: \"armour\", shape: \"XXX/XXX\", weight: 2.0, wear: \"chest\", defense: 0.2, durability: 10.0"),
        def("name: \"Belt\", kind: \"belt\", shape: \"XXX\", weight: 0.4, wear: \"waist\", belt_slots: 3, durability: 50.0"),
        def("name: \"Waterskin\", kind: \"food\", tags: [\"drink\"], shape: \"X/X\", weight: 0.6, belt: 1, charges: 3"),
    ] {
        b.defs.insert(d.name.clone(), d);
    }
    b.ready = true;
    b
}

#[test]
fn shapes_turn_and_sit_in_the_corner() {
    assert_eq!(extent(&cells("XX/X.", 0)), (2, 2));
    assert_eq!(extent(&cells("XXXX", 1)), (1, 4));
    assert!(cells("XXXX", 1).iter().all(|&(x, y)| x == 0 && (0..4).contains(&y)));
    assert_eq!(cells("XX/X.", 2).len(), 3);
}

#[test]
fn what_does_not_fit_lies_on_the_ground_round_the_hero() {
    let mut b = bag();
    b.hero = (10.0, 5.0);
    for _ in 0..6 {
        assert_eq!(b.add("Bulk"), Added::Pack);
    }
    // the pack is 6x4: six 2x2 pieces fill 24 cells
    let straps = b.add("Bulk");
    assert_eq!(straps, Added::Ground);
    let Place::Ground(x, z) = b.pieces.last().unwrap().place else { panic!() };
    assert!((x - 10.0).hypot(z - 5.0) < 2.0);
}

#[test]
fn salt_stacks_and_is_taken_one_at_a_time() {
    let mut b = bag();
    for _ in 0..3 {
        b.add("Salt");
    }
    assert_eq!(b.pieces.len(), 1);
    assert_eq!(b.count("Salt"), 3);
    assert!(b.take("Salt"));
    assert_eq!(b.count("Salt"), 2);
    assert!(!b.take("Pepper"));
}

#[test]
fn a_bare_blade_is_refused_by_the_pack_and_the_hide_and_the_reason_is_told() {
    let mut b = bag();
    b.add("Knife");
    let why = b.can_place(0, Place::Pack(0, 0), 0).unwrap_err();
    assert!(why.contains("cut the pack"));
    b.pieces.push(prism_inventory::Piece::new("Hide roll", Place::Pack(0, 3)));
    b.laid = true;
    assert!(b.can_place(0, Place::Hide(0, 0), 0).unwrap_err().contains("cut the hide"));
}

#[test]
fn the_hide_takes_short_things_and_not_long_ones() {
    let mut b = bag();
    b.add("Hide roll");
    let h = b.hide_index().unwrap();
    b.add("Long thing");
    b.add("Salt");
    let (long, salt) = (1, 2);
    assert!(b.can_place(salt, Place::Hide(0, 0), 0).unwrap_err().contains("rolled"));
    b.lay_hide((3.0, 3.0)).unwrap();
    assert!(b.can_place(long, Place::Hide(0, 0), 0).unwrap_err().contains("Too long"));
    assert!(b.can_place(salt, Place::Hide(0, 0), 0).is_ok());
    assert!(b.can_place(h, Place::Pack(0, 0), 0).unwrap_err().contains("Roll"));
    b.put(salt, Place::Hide(0, 0), 0);
    b.hero = (3.0, 4.0);
    assert_eq!(b.count("Salt"), 1);
    b.hero = (30.0, 4.0);
    assert_eq!(b.count("Salt"), 0, "too far from the hide to reach it");
    assert!(b.roll_hide().is_err());
}

#[test]
fn straps_have_slots_and_the_access_time_depends_on_where() {
    let mut b = bag();
    b.add("Salt");
    assert!(b.can_place(0, Place::Strap(Strap::Hip, 0), 0).is_ok());
    assert!(b.can_place(0, Place::Strap(Strap::Back, 0), 0).unwrap_err().contains("does not hang"));
    b.put(0, Place::Strap(Strap::Hip, 0), 0);
    assert_eq!(b.access(0), 0.5);
    b.add("Hide roll");
    assert!((b.access(1) - 2.3).abs() < 1e-4, "the pack takes longer the more it holds");
    assert!(b.can_place(1, Place::Strap(Strap::Back, 1), 0).is_err());
    assert!(b.can_place(1, Place::Strap(Strap::Back, 0), 0).is_ok());
    assert!(b.can_place(1, Place::Strap(Strap::Hands, 0), 0).is_ok());
}

#[test]
fn weight_slows_the_walk() {
    let mut b = bag();
    assert_eq!(b.speed(), 1.0);
    b.add("Anvil");
    assert!(b.speed() < 1.0 && b.speed() > 0.0);
    b.add("Anvil");
    assert_eq!(b.speed(), 0.0);
}

#[test]
fn the_bag_survives_a_save_and_the_first_list_gives_items() {
    let mut b = bag();
    b.give_list("Salt=3;Moss Boar hide=1");
    b.add("Hide roll");
    b.lay_hide((1.5, -2.0)).unwrap();
    let text = b.dump();
    let mut again = bag();
    again.restore(&text);
    assert_eq!(again.dump(), text);
    assert!(again.laid);
    assert_eq!(again.count("Salt"), 3);
}

#[test]
fn a_save_waits_for_the_data() {
    let mut b = Inventory::default();
    b.restore("Salt=2");
    assert!(b.pieces.is_empty());
    b.defs.insert("Salt".into(), def("name: \"Salt\", stack: 5"));
    b.ready = true;
    b.settle();
    assert_eq!(b.count("Salt"), 2);
}

#[test]
fn a_hide_that_wears_out_spills_what_it_held() {
    let mut b = bag();
    b.add("Hide roll");
    b.add("Salt");
    b.hero = (0.0, 0.0);
    b.lay_hide((0.5, 0.5)).unwrap();
    b.put(1, Place::Hide(0, 0), 0);
    let broke = b.tick(61.0);
    assert_eq!(broke, vec!["Hide roll".to_string()]);
    assert!(!b.laid);
    assert_eq!(b.pieces.len(), 1);
    assert!(matches!(b.pieces[0].place, Place::Ground(..)));
}

#[test]
fn unknown_names_are_a_generic_material_and_a_state_word_is_ignored() {
    let b = bag();
    assert_eq!(b.def("Burnt Salt").weight, 0.2);
    assert_eq!(b.def("Moss Boar tusk").weight, 0.1);
}

#[test]
fn nothing_is_written_before_a_save_was_read() {
    let mut b = bag();
    assert!(!b.take_changed(), "the bag of a game that has not read its save yet is not the player's");
    b.restore("Salt=2");
    assert!(b.take_changed());
    assert!(!b.take_changed());
    b.add("Salt");
    assert!(b.take_changed());
}

#[test]
fn worn_things_go_where_they_are_worn_one_in_each_place_and_survive_a_save() {
    let mut b = bag();
    b.add("Hat");
    b.add("Hood");
    b.add("Salt");
    let (hat, hood, salt) = (0, 1, 2);
    assert!(b.can_place(salt, Place::Worn(Worn::Head), 0).is_err());
    assert!(b.can_place(hat, Place::Worn(Worn::Legs), 0).unwrap_err().contains("head"));
    b.put(hat, Place::Worn(Worn::Head), 0);
    assert!(b.carried(hat));
    assert!(b.can_place(hood, Place::Worn(Worn::Head), 0).unwrap_err().contains("already"));
    assert!(b.access(hat) > 0.0);
    assert_eq!(b.on("head"), "Hat");
    assert_eq!(b.on("legs"), "");
    let text = b.dump();
    let mut again = bag();
    again.restore(&text);
    assert_eq!(again.pieces[hat].place, Place::Worn(Worn::Head));
}

fn made(maker: &str) -> Meta {
    let mut m = Meta::default();
    m.set("maker", maker);
    m.set("when", "Day 12");
    m.set("place", "Casca");
    m.set("grade", "Fine");
    m.set("material", "hide@moss boar you hunted");
    m.set("note", "first blood; a boar");
    m
}

#[test]
fn a_made_piece_is_one_of_a_kind_and_never_stacks() {
    let mut b = bag();
    b.add("Bread");
    b.add("Bread");
    assert_eq!(b.pieces.len(), 1);
    let (_, uid) = b.add_unique("Bread", made("Aldo"));
    assert_eq!(b.pieces.len(), 2);
    assert!(b.find(uid).is_some());
    let (a, c) = (0, 1);
    assert!(!b.can_stack(a, c) && !b.can_stack(c, a));
    // a third plain one still stacks on the plain pile
    b.add("Bread");
    assert_eq!(b.pieces[0].count, 3);
}

#[test]
fn the_meta_survives_a_save_even_with_hard_characters() {
    let mut b = bag();
    let mut m = made("Aldo; the | smith ^ = %");
    m.set("title", "Boar@biter");
    m.set("seal", "spiral");
    m.set("durability", "30");
    let (_, uid) = b.add_unique("Sword", m.clone());
    let i = b.find(uid).unwrap();
    b.pieces[i].wear = 0.25;
    let text = b.dump();
    let mut c = bag();
    c.restore(&text);
    let j = c.pieces.iter().position(|p| p.name == "Sword").unwrap();
    assert_eq!(c.pieces[j].meta.as_ref().unwrap(), &m);
    assert!((c.pieces[j].wear - 0.25).abs() < 0.01);
    assert_eq!(c.pieces[j].shown(), "Boar@biter");
    assert_ne!(c.pieces[j].uid, 0);
}

#[test]
fn an_old_save_without_the_meta_still_reads() {
    let mut b = bag();
    b.restore("Bread|2|0|P0,0|0.100");
    assert_eq!(b.count("Bread"), 2);
    assert!(b.pieces[0].meta.is_none() && !b.pieces[0].broken);
}

#[test]
fn a_belt_gives_quick_slots_and_cannot_be_taken_off_with_them_full() {
    let mut b = bag();
    assert_eq!(b.belt_slots(), 1);
    b.add("Bread");
    b.add("Salt");
    // one slot without a belt
    let bread = b.pieces.iter().position(|p| p.name == "Bread").unwrap();
    let salt = b.pieces.iter().position(|p| p.name == "Salt").unwrap();
    assert!(b.to_belt(bread).is_ok());
    assert!(b.to_belt(salt).is_err());
    let (_, belt) = b.add_unique("Belt", Meta::default());
    let belt = b.find(belt).unwrap();
    b.equip(belt).unwrap();
    assert_eq!(b.belt_slots(), 3);
    let salt = b.pieces.iter().position(|p| p.name == "Salt").unwrap();
    assert_eq!(b.to_belt(salt), Ok(Place::Strap(Strap::Belt, 1)));
    assert_eq!(b.belt_piece(0), b.pieces.iter().position(|p| p.name == "Bread"));
    // the belt stays on while slots 1 and 2 hold something
    let belt = b.pieces.iter().position(|p| p.name == "Belt").unwrap();
    assert!(b.can_place(belt, Place::Pack(0, 0), 0).is_err());
    let salt = b.pieces.iter().position(|p| p.name == "Salt").unwrap();
    b.put(salt, Place::Pack(5, 3), 0);
    let belt = b.pieces.iter().position(|p| p.name == "Belt").unwrap();
    assert!(b.unequip(belt).is_ok());
    assert_eq!(b.belt_slots(), 1);
}

#[test]
fn armour_keeps_a_share_of_the_blow_and_wears_until_it_breaks() {
    let mut b = bag();
    b.add("Jerkin");
    let i = b.pieces.iter().position(|p| p.name == "Jerkin").unwrap();
    assert_eq!(b.defense(), 0.0);
    assert!(matches!(b.equip(i), Ok(Place::Worn(Worn::Chest))));
    assert!((b.defense() - 0.2).abs() < 1e-6);
    let mut broke = None;
    for _ in 0..20 {
        broke = broke.or(b.armour_hit(8.0));
    }
    assert_eq!(broke.as_deref(), Some("Jerkin"));
    let i = b.pieces.iter().position(|p| p.name == "Jerkin").unwrap();
    assert!(b.pieces[i].broken);
    assert_eq!(b.defense(), 0.0);
    // it stays, broken: it cannot be put on again, but it can be taken off and inspected
    assert!(b.actions(i).contains(&Action::Unequip) && !b.actions(i).contains(&Action::Equip));
    assert!(b.inspect(i).iter().any(|l| l.starts_with("Broken")));
}

#[test]
fn a_weapon_in_the_hands_wears_by_the_hit_and_breaks_at_zero() {
    let mut b = bag();
    b.add("Sword");
    let i = b.pieces.iter().position(|p| p.name == "Sword").unwrap();
    assert!(b.wield_hit(1.0).is_none(), "a weapon on the belt does not wear by hits");
    b.equip(i).unwrap();
    assert!(matches!(b.pieces[i].place, Place::Strap(Strap::Hands, _)));
    assert_eq!(b.condition(i), Some((4.0, 4.0)));
    assert!(!b.wield_broken());
    assert!(b.wield_hit(1.0).is_none());
    assert_eq!(b.condition(i), Some((3.0, 4.0)));
    b.wield_hit(1.0);
    b.wield_hit(1.0);
    assert_eq!(b.wield_hit(1.0).as_deref(), Some("Sword"));
    assert!(b.pieces[i].broken);
    assert!(b.wield_broken(), "the broken blade still hangs in the hands");
    assert!(b.wield_hit(1.0).is_none());
    assert!(b.tick(10_000.0).is_empty(), "a broken piece does not wear any more");
}

#[test]
fn charges_are_portions_and_the_last_one_ends_the_piece() {
    let mut b = bag();
    b.add("Waterskin");
    b.add("Waterskin");
    assert_eq!(b.pieces.len(), 2, "pieces with charges never stack");
    assert_eq!(b.pieces[0].meta.as_ref().unwrap().charges, 3);
    assert!(!b.consume(0));
    assert!(!b.consume(0));
    assert_eq!(b.pieces[0].meta.as_ref().unwrap().charges, 1);
    assert!(b.consume(0));
    assert_eq!(b.pieces.len(), 1);
}

#[test]
fn the_menu_follows_the_kind() {
    let mut b = bag();
    b.add("Bread");
    b.add("Sword");
    b.add("Hat");
    b.add("Waterskin");
    let acts = |b: &Inventory, n: &str| b.actions(b.pieces.iter().position(|p| p.name == n).unwrap());
    assert_eq!(acts(&b, "Bread"), vec![Action::Eat, Action::Belt, Action::Drop, Action::Inspect]);
    assert!(acts(&b, "Waterskin").contains(&Action::Drink));
    assert!(acts(&b, "Sword").contains(&Action::Equip) && acts(&b, "Sword").contains(&Action::Belt));
    assert!(acts(&b, "Hat").contains(&Action::Equip) && !acts(&b, "Hat").contains(&Action::Belt));
    let i = b.pieces.iter().position(|p| p.name == "Hat").unwrap();
    b.equip(i).unwrap();
    assert!(acts(&b, "Hat").contains(&Action::Unequip) && !acts(&b, "Hat").contains(&Action::Equip));
}

#[test]
fn equipping_over_something_swaps_it_into_the_pack() {
    let mut b = bag();
    b.add("Hat");
    b.add("Hood");
    let hat = b.pieces.iter().position(|p| p.name == "Hat").unwrap();
    b.equip(hat).unwrap();
    let hood = b.pieces.iter().position(|p| p.name == "Hood").unwrap();
    b.equip(hood).unwrap();
    let hat = b.pieces.iter().position(|p| p.name == "Hat").unwrap();
    assert!(matches!(b.pieces[hat].place, Place::Pack(..)));
    assert_eq!(b.on("head"), "Hood");
}

#[test]
fn what_lies_on_the_ground_can_be_picked_up_without_the_bag_open() {
    let mut b = bag();
    b.hero = (3.0, 3.0);
    let uid = b.lay("Bread", Some(made("Baker")), (3.5, 3.0));
    b.lay("Bread", None, (9.0, 9.0));
    let near = b.ground_near(2.0).unwrap();
    assert_eq!(b.pieces[near].uid, uid);
    assert!(b.actions(near).contains(&Action::PickUp));
    assert!(matches!(b.pick_up(near), Ok(Added::Pack)));
    assert!(matches!(b.pieces[near].place, Place::Pack(..)));
    assert_eq!(b.ground_near(2.0), None);
}

#[test]
fn inspect_tells_who_made_it_of_what_and_how_worn() {
    let mut b = bag();
    let mut m = made("Aldo");
    m.set("title", "Boarbiter");
    m.set("durability", "40");
    let (_, uid) = b.add_unique("Sword", m);
    let i = b.find(uid).unwrap();
    b.pieces[i].wear = 0.25;
    let text = b.inspect(i).join("\n");
    for want in ["\"Boarbiter\" (Sword)", "Fine weapon", "Made by Aldo, Day 12 in Casca", "Of hide: moss boar you hunted", "Condition 30/40", "first blood; a boar"] {
        assert!(text.contains(want), "{want} not in {text}");
    }
}

#[test]
fn parts_and_measures_survive_a_save_and_a_made_piece_weighs_what_was_measured() {
    let mut b = bag();
    let mut meta = made("Ilda");
    meta.set("part", "blade=iron");
    meta.set("part", "grip=hide");
    meta.set("part", "blade=bronze");
    meta.set("measure", "length=0.95");
    meta.set("measure", "weight=1.35");
    assert_eq!(meta.part("blade"), "bronze");
    assert_eq!(meta.parts.len(), 2);
    assert_eq!(meta.measure("length"), 0.95);
    assert_eq!(meta.measure("nothing"), 0.0);
    assert!(!meta.set("measure", "length"));
    let (_, uid) = b.add_unique("Sword", meta);
    let idx = b.find(uid).unwrap();
    assert!((b.kg(idx) - 1.35).abs() < 1e-6);
    let text = b.dump();
    let mut again = bag();
    again.restore(&text);
    let idx = again.find(uid).or_else(|| again.pieces.iter().position(|p| p.name == "Sword")).unwrap();
    let meta = again.pieces[idx].meta.clone().unwrap();
    assert_eq!(meta.part("grip"), "hide");
    assert_eq!(meta.part("blade"), "bronze");
    assert_eq!(meta.measure("weight"), 1.35);
    assert_eq!(meta.get("measure:length"), "0.95");
    let card = again.inspect(idx);
    assert!(card.iter().any(|l| l.contains("blade: bronze")), "{card:?}");
    assert!(card.iter().any(|l| l.contains("length 95 cm")), "{card:?}");
}

#[test]
fn the_weapon_in_the_hands_is_found_even_when_it_is_broken() {
    let mut b = bag();
    let (_, uid) = b.add_unique("Sword", Meta::default());
    assert!(b.wielded().is_none());
    let idx = b.find(uid).unwrap();
    b.equip(idx).unwrap();
    assert_eq!(b.wielded(), Some(idx));
    b.pieces[idx].broken = true;
    assert_eq!(b.wielded(), Some(idx));
}

#[test]
fn drawing_a_weapon_puts_the_one_in_the_hands_away() {
    let mut b = bag();
    let pike = def("name: \"Pike\", kind: \"weapon\", shape: \"XXXXX\", weight: 1.5, hands: 2, back: 2");
    b.defs.insert(pike.name.clone(), pike);
    let (_, first) = b.add_unique("Pike", Meta::default());
    let (_, second) = b.add_unique("Sword", Meta::default());
    let (i, j) = (b.find(first).unwrap(), b.find(second).unwrap());
    b.equip(i).unwrap();
    b.equip(j).unwrap();
    assert!(matches!(b.pieces[b.find(second).unwrap()].place, Place::Strap(Strap::Hands, _)));
    assert!(!matches!(b.pieces[b.find(first).unwrap()].place, Place::Strap(Strap::Hands, _)));
}

#[test]
fn a_piece_worn_is_found_by_its_place_and_an_engraved_seal_tells_its_light() {
    let mut b = bag();
    let (_, jerkin) = b.add_unique("Jerkin", Meta::default());
    let i = b.find(jerkin).unwrap();
    b.equip(i).unwrap();
    assert_eq!(b.uid_on("chest"), i64::from(jerkin));
    assert_eq!(b.uid_on("head"), 0);
    let meta = b.pieces[i].meta.get_or_insert_with(Meta::default);
    meta.set("seal", "Ember, firmly|60|quality=100;hour=ember");
    meta.set("charges", "25");
    let lines = b.inspect(i);
    assert!(lines.iter().any(|l| l == "Engraved: Ember, firmly"), "{lines:?}");
    assert!(lines.iter().any(|l| l == "Stored light 25 of 60"), "{lines:?}");
    assert!(!lines.iter().any(|l| l.starts_with("Left:")), "{lines:?}");
}

#[test]
fn the_hide_unrolls_and_rolls_from_the_menu_and_drops_land_within_reach() {
    let mut b = bag();
    b.hero = (0.0, 0.0);
    b.add("Hide roll");
    let hide = b.hide_index().unwrap();
    assert!(b.actions(hide).contains(&Action::Unroll));
    assert!(!b.actions(hide).contains(&Action::Roll));
    b.lay_hide((1.0, 0.0)).unwrap();
    assert_eq!(b.actions(hide)[0], Action::Roll);
    b.roll_hide().unwrap();
    let on_ground = b.actions(hide);
    assert!(on_ground.contains(&Action::Unroll) && on_ground.contains(&Action::PickUp));
    let far = b.within_reach((10.0, 0.0));
    assert!((far.0.hypot(far.1) - prism_inventory::DROP_REACH).abs() < 1e-4);
    assert_eq!(b.within_reach((1.0, 1.0)), (1.0, 1.0));
}
