//! `assets/catalog.ron`: one line per asset, `guid -> (path, kind, hash)`, sorted by GUID so two
//! branches adding assets merge cleanly (proposal §1.3.3).
//!
//! References in files are *paths*; the GUID exists only so a move made outside the Studio can be
//! repaired (§1.3.2). Losing the catalog costs only move tracking, and it is rebuildable from the
//! tree.
//!
//! The writer never aligns columns: padding to the longest path would rewrite neighbouring lines
//! when one path grows. A file the Studio did not change is not rewritten ([`Catalog::save`]).

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Deserialize;
use serde::de::{self, Deserializer, Visitor};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result, SourceError};
use crate::kind::KindId;
use crate::util::hex;
use crate::versions::CATALOG_VERSION;

/// `c1d9-4f02`: 32 random-looking bits, unique within one catalog.
pub type Guid = String;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    /// The asset path, relative to the primary asset root.
    pub path: String,
    pub kind: KindId,
    /// Content hash (see [`crate::scan::hash_bytes`]).
    pub hash: String,
    /// The package this file was installed from, if any (see [`Origin`]).
    pub origin: Option<Origin>,
}

/// Where an asset came from: a file a package copied into `assets/packages/<id>/` on install.
/// The catalog is how the Studio knows the file is a package's and not the project's own: an
/// update brings it to the new version unless it was edited (its hash is no longer `source`), and
/// uninstall removes it (an edited one stays, as the project's own file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    /// The package id: `prism.dungeon-gen`.
    pub package: String,
    /// The version it was installed at.
    pub version: String,
    /// The hash of the file as the package wrote it ([`crate::scan::hash_bytes`]). A file whose
    /// hash is another was edited.
    pub source: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalog {
    entries: BTreeMap<Guid, CatalogEntry>,
}

#[derive(Deserialize)]
struct RawCatalog {
    version: u32,
    assets: BTreeMap<String, RawEntry>,
}

#[derive(Deserialize)]
struct RawEntry {
    path: String,
    #[serde(deserialize_with = "ident_or_string")]
    kind: String,
    hash: String,
    #[serde(default)]
    origin: RawOrigin,
}

/// `origin: ( package: "…", version: "…", source: "…" )`; absent for a project's own file.
#[derive(Deserialize, Default)]
struct RawOrigin {
    #[serde(default)]
    package: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    source: String,
}

/// RON writes `kind: Material`; accept that and a quoted string.
fn ident_or_string<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    struct V;
    impl Visitor<'_> for V {
        type Value = String;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a kind name such as `Material`")
        }
        fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<String, E> {
            Ok(v.to_string())
        }
    }
    d.deserialize_identifier(V)
}

impl Catalog {
    pub fn parse(file: &Path, text: &str) -> Result<Catalog> {
        let raw: RawCatalog = ron::from_str(text).map_err(|e| {
            Error::Source(SourceError {
                file: file.to_path_buf(),
                line: Some(e.span.start.line),
                column: Some(e.span.start.col),
                message: e.code.to_string(),
            })
        })?;
        if raw.version > CATALOG_VERSION {
            return Err(Error::NewerFormat {
                file: file.to_path_buf(),
                found: raw.version,
                supported: CATALOG_VERSION,
            });
        }
        let entries = raw
            .assets
            .into_iter()
            .map(|(guid, e)| {
                (
                    guid,
                    CatalogEntry {
                        path: e.path,
                        kind: KindId::new(e.kind),
                        hash: e.hash,
                        origin: (!e.origin.package.is_empty()).then_some(Origin {
                            package: e.origin.package,
                            version: e.origin.version,
                            source: e.origin.source,
                        }),
                    },
                )
            })
            .collect();
        Ok(Catalog { entries })
    }

    /// Read the catalog; a missing file is an error (see [`Catalog::load_or_empty`]).
    pub fn load(path: &Path) -> Result<Catalog> {
        let text = std::fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
        Self::parse(path, &text)
    }

    pub fn load_or_empty(path: &Path) -> Result<Catalog> {
        if path.exists() {
            Self::load(path)
        } else {
            Ok(Catalog::default())
        }
    }

