//! The Sound panel's page: the head (tabs), and the body of the tab that is open.
//!
//! The page is built again when [`SoundView::rev`] moves. What changes many times a second (the meters, the LUFS numbers, the pad's dot, the
//! values beside the sliders) is not built again: it carries a marker component and [`paint`] writes it from the view each frame, so that a
//! slider that is being dragged is never taken from under the pointer.

use bevy::picking::events::{PointerDrag, PointerPress};
use bevy::prelude::*;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::ui_widgets::{SliderValue, ValueChange};
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::ButtonKind;
use prism_studio_core::check::Severity;
use prism_studio_core::sound::library::CALLS;
use prism_studio_core::sound::{Entry, Kind, Section, UsedKind};

use super::{Knob, Slot, SoundCmd, SoundView, Source, Tab};
use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::ui;

/// The pad's reach: metres from the listener to its edge.
pub const PAD_REACH: f32 = 20.0;
const PAD_PX: f32 = 240.0;

pub fn plugin(app: &mut App) {
    app.add_observer(on_slider)
        .add_observer(on_pad_press)
        .add_observer(on_pad_drag);
    app.add_systems(Update, (refresh, paint).chain());
}

/// A button that carries its id as a `Name` too (the scripted check finds controls by it).
#[allow(clippy::too_many_arguments)]
fn btn(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: impl Into<std::borrow::Cow<'static, str>>,
    label: &str,
    icon: Option<Icon>,
    kbd: Option<&str>,
    kind: ButtonKind,
    command: StudioCommand,
    enabled: bool,
) -> Entity {
    let id: std::borrow::Cow<'static, str> = id.into();
    let e = ui::button(
        c,
        theme,
        parent,
        id.clone(),
        label,
        icon,
        kbd,
        kind,
        command,
        enabled,
    );
    c.entity(e).insert(Name::new(id));
    e
}

fn cmd(c: SoundCmd) -> StudioCommand {
    StudioCommand::Sound(c)
}

#[derive(Component)]
struct SoundRoot {
    built: u64,
}

/// A slider of the panel and what it moves.
#[derive(Component, Clone, Copy)]
struct SoundSlider(Knob);

/// The square a source is dragged on.
#[derive(Component)]
struct Pad;

#[derive(Component)]
struct PadDot;

#[derive(Component)]
struct PadText;

/// A text that follows the view.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Live {
    Momentary,
    ShortTerm,
    TruePeak,
    Voices,
    Param(usize),
    Bus(usize),
    Clock,
}

/// A meter bar of a channel (`side` 0 left, 1 right) or of a group.
#[derive(Component, Clone, Copy)]
struct Bar {
    group: bool,
    index: usize,
    side: usize,
}

pub fn build_page(world: &mut World, body: Entity) {
    let rev = world.resource::<Studio>().sound.rev;
    let root = world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                min_width: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ui::tid("studio.sound.root"),
            Name::new("studio.sound.root"),
            SoundRoot { built: rev },
            ChildOf(body),
        ))
        .id();
    fill(world, root);
}

fn refresh(world: &mut World) {
    let rev = world.resource::<Studio>().sound.rev;
    let stale: Vec<Entity> = world
        .query::<(Entity, &SoundRoot)>()
        .iter(world)
        .filter(|(_, r)| r.built != rev)
        .map(|(e, _)| e)
        .collect();
    for root in stale {
        let kids: Vec<Entity> = world
            .get::<Children>(root)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        for k in kids {
            world.entity_mut(k).despawn();
        }
        world.entity_mut(root).insert(SoundRoot { built: rev });
        fill(world, root);
    }
}

fn fill(world: &mut World, root: Entity) {
    world.resource_scope(|world: &mut World, studio: Mut<Studio>| {
        ui::build(world, |c, theme| {
            let v = &studio.sound;
            head(c, theme, root, v);
            let scroll = ui::scroll_area(c, root);
            let body = c
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(10.0),
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                        ..default()
                    },
                    ui::tid("studio.sound.body"),
                    ChildOf(scroll),
                ))
                .id();
            if studio.session().is_none() {
                ui::note(
                    c,
                    theme,
                    body,
                    TextRole::Body,
                    token::TEXT_SECONDARY,
                    "Open a project to edit its sound.",
                );
                return;
            }
            match v.tab {
                Tab::Library => library(c, theme, body, v),
                Tab::Audition => audition(c, theme, body, v),
                Tab::Mixer => mixer(c, theme, body, v),
                Tab::Record => record(c, theme, body, v),
            }
        });
    });
}

fn head(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &SoundView) {
    let row = c
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                flex_wrap: FlexWrap::Wrap,
                row_gap: Val::Px(4.0),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    for (t, label, id) in [
        (Tab::Library, "Library", "library"),
        (Tab::Audition, "Audition", "audition"),
        (Tab::Mixer, "Mixer", "mixer"),
        (Tab::Record, "Record", "record"),
    ] {
        btn(
            c,
            theme,
            row,
            format!("studio.sound.tab.{id}"),
            label,
            None,
            None,
            if v.tab == t {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            },
            cmd(SoundCmd::Tab(t)),
            true,
        );
    }
    btn(
        c,
        theme,
        row,
        "studio.sound.refresh",
        "Refresh",
        Some(Icon::Refresh),
        None,
        ButtonKind::Ghost,
        cmd(SoundCmd::Refresh),
        true,
    );
    btn(
        c,
        theme,
        row,
        "studio.sound.maximise",
        "Wide",
        Some(Icon::Maximize),
        None,
        ButtonKind::Ghost,
        StudioCommand::Dock(crate::dock::DockCmd::Maximise),
        true,
    );
    let banks = v
        .library
        .entries
        .iter()
        .filter(|e| e.kind == Kind::Bank)
        .count();
    let (errors, warnings) = (
        v.problems
            .iter()
            .filter(|p| p.severity == Severity::Error)
            .count(),
        v.problems
            .iter()
            .filter(|p| p.severity == Severity::Warning)
            .count(),
    );
    let summary = format!(
        "{banks} banks · {} sound files · {errors} errors, {warnings} warnings",
        v.library.audio.len()
    );
    let l = ui::label(
        c,
        theme,
        row,
        TextRole::Small,
        token::TEXT_TERTIARY,
        summary,
    );
    c.entity(l).insert(ui::tid("studio.sound.summary"));
}

