//! The packages that ship in `packages/` have what the Marketplace shows: a description, a
//! README, the changelog of their version, a license and tags; the K5 packages also a picture.

use std::fs;
use std::path::Path;

use prism_studio_core::pkg::Package;
use prism_studio_core::pkg::registry::changelog_section;

const K5: [&str; 4] = [
    "prism.array-tool",
    "prism.dungeon-gen",
    "prism.material-pack",
    "prism.tilemap",
];

fn packages() -> Vec<std::path::PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("package.toml").is_file())
        .collect();
    v.sort();
    v
}

#[test]
fn every_first_party_package_is_valid_and_has_its_marketplace_text() {
    let mut problems = Vec::new();
    for dir in packages() {
        let pkg = match Package::load(&dir) {
            Ok(p) => p,
            Err(e) => {
                problems.push(format!("{}: {e}", dir.display()));
                continue;
            }
        };
        let m = &pkg.manifest;
        let id = &m.id;
        if m.description.trim().len() < 30 {
            problems.push(format!("{id}: no real description"));
        }
        if m.license.is_none() || m.tags.is_empty() || m.authors.is_empty() {
            problems.push(format!("{id}: license, tags and authors are expected"));
        }
        if fs::read_to_string(dir.join("README.md")).is_ok_and(|t| t.trim().is_empty())
            || !dir.join("README.md").is_file()
        {
            problems.push(format!("{id}: README.md"));
        }
        let log = fs::read_to_string(dir.join("CHANGELOG.md")).unwrap_or_default();
        if changelog_section(&log, &m.version).trim().is_empty() {
            problems.push(format!("{id}: no CHANGELOG section for {}", m.version));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn the_k5_packages_have_a_picture_for_their_card() {
    for id in K5 {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packages")
            .join(id);
        let pkg = Package::load(&dir).unwrap();
        let thumb = pkg
            .manifest
            .thumbnail
            .as_deref()
            .unwrap_or_else(|| panic!("{id} has no thumbnail"));
        assert!(dir.join(thumb).is_file(), "{id}: {thumb}");
    }
}