    /// The canonical text: header comment, entries sorted by GUID, one per line.
    pub fn to_ron(&self) -> String {
        let mut out = String::from(
            "// assets/catalog.ron: written by the Studio, rebuildable from the tree (losing it costs only move tracking)\n(\n    version: 1,\n",
        );
        if self.entries.is_empty() {
            out.push_str("    assets: {},\n");
        } else {
            out.push_str("    assets: {\n");
            for (guid, e) in &self.entries {
                let origin = e.origin.as_ref().map_or(String::new(), |o| {
                    format!(
                        ", origin: ( package: {}, version: {}, source: {} )",
                        quote(&o.package),
                        quote(&o.version),
                        quote(&o.source)
                    )
                });
                out.push_str(&format!(
                    "        {}: ( path: {}, kind: {}, hash: {}{origin} ),\n",
                    quote(guid),
                    quote(&e.path),
                    e.kind,
                    quote(&e.hash)
                ));
            }
            out.push_str("    },\n");
        }
        out.push_str(")\n");
        out
    }

    /// Write the canonical text if it differs from what is on disk. Returns whether it wrote.
    pub fn save(&self, path: &Path) -> Result<bool> {
        let text = self.to_ron();
        if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
            return Ok(false);
        }
        crate::util::write_atomic(path, text.as_bytes()).map_err(|e| Error::io(path, e))?;
        Ok(true)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Guid, &CatalogEntry)> {
        self.entries.iter()
    }

    pub fn get(&self, guid: &str) -> Option<&CatalogEntry> {
        self.entries.get(guid)
    }

    pub fn by_path(&self, path: &str) -> Option<(&Guid, &CatalogEntry)> {
        self.entries.iter().find(|(_, e)| e.path == path)
    }

    /// `path → guid` for fast repeated lookups.
    pub fn path_index(&self) -> HashMap<&str, &Guid> {
        self.entries
            .iter()
            .map(|(g, e)| (e.path.as_str(), g))
            .collect()
    }

    /// Paths that more than one GUID claims (a bad merge), with the GUIDs.
    pub fn duplicate_paths(&self) -> Vec<(String, Vec<Guid>)> {
        let mut by_path: BTreeMap<&str, Vec<Guid>> = BTreeMap::new();
        for (guid, e) in &self.entries {
            by_path.entry(&e.path).or_default().push(guid.clone());
        }
        by_path
            .into_iter()
            .filter(|(_, guids)| guids.len() > 1)
            .map(|(p, g)| (p.to_string(), g))
            .collect()
    }

    pub fn insert(&mut self, guid: Guid, entry: CatalogEntry) {
        self.entries.insert(guid, entry);
    }

    /// Add an asset under a fresh GUID.
    pub fn insert_new(&mut self, entry: CatalogEntry) -> Guid {
        let guid = self.fresh_guid(&entry.path);
        self.entries.insert(guid.clone(), entry);
        guid
    }

    pub fn take(&mut self, guid: &str) -> Option<CatalogEntry> {
        self.entries.remove(guid)
    }

    pub fn entry_mut(&mut self, guid: &str) -> Option<&mut CatalogEntry> {
        self.entries.get_mut(guid)
    }

    fn fresh_guid(&self, salt: &str) -> Guid {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        loop {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let mut hasher = Sha256::new();
            hasher.update(nanos.to_le_bytes());
            hasher.update(COUNTER.fetch_add(1, Ordering::Relaxed).to_le_bytes());
            hasher.update(std::process::id().to_le_bytes());
            hasher.update(salt.as_bytes());
            let digest = hex(&hasher.finalize()[..4]);
            let guid = format!("{}-{}", &digest[..4], &digest[4..]);
            if !self.entries.contains_key(&guid) {
                return guid;
            }
        }
    }
}

