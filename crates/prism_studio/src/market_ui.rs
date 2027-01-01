//! The Marketplace panel (K1): browse the local registry, read a package's page, install, update
//! and remove.
//!
//! * `studio.marketplace` is a dockable tab (*Window ▸ Marketplace*). **Browse** lists the
//!   registry (`~/.prism/registry/index.json`, or `$PRISM_HOME`): a search field, a chip per kind
//!   and per tag, a card per package with its thumbnail. **Installed** lists what the project
//!   asked for, with an *update to X* button where the registry has something newer and *Update
//!   all*. A click on a card opens the **details page**: thumbnail and gallery, versions (a button
//!   shows that one, another installs it), the changelog of the shown version, what it depends on,
//!   what it provides and the permissions it asks for.
//! * Install, update and remove are *plans* ([`prism_studio_core::pkg::install`]): the registry
//!   work, the lockfile and `Prism.toml`, written as **one step of the project history** (the
//!   History panel shows it, `Cmd+Z` takes it back). The panel shows what it is doing for a
//!   moment before it does it: a local registry is fast, a remote one will not be.
//! * The search field is built once and lives outside the part that is rebuilt, so typing never
//!   loses the caret.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::shell::HostPageBody;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, SearchChanged, spawn_empty_state, spawn_search_field,
};
use prism_studio_core::pkg::install::{self, Op};
use prism_studio_core::pkg::registry::{IndexEntry, Registry};
use prism_studio_core::pkg::semver::{Version, VersionReq};
use prism_studio_core::pkg::{Kind, PackageDep};
use prism_studio_core::session::Session;

use crate::commands::{Effect, StudioCommand, toast_err, toast_ok};
use crate::model::Studio;
use crate::pages;
use crate::ui;

/// The panel's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    /// The registry.
    #[default]
    Browse,
    /// What the project uses.
    Installed,
}

/// What an install, an update or a removal is about, while the panel shows it is working.
#[derive(Clone, Debug)]
pub struct Pending {
    /// What it will do.
    pub op: Op,
    /// The line the panel shows: `Installing prism.ui-kit-dark 1.0.0…`.
    pub line: String,
    /// Frames the panel has shown it (the work starts after the panel had a chance to draw).
    age: u8,
    /// The person said yes to what the plan runs natively (K3): the plan may be applied.
    confirmed: bool,
}

/// A plan that runs native code in the game (a runtime package), waiting for a yes (K3).
#[derive(Clone, Debug)]
pub struct Confirm {
    /// The change to make once confirmed.
    pub op: Op,
    /// What the panel said it was doing.
    pub line: String,
    /// What the person is told: one line per fact.
    pub lines: Vec<String>,
}

/// What the Marketplace keeps.
#[derive(Debug, Default)]
pub struct MarketUi {
    pub tab: Tab,
    pub query: String,
    pub kind: Option<Kind>,
    pub tag: Option<String>,
    /// The package whose page is open.
    pub open: Option<String>,
    /// The version of it the page shows (`None`: the newest).
    pub shown: Option<Version>,
    /// Work in flight.
    pub pending: Option<Pending>,
    /// A change that runs native code in the game, waiting for a yes.
    pub confirm: Option<Confirm>,
    /// The last thing that went wrong, shown until the next command.
    pub error: Option<String>,
    /// Grows with every change the panel shows that the session does not know about.
    pub rev: u64,
    /// Decoded pictures by `(id, version, file)`; `None` when the file would not decode.
    pics: HashMap<(String, String, String), Option<Handle<Image>>>,
}

/// What the Marketplace asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum MarketCmd {
    /// Another tab.
    Tab(Tab),
    /// The text of the search field.
    Search(String),
    /// A kind filter (`None`: all).
    Kind(Option<Kind>),
    /// A tag filter (`None`: all).
    Tag(Option<String>),
    /// Open (`Some`) or close (`None`) a package's page.
    Open(Option<String>),
    /// Show this version of the open package.
    Show(Version),
    /// Install a package (a version, or the newest).
    Install {
        id: String,
        version: Option<Version>,
    },
    /// Move one package, or all of them, to the newest versions the requirements allow.
    Update(Option<String>),
    /// Remove a package from the project.
    Remove(String),
    /// Do the work that was shown (sent by the panel itself).
    Run,
    /// Yes to a change that runs native code in the game.
    Confirm,
    /// No to it.
    Decline,
}

