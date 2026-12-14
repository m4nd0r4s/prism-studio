//! The dependency resolver (K1): **one version per package id, no conflicts**.
//!
//! Given what the project asks for (id and requirement) and a [`Source`] that lists the versions
//! of an id with their own dependencies, it picks one version for every package that is needed so
//! that every requirement holds. It prefers the newest version, except a version in `prefer` (the
//! lockfile's) that still fits, so installing a new package never upgrades another one. It
//! backtracks: if the newest `a` needs `b ^2` and the project needs `b ^1`, it tries an older `a`.
//! When nothing fits it says who asked for what.
//!
//! Deterministic: ids are visited in sorted order, versions newest first, so the same input is the
//! same answer (the lockfile is stable).

use std::collections::BTreeMap;

use super::package::PkgError;
use super::semver::{Version, VersionReq};

/// One published version of a package and what it needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub version: Version,
    pub depends: BTreeMap<String, VersionReq>,
}

/// Where the resolver looks versions up.
pub trait Source {
    /// Every known version of `id`, in any order. Empty: no such package.
    fn candidates(&self, id: &str) -> Vec<Candidate>;
}

impl<F: Fn(&str) -> Vec<Candidate>> Source for F {
    fn candidates(&self, id: &str) -> Vec<Candidate> {
        self(id)
    }
}

/// What the project itself asks for, named in messages.
pub const PROJECT: &str = "the project";

#[derive(Clone, Default)]
struct State {
    chosen: BTreeMap<String, Version>,
    /// Per id: who requires it and with what.
    wants: BTreeMap<String, Vec<(String, VersionReq)>>,
}

/// Picks the versions. `roots` are the project's requirements; `prefer` the versions to keep when
/// they still fit. The answer has every needed id, the roots and their dependencies, transitively.
pub fn resolve(
    roots: &[(String, VersionReq)],
    source: &dyn Source,
    prefer: &BTreeMap<String, Version>,
) -> Result<BTreeMap<String, Version>, PkgError> {
    let mut state = State::default();
    for (id, req) in roots {
        state
            .wants
            .entry(id.clone())
            .or_default()
            .push((PROJECT.to_string(), req.clone()));
    }
    solve(state, source, prefer).map(|s| s.chosen)
}

