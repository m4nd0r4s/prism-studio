//! Where a generated game gets its engine from: `bevy_prism`, Gobo and the Studio's link.
//!
//! None of them is on crates.io yet, so a game's `Cargo.toml` names their GitHub repositories at
//! the exact commits this Studio was made with ([`PRISM`], [`GOBO`], [`STUDIO`]): the project
//! builds on any computer that clones it. Whoever works on the engine has the checkouts on this
//! computer ([`Local`]); `.cargo/config.toml`, which git ignores, points Cargo at them instead.

use std::path::{Path, PathBuf};

use crate::versions;

/// A repository at a commit.
#[derive(Clone, Copy, Debug)]
pub struct Repo {
    pub url: &'static str,
    pub rev: &'static str,
}

/// `bevy_prism`; the commit is the one of `ci/siblings.txt`.
pub const PRISM: Repo = Repo {
    url: "https://github.com/m4nd0r4s/bevy_prism",
    rev: "ae398c62a49a448ef3fbfaeea4fb231c2736c1fd",
};
/// Gobo; the commit is the one of `ci/siblings.txt`.
pub const GOBO: Repo = Repo {
    url: "https://github.com/m4nd0r4s/gobo",
    rev: "f6f7fb8849f801a17e4f2651a4145f4507e4dd7a",
};
/// This repository, for `prism_studio_link` and `prism_scene`: a pushed commit that has them as
/// they are now. Move it on when one of them changes.
pub const STUDIO: Repo = Repo {
    url: "https://github.com/m4nd0r4s/prism-studio",
    rev: "a8c497c84e35cf702f6b49d32e38d8ce13fab351",
};

/// The file that points Cargo at the checkouts of this computer. Git ignores it.
pub const LOCAL_CONFIG: &str = ".cargo/config.toml";

impl Repo {
    /// What a dependency says: `git = "…", rev = "…"`.
    pub fn dep(&self) -> String {
        format!("git = \"{}\", rev = \"{}\"", self.url, self.rev)
    }
}

/// The `[patch]` sections of a game's `Cargo.toml`.
///
/// The runtime packages' crates name `bevy_prism`, `bevy_gobo` and `gobo` by version. And
/// `bevy_gobo_scene` reaches `prism_scene` by a path between two checkouts, which does not exist
/// inside Gobo's repository alone.
pub fn patches() -> String {
    let (prism, gobo, studio) = (PRISM.dep(), GOBO.dep(), STUDIO.dep());
    format!(
        "# The runtime packages' crates name `bevy_gobo`, `gobo` and `bevy_prism` by version: they are these.\n\
         [patch.crates-io]\n\
         bevy_prism = {{ {prism} }}\n\
         bevy_gobo = {{ {gobo} }}\n\
         gobo = {{ {gobo} }}\n\
         \n\
         # Gobo's scenes use the scene format, which is in Prism Studio's repository.\n\
         [patch.\"{}\"]\n\
         prism_scene = {{ {studio} }}\n",
        GOBO.url
    )
}

/// The checkouts of this computer.
#[derive(Clone, Debug)]
pub struct Local {
    /// The `bevy_prism` crate (`.../prism/crates/bevy_prism`).
    pub prism: PathBuf,
    /// Gobo's repository (the folder with `bevy/bevy_gobo` and `crates/gobo`).
    pub gobo: PathBuf,
    /// This repository (the folder with `crates/prism_studio_link` and `packages/`).
    pub studio: PathBuf,
}

impl Local {
    /// `.cargo/config.toml`: every crate that comes from a repository comes from its checkout.
    pub fn cargo_config(&self) -> String {
        let at = |p: PathBuf| path_value(&p);
        let prism = at(self.prism.clone());
        let gobo = |sub: &str| at(self.gobo.join(sub));
        let studio = |sub: &str| at(self.studio.join(sub));
        format!(
            "# Made by Prism Studio for this computer, and ignored by git: the engine comes from the checkouts here.\n\
             # Delete this file to build with what Cargo.toml names, as any other computer does.\n\
             [patch.crates-io]\n\
             bevy_prism = {{ path = {prism} }}\n\
             bevy_gobo = {{ path = {bevy_gobo} }}\n\
             gobo = {{ path = {core} }}\n\
             \n\
             [patch.\"{prism_url}\"]\n\
             bevy_prism = {{ path = {prism} }}\n\
             \n\
             [patch.\"{gobo_url}\"]\n\
             bevy_gobo = {{ path = {bevy_gobo} }}\n\
             bevy_gobo_scene = {{ path = {scene} }}\n\
             bevy_gobo_ui = {{ path = {ui} }}\n\
             gobo = {{ path = {core} }}\n\
             prism_scene = {{ path = {prism_scene} }}\n\
             \n\
             [patch.\"{studio_url}\"]\n\
             prism_studio_link = {{ path = {link} }}\n\
             prism_scene = {{ path = {prism_scene} }}\n",
            prism_url = PRISM.url,
            gobo_url = GOBO.url,
            studio_url = STUDIO.url,
            bevy_gobo = gobo("bevy/bevy_gobo"),
            scene = gobo("bevy/bevy_gobo_scene"),
            ui = gobo("bevy/bevy_gobo_ui"),
            core = gobo("crates/gobo"),
            link = studio("crates/prism_studio_link"),
            prism_scene = studio("crates/prism_scene"),
        )
    }
}