impl Studio {
    /// Runs a command of the Marketplace.
    pub fn run_market(&mut self, c: MarketCmd, fx: &mut Vec<Effect>) {
        let m = &mut self.market;
        m.rev += 1;
        if !matches!(c, MarketCmd::Run) {
            m.error = None;
        }
        match c {
            MarketCmd::Tab(t) => {
                m.tab = t;
                m.open = None;
            }
            MarketCmd::Search(q) => m.query = q,
            MarketCmd::Kind(k) => m.kind = k,
            MarketCmd::Tag(t) => m.tag = t,
            MarketCmd::Open(id) => {
                m.open = id;
                m.shown = None;
            }
            MarketCmd::Show(v) => m.shown = Some(v),
            MarketCmd::Install { id, version } => {
                let line = match &version {
                    Some(v) => format!("Installing {id} {v}\u{2026}"),
                    None => format!("Installing {id}\u{2026}"),
                };
                let req = version.map(|v| VersionReq::exact(&v));
                self.start(Op::Install { id, req }, line, fx);
            }
            MarketCmd::Update(id) => {
                let line = match &id {
                    Some(id) => format!("Updating {id}\u{2026}"),
                    None => "Updating every package\u{2026}".to_string(),
                };
                self.start(Op::Update { id }, line, fx);
            }
            MarketCmd::Remove(id) => {
                let line = format!("Removing {id}\u{2026}");
                self.start(Op::Remove { id }, line, fx);
            }
            MarketCmd::Run => self.run_pending(fx),
            MarketCmd::Confirm => {
                if let Some(c) = self.market.confirm.take() {
                    self.market.pending = Some(Pending {
                        op: c.op,
                        line: c.line,
                        age: 0,
                        confirmed: true,
                    });
                }
            }
            MarketCmd::Decline => self.market.confirm = None,
        }
    }

    fn start(&mut self, op: Op, line: String, fx: &mut Vec<Effect>) {
        if self.market.pending.is_some() || self.market.confirm.is_some() {
            fx.push(toast_err(
                "Busy",
                "A package change is still running: wait for it to finish.",
            ));
            return;
        }
        if !self.is_open() {
            fx.push(toast_err(
                "No project open",
                "Open a project to install packages.",
            ));
            return;
        }
        self.market.pending = Some(Pending {
            op,
            line,
            age: 0,
            confirmed: false,
        });
    }

    fn run_pending(&mut self, fx: &mut Vec<Effect>) {
        /// What the plan came to.
        enum Done {
            Nothing,
            Ask(Vec<String>),
            Applied(Box<prism_studio_core::pkg::install::PkgPlan>),
        }
        let Some(p) = self.market.pending.take() else {
            return;
        };
        let Some(s) = &mut self.session else { return };
        let result = s
            .pkg_plan(&p.op)
            .map_err(|e| e.to_string())
            .and_then(|plan| {
                if plan.is_noop() {
                    return Ok(Done::Nothing);
                }
                // a package that runs native code in the game needs a yes first (K3)
                if !plan.native.is_empty() && !p.confirmed {
                    return Ok(Done::Ask(
                        plan.native.iter().flat_map(|n| n.lines()).collect(),
                    ));
                }
                s.pkg_apply(&plan)?;
                Ok(Done::Applied(Box::new(plan)))
            });
        match result {
            Ok(Done::Applied(plan)) => {
                self.undone += 1;
                self.revs.bar += 1;
                self.revs.doc += 1;
                self.revs.pages += 1;
                self.hist.rev += 1;
                self.bump_assets();
                let what: Vec<String> = plan.changes.iter().map(|c| c.describe()).collect();
                let mut text = format!("{}. Cmd+Z takes it back.", what.join(", "));
                if plan.rebuild {
                    match self.session().and_then(|s| s.native_notice()) {
                        Some(hint) => text += &format!("\n{hint}"),
                        None => text += "\nThe game is rebuilding with it (Build output).",
                    }
                }
                if !plan.notes.is_empty() {
                    text += &format!("\n{}", plan.notes.join("\n"));
                }
                fx.push(toast_ok(&plan.label, text));
            }
            Ok(Done::Ask(lines)) => {
                self.market.confirm = Some(Confirm {
                    op: p.op,
                    line: p.line,
                    lines,
                });
            }
            Ok(Done::Nothing) => fx.push(toast_ok(
                "Nothing to change",
                "The project already has that.",
            )),
            Err(e) => {
                self.market.error = Some(e.clone());
                fx.push(toast_err("Package change failed", e));
            }
        }
        self.market.rev += 1;
    }
}

// ---- the panel ----------------------------------------------------------------------------------

/// The part of the panel that is built again.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarketContent(u64);

/// The search field.
#[derive(Component)]
pub struct MarketSearch;

/// What the content redraws on.
fn signature(st: &Studio) -> u64 {
    let mut h = st.market.rev;
    let mut mix = |v: u64| h = h.wrapping_mul(1_000_003).wrapping_add(v);
    if let Some(s) = st.session() {
        // the project's own steps (an install, a removal); not the documents', which move with
        // every key typed in the code editor
        mix(s.project_undo().generation);
        for p in s.project().packages() {
            for b in p.id.bytes().chain(p.version.to_string().bytes()) {
                mix(b as u64);
            }
        }
        // a package published from the command line shows up
        mix(s.pkg_registry_stamp());
    } else {
        mix(u64::MAX);
    }
    mix(st.market.pending.as_ref().map_or(0, |p| 1 + p.age as u64));
    h
}

