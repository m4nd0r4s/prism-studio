//! The Welcome screen's state and commands, the samples and the first-run tour (session S17).
//!
//! The screen itself is `hub.rs` (it shows while no project is open). Here: what a click on a
//! template card, a sample or a Learn link does, the tour that frames the panels of the open
//! project, and what the Studio remembers of the person's first steps.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_prism::inspector::theme::{PrismTheme, TextRole, layer, token};
use bevy_prism::inspector::widgets::kit::ButtonKind;
use prism_studio_core::onboarding::{self, Onboarding, TOUR};
use prism_studio_core::session::Session;
use prism_studio_core::{samples, templates};

use crate::commands::{Effect, StudioCommand, toast_err, toast_ok};
use crate::dialogs::DialogKind;
use crate::model::Studio;
use crate::ui;

/// What the Welcome screen can be asked.
#[derive(Clone, Debug, PartialEq)]
pub enum WelcomeCmd {
    /// A new project from a template: `dir` is where it goes (`None`: ask with the dialog).
    NewFromTemplate {
        id: String,
        dir: Option<PathBuf>,
    },
    /// Look at a sample: a fresh copy in the Studio's cache opens, and nothing done to it is kept.
    OpenSample(String),
    /// Keep a sample: an editable copy where the person chooses (`None`: ask), opened.
    CopySample {
        id: String,
        dir: Option<PathBuf>,
    },
    /// Start the tour (with no project open, on the Empty 3D sample).
    TourStart,
    TourNext,
    TourBack,
    /// Close the tour; it is not offered again by itself.
    TourDismiss,
    /// Open a guide of the docs (by the id of `onboarding::learn_links`).
    Learn(String),
}

/// What the answer of the next dialog is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    Template(String),
    CopySample(String),
}

/// The Welcome screen's and the tour's state.
pub struct Welcome {
    pub onboarding: Onboarding,
    /// The step of the tour that shows (`None`: no tour).
    pub tour: Option<usize>,
    /// The tour starts when the project that is opening is up.
    pub tour_after_open: bool,
    pub intent: Option<Intent>,
    /// The name of the sample that is open (`None`: a project of the person's).
    pub sample: Option<String>,
    /// Whether a Learn link opens the file (off in the scripted check, which records it instead).
    pub launch_docs: bool,
    /// The files the Learn links asked to open, in order.
    pub opened_docs: Vec<PathBuf>,
}

impl Welcome {
    pub fn load(config_dir: Option<&Path>) -> Self {
        Welcome {
            onboarding: config_dir.map(Onboarding::load).unwrap_or_default(),
            tour: None,
            tour_after_open: false,
            intent: None,
            sample: None,
            launch_docs: true,
            opened_docs: Vec::new(),
        }
    }

    /// The tour is not over: offer it on the first project.
    pub fn first_run(&self) -> bool {
        !self.onboarding.tour_done
    }
}

