//! Behaviour of `RonDoc` on fixtures: reads, one-edit-one-line, layout rules, refusals.

use prism_doc::{DocError, Kind, Path, RonDoc, Seg, diff_lines};

const HALL: &str = include_str!("fixtures/hall.scene.ron");
const MESSY: &str = include_str!("fixtures/messy.ron");
const CRLF: &str = include_str!("fixtures/crlf_source.ron");

fn p(s: &str) -> Path {
    s.parse().unwrap()
}

fn comments(s: &str) -> usize {
    s.matches("//").count() + s.matches("/*").count()
}

fn doc(s: &str) -> RonDoc {
    RonDoc::parse(s).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn round_trip_is_byte_identical() {
    for src in [HALL, MESSY, CRLF] {
        assert_eq!(doc(src).text(), src);
    }
}

#[test]
fn reads_by_path() {
    let d = doc(HALL);
    assert_eq!(d.get(&p("name")), Some("\"Hall of Prisms\""));
    assert_eq!(d.get(&p("settings/gravity/#1")), Some("-9.81"));
    assert_eq!(
        d.get(&p("entities/@sun/components/DirectionalLight/illuminance")),
        Some("11000.0")
    );
    assert_eq!(
        d.get_as::<f32>(&p("entities/@sun/components/DirectionalLight/illuminance")),
        Some(11000.0)
    );
    assert_eq!(d.get(&p("entities/#2/name")), Some("\"Hall door\""));
    assert_eq!(d.get(&p("entities/@nope")), None);
    assert_eq!(d.kind_at(&p("entities")).unwrap(), Kind::List);
    assert_eq!(d.kind_at(&p("settings")).unwrap(), Kind::Struct);
    assert_eq!(
        d.kind_at(&p("entities/@sun/components")).unwrap(),
        Kind::Map
    );
    assert_eq!(d.kind_at(&p("settings/gravity")).unwrap(), Kind::Tuple);
    assert_eq!(d.kind_at(&p("name")).unwrap(), Kind::Leaf);
    assert_eq!(d.line_at(&p("name")), Some(6));
}

#[test]
fn entries_make_a_tree() {
    let d = doc(HALL);
    let (kind, rows) = d.entries(&[]).unwrap();
    assert_eq!(kind, Kind::Struct);
    let labels: Vec<_> = rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(labels, ["version", "role", "name", "settings", "entities"]);
    let (_, items) = d.entries(&p("entities")).unwrap();
    let labels: Vec<_> = items.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(
        labels,
        ["sun", "pedestal_a", "door_hall"],
        "items are addressed by their id"
    );
    assert_eq!(items[1].seg, Seg::id("pedestal_a"));
    // Every row's seg leads back to its own text.
    for r in &items {
        assert_eq!(
            d.get(&p("entities").join(r.seg.clone())),
            Some(r.text.as_str())
        );
    }
}

#[test]
fn one_edit_is_one_line_and_returns_the_edit() {
    let mut d = doc(HALL);
    let e = d
        .set(
            &p("entities/@door_hall/overrides/leaf:Door.open_angle"),
            "95.0",
        )
        .unwrap();
    assert_eq!((e.old.as_str(), e.new.as_str()), ("110.0", "95.0"));
    assert_eq!(diff_lines(HALL, d.text()), (1, 1));
    assert_eq!(comments(HALL), comments(d.text()));
    // The edit undoes and redoes.
    d.apply_edit(&e.invert()).unwrap();
    assert_eq!(d.text(), HALL);
    d.apply_edit(&e).unwrap();
    assert_eq!(
        d.get(&p("entities/@door_hall/overrides/leaf:Door.open_angle")),
        Some("95.0")
    );
}

#[test]
fn a_stale_edit_is_refused() {
    let mut d = doc(HALL);
    let e = d.set(&p("name"), "\"A\"").unwrap();
    d.set(&p("name"), "\"B\"").unwrap();
    assert_eq!(d.apply_edit(&e.invert()), Err(DocError::Stale));
}

#[test]
fn inserts_keep_the_layout() {
    let mut d = doc(HALL);
    d.set_entry(
        &p("entities/@pedestal_a/overrides"),
        "crystal:Pulse.phase",
        "0.25",
    )
    .unwrap();
    assert_eq!(diff_lines(HALL, d.text()), (0, 1), "one added line");
    assert!(
        d.text()
            .contains("\n              \"crystal:Pulse.phase\": 0.25,"),
        "indent of the sibling"
    );
    // An inline map grows on its own line.
    let mut d = doc(HALL);
    d.set_entry(
        &p("entities/@door_hall/overrides"),
        "leaf:Door.speed",
        "2.0",
    )
    .unwrap();
    assert_eq!(diff_lines(HALL, d.text()), (1, 1));
    assert_eq!(
        d.get(&p("entities/@door_hall/overrides/leaf:Door.speed")),
        Some("2.0")
    );
}

#[test]
fn removing_removes_the_line_and_its_comment() {
    let mut d = doc(HALL);
    d.remove(&p(
        "entities/@pedestal_a/overrides/crystal:Material.instance.wetness",
    ))
    .unwrap();
    assert_eq!(diff_lines(HALL, d.text()), (1, 0));
    assert_eq!(
        comments(HALL) - comments(d.text()),
        1,
        "its trailing comment went with it"
    );
    let mut d = doc(HALL);
    d.remove(&p("entities/@sun")).unwrap();
    assert_eq!(diff_lines(HALL, d.text()).1, 0);
    assert!(d.get(&p("entities/@sun")).is_none());
    assert!(d.get(&p("entities/@door_hall")).is_some());
}

#[test]
fn a_breaking_edit_changes_nothing() {
    let mut d = doc(HALL);
    assert!(matches!(
        d.set(&p("name"), "\"unterminated"),
        Err(DocError::BadValue(_))
    ));
    assert!(matches!(
        d.set(&p("name"), "1, 2"),
        Err(DocError::BadValue(_))
    ));
    assert!(matches!(
        d.set(&p("version"), ")"),
        Err(DocError::BadValue(_))
    ));
    assert_eq!(d.text(), HALL);
}

#[test]
fn bad_paths_and_kinds_are_errors() {
    let mut d = doc(HALL);
    assert!(matches!(
        d.set(&p("entities/@nope/name"), "\"x\""),
        Err(DocError::NoSuchPath(_))
    ));
    assert!(matches!(
        d.set_entry(&p("name"), "x", "1"),
        Err(DocError::NotContainer(..))
    ));
    assert!(matches!(
        d.push_item(&p("settings"), "1"),
        Err(DocError::NotContainer(..))
    ));
    assert!(matches!(
        d.set_entry(&p("settings"), "not an ident", "1"),
        Err(DocError::BadKey(_))
    ));
    assert!(matches!(d.remove(&[]), Err(DocError::NotContainer(..))));
    assert!(
        matches!(
            d.remove(&p("settings/gravity/#0")),
            Err(DocError::NotContainer(..))
        ),
        "tuples keep their length"
    );
    assert_eq!(d.text(), HALL);
}

#[test]
fn push_and_insert_items() {
    let mut d = doc(HALL);
    d.push_item(&p("entities"), "( id: \"new\", name: \"New\" )")
        .unwrap();
    assert_eq!(diff_lines(HALL, d.text()), (0, 1));
    assert_eq!(d.entries(&p("entities")).unwrap().1.len(), 4);
    let mut d = doc(HALL);
    d.insert_item(&p("entities"), 1, "( id: \"mid\", name: \"Mid\" )")
        .unwrap();
    let ids: Vec<_> = d
        .entries(&p("entities"))
        .unwrap()
        .1
        .iter()
        .map(|r| r.label.clone())
        .collect();
    assert_eq!(ids, ["sun", "mid", "pedestal_a", "door_hall"]);
    assert_eq!(diff_lines(HALL, d.text()), (0, 1));
}

#[test]
fn awkward_layouts() {
    let d = doc(MESSY);
    // Escapes, unicode, raw and non-string keys.
    assert_eq!(d.get(&p("table/plain")), Some("1"));
    assert_eq!(
        d.get(&[
            Seg::key("table"),
            Seg::key("with \"quote\" and \\ backslash")
        ]),
        Some("2")
    );
    assert_eq!(d.get(&p("table/unicode ✓")), Some("3"));
    assert_eq!(
        d.get(&[Seg::key("table"), Seg::key("raw \"key\"")]),
        Some("4")
    );
    assert_eq!(d.get(&p("by_number/-3")), Some("\"minus three\""));
    assert_eq!(d.get(&p("by_tuple/(3, 4)")), Some("1.5"));
    // A comment between the key and its value.
    assert_eq!(d.get(&p("gap")), Some("42"));
    assert_eq!(d.get(&p("gap2")), Some("43"));
    // Named tuples and options.
    assert_eq!(d.get(&p("color/#2")), Some("0.3"));
    assert_eq!(d.get(&p("mat/#1/#1")), Some("1.0"));
    assert_eq!(d.kind_at(&p("maybe")).unwrap(), Kind::Leaf);
    assert_eq!(d.get(&p("maybe")), Some("Some(5)"));
    assert_eq!(d.get(&p("nested/deep/deeper/@b/v")), Some("2"));
    for (path, new) in [
        ("gap", "99"),
        ("gap2", "98"),
        ("table/unicode ✓", "30"),
        ("by_number/2", "\"deux\""),
        ("color/#1", "0.25"),
        ("multi_list/#1", "21"),
    ] {
        let mut d = doc(MESSY);
        d.set(&p(path), new).unwrap();
        assert_eq!(diff_lines(MESSY, d.text()), (1, 1), "{path}");
        assert_eq!(comments(MESSY), comments(d.text()), "{path}");
        assert_eq!(d.get(&p(path)), Some(new));
    }
}

#[test]
fn inserts_into_awkward_containers() {
    for (container, key, is_list) in [
        ("inline", "c", false),
        ("table", "extra \"key\"", false),
        ("multi_list", "", true),
        ("one_line_list", "", true),
        ("last_shares_line", "z", false),
        ("empty_struct", "q", false),
        ("empty_map", "q", false),
        ("empty_list", "", true),
        ("empty_multiline", "q", false),
        ("nested/deep", "more", false),
    ] {
        let mut d = doc(MESSY);
        let before = d.text().to_string();
        let r = if is_list {
            d.push_item(&p(container), "7")
        } else {
            d.set_entry(&p(container), key, "7")
        };
        r.unwrap_or_else(|e| panic!("{container}: {e}"));
        // An insert adds a line; when the last sibling had no comma, that line gets one (a change).
        let (rm, add) = diff_lines(&before, d.text());
        assert!(rm <= 1 && add <= rm + 1, "{container}: -{rm} +{add}");
        assert_eq!(comments(&before), comments(d.text()), "{container}");
        if !is_list {
            assert_eq!(
                d.get(&[p(container).segs(), &[Seg::key(key)]].concat()),
                Some("7"),
                "{container}"
            );
        }
    }
}

#[test]
fn removals_in_awkward_containers() {
    for path in [
        "inline/a",
        "inline/b",
        "multi_list/#2",
        "multi_list/#0",
        "table/plain",
        "by_number/1",
        "last_shares_line/y",
        "last_shares_line/x",
        "nested/deep/deeper/@a",
        "tail",
        "gap",
    ] {
        let mut d = doc(MESSY);
        let before = d.text().to_string();
        d.remove(&p(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(!d.contains(&p(path)) || path.contains('#'), "{path}");
        let (rm, add) = diff_lines(&before, d.text());
        assert!(rm <= 2 && add <= 1, "{path}: -{rm} +{add}");
    }
}

#[test]
fn extension_header_survives() {
    let mut d = doc(MESSY);
    d.set(&p("name"), "\"x\"").unwrap();
    assert!(d.text().starts_with("#![enable(implicit_some)]\n"));
}

#[test]
fn crlf_documents_stay_crlf() {
    let src = CRLF.replace('\n', "\r\n");
    let mut d = doc(&src);
    assert_eq!(d.text(), src);
    d.set(&p("a"), "2").unwrap();
    d.set_entry(&p("map"), "z", "9").unwrap();
    d.push_item(&p("list"), "3").unwrap();
    d.remove(&p("list/#0")).unwrap();
    let t = d.text();
    assert_eq!(
        t.matches('\n').count(),
        t.matches("\r\n").count(),
        "no bare \\n was introduced:\n{t:?}"
    );
    assert!(!t.contains("\r\r"));
    assert_eq!(d.get(&p("map/z")), Some("9"));
    assert_eq!(d.get_as::<Vec<i32>>(&p("list")), Some(vec![2, 3]));
}

#[test]
fn replace_all_takes_the_text_from_disk() {
    let mut d = doc(HALL);
    let e = d.replace_all("(a: 1)").unwrap();
    assert_eq!(d.text(), "(a: 1)");
    d.apply_edit(&e.invert()).unwrap();
    assert_eq!(d.text(), HALL);
    assert!(d.replace_all("(a: ").is_err());
    assert_eq!(d.text(), HALL);
}

#[test]
fn floats_keep_their_dot() {
    assert_eq!(prism_doc::float(1.0), "1.0");
    assert_eq!(prism_doc::float(0.25), "0.25");
    assert_eq!(prism_doc::float(-3.0), "-3.0");
    let mut d = doc("(a: 1.5)");
    d.set_value(&p("a"), &2.0f32).unwrap();
    assert_eq!(d.text(), "(a: 2.0)");
}

#[test]
fn between_finds_the_smallest_edit() {
    use prism_doc::Edit;
    for (a, b) in [
        ("hello world", "hello brave world"),
        ("abc", "abc"),
        ("", "xyz"),
        ("xyz", ""),
        ("aXb", "aYYb"),
        ("héllo wörld", "héllo wörld!"),
        ("日本語", "日本"),
        ("aaaa", "aaaaa"),
    ] {
        let e = Edit::between(a, b);
        let mut s = a.to_string();
        s.replace_range(e.at..e.at + e.old.len(), &e.new);
        assert_eq!(s, b, "{a:?} -> {b:?}: {e:?}");
    }
    // Two edits of one value (a drag) fold into one.
    let mut d = doc("(v: 1.0)");
    let mut first = d.set(&p("v"), "2.0").unwrap();
    assert!(first.absorb(&d.set(&p("v"), "3.5").unwrap()));
    assert_eq!((first.old.as_str(), first.new.as_str()), ("1.0", "3.5"));
    assert!(!first.absorb(&Edit::between("(v: 3.5)", "(w: 3.5)")));
}

// ---- batch removal and quick id lookup (S4: a scene of two thousand entities) ------------------

const LIST: &str = "(\n    entities: [\n        ( id: \"a\", name: \"A\" ),\n        // the b\n        ( name: \"id: \\\"fake\\\"\", id: \"b\", components: { \"T\": ( id: \"inner\" ) } ), // tail\n        ( /* id: \"nope\" */ id: \"c\" ),\n        ( id: \"d\" ),\n    ],\n)\n";

#[test]
fn an_item_is_found_by_its_id_even_when_the_text_has_decoys() {
    let doc = RonDoc::parse(LIST).unwrap();
    for id in ["a", "b", "c", "d"] {
        assert!(doc.contains(&[Seg::key("entities"), Seg::id(id)]), "{id}");
    }
    // Ids that only appear inside a string, a comment or a nested struct are not items.
    for id in ["fake", "nope", "inner"] {
        assert!(!doc.contains(&[Seg::key("entities"), Seg::id(id)]), "{id}");
    }
}

#[test]
fn remove_many_is_one_parse_and_its_edits_undo_in_reverse() {
    let mut doc = RonDoc::parse(LIST).unwrap();
    let container = [Seg::key("entities")];
    let edits = doc
        .remove_many(&container, &[Seg::id("d"), Seg::id("a"), Seg::id("b")])
        .unwrap();
    assert_eq!(edits.len(), 3);
    assert!(doc.text().contains("id: \"c\""));
    assert!(!doc.text().contains("id: \"a\"") && !doc.text().contains("id: \"d\""));
    assert!(
        doc.text().contains("// the b") && !doc.text().contains("// tail"),
        "the comment above an item stays, its trailing one goes"
    );
    // Undo: the inverses in reverse order, all at once.
    let undo: Vec<_> = edits.iter().rev().map(|e| e.invert()).collect();
    doc.apply_edits(&undo).unwrap();
    assert_eq!(doc.text(), LIST);
    // A missing child changes nothing.
    assert!(matches!(
        doc.remove_many(&container, &[Seg::id("a"), Seg::id("zzz")]),
        Err(DocError::NoSuchPath(_))
    ));
    assert_eq!(doc.text(), LIST);
}

#[test]
fn apply_edits_is_all_or_nothing() {
    let mut doc = RonDoc::parse(LIST).unwrap();
    let good = prism_doc::Edit {
        at: LIST.find("\"A\"").unwrap(),
        old: "\"A\"".into(),
        new: "\"Alpha\"".into(),
    };
    let stale = prism_doc::Edit {
        at: 3,
        old: "nope".into(),
        new: "x".into(),
    };
    assert!(matches!(
        doc.apply_edits(&[good.clone(), stale]),
        Err(DocError::Stale)
    ));
    assert_eq!(doc.text(), LIST);
    let breaking = prism_doc::Edit {
        at: good.at,
        old: "\"A\"".into(),
        new: "(".into(),
    };
    assert!(doc.apply_edits(&[breaking]).is_err());
    assert_eq!(doc.text(), LIST);
    doc.apply_edits(&[good]).unwrap();
    assert!(doc.text().contains("\"Alpha\""));
}