fn solve(
    state: State,
    source: &dyn Source,
    prefer: &BTreeMap<String, Version>,
) -> Result<State, PkgError> {
    let Some(id) = state
        .wants
        .keys()
        .find(|id| !state.chosen.contains_key(*id))
        .cloned()
    else {
        return Ok(state);
    };
    let wants = &state.wants[&id];
    let all = source.candidates(&id);
    if all.is_empty() {
        let by = wants
            .iter()
            .map(|(who, req)| format!("{who} wants {id} {req}"))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(PkgError::NotFound(format!(
            "no package `{id}` in the registry ({by})"
        )));
    }
    let mut fits: Vec<Candidate> = all
        .iter()
        .filter(|c| wants.iter().all(|(_, req)| req.matches(&c.version)))
        .cloned()
        .collect();
    fits.sort_by(|a, b| b.version.cmp(&a.version));
    if let Some(keep) = prefer.get(&id)
        && let Some(i) = fits.iter().position(|c| c.version == *keep)
    {
        let c = fits.remove(i);
        fits.insert(0, c);
    }
    if fits.is_empty() {
        let mut available: Vec<&Version> = all.iter().map(|c| &c.version).collect();
        available.sort_by(|a, b| b.cmp(a));
        let by = wants
            .iter()
            .map(|(who, req)| format!("{who} needs {id} {req}"))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(PkgError::Resolve(format!(
            "no version of {id} satisfies every requirement: {by} (available: {})",
            available
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    let mut last = None;
    for c in fits {
        let mut next = state.clone();
        next.chosen.insert(id.clone(), c.version.clone());
        let who = format!("{id} {}", c.version);
        let mut clash = None;
        for (dep, req) in &c.depends {
            if let Some(have) = next.chosen.get(dep)
                && !req.matches(have)
            {
                clash = Some(PkgError::Resolve(format!(
                    "{who} needs {dep} {req}, but {dep} {have} is already chosen for {}",
                    next.wants[dep]
                        .iter()
                        .map(|(w, r)| format!("{w} ({r})"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
                break;
            }
            next.wants
                .entry(dep.clone())
                .or_default()
                .push((who.clone(), req.clone()));
        }
        if let Some(e) = clash {
            last = Some(e);
            continue;
        }
        match solve(next, source, prefer) {
            Ok(done) => return Ok(done),
            Err(e) => last = Some(e),
        }
    }
    Err(last.expect("at least one candidate was tried"))
}

#[cfg(test)]
mod tests {
    use super::*;

    type Deps = &'static [(&'static str, &'static str)];
    type Spec<'a> = &'a [(&'static str, &'static str, Deps)];
    type Universe = BTreeMap<&'static str, Vec<(&'static str, Vec<(&'static str, &'static str)>)>>;

    fn universe(spec: Spec) -> Universe {
        let mut u: Universe = BTreeMap::new();
        for (id, v, deps) in spec {
            u.entry(id).or_default().push((v, deps.to_vec()));
        }
        u
    }

    fn src(u: &Universe) -> impl Source + '_ {
        move |id: &str| {
            u.get(id)
                .map(|vs| {
                    vs.iter()
                        .map(|(v, deps)| Candidate {
                            version: v.parse().unwrap(),
                            depends: deps
                                .iter()
                                .map(|(d, r)| (d.to_string(), r.parse().unwrap()))
                                .collect(),
                        })
                        .collect()
                })
                .unwrap_or_default()
        }
    }

    fn ask(id: &str, req: &str) -> (String, VersionReq) {
        (id.to_string(), req.parse().unwrap())
    }

    fn show(r: &BTreeMap<String, Version>) -> String {
        r.iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn it_picks_the_newest_and_follows_dependencies() {
        let u = universe(&[
            ("p.a", "1.0.0", &[("p.b", "^1")]),
            ("p.a", "1.1.0", &[("p.b", "^1")]),
            ("p.b", "1.0.0", &[]),
            ("p.b", "1.4.0", &[]),
            ("p.b", "2.0.0", &[]),
        ]);
        let r = resolve(&[ask("p.a", "^1")], &src(&u), &BTreeMap::new()).unwrap();
        assert_eq!(show(&r), "p.a=1.1.0 p.b=1.4.0");
    }

    #[test]
    fn it_keeps_the_pinned_version_when_it_still_fits() {
        let u = universe(&[("p.a", "1.0.0", &[]), ("p.a", "1.2.0", &[])]);
        let prefer = BTreeMap::from([("p.a".to_string(), "1.0.0".parse().unwrap())]);
        let r = resolve(&[ask("p.a", "^1")], &src(&u), &prefer).unwrap();
        assert_eq!(show(&r), "p.a=1.0.0", "install does not upgrade");
        // an update drops the preference
        let r = resolve(&[ask("p.a", "^1")], &src(&u), &BTreeMap::new()).unwrap();
        assert_eq!(show(&r), "p.a=1.2.0");
        // a pin that no longer fits is not forced
        let r = resolve(&[ask("p.a", "^1.1")], &src(&u), &prefer).unwrap();
        assert_eq!(show(&r), "p.a=1.2.0");
    }

    #[test]
    fn it_backtracks_to_an_older_version_that_fits() {
        let u = universe(&[
            ("p.a", "2.0.0", &[("p.b", "^2")]),
            ("p.a", "1.0.0", &[("p.b", "^1")]),
            ("p.b", "1.0.0", &[]),
            ("p.b", "2.0.0", &[]),
        ]);
        let r = resolve(
            &[ask("p.a", "*"), ask("p.b", "^1")],
            &src(&u),
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(show(&r), "p.a=1.0.0 p.b=1.0.0");
    }

    #[test]
    fn a_conflict_says_who_needs_what() {
        let u = universe(&[
            ("p.a", "1.0.0", &[("p.c", "^1")]),
            ("p.b", "1.0.0", &[("p.c", "^2")]),
            ("p.c", "1.0.0", &[]),
            ("p.c", "2.0.0", &[]),
        ]);
        let e = resolve(
            &[ask("p.a", "^1"), ask("p.b", "^1")],
            &src(&u),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(e.contains("p.c"), "{e}");
        assert!(e.contains("^1") && e.contains("^2"), "{e}");
        assert!(e.contains("p.a 1.0.0") && e.contains("p.b 1.0.0"), "{e}");
    }

    #[test]
    fn an_unsatisfiable_root_lists_what_exists() {
        let u = universe(&[("p.a", "1.0.0", &[]), ("p.a", "1.5.0", &[])]);
        let e = resolve(&[ask("p.a", "^2")], &src(&u), &BTreeMap::new())
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("the project needs p.a ^2") && e.contains("1.5.0, 1.0.0"),
            "{e}"
        );
        let e = resolve(&[ask("p.zzz", "*")], &src(&u), &BTreeMap::new())
            .unwrap_err()
            .to_string();
        assert!(e.contains("no package `p.zzz`"), "{e}");
    }

    #[test]
    fn a_missing_dependency_is_named() {
        let u = universe(&[("p.a", "1.0.0", &[("p.gone", "^1")])]);
        let e = resolve(&[ask("p.a", "*")], &src(&u), &BTreeMap::new())
            .unwrap_err()
            .to_string();
        assert!(e.contains("p.gone") && e.contains("p.a 1.0.0"), "{e}");
    }

    #[test]
    fn a_cycle_resolves_to_one_version_each() {
        let u = universe(&[
            ("p.a", "1.0.0", &[("p.b", "^1")]),
            ("p.b", "1.0.0", &[("p.a", "^1")]),
        ]);
        let r = resolve(&[ask("p.a", "*")], &src(&u), &BTreeMap::new()).unwrap();
        assert_eq!(show(&r), "p.a=1.0.0 p.b=1.0.0");
    }

    #[test]
    fn the_answer_does_not_depend_on_the_order_of_the_asks() {
        let u = universe(&[
            ("p.a", "1.0.0", &[("p.c", "^1")]),
            ("p.b", "1.0.0", &[("p.c", ">=1.1")]),
            ("p.c", "1.0.0", &[]),
            ("p.c", "1.2.0", &[]),
        ]);
        let x = resolve(
            &[ask("p.a", "*"), ask("p.b", "*")],
            &src(&u),
            &BTreeMap::new(),
        )
        .unwrap();
        let y = resolve(
            &[ask("p.b", "*"), ask("p.a", "*")],
            &src(&u),
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(x, y);
        assert_eq!(show(&x), "p.a=1.0.0 p.b=1.0.0 p.c=1.2.0");
    }
}