impl Studio {
    /// Applies a command of the Welcome screen or the tour.
    pub fn run_welcome(&mut self, cmd: WelcomeCmd, fx: &mut Vec<Effect>) {
        match cmd {
            WelcomeCmd::NewFromTemplate { id, dir: None } => {
                if self.busy() {
                    return;
                }
                if templates::get(&id).is_none() {
                    fx.push(toast_err("No such template", id));
                    return;
                }
                self.welcome.intent = Some(Intent::Template(id));
                self.start_dialog(DialogKind::NewProject);
            }
            WelcomeCmd::NewFromTemplate { id, dir: Some(dir) } => {
                let Some(t) = templates::get(&id) else {
                    fx.push(toast_err("No such template", id));
                    return;
                };
                let Some(paths) = templates::Paths::detect() else {
                    fx.push(toast_err(
                        "Cannot make a template here",
                        "A template's game depends on checkouts of Prism and Gobo: set PRISM_STUDIO_PRISM_PATH and PRISM_STUDIO_GOBO_PATH",
                    ));
                    return;
                };
                let name = prism_studio_core::scaffold::name_from_dir(&dir);
                let (d, n) = (dir.clone(), name.clone());
                self.open_in_background(dir, name, true, None, fx, move || {
                    templates::create(&d, &n, t, &paths, None).map(|_| ())
                });
            }
            WelcomeCmd::OpenSample(id) => self.open_sample(&id, fx),
            WelcomeCmd::CopySample { id, dir: None } => {
                if self.busy() {
                    return;
                }
                if samples::get(&id).is_none() {
                    fx.push(toast_err("No such sample", id));
                    return;
                }
                self.welcome.intent = Some(Intent::CopySample(id));
                self.start_dialog(DialogKind::NewProject);
            }
            WelcomeCmd::CopySample { id, dir: Some(dir) } => {
                let (Some(sample), Some(paths)) = (samples::get(&id), templates::Paths::detect())
                else {
                    fx.push(toast_err(
                        "Cannot copy the sample",
                        format!("{id}: not found, or the checkouts of Prism and Gobo are not here"),
                    ));
                    return;
                };
                let name = prism_studio_core::scaffold::name_from_dir(&dir);
                let d = dir.clone();
                self.open_in_background(dir, name, true, None, fx, move || {
                    samples::write(&sample, &d, &paths)
                });
            }
            WelcomeCmd::TourStart => {
                if self.is_open() {
                    self.set_tour(Some(0));
                } else {
                    self.welcome.tour_after_open = true;
                    self.open_sample("empty-3d", fx);
                }
            }
            WelcomeCmd::TourNext => match self.welcome.tour {
                Some(i) if i + 1 < TOUR.len() => self.set_tour(Some(i + 1)),
                Some(_) => self.finish_tour(),
                None => {}
            },
            WelcomeCmd::TourBack => {
                if let Some(i) = self.welcome.tour {
                    self.set_tour(Some(i.saturating_sub(1)));
                }
            }
            WelcomeCmd::TourDismiss => self.finish_tour(),
            WelcomeCmd::Learn(id) => {
                let link = onboarding::learn_links().into_iter().find(|l| l.id == id);
                match link.and_then(|l| l.path) {
                    Some(path) => {
                        if self.welcome.launch_docs {
                            let _ = std::process::Command::new("open").arg(&path).spawn();
                        }
                        self.welcome.opened_docs.push(path);
                    }
                    None => fx.push(toast_err(
                        "That guide is not on this computer",
                        "The docs are read from the folders this Studio was built beside.",
                    )),
                }
            }
        }
    }

    /// The dialog answered a path: what it was asked for.
    pub(crate) fn welcome_answer(&mut self, dir: PathBuf, fx: &mut Vec<Effect>) -> bool {
        match self.welcome.intent.take() {
            Some(Intent::Template(id)) => {
                self.run_welcome(WelcomeCmd::NewFromTemplate { id, dir: Some(dir) }, fx);
                true
            }
            Some(Intent::CopySample(id)) => {
                self.run_welcome(WelcomeCmd::CopySample { id, dir: Some(dir) }, fx);
                true
            }
            None => false,
        }
    }