fn section_title(c: &mut Commands, theme: &PrismTheme, parent: Entity, text: &str) {
    let l = ui::label(
        c,
        theme,
        parent,
        TextRole::SmallStrong,
        token::TEXT_SECONDARY,
        text,
    );
    c.entity(l).insert(Node {
        margin: UiRect::top(Val::Px(6.0)),
        ..default()
    });
}

// ---- library ---------------------------------------------------------------------------------------

fn library(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &SoundView) {
    let chips = c
        .spawn((
            Node {
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(4.0),
                flex_wrap: FlexWrap::Wrap,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    for s in Section::ALL {
        let n = if s == Section::Voices {
            v.library.voices().len()
        } else {
            v.library.in_section(s).len()
        };
        btn(
            c,
            theme,
            chips,
            format!("studio.sound.section.{}", s.title().to_lowercase()),
            &format!("{} {n}", s.title()),
            None,
            None,
            if v.section == s {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            },
            cmd(SoundCmd::Section(s)),
            true,
        );
    }
    let cols = c
        .spawn((
            Node {
                column_gap: Val::Px(14.0),
                align_items: AlignItems::FlexStart,
                flex_wrap: FlexWrap::Wrap,
                row_gap: Val::Px(10.0),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let list = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_width: Val::Px(320.0),
                flex_basis: Val::Px(380.0),
                ..default()
            },
            ui::tid("studio.sound.list"),
            ChildOf(cols),
        ))
        .id();
    if v.section == Section::Voices {
        voices(c, theme, list, v);
    } else {
        let entries = v.library.in_section(v.section);
        if entries.is_empty() {
            ui::note(
                c,
                theme,
                list,
                TextRole::Body,
                token::TEXT_TERTIARY,
                format!("No {} in this project.", v.section.title().to_lowercase()),
            );
        }
        for e in entries.iter().take(400) {
            entry_row(c, theme, list, v, e);
        }
        if entries.len() > 400 {
            ui::label(
                c,
                theme,
                list,
                TextRole::Small,
                token::TEXT_TERTIARY,
                format!("… {} more", entries.len() - 400),
            );
        }
        if v.section == Section::Banks {
            let unused = v.library.unused_banks();
            if !unused.is_empty() {
                ui::label(
                    c,
                    theme,
                    list,
                    TextRole::Small,
                    token::TEXT_TERTIARY,
                    format!(
                        "{} banks are named by nothing (no data file, creature, script or Rust source): {}",
                        unused.len(),
                        unused
                            .iter()
                            .take(6)
                            .map(|e| e.id.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                );
            }
        }
    }
    let detail = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                width: Val::Px(450.0),
                flex_shrink: 0.0,
                ..default()
            },
            ui::tid("studio.sound.detail"),
            ChildOf(cols),
        ))
        .id();
    selected(c, theme, detail, v);
}

fn problems_badge(v: &SoundView, e: &Entry) -> (usize, bool) {
    let p = v.problems_of(&e.rel);
    (p.len(), p.iter().any(|p| p.severity == Severity::Error))
}

fn entry_row(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &SoundView, e: &Entry) {
    let doc = e.doc();
    let on = v.selected.as_deref() == Some(doc.as_str());
    let row = ui::clickable_row(
        c,
        theme,
        parent,
        Node {
            padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
            column_gap: Val::Px(8.0),
            align_items: AlignItems::Center,
            ..default()
        },
        cmd(SoundCmd::Select(doc.clone())),
    );
    c.entity(row)
        .insert((Name::new("studio.sound.row"), ui::tid("studio.sound.row")));
    if on {
        c.entity(row)
            .insert(BackgroundColor(theme.color(token::SURFACE_HIGH)));
    }
    ui::label(
        c,
        theme,
        row,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        e.id.clone(),
    );
    ui::label(
        c,
        theme,
        row,
        TextRole::Small,
        token::TEXT_TERTIARY,
        e.summary.clone(),
    );
    let (n, error) = problems_badge(v, e);
    if n > 0 {
        let chip = ui::chip(
            c,
            theme,
            row,
            if error { Icon::Error } else { Icon::Warning },
            &n.to_string(),
            if error {
                token::STATUS_ERROR
            } else {
                token::STATUS_WARNING
            },
        );
        c.entity(chip).insert(Name::new("studio.sound.badge"));
    }
    if e.kind == Kind::Bank {
        let used = v.library.used_by(&e.id).len();
        ui::label(
            c,
            theme,
            row,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            if used == 0 {
                "unused".to_string()
            } else {
                format!("used by {used}")
            },
        );
    }
}

fn voices(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &SoundView) {
    let voices = v.library.voices();
    if voices.is_empty() {
        ui::note(
            c,
            theme,
            parent,
            TextRole::Body,
            token::TEXT_TERTIARY,
            "No creature voices: a voice is a set of banks named `creature.<voice>.<call>`.",
        );
        return;
    }
    let grid = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(1.0),
                ..default()
            },
            ui::tid("studio.sound.voices"),
            Name::new("studio.sound.voices"),
            ChildOf(parent),
        ))
        .id();
    let head = ui::hbox(c, grid, 2.0);
    c.entity(head).insert(Node {
        align_items: AlignItems::Center,
        column_gap: Val::Px(2.0),
        ..default()
    });
    c.spawn((
        Node {
            width: Val::Px(110.0),
            flex_shrink: 0.0,
            ..default()
        },
        ChildOf(head),
    ));
    for call in CALLS {
        let cell = c
            .spawn((
                Node {
                    width: Val::Px(42.0),
                    flex_shrink: 0.0,
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                ChildOf(head),
            ))
            .id();
        ui::label(
            c,
            theme,
            cell,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            call.chars().take(5).collect::<String>(),
        );
    }
    ui::label(
        c,
        theme,
        head,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "marks",
    );
    for voice in voices {
        let row = ui::hbox(c, grid, 2.0);
        let name = c
            .spawn((
                Node {
                    width: Val::Px(110.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                ChildOf(row),
            ))
            .id();
        ui::label(
            c,
            theme,
            name,
            TextRole::BodyStrong,
            token::TEXT_PRIMARY,
            voice.name.clone(),
        );
        for (i, bank) in voice.calls.iter().enumerate() {
            let required = CALLS[i] == "hurt" || CALLS[i] == "die";
            let cell = match bank {
                Some(id) => {
                    let b = ui::clickable_row(
                        c,
                        theme,
                        row,
                        Node {
                            width: Val::Px(42.0),
                            height: Val::Px(20.0),
                            flex_shrink: 0.0,
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            border_radius: BorderRadius::all(Val::Px(4.0)),
                            ..default()
                        },
                        cmd(SoundCmd::Target(id.clone())),
                    );
                    c.entity(b).insert((
                        BackgroundColor(theme.color(token::SURFACE_RAISED)),
                        Name::new("studio.sound.voice_cell"),
                    ));
                    ui::icon(c, theme, b, Icon::Play, 10.0, token::TEXT_PRIMARY);
                    b
                }
                None => {
                    let b = c
                        .spawn((
                            Node {
                                width: Val::Px(42.0),
                                height: Val::Px(20.0),
                                flex_shrink: 0.0,
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            ChildOf(row),
                        ))
                        .id();
                    if required {
                        ui::icon(c, theme, b, Icon::Error, 11.0, token::STATUS_ERROR);
                    } else {
                        ui::label(c, theme, b, TextRole::Caption, token::TEXT_TERTIARY, "·");
                    }
                    b
                }
            };
            let _ = cell;
        }
        ui::label(
            c,
            theme,
            row,
            TextRole::Small,
            token::TEXT_SECONDARY,
            voice.marks.len().to_string(),
        );
    }
    ui::label(
        c,
        theme,
        grid,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "▶ = the voice has a bank for the call (click to audition it); the red mark is a call the game requires and the voice lacks.",
    );
}

fn selected(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &SoundView) {
    let Some(e) = v.selected_entry() else {
        ui::note(
            c,
            theme,
            parent,
            TextRole::Body,
            token::TEXT_TERTIARY,
            "Select a sound file to see its sounds, who uses it and what the check says.",
        );
        return;
    };
    let title = ui::hbox(c, parent, 8.0);
    ui::label(
        c,
        theme,
        title,
        TextRole::Title,
        token::TEXT_PRIMARY,
        e.id.clone(),
    );
    ui::label(
        c,
        theme,
        title,
        TextRole::Small,
        token::TEXT_TERTIARY,
        e.kind.type_name(),
    );
    let actions = ui::hbox(c, parent, 6.0);
    btn(
        c,
        theme,
        actions,
        "studio.sound.edit",
        "Edit",
        Some(Icon::Edit),
        None,
        ButtonKind::Secondary,
        cmd(SoundCmd::Edit(e.doc())),
        true,
    );
    if e.kind == Kind::Bank {
        btn(
            c,
            theme,
            actions,
            "studio.sound.to_audition",
            "Audition",
            Some(Icon::Play),
            None,
            ButtonKind::Secondary,
            cmd(SoundCmd::Target(e.id.clone())),
            true,
        );
    }
    ui::label(
        c,
        theme,
        parent,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        e.doc(),
    );
    if !e.readable {
        ui::note(
            c,
            theme,
            parent,
            TextRole::Small,
            token::STATUS_ERROR,
            "This file does not read as RON.",
        );
    }
    if !e.files.is_empty() {
        section_title(
            c,
            theme,
            parent,
            &format!("Sound files ({})", e.files.len()),
        );
        for f in e.files.iter().take(8) {
            file_card(c, theme, parent, v, f);
        }
        if e.files.len() > 8 {
            ui::label(
                c,
                theme,
                parent,
                TextRole::Small,
                token::TEXT_TERTIARY,
                format!("… {} more", e.files.len() - 8),
            );
        }
    }
    let problems = v.problems_of(&e.rel);
    if !problems.is_empty() {
        section_title(c, theme, parent, "prism check");
        for p in problems {
            let row = ui::hbox(c, parent, 6.0);
            c.entity(row).insert((
                Node {
                    align_items: AlignItems::FlexStart,
                    column_gap: Val::Px(6.0),
                    ..default()
                },
                Name::new("studio.sound.problem"),
            ));
            ui::icon(
                c,
                theme,
                row,
                if p.severity == Severity::Error {
                    Icon::Error
                } else {
                    Icon::Warning
                },
                12.0,
                if p.severity == Severity::Error {
                    token::STATUS_ERROR
                } else {
                    token::STATUS_WARNING
                },
            );
            let col = ui::vbox(c, row, 0.0);
            c.entity(col).insert(Node {
                flex_direction: FlexDirection::Column,
                flex_shrink: 1.0,
                min_width: Val::Px(0.0),
                ..default()
            });
            ui::note(
                c,
                theme,
                col,
                TextRole::Small,
                token::TEXT_PRIMARY,
                p.message.clone(),
            );
            ui::label(
                c,
                theme,
                col,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                p.code.clone(),
            );
        }
    }
    if e.kind == Kind::Bank {
        let used = v.library.used_by(&e.id);
        section_title(c, theme, parent, "Used by");
        if used.is_empty() {
            ui::label(
                c,
                theme,
                parent,
                TextRole::Small,
                token::TEXT_TERTIARY,
                "Nothing names this bank.",
            );
        }
        for u in used {
            let what = match u.kind {
                UsedKind::Data(k) => k.type_name().to_string(),
                UsedKind::Creature => "Creature".to_string(),
                UsedKind::Script => "Script".to_string(),
                UsedKind::Code => "Rust".to_string(),
            };
            let row = ui::hbox(c, parent, 6.0);
            c.entity(row).insert(Name::new("studio.sound.used_by"));
            ui::label(c, theme, row, TextRole::Small, token::TEXT_SECONDARY, what);
            ui::label(
                c,
                theme,
                row,
                TextRole::SmallStrong,
                token::TEXT_PRIMARY,
                u.who.clone(),
            );
        }
    } else if !e.banks.is_empty() {
        section_title(c, theme, parent, "Banks it names");
        let wrap = c
            .spawn((
                Node {
                    column_gap: Val::Px(4.0),
                    row_gap: Val::Px(4.0),
                    flex_wrap: FlexWrap::Wrap,
                    ..default()
                },
                ChildOf(parent),
            ))
            .id();
        for b in e.banks.iter().take(40) {
            btn(
                c,
                theme,
                wrap,
                format!("studio.sound.named.{b}"),
                b,
                Some(Icon::Play),
                None,
                ButtonKind::Ghost,
                cmd(SoundCmd::Target(b.clone())),
                true,
            );
        }
    }
}

/// A sound file: its picture (waveform over spectrogram), what it measures, and ▶.
fn file_card(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &SoundView, file: &str) {
    let card = ui::vbox(c, parent, 3.0);
    c.entity(card)
        .insert((Name::new("studio.sound.file"), ChildOf(parent)));
    let head = ui::hbox(c, card, 6.0);
    btn(
        c,
        theme,
        head,
        format!("studio.sound.play_file.{file}"),
        "",
        Some(Icon::Play),
        None,
        ButtonKind::Ghost,
        cmd(SoundCmd::File(file.to_string())),
        true,
    );
    ui::label(
        c,
        theme,
        head,
        TextRole::Small,
        token::TEXT_PRIMARY,
        file.to_string(),
    );
    match v.pictures.get(file) {
        Some(Slot::Ready(p)) => {
            c.spawn((
                ImageNode::new(p.image.clone()),
                Node {
                    width: Val::Px(super::PICTURE_W as f32),
                    height: Val::Px(super::PICTURE_H as f32),
                    ..default()
                },
                Name::new("studio.sound.picture"),
                ChildOf(card),
            ));
            let chans = if p.channels == 1 {
                "mono".to_string()
            } else {
                format!("{} ch", p.channels)
            };
            ui::label(
                c,
                theme,
                card,
                TextRole::Caption,
                token::TEXT_SECONDARY,
                format!(
                    "{:.2} s · {} Hz · {chans} · {:.1} LUFS · peak {:.1} dB",
                    p.seconds, p.rate, p.lufs, p.peak_db
                ),
            );
        }
        Some(Slot::Failed(why)) => {
            ui::label(
                c,
                theme,
                card,
                TextRole::Caption,
                token::STATUS_WARNING,
                why.clone(),
            );
        }
        _ => {
            ui::label(
                c,
                theme,
                card,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                "reading…",
            );
        }
    }
    let banks = v.library.banks_playing(file);
    if !banks.is_empty() {
        ui::label(
            c,
            theme,
            card,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!(
                "played by {}",
                banks
                    .iter()
                    .take(4)
                    .map(|b| b.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    }
}

// ---- audition --------------------------------------------------------------------------------------

fn slider(
    c: &mut Commands,
    parent: Entity,
    knob: Knob,
    from: f32,
    to: f32,
    value: f32,
    id: String,
) -> Entity {
    let s = bevy_prism::inspector::widgets::controls::slider(c, parent, from, to, value).id();
    c.entity(s).insert((
        SoundSlider(knob),
        crate::fields::StudioSlider,
        ui::tid(id.clone()),
        Name::new(id),
        Node {
            width: Val::Px(200.0),
            height: Val::Px(18.0),
            flex_grow: 0.0,
            flex_shrink: 0.0,
            ..default()
        },
    ));
    s
}

fn audition(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &SoundView) {
    let Some(target) = v.target.clone() else {
        ui::note(
            c,
            theme,
            parent,
            TextRole::Body,
            token::TEXT_SECONDARY,
            "Pick a bank in the Library (Audition, or a cell of the voices matrix) to play it here, through the game's own engine.",
        );
        return;
    };
    let bank = v.library.bank(&target);
    let cols = c
        .spawn((
            Node {
                column_gap: Val::Px(18.0),
                align_items: AlignItems::FlexStart,
                flex_wrap: FlexWrap::Wrap,
                row_gap: Val::Px(10.0),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let left = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                width: Val::Px(460.0),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(cols),
        ))
        .id();
    let title = ui::hbox(c, left, 8.0);
    ui::label(
        c,
        theme,
        title,
        TextRole::Title,
        token::TEXT_PRIMARY,
        target.clone(),
    );
    if let Some(b) = bank {
        ui::label(
            c,
            theme,
            title,
            TextRole::Small,
            token::TEXT_TERTIARY,
            b.summary.clone(),
        );
    }
    let play = ui::hbox(c, left, 6.0);
    btn(
        c,
        theme,
        play,
        "studio.sound.play",
        if bank.is_some_and(|b| b.looping) {
            "Play loop"
        } else {
            "Play"
        },
        Some(Icon::Play),
        None,
        ButtonKind::Primary,
        cmd(SoundCmd::Play),
        true,
    );
    btn(
        c,
        theme,
        play,
        "studio.sound.stop",
        "Stop",
        Some(Icon::Close),
        None,
        ButtonKind::Secondary,
        cmd(SoundCmd::Stop),
        true,
    );
    btn(
        c,
        theme,
        play,
        "studio.sound.edit_bank",
        "Edit",
        Some(Icon::Edit),
        None,
        ButtonKind::Ghost,
        bank.map_or(cmd(SoundCmd::Refresh), |b| cmd(SoundCmd::Edit(b.doc()))),
        bank.is_some(),
    );
    if v.engine_banks == 0 {
        ui::note(
            c,
            theme,
            left,
            TextRole::Small,
            token::STATUS_WARNING,
            "The engine has no banks loaded (does the project have sound data?).",
        );
    }
    if v.params.is_empty() {
        ui::label(
            c,
            theme,
            left,
            TextRole::Small,
            token::TEXT_TERTIARY,
            "This bank reads no numbers.",
        );
    } else {
        section_title(c, theme, left, "Numbers the bank reads");
    }
    for (i, (p, value)) in v.params.iter().enumerate() {
        let row = ui::hbox(c, left, 8.0);
        let name = c
            .spawn((
                Node {
                    width: Val::Px(84.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                ChildOf(row),
            ))
            .id();
        ui::label(
            c,
            theme,
            name,
            TextRole::Small,
            token::TEXT_SECONDARY,
            p.name.clone(),
        );
        slider(
            c,
            row,
            Knob::Param(i),
            p.from,
            p.to,
            *value,
            format!("studio.sound.param.{}", p.name),
        );
        let t = ui::label(
            c,
            theme,
            row,
            TextRole::MonoSmall,
            token::TEXT_PRIMARY,
            format!("{value:.2}"),
        );
        c.entity(t).insert(Live::Param(i));
    }
    section_title(c, theme, left, "Listener");
    let toggles = ui::hbox(c, left, 6.0);
    btn(
        c,
        theme,
        toggles,
        "studio.sound.walls",
        if v.walls { "Walls on" } else { "Walls off" },
        None,
        None,
        if v.walls {
            ButtonKind::Secondary
        } else {
            ButtonKind::Ghost
        },
        cmd(SoundCmd::Walls(!v.walls)),
        true,
    );
    btn(
        c,
        theme,
        toggles,
        "studio.sound.hrtf",
        if v.hrtf { "HRTF on" } else { "HRTF off" },
        None,
        None,
        if v.hrtf {
            ButtonKind::Secondary
        } else {
            ButtonKind::Ghost
        },
        cmd(SoundCmd::Hrtf(!v.hrtf)),
        true,
    );
    let spaces = c
        .spawn((
            Node {
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(4.0),
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(left),
        ))
        .id();
    ui::label(
        c,
        theme,
        spaces,
        TextRole::Small,
        token::TEXT_TERTIARY,
        "Space",
    );
    btn(
        c,
        theme,
        spaces,
        "studio.sound.space.open",
        "open air",
        None,
        None,
        if v.space.is_empty() {
            ButtonKind::Secondary
        } else {
            ButtonKind::Ghost
        },
        cmd(SoundCmd::Space(String::new())),
        true,
    );
    for s in v.spaces.iter().take(24) {
        btn(
            c,
            theme,
            spaces,
            format!("studio.sound.space.{s}"),
            s,
            None,
            None,
            if &v.space == s {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            },
            cmd(SoundCmd::Space(s.clone())),
            true,
        );
    }
    if !v.states.is_empty() {
        let states = c
            .spawn((
                Node {
                    column_gap: Val::Px(4.0),
                    row_gap: Val::Px(4.0),
                    flex_wrap: FlexWrap::Wrap,
                    align_items: AlignItems::Center,
                    ..default()
                },
                ChildOf(left),
            ))
            .id();
        ui::label(
            c,
            theme,
            states,
            TextRole::Small,
            token::TEXT_TERTIARY,
            "Mix state",
        );
        for s in v.states.iter().take(24) {
            btn(
                c,
                theme,
                states,
                format!("studio.sound.state.{s}"),
                s,
                None,
                None,
                if &v.state == s {
                    ButtonKind::Secondary
                } else {
                    ButtonKind::Ghost
                },
                cmd(SoundCmd::State(s.clone())),
                true,
            );
        }
    }
    section_title(c, theme, left, "What the draw made");
    let says = ui::vbox(c, left, 1.0);
    c.entity(says).insert(ui::tid("studio.sound.says"));
    if v.says.is_empty() {
        ui::label(
            c,
            theme,
            says,
            TextRole::Small,
            token::TEXT_TERTIARY,
            "Nothing played yet.",
        );
    }
    for line in &v.says {
        ui::label(
            c,
            theme,
            says,
            TextRole::MonoSmall,
            token::TEXT_PRIMARY,
            line.clone(),
        );
    }
    // the pad
    let right = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(cols),
        ))
        .id();
    section_title(c, theme, right, "Where it sounds from (drag the dot)");
    let pad = c
        .spawn((
            Node {
                width: Val::Px(PAD_PX),
                height: Val::Px(PAD_PX),
                flex_shrink: 0.0,
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED)),
            BorderColor::all(theme.color(token::BORDER_STRONG)),
            Pad,
            ui::tid("studio.sound.pad"),
            Name::new("studio.sound.pad"),
            ChildOf(right),
        ))
        .id();
    // rings at 5, 10 and 20 m, and the axes
    for m in [5.0f32, 10.0, 20.0] {
        let d = m / PAD_REACH * PAD_PX;
        c.spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(d),
                height: Val::Px(d),
                left: Val::Px((PAD_PX - d) / 2.0 - 1.0),
                top: Val::Px((PAD_PX - d) / 2.0 - 1.0),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BorderColor::all(theme.color(token::SURFACE_HIGH)),
            bevy_prism::inspector::widgets::kit::common::inert(),
            ChildOf(pad),
        ));
    }
    let ear = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(PAD_PX / 2.0 - 6.0),
                top: Val::Px(PAD_PX / 2.0 - 6.0),
                width: Val::Px(12.0),
                height: Val::Px(12.0),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(theme.color(token::TEXT_SECONDARY)),
            bevy_prism::inspector::widgets::kit::common::inert(),
            ChildOf(pad),
        ))
        .id();
    let _ = ear;
    c.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(PAD_PX / 2.0 - 5.0),
            top: Val::Px(PAD_PX / 2.0 - 5.0),
            width: Val::Px(10.0),
            height: Val::Px(10.0),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(theme.color(token::ACCENT_TOOLS)),
        PadDot,
        Name::new("studio.sound.pad_dot"),
        bevy_prism::inspector::widgets::kit::common::inert(),
        ChildOf(pad),
    ));
    let t = ui::label(
        c,
        theme,
        right,
        TextRole::MonoSmall,
        token::TEXT_SECONDARY,
        pad_text(v),
    );
    c.entity(t).insert(PadText);
    ui::label(
        c,
        theme,
        right,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "The listener is the grey dot, looking up. Rings: 5, 10, 20 m.",
    );
    // the pictures of the bank's own sounds
    if let Some(b) = bank {
        let pics = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    ..default()
                },
                ChildOf(parent),
            ))
            .id();
        section_title(c, theme, pics, "Its sounds");
        for f in b.files.iter().take(4) {
            file_card(c, theme, pics, v, f);
        }
    }
}