/// The Marketplace panel's body.
pub fn build_page(world: &mut World, body: Entity) {
    let studio = world.remove_resource::<Studio>().expect("the studio");
    let open = studio.is_open();
    let mut content = None;
    ui::build(world, |c, theme| {
        if !open {
            spawn_empty_state(
                c,
                theme,
                body,
                "studio.marketplace.empty",
                Icon::Cube,
                "No project open",
                "Open a project to install packages into it: materials, UI kits, script libraries.",
                None,
            );
            return;
        }
        let col = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    min_height: Val::Px(0.0),
                    min_width: Val::Px(0.0),
                    row_gap: Val::Px(6.0),
                    padding: UiRect::all(Val::Px(8.0)),
                    ..default()
                },
                ui::tid("studio.marketplace"),
                ChildOf(body),
            ))
            .id();
        let search = spawn_search_field(
            c,
            theme,
            col,
            "studio.marketplace.search",
            "Search packages by name, tag or kind",
        );
        c.entity(search).insert(MarketSearch);
        content = Some(
            c.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    min_height: Val::Px(0.0),
                    min_width: Val::Px(0.0),
                    row_gap: Val::Px(6.0),
                    ..default()
                },
                ChildOf(col),
            ))
            .id(),
        );
    });
    world.insert_resource(studio);
    if let Some(content) = content {
        fill(world, content);
    }
}

/// Builds `content`'s children and stamps the signature they were built for.
fn fill(world: &mut World, content: Entity) {
    let mut studio = world.remove_resource::<Studio>().expect("the studio");
    world
        .entity_mut(content)
        .insert(MarketContent(signature(&studio)));
    // pictures first: they need the image assets
    let pics = pictures(world, &mut studio);
    ui::build(world, |c, theme| {
        let Some(s) = studio.session() else { return };
        let reg = match s.pkg_registry() {
            Ok(r) => r,
            Err(e) => {
                ui::label(
                    c,
                    theme,
                    content,
                    TextRole::Small,
                    token::TEXT_TERTIARY,
                    e.to_string(),
                );
                return;
            }
        };
        tabs(c, theme, content, &studio, s, &reg);
        if let Some(p) = &studio.market.pending {
            let l = ui::label(
                c,
                theme,
                content,
                TextRole::Small,
                token::ACCENT_TOOLS,
                p.line.clone(),
            );
            c.entity(l).insert(ui::tid("studio.marketplace.busy"));
        }
        if let Some(q) = &studio.market.confirm {
            confirm_card(c, theme, content, q);
        }
        if let Some(e) = &studio.market.error {
            let l = ui::label(
                c,
                theme,
                content,
                TextRole::Small,
                token::TEXT_SECONDARY,
                e.clone(),
            );
            c.entity(l).insert(ui::tid("studio.marketplace.error"));
        }
        match (&studio.market.open, studio.market.tab) {
            (Some(id), _) => details(c, theme, content, &studio, s, &reg, id, &pics),
            (None, Tab::Browse) => browse(c, theme, content, &studio, s, &reg, &pics),
            (None, Tab::Installed) => installed(c, theme, content, s, &reg, &pics),
        }
    });
    world.insert_resource(studio);
}

type Pics = HashMap<(String, String, String), Handle<Image>>;

/// Decodes the pictures the shown page needs (once each) and returns the ones that decoded.
fn pictures(world: &mut World, studio: &mut Studio) -> Pics {
    let mut want: Vec<(IndexEntry, String)> = Vec::new();
    if let Some(s) = studio.session()
        && let Ok(reg) = s.pkg_registry()
    {
        match &studio.market.open {
            Some(id) => {
                let entry = studio
                    .market
                    .shown
                    .as_ref()
                    .and_then(|v| reg.entry(id, v))
                    .or_else(|| reg.latest(id));
                if let Some(e) = entry {
                    for f in e.thumbnail.iter().chain(e.gallery.iter()) {
                        want.push((e.clone(), f.clone()));
                    }
                }
            }
            None => {
                for sum in reg.search(
                    &studio.market.query,
                    studio.market.kind,
                    studio.market.tag.as_deref(),
                ) {
                    if let Some(t) = &sum.newest.thumbnail {
                        want.push((sum.newest.clone(), t.clone()));
                    }
                }
                for p in s.project().packages() {
                    if let Some(e) = reg.entry(&p.id, &p.version)
                        && let Some(t) = &e.thumbnail
                    {
                        want.push((e.clone(), t.clone()));
                    }
                }
            }
        }
        for (e, f) in want {
            let key = (e.id.clone(), e.version.to_string(), f.clone());
            if studio.market.pics.contains_key(&key) {
                continue;
            }
            let handle = reg
                .media(&e, &f)
                .and_then(|b| image::load_from_memory(&b).ok())
                .map(|img| {
                    let img = img.thumbnail(320, 200).to_rgba8();
                    let (w, h) = img.dimensions();
                    Image::new(
                        Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        img.into_raw(),
                        TextureFormat::Rgba8UnormSrgb,
                        RenderAssetUsages::RENDER_WORLD,
                    )
                })
                .map(|img| world.resource_mut::<Assets<Image>>().add(img));
            studio.market.pics.insert(key, handle);
        }
    }
    studio
        .market
        .pics
        .iter()
        .filter_map(|(k, v)| v.clone().map(|h| (k.clone(), h)))
        .collect()
}

