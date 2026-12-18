use prism_inventory::{Added, Inventory, ItemDef, Place, Strap, Worn, cells, extent, read};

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
    b.pieces.push(prism_inventory::Piece { name: "Hide roll".into(), count: 1, rot: 0, place: Place::Pack(0, 3), wear: 0.0 });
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