fn pad_text(v: &SoundView) -> String {
    let (x, z) = (v.pad.x, v.pad.y);
    let d = (x * x + z * z).sqrt();
    // 0° straight ahead, positive to the right
    let angle = x.atan2(-z).to_degrees();
    format!(
        "{d:.1} m · {:+.0}° ({})",
        angle,
        if x >= 0.0 { "right" } else { "left" }
    )
}

// ---- mixer -----------------------------------------------------------------------------------------

fn db_to_fraction(db: f32) -> f32 {
    ((db + 60.0) / 60.0).clamp(0.0, 1.0)
}

fn mixer(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &SoundView) {
    let top = ui::hbox(c, parent, 6.0);
    ui::label(
        c,
        theme,
        top,
        TextRole::Small,
        token::TEXT_TERTIARY,
        "Reads",
    );
    btn(
        c,
        theme,
        top,
        "studio.sound.source.studio",
        "This engine",
        None,
        None,
        if v.source == Source::Studio {
            ButtonKind::Secondary
        } else {
            ButtonKind::Ghost
        },
        cmd(SoundCmd::Source(Source::Studio)),
        true,
    );
    btn(
        c,
        theme,
        top,
        "studio.sound.source.game",
        "The running game",
        None,
        None,
        if v.source == Source::Game {
            ButtonKind::Secondary
        } else {
            ButtonKind::Ghost
        },
        cmd(SoundCmd::Source(Source::Game)),
        v.game_ready,
    );
    if v.source == Source::Game && !v.game_ready {
        ui::label(
            c,
            theme,
            top,
            TextRole::Small,
            token::STATUS_WARNING,
            "The game is not running with the Studio link.",
        );
    }
    let b = &v.board;
    let meters = ui::hbox(c, parent, 18.0);
    for (label, kind, text) in [
        (
            "Momentary",
            Live::Momentary,
            format!("{:.1}", b.momentary_lufs),
        ),
        (
            "Short-term",
            Live::ShortTerm,
            format!("{:.1}", b.short_term_lufs),
        ),
        (
            "True peak",
            Live::TruePeak,
            format!("{:.1} dB", b.true_peak_db),
        ),
        (
            "Voices",
            Live::Voices,
            format!("{} / {}", b.voices_now, b.voices_most),
        ),
    ] {
        let col = ui::vbox(c, meters, 0.0);
        ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            label,
        );
        let l = ui::label(c, theme, col, TextRole::Heading, token::TEXT_PRIMARY, text);
        c.entity(l).insert((
            kind,
            Name::new(format!("studio.sound.live.{}", label.to_lowercase())),
        ));
    }
    ui::label(
        c,
        theme,
        parent,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "LUFS are measured by the engine's loudness analyser, on only while this tab is open (it costs more than forty voices).",
    );
    if !b.state.is_empty() || !v.states.is_empty() {
        let states = c
            .spawn((
                Node {
                    column_gap: Val::Px(4.0),
                    row_gap: Val::Px(4.0),
                    flex_wrap: FlexWrap::Wrap,
                    align_items: AlignItems::Center,
                    ..default()
                },
                ChildOf(parent),
            ))
            .id();
        ui::label(
            c,
            theme,
            states,
            TextRole::Small,
            token::TEXT_TERTIARY,
            format!("Mix state: {}", b.state),
        );
        for s in v.states.iter().take(24) {
            btn(
                c,
                theme,
                states,
                format!("studio.sound.mixstate.{s}"),
                s,
                None,
                None,
                if &b.state == s {
                    ButtonKind::Secondary
                } else {
                    ButtonKind::Ghost
                },
                cmd(SoundCmd::Verb(format!("snapshot {s}"))),
                true,
            );
        }
    }
    if b.buses.is_empty() {
        ui::note(
            c,
            theme,
            parent,
            TextRole::Body,
            token::TEXT_TERTIARY,
            if v.source == Source::Game {
                "Waiting for the game's board…"
            } else {
                "Waiting for the engine's board…"
            },
        );
        return;
    }
    let cols = c
        .spawn((
            Node {
                column_gap: Val::Px(18.0),
                align_items: AlignItems::FlexStart,
                flex_wrap: FlexWrap::Wrap,
                row_gap: Val::Px(10.0),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let left = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(cols),
        ))
        .id();
    section_title(c, theme, left, "Buses");
    for (i, bus) in b.buses.iter().enumerate() {
        let row = ui::hbox(c, left, 8.0);
        let name = c
            .spawn((
                Node {
                    width: Val::Px(84.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                ChildOf(row),
            ))
            .id();
        ui::label(
            c,
            theme,
            name,
            TextRole::Small,
            token::TEXT_SECONDARY,
            bus.name.clone(),
        );
        slider(
            c,
            row,
            Knob::Bus(i),
            0.0,
            1.0,
            bus.volume,
            format!("studio.sound.bus.{}", bus.name.to_lowercase()),
        );
        let t = ui::label(
            c,
            theme,
            row,
            TextRole::MonoSmall,
            token::TEXT_PRIMARY,
            format!("{:.2}", bus.volume),
        );
        c.entity(t).insert(Live::Bus(i));
    }
    section_title(c, theme, left, "Groups");
    for (i, g) in b.groups.iter().enumerate() {
        meter_row(c, theme, left, true, i, &g.name, None);
    }
    let mid = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(3.0),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(cols),
        ))
        .id();
    section_title(c, theme, mid, "Channels");
    for (i, ch) in b.channels.iter().enumerate() {
        meter_row(
            c,
            theme,
            mid,
            false,
            i,
            &ch.name,
            Some((ch.muted, ch.solo, ch.voices)),
        );
    }
    let right = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(3.0),
                min_width: Val::Px(260.0),
                ..default()
            },
            ChildOf(cols),
        ))
        .id();
    if !b.ducks.is_empty() {
        section_title(c, theme, right, "Ducks");
        let wrap = c
            .spawn((
                Node {
                    column_gap: Val::Px(4.0),
                    row_gap: Val::Px(4.0),
                    flex_wrap: FlexWrap::Wrap,
                    ..default()
                },
                ChildOf(right),
            ))
            .id();
        for d in &b.ducks {
            btn(
                c,
                theme,
                wrap,
                format!("studio.sound.duck.{}", d.key),
                &d.key,
                Some(Icon::Bolt),
                None,
                ButtonKind::Ghost,
                cmd(SoundCmd::Verb(format!("duck {}", d.key))),
                true,
            );
        }
    }
    if !b.context.is_empty() {
        section_title(c, theme, right, "Context the sound reads");
        for p in &b.context {
            let row = ui::hbox(c, right, 8.0);
            ui::label(
                c,
                theme,
                row,
                TextRole::Small,
                token::TEXT_TERTIARY,
                p.key.clone(),
            );
            ui::label(
                c,
                theme,
                row,
                TextRole::SmallStrong,
                token::TEXT_PRIMARY,
                p.value.clone(),
            );
        }
    }
    if !b.music.is_empty() {
        section_title(c, theme, right, "Music");
        ui::note(
            c,
            theme,
            right,
            TextRole::Small,
            token::TEXT_PRIMARY,
            b.music.clone(),
        );
    }
    if !b.voices.is_empty() {
        section_title(c, theme, right, &format!("Voices ({})", b.voices.len()));
        for vo in b.voices.iter().take(12) {
            let row = ui::hbox(c, right, 8.0);
            ui::label(
                c,
                theme,
                row,
                TextRole::Small,
                token::TEXT_PRIMARY,
                vo.bank.clone(),
            );
            ui::label(
                c,
                theme,
                row,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                format!(
                    "{} · {}",
                    vo.channel,
                    if vo.distance < 0.0 {
                        "no place".to_string()
                    } else {
                        format!("{:.0} m", vo.distance)
                    }
                ),
            );
        }
    }
    if !b.reply.is_empty() {
        section_title(c, theme, right, "The engine said");
        ui::note(
            c,
            theme,
            right,
            TextRole::MonoSmall,
            token::TEXT_SECONDARY,
            b.reply.clone(),
        );
    }
    if !v.says.is_empty() && v.source == Source::Studio {
        ui::note(
            c,
            theme,
            right,
            TextRole::MonoSmall,
            token::TEXT_SECONDARY,
            v.says.join("\n"),
        );
    }
}