/// What a new project is made from.
#[derive(Clone, Debug, Default)]
pub struct Engine {
    /// The checkouts of this computer, when it has them.
    pub local: Option<Local>,
    /// The folder with the packages the templates use, for a registry that has none yet.
    pub packages: Option<PathBuf>,
}

impl Engine {
    /// From `PRISM_STUDIO_PRISM_PATH` and `PRISM_STUDIO_GOBO_PATH`, else the sibling checkouts of
    /// this repository (`../prism`, `../gobo`); a Studio that was downloaded has neither.
    pub fn detect() -> Engine {
        let studio = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .ok()
            .filter(|s| s.join("crates/prism_studio_link/Cargo.toml").is_file());
        let local = studio.clone().and_then(|studio| {
            let sibling = |name: &str| studio.parent().map(|p| p.join(name));
            let prism = std::env::var_os("PRISM_STUDIO_PRISM_PATH")
                .map(PathBuf::from)
                .or_else(|| sibling("prism"))
                .map(|p| versions::bevy_prism_crate(&p))?;
            let gobo = std::env::var_os("PRISM_STUDIO_GOBO_PATH")
                .map(PathBuf::from)
                .or_else(|| sibling("gobo"))?;
            let here = prism.join("Cargo.toml").is_file()
                && gobo.join("bevy/bevy_gobo/Cargo.toml").is_file();
            here.then_some(Local {
                prism: prism.canonicalize().ok()?,
                gobo: gobo.canonicalize().ok()?,
                studio,
            })
        });
        // beside the program in a downloaded Studio (`Prism Studio.app/Contents/Resources`)
        let shipped = || {
            let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
            Some(exe.parent()?.parent()?.join("Resources/packages"))
        };
        let packages = studio
            .map(|s| s.join("packages"))
            .or_else(shipped)
            .filter(|p| p.is_dir());
        Engine { local, packages }
    }
}

/// A path as a TOML value.
pub(crate) fn path_value(p: &Path) -> String {
    toml_edit::Value::from(p.to_string_lossy().as_ref()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_commits_are_the_ones_ci_builds_against() {
        let text = include_str!("../../../ci/siblings.txt");
        for (folder, repo) in [("prism", PRISM), ("gobo", GOBO)] {
            let line = text
                .lines()
                .find(|l| l.split_whitespace().next() == Some(folder))
                .unwrap();
            let words: Vec<&str> = line.split_whitespace().collect();
            assert!(repo.url.ends_with(words[1]), "{line}");
            assert_eq!(repo.rev, words[2], "move {folder} on in both places");
        }
        assert_eq!(STUDIO.rev.len(), 40);
    }

    #[test]
    fn the_checkouts_replace_every_crate_a_game_names() {
        let local = Local {
            prism: "/p/prism/crates/bevy_prism".into(),
            gobo: "/p/my gobo".into(),
            studio: "/p/studio".into(),
        };
        let config = local
            .cargo_config()
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        let manifest = patches().parse::<toml_edit::DocumentMut>().unwrap();
        // what the manifest patches, the file patches too: Cargo takes the file's
        for (source, crates) in manifest["patch"].as_table().unwrap() {
            for (name, _) in crates.as_table().unwrap() {
                let to = config["patch"][source][name]["path"].as_str();
                assert!(to.is_some_and(|p| p.starts_with("/p/")), "{source} {name}");
            }
        }
        assert_eq!(
            config["patch"][GOBO.url]["gobo"]["path"].as_str(),
            Some("/p/my gobo/crates/gobo")
        );
    }
}
