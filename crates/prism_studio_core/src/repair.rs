//! Detect and repair assets moved outside the Studio (proposal §1.3.2–1.3.3).
//!
//! *Moves made in the Studio* rewrite referrers in one undoable group; *moves made outside*
//! (Finder, `git mv`) leave a path in the catalog that no file has. [`reconcile`] compares the
//! catalog with a [`Scan`] and finds, for every vanished entry, the file that took its place:
//!
//! - **Exact**: a new file of the same kind with the same content hash. Repaired without asking
//!   when it is unambiguous (one candidate, or the file name tells identical files apart).
//! - **Likely / Possible**: the content changed too, so the candidates are ranked by file name
//!   and kind and the caller chooses.
//!
//! [`apply_moves`] re-points the catalog entry (the GUID stays) and rewrites every referrer by
//! splicing the new path over the old one, keeping the rest of the file byte for byte.
//! [`fix_all`] does the whole job for `prism check --fix`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use serde::Serialize;

use crate::catalog::{Catalog, CatalogEntry, Guid};
use crate::error::{Error, Result};
use crate::index::Index;
use crate::kind::{KindRegistry, RefClass};
use crate::project::Project;
use crate::scan::{FileInfo, Scan};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    /// Same kind and same content hash.
    Exact,
    /// Same kind and same file name, content changed.
    Likely,
    /// Same kind, a similar name.
    Possible,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub path: String,
    pub confidence: Confidence,
}

/// A catalog entry whose path no longer exists.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Vanished {
    pub guid: Guid,
    pub path: String,
    /// Best first, at most five.
    pub candidates: Vec<Candidate>,
    /// The new path when the move is unambiguous: repaired without asking.
    pub auto: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Reconciliation {
    /// Entries with no file, with what moved where.
    pub vanished: Vec<Vanished>,
    /// Files of the primary root that are not in the catalog (and are not a repaired move).
    pub untracked: Vec<String>,
    /// Entries whose file exists but whose hash or kind differs (the file was edited).
    pub stale: Vec<Guid>,
}

/// One move to apply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Move {
    pub guid: Guid,
    pub from: String,
    pub to: String,
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn stem(path: &str) -> &str {
    let name = file_name(path);
    name.split('.').next().unwrap_or(name)
}

/// Compare the catalog with the tree. Pure: nothing is written.
pub fn reconcile(catalog: &Catalog, scan: &Scan) -> Reconciliation {
    let by_path = catalog.path_index();
    let new_files: Vec<(&String, &FileInfo)> = scan
        .primary()
        .filter(|(p, _)| !by_path.contains_key(p.as_str()))
        .collect();

    let mut rec = Reconciliation::default();
    let mut vanished: Vec<(&Guid, &CatalogEntry)> = Vec::new();
    for (guid, entry) in catalog.iter() {
        match scan.files.get(&entry.path).filter(|f| f.root == 0) {
            Some(file) => {
                if file.hash != entry.hash || file.kind != entry.kind {
                    rec.stale.push(guid.clone());
                }
            }
            None => vanished.push((guid, entry)),
        }
    }

    // exact candidates per vanished entry, and how many entries claim each candidate
    let exact: Vec<Vec<&String>> = vanished
        .iter()
        .map(|(_, e)| {
            new_files
                .iter()
                .filter(|(_, f)| f.kind == e.kind && f.hash == e.hash)
                .map(|(p, _)| *p)
                .collect()
        })
        .collect();
    let mut claims: HashMap<&String, usize> = HashMap::new();
    for list in &exact {
        for p in list {
            *claims.entry(*p).or_default() += 1;
        }
    }
    // identical files moved together: the file name tells them apart when it is kept
    let name_claims = |name: &str, cand: &String| {
        vanished
            .iter()
            .zip(&exact)
            .filter(|((_, e), list)| file_name(&e.path) == name && list.contains(&cand))
            .count()
    };

    let mut taken: HashSet<&String> = HashSet::new();
    let mut autos: Vec<Option<&String>> = Vec::new();
    for ((_, entry), list) in vanished.iter().zip(&exact) {
        let auto = match list.as_slice() {
            [only] if claims[*only] == 1 => Some(*only),
            [] => None,
            many => {
                let same_name: Vec<&&String> = many
                    .iter()
                    .filter(|c| {
                        file_name(c) == file_name(&entry.path)
                            && name_claims(file_name(&entry.path), c) == 1
                    })
                    .collect();
                match same_name.as_slice() {
                    [one] => Some(**one),
                    _ => None,
                }
            }
        };
        if let Some(p) = auto {
            taken.insert(p);
        }
        autos.push(auto);
    }

    for (((guid, entry), list), auto) in vanished.iter().zip(&exact).zip(&autos) {
        let mut candidates: Vec<(u8, Candidate)> = Vec::new();
        for (path, file) in &new_files {
            if file.kind != entry.kind || (taken.contains(path) && Some(*path) != *auto) {
                continue;
            }
            let (rank, confidence) = if list.contains(path) {
                (
                    u8::from(file_name(path) != file_name(&entry.path)),
                    Confidence::Exact,
                )
            } else if file_name(path) == file_name(&entry.path) {
                (2, Confidence::Likely)
            } else if stem(path).contains(stem(&entry.path))
                || stem(&entry.path).contains(stem(path))
            {
                (3, Confidence::Possible)
            } else {
                (4, Confidence::Possible)
            };
            candidates.push((
                rank,
                Candidate {
                    path: (*path).clone(),
                    confidence,
                },
            ));
        }
        candidates.sort_by(|a, b| (a.0, &a.1.path).cmp(&(b.0, &b.1.path)));
        candidates.truncate(5);
        rec.vanished.push(Vanished {
            guid: (*guid).clone(),
            path: entry.path.clone(),
            candidates: candidates.into_iter().map(|(_, c)| c).collect(),
            auto: auto.cloned(),
        });
    }

    rec.untracked = new_files
        .iter()
        .map(|(p, _)| (*p).clone())
        .filter(|p| !taken.contains(p))
        .collect();
    rec
}