fn meter_row(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    group: bool,
    index: usize,
    name: &str,
    state: Option<(bool, bool, u32)>,
) {
    let row = ui::hbox(c, parent, 6.0);
    c.entity(row).insert(Name::new("studio.sound.meter"));
    let n = c
        .spawn((
            Node {
                width: Val::Px(84.0),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    ui::label(
        c,
        theme,
        n,
        TextRole::Small,
        token::TEXT_SECONDARY,
        name.to_string(),
    );
    let bars = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(1.0),
                width: Val::Px(180.0),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    for side in 0..2 {
        let track = c
            .spawn((
                Node {
                    width: Val::Px(180.0),
                    height: Val::Px(4.0),
                    ..default()
                },
                BackgroundColor(theme.color(token::SURFACE_HIGH)),
                ChildOf(bars),
            ))
            .id();
        c.spawn((
            Node {
                width: Val::Percent(0.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(theme.color(token::ACCENT_TOOLS)),
            Bar { group, index, side },
            ChildOf(track),
        ));
    }
    if let Some((muted, solo, voices)) = state {
        ui::label(
            c,
            theme,
            row,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("{voices}"),
        );
        btn(
            c,
            theme,
            row,
            format!("studio.sound.mute.{name}"),
            "M",
            None,
            None,
            if muted {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            },
            cmd(SoundCmd::Verb(format!(
                "{} {name}",
                if muted { "unmute" } else { "mute" }
            ))),
            true,
        );
        btn(
            c,
            theme,
            row,
            format!("studio.sound.solo.{name}"),
            "S",
            None,
            None,
            if solo {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            },
            cmd(SoundCmd::Verb(if solo {
                "solo".to_string()
            } else {
                format!("solo {name}")
            })),
            true,
        );
    }
}

// ---- record ----------------------------------------------------------------------------------------

fn record(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &SoundView) {
    ui::note(
        c,
        theme,
        parent,
        TextRole::Body,
        token::TEXT_SECONDARY,
        "Record what you play in the Audition tab: the sounds are kept as the draw made them and rendered offline, through the same engine, to a WAV under .prism/recordings/.",
    );
    let row = ui::hbox(c, parent, 8.0);
    if v.rec.on {
        btn(
            c,
            theme,
            row,
            "studio.sound.stop_record",
            "Stop and render",
            Some(Icon::Close),
            None,
            ButtonKind::Primary,
            cmd(SoundCmd::StopRecord),
            true,
        );
        let t = ui::label(
            c,
            theme,
            row,
            TextRole::MonoBody,
            token::STATUS_ERROR,
            "● 0.0 s",
        );
        c.entity(t)
            .insert((Live::Clock, Name::new("studio.sound.clock")));
    } else {
        btn(
            c,
            theme,
            row,
            "studio.sound.record",
            "Record",
            Some(Icon::Activity),
            None,
            ButtonKind::Primary,
            cmd(SoundCmd::Record),
            !v.rec.rendering,
        );
    }
    if !v.rec.note.is_empty() {
        let l = ui::label(
            c,
            theme,
            row,
            TextRole::Small,
            token::TEXT_SECONDARY,
            v.rec.note.clone(),
        );
        c.entity(l).insert(Name::new("studio.sound.rec_note"));
    }
    if let Some(r) = &v.rec.last {
        section_title(c, theme, parent, "Last take");
        let head = ui::hbox(c, parent, 8.0);
        btn(
            c,
            theme,
            head,
            "studio.sound.play_recording",
            "Play",
            Some(Icon::Play),
            None,
            ButtonKind::Secondary,
            cmd(SoundCmd::PlayRecording),
            true,
        );
        ui::label(
            c,
            theme,
            head,
            TextRole::Small,
            token::TEXT_PRIMARY,
            format!("{} · {:.1} s", r.file, r.seconds),
        );
        let card = ui::vbox(c, parent, 3.0);
        match v.pictures.get(&r.file) {
            Some(Slot::Ready(p)) => {
                c.spawn((
                    ImageNode::new(p.image.clone()),
                    Node {
                        width: Val::Px(super::PICTURE_W as f32),
                        height: Val::Px(super::PICTURE_H as f32),
                        ..default()
                    },
                    Name::new("studio.sound.take_picture"),
                    ChildOf(card),
                ));
                ui::label(
                    c,
                    theme,
                    card,
                    TextRole::Caption,
                    token::TEXT_SECONDARY,
                    format!(
                        "{:.2} s · {} Hz · {:.1} LUFS · peak {:.1} dB",
                        p.seconds, p.rate, p.lufs, p.peak_db
                    ),
                );
            }
            Some(Slot::Failed(why)) => {
                ui::label(
                    c,
                    theme,
                    card,
                    TextRole::Caption,
                    token::STATUS_WARNING,
                    why.clone(),
                );
            }
            _ => {
                ui::label(
                    c,
                    theme,
                    card,
                    TextRole::Caption,
                    token::TEXT_TERTIARY,
                    "reading…",
                );
            }
        }
    }
    if v.source == Source::Game || v.game_ready {
        section_title(c, theme, parent, "The running game");
        ui::note(
            c,
            theme,
            parent,
            TextRole::Small,
            token::TEXT_TERTIARY,
            "A game started with GOBO_AUDIO=offline can write what it plays: use the capture verb (`capture <seconds>:<file>`) from the Mixer's console.",
        );
    }
}

// ---- what moves without a rebuild -------------------------------------------------------------------

fn on_slider(
    ev: On<ValueChange<f32>>,
    sliders: Query<&SoundSlider>,
    mut out: MessageWriter<StudioCommand>,
    mut commands: Commands,
) {
    let Ok(s) = sliders.get(ev.source) else {
        return;
    };
    // the slider is controlled: it shows what it is given
    commands.entity(ev.source).insert(SliderValue(ev.value));
    out.write(StudioCommand::Sound(SoundCmd::Knob(s.0, ev.value)));
}

fn pad_point(window: Vec2, node: &ComputedNode, gt: &UiGlobalTransform) -> Vec2 {
    let local = crate::viewport::to_image_px(
        window,
        gt.translation,
        node.size(),
        node.inverse_scale_factor(),
    ) * node.inverse_scale_factor();
    let half = PAD_PX / 2.0;
    // x to the right, z forward: up the pad is in front of the listener (negative z)
    Vec2::new(
        ((local.x - half) / half * PAD_REACH).clamp(-PAD_REACH, PAD_REACH),
        ((local.y - half) / half * PAD_REACH).clamp(-PAD_REACH, PAD_REACH),
    )
}

/// The pad a pointer event is over: the event may come from a ring or the dot inside it.
fn pad_of(
    mut e: Entity,
    pads: &Query<(&ComputedNode, &UiGlobalTransform), With<Pad>>,
    parents: &Query<&ChildOf>,
) -> Option<Entity> {
    loop {
        if pads.contains(e) {
            return Some(e);
        }
        e = parents.get(e).ok()?.parent();
    }
}

fn on_pad_press(
    ev: On<PointerPress>,
    pads: Query<(&ComputedNode, &UiGlobalTransform), With<Pad>>,
    parents: Query<&ChildOf>,
    mut out: MessageWriter<StudioCommand>,
) {
    if let Some((n, gt)) = pad_of(ev.entity, &pads, &parents).and_then(|e| pads.get(e).ok()) {
        let p = pad_point(ev.pointer.position, n, gt);
        out.write(StudioCommand::Sound(SoundCmd::Pad(p.x, p.y)));
    }
}

fn on_pad_drag(
    ev: On<PointerDrag>,
    pads: Query<(&ComputedNode, &UiGlobalTransform), With<Pad>>,
    parents: Query<&ChildOf>,
    mut out: MessageWriter<StudioCommand>,
) {
    if let Some((n, gt)) = pad_of(ev.entity, &pads, &parents).and_then(|e| pads.get(e).ok()) {
        let p = pad_point(ev.pointer.position, n, gt);
        out.write(StudioCommand::Sound(SoundCmd::Pad(p.x, p.y)));
    }
}

/// Writes the live things from the view: meters, the numbers, the pad.
#[allow(clippy::type_complexity)]
fn paint(
    studio: Res<Studio>,
    mut bars: Query<(&Bar, &mut Node), Without<PadDot>>,
    mut texts: Query<(&Live, &mut Text), (Without<PadText>, Without<PadDot>)>,
    mut dots: Query<&mut Node, (With<PadDot>, Without<Bar>)>,
    mut pad_text: Query<&mut Text, (With<PadText>, Without<Live>)>,
) {
    let v = &studio.sound;
    for (bar, mut node) in &mut bars {
        let list = if bar.group {
            &v.board.groups
        } else {
            &v.board.channels
        };
        let Some(m) = list.get(bar.index) else {
            continue;
        };
        let want =
            Val::Percent(db_to_fraction(if bar.side == 0 { m.left } else { m.right }) * 100.0);
        if node.width != want {
            node.width = want;
        }
    }
    for (live, mut text) in &mut texts {
        let s = match live {
            Live::Momentary => format!("{:.1}", v.board.momentary_lufs),
            Live::ShortTerm => format!("{:.1}", v.board.short_term_lufs),
            Live::TruePeak => format!("{:.1} dB", v.board.true_peak_db),
            Live::Voices => format!("{} / {}", v.board.voices_now, v.board.voices_most),
            Live::Param(i) => v
                .params
                .get(*i)
                .map_or(String::new(), |(_, x)| format!("{x:.2}")),
            Live::Bus(i) => v
                .board
                .buses
                .get(*i)
                .map_or(String::new(), |b| format!("{:.2}", b.volume)),
            Live::Clock => format!(
                "● {:.1} s",
                v.rec.since.map_or(0.0, |t| t.elapsed().as_secs_f32())
            ),
        };
        if text.0 != s {
            text.0 = s;
        }
    }
    for mut node in &mut dots {
        let (x, y) = (
            PAD_PX / 2.0 - 5.0 + v.pad.x / PAD_REACH * PAD_PX / 2.0,
            PAD_PX / 2.0 - 5.0 + v.pad.y / PAD_REACH * PAD_PX / 2.0,
        );
        let (l, t) = (Val::Px(x), Val::Px(y));
        if node.left != l || node.top != t {
            node.left = l;
            node.top = t;
        }
    }
    for mut text in &mut pad_text {
        let s = pad_text_of(v);
        if text.0 != s {
            text.0 = s;
        }
    }
}

fn pad_text_of(v: &SoundView) -> String {
    pad_text(v)
}