fn kind_icon(k: Kind) -> Icon {
    match k {
        Kind::AssetPack => Icon::Folder,
        Kind::MaterialPack => Icon::Grid,
        Kind::UiKit => Icon::Layers,
        Kind::ScriptLibrary => Icon::Code,
        Kind::EditorTool | Kind::Runtime => Icon::Cube,
    }
}

fn kinds_text(kinds: &[Kind]) -> String {
    kinds
        .iter()
        .map(|k| k.label())
        .collect::<Vec<_>>()
        .join(", ")
}

fn tabs(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    studio: &Studio,
    s: &Session,
    reg: &Registry,
) {
    let row = ui::hbox(c, parent, 6.0);
    let outdated = install::outdated(s.project(), reg).len();
    let n = s.project().packages().len();
    let installed_label = match outdated {
        0 => format!("Installed ({n})"),
        u => format!(
            "Installed ({n}) \u{b7} {u} update{}",
            if u == 1 { "" } else { "s" }
        ),
    };
    for (t, id, label) in [
        (
            Tab::Browse,
            "studio.marketplace.tab.browse",
            "Browse".to_string(),
        ),
        (
            Tab::Installed,
            "studio.marketplace.tab.installed",
            installed_label,
        ),
    ] {
        ui::button(
            c,
            theme,
            row,
            id,
            &label,
            None,
            None,
            if t == studio.market.tab && studio.market.open.is_none() {
                ButtonKind::Primary
            } else {
                ButtonKind::Ghost
            },
            StudioCommand::Market(MarketCmd::Tab(t)),
            true,
        );
    }
}

fn thumb(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    e: &IndexEntry,
    px: (f32, f32),
    pics: &Pics,
) {
    let tile = c
        .spawn((
            Node {
                width: Val::Px(px.0),
                height: Val::Px(px.1),
                flex_shrink: 0.0,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(Val::Px(4.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_HIGH)),
            ChildOf(parent),
        ))
        .id();
    let handle = e
        .thumbnail
        .as_ref()
        .and_then(|f| pics.get(&(e.id.clone(), e.version.to_string(), f.clone())));
    match handle {
        Some(h) => {
            c.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                ImageNode::new(h.clone()),
                Pickable::IGNORE,
                ChildOf(tile),
            ));
        }
        None => {
            let k = e.kinds.first().copied().unwrap_or(Kind::AssetPack);
            ui::icon(
                c,
                theme,
                tile,
                kind_icon(k),
                px.1.min(px.0) * 0.45,
                token::TEXT_TERTIARY,
            );
        }
    }
}

fn wrap_row(c: &mut Commands, parent: Entity) -> Entity {
    let row = ui::hbox(c, parent, 4.0);
    c.entity(row).insert(Node {
        flex_wrap: FlexWrap::Wrap,
        column_gap: Val::Px(4.0),
        row_gap: Val::Px(4.0),
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    });
    row
}

fn filters(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio, reg: &Registry) {
    let row = wrap_row(c, parent);
    let chip = |c: &mut Commands, id: String, label: &str, on: bool, cmd: MarketCmd| {
        ui::button(
            c,
            theme,
            row,
            id,
            label,
            None,
            None,
            if on {
                ButtonKind::Primary
            } else {
                ButtonKind::Ghost
            },
            StudioCommand::Market(cmd),
            true,
        );
    };
    chip(
        c,
        "studio.marketplace.kind.all".into(),
        "All kinds",
        studio.market.kind.is_none(),
        MarketCmd::Kind(None),
    );
    for k in Kind::ALL {
        let on = studio.market.kind == Some(k);
        chip(
            c,
            format!("studio.marketplace.kind.{}", k.id()),
            k.label(),
            on,
            MarketCmd::Kind(if on { None } else { Some(k) }),
        );
    }
    let tags = reg.tags();
    if !tags.is_empty() {
        let row = wrap_row(c, parent);
        for t in tags {
            let on = studio.market.tag.as_deref() == Some(t.as_str());
            ui::button(
                c,
                theme,
                row,
                format!("studio.marketplace.tag.{t}"),
                &format!("#{t}"),
                None,
                None,
                if on {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Ghost
                },
                StudioCommand::Market(MarketCmd::Tag(if on { None } else { Some(t) })),
                true,
            );
        }
    }
}

fn installed_version(s: &Session, id: &str) -> Option<Version> {
    s.project()
        .packages()
        .iter()
        .find(|p| p.id == id)
        .map(|p| p.version.clone())
}

fn text_column(c: &mut Commands, parent: Entity) -> Entity {
    let text = ui::vbox(c, parent, 1.0);
    c.entity(text).insert(Node {
        flex_direction: FlexDirection::Column,
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_width: Val::Px(0.0),
        ..default()
    });
    text
}

fn row_node() -> Node {
    Node {
        width: Val::Percent(100.0),
        padding: UiRect::axes(Val::Px(8.0), Val::Px(6.0)),
        column_gap: Val::Px(10.0),
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    }
}

