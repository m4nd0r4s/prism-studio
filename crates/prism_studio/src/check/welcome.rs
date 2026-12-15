//! The scripted check of **the Welcome screen and the tour** (S17): the hub shows the recents, the
//! templates (a picture, a name, a button each), the samples and the Learn links; a first run offers
//! the tour; the tour has seven steps that go forward and back, frames a panel, is dismissed and
//! never comes back by itself, and Help re-opens it; the Learn links name real files; a sample opens
//! as a throwaway copy and can be copied to an editable one.
//!
//! `PRISM_STUDIO_CHECK_ONLY=welcome` runs it alone.

use std::sync::Mutex;

use prism_studio_core::onboarding::{Onboarding, TOUR};
use prism_studio_core::templates;

use super::*;
use crate::welcome::{Pictures, WelcomeCmd};

static ANSWER: Mutex<Option<PathBuf>> = Mutex::new(None);

/// A fake dialog that answers the path in [`ANSWER`] at once.
pub(super) fn answer_with(w: &mut World, dir: PathBuf) {
    *ANSWER.lock().unwrap() = Some(dir);
    w.resource_mut::<Studio>().dialogs = DialogBackend::new(|_| {
        let a = ANSWER.lock().unwrap().clone();
        Box::pin(async move { a })
    });
}

fn welcome(w: &mut World, c: WelcomeCmd) {
    w.write_message(StudioCommand::Welcome(c));
}

/// Whether a button of the screen sends a command that `f` accepts.
fn has_button(w: &mut World, f: impl Fn(&StudioCommand) -> bool) -> bool {
    w.query::<&crate::ui::StudioButton>()
        .iter(w)
        .any(|b| f(&b.0))
}

fn card_up(w: &mut World) -> bool {
    w.query::<&crate::welcome::TourCard>()
        .iter(w)
        .next()
        .is_some()
}

fn tour(w: &World) -> Option<usize> {
    studio(w).welcome.tour
}

