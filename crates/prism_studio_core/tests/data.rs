//! Data assets on real files (session S9), with no window: the New menu's file, inheritance through
//! the cached loader over open documents, edits that are one line and one undo step, where-used from
//! the dependency index (a child is a user of its parent), and `prism check` on a broken chain.

use std::fs;
use std::path::Path;
use std::time::Duration;

use prism_scene::Value;
use prism_scene::data;
use prism_scene::resolve::{Source, source_of};
use prism_studio_core::check::{Severity, check_project};
use prism_studio_core::data::{DataCache, read, revert, set_field};
use prism_studio_core::session::{LibraryStatus, Session};

const BASE: &str = "// the staff everything inherits from\n(\n    version: 1,\n    type: \"WeaponStats\",\n    values: (\n        damage: 10.0,\n        cooldown: 1.0,\n        projectile: \"vfx/ember_bolt.vfx.ron\",\n    ),\n)\n";

fn project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("assets/data/weapons")).unwrap();
    fs::create_dir_all(dir.join("assets/vfx")).unwrap();
    fs::write(
        dir.join("Prism.toml"),
        "format = 1\n[project]\nname = \"demo\"\nprism = \"0.9\"\nbevy = \"0.20\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n",
    )
    .unwrap();
    fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    fs::write(dir.join("assets/data/weapons/staff_base.data.ron"), BASE).unwrap();
    fs::write(
        dir.join("assets/vfx/ember_bolt.vfx.ron"),
        "( name: \"bolt\" )\n",
    )
    .unwrap();
}

fn open(dir: &Path) -> Session {
    let mut s = Session::open(dir, None).unwrap();
    assert_eq!(
        s.wait_library(Duration::from_secs(30)),
        LibraryStatus::Ready
    );
    s
}

fn p(s: &str) -> Vec<String> {
    s.split('.').map(str::to_string).collect()
}

#[test]
fn a_new_child_inherits_and_edits_are_one_line_each() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut s = open(&root);
    let base = "data/weapons/staff_base.data.ron";
    let made = s
        .create_data("data/weapons", "ember_staff", "WeaponStats", Some(base))
        .unwrap();
    assert!(made.label.contains("ember_staff"), "{}", made.label);
    let child = "data/weapons/ember_staff.data.ron";
    let text = fs::read_to_string(root.join("assets").join(child)).unwrap();
    assert!(text.contains("parent: \"data/weapons/staff_base.data.ron\""));
    // tracked in the catalog like any new asset
    assert!(
        fs::read_to_string(root.join("assets/catalog.ron"))
            .unwrap()
            .contains(child)
    );
    // a plain one, no parent
    s.create_data("data", "lone", "WeaponStats", None).unwrap();
    assert!(
        !fs::read_to_string(root.join("assets/data/lone.data.ron"))
            .unwrap()
            .contains("parent:")
    );
    // a name that exists is refused
    assert!(
        s.create_data("data/weapons", "ember_staff", "WeaponStats", None)
            .is_err()
    );

    // open the child as a document and resolve it through the cache
    let rel = s.docs_mut().open(root.join("assets").join(child)).unwrap();
    let cache = DataCache::default();
    let project = s.project().clone();
    let abs = move |a: &str| project.resolve_asset(a);
    {
        let loader = cache.loader(s.docs(), &abs);
        let asset = read(s.docs().get(&rel).unwrap()).unwrap();
        let r = data::resolve(&asset, child, &loader);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        assert_eq!(r.value.at(&p("damage")), Some(&Value::Float(10.0)));
        assert_eq!(
            source_of(&r.layers, &p("damage")),
            Source::Inherited(base.into())
        );
    }

    // an edit is a few lines at most; the document is the truth, saved or not
    let before = s.docs().get(&rel).unwrap().text().to_string();
    set_field(
        s.docs_mut().get_mut(&rel).unwrap(),
        &p("damage"),
        &Value::Float(14.0),
        None,
    )
    .unwrap();
    let after = s.docs().get(&rel).unwrap().text().to_string();
    assert!(after.contains("damage: 14.0"), "{after}");
    let (removed, added) = prism_doc::diff_lines(&before, &after);
    assert!(
        removed <= 1 && added <= 1,
        "`values: ()` became one line: {removed} out, {added} in\n{after}"
    );
    {
        let loader = cache.loader(s.docs(), &abs);
        let asset = read(s.docs().get(&rel).unwrap()).unwrap();
        let r = data::resolve(&asset, child, &loader);
        assert_eq!(r.value.at(&p("damage")), Some(&Value::Float(14.0)));
        assert_eq!(source_of(&r.layers, &p("damage")), Source::Overridden);
    }
    // editing the PARENT (an open, unsaved document) changes what the child resolves to
    let base_rel = s.docs_mut().open(root.join("assets").join(base)).unwrap();
    set_field(
        s.docs_mut().get_mut(&base_rel).unwrap(),
        &p("cooldown"),
        &Value::Float(0.4),
        None,
    )
    .unwrap();
    {
        let loader = cache.loader(s.docs(), &abs);
        let asset = read(s.docs().get(&rel).unwrap()).unwrap();
        let r = data::resolve(&asset, child, &loader);
        assert_eq!(r.value.at(&p("cooldown")), Some(&Value::Float(0.4)));
    }
    // revert, and one undo brings the line back
    assert_eq!(
        revert(s.docs_mut().get_mut(&rel).unwrap(), &p("damage")).unwrap(),
        1
    );
    assert!(s.docs_mut().get_mut(&rel).unwrap().undo());
    assert_eq!(s.docs().get(&rel).unwrap().text(), after);
}

