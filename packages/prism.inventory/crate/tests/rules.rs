use prism_materials::{Factors, Matter, Props, Table};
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
        def("name: \"Knife\", kind: \"weapon\", shape: \"XX\", weight: 0.3, flags: [\"cuts\", \"bare\"]"),
        def("name: \"Glass vial\", shape: \"X\", weight: 0.1, flags: [\"fragile\"]"),
        def("name: \"Whetstone\", kind: \"tool\", shape: \"X\", weight: 0.3, material: \"whetstone\""),
        def("name: \"Grade ember\", kind: \"material\", shape: \"X\", weight: 0.1, stack: 5"),
        def("name: \"Iron Sword\", kind: \"weapon\", shape: \"XXXX\", weight: 1.0, belt: 2, back: 2, hands: 1, material: \"iron\", durability: 80.0, flags: [\"cuts\", \"bare\"]"),
        def("name: \"Iron Mace\", kind: \"weapon\", shape: \"XXX\", weight: 2.0, belt: 2, back: 2, hands: 1, material: \"iron\", durability: 80.0, flags: [\"hard\", \"bare\"]"),
        def("name: \"Bronze Helm\", kind: \"armour\", shape: \"XX\", weight: 1.0, wear: \"head\", material: \"bronze\", durability: 60.0, defense: 0.1"),
        def("name: \"Oak Staff\", kind: \"tool\", shape: \"XXXX\", weight: 1.0, material: \"oak\", durability: 40.0"),
        def("name: \"Hide roll\", kind: \"hide\", shape: \"XXX\", weight: 1.2, back: 2, hands: 2, material: \"hide\""),
        def("name: \"Anvil\", shape: \"X\", weight: 30.0"),
        def("name: \"material\", shape: \"X\", weight: 0.1"),
        def("name: \"Hat\", shape: \"XX\", weight: 0.2, wear: \"head\""),
        def("name: \"Hood\", shape: \"XX\", weight: 0.2, wear: \"head\""),
        def("name: \"Bread\", kind: \"food\", shape: \"XX\", weight: 0.3, stack: 3, belt: 1"),
        def("name: \"Sword\", kind: \"weapon\", shape: \"XXXX\", weight: 1.0, belt: 2, back: 2, durability: 4.0, flags: [\"cuts\", \"bare\"]"),
        def("name: \"Jerkin\", kind: \"armour\", shape: \"XXX/XXX\", weight: 2.0, wear: \"chest\", defense: 0.2, durability: 10.0"),
        def("name: \"Belt\", kind: \"belt\", shape: \"XXX\", weight: 0.4, wear: \"waist\", belt_slots: 3, durability: 50.0"),
        def("name: \"Waterskin\", kind: \"food\", tags: [\"drink\"], shape: \"X/X\", weight: 0.6, belt: 1, charges: 3"),
        def("name: \"Sword Sheath\", kind: \"container\", tags: [\"sheath\"], shape: \"XXXX\", weight: 0.3, belt: 2, back: 2, holds: 1.0, material: \"hide\""),
        def("name: \"Knife Sheath\", kind: \"container\", tags: [\"sheath\"], shape: \"XX\", weight: 0.1, belt: 1, hip: 1, holds: 0.5, material: \"hide\""),
        def("name: \"Boar Meat\", kind: \"food\", shape: \"XX\", weight: 1.0, stack: 3, flags: [\"smell\"]"),
        def("name: \"Greatsword\", kind: \"weapon\", shape: \"XXXXXX\", weight: 3.0, back: 2, flags: [\"cuts\", \"bare\"]"),
    ] {
        b.defs.insert(d.name.clone(), d);
    }
    let m = |id: &str, category: &str, hardness: f32, corrosion: f32| Matter { id: id.into(), name: id.into(), category: category.into(), props: Props { hardness, toughness: 5.0, corrosion, ..Props::default() }, note: String::new() };
    b.table = Table::from_matters([m("hide", "leather", 2.0, 4.0), m("iron", "metal", 8.0, 5.0), m("bronze", "metal", 5.5, 1.5), m("oak", "wood", 4.5, 2.0), m("whetstone", "stone", 9.0, 0.3)]);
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
fn a_fragile_thing_is_refused_by_the_hide_but_the_pack_takes_it() {
    let mut b = bag();
    b.add("Glass vial");
    b.pieces.push(prism_inventory::Piece::new("Hide roll", Place::Pack(0, 3)));
    b.laid = true;
    assert!(b.can_place(0, Place::Hide(0, 0), 0).unwrap_err().contains("break on the hide"));
    assert!(b.can_place(0, Place::Pack(2, 0), 0).is_ok());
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
    let broke = b.tick(3600.0);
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
fn pieces_with_only_the_same_stamp_share_a_pile() {
    let mut b = bag();
    let stamp = |maker: &str, grade: &str| Meta { maker: maker.into(), when: "Day 3".into(), place: "Bakery".into(), grade: grade.into(), ..Meta::default() };
    let (_, a) = b.add_unique("Bread", stamp("the baker", "Plain"));
    let (added, again) = b.add_unique("Bread", stamp("the baker", "Plain"));
    assert_eq!(added, Added::Stacked);
    assert_eq!(a, again);
    assert_eq!(b.pieces.len(), 1);
    assert_eq!(b.pieces[0].count, 2);
    assert_eq!(b.pieces[0].meta.as_ref().map(|m| m.maker.as_str()), Some("the baker"));
    // another grade, another maker or a plain loaf is a pile of its own
    b.add_unique("Bread", stamp("the baker", "Fine"));
    b.add_unique("Bread", stamp("Aldo", "Plain"));
    b.add("Bread");
    assert_eq!(b.pieces.len(), 4);
    assert!(!b.can_stack(0, 3) && !b.can_stack(3, 0));
    // a stamp with a history of its own does not stack
    let mut worn = stamp("the baker", "Plain");
    worn.history.push("Dropped in the mud".into());
    b.add_unique("Bread", worn);
    assert_eq!(b.pieces.len(), 5);
    // the stamp and the count survive a save
    let text = b.dump();
    let mut c = bag();
    c.restore(&text);
    assert_eq!(c.pieces[0].count, 2);
    assert!(c.pieces[0].meta.as_ref().is_some_and(Meta::is_stamp));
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
    for want in ["\"Boarbiter\" (Sword)", "Fine weapon", "Made by Aldo, Day 12 in Casca", "Of hide: moss boar you hunted", "Integrity [########..] 30/40", "first blood; a boar"] {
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

fn wield(b: &mut Inventory, name: &str) -> usize {
    b.add(name);
    let i = b.pieces.iter().position(|p| p.name == name).unwrap();
    b.equip(i).unwrap();
    i
}

#[test]
fn a_piece_has_two_bars_and_a_blow_takes_from_both() {
    let mut b = bag();
    let i = wield(&mut b, "Iron Sword");
    let bars = b.bars(i).unwrap();
    assert_eq!((bars.integrity, bars.max, bars.edge, bars.edged), (80.0, 80.0, 1.0, true));
    let hide = prism_materials::wear::blow(8.0, 3.0, false, true);
    let plate = prism_materials::wear::blow(8.0, 8.0, false, true);
    assert!(b.wield_wear(hide).is_none());
    let (after_hide, edge_hide) = (b.pieces[i].wear, b.pieces[i].edge);
    assert!(edge_hide < 1.0 && after_hide > 0.0);
    b.pieces[i].wear = 0.0;
    b.pieces[i].edge = 1.0;
    assert!(b.wield_wear(plate).is_none());
    assert!(b.pieces[i].wear > after_hide && b.pieces[i].edge < edge_hide, "armour wears more than a hide");
    assert!(b.wield_edge() < 1.0 && b.wield_edged());
    assert_eq!(b.wield_props().map(|p| p.hardness), Some(8.0));
}

#[test]
fn a_mace_keeps_its_edge_and_a_blow_stopped_costs_integrity() {
    let mut b = bag();
    let i = wield(&mut b, "Iron Mace");
    assert!(!b.edged(i));
    assert!(b.wield_wear(prism_materials::wear::block(24.0)).is_none());
    assert!(b.pieces[i].wear > 2.9 / 80.0, "a block of 24 costs three points");
    assert!(b.pieces[i].edge > 0.99);
}

#[test]
fn rust_takes_the_finish_by_corrosion_and_only_when_wet() {
    let mut b = bag();
    wield(&mut b, "Iron Sword");
    b.add("Bronze Helm");
    b.tick(600.0);
    assert!(b.pieces.iter().all(|p| p.edge == 1.0), "dry weather rusts nothing");
    b.wet = 0.8;
    b.tick(600.0);
    let sword = b.pieces.iter().find(|p| p.name == "Iron Sword").unwrap().edge;
    let helm = b.pieces.iter().find(|p| p.name == "Bronze Helm").unwrap().edge;
    assert!(sword < 0.8 && helm > sword + 0.1, "iron rusts and bronze barely does: {sword} {helm}");
}

#[test]
fn what_lies_on_the_ground_rusts_faster_than_what_is_in_the_pack() {
    let mut b = bag();
    b.hero = (0.0, 0.0);
    b.add("Iron Sword");
    b.add("Iron Mace");
    let mace = b.pieces.iter().position(|p| p.name == "Iron Mace").unwrap();
    b.pieces[mace].place = Place::Ground(1.0, 1.0);
    b.wet = 1.0;
    b.tick(300.0);
    let sword = b.pieces.iter().find(|p| p.name == "Iron Sword").unwrap().edge;
    let mace = b.pieces.iter().find(|p| p.name == "Iron Mace").unwrap().edge;
    assert!(mace < sword, "{mace} {sword}");
}

#[test]
fn rust_eats_the_integrity_only_when_the_finish_is_gone() {
    let mut b = bag();
    b.add("Iron Mace");
    b.wet = 1.0;
    b.pieces[0].edge = 0.0;
    let before = b.pieces[0].wear;
    b.tick(3600.0);
    assert!(b.pieces[0].wear > before, "an iron mace with no finish left wears in the wet");
    let mut c = bag();
    c.add("Bronze Helm");
    c.wet = 1.0;
    c.pieces[0].edge = 0.0;
    c.tick(3600.0);
    assert_eq!(c.pieces[0].wear, 0.0, "bronze does not rot away");
}

#[test]
fn a_whetstone_gives_the_edge_back_and_takes_a_little_metal() {
    let mut b = bag();
    let i = wield(&mut b, "Iron Sword");
    assert!(b.actions(i).iter().all(|a| *a != Action::Sharpen), "nothing to sharpen on a keen blade");
    b.pieces[i].edge = 0.2;
    assert!(!b.actions(i).contains(&Action::Sharpen), "no stone, no sharpening");
    b.add("Whetstone");
    let i = b.pieces.iter().position(|p| p.name == "Iron Sword").unwrap();
    assert!(b.actions(i).contains(&Action::Sharpen));
    b.pieces[i].wear = 0.5;
    b.whet(i).unwrap();
    assert_eq!(b.pieces[i].edge, 1.0);
    let (left, max) = b.condition(i).unwrap();
    assert!(max < 80.0 && max > 79.0, "the stone takes a little metal: {max}");
    assert!((left - 40.0).abs() < 1.5, "the points left stay about the same: {left}");
    assert!(b.whet(i).is_err(), "a keen blade needs nothing");
}

#[test]
fn metal_is_polished_and_other_things_are_not() {
    let mut b = bag();
    b.add("Whetstone");
    b.add("Bronze Helm");
    b.add("Oak Staff");
    let helm = b.pieces.iter().position(|p| p.name == "Bronze Helm").unwrap();
    let staff = b.pieces.iter().position(|p| p.name == "Oak Staff").unwrap();
    b.pieces[helm].edge = 0.3;
    b.pieces[staff].edge = 0.3;
    assert_eq!(b.whet_action(helm), Some(Action::Polish));
    assert_eq!(b.whet_action(staff), None);
    b.whet(helm).unwrap();
    assert_eq!(b.pieces[helm].edge, 1.0);
}

#[test]
fn the_sheet_says_who_made_it_the_bars_and_the_six_factors() {
    let mut b = bag();
    let i = wield(&mut b, "Iron Sword");
    let mut meta = Meta { maker: "Ana".into(), when: "Day 4".into(), place: "Smithy".into(), grade: "Fine".into(), durability: 90.0, ..Meta::default() };
    meta.set_formula(&Factors { material: 1.0, work: 1.2, layers: 1.1, fit: 0.8, hand: 1.05, tool: 1.0, ..Factors::new(100.0) });
    b.pieces[i].meta = Some(meta);
    b.pieces[i].edge = 0.4;
    let sheet = b.inspect(i).join("\n");
    assert!(sheet.contains("Made by Ana"), "{sheet}");
    assert!(sheet.contains("Integrity [##########] 90/90"), "{sheet}");
    assert!(sheet.contains("Edge [####......] 40% (dull)"), "{sheet}");
    assert!(sheet.contains("material x1.00  work x1.20  layers x1.10"), "{sheet}");
    assert!(sheet.contains("fit x0.80  hand x1.05  tool x1.00"), "{sheet}");
    assert!(sheet.contains("best: work; weakest: fit"), "{sheet}");
    assert!(sheet.contains("iron: hardness 8, toughness 5, corrosion 5"), "{sheet}");
}

#[test]
fn the_bars_and_the_factors_survive_a_save() {
    let mut b = bag();
    let i = wield(&mut b, "Iron Sword");
    let mut meta = Meta::default();
    meta.set_formula(&Factors { work: 1.2, hand: 1.1, ..Factors::new(100.0) });
    b.pieces[i].meta = Some(meta);
    b.pieces[i].edge = 0.37;
    b.pieces[i].wear = 0.25;
    let text = b.dump();
    let mut c = bag();
    c.restore(&text);
    let j = c.pieces.iter().position(|p| p.name == "Iron Sword").unwrap();
    assert!((c.pieces[j].edge - 0.37).abs() < 0.001);
    let f = c.pieces[j].meta.as_ref().unwrap().formula().unwrap();
    assert_eq!((f.base, f.work, f.hand), (100.0, 1.2, 1.1));
}

#[test]
fn paper_does_not_age_but_the_wet_ruins_it() {
    let mut b = bag();
    b.table = Table::from_matters(b.table.iter().cloned().chain([Matter { id: "parchment".into(), name: "parchment".into(), category: "paper".into(), props: Props { corrosion: 0.9, ..Props::default() }, note: String::new() }]));
    b.defs.insert("Scroll".into(), def("name: \"Scroll\", kind: \"scroll\", shape: \"X\", weight: 0.1, material: \"parchment\""));
    b.add("Scroll");
    b.tick(36_000.0);
    assert_eq!(b.pieces[0].wear, 0.0, "ten hours of dry air do nothing to paper");
    b.wet = 1.0;
    b.tick(3600.0);
    assert!(b.pieces[0].wear > 0.0, "an hour in the rain does");
}

// ---- sheaths

fn put_on(b: &mut Inventory, name: &str, place: Place) -> usize {
    b.add(name);
    let i = b.pieces.iter().rposition(|p| p.name == name).unwrap();
    b.pieces[i].place = place;
    i
}

#[test]
fn a_blade_in_a_sheath_goes_in_the_pack_and_the_hide_and_the_sheath_takes_it_along() {
    let mut b = bag();
    let sheath = put_on(&mut b, "Sword Sheath", Place::Pack(0, 0));
    let sword = put_on(&mut b, "Sword", Place::Ground(0.0, 0.0));
    // bare it would cut the pack; in the sheath it is safe
    assert!(b.can_place(sword, Place::Pack(0, 1), 0).unwrap_err().contains("cut the pack"));
    let uid = b.pieces[sheath].uid;
    assert!(b.can_place(sword, Place::Sheathed(uid), 0).is_ok());
    b.put(sword, Place::Sheathed(uid), 0);
    assert!(b.carried(sword) && b.reachable(sword));
    // the sheath is full
    let second = put_on(&mut b, "Sword", Place::Ground(1.0, 0.0));
    assert!(b.can_place(second, Place::Sheathed(uid), 0).unwrap_err().contains("full"));
    // it lies where the sheath lies: the sheath on the ground, the blade not carried
    b.drop_piece(sheath, Some((3.0, 3.0)));
    assert!(!b.carried(sword));
    assert_eq!(b.holding(sheath), Some(sword));
}

#[test]
fn the_draw_takes_the_reach_of_the_sheath_and_a_little_more() {
    let mut b = bag();
    let sheath = put_on(&mut b, "Sword Sheath", Place::Strap(Strap::Belt, 0));
    let sword = put_on(&mut b, "Sword", Place::Ground(0.0, 0.0));
    b.sheathe(sword).unwrap();
    assert_eq!(b.pieces[sword].place, Place::Sheathed(b.pieces[sheath].uid));
    assert!((b.access(sword) - (Strap::Belt.access() + prism_inventory::rules::DRAW)).abs() < 1e-4);
    // the key on the belt reaches the blade, not the leather: equip on the sheath draws it
    b.equip(sheath).unwrap();
    assert_eq!(b.pieces[sword].place, Place::Strap(Strap::Hands, 0));
    assert!(b.holding(sheath).is_none());
    // putting it away goes back into the sheath, not onto a bare strap
    b.unequip(sword).unwrap();
    assert_eq!(b.pieces[sword].place, Place::Sheathed(b.pieces[sheath].uid));
}

#[test]
fn a_sheath_takes_only_a_blade_that_fits_it() {
    let mut b = bag();
    let knife_sheath = put_on(&mut b, "Knife Sheath", Place::Strap(Strap::Hip, 0));
    let sword = put_on(&mut b, "Sword", Place::Ground(0.0, 0.0));
    let mace = put_on(&mut b, "Iron Mace", Place::Ground(1.0, 0.0));
    let great = put_on(&mut b, "Greatsword", Place::Ground(2.0, 0.0));
    let uid = b.pieces[knife_sheath].uid;
    assert!(b.can_place(sword, Place::Sheathed(uid), 0).unwrap_err().contains("too long"));
    assert!(b.can_place(mace, Place::Sheathed(uid), 0).unwrap_err().contains("blade"));
    assert!(b.can_place(great, Place::Sheathed(uid), 0).is_err());
    assert!(b.free_sheath_for(sword).is_none());
    // a thing with a haft (head much shorter than the whole) is no blade even if it cuts
    let sword_sheath = put_on(&mut b, "Sword Sheath", Place::Strap(Strap::Back, 0));
    let axe = put_on(&mut b, "Sword", Place::Ground(3.0, 0.0));
    let mut meta = Meta::default();
    meta.set("measure", "length=0.8");
    meta.set("measure", "head=0.15");
    b.pieces[axe].meta = Some(meta);
    assert!(!b.sheathable(axe));
    assert!(b.free_sheath_for(sword).is_some_and(|s| s == sword_sheath));
}

#[test]
fn a_blade_that_is_added_goes_into_a_free_sheath_first() {
    let mut b = bag();
    b.add("Knife Sheath");
    b.add("Knife");
    let knife = b.pieces.iter().position(|p| p.name == "Knife").unwrap();
    assert!(matches!(b.pieces[knife].place, Place::Sheathed(_)));
}

#[test]
fn the_sheath_and_its_blade_are_saved_together_and_a_lost_sheath_frees_the_blade() {
    let mut b = bag();
    b.hero = (4.0, 4.0);
    put_on(&mut b, "Bread", Place::Pack(0, 0));
    let sheath = put_on(&mut b, "Sword Sheath", Place::Strap(Strap::Belt, 0));
    let sword = put_on(&mut b, "Sword", Place::Ground(0.0, 0.0));
    b.sheathe(sword).unwrap();
    let text = b.dump();
    let mut c = bag();
    c.restore(&text);
    let (s2, w2) = (c.pieces.iter().position(|p| p.name == "Sword Sheath").unwrap(), c.pieces.iter().position(|p| p.name == "Sword").unwrap());
    assert_eq!(c.pieces[w2].place, Place::Sheathed(c.pieces[s2].uid));
    assert_eq!(c.pieces[s2].place, Place::Strap(Strap::Belt, 0));
    // the sheath goes (it is used up): the blade is on the ground at the feet, not lost
    b.pieces.remove(sheath);
    b.settle();
    let sword = b.pieces.iter().position(|p| p.name == "Sword").unwrap();
    assert!(matches!(b.pieces[sword].place, Place::Ground(..)));
}

#[test]
fn a_sheathed_blade_keeps_out_of_the_wet_better() {
    let mut open = bag();
    let _ = put_on(&mut open, "Iron Sword", Place::Strap(Strap::Belt, 0));
    let mut kept = bag();
    put_on(&mut kept, "Sword Sheath", Place::Strap(Strap::Belt, 0));
    let s = put_on(&mut kept, "Iron Sword", Place::Ground(0.0, 0.0));
    kept.sheathe(s).unwrap();
    open.wet = 1.0;
    kept.wet = 1.0;
    for _ in 0..30 {
        open.tick(60.0);
        kept.tick(60.0);
    }
    let edge = |b: &Inventory| b.pieces.iter().find(|p| p.name == "Iron Sword").unwrap().edge;
    assert!(edge(&kept) > edge(&open), "{} {}", edge(&kept), edge(&open));
}

// ---- smell and weight

#[test]
fn what_smells_is_smelt_from_where_it_lies() {
    let mut b = bag();
    b.hero = (0.0, 0.0);
    let meat = put_on(&mut b, "Boar Meat", Place::Pack(0, 0));
    let in_pack = b.scents();
    assert!(in_pack.is_empty() || in_pack[0].1 < 0.2, "{in_pack:?}");
    b.pieces[meat].place = Place::Strap(Strap::Hands, 0);
    let held = b.scents();
    assert_eq!(held.len(), 1);
    assert!(held[0].1 > in_pack.first().map_or(0.0, |s| s.1));
    // a creature 15 m away smells it, one 200 m away does not
    assert!(b.scent_near((15.0, 0.0), 40.0).is_some());
    assert!(b.scent_near((200.0, 0.0), 400.0).is_none());
    // going off makes it stronger
    let before = held[0].1;
    b.pieces[meat].wear = 0.8;
    assert!(b.scents()[0].1 > before);
    // nothing else in the bag smells
    put_on(&mut b, "Salt", Place::Pack(2, 0));
    assert_eq!(b.scents().len(), 1);
}

#[test]
fn something_that_came_for_the_smell_eats_it_off_a_hide_nobody_stands_by() {
    let mut b = bag();
    b.hero = (0.0, 0.0);
    b.add("Hide roll");
    let hide = b.hide_index().unwrap();
    b.pieces[hide].place = Place::Ground(30.0, 0.0);
    b.laid = true;
    let meat = put_on(&mut b, "Boar Meat", Place::Hide(0, 0));
    let salt = put_on(&mut b, "Salt", Place::Hide(2, 0));
    let _ = salt;
    assert!(b.scents().iter().any(|(at, _)| (at.0 - 30.0).abs() < 0.1));
    // not while the hero is by it
    b.hero = (29.0, 0.0);
    assert!(b.rummage((30.0, 0.5), 5.0).is_none());
    // far from it, a creature at the hide takes the meat, then there is nothing that smells
    b.hero = (0.0, 0.0);
    assert!(b.rummage((60.0, 0.0), 5.0).is_none());
    assert_eq!(b.rummage((30.5, 0.0), 5.0).as_deref(), Some("Boar Meat"));
    let _ = meat;
    assert!(b.rummage((30.5, 0.0), 5.0).is_none());
    assert!(b.pieces.iter().any(|p| p.name == "Salt"));
}

#[test]
fn the_load_tires_from_twelve_kilos_to_thirty_four() {
    let mut b = bag();
    assert_eq!(b.load_share(1.0), 0.0);
    for _ in 0..3 {
        b.add("Anvil");
    }
    // 90 kg: far past the most
    assert_eq!(b.load_share(1.0), 1.0);
    let mut c = bag();
    c.add("Anvil");
    c.add("Salt");
    // 30.2 kg
    let share = c.load_share(1.0);
    assert!(share > 0.7 && share < 1.0, "{share}");
    // a strong back feels less
    assert!(c.load_share(0.8) < share);
}

fn wielded_sword(b: &mut Inventory) -> usize {
    let i = wield(b, "Iron Sword");
    b.pieces.iter().position(|p| p.name == "Iron Sword").unwrap_or(i)
}

#[test]
fn an_ember_raises_a_piece_one_tier_and_is_used_up() {
    let mut b = bag();
    b.add("Iron Sword");
    let i = b.pieces.iter().position(|p| p.name == "Iron Sword").unwrap();
    assert_eq!(b.tier_of(i), 0);
    assert!(b.why_not_raise(i).contains("Grade ember"), "no ember, no raising");
    assert!(!b.actions(i).contains(&Action::Raise));
    b.add("Grade ember");
    b.add("Grade ember");
    let i = b.pieces.iter().position(|p| p.name == "Iron Sword").unwrap();
    assert!(b.actions(i).contains(&Action::Raise));
    assert_eq!(b.condition(i).unwrap().1, 80.0);
    assert_eq!(b.raise(i), Ok(1));
    let i = b.pieces.iter().position(|p| p.name == "Iron Sword").unwrap();
    assert_eq!(b.tier_of(i), 1);
    assert_eq!(b.count("Grade ember"), 1, "one ember went into the piece");
    // wear lasts longer: the points it can take go up by the tier
    assert!((b.condition(i).unwrap().1 - 80.0 * rules_tier(1)).abs() < 0.01);
    assert_eq!(b.raise(i), Ok(2));
    assert_eq!(b.count("Grade ember"), 0);
    assert!(b.raise(i).is_err());
    assert!(b.inspect(i).iter().any(|l| l.starts_with("Bronze grade")), "the card says the tier: {:?}", b.inspect(i));
    assert!(b.pieces[i].meta.as_ref().unwrap().history.last().unwrap().contains("Bronze"));
}

fn rules_tier(t: u8) -> f32 {
    prism_inventory::rules::tier_mul(prism_inventory::rules::TIER_DURABILITY, t)
}

#[test]
fn armour_keeps_off_more_by_tier_up_to_the_cap_and_a_pile_or_a_broken_piece_is_refused() {
    let mut b = bag();
    b.add("Bronze Helm");
    b.add("Grade ember");
    let i = b.pieces.iter().position(|p| p.name == "Bronze Helm").unwrap();
    b.equip(i).unwrap();
    let i = b.pieces.iter().position(|p| p.name == "Bronze Helm").unwrap();
    assert!((b.defense() - 0.1).abs() < 1e-5);
    assert_eq!(b.raise(i), Ok(1));
    assert!((b.defense() - 0.1 * prism_inventory::rules::TIER_DEFENSE).abs() < 1e-5);
    // the cap of 0.75 holds whatever the tier
    let i = b.pieces.iter().position(|p| p.name == "Bronze Helm").unwrap();
    b.pieces[i].meta.as_mut().unwrap().tier = 7;
    assert!(b.defense() <= 0.75);
    // no seventh raising past Platinum, and nothing that is not gear takes one
    b.add("Grade ember");
    let i = b.pieces.iter().position(|p| p.name == "Bronze Helm").unwrap();
    assert!(b.why_not_raise(i).contains("Platinum"));
    b.add("Salt");
    let salt = b.pieces.iter().position(|p| p.name == "Salt").unwrap();
    assert!(!b.why_not_raise(salt).is_empty());
    let ember = b.pieces.iter().position(|p| p.name == "Grade ember").unwrap();
    assert!(!b.why_not_raise(ember).is_empty(), "the ember is not raised by itself");
}

#[test]
fn the_tier_is_saved_with_the_piece_and_a_tiered_piece_never_stacks() {
    let mut b = bag();
    b.add("Iron Sword");
    b.add("Grade ember");
    let i = b.pieces.iter().position(|p| p.name == "Iron Sword").unwrap();
    b.raise(i).unwrap();
    let text = b.dump();
    let mut again = bag();
    again.restore(&text);
    let i = again.pieces.iter().position(|p| p.name == "Iron Sword").unwrap();
    assert_eq!(again.tier_of(i), 1);
    assert_eq!(again.pieces[i].meta.as_ref().unwrap().history.len(), 1);
    let meta = Meta { tier: 3, ..Meta::default() };
    assert_eq!(Meta::decode(&meta.encode()).tier, 3);
    assert!(!Meta { maker: "Pedoa".into(), tier: 1, ..Meta::default() }.is_stamp(), "a raised piece is one of a kind");
    assert_eq!(Meta::decode("tier=99").tier, 7, "a tier past Platinum is Platinum");
    // a made piece that is whetted keeps its points: the tier counts once, not twice
    let mut c = bag();
    c.add("Whetstone");
    let i = wielded_sword(&mut c);
    c.add("Grade ember");
    let i2 = c.pieces.iter().position(|p| p.name == "Iron Sword").unwrap();
    assert_eq!(i, i2);
    c.raise(i2).unwrap();
    let i = c.pieces.iter().position(|p| p.name == "Iron Sword").unwrap();
    c.pieces[i].edge = 0.2;
    c.whet(i).unwrap();
    let (_, max) = c.condition(i).unwrap();
    assert!(max > 80.0 * rules_tier(1) * 0.97 && max < 80.0 * rules_tier(1), "whetting takes a little, once: {max}");
}

#[test]
fn a_drop_is_offered_to_the_world_and_what_is_everybodys_is_not_saved() {
    let mut b = bag();
    b.hero = (3.0, 3.0);
    b.add("Bread");
    let bread = b.pieces.iter().position(|p| p.name == "Bread").unwrap();
    b.drop_piece(bread, Some((3.5, 3.0)));
    // the drop is offered: its text carries the spot
    let offers = b.offers();
    assert_eq!(offers.len(), 1);
    assert!(offers[0].1.starts_with("Bread|1|0|G3.50,3.00|"), "{}", offers[0].1);
    // the world did not take it: it stays the hero's own and is not offered again
    b.keep_own(offers[0].0);
    assert!(b.offers().is_empty());
    // a laid hide is never offered
    b.add("Hide roll");
    let hide = b.pieces.iter().position(|p| p.name == "Hide roll").unwrap();
    b.drop_piece(hide, Some((3.0, 3.5)));
    assert!(b.offers().is_empty());
    // the world took a piece the hero offered; another person's drop is drawn as a piece lying there
    b.add("Salt");
    let salt = b.pieces.iter().position(|p| p.name == "Salt").unwrap();
    b.drop_piece(salt, Some((3.2, 3.0)));
    let (uid, _) = b.offers()[0].clone();
    b.given_to_the_world(uid);
    assert!(b.find(uid).is_none());
    let foreign = b.lay_foreign("Bread|2|0|G4.00,3.00|0.000||0|1.000", 77);
    assert_ne!(foreign, 0);
    assert_eq!(b.foreign_pieces(), vec![(77, foreign, (4.0, 3.0))]);
    assert!(!b.dump().contains("G4.00,3.00"), "what is everybody's is not saved: {}", b.dump());
    // reaching for it is not picking it up: the world is asked
    let near = b.pieces.iter().position(|p| p.foreign == 77).unwrap();
    assert!(b.pick_up(near).is_err());
    assert!(b.pick_up(near).is_err());
    assert_eq!(b.claims, vec![77], "asked once");
    // the world's answer: the piece goes into the pack, the drawing of the record goes away
    assert!(matches!(b.receive("Bread|2|0|G4.00,3.00|0.000||0|1.000"), Some(Added::Pack | Added::Stacked)));
    b.drop_foreign(77);
    assert!(b.foreign_pieces().is_empty());
    assert_eq!(b.count("Bread"), 2);
}