    fn open_sample(&mut self, id: &str, fx: &mut Vec<Effect>) {
        let (Some(sample), Some(paths)) = (samples::get(id), templates::Paths::detect()) else {
            fx.push(toast_err(
                "Cannot open the sample",
                format!("{id}: not found, or the checkouts of Prism and Gobo are not here"),
            ));
            return;
        };
        let cache = self
            .config_dir
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("prism-studio"));
        // where the copy will be (`fresh_copy` makes it again, so this is a guess of the name only)
        let dir = cache.join("samples").join(&sample.id);
        let name = sample.name.clone();
        self.open_in_background(dir, name.clone(), true, Some(name), fx, move || {
            samples::fresh_copy(&sample, &cache, &paths).map(|_| ())
        });
    }

    /// Makes a project on a thread (`work`: write its files) and opens it; the window keeps drawing.
    fn open_in_background(
        &mut self,
        dir: PathBuf,
        name: String,
        new: bool,
        sample: Option<String>,
        fx: &mut Vec<Effect>,
        work: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        if self.is_open() {
            self.close_project(None, fx);
            if self.is_open() {
                return;
            }
        }
        if self.opening.is_some() {
            fx.push(toast_err(
                "Busy",
                "A project is still opening; wait for it to finish",
            ));
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let wake = self.wake.clone();
        let p = dir.clone();
        let started = std::thread::Builder::new()
            .name("prism-create".into())
            .spawn(move || {
                let r = work().and_then(|()| {
                    Session::open(&p, Some(wake.clone())).map_err(|e| e.to_string())
                });
                let _ = tx.send(r);
                wake.wake();
            });
        self.begin_opening(started, dir, name, new, rx, fx);
        if let Some(o) = &mut self.opening {
            o.sample = sample;
        }
    }

    pub(crate) fn set_tour(&mut self, step: Option<usize>) {
        if self.welcome.tour != step {
            self.welcome.tour = step;
            self.revs.tour += 1;
        }
    }

    fn finish_tour(&mut self) {
        self.set_tour(None);
        self.welcome.tour_after_open = false;
        if !self.welcome.onboarding.tour_done {
            self.welcome.onboarding.tour_done = true;
            self.save_onboarding();
        }
    }

    pub fn save_onboarding(&self) {
        if let Some(dir) = &self.config_dir
            && let Err(e) = self.welcome.onboarding.save(dir)
        {
            warn!("onboarding not saved: {e}");
        }
    }

    /// A project came up: a first run (or *Take the tour* from the hub) starts the tour.
    pub(crate) fn welcome_adopted(&mut self, sample: Option<String>, fx: &mut Vec<Effect>) {
        if let Some(name) = &sample {
            fx.push(toast_ok(
                "Sample opened",
                format!(
                    "{name} is a throwaway copy: nothing you do here is kept. Copy… on the Welcome screen makes one of your own."
                ),
            ));
        }
        self.welcome.sample = sample;
        if self.welcome.tour_after_open || self.welcome.first_run() {
            self.welcome.tour_after_open = false;
            self.set_tour(Some(0));
        }
    }
}

// ---- the pictures of the template cards ----------------------------------------------------------

