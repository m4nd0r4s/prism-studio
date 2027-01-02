//! First-run onboarding (session S17): what the Welcome screen remembers, the steps of the guided
//! tour and the list of links to the docs. Pure data: the Studio draws it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::util::write_atomic;

const FILE: &str = "onboarding.ron";

/// What the Studio remembers of the person's first steps (per user, beside the recents).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Onboarding {
    /// The tour ran to its end, or was dismissed: it is not offered again by itself (Help ▸ Take the tour
    /// still runs it).
    pub tour_done: bool,
    /// The Welcome screen was shown at least once.
    pub welcomed: bool,
    /// How many times the camera buttons were used in the viewport: the navigation hint at the
    /// bottom of the viewport goes away after a few.
    #[serde(default)]
    pub nav_hints: u8,
}

impl Onboarding {
    /// Reads `<dir>/onboarding.ron`: a missing or broken file is the first run.
    pub fn load(dir: &Path) -> Onboarding {
        fs::read_to_string(dir.join(FILE))
            .ok()
            .and_then(|t| ron::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Writes `<dir>/onboarding.ron` (creating `dir`).
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(io::Error::other)?;
        write_atomic(
            &dir.join(FILE),
            format!("// What Prism Studio remembers of your first steps (per user).\n{text}\n")
                .as_bytes(),
        )
    }
}

/// One step of the guided tour: a card that says what a panel is for and a frame round the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TourStep {
    pub title: &'static str,
    pub body: &'static str,
    /// The `Name` of the widget to frame (`studio panel studio.hierarchy`).
    pub target: &'static str,
}

/// The tour: seven steps, left to right and top to bottom.
pub const TOUR: [TourStep; 7] = [
    TourStep {
        title: "The top bar",
        body: "The project, the branch and Play. Cmd+R builds the game and runs it right here; Stop ends it. The chip beside it says \
               what the build and the game are doing.",
        target: "studio top bar",
    },
    TourStep {
        title: "Hierarchy",
        body: "The entities of the scene that is open. Click one to select it, drag to re-parent, double-click a name to rename. \
               A prefab instance shows its prefab's name.",
        target: "studio panel studio.hierarchy",
    },
    TourStep {
        title: "Assets",
        body: "Every file of the project: scenes, prefabs, materials, UI documents, input maps and your Gobo scripts. Double-click opens a \
               file in the editor that suits it; drag a prefab into the scene to place one.",
        target: "studio panel studio.assets",
    },
    TourStep {
        title: "The workspace",
        body: "The open document: the viewport for a scene (W, E and R pick the tool, F frames the selection), a form for a data asset, \
               the visual editor for a UI document, the code editor for a script.",
        target: "studio docs",
    },
    TourStep {
        title: "Details",
        body: "The values of what is selected: each component of an entity, and the numbers a Gobo behaviour exports. A value that \
               differs from its prefab is marked; right-click it to revert.",
        target: "studio panel studio.properties",
    },
    TourStep {
        title: "Console and Problems",
        body: "What the running game prints, with a click to the source line, and the problems of the project: a script that does not \
               compile, a reference to a file that is gone. Fix one and it leaves the list.",
        target: "studio panel studio.console",
    },
    TourStep {
        title: "The command palette",
        body: "Cmd+K opens a list of everything the Studio can do: type a few letters. Help has this tour again, and the docs.",
        target: "studio commands button",
    },
];

/// A link of the Welcome screen's Learn list: a guide of the docs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LearnLink {
    pub id: &'static str,
    pub title: &'static str,
    pub blurb: &'static str,
    /// Where the file is, when it is on this computer.
    pub path: Option<PathBuf>,
}

/// The docs this Studio was built beside (this repository's `docs/` and Gobo's `docs/guide/`), or
/// the copies in the app.
pub fn learn_links() -> Vec<LearnLink> {
    let studio = crate::installed::checkout()
        .or_else(crate::installed::resources)
        .unwrap_or_default();
    let gobo = if studio.join("gobo").is_dir() {
        studio.join("gobo")
    } else {
        studio.join("../gobo")
    };
    let at = |root: &Path, rel: &str| {
        let p = root.join(rel);
        p.is_file().then(|| p.canonicalize().unwrap_or(p))
    };
    vec![
        LearnLink {
            id: "studio",
            title: "Prism Studio: the guide",
            blurb: "Panels, documents, Play, history: how the Studio works.",
            path: at(&studio, "docs/studio.md"),
        },
        LearnLink {
            id: "project",
            title: "The project format",
            blurb: "Prism.toml, the asset roots, the catalog, scenes and prefabs.",
            path: at(&studio, "docs/project.md"),
        },
        LearnLink {
            id: "gobo",
            title: "Gobo: behaviours and systems",
            blurb: "The scripting language of the game: behaviours, hooks, queries.",
            path: at(&gobo, "docs/guide/behaviours.md"),
        },
        LearnLink {
            id: "gobo-scenes",
            title: "Gobo: scenes, assets, audio and save",
            blurb: "Loading levels, spawning prefabs, sound, the camera, saved data.",
            path: at(&gobo, "docs/guide/scenes-assets-audio-camera-save.md"),
        },
        LearnLink {
            id: "ui",
            title: "UI documents and Gobo modules",
            blurb: "Menus and HUDs as documents with a controller script.",
            path: at(&studio, "docs/ui-and-gobo-modules.md"),
        },
        LearnLink {
            id: "packages",
            title: "Packages and the Marketplace",
            blurb: "Installing packages (physics, tween extras, a tile map) and writing your own.",
            path: at(&studio, "docs/plugins-and-marketplace.md"),
        },
        LearnLink {
            id: "extensions",
            title: "Editor extensions",
            blurb: "Tools, panels and menu items written in Gobo.",
            path: at(&studio, "docs/extensions.md"),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tour_has_five_to_seven_steps_with_a_target_each() {
        assert!((5..=7).contains(&TOUR.len()));
        assert!(
            TOUR.iter().all(|s| !s.title.is_empty()
                && s.body.len() > 40
                && s.target.starts_with("studio"))
        );
    }

    #[test]
    fn onboarding_round_trips_and_a_missing_file_is_the_first_run() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Onboarding::load(dir.path()), Onboarding::default());
        let o = Onboarding {
            tour_done: true,
            welcomed: true,
            nav_hints: 2,
        };
        o.save(dir.path()).unwrap();
        assert_eq!(Onboarding::load(dir.path()), o);
        fs::write(dir.path().join(FILE), "( nope").unwrap();
        assert!(!Onboarding::load(dir.path()).tour_done);
    }

    #[test]
    fn the_learn_links_point_at_files_of_the_docs() {
        let links = learn_links();
        assert!(links.len() >= 5);
        // this repository's own docs are always there
        for id in ["studio", "project", "ui", "packages", "extensions"] {
            let l = links.iter().find(|l| l.id == id).unwrap();
            assert!(l.path.as_ref().is_some_and(|p| p.is_file()), "{id}");
        }
    }
}
