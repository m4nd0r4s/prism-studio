//! The script editor (S11): a `.gobo` document in the stage's place (a Docs group tab), with
//! highlighting, diagnostics and go to.
//!
//! The text is edited by the shell's multi-line text field (the same field every plain-text
//! document gets, so typing, selection, undo and save are the document manager's, unchanged).
//! Highlighting is a **layer over it**: the field's own glyphs are transparent and a read-only
//! `Text` with one coloured span per token sits exactly on top (same font, same line height, no
//! wrapping, pointer-transparent), so the caret, the selection and the clicks are the field's.
//! Diagnostics are a mark in the gutter and an underline under the range in the same layer, and a
//! list under the editor whose rows go to the place.
//!
//! The layer and the lists are built again in place when the analysis of the text arrives
//! ([`crate::scripts::sync`]), never the field: rebuilding it would drop the focus and the caret.

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::{ButtonInput, ButtonState};
use bevy::input_focus::{FocusedInput, InputFocus};
use bevy::prelude::*;
use bevy::text::{EditableText, LineHeight, TextEdit};
use bevy_prism::inspector::widgets::kit::{NotesChanged, NotesField};
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::common::inert;
use bevy_prism::inspector::widgets::kit::notes::spawn_notes_field;
use prism_studio_core::script::{ScriptDiag, ScriptToken, Sev, TokenClass};

use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::ui;
use crate::workspace::{DocField, FieldKind};

/// The editor's line height, px.
pub const LINE_PX: f32 = 17.0;
/// The editor's font size, px.
const FONT_PX: f32 = 12.0;
/// The advance of a character of the monospace font, as a fraction of the font size.
const ADVANCE: f32 = 0.6;
/// The field's padding, px (where the text starts inside it).
const PAD_X: f32 = 8.0;
const PAD_Y: f32 = 4.0;
/// A text longer than this is not highlighted (a span per token: the layer would cost too much).
const HIGHLIGHT_LIMIT: usize = 64 * 1024;

/// The text field of a script.
#[derive(Component, Clone, Debug)]
pub struct ScriptEditor {
    /// The document.
    pub rel: String,
}

/// The highlight layer, and what it was built from.
#[derive(Component, Clone, Debug)]
pub struct Overlay {
    /// The document.
    pub rel: String,
    /// `(analysis, document revision)` it shows. The analysis is [`SHIFTED`] while the colours are
    /// the last analysis's moved to follow the typing (the next analysis replaces them).
    pub built: (u64, u64),
    /// The text it shows.
    pub shown: String,
    /// The colours it shows, for that text.
    pub tokens: Vec<ScriptToken>,
}

/// The analysis number of a highlight layer whose colours are an older analysis's, shifted.
const SHIFTED: u64 = u64::MAX - 1;

/// The gutter (line numbers and diagnostic marks).
#[derive(Component, Clone, Debug)]
pub struct Gutter {
    /// The document.
    pub rel: String,
    /// `(analysis, document revision)` it shows.
    pub built: (u64, u64),
    /// The breakpoints and the stopped line it shows (`DebugUi::marks`, S12).
    pub marks: u64,
    /// The number of lines it numbers (the line numbers do not wait for the analysis).
    pub lines: usize,
}

/// The underlines of the diagnostics, over the editor.
#[derive(Component, Clone, Debug)]
pub struct Squiggles {
    /// The document.
    pub rel: String,
    /// `(analysis, document revision)` it shows.
    pub built: (u64, u64),
}

/// The status line and the list of diagnostics under the editor.
#[derive(Component, Clone, Debug)]
pub struct Diagnostics {
    /// The document.
    pub rel: String,
    /// `(analysis, document revision)` it shows.
    pub built: (u64, u64),
}

fn mono(theme: &PrismTheme) -> TextFont {
    let mut f = theme.text(TextRole::MonoSmall);
    f.font_size = bevy::text::FontSize::Px(FONT_PX);
    f
}