fn quote(s: &str) -> String {
    ron::to_string(s).unwrap_or_else(|_| format!("{s:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::kinds;

    const SAMPLE: &str = r#"// assets/catalog.ron: written by the Studio, rebuildable from the tree (losing it costs only move tracking)
(
    version: 1,
    assets: {
        "c1d9-4f02": ( path: "materials/rock.mat.ron", kind: Material, hash: "9a1f3c9a1f3c" ),
        "e7b0-1a55": ( path: "scenes/prefabs/crystal_pedestal.prefab.ron", kind: Prefab, hash: "04be7704be77" ),
        "f2a8-9d31": ( path: "textures/moss.png", kind: Texture, hash: "77c0aa77c0aa" ),
    },
)
"#;

    fn entry(path: &str, kind: KindId, hash: &str) -> CatalogEntry {
        CatalogEntry {
            path: path.into(),
            kind,
            hash: hash.into(),
            origin: None,
        }
    }

    #[test]
    fn parses_the_proposal_format_and_writes_it_back_identically() {
        let cat = Catalog::parse(Path::new("catalog.ron"), SAMPLE).unwrap();
        assert_eq!(cat.len(), 3);
        let (guid, e) = cat.by_path("textures/moss.png").unwrap();
        assert_eq!(guid, "f2a8-9d31");
        assert_eq!(e.kind, kinds::TEXTURE);
        assert_eq!(cat.to_ron(), SAMPLE);
    }

    #[test]
    fn empty_catalog_round_trips() {
        let text = Catalog::default().to_ron();
        assert!(
            Catalog::parse(Path::new("c.ron"), &text)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn entries_are_written_sorted_by_guid() {
        let mut cat = Catalog::default();
        cat.insert("zzzz-0000".into(), entry("a", kinds::MATERIAL, "h"));
        cat.insert("aaaa-0000".into(), entry("b", kinds::MATERIAL, "h"));
        let out = cat.to_ron();
        assert!(out.find("aaaa-0000").unwrap() < out.find("zzzz-0000").unwrap());
    }

    #[test]
    fn paths_with_quotes_survive() {
        let mut cat = Catalog::default();
        cat.insert(
            "aaaa-0000".into(),
            entry("we\"ird\\name.png", kinds::TEXTURE, "h"),
        );
        let back = Catalog::parse(Path::new("c.ron"), &cat.to_ron()).unwrap();
        assert_eq!(back, cat);
    }

    #[test]
    fn errors_have_file_and_position() {
        let err = Catalog::parse(
            Path::new("assets/catalog.ron"),
            "(\n  version: 1,\n  assets: { \"a\": ( path: 3 ) },\n)",
        )
        .unwrap_err();
        let Error::Source(e) = err else {
            panic!("{err:?}")
        };
        assert_eq!(e.line, Some(3), "{e}");
        assert!(e.to_string().starts_with("assets/catalog.ron:3:"), "{e}");
    }

    #[test]
    fn a_newer_version_is_reported() {
        let err = Catalog::parse(Path::new("c.ron"), "(version: 7, assets: {})").unwrap_err();
        assert!(
            matches!(err, Error::NewerFormat { found: 7, .. }),
            "{err:?}"
        );
    }

    #[test]
    fn save_does_not_rewrite_an_unchanged_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("catalog.ron");
        let mut cat = Catalog::default();
        cat.insert_new(entry("a.mat.ron", kinds::MATERIAL, "h"));
        assert!(cat.save(&path).unwrap());
        assert!(!cat.save(&path).unwrap());
        assert_eq!(Catalog::load(&path).unwrap(), cat);
        cat.insert_new(entry("b.mat.ron", kinds::MATERIAL, "h"));
        assert!(cat.save(&path).unwrap());
    }

    #[test]
    fn fresh_guids_are_well_formed_and_unique() {
        let mut cat = Catalog::default();
        let mut seen = std::collections::HashSet::new();
        for i in 0..500 {
            let guid = cat.insert_new(entry(&format!("a{i}.mat.ron"), kinds::MATERIAL, "h"));
            assert_eq!(guid.len(), 9);
            assert_eq!(guid.as_bytes()[4], b'-');
            assert!(seen.insert(guid));
        }
    }

    #[test]
    fn duplicate_paths_are_found() {
        let mut cat = Catalog::default();
        cat.insert("aaaa-0001".into(), entry("a", kinds::MATERIAL, "h"));
        cat.insert("aaaa-0002".into(), entry("a", kinds::MATERIAL, "h"));
        cat.insert("aaaa-0003".into(), entry("b", kinds::MATERIAL, "h"));
        assert_eq!(
            cat.duplicate_paths(),
            vec![(
                "a".to_string(),
                vec!["aaaa-0001".to_string(), "aaaa-0002".to_string()]
            )]
        );
    }
}