fn frame_shown(w: &mut World) -> bool {
    w.query::<(&crate::welcome::TourFrame, &Node)>()
        .iter(w)
        .any(|(_, n)| n.display != Display::None && n.width != Val::Auto)
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let tmp = root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.to_path_buf());
    p.act(2, "Welcome: close the fixture project", |w, _| {
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("the hub shows", 20, |w| !studio(w).is_open());
    // a first run: the check's config dir is seeded as done, so this one starts from nothing
    p.act(4, "Welcome: a first run", |w, r| {
        let s = w.resource_mut::<Studio>().into_inner();
        s.welcome.onboarding = Onboarding::default();
        s.welcome.launch_docs = false;
        s.revs.hub += 1;
        r.ok(!s.is_open(), "no project is open: the hub shows");
        r.ok(s.welcome.first_run(), "the tour is not done yet");
    });
    p.act(6, "Welcome: what the screen has", |w, r| {
        let n = templates::all().len();
        r.ok(n == 4, format!("four templates ({n})"));
        for t in templates::all() {
            r.ok(
                has_button(w, |c| {
                    matches!(c, StudioCommand::Welcome(WelcomeCmd::NewFromTemplate { id, dir: None }) if id == t.id)
                }),
                format!("{}: a Create… button", t.name),
            );
            r.ok(
                !t.tagline.is_empty() && !t.description.is_empty(),
                format!("{}: a description", t.name),
            );
        }
        r.ok(
            w.resource::<Pictures>().0.len() == n,
            "every template's picture decoded",
        );
        let pics = w.query::<&ImageNode>().iter(w).count();
        r.ok(pics >= n, format!("a picture on each card ({pics})"));
        let samples = prism_studio_core::samples::all();
        r.ok(
            samples.iter().any(|s| s.id == "volley")
                || prism_studio_core::samples::volley_dir().is_none(),
            "Volley is a sample (when it is next to the Studio)",
        );
        for s in &samples {
            r.ok(
                has_button(w, |c| {
                    matches!(c, StudioCommand::Welcome(WelcomeCmd::OpenSample(id)) if *id == s.id)
                }) && has_button(w, |c| {
                    matches!(c, StudioCommand::Welcome(WelcomeCmd::CopySample { id, .. }) if *id == s.id)
                }),
                format!("{}: Open and Copy…", s.name),
            );
        }
        r.ok(
            has_button(w, |c| matches!(c, StudioCommand::Welcome(WelcomeCmd::TourStart))),
            "the first-run banner has a Take the tour button",
        );
        let learn = prism_studio_core::onboarding::learn_links();
        r.ok(learn.len() >= 5, format!("{} Learn links", learn.len()));
        for l in &learn {
            r.ok(
                has_button(w, |c| {
                    matches!(c, StudioCommand::Welcome(WelcomeCmd::Learn(id)) if id == l.id)
                }),
                format!("Learn: {}", l.title),
            );
            r.ok(
                l.path.as_ref().is_some_and(|p| p.is_file()),
                format!("Learn: {} points at a file that exists", l.title),
            );
        }
                // two rows of recents, no dead clickables
        let opens = w
            .query::<&crate::ui::Clickable>()
            .iter(w)
            .filter(|c| matches!(c.command, StudioCommand::OpenProject(_)))
            .count();
        r.ok(opens >= 2, format!("the recent projects are listed ({opens})"));
    });
    p.shot(shots, "welcome");
    p.act(2, "Welcome: a dialog is open", |w, _| {
        w.resource_mut::<Studio>().dialogs = DialogBackend::new(|_| {
            Box::pin(async {
                std::thread::sleep(Duration::from_millis(1500));
                None
            })
        });
        w.write_message(StudioCommand::NewProjectDialog);
    });
    p.act(
        10,
        "Welcome: everything that starts a project is off meanwhile",
        |w, r| {
            let off = w
                .query_filtered::<&crate::ui::StudioButton, With<bevy::ui::InteractionDisabled>>()
                .iter(w)
                .filter(|b| {
                    matches!(
                        b.0,
                        StudioCommand::OpenProjectDialog
                            | StudioCommand::NewProjectDialog
                            | StudioCommand::Welcome(WelcomeCmd::NewFromTemplate { .. })
                            | StudioCommand::Welcome(WelcomeCmd::OpenSample(_))
                            | StudioCommand::Welcome(WelcomeCmd::CopySample { .. })
                    )
                })
                .count();
            let want = 2 + templates::all().len() + 2 * prism_studio_core::samples::all().len();
            r.ok(
                off == want,
                format!("{off} of {want} buttons are off while a dialog waits"),
            );
        },
    );
    p.until("the dialog is answered", 10, |w| !studio(w).busy());
    p.act(2, "Welcome: a Learn link records the file", |w, _| {
        welcome(w, WelcomeCmd::Learn("gobo".into()));
    });
    p.act(4, "Welcome: …", |w, r| {
        let s = studio(w);
        r.ok(
            s.welcome
                .opened_docs
                .last()
                .is_some_and(|p| p.extension().is_some_and(|e| e == "md") && p.is_file()),
            "the Learn link asked for a Markdown file of the docs",
        );
    });

    // ---- a template card: the dialog's answer is where the project goes -------------------------
    let dir = tmp.join("welcome_tpl");
    {
        let dir = dir.clone();
        p.act(2, "Welcome: Create… on a template", move |w, _| {
            answer_with(w, dir.clone());
            welcome(
                w,
                WelcomeCmd::NewFromTemplate {
                    id: "ui-menu".into(),
                    dir: None,
                },
            );
        });
    }
    p.until("the template project opens", 120, |w| {
        studio(w).is_open() && page_ready(w, pages::ASSETS)
    });
    {
        let dir = dir.clone();
        p.act(4, "Welcome: the template project", move |w, r| {
            let s = studio(w);
            r.ok(
                s.session().is_some_and(|s| s.name() == "welcome_tpl"),
                "the project is named for the folder",
            );
            r.ok(dir.join("Prism.toml").is_file(), "it has a Prism.toml");
            r.ok(
                dir.join("assets/ui/menu.ui.ron").is_file(),
                "and the template's files",
            );
            r.ok(
                tour(w) == Some(0),
                "a first run starts the tour when the project is up",
            );
            r.ok(card_up(w), "the tour's card is on screen");
        });
    }

    // ---- the tour -------------------------------------------------------------------------------
    p.act(10, "Tour: step 1", |w, r| {
        r.ok(frame_shown(w), "a frame is round the first step's panel");
        let text = w.query::<&Text>().iter(w).any(|t| t.0 == TOUR[0].title);
        r.ok(text, "the card shows the first step's title");
    });
    p.shot(shots, "tour_1");
    for i in 1..TOUR.len() {
        p.act(2, &format!("Tour: Next ({i})"), |w, _| {
            welcome(w, WelcomeCmd::TourNext)
        });
        p.act(8, &format!("Tour: step {}", i + 1), move |w, r| {
            r.ok(tour(w) == Some(i), format!("step {} shows", i + 1));
            r.ok(
                frame_shown(w) || i == 0,
                format!("step {}: its panel is framed", i + 1),
            );
        });
    }
    p.shot(shots, "tour_7");
    p.act(2, "Tour: Back", |w, _| welcome(w, WelcomeCmd::TourBack));
    p.act(4, "Tour: back at 6", |w, r| {
        r.ok(tour(w) == Some(TOUR.len() - 2), "Back goes to step 6");
        welcome(w, WelcomeCmd::TourDismiss);
    });
    p.act(6, "Tour: dismissed", |w, r| {
        r.ok(tour(w).is_none(), "Skip closes the tour");
        r.ok(!card_up(w), "the card is gone");
        r.ok(
            studio(w).welcome.onboarding.tour_done,
            "it is remembered as done",
        );
        let saved = studio(w)
            .config_dir
            .as_deref()
            .map(Onboarding::load)
            .unwrap_or_default();
        r.ok(saved.tour_done, "…on disk, in the config folder");
    });
    // Help re-opens it
    p.act(2, "Tour: Help ▸ Take the tour", |w, r| {
        let tree = crate::menu::tree(&[], &[]).iter().any(|m| {
            m.title == "Help"
                && m.items.iter().any(|n| matches!(n, crate::menu::Node::Item(e) if e.title == "Take the tour"))
                && m.items.iter().any(|n| matches!(n, crate::menu::Node::Sub { title, items } if title == "Learn" && items.len() >= 5))
        });
        r.ok(tree, "Help has Take the tour and a Learn list");
        welcome(w, WelcomeCmd::TourStart);
    });
    p.act(8, "Tour: it is back", |w, r| {
        r.ok(tour(w) == Some(0), "Help re-opens the tour at step 1");
        welcome(w, WelcomeCmd::TourDismiss);
    });
    p.act(4, "Tour: closed again", |w, r| {
        r.ok(tour(w).is_none(), "and it closes again");
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("back at the hub", 20, |w| !studio(w).is_open());
    p.act(4, "Welcome: no tour offered after it is done", |w, r| {
        r.ok(
            !has_button(w, |c| {
                matches!(c, StudioCommand::Welcome(WelcomeCmd::TourStart))
            }),
            "the first-run banner is gone once the tour is done",
        );
    });

    // ---- a sample: a throwaway copy, and an editable one ----------------------------------------
    p.act(2, "Welcome: Open a sample", |w, _| {
        welcome(w, WelcomeCmd::OpenSample("empty-3d".into()));
    });
    p.until("the sample opens", 120, |w| {
        studio(w).is_open() && page_ready(w, pages::ASSETS)
    });
    p.act(4, "Welcome: the sample is a throwaway copy", |w, r| {
        let s = studio(w);
        r.ok(
            s.welcome.sample.is_some(),
            "the Studio knows it is a sample",
        );
        r.ok(
            s.window_title().ends_with("sample"),
            format!("the window title says so ({})", s.window_title()),
        );
        r.ok(tour(w).is_none(), "the tour is not offered again");
        let root = session(w).root().to_path_buf();
        r.ok(
            root.components().any(|c| c.as_os_str() == "samples"),
            "it lives in the Studio's samples cache, not beside the person's projects",
        );
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("back at the hub after the sample", 20, |w| {
        !studio(w).is_open()
    });
    let copy = tmp.join("welcome_copy");
    {
        let copy = copy.clone();
        p.act(2, "Welcome: Copy… a sample", move |w, _| {
            answer_with(w, copy.clone());
            welcome(
                w,
                WelcomeCmd::CopySample {
                    id: "isometric-puzzle".into(),
                    dir: None,
                },
            );
        });
    }
    p.until("the copy opens", 120, |w| {
        studio(w).is_open() && page_ready(w, pages::ASSETS)
    });
    p.act(4, "Welcome: the copy is the person's", move |w, r| {
        let s = studio(w);
        r.ok(
            s.welcome.sample.is_none(),
            "a copy is not a sample any more",
        );
        r.ok(
            copy.join("Prism.toml").is_file(),
            "it is where the person chose",
        );
        r.ok(
            !s.window_title().ends_with("sample"),
            "and its title does not say sample",
        );
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("back at the hub at the end", 20, |w| !studio(w).is_open());
}