fn class_color(theme: &PrismTheme, c: TokenClass) -> Color {
    theme.color(match c {
        TokenClass::Keyword => token::ACCENT_GRAPH,
        TokenClass::Type => token::ACCENT_MATERIALS,
        TokenClass::Function => token::ACCENT_TOOLS,
        TokenClass::Number => token::STATUS_WARNING,
        TokenClass::String => token::STATUS_SUCCESS,
        TokenClass::Comment => token::TEXT_TERTIARY,
        TokenClass::Operator => token::TEXT_SECONDARY,
        TokenClass::Decorator => token::ACCENT_VFX,
        TokenClass::EnumMember => token::ACCENT_COMPUTE,
        TokenClass::Variable | TokenClass::Property | TokenClass::Other => token::TEXT_PRIMARY,
    })
}

fn is_plain(c: TokenClass) -> bool {
    matches!(
        c,
        TokenClass::Variable | TokenClass::Property | TokenClass::Other
    )
}

/// What the analysis of `rel` is for the text now: `(analysis, document revision)`.
fn key_of(studio: &Studio, rel: &str) -> (u64, u64) {
    let rev = studio
        .session()
        .and_then(|s| s.docs().get(rel))
        .map_or(0, |d| d.revision());
    (studio.scripts.rev, rev)
}

/// Whether the analysis the UI has is of the text the document has.
fn current(studio: &Studio, rel: &str) -> bool {
    studio
        .session()
        .and_then(|s| s.docs().get(rel))
        .is_some_and(|d| {
            studio
                .scripts
                .revs
                .get(rel)
                .is_some_and(|r| *r == d.revision())
        })
}

fn field_height(lines: usize) -> f32 {
    lines as f32 * LINE_PX + 2.0 * PAD_Y + 2.0
}

// ---- building ---------------------------------------------------------------------------------

/// The editor of the active script document, into `parent`.
pub fn build(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio, rel: &str) {
    let Some(doc) = studio.session().and_then(|s| s.docs().get(rel)) else {
        return;
    };
    let text = doc.text().to_string();
    let lines = text.lines().count().max(1) + 1;
    let col = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                min_width: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ui::tid("studio.script"),
            ChildOf(parent),
        ))
        .id();
    let scroll = ui::scroll_area(c, col);
    c.entity(scroll).insert((
        Node {
            flex_grow: 1.0,
            min_width: Val::Px(0.0),
            min_height: Val::Px(0.0),
            padding: UiRect::axes(Val::Px(0.0), Val::Px(8.0)),
            overflow: Overflow::scroll_y(),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::FlexStart,
            ..default()
        },
        ui::tid("studio.script.scroll"),
    ));
    // the gutter
    c.spawn((
        Node {
            min_width: Val::Px(48.0),
            height: Val::Px(field_height(lines)),
            flex_shrink: 0.0,
            ..default()
        },
        Gutter {
            rel: rel.to_string(),
            built: (u64::MAX, 0),
            marks: u64::MAX,
            lines: 0,
        },
        ui::tid("studio.script.gutter"),
        ChildOf(scroll),
    ));
    // the field, with the highlight layer and the underlines over it
    let field = spawn_notes_field(
        c,
        theme,
        scroll,
        format!("studio.script.editor.{rel}"),
        &text,
        lines as f32,
    );
    c.entity(field).insert((
        ScriptEditor {
            rel: rel.to_string(),
        },
        DocField {
            rel: rel.to_string(),
            path: prism_doc::Path::root(),
            kind: FieldKind::Whole,
        },
        mono(theme),
        LineHeight::Px(LINE_PX),
        // the layer draws the glyphs; the field keeps the caret, the selection and the input
        TextColor(Color::NONE),
        TextLayout {
            linebreak: LineBreak::NoWrap,
            ..default()
        },
        Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            min_width: Val::Px(0.0),
            // as tall as the text, like the gutter: without it the field's own box collapses to its
            // padding and there is nothing under the pointer to click, select or type in
            height: Val::Px(field_height(lines)),
            padding: UiRect::axes(Val::Px(PAD_X), Val::Px(PAD_Y)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(4.0)),
            ..default()
        },
    ));
    c.spawn((
        Text::new(""),
        mono(theme),
        LineHeight::Px(LINE_PX),
        TextColor(theme.color(token::TEXT_PRIMARY)),
        TextLayout {
            linebreak: LineBreak::NoWrap,
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(PAD_X),
            top: Val::Px(PAD_Y),
            ..default()
        },
        inert(),
        Overlay {
            rel: rel.to_string(),
            built: (u64::MAX, 0),
            shown: String::new(),
            tokens: Vec::new(),
        },
        ui::tid("studio.script.highlight"),
        ChildOf(field),
    ));
    c.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            right: Val::Px(0.0),
            bottom: Val::Px(0.0),
            ..default()
        },
        inert(),
        Squiggles {
            rel: rel.to_string(),
            built: (u64::MAX, 0),
        },
        ui::tid("studio.script.squiggles"),
        ChildOf(field),
    ));
    // the status and the diagnostics
    c.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.0,
            max_height: Val::Px(170.0),
            overflow: Overflow::scroll_y(),
            border: UiRect::top(Val::Px(1.0)),
            ..default()
        },
        BorderColor::all(theme.color(token::BORDER_SUBTLE)),
        Diagnostics {
            rel: rel.to_string(),
            built: (u64::MAX, 0),
        },
        ui::tid("studio.script.diagnostics"),
        ChildOf(col),
    ));
}