fn browse(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    studio: &Studio,
    s: &Session,
    reg: &Registry,
    pics: &Pics,
) {
    filters(c, theme, parent, studio, reg);
    let list = ui::scroll_area(c, parent);
    let found = reg.search(
        &studio.market.query,
        studio.market.kind,
        studio.market.tag.as_deref(),
    );
    if found.is_empty() {
        let msg = if reg.is_empty() {
            "The registry is empty. `prism pkg publish --local <folder>` adds a package."
        } else {
            "No package matches."
        };
        let l = ui::label(c, theme, list, TextRole::Small, token::TEXT_TERTIARY, msg);
        c.entity(l).insert(ui::tid("studio.marketplace.none"));
        return;
    }
    for sum in &found {
        let e = sum.newest;
        let row = ui::clickable_row(
            c,
            theme,
            list,
            row_node(),
            StudioCommand::Market(MarketCmd::Open(Some(e.id.clone()))),
        );
        c.entity(row)
            .insert(ui::tid(format!("studio.marketplace.card.{}", e.id)));
        thumb(c, theme, row, e, (64.0, 44.0), pics);
        let text = text_column(c, row);
        ui::label(
            c,
            theme,
            text,
            TextRole::Body,
            token::TEXT_PRIMARY,
            format!("{}  {}", e.name, e.version),
        );
        ui::label(
            c,
            theme,
            text,
            TextRole::Small,
            token::TEXT_TERTIARY,
            format!("{} \u{b7} {}", kinds_text(&e.kinds), e.id),
        );
        if !e.description.is_empty() {
            ui::label(
                c,
                theme,
                text,
                TextRole::Small,
                token::TEXT_SECONDARY,
                e.description.clone(),
            );
        }
        if let Some(v) = installed_version(s, &e.id) {
            ui::chip(
                c,
                theme,
                row,
                Icon::Check,
                &format!("Installed {v}"),
                token::ACCENT_TOOLS,
            );
        }
    }
}

fn installed(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    s: &Session,
    reg: &Registry,
    pics: &Pics,
) {
    let out = install::outdated(s.project(), reg);
    let bar = ui::hbox(c, parent, 6.0);
    ui::button(
        c,
        theme,
        bar,
        "studio.marketplace.update_all",
        "Update all",
        Some(Icon::Refresh),
        None,
        ButtonKind::Secondary,
        StudioCommand::Market(MarketCmd::Update(None)),
        !out.is_empty(),
    );
    let list = ui::scroll_area(c, parent);
    let pkgs = s.project().packages();
    if pkgs.is_empty() {
        let l = ui::label(
            c,
            theme,
            list,
            TextRole::Small,
            token::TEXT_TERTIARY,
            "Nothing installed. Browse the registry and press Install.",
        );
        c.entity(l)
            .insert(ui::tid("studio.marketplace.installed.none"));
        return;
    }
    for p in pkgs {
        let row = ui::clickable_row(
            c,
            theme,
            list,
            row_node(),
            StudioCommand::Market(MarketCmd::Open(Some(p.id.clone()))),
        );
        c.entity(row)
            .insert(ui::tid(format!("studio.marketplace.installed.{}", p.id)));
        match reg.entry(&p.id, &p.version) {
            Some(e) => thumb(c, theme, row, e, (48.0, 34.0), pics),
            None => {
                let t = ui::vbox(c, row, 0.0);
                c.entity(t).insert(Node {
                    width: Val::Px(48.0),
                    height: Val::Px(34.0),
                    flex_shrink: 0.0,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    ..default()
                });
                ui::icon(c, theme, t, Icon::Cube, 20.0, token::TEXT_TERTIARY);
            }
        }
        let text = text_column(c, row);
        let name = p
            .manifest
            .as_ref()
            .map_or_else(|| p.id.clone(), |m| m.name.clone());
        ui::label(
            c,
            theme,
            text,
            TextRole::Body,
            token::TEXT_PRIMARY,
            format!(
                "{name}  {}{}",
                p.version,
                if p.linked { "  (linked)" } else { "" }
            ),
        );
        let sub = p.problem.clone().unwrap_or_else(|| p.id.clone());
        ui::label(c, theme, text, TextRole::Small, token::TEXT_TERTIARY, sub);
        if let Some(o) = out.iter().find(|o| o.id == p.id) {
            ui::button(
                c,
                theme,
                row,
                format!("studio.marketplace.update.{}", p.id),
                &format!("Update to {}", o.available),
                Some(Icon::Refresh),
                None,
                ButtonKind::Primary,
                StudioCommand::Market(MarketCmd::Update(Some(p.id.clone()))),
                true,
            );
        }
        if p.manifest
            .as_ref()
            .is_some_and(|m| m.kinds.contains(&Kind::EditorTool))
        {
            extension_controls(c, theme, row, s, p);
        }
        ui::button(
            c,
            theme,
            row,
            format!("studio.marketplace.remove.{}", p.id),
            "Remove",
            Some(Icon::Trash),
            None,
            ButtonKind::Ghost,
            StudioCommand::Market(MarketCmd::Remove(p.id.clone())),
            true,
        );
    }
}