/// The pictures of the templates, decoded once.
#[derive(Resource, Default, Clone)]
pub struct Pictures(pub HashMap<&'static str, Handle<Image>>);

pub fn load_pictures(mut images: ResMut<Assets<Image>>, mut commands: Commands) {
    let mut out = HashMap::new();
    for t in templates::all() {
        let Ok(img) = image::load_from_memory(t.picture()) else {
            continue;
        };
        let rgba = img.to_rgba8();
        let image = Image::new(
            Extent3d {
                width: rgba.width(),
                height: rgba.height(),
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            rgba.into_raw(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        out.insert(t.id, images.add(image));
    }
    commands.insert_resource(Pictures(out));
}

// ---- the tour -----------------------------------------------------------------------------------

/// The frame round the panel of a tour step: `follow` sizes it from the panel's layout every frame.
#[derive(Component)]
pub struct TourFrame(pub &'static str);

/// The tour's card: `follow` keeps it on the side of the window that the panel is not on.
#[derive(Component)]
pub struct TourCard(pub &'static str);

/// Builds the tour overlay (the region is above everything and lets the pointer through).
pub fn build_tour(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let Some(i) = studio.welcome.tour else {
        return;
    };
    let step = TOUR[i];
    c.spawn((
        Node {
            position_type: PositionType::Absolute,
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(6.0)),
            display: Display::None,
            ..default()
        },
        BorderColor::all(theme.color(token::ACCENT_TOOLS)),
        BackgroundColor(theme.color(token::ACCENT_TOOLS).with_alpha(0.08)),
        GlobalZIndex(layer::DIALOG - 1),
        Pickable::IGNORE,
        TourFrame(step.target),
        ui::tid("studio.tour.frame"),
        ChildOf(parent),
    ));
    let card = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(24.0),
                bottom: Val::Px(56.0),
                width: Val::Px(360.0),
                max_width: Val::Percent(90.0),
                padding: UiRect::all(Val::Px(16.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(10.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_FLOAT)),
            BorderColor::all(theme.color(token::ACCENT_TOOLS)),
            GlobalZIndex(layer::DIALOG),
            TourCard(step.target),
            ui::tid("studio.tour"),
            ChildOf(parent),
        ))
        .id();
    ui::label(
        c,
        theme,
        card,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        format!("Tour \u{b7} {} of {}", i + 1, TOUR.len()),
    );
    ui::label(
        c,
        theme,
        card,
        TextRole::Title,
        token::TEXT_PRIMARY,
        step.title,
    );
    c.spawn((
        Text::new(step.body),
        theme.text(TextRole::Body),
        TextColor(theme.color(token::TEXT_SECONDARY)),
        ui::tid("studio.tour.body"),
        ChildOf(card),
    ));
    let row = ui::hbox(c, card, 8.0);
    let last = i + 1 == TOUR.len();
    ui::button(
        c,
        theme,
        row,
        "studio.tour.next",
        if last { "Done" } else { "Next" },
        None,
        None,
        ButtonKind::Primary,
        StudioCommand::Welcome(if last {
            WelcomeCmd::TourDismiss
        } else {
            WelcomeCmd::TourNext
        }),
        true,
    );
    ui::button(
        c,
        theme,
        row,
        "studio.tour.back",
        "Back",
        None,
        None,
        ButtonKind::Secondary,
        StudioCommand::Welcome(WelcomeCmd::TourBack),
        i > 0,
    );
    ui::button(
        c,
        theme,
        row,
        "studio.tour.skip",
        "Skip the tour",
        None,
        None,
        ButtonKind::Ghost,
        StudioCommand::Welcome(WelcomeCmd::TourDismiss),
        true,
    );
    ui::label(
        c,
        theme,
        card,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "Help > Take the tour shows it again.",
    );
}

/// Where the framed widget is now, in logical pixels: `(left, top, width, height)`.
pub fn rect_of(world: &mut World, name: &str) -> Option<(f32, f32, f32, f32)> {
    let mut q = world.query::<(&Name, &ComputedNode, &UiGlobalTransform)>();
    q.iter(world)
        .find(|(n, ..)| n.as_str() == name)
        .map(|(_, node, t)| {
            let k = node.inverse_scale_factor();
            let (w, h) = (node.size().x * k, node.size().y * k);
            (
                t.translation.x * k - w / 2.0,
                t.translation.y * k - h / 2.0,
                w,
                h,
            )
        })
}

/// The step whose panel was opened for the frame (`-1`: none).
static TOUR_OPENED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(-1);

/// Sizes the frame of the tour step to its panel, and keeps the card off it.
pub fn follow(world: &mut World) {
    let frames: Vec<(Entity, &'static str)> = world
        .query::<(Entity, &TourFrame)>()
        .iter(world)
        .map(|(e, f)| (e, f.0))
        .collect();
    let window_w = world
        .query_filtered::<&Window, With<bevy::window::PrimaryWindow>>()
        .iter(world)
        .next()
        .map_or(1280.0, |w| w.width());
    for (e, target) in frames {
        let rect = rect_of(world, target).filter(|r| r.2 > 1.0 && r.3 > 1.0);
        // a panel that is not on screen (a tab behind another, a dock folded away on a narrow
        // window) is opened once for its step, so that there is something to frame
        if rect.is_none()
            && let Some(id) = target.strip_prefix("studio panel ")
        {
            let step = world
                .resource::<Studio>()
                .welcome
                .tour
                .map_or(-1, |i| i as i64);
            if TOUR_OPENED.swap(step, std::sync::atomic::Ordering::Relaxed) != step {
                world.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(id.into())));
            }
        }
        if let Some(mut n) = world.get_mut::<Node>(e) {
            match rect {
                Some((x, y, w, h)) => {
                    let pad = 3.0;
                    let want = (
                        Val::Px(x - pad),
                        Val::Px(y - pad),
                        Val::Px(w + 2.0 * pad),
                        Val::Px(h + 2.0 * pad),
                        Display::Flex,
                    );
                    if (n.left, n.top, n.width, n.height, n.display) != want {
                        (n.left, n.top, n.width, n.height, n.display) = want;
                    }
                }
                None => n.display = Display::None,
            }
        }
    }
    let cards: Vec<(Entity, &'static str)> = world
        .query::<(Entity, &TourCard)>()
        .iter(world)
        .map(|(e, c)| (e, c.0))
        .collect();
    for (e, target) in cards {
        let Some((x, _, w, _)) = rect_of(world, target) else {
            continue;
        };
        // the card goes to the side the panel is not on
        let on_right = x + w / 2.0 > window_w / 2.0;
        if let Some(mut n) = world.get_mut::<Node>(e) {
            let (left, right) = if on_right {
                (Val::Px(24.0), Val::Auto)
            } else {
                (Val::Auto, Val::Px(24.0))
            };
            if (n.left, n.right) != (left, right) {
                (n.left, n.right) = (left, right);
            }
        }
    }
}