// ---- keeping the layers current ----------------------------------------------------------------

fn spans(
    c: &mut Commands,
    theme: &PrismTheme,
    overlay: Entity,
    text: &str,
    tokens: &[ScriptToken],
) {
    let plain = theme.color(token::TEXT_PRIMARY);
    let mut span = |s: &str, color: Color| {
        if !s.is_empty() {
            c.spawn((
                TextSpan::new(s),
                mono(theme),
                LineHeight::Px(LINE_PX),
                TextColor(color),
                ChildOf(overlay),
            ));
        }
    };
    let mut at = 0;
    for t in tokens.iter().filter(|t| !is_plain(t.class)) {
        if t.start < at || t.end > text.len() || !text.is_char_boundary(t.start) {
            continue;
        }
        span(&text[at..t.start], plain);
        span(&text[t.start..t.end], class_color(theme, t.class));
        at = t.end;
    }
    span(&text[at..], plain);
}

/// `tokens` of `old`, moved to where they are in `new`: what lies before the edit stays, what lies
/// after it moves by the change in length, what the edit touched loses its colour (until the next
/// analysis).
fn shift_tokens(old: &str, tokens: &[ScriptToken], new: &str) -> Vec<ScriptToken> {
    let prefix = old
        .char_indices()
        .zip(new.chars())
        .take_while(|((_, a), b)| a == b)
        .last()
        .map_or(0, |((i, a), _)| i + a.len_utf8());
    let (o, n) = (&old[prefix..], &new[prefix..]);
    let suffix = o
        .chars()
        .rev()
        .zip(n.chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum::<usize>();
    let old_edit_end = old.len() - suffix;
    let delta = new.len() as isize - old.len() as isize;
    tokens
        .iter()
        .filter_map(|t| {
            if t.end <= prefix {
                Some(*t)
            } else if t.start >= old_edit_end {
                Some(ScriptToken {
                    start: (t.start as isize + delta) as usize,
                    end: (t.end as isize + delta) as usize,
                    class: t.class,
                })
            } else {
                None
            }
        })
        .collect()
}

fn despawn_children(world: &mut World, e: Entity) {
    let kids: Vec<Entity> = world
        .get::<Children>(e)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    for k in kids {
        world.entity_mut(k).despawn();
    }
}

fn sev_color(theme: &PrismTheme, s: Sev) -> Color {
    theme.color(match s {
        Sev::Error => token::STATUS_ERROR,
        Sev::Warning => token::STATUS_WARNING,
    })
}

/// Brings the highlight, the gutter, the underlines and the diagnostics of every script view up
/// to the analysis, and the field to the number of lines of its text. Runs every frame; it does
/// nothing when nothing changed.
pub fn sync(world: &mut World, mut had_focus: Local<Option<Held>>) {
    keep_focus(world, &mut had_focus);
    layers(world);
}

/// `Update`, right after the typed edits were applied to the field (`apply_text_edits`, which Bevy
/// runs in `PostUpdate` *after* the layout, so the frame ran it too late; `lib.rs` runs it once more
/// here, the one in `PostUpdate` then finds nothing to do): hands the field's text to the document
/// **in the same frame**, so the glyph layer, the only thing that draws the text, is laid out and
/// presented with the key. Prism's own watcher (`NotesField`'s `style`) looks at the field a frame
/// later; a window that waits for input (the Studio's reactive loop) showed the character *before*
/// the one just typed.
pub fn notes_to_doc(
    mut fields: Query<(Entity, &mut NotesField, &EditableText), With<ScriptEditor>>,
    mut commands: Commands,
) {
    for (e, mut f, t) in &mut fields {
        let current = t.value().to_string();
        if current != f.text {
            f.text.clone_from(&current);
            commands.trigger(NotesChanged {
                entity: e,
                text: current,
            });
        }
    }
}

fn layers(world: &mut World) {
    let mut q = world.query::<(Entity, &ScriptEditor)>();
    let fields: Vec<(Entity, String)> = q.iter(world).map(|(e, f)| (e, f.rel.clone())).collect();
    for (field, rel) in fields {
        let (text, key, current, diags, tokens, lines, behaviours) = {
            let studio = world.resource::<Studio>();
            let Some(doc) = studio.session().and_then(|s| s.docs().get(&rel)) else {
                continue;
            };
            let report = studio.scripts.report(&rel);
            (
                doc.text().to_string(),
                key_of(studio, &rel),
                current(studio, &rel),
                report.map(|r| r.diagnostics.clone()).unwrap_or_default(),
                report.map(|r| r.tokens.clone()).unwrap_or_default(),
                doc.text().lines().count().max(1) + 1,
                report
                    .map(|r| (r.module.clone(), r.table.behaviours.len()))
                    .unwrap_or_default(),
            )
        };
        // the field is as tall as its text: the editor scrolls as a whole
        if let Some(mut ed) = world.get_mut::<EditableText>(field)
            && ed.visible_lines != Some(lines as f32)
        {
            ed.visible_lines = Some(lines as f32);
        }
        if let Some(mut n) = world.get_mut::<Node>(field)
            && n.height != Val::Px(field_height(lines))
        {
            n.height = Val::Px(field_height(lines));
        }
        // the layers wait for the analysis of the text they show (a frame behind a keystroke)
        let target = key;
        let ready = |built: (u64, u64)| built != target && (current || built.0 == u64::MAX);
        let theme = world.resource::<PrismTheme>().clone();
        let kids: Vec<Entity> = world
            .get::<Children>(field)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        for k in kids {
            if let Some(o) = world.get::<Overlay>(k) {
                let full = ready(o.built);
                // between two analyses the glyphs still follow every keystroke: the colours of the
                // last analysis, moved to where the typing left them
                let quick = !full && !current && o.built.1 != target.1;
                if full || quick {
                    let toks = if text.len() > HIGHLIGHT_LIMIT {
                        Vec::new()
                    } else if full {
                        if current { tokens.clone() } else { Vec::new() }
                    } else {
                        shift_tokens(&o.shown, &o.tokens, &text)
                    };
                    let built = if full { target } else { (SHIFTED, target.1) };
                    despawn_children(world, k);
                    world.entity_mut(k).insert(Overlay {
                        rel: rel.clone(),
                        built,
                        shown: text.clone(),
                        tokens: toks.clone(),
                    });
                    ui::build(world, |c, _| spans(c, &theme, k, &text, &toks));
                }
            }
            if let Some(s) = world.get::<Squiggles>(k)
                && ready(s.built)
            {
                despawn_children(world, k);
                world.entity_mut(k).insert(Squiggles {
                    rel: rel.clone(),
                    built: target,
                });
                if current {
                    ui::build(world, |c, _| squiggles(c, &theme, k, &text, &diags));
                }
            }
        }
        let mut gq = world.query::<(Entity, &Gutter)>();
        let gutters: Vec<(Entity, (u64, u64), u64, usize)> = gq
            .iter(world)
            .filter(|(_, g)| g.rel == rel)
            .map(|(e, g)| (e, g.built, g.marks, g.lines))
            .collect();
        let (abs, marks, breaks, here) = {
            let studio = world.resource::<Studio>();
            let abs = studio.debug_path(&rel).unwrap_or_default();
            let (b, h) = crate::debug_ui::gutter_marks(&studio.debug, &abs);
            (abs.clone(), studio.debug.marks(&abs), b, h)
        };
        let _ = abs;
        for (g, built, shown, numbered) in gutters {
            if ready(built) || shown != marks || numbered != lines {
                despawn_children(world, g);
                world.entity_mut(g).insert(Gutter {
                    rel: rel.clone(),
                    built: if ready(built) { target } else { built },
                    marks,
                    lines,
                });
                ui::build(world, |c, theme| {
                    gutter(c, theme, g, &rel, lines - 1, &diags, &breaks, here)
                });
                if let Some(mut n) = world.get_mut::<Node>(g) {
                    n.height = Val::Px(field_height(lines));
                }
            }
        }
        let mut dq = world.query::<(Entity, &Diagnostics)>();
        let lists: Vec<(Entity, (u64, u64))> = dq
            .iter(world)
            .filter(|(_, d)| d.rel == rel)
            .map(|(e, d)| (e, d.built))
            .collect();
        for (d, built) in lists {
            if ready(built) {
                despawn_children(world, d);
                world.entity_mut(d).insert(Diagnostics {
                    rel: rel.clone(),
                    built: target,
                });
                ui::build(world, |c, theme| {
                    status_and_list(c, theme, d, &rel, &diags, &behaviours)
                });
            }
        }
    }
}

/// The most lines that get a click target for a breakpoint.
const BREAKPOINT_LINES: usize = 4000;

#[allow(clippy::too_many_arguments)]
fn gutter(
    c: &mut Commands,
    theme: &PrismTheme,
    g: Entity,
    rel: &str,
    lines: usize,
    diags: &[ScriptDiag],
    breaks: &std::collections::BTreeSet<u32>,
    stopped: Option<u32>,
) {
    // a click on the left of a line toggles its breakpoint (S12)
    for n in 1..=lines.clamp(1, BREAKPOINT_LINES) {
        let line = n as u32;
        let r = ui::clickable_row(
            c,
            theme,
            g,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(PAD_Y + 1.0 + (n - 1) as f32 * LINE_PX),
                width: Val::Px(48.0),
                height: Val::Px(LINE_PX),
                ..default()
            },
            StudioCommand::Debug(crate::debug_ui::DebugCmd::ToggleBreakpoint {
                rel: rel.to_string(),
                line,
            }),
        );
        c.entity(r).insert(ui::tid(format!("studio.script.bp.{n}")));
        if breaks.contains(&line) {
            c.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(3.0),
                    top: Val::Px(4.0),
                    width: Val::Px(9.0),
                    height: Val::Px(9.0),
                    border_radius: BorderRadius::all(Val::Px(5.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::STATUS_ERROR)),
                inert(),
                ui::tid(format!("studio.script.bpdot.{n}")),
                ChildOf(r),
            ));
        }
        if stopped == Some(line) {
            c.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Px(48.0),
                    height: Val::Px(LINE_PX),
                    ..default()
                },
                BackgroundColor(theme.color(token::STATUS_WARNING).with_alpha(0.35)),
                inert(),
                ui::tid("studio.script.stopped"),
                ChildOf(r),
            ));
        }
    }
    let numbers = (1..=lines.max(1))
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    c.spawn((
        Text::new(numbers),
        mono(theme),
        LineHeight::Px(LINE_PX),
        TextColor(theme.color(token::TEXT_TERTIARY)),
        TextLayout {
            justify: Justify::Right,
            linebreak: LineBreak::NoWrap,
        },
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(PAD_Y + 1.0),
            width: Val::Px(40.0),
            ..default()
        },
        inert(),
        ChildOf(g),
    ));
    let mut marked: Vec<(usize, Sev)> = Vec::new();
    for d in diags {
        match marked.iter_mut().find(|(l, _)| *l == d.line) {
            Some(m) => m.1 = m.1.min(d.severity),
            None => marked.push((d.line, d.severity)),
        }
    }
    for (line, sev) in marked {
        c.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(42.0),
                top: Val::Px(PAD_Y + 1.0 + (line - 1) as f32 * LINE_PX + 1.0),
                width: Val::Px(3.0),
                height: Val::Px(LINE_PX - 2.0),
                border_radius: BorderRadius::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(sev_color(theme, sev)),
            inert(),
            ui::tid(format!("studio.script.mark.{line}")),
            ChildOf(g),
        ));
    }
}