/// What an editor tool adds to its row: whether it runs in this project, and its permissions.
fn extension_controls(
    c: &mut Commands,
    theme: &PrismTheme,
    row: Entity,
    s: &Session,
    p: &prism_studio_core::pkg::PkgMount,
) {
    use crate::ext_ui::ExtCmd;
    let settings = prism_studio_core::ext::settings::load(s.project().root());
    let on = !settings.disabled.contains(&p.id);
    let declared = p
        .manifest
        .as_ref()
        .map(|m| m.permissions.clone())
        .unwrap_or_default();
    if !declared.is_empty() {
        let approved = settings.approved.get(&p.id).cloned().unwrap_or_default();
        let all = declared.iter().all(|d| approved.contains(d));
        let names = declared
            .iter()
            .map(|d| d.id())
            .collect::<Vec<_>>()
            .join(", ");
        ui::button(
            c,
            theme,
            row,
            format!("studio.marketplace.approve.{}", p.id),
            &if all {
                format!("Revoke {names}")
            } else {
                format!("Allow {names}")
            },
            Some(Icon::Check),
            None,
            if all {
                ButtonKind::Ghost
            } else {
                ButtonKind::Secondary
            },
            StudioCommand::Ext(ExtCmd::Approve {
                ext: p.id.clone(),
                on: !all,
            }),
            true,
        );
    }
    ui::button(
        c,
        theme,
        row,
        format!("studio.marketplace.enable.{}", p.id),
        if on { "Turn off" } else { "Turn on" },
        None,
        None,
        ButtonKind::Ghost,
        StudioCommand::Ext(ExtCmd::Enable {
            ext: p.id.clone(),
            on: !on,
        }),
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn details(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    studio: &Studio,
    s: &Session,
    reg: &Registry,
    id: &str,
    pics: &Pics,
) {
    ui::button(
        c,
        theme,
        parent,
        "studio.marketplace.back",
        "Back",
        Some(Icon::ChevronLeft),
        None,
        ButtonKind::Ghost,
        StudioCommand::Market(MarketCmd::Open(None)),
        true,
    );
    let versions = reg.versions(id);
    let shown = studio
        .market
        .shown
        .as_ref()
        .and_then(|v| reg.entry(id, v))
        .or_else(|| reg.latest(id));
    let installed = installed_version(s, id);
    let page = ui::scroll_area(c, parent);
    let idle = studio.market.pending.is_none();
    let Some(e) = shown else {
        // installed from somewhere that is not in this registry: say what is known
        let l = ui::label(
            c,
            theme,
            page,
            TextRole::Body,
            token::TEXT_PRIMARY,
            format!("{id} is not in the registry."),
        );
        c.entity(l)
            .insert(ui::tid("studio.marketplace.details.missing"));
        if let Some(v) = &installed {
            ui::label(
                c,
                theme,
                page,
                TextRole::Small,
                token::TEXT_TERTIARY,
                format!("Installed: {v}"),
            );
            ui::button(
                c,
                theme,
                page,
                "studio.marketplace.details.remove",
                "Remove",
                Some(Icon::Trash),
                None,
                ButtonKind::Secondary,
                StudioCommand::Market(MarketCmd::Remove(id.to_string())),
                idle,
            );
        }
        return;
    };
    c.entity(page).insert(ui::tid("studio.marketplace.details"));
    let head = ui::hbox(c, page, 12.0);
    thumb(c, theme, head, e, (160.0, 100.0), pics);
    let t = ui::vbox(c, head, 2.0);
    ui::label(
        c,
        theme,
        t,
        TextRole::Title,
        token::TEXT_PRIMARY,
        format!("{}  {}", e.name, e.version),
    );
    ui::label(
        c,
        theme,
        t,
        TextRole::Small,
        token::TEXT_TERTIARY,
        format!("{} \u{b7} {}", kinds_text(&e.kinds), e.id),
    );
    if !e.authors.is_empty() {
        ui::label(
            c,
            theme,
            t,
            TextRole::Small,
            token::TEXT_SECONDARY,
            format!("by {}", e.authors.join(", ")),
        );
    }
    if let Some(l) = &e.license {
        ui::label(
            c,
            theme,
            t,
            TextRole::Small,
            token::TEXT_SECONDARY,
            format!("License {l}"),
        );
    }
    let actions = ui::hbox(c, page, 6.0);
    let newest = reg.latest(id).map(|n| n.version.clone());
    let install_cmd = StudioCommand::Market(MarketCmd::Install {
        id: id.to_string(),
        version: Some(e.version.clone()),
    });
    match &installed {
        None => {
            ui::button(
                c,
                theme,
                actions,
                "studio.marketplace.details.install",
                &format!("Install {}", e.version),
                Some(Icon::Plus),
                None,
                ButtonKind::Primary,
                install_cmd,
                idle,
            );
        }
        Some(v) => {
            let linked = s
                .project()
                .manifest()
                .packages
                .get(id)
                .is_some_and(|d| matches!(d, PackageDep::Link { .. }));
            if *v != e.version && !linked {
                ui::button(
                    c,
                    theme,
                    actions,
                    "studio.marketplace.details.install",
                    &if e.version > *v {
                        format!("Update to {}", e.version)
                    } else {
                        format!("Switch to {}", e.version)
                    },
                    Some(Icon::Refresh),
                    None,
                    ButtonKind::Primary,
                    install_cmd,
                    idle,
                );
            } else {
                ui::chip(
                    c,
                    theme,
                    actions,
                    Icon::Check,
                    &format!("Installed {v}"),
                    token::ACCENT_TOOLS,
                );
            }
            ui::button(
                c,
                theme,
                actions,
                "studio.marketplace.details.remove",
                "Remove",
                Some(Icon::Trash),
                None,
                ButtonKind::Secondary,
                StudioCommand::Market(MarketCmd::Remove(id.to_string())),
                idle,
            );
        }
    }
    if let Some(n) = &newest
        && *n != e.version
    {
        ui::label(
            c,
            theme,
            page,
            TextRole::Small,
            token::TEXT_TERTIARY,
            format!("{n} is the newest version"),
        );
    }
    if !e.description.is_empty() {
        ui::label(
            c,
            theme,
            page,
            TextRole::Body,
            token::TEXT_SECONDARY,
            e.description.clone(),
        );
    }
    let gallery: Vec<&Handle<Image>> = e
        .gallery
        .iter()
        .filter_map(|f| pics.get(&(e.id.clone(), e.version.to_string(), f.clone())))
        .collect();
    if !gallery.is_empty() {
        let row = ui::hbox(c, page, 6.0);
        for h in gallery {
            c.spawn((
                Node {
                    width: Val::Px(140.0),
                    height: Val::Px(90.0),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    ..default()
                },
                ImageNode::new(h.clone()),
                Pickable::IGNORE,
                ChildOf(row),
            ));
        }
    }
    section(c, theme, page, "Versions");
    for v in versions.iter().rev() {
        let row = ui::hbox(c, page, 8.0);
        ui::button(
            c,
            theme,
            row,
            format!("studio.marketplace.version.{}", v.version),
            &v.version.to_string(),
            None,
            None,
            if v.version == e.version {
                ButtonKind::Primary
            } else {
                ButtonKind::Ghost
            },
            StudioCommand::Market(MarketCmd::Show(v.version.clone())),
            true,
        );
        let now = if installed.as_ref() == Some(&v.version) {
            " \u{b7} installed"
        } else {
            ""
        };
        ui::label(
            c,
            theme,
            row,
            TextRole::Small,
            token::TEXT_TERTIARY,
            format!("{}{now}", size_text(v.size)),
        );
    }
    section(c, theme, page, &format!("Changelog {}", e.version));
    let log = if e.changelog.trim().is_empty() {
        "No notes for this version."
    } else {
        e.changelog.trim()
    };
    for line in log.lines().take(24) {
        ui::label(
            c,
            theme,
            page,
            TextRole::Small,
            token::TEXT_SECONDARY,
            line.to_string(),
        );
    }
    section(c, theme, page, "Depends on");
    if e.depends.is_empty() {
        ui::label(
            c,
            theme,
            page,
            TextRole::Small,
            token::TEXT_TERTIARY,
            "Nothing",
        );
    }
    for (d, req) in &e.depends {
        ui::label(
            c,
            theme,
            page,
            TextRole::Small,
            token::TEXT_SECONDARY,
            format!("{d} {req}"),
        );
    }
    if !e.provides.is_empty() {
        section(c, theme, page, "Provides");
        for p in &e.provides {
            ui::label(
                c,
                theme,
                page,
                TextRole::Small,
                token::TEXT_SECONDARY,
                p.clone(),
            );
        }
    }
    section(c, theme, page, "Permissions");
    if e.permissions.is_empty() {
        let l = ui::label(
            c,
            theme,
            page,
            TextRole::Small,
            token::TEXT_TERTIARY,
            "None: it only adds files to the project.",
        );
        c.entity(l)
            .insert(ui::tid("studio.marketplace.details.permissions"));
    }
    for (i, p) in e.permissions.iter().enumerate() {
        let l = ui::label(
            c,
            theme,
            page,
            TextRole::Small,
            token::TEXT_SECONDARY,
            format!("{}: {}", p.id(), p.describe()),
        );
        c.entity(l).insert(ui::tid(format!(
            "studio.marketplace.details.permission.{i}"
        )));
    }
    if !e.permissions.is_empty()
        && let Some(m) = s.project().packages().iter().find(|m| m.id == e.id)
    {
        // an editor tool runs without the permissions the person at this keyboard has not approved
        let approved = prism_studio_core::ext::settings::load(s.project().root())
            .approved
            .get(&m.id)
            .cloned()
            .unwrap_or_default();
        let all = e.permissions.iter().all(|p| approved.contains(p));
        let l = ui::label(
            c,
            theme,
            page,
            TextRole::Small,
            if all {
                token::TEXT_SECONDARY
            } else {
                token::TEXT_TERTIARY
            },
            if all {
                "Approved in this project.".to_string()
            } else {
                "Not approved in this project: a call that needs one fails with an error. Approve it in Installed."
                    .to_string()
            },
        );
        c.entity(l)
            .insert(ui::tid("studio.marketplace.details.approved"));
    }
    if !e.tags.is_empty() {
        ui::label(
            c,
            theme,
            page,
            TextRole::Small,
            token::TEXT_TERTIARY,
            e.tags
                .iter()
                .map(|t| format!("#{t}"))
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
}

fn section(c: &mut Commands, theme: &PrismTheme, parent: Entity, title: &str) {
    ui::label(
        c,
        theme,
        parent,
        TextRole::CaptionStrong,
        token::TEXT_PRIMARY,
        title.to_string(),
    );
}

fn size_text(n: u64) -> String {
    if n >= 1 << 20 {
        format!("{:.1} MB", n as f64 / (1 << 20) as f64)
    } else if n >= 1 << 10 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

// ---- systems ------------------------------------------------------------------------------------

fn is_descendant(world: &World, mut e: Entity, of: Entity) -> bool {
    while let Some(p) = world.get::<ChildOf>(e) {
        if p.parent() == of {
            return true;
        }
        e = p.parent();
    }
    false
}

/// Redraws the content when what it shows moved (the search field is not touched).
pub fn sync(world: &mut World) {
    let mut q = world.query::<(Entity, &HostPageBody)>();
    let Some(body) = q
        .iter(world)
        .find(|(_, p)| p.0 == pages::MARKETPLACE)
        .map(|(e, _)| e)
    else {
        return;
    };
    let mut cq = world.query::<(Entity, &MarketContent)>();
    let content = cq
        .iter(world)
        .find(|(e, _)| is_descendant(world, *e, body))
        .map(|(e, m)| (e, *m));
    let studio_open = world.resource::<Studio>().is_open();
    // behind another tab it stays as it is, and catches up when it shows
    if content.is_some() && studio_open && !crate::dock::dock_shows(world, pages::MARKETPLACE) {
        return;
    }
    let sig = signature(world.resource::<Studio>());
    match content {
        Some((e, built)) if studio_open => {
            if built == MarketContent(sig) {
                return;
            }
            let kids: Vec<Entity> = world
                .get::<Children>(e)
                .map(|c| c.iter().collect())
                .unwrap_or_default();
            for k in kids {
                world.entity_mut(k).despawn();
            }
            fill(world, e);
        }
        // a project opened or closed since the page was built: build it all again
        Some(_) | None => {
            let has_content = world.get::<Children>(body).is_some_and(|c| !c.is_empty());
            if content.is_none() && has_content && !studio_open {
                return; // the empty state is already there
            }
            let kids: Vec<Entity> = world
                .get::<Children>(body)
                .map(|c| c.iter().collect())
                .unwrap_or_default();
            for k in kids {
                world.entity_mut(k).despawn();
            }
            build_page(world, body);
        }
    }
}

/// The question before a package runs native code in the game: what it is, what its crate depends
/// on, and Install / Cancel (K3).
fn confirm_card(c: &mut Commands, theme: &PrismTheme, parent: Entity, q: &Confirm) {
    let card = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                padding: UiRect::all(Val::Px(10.0)),
                margin: UiRect::vertical(Val::Px(6.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED)),
            ui::tid("studio.marketplace.confirm"),
        ))
        .id();
    c.entity(parent).add_child(card);
    ui::label(
        c,
        theme,
        card,
        TextRole::Body,
        token::TEXT_PRIMARY,
        "This runs native code in your game".to_string(),
    );
    for (i, line) in q.lines.iter().enumerate() {
        let l = ui::label(
            c,
            theme,
            card,
            TextRole::Small,
            token::TEXT_SECONDARY,
            line.clone(),
        );
        c.entity(l)
            .insert(ui::tid(format!("studio.marketplace.confirm.line.{i}")));
    }
    ui::label(
        c,
        theme,
        card,
        TextRole::Small,
        token::TEXT_TERTIARY,
        "The game is rebuilt with it. Only install packages you trust.".to_string(),
    );
    let row = c
        .spawn(Node {
            column_gap: Val::Px(8.0),
            ..default()
        })
        .id();
    c.entity(card).add_child(row);
    ui::button(
        c,
        theme,
        row,
        "studio.marketplace.confirm.yes",
        "Install and rebuild",
        None,
        None,
        ButtonKind::Primary,
        StudioCommand::Market(MarketCmd::Confirm),
        true,
    );
    ui::button(
        c,
        theme,
        row,
        "studio.marketplace.confirm.no",
        "Cancel",
        None,
        None,
        ButtonKind::Ghost,
        StudioCommand::Market(MarketCmd::Decline),
        true,
    );
}

/// Lets the panel draw what it is about to do, then does it.
pub fn tick(mut studio: ResMut<Studio>, mut out: MessageWriter<StudioCommand>) {
    let Some(p) = studio.bypass_change_detection().market.pending.as_mut() else {
        return;
    };
    p.age = p.age.saturating_add(1);
    if p.age == 6 {
        out.write(StudioCommand::Market(MarketCmd::Run));
    }
}

/// The search field's text goes to the model.
pub fn on_search(
    ev: On<SearchChanged>,
    fields: Query<(), With<MarketSearch>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if fields.get(ev.entity).is_ok() {
        out.write(StudioCommand::Market(MarketCmd::Search(ev.text.clone())));
    }
}