#[test]
fn where_used_lists_children_and_whoever_names_the_asset() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut s = open(&root);
    let base = "data/weapons/staff_base.data.ron";
    s.create_data("data/weapons", "ember_staff", "WeaponStats", Some(base))
        .unwrap();
    s.create_data("data/weapons", "frost_staff", "WeaponStats", Some(base))
        .unwrap();
    let used = s.with_library(|l| l.used_by(base)).unwrap();
    let who: Vec<&str> = used.iter().map(|u| u.path.as_str()).collect();
    assert_eq!(
        who,
        [
            "data/weapons/ember_staff.data.ron",
            "data/weapons/frost_staff.data.ron"
        ]
    );
    // the base uses its projectile asset
    let uses = s.with_library(|l| l.uses(base)).unwrap();
    assert!(
        uses.iter()
            .any(|u| u.target == "vfx/ember_bolt.vfx.ron" && u.resolved)
    );
}

#[test]
fn prism_check_reports_a_broken_chain_with_a_line_and_no_duplicate_for_a_missing_parent() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let w = |name: &str, text: &str| fs::write(root.join("assets/data").join(name), text).unwrap();
    w(
        "a.data.ron",
        "(\n    type: \"W\",\n    parent: \"data/b.data.ron\",\n)\n",
    );
    w(
        "b.data.ron",
        "(\n    type: \"W\",\n    parent: \"data/a.data.ron\",\n)\n",
    );
    w(
        "gone.data.ron",
        "(\n    type: \"W\",\n    parent: \"data/nothing.data.ron\",\n)\n",
    );
    w("untyped.data.ron", "( values: ( x: 1 ) )\n");
    w(
        "mixed.data.ron",
        "(\n    type: \"Other\",\n    parent: \"data/weapons/staff_base.data.ron\",\n)\n",
    );
    w("broken.data.ron", "( values: (\n");
    let s = open(&root);
    let report = check_project(s.project(), s.registry());
    let by = |code: &str| {
        report
            .problems
            .iter()
            .filter(|p| p.code == code)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        by("data/cycle").len(),
        2,
        "both files of the loop: {:?}",
        report.problems
    );
    assert_eq!(by("data/cycle")[0].line, Some(3));
    assert_eq!(by("data/no-type").len(), 1);
    assert_eq!(by("data/type-mismatch").len(), 1);
    assert_eq!(by("data/type-mismatch")[0].line, Some(2));
    assert_eq!(by("data/invalid").len(), 1);
    // the missing parent is the dangling reference's job: one problem, not two
    assert!(by("data/parent-missing").is_empty());
    assert!(report.problems.iter().any(
        |p| p.code == "refs/dangling" && p.file.as_deref() == Some("assets/data/gone.data.ron")
    ));
    assert!(
        by("data/cycle")
            .iter()
            .all(|p| p.severity == Severity::Error)
    );
    // a healthy project has none
    let dir2 = tempfile::tempdir().unwrap();
    let root2 = dir2.path().join("demo");
    project(&root2);
    let s2 = open(&root2);
    let ok = check_project(s2.project(), s2.registry());
    assert!(
        !ok.problems.iter().any(|p| p.code.starts_with("data/")),
        "{:?}",
        ok.problems
    );
}
