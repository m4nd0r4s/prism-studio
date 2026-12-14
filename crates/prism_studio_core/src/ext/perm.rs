//! Capabilities of an extension (K2).
//!
//! An extension reads and writes **the project's files** and nothing else, by default. Three more
//! capabilities exist, each declared in `package.toml` (`permissions = ["net"]`) and **approved** by
//! the person who installs the package (the approval is in `prism.lock`, so a team shares it):
//!
//! | Permission | What the extension may then do |
//! |---|---|
//! | `fs:outside-project` | read and write files outside the project folder (`editor::read_file`, `write_file`) |
//! | `net` | fetch a URL (`editor::http_get`) |
//! | `process` | run a program (`editor::exec`) |
//!
//! A call whose permission is not approved fails with an error that says which permission it needs
//! and what to do about it; the rest of the extension keeps working.

use std::collections::BTreeSet;

use crate::pkg::Permission;

/// What an extension declared and what was approved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Perms {
    /// `permissions` of `package.toml`.
    pub declared: BTreeSet<Permission>,
    /// What the project approved (`prism.lock`), a subset of `declared`.
    pub granted: BTreeSet<Permission>,
}

impl Perms {
    /// Declared and approved permissions.
    pub fn new(declared: &[Permission], approved: &[Permission]) -> Perms {
        let declared: BTreeSet<Permission> = declared.iter().copied().collect();
        let granted = approved
            .iter()
            .copied()
            .filter(|p| declared.contains(p))
            .collect();
        Perms { declared, granted }
    }

    /// Whether `p` may be used.
    pub fn allows(&self, p: Permission) -> bool {
        self.granted.contains(&p)
    }

    /// `Ok` if `p` is approved, else the error a script sees. `ext` is the package id, `what` what
    /// the call wanted to do (`read /etc/hosts`).
    pub fn check(&self, p: Permission, ext: &str, what: &str) -> Result<(), String> {
        if self.allows(p) {
            return Ok(());
        }
        let hint = if self.declared.contains(&p) {
            format!(
                "it is declared but not approved: approve it in Marketplace > Installed > {ext}, or reinstall with `--allow {}`",
                p.id()
            )
        } else {
            format!(
                "declare `permissions = [\"{}\"]` in its package.toml, then approve it when installing",
                p.id()
            )
        };
        Err(format!(
            "{ext} may not {what}: it needs the permission `{}` ({hint})",
            p.id()
        ))
    }
}

/// Whether a path (as a script wrote it) stays inside the project: relative, no `..`, no root.
pub fn inside_project(path: &str) -> bool {
    use std::path::{Component, Path};
    let p = Path::new(path);
    !path.is_empty()
        && !p.is_absolute()
        && !path.contains("://")
        && p.components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_denied_call_names_the_permission_and_the_way_out() {
        let none = Perms::default();
        let e = none
            .check(Permission::Net, "t.x", "fetch https://a.b")
            .unwrap_err();
        assert!(e.contains("`net`") && e.contains("package.toml"), "{e}");
        let declared = Perms::new(&[Permission::Net], &[]);
        let e = declared.check(Permission::Net, "t.x", "fetch").unwrap_err();
        assert!(e.contains("approve it in Marketplace"), "{e}");
        let ok = Perms::new(&[Permission::Net], &[Permission::Net, Permission::Process]);
        assert!(ok.check(Permission::Net, "t.x", "fetch").is_ok());
        // approving what was not declared grants nothing
        assert!(!ok.allows(Permission::Process));
    }

    #[test]
    fn project_paths_stay_inside() {
        assert!(inside_project("assets/a.ron"));
        assert!(inside_project("./a"));
        for bad in ["", "/etc/hosts", "../x", "a/../../x", "pkg://a/b", "C:\\x"] {
            assert!(
                !inside_project(bad) || cfg!(unix) && bad == "C:\\x",
                "{bad}"
            );
        }
    }
}