impl Reconciliation {
    /// The unambiguous moves.
    pub fn auto_moves(&self) -> Vec<Move> {
        self.vanished
            .iter()
            .filter_map(|v| {
                v.auto.as_ref().map(|to| Move {
                    guid: v.guid.clone(),
                    from: v.path.clone(),
                    to: to.clone(),
                })
            })
            .collect()
    }

    /// The unambiguous moves plus the caller's choices (`guid → new path`, which must be one of
    /// that entry's candidates).
    pub fn moves_with(&self, choices: &BTreeMap<Guid, String>) -> Result<Vec<Move>> {
        let mut moves = self.auto_moves();
        for (guid, to) in choices {
            let v = self
                .vanished
                .iter()
                .find(|v| &v.guid == guid)
                .ok_or_else(|| Error::Other(format!("{guid} is not a vanished asset")))?;
            if v.auto.is_some() {
                continue;
            }
            if !v.candidates.iter().any(|c| &c.path == to) {
                return Err(Error::Other(format!(
                    "{to} is not a candidate for {}",
                    v.path
                )));
            }
            moves.push(Move {
                guid: guid.clone(),
                from: v.path.clone(),
                to: to.clone(),
            });
        }
        let mut targets = HashSet::new();
        if let Some(m) = moves.iter().find(|m| !targets.insert(&m.to)) {
            return Err(Error::Other(format!(
                "two assets cannot both move to {}",
                m.to
            )));
        }
        Ok(moves)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RepairReport {
    pub moved: Vec<Move>,
    /// `(referrer, number of references rewritten)`.
    pub rewritten: Vec<(String, usize)>,
    /// References that could not be rewritten, with why (a module reference, or a file that
    /// changed since the index was built).
    pub skipped: Vec<String>,
}

/// `(span of the old path in the referrer, old path, new path)`.
type Edit<'a> = (Range<usize>, &'a str, &'a str);

/// Re-point catalog entries and rewrite every referrer of the moved paths.
///
/// `index` and `scan` must describe the tree as it is now (the files already moved). The
/// referrers' catalog hashes become stale; [`refresh_hashes`] fixes that.
pub fn apply_moves(
    project: &Project,
    catalog: &mut Catalog,
    index: &Index,
    scan: &Scan,
    moves: &[Move],
) -> Result<RepairReport> {
    let mut report = RepairReport::default();
    // referrer → what to rewrite in it
    let mut edits: BTreeMap<&str, Vec<Edit<'_>>> = BTreeMap::new();
    for mv in moves {
        for (from, r) in index.references_to(&mv.from) {
            if r.class != RefClass::Path {
                report.skipped.push(format!(
                    "{from}:{}:{}: `{}` is a module reference",
                    r.line, r.column, mv.from
                ));
                continue;
            }
            edits
                .entry(from)
                .or_default()
                .push((r.span.clone(), &mv.from, &mv.to));
        }
    }
    for (referrer, mut list) in edits {
        let Some(info) = scan.files.get(referrer) else {
            continue;
        };
        let path = project.asset_roots()[info.root].file(referrer);
        let mut text = std::fs::read_to_string(&path).map_err(|e| Error::io(&path, e))?;
        list.sort_by_key(|e| std::cmp::Reverse(e.0.start));
        let mut done = 0;
        for (span, old, new) in list {
            if text.get(span.clone()) == Some(old) {
                text.replace_range(span, new);
                done += 1;
            } else {
                report.skipped.push(format!(
                    "{referrer}: the file changed since it was indexed, `{old}` not rewritten"
                ));
            }
        }
        if done > 0 {
            crate::util::write_atomic(&path, text.as_bytes()).map_err(|e| Error::io(&path, e))?;
            report.rewritten.push((referrer.to_string(), done));
        }
    }
    for mv in moves {
        if let (Some(entry), Some(file)) = (catalog.entry_mut(&mv.guid), scan.files.get(&mv.to)) {
            entry.path = mv.to.clone();
            entry.hash = file.hash.clone();
            entry.kind = file.kind.clone();
        }
        report.moved.push(mv.clone());
    }
    Ok(report)
}

/// Bring `hash` and `kind` of the entries in line with the files. Returns how many changed.
pub fn refresh_hashes(catalog: &mut Catalog, scan: &Scan) -> usize {
    let mut changed = 0;
    let guids: Vec<Guid> = catalog.iter().map(|(g, _)| g.clone()).collect();
    for guid in guids {
        let Some(entry) = catalog.entry_mut(&guid) else {
            continue;
        };
        if let Some(file) = scan.files.get(&entry.path).filter(|f| f.root == 0)
            && (entry.hash != file.hash || entry.kind != file.kind)
        {
            entry.hash = file.hash.clone();
            entry.kind = file.kind.clone();
            changed += 1;
        }
    }
    changed
}

/// Add `paths` to the catalog under fresh GUIDs.
pub fn track(catalog: &mut Catalog, scan: &Scan, paths: &[String]) -> usize {
    let mut added = 0;
    for path in paths {
        if let Some(file) = scan.files.get(path) {
            catalog.insert_new(CatalogEntry {
                path: path.clone(),
                kind: file.kind.clone(),
                hash: file.hash.clone(),
                origin: None,
            });
            added += 1;
        }
    }
    added
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FixReport {
    pub repair: RepairReport,
    /// Paths added to the catalog.
    pub added: Vec<String>,
    /// Entries dropped: no file, and nothing that looks like where it went.
    pub dropped: Vec<String>,
    /// Entries with candidates that need a choice (left untouched).
    pub ambiguous: Vec<Vanished>,
    pub hashes_refreshed: usize,
    pub catalog_written: bool,
}

/// What `prism check --fix` does: repair the unambiguous moves (and rewrite their referrers),
/// drop the entries of deleted assets, track new assets, refresh hashes, save the catalog.
/// Ambiguous moves are reported and left alone.
pub fn fix_all(project: &Project, registry: &KindRegistry) -> Result<FixReport> {
    let catalog_path = project.catalog_path();
    let mut catalog = Catalog::load_or_empty(&catalog_path)?;
    let mut scan = Scan::run(project, registry, None)?;
    let index = Index::build(project, registry, &scan);

    let rec = reconcile(&catalog, &scan);
    let mut report = FixReport {
        repair: apply_moves(project, &mut catalog, &index, &scan, &rec.auto_moves())?,
        ..FixReport::default()
    };
    // the referrers changed on disk
    scan = Scan::run(project, registry, Some(&scan))?;

    let rec = reconcile(&catalog, &scan);
    for v in rec.vanished {
        if v.candidates.is_empty() {
            catalog.take(&v.guid);
            report.dropped.push(v.path);
        } else {
            report.ambiguous.push(v);
        }
    }
    // a file that is the likely new home of an ambiguous move stays untracked, so the choice
    // can still be made
    let held: HashSet<&str> = report
        .ambiguous
        .iter()
        .flat_map(|v| &v.candidates)
        .filter(|c| c.confidence <= Confidence::Likely)
        .map(|c| c.path.as_str())
        .collect();
    let to_track: Vec<String> = rec
        .untracked
        .iter()
        .filter(|p| !held.contains(p.as_str()))
        .cloned()
        .collect();
    track(&mut catalog, &scan, &to_track);
    report.added = to_track;
    report.hashes_refreshed = refresh_hashes(&mut catalog, &scan);
    if let Some(dir) = catalog_path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
    }
    report.catalog_written = catalog.save(&catalog_path)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::index::tests::put;
    use crate::project::tests::temp_project;

    fn assets(project: &Project) -> std::path::PathBuf {
        project.root().join("assets")
    }

    fn mv(project: &Project, from: &str, to: &str) {
        let to = assets(project).join(to);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(assets(project).join(from), to).unwrap();
    }

    /// A project with a catalog that tracks every asset.
    fn tracked(files: &[(&str, &str)]) -> (tempfile::TempDir, Project, KindRegistry) {
        let (g, project) = temp_project();
        for (p, t) in files {
            put(&project, p, t);
        }
        let reg = KindRegistry::builtin();
        fix_all(&project, &reg).unwrap();
        (g, project, reg)
    }

    fn state(project: &Project, reg: &KindRegistry) -> (Catalog, Scan, Index) {
        let catalog = Catalog::load(&project.catalog_path()).unwrap();
        let scan = Scan::run(project, reg, None).unwrap();
        let index = Index::build(project, reg, &scan);
        (catalog, scan, index)
    }

    #[test]
    fn fix_all_tracks_a_fresh_tree_and_is_then_a_no_op() {
        let (_g, project, reg) = tracked(&[
            ("materials/rock.mat.ron", "()"),
            ("textures/moss.png", "png"),
        ]);
        let (catalog, scan, _) = state(&project, &reg);
        assert_eq!(catalog.len(), 2);
        let rec = reconcile(&catalog, &scan);
        assert_eq!(rec, Reconciliation::default());
        let again = fix_all(&project, &reg).unwrap();
        assert!(!again.catalog_written, "{again:?}");
    }

    #[test]
    fn an_external_move_is_repaired_by_hash_and_referrers_are_rewritten() {
        let (_g, project, reg) = tracked(&[
            ("textures/moss.png", "moss-bytes"),
            (
                "materials/rock.mat.ron",
                "// keep me\n(\n    textures: ( albedo: \"textures/moss.png\" ),\n    other: \"textures/moss.png\",\n)\n",
            ),
        ]);
        let guid = state(&project, &reg)
            .0
            .by_path("textures/moss.png")
            .unwrap()
            .0
            .clone();
        mv(&project, "textures/moss.png", "textures/stone/moss.png");

        let (catalog, scan, index) = state(&project, &reg);
        // the move shows as dangling references and as a candidate with the same content
        assert_eq!(index.dangling().len(), 2);
        let rec = reconcile(&catalog, &scan);
        assert_eq!(rec.vanished.len(), 1);
        assert_eq!(
            rec.vanished[0].auto.as_deref(),
            Some("textures/stone/moss.png")
        );
        assert_eq!(rec.vanished[0].candidates[0].confidence, Confidence::Exact);
        assert!(rec.untracked.is_empty(), "the moved file is not 'new'");

        let report = fix_all(&project, &reg).unwrap();
        assert_eq!(report.repair.moved.len(), 1);
        assert_eq!(
            report.repair.rewritten,
            [("materials/rock.mat.ron".to_string(), 2)]
        );
        assert!(report.dropped.is_empty() && report.added.is_empty());

        let text = fs::read_to_string(assets(&project).join("materials/rock.mat.ron")).unwrap();
        assert_eq!(
            text,
            "// keep me\n(\n    textures: ( albedo: \"textures/stone/moss.png\" ),\n    other: \"textures/stone/moss.png\",\n)\n"
        );
        let (catalog, _, index) = state(&project, &reg);
        assert!(index.dangling().is_empty());
        let (new_guid, entry) = catalog.by_path("textures/stone/moss.png").unwrap();
        assert_eq!(new_guid, &guid, "the GUID survives the move");
        assert_eq!(entry.kind, crate::kind::kinds::TEXTURE);
        assert!(catalog.by_path("textures/moss.png").is_none());
    }

    #[test]
    fn identical_files_moved_together_are_told_apart_by_name() {
        let (_g, project, reg) = tracked(&[("a/x.png", "same"), ("b/y.png", "same")]);
        mv(&project, "a/x.png", "c/x.png");
        mv(&project, "b/y.png", "d/y.png");
        let (catalog, scan, _) = state(&project, &reg);
        let rec = reconcile(&catalog, &scan);
        let mut autos: Vec<_> = rec
            .auto_moves()
            .into_iter()
            .map(|m| (m.from, m.to))
            .collect();
        autos.sort();
        assert_eq!(
            autos,
            [
                ("a/x.png".into(), "c/x.png".into()),
                ("b/y.png".into(), "d/y.png".into())
            ]
        );
    }

    #[test]
    fn identical_files_renamed_are_ambiguous_until_the_user_chooses() {
        let (_g, project, reg) = tracked(&[("a.png", "same"), ("b.png", "same")]);
        mv(&project, "a.png", "p.png");
        mv(&project, "b.png", "q.png");
        let (catalog, scan, _) = state(&project, &reg);
        let rec = reconcile(&catalog, &scan);
        assert!(rec.auto_moves().is_empty());
        assert!(rec.vanished.iter().all(
            |v| v.candidates.len() == 2 && v.candidates[0].confidence == Confidence::Exact
        ));

        let fix = fix_all(&project, &reg).unwrap();
        assert_eq!(fix.ambiguous.len(), 2, "left for the user");
        assert!(fix.dropped.is_empty());

        let (catalog, scan, index) = state(&project, &reg);
        let rec = reconcile(&catalog, &scan);
        let a = catalog.by_path("a.png").unwrap().0.clone();
        let b = catalog.by_path("b.png").unwrap().0.clone();
        let choices = BTreeMap::from([
            (a.clone(), "p.png".to_string()),
            (b.clone(), "q.png".to_string()),
        ]);
        let moves = rec.moves_with(&choices).unwrap();
        let mut catalog = catalog;
        apply_moves(&project, &mut catalog, &index, &scan, &moves).unwrap();
        assert_eq!(catalog.get(&a).unwrap().path, "p.png");
        assert_eq!(catalog.get(&b).unwrap().path, "q.png");
        // choices are validated
        let bad = BTreeMap::from([(a, "nonsense.png".to_string())]);
        assert!(rec.moves_with(&bad).is_err());
    }

    #[test]
    fn a_moved_and_edited_file_is_a_likely_candidate_never_automatic() {
        let (_g, project, reg) = tracked(&[
            ("materials/rock.mat.ron", "(v: 1)"),
            ("materials/other.mat.ron", "(v: 3)"),
        ]);
        mv(&project, "materials/rock.mat.ron", "stone/rock.mat.ron");
        fs::write(assets(&project).join("stone/rock.mat.ron"), "(v: 2)").unwrap();
        let (catalog, scan, _) = state(&project, &reg);
        let rec = reconcile(&catalog, &scan);
        assert_eq!(rec.vanished.len(), 1);
        assert!(rec.vanished[0].auto.is_none());
        assert_eq!(
            rec.vanished[0].candidates,
            [Candidate {
                path: "stone/rock.mat.ron".into(),
                confidence: Confidence::Likely
            }]
        );
        assert_eq!(rec.untracked, ["stone/rock.mat.ron"]);
    }

    #[test]
    fn a_deleted_asset_is_dropped_from_the_catalog() {
        let (_g, project, reg) =
            tracked(&[("textures/gone.png", "g"), ("textures/stays.png", "s")]);
        let trash = tempfile::tempdir().unwrap();
        fs::rename(
            assets(&project).join("textures/gone.png"),
            trash.path().join("gone.png"),
        )
        .unwrap();
        let report = fix_all(&project, &reg).unwrap();
        assert_eq!(report.dropped, ["textures/gone.png"]);
        let (catalog, _, _) = state(&project, &reg);
        assert_eq!(catalog.len(), 1);
    }

    #[test]
    fn edits_only_refresh_the_hash() {
        let (_g, project, reg) = tracked(&[("a.mat.ron", "1")]);
        put(&project, "a.mat.ron", "2");
        let (catalog, scan, _) = state(&project, &reg);
        assert_eq!(reconcile(&catalog, &scan).stale.len(), 1);
        let report = fix_all(&project, &reg).unwrap();
        assert_eq!(report.hashes_refreshed, 1);
        let (catalog, scan, _) = state(&project, &reg);
        assert!(reconcile(&catalog, &scan).stale.is_empty());
    }

    #[test]
    fn module_references_are_not_rewritten() {
        let (_g, project, reg) = tracked(&[
            ("scripts/ai/shade.gobo", ""),
            ("scripts/main.gobo", "use ai::shade;\n"),
        ]);
        mv(&project, "scripts/ai/shade.gobo", "scripts/ai/moved.gobo");
        let report = fix_all(&project, &reg).unwrap();
        assert_eq!(report.repair.moved.len(), 1);
        assert!(report.repair.rewritten.is_empty());
        assert_eq!(
            report.repair.skipped.len(),
            1,
            "{:?}",
            report.repair.skipped
        );
        assert_eq!(
            fs::read_to_string(assets(&project).join("scripts/main.gobo")).unwrap(),
            "use ai::shade;\n"
        );
    }
}