fn squiggles(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    text: &str,
    diags: &[ScriptDiag],
) {
    let adv = FONT_PX * ADVANCE;
    for (i, d) in diags.iter().enumerate() {
        // one underline per diagnostic, on its first line
        let line_end = text[d.start.min(text.len())..]
            .find('\n')
            .map_or(text.len(), |n| d.start + n);
        let end = d.end.min(line_end).max(d.start + 1);
        let cols = text
            .get(d.start..end)
            .map_or(1, |s| s.chars().count())
            .max(1);
        c.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(PAD_X + 1.0 + (d.col - 1) as f32 * adv),
                top: Val::Px(PAD_Y + 1.0 + d.line as f32 * LINE_PX - 3.0),
                width: Val::Px(cols as f32 * adv),
                height: Val::Px(2.0),
                ..default()
            },
            BackgroundColor(sev_color(theme, d.severity)),
            inert(),
            ui::tid(format!("studio.script.squiggle.{i}")),
            ChildOf(parent),
        ));
    }
}

fn status_and_list(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    rel: &str,
    diags: &[ScriptDiag],
    behaviours: &(String, usize),
) {
    let errors = diags.iter().filter(|d| d.severity == Sev::Error).count();
    let warnings = diags.len() - errors;
    let summary = if diags.is_empty() {
        "No problems".to_string()
    } else {
        format!(
            "{errors} error{}, {warnings} warning{}",
            if errors == 1 { "" } else { "s" },
            if warnings == 1 { "" } else { "s" }
        )
    };
    let row = c
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(12.0), Val::Px(5.0)),
                column_gap: Val::Px(12.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let tone = match (errors, warnings) {
        (0, 0) => token::STATUS_SUCCESS,
        (0, _) => token::STATUS_WARNING,
        _ => token::STATUS_ERROR,
    };
    let s = ui::label(c, theme, row, TextRole::Small, tone, summary);
    c.entity(s).insert(ui::tid("studio.script.status"));
    let module = if behaviours.0.is_empty() {
        "script".to_string()
    } else {
        format!("module {}", behaviours.0)
    };
    ui::label(
        c,
        theme,
        row,
        TextRole::Small,
        token::TEXT_TERTIARY,
        format!(
            "{module} \u{b7} {} behaviour{} in the project \u{b7} F12 goes to definition",
            behaviours.1,
            if behaviours.1 == 1 { "" } else { "s" }
        ),
    );
    for (i, d) in diags.iter().enumerate() {
        let r = ui::clickable_row(
            c,
            theme,
            parent,
            Node {
                padding: UiRect::axes(Val::Px(12.0), Val::Px(2.0)),
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            StudioCommand::ScriptGoto {
                rel: rel.to_string(),
                line: d.line,
                col: d.col,
            },
        );
        c.entity(r)
            .insert(ui::tid(format!("studio.script.diag.{i}")));
        ui::label(
            c,
            theme,
            r,
            TextRole::MonoSmall,
            token::TEXT_TERTIARY,
            format!("{}:{}", d.line, d.col),
        );
        ui::label(
            c,
            theme,
            r,
            TextRole::Small,
            match d.severity {
                Sev::Error => token::STATUS_ERROR,
                Sev::Warning => token::STATUS_WARNING,
            },
            d.code.clone(),
        );
        let msg = d.message.lines().next().unwrap_or_default().to_string();
        ui::label(c, theme, r, TextRole::Small, token::TEXT_PRIMARY, msg);
    }
}

// ---- going to a place ---------------------------------------------------------------------------

/// Moves the caret of the editor of `rel` to `line`/`col` (1-based, columns in characters), gives
/// it the focus and scrolls the line into view. Returns whether the editor exists.
pub fn goto(world: &mut World, rel: &str, line: usize, col: usize) -> bool {
    let mut q = world.query::<(Entity, &ScriptEditor)>();
    let Some(field) = q.iter(world).find(|(_, f)| f.rel == rel).map(|(e, _)| e) else {
        return false;
    };
    if let Some(mut ed) = world.get_mut::<EditableText>(field) {
        ed.queue_edit(TextEdit::TextStart(false));
        for _ in 1..line.max(1) {
            ed.queue_edit(TextEdit::Down(false));
        }
        for _ in 1..col.max(1) {
            ed.queue_edit(TextEdit::Right(false));
        }
    }
    world
        .resource_mut::<InputFocus>()
        .set(field, bevy::input_focus::FocusCause::Navigated);
    // the scroll area that holds the field is its parent
    if let Some(parent) = world.get::<ChildOf>(field).map(|p| p.parent())
        && let Some(mut sp) = world.get_mut::<ScrollPosition>(parent)
    {
        sp.0 = Vec2::new(0.0, line.saturating_sub(6) as f32 * LINE_PX);
    }
    true
}

/// The editor that had the focus, and where its caret and its scroll were.
#[derive(Clone)]
pub struct Held {
    entity: Entity,
    rel: String,
    /// Byte offset of the caret.
    caret: usize,
    /// How far its scroll area was scrolled.
    scroll: f32,
    /// `Studio::undone` then: after an undo or a redo the caret goes to the end of the text.
    undone: u64,
}

/// The document's region is built again by an undo, a redo, an external change or a change of the
/// asset library: a new editor, which has no focus, no caret and no scroll. The editor that had the
/// focus is gone and the typist is still typing: the new one for the same script takes the focus,
/// the caret and the scroll, so Cmd+Z, Cmd+Shift+Z and the next key go to the same place.
fn keep_focus(world: &mut World, had: &mut Option<Held>) {
    // (a despawned editor leaves its id in the focus until the next key clears it)
    let focus = world
        .resource::<InputFocus>()
        .get()
        .filter(|e| world.get_entity(*e).is_ok());
    let mut q = world.query::<(Entity, &ScriptEditor)>();
    let editors: Vec<(Entity, String)> = q.iter(world).map(|(e, f)| (e, f.rel.clone())).collect();
    if let Some(f) = focus
        && let Some((_, rel)) = editors.iter().find(|(e, _)| *e == f)
    {
        let caret = world
            .get::<EditableText>(f)
            .map_or(0, |ed| ed.editor().raw_selection().focus().index());
        let undone = world.resource::<Studio>().undone;
        let scroll = world
            .get::<ChildOf>(f)
            .and_then(|p| world.get::<ScrollPosition>(p.parent()))
            .map_or(0.0, |s| s.0.y);
        *had = Some(Held {
            entity: f,
            rel: rel.clone(),
            caret,
            scroll,
            undone,
        });
        return;
    }
    let Some(held) = had.clone() else {
        return;
    };
    // the old editor is still there: the focus left it on purpose (Esc, a click elsewhere)
    if editors.iter().any(|(e, _)| *e == held.entity) {
        *had = None;
        return;
    }
    let world_undone = world.resource::<Studio>().undone;
    if focus.is_none()
        && let Some((new, _)) = editors.iter().find(|(_, r)| *r == held.rel)
    {
        if let Some(mut ed) = world.get_mut::<EditableText>(*new) {
            let text = ed.value().to_string();
            if world_undone == held.undone {
                let at = held.caret.min(text.len());
                let chars = text.char_indices().take_while(|(i, _)| *i < at).count();
                ed.queue_edit(TextEdit::TextStart(false));
                for _ in 0..chars {
                    ed.queue_edit(TextEdit::Right(false));
                }
            } else {
                ed.queue_edit(TextEdit::TextEnd(false));
            }
        }
        if let Some(parent) = world.get::<ChildOf>(*new).map(|p| p.parent())
            && let Some(mut sp) = world.get_mut::<ScrollPosition>(parent)
        {
            sp.0.y = held.scroll;
        }
        world
            .resource_mut::<InputFocus>()
            .set(*new, bevy::input_focus::FocusCause::Navigated);
        *had = Some(Held {
            entity: *new,
            undone: world_undone,
            ..held
        });
    } else if focus.is_some() {
        *had = None;
    }
}

/// Tab in the editor indents (four spaces at the caret) and Shift+Tab takes the indent of the
/// caret's line back; it never moves the focus out of the editor, as Tab does elsewhere.
pub fn on_tab(
    mut ev: On<FocusedInput<KeyboardInput>>,
    editors: Query<(), With<ScriptEditor>>,
    mut fields: Query<&mut EditableText>,
    keys: Res<ButtonInput<Key>>,
) {
    if ev.input.logical_key != Key::Tab || editors.get(ev.focused_entity).is_err() {
        return;
    }
    ev.propagate(false);
    if ev.input.state != ButtonState::Pressed
        || keys.any_pressed([Key::Super, Key::Control, Key::Alt])
    {
        return;
    }
    let Ok(mut ed) = fields.get_mut(ev.focused_entity) else {
        return;
    };
    if !keys.pressed(Key::Shift) {
        ed.queue_edit(TextEdit::Insert("    ".into()));
        return;
    }
    // the leading spaces of the line, and where in it the caret is
    let text = ed.value().to_string();
    let at = ed.editor().raw_selection().focus().index().min(text.len());
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let lead = text[start..]
        .chars()
        .take(4)
        .take_while(|c| *c == ' ')
        .count();
    if lead == 0 {
        return;
    }
    let col = text[start..at].chars().count();
    ed.queue_edit(TextEdit::HardLineStart(false));
    for _ in 0..lead {
        ed.queue_edit(TextEdit::Delete);
    }
    for _ in 0..col.saturating_sub(lead) {
        ed.queue_edit(TextEdit::Right(false));
    }
}

/// The byte offset of the caret of the editor of `rel`.
pub fn caret(world: &mut World, rel: &str) -> Option<usize> {
    let mut q = world.query::<(&ScriptEditor, &EditableText)>();
    q.iter(world)
        .find(|(f, _)| f.rel == rel)
        .map(|(_, ed)| ed.editor().raw_selection().focus().index())
}

/// Applies a pending *go to* of the Studio (`view.goto`) once the editor exists.
pub fn apply_goto(world: &mut World) {
    let Some((rel, line, col)) = world.resource::<Studio>().view.goto.clone() else {
        return;
    };
    if goto(world, &rel, line, col) {
        world.resource_mut::<Studio>().view.goto = None;
    }
}

/// `F12` in the editor: goes to the definition of the name at the caret.
pub fn keys(world: &mut World) {
    let pressed = world
        .get_resource::<ButtonInput<KeyCode>>()
        .is_some_and(|k| k.just_pressed(KeyCode::F12));
    if !pressed {
        return;
    }
    let Some(rel) = world
        .resource::<Studio>()
        .session()
        .and_then(|s| s.docs().active())
        .filter(|r| r.ends_with(".gobo"))
        .map(str::to_string)
    else {
        return;
    };
    definition(world, &rel);
}

/// Where the name at the caret of `rel` is declared: sends the command that goes there.
pub fn definition(world: &mut World, rel: &str) -> Option<()> {
    let at = caret(world, rel)?;
    let root = world
        .resource::<Studio>()
        .session()?
        .project()
        .root()
        .to_path_buf();
    let site = world
        .get_non_send::<crate::scripts::ScriptRuntime>()?
        .definition(&root.join(rel), at)?;
    let target = site
        .file
        .strip_prefix(&root)
        .ok()?
        .to_string_lossy()
        .into_owned();
    world.write_message(StudioCommand::ScriptGoto {
        rel: target,
        line: site.line,
        col: site.col,
    });
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tok(start: usize, end: usize) -> ScriptToken {
        ScriptToken {
            start,
            end,
            class: TokenClass::Keyword,
        }
    }

    #[test]
    fn typing_moves_the_colours_after_the_caret_and_drops_the_ones_it_touched() {
        // "let a = 1" with `let` and `1` coloured; a character typed inside `a`
        let old = "let a = 1";
        let toks = [tok(0, 3), tok(8, 9)];
        let new = "let ab = 1";
        let shifted = shift_tokens(old, &toks, new);
        assert_eq!(shifted, [tok(0, 3), tok(9, 10)]);
        // typing inside `let` drops its colour (the next analysis gives it back)
        let shifted = shift_tokens(old, &toks, "lext a = 1");
        assert_eq!(shifted, [tok(9, 10)]);
        // a deletion moves what follows back
        let shifted = shift_tokens("let ab = 1", &[tok(0, 3), tok(9, 10)], "let a = 1");
        assert_eq!(shifted, [tok(0, 3), tok(8, 9)]);
        // multi-byte text does not split a character
        let shifted = shift_tokens("é = 1", &[tok(5, 6)], "éé = 1");
        assert_eq!(shifted, [tok(7, 8)]);
    }
}
