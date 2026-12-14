//! The Console's list (session I8): a **virtual** list that follows the tail only while you are at
//! the bottom.
//!
//! The old list built every row (up to 250) in a scroll area and put `ScrollPosition(1e7)` on it to
//! follow the tail. Bevy's layout clamps the *applied* offset and never writes it back, so the
//! component stayed at ten million: the wheel could not leave the bottom, and in a short panel the
//! applied offset was the end of a content that had just been rebuilt, which is empty space. The
//! text was there and never in view.
//!
//! Now the list owns the arithmetic:
//!
//! * every entry that passes the filter has a **height** (one line, or its lines when it is
//!   expanded), so the list knows the content height and where every row is ([`RowMeta`]);
//! * the content node has exactly that height; only the rows near the viewport exist, absolutely
//!   placed (10,000 lines cost the same as 30);
//! * `ScrollPosition` is **clamped every frame to `0..=content - viewport`**, the one thing the
//!   layout does not do for the component;
//! * **follow** is a state: at the bottom (within 2 px) the list sticks to the tail as entries
//!   come; when the user moves away it holds its position, counts the entries that arrived after,
//!   and the *↓ N new messages* button takes it back.
//!
//! Rows are one line, clipped (no wrapping: a height that depends on the font's wrapping cannot be
//! known without laying out every row). A multi-line entry (a panic and its backtrace, which the
//! core joins into one) shows its first line with a chevron; the chevron unfolds the rest. A click
//! selects a row, and the selected row has a *Copy*; the place a line names (`logic.rs:12`) is a
//! link that opens the editor there.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use bevy::ecs::template::EntityTemplate;
use bevy::feathers::controls::FeathersScrollbar;
use bevy::prelude::*;
use bevy::ui::ScrollPosition;
use bevy::ui_widgets::{ControlOrientation, ScrollArea};
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::common::inert;
use prism_slp::Level;
use prism_studio_core::console::{Entry, Filter, Source};

use crate::commands::{StudioCommand, kbd};
use crate::model::Studio;
use crate::play_ui::{ConsoleCmd, stamp};
use crate::ui;

/// A line's height, px.
pub const LINE_H: f32 = 17.0;
/// The padding above and below a row's lines, px.
const PAD: f32 = 2.0;
/// Rows are built this far outside the viewport (px), and again when the view leaves that.
const OVERSCAN: f32 = 360.0;
/// The most lines of one entry an unfolded row shows.
const MAX_LINES: usize = 300;
/// A burst of entries is laid out at most this often.
const RELAYOUT: Duration = Duration::from_millis(90);

/// Where an entry's row is.
#[derive(Clone, Copy, Debug)]
struct RowMeta {
    id: u64,
    y: f32,
    h: f32,
}

/// The list's state (in `PlayView`).
#[derive(Default)]
pub struct ConsoleState {
    /// The user scrolled away from the bottom: the list holds its position.
    pub detached: bool,
    /// Unfolded multi-line entries.
    pub expanded: HashSet<u64>,
    /// The selected entry.
    pub selected: Option<u64>,
    rows: Vec<RowMeta>,
    total_h: f32,
    /// Grows whenever `rows` is laid out again.
    rows_rev: u64,
    /// Grows when something a row shows changed (selection, unfolding).
    view_rev: u64,
    seen: Option<(u64, Filter, bool)>,
    /// The newest entry when the list let go of the tail.
    anchor: Option<u64>,
    /// Entries that arrived while the list was not following.
    pub new_msgs: usize,
    built: Option<Built>,
    /// What the layout was asked to scroll to last (a different value is the user's).
    last_written: f32,
    last_layout: Option<Instant>,
    /// What the check reads: the viewport's height, the content's, the scroll offset, the rows.
    pub viewport_h: f32,
    pub scroll_y: f32,
    pub built_rows: usize,
}

impl ConsoleState {
    /// The content's height.
    pub fn content_h(&self) -> f32 {
        self.total_h
    }

    /// How many entries pass the filter.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The list follows the tail.
    pub fn following(&self) -> bool {
        !self.detached
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Built {
    first: usize,
    last: usize,
    rows_rev: u64,
    view_rev: u64,
}

/// The scroll node of the list.
#[derive(Component)]
pub struct ConsoleViewport;

/// The node as tall as every row together; the rows are its children.
#[derive(Component)]
pub struct ConsoleContent;

/// The *↓ N new messages* button.
#[derive(Component)]
pub struct NewMessages;

/// Its text.
#[derive(Component)]
struct NewMessagesText;

/// The hint that shows while no entry passes.
#[derive(Component)]
struct EmptyHint;

/// A row of the list.
#[derive(Component)]
pub struct ConsoleRow;

impl Studio {
    /// The list's commands. `Copy` returns the text for the clipboard.
    pub fn run_console_list(&mut self, c: &ConsoleCmd) -> Option<String> {
        let st = &mut self.play_view.list;
        match c {
            ConsoleCmd::Select(id) => {
                st.selected = if st.selected == *id { None } else { *id };
                st.view_rev += 1;
            }
            ConsoleCmd::ToggleExpand(id) => {
                if !st.expanded.remove(id) {
                    st.expanded.insert(*id);
                }
                st.selected = Some(*id);
                st.view_rev += 1;
                // heights changed: lay the rows out again at once
                st.seen = None;
            }
            ConsoleCmd::ToEnd => {
                st.detached = false;
                st.anchor = None;
                st.new_msgs = 0;
                st.view_rev += 1;
            }
            ConsoleCmd::Copy(which) => {
                let s = self.session.as_ref()?;
                let console = s.play().console();
                let text = match which {
                    Some(id) => console.get(*id).map(Entry::copy_text).unwrap_or_default(),
                    None => match self.play_view.list.selected.and_then(|id| console.get(id)) {
                        Some(e) => e.copy_text(),
                        None => console
                            .iter()
                            .filter(|e| self.play_view.filter.matches(e))
                            .map(Entry::copy_text)
                            .collect::<Vec<_>>()
                            .join("\n"),
                    },
                };
                return Some(text);
            }
            _ => {}
        }
        None
    }
}

/// Builds the list into `parent` (the Console page's column).
pub fn build(world: &mut World, parent: Entity) {
    ui::build(world, |c, theme| {
        let host = c
            .spawn((
                Node {
                    flex_grow: 1.0,
                    min_height: Val::Px(0.0),
                    min_width: Val::Px(0.0),
                    border: UiRect::top(Val::Px(1.0)),
                    ..default()
                },
                BorderColor::all(theme.color(token::BORDER_DEFAULT)),
                ui::tid("studio.console.list"),
                ChildOf(parent),
            ))
            .id();
        let viewport = c
            .spawn((
                Node {
                    flex_grow: 1.0,
                    min_width: Val::Px(0.0),
                    min_height: Val::Px(0.0),
                    overflow: Overflow::scroll_y(),
                    flex_direction: FlexDirection::Column,
                    ..default()
                },
                ScrollArea,
                ScrollPosition::default(),
                ConsoleViewport,
                ui::tid("studio.console.viewport"),
                ChildOf(host),
            ))
            .id();
        c.spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(0.0),
                flex_shrink: 0.0,
                ..default()
            },
            ConsoleContent,
            ChildOf(viewport),
        ));
        c.spawn_scene(bsn! {
            @FeathersScrollbar {
                @target: {EntityTemplate::from(viewport)},
                @orientation: {ControlOrientation::Vertical},
                @auto_hide: {true},
            }
        })
        .insert((
            Node {
                width: Val::Px(8.0),
                border_radius: BorderRadius::all(Val::Px(3.0)),
                ..default()
            },
            ChildOf(host),
        ));
        // what shows while nothing passes
        c.spawn((
            Text::new(""),
            theme.text(TextRole::Small),
            TextColor(theme.color(token::TEXT_TERTIARY)),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(12.0),
                top: Val::Px(10.0),
                ..default()
            },
            EmptyHint,
            inert(),
            ChildOf(host),
        ));
        // ↓ N new messages
        let btn = c
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(10.0),
                    left: Val::Percent(50.0),
                    margin: UiRect::left(Val::Px(-80.0)),
                    width: Val::Px(160.0),
                    height: Val::Px(26.0),
                    display: Display::None,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    column_gap: Val::Px(6.0),
                    border_radius: BorderRadius::all(Val::Px(13.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::ACCENT_TOOLS)),
                ui::Clickable {
                    command: StudioCommand::Console(ConsoleCmd::ToEnd),
                    rest: theme.color(token::ACCENT_TOOLS),
                    hover: theme.color(token::ACCENT_TOOLS).with_alpha(0.8),
                },
                NewMessages,
                ui::tid("studio.console.new"),
                GlobalZIndex(10),
                ChildOf(host),
            ))
            .id();
        c.spawn((
            Text::new("↓ new messages"),
            theme.text(TextRole::SmallStrong),
            TextColor(Color::WHITE),
            NewMessagesText,
            inert(),
            ChildOf(btn),
        ));
    });
}

fn level_color(l: Level) -> bevy::feathers::theme::ThemeToken {
    match l {
        Level::Error => token::STATUS_ERROR,
        Level::Warn => token::STATUS_WARNING,
        Level::Info => token::TEXT_SECONDARY,
        Level::Debug | Level::Trace => token::TEXT_TERTIARY,
    }
}

fn letter(l: Level) -> &'static str {
    match l {
        Level::Error => "E",
        Level::Warn => "W",
        Level::Info => "I",
        Level::Debug => "D",
        Level::Trace => "T",
    }
}

fn row_height(e: &Entry, st: &ConsoleState) -> f32 {
    let lines = if st.expanded.contains(&e.id) {
        e.line_count().min(MAX_LINES)
    } else {
        1
    };
    lines as f32 * LINE_H + 2.0 * PAD
}

/// Keeps the list in step: lays the rows out when the entries, the filter or the folding moved,
/// clamps and follows the scroll, and builds the rows near the viewport.
pub fn sync(world: &mut World) {
    let Some(viewport) = world
        .query_filtered::<Entity, With<ConsoleViewport>>()
        .iter(world)
        .next()
    else {
        return;
    };
    let vh = match world.get::<ComputedNode>(viewport) {
        Some(n) => n.size().y * n.inverse_scale_factor,
        None => return,
    };
    if vh < 1.0 {
        // hidden (another tab) or not laid out yet
        return;
    }
    let cur = world.get::<ScrollPosition>(viewport).map_or(0.0, |s| s.y);

    let mut studio = world.resource_mut::<Studio>();
    let studio = studio.bypass_change_detection();
    let paused = studio.play_view.paused;
    let filter = studio.play_view.filter.clone();
    let mut st = std::mem::take(&mut studio.play_view.list);
    let empty_text: String;
    let mut new_label: Option<String> = None;
    let target;
    let window;
    {
        let Some(s) = studio.session.as_ref() else {
            studio.play_view.list = st;
            return;
        };
        let play = s.play();
        let console = play.console();
        // ---- the layout
        let key = (console.revision(), filter.clone(), paused);
        let changed = st.seen.as_ref() != Some(&key);
        let filter_moved = st.seen.as_ref().is_none_or(|(_, f, _)| *f != filter);
        let due = st.last_layout.is_none_or(|t| t.elapsed() >= RELAYOUT);
        if changed && (filter_moved || (due && !paused)) {
            st.rows.clear();
            let mut y = 0.0;
            for e in console.iter().filter(|e| filter.matches(e)) {
                let h = row_height(e, &st);
                st.rows.push(RowMeta { id: e.id, y, h });
                y += h;
            }
            st.total_h = y;
            st.rows_rev += 1;
            st.seen = Some(key);
            st.last_layout = Some(Instant::now());
        }
        // ---- the scroll
        let max = (st.total_h - vh).max(0.0);
        let moved_by_user = (cur - st.last_written).abs() > 0.5;
        if moved_by_user {
            // the wheel, the scrollbar or a drag: at the bottom it follows, elsewhere it holds
            st.detached = cur < max - 2.0;
            if st.detached && st.anchor.is_none() {
                st.anchor = st.rows.last().map(|r| r.id);
            }
        }
        if !st.detached {
            st.anchor = None;
            st.new_msgs = 0;
            target = max;
        } else {
            target = cur.clamp(0.0, max);
            // entries that came after the one that was last when the list let go
            if let Some(a) = st.anchor {
                st.new_msgs = st.rows.iter().rev().take_while(|r| r.id > a).count();
            }
        }
        st.scroll_y = target;
        st.viewport_h = vh;
        // ---- what is shown
        empty_text = if !st.rows.is_empty() {
            String::new()
        } else if console.is_empty() {
            format!(
                "Press Play ({}) to build and run the game. What it says shows here.",
                kbd("R")
            )
        } else {
            "Nothing passes the filter.".to_string()
        };
        if st.new_msgs > 0 {
            new_label = Some(format!(
                "↓ {} new message{}",
                st.new_msgs,
                if st.new_msgs == 1 { "" } else { "s" }
            ));
        }
        // the window: rows that intersect the viewport and the overscan
        let top = (target - OVERSCAN).max(0.0);
        let bottom = target + vh + OVERSCAN;
        let first = st.rows.partition_point(|r| r.y + r.h < top);
        let last = st.rows.partition_point(|r| r.y <= bottom);
        window = (first, last);
    }
    st.last_written = target;
    let want = Built {
        first: window.0,
        last: window.1,
        rows_rev: st.rows_rev,
        view_rev: st.view_rev,
    };
    // build again only when the viewport left what was built, or the rows changed
    let rebuild = match &st.built {
        None => true,
        Some(b) => {
            b.rows_rev != want.rows_rev
                || b.view_rev != want.view_rev
                || visible_outside(&st, b, target, vh)
        }
    };
    let total_h = st.total_h;
    let list: Vec<(RowMeta, u64)> = if rebuild {
        st.rows[window.0..window.1]
            .iter()
            .map(|r| (*r, r.id))
            .collect()
    } else {
        Vec::new()
    };
    if rebuild {
        st.built = Some(want);
        st.built_rows = list.len();
    }
    let selected = st.selected;
    let expanded = st.expanded.clone();
    studio.play_view.list = st;

    // ---- apply
    if (target - cur).abs() > 0.001
        && let Some(mut sp) = world.get_mut::<ScrollPosition>(viewport)
    {
        sp.y = target;
    }
    let content = world
        .query_filtered::<Entity, With<ConsoleContent>>()
        .iter(world)
        .next();
    if let Some(content) = content {
        if let Some(mut n) = world.get_mut::<Node>(content)
            && n.height != Val::Px(total_h)
        {
            n.height = Val::Px(total_h);
        }
        if rebuild {
            let kids: Vec<Entity> = world
                .get::<Children>(content)
                .map(|c| c.iter().collect())
                .unwrap_or_default();
            for k in kids {
                world.entity_mut(k).despawn();
            }
            build_rows(world, content, &list, selected, &expanded);
        }
    }
    let hint: Vec<Entity> = world
        .query_filtered::<Entity, With<EmptyHint>>()
        .iter(world)
        .collect();
    for e in hint {
        if let Some(mut t) = world.get_mut::<Text>(e)
            && t.0 != empty_text
        {
            t.0 = empty_text.clone();
        }
    }
    let btn: Vec<Entity> = world
        .query_filtered::<Entity, With<NewMessages>>()
        .iter(world)
        .collect();
    for e in btn {
        if let Some(mut n) = world.get_mut::<Node>(e) {
            let want = if new_label.is_some() {
                Display::Flex
            } else {
                Display::None
            };
            if n.display != want {
                n.display = want;
            }
        }
    }
    if let Some(label) = new_label {
        let texts: Vec<Entity> = world
            .query_filtered::<Entity, With<NewMessagesText>>()
            .iter(world)
            .collect();
        for e in texts {
            if let Some(mut t) = world.get_mut::<Text>(e)
                && t.0 != label
            {
                t.0 = label.clone();
            }
        }
    }
}

/// Whether the viewport shows rows that were not built (the built window's edges are inside it).
fn visible_outside(st: &ConsoleState, b: &Built, scroll: f32, vh: f32) -> bool {
    let Some(first) = st.rows.get(b.first) else {
        return !st.rows.is_empty();
    };
    let top_ok = b.first == 0 || first.y <= scroll;
    let bottom_ok =
        b.last >= st.rows.len() || st.rows.get(b.last).is_none_or(|r| r.y >= scroll + vh);
    !(top_ok && bottom_ok)
}

fn build_rows(
    world: &mut World,
    content: Entity,
    list: &[(RowMeta, u64)],
    selected: Option<u64>,
    expanded: &HashSet<u64>,
) {
    world.resource_scope(|world: &mut World, studio: Mut<Studio>| {
        let Some(s) = studio.session() else { return };
        let play = s.play();
        let started = play.started_ms();
        ui::build(world, |c, theme| {
            for (i, (meta, id)) in list.iter().enumerate() {
                let Some(e) = play.console().get(*id) else {
                    continue;
                };
                row(
                    c,
                    theme,
                    content,
                    e,
                    *meta,
                    started,
                    i,
                    selected == Some(*id),
                    expanded.contains(id),
                );
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn row(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    e: &Entry,
    meta: RowMeta,
    started: u64,
    i: usize,
    selected: bool,
    expanded: bool,
) {
    let node = Node {
        position_type: PositionType::Absolute,
        top: Val::Px(meta.y),
        left: Val::Px(0.0),
        right: Val::Px(0.0),
        height: Val::Px(meta.h),
        padding: UiRect::axes(Val::Px(6.0), Val::Px(PAD)),
        flex_direction: FlexDirection::Column,
        overflow: Overflow::clip(),
        ..default()
    };
    let r = ui::clickable_row(
        c,
        theme,
        parent,
        node,
        StudioCommand::Console(ConsoleCmd::Select(Some(e.id))),
    );
    if selected {
        let bg = theme.color(token::SURFACE_HIGH);
        c.entity(r).insert((
            BackgroundColor(bg),
            ui::Clickable {
                command: StudioCommand::Console(ConsoleCmd::Select(Some(e.id))),
                rest: bg,
                hover: bg,
            },
        ));
    }
    c.entity(r)
        .insert((ConsoleRow, ui::tid(format!("studio.console.row.{i}"))));
    let multi = e.line_count() > 1;
    let line = |c: &mut Commands| {
        c.spawn((
            Node {
                height: Val::Px(LINE_H),
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            inert(),
            ChildOf(r),
        ))
        .id()
    };
    let first = line(c);
    // the chevron of a multi-line entry
    if multi {
        let chev = c
            .spawn((
                Node {
                    width: Val::Px(14.0),
                    height: Val::Px(LINE_H),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    flex_shrink: 0.0,
                    ..default()
                },
                ui::Clickable {
                    command: StudioCommand::Console(ConsoleCmd::ToggleExpand(e.id)),
                    rest: Color::NONE,
                    hover: theme.color(token::SURFACE_HIGH),
                },
                BackgroundColor(Color::NONE),
                ui::tid(format!("studio.console.fold.{i}")),
                ChildOf(first),
            ))
            .id();
        ui::icon(
            c,
            theme,
            chev,
            if expanded {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            11.0,
            token::TEXT_SECONDARY,
        );
    } else {
        c.spawn((
            Node {
                width: Val::Px(14.0),
                flex_shrink: 0.0,
                ..default()
            },
            inert(),
            ChildOf(first),
        ));
    }
    let mut mono = theme.text(TextRole::MonoSmall);
    mono.font_size = bevy::text::FontSize::Px(11.5);
    c.spawn((
        Text::new(stamp(e.ts_ms, started)),
        mono.clone(),
        TextColor(theme.color(token::TEXT_TERTIARY)),
        TextLayout {
            linebreak: LineBreak::NoWrap,
            ..default()
        },
        inert(),
        ChildOf(first),
    ));
    c.spawn((
        Text::new(letter(e.level)),
        mono,
        TextColor(theme.color(level_color(e.level))),
        inert(),
        ChildOf(first),
    ));
    let message_color = match (e.source, e.level) {
        (_, Level::Error) => token::STATUS_ERROR,
        (_, Level::Warn) => token::STATUS_WARNING,
        (Source::Studio, _) => token::ACCENT_TOOLS,
        _ => token::TEXT_PRIMARY,
    };
    let head = if e.target.is_empty() || e.source == Source::Studio {
        e.first_line().to_string()
    } else {
        format!(
            "{}  {}",
            crate::play_ui::short_target(&e.target),
            e.first_line()
        )
    };
    let more = if multi && !expanded {
        format!("  (+{} lines)", e.line_count() - 1)
    } else {
        String::new()
    };
    c.spawn((
        Text::new(format!("{head}{more}")),
        theme.text(TextRole::MonoSmall),
        TextColor(theme.color(message_color.clone())),
        TextLayout {
            linebreak: LineBreak::NoWrap,
            ..default()
        },
        Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            min_width: Val::Px(0.0),
            overflow: Overflow::clip_x(),
            ..default()
        },
        inert(),
        ChildOf(first),
    ));
    if selected {
        let copy = c
            .spawn((
                Node {
                    padding: UiRect::axes(Val::Px(6.0), Val::Px(1.0)),
                    column_gap: Val::Px(4.0),
                    align_items: AlignItems::Center,
                    flex_shrink: 0.0,
                    border_radius: BorderRadius::all(Val::Px(3.0)),
                    ..default()
                },
                BackgroundColor(Color::NONE),
                ui::Clickable {
                    command: StudioCommand::Console(ConsoleCmd::Copy(Some(e.id))),
                    rest: Color::NONE,
                    hover: theme.color(token::SURFACE_RAISED),
                },
                ui::tid("studio.console.copy"),
                ChildOf(first),
            ))
            .id();
        ui::icon(c, theme, copy, Icon::Copy, 11.0, token::TEXT_SECONDARY);
        ui::label(
            c,
            theme,
            copy,
            TextRole::Caption,
            token::TEXT_SECONDARY,
            "Copy",
        );
    }
    if let Some(at) = &e.at {
        let name = at.rel.rsplit('/').next().unwrap_or(&at.rel);
        let chip = c
            .spawn((
                Node {
                    flex_shrink: 0.0,
                    padding: UiRect::axes(Val::Px(4.0), Val::Px(0.0)),
                    border_radius: BorderRadius::all(Val::Px(3.0)),
                    ..default()
                },
                BackgroundColor(Color::NONE),
                ui::Clickable {
                    command: StudioCommand::OpenDocument {
                        rel: at.rel.clone(),
                        line: Some(at.line),
                    },
                    rest: Color::NONE,
                    hover: theme.color(token::SURFACE_RAISED),
                },
                ui::tid(format!("studio.console.place.{i}")),
                ChildOf(first),
            ))
            .id();
        c.spawn((
            Text::new(format!("{name}:{}", at.line)),
            theme.text(TextRole::MonoSmall),
            TextColor(theme.color(token::ACCENT_TOOLS)),
            TextLayout {
                linebreak: LineBreak::NoWrap,
                ..default()
            },
            inert(),
            ChildOf(chip),
        ));
    }
    // the unfolded lines
    if expanded && multi {
        for l in e.message.lines().skip(1).take(MAX_LINES - 1) {
            let ln = line(c);
            c.spawn((
                Node {
                    width: Val::Px(14.0 + 8.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                inert(),
                ChildOf(ln),
            ));
            c.spawn((
                Text::new(l.to_string()),
                theme.text(TextRole::MonoSmall),
                TextColor(theme.color(message_color.clone())),
                TextLayout {
                    linebreak: LineBreak::NoWrap,
                    ..default()
                },
                Node {
                    flex_grow: 1.0,
                    flex_basis: Val::Px(0.0),
                    min_width: Val::Px(0.0),
                    overflow: Overflow::clip_x(),
                    ..default()
                },
                inert(),
                ChildOf(ln),
            ));
        }
    }
}

/// What the checks read.
pub mod support {
    use super::*;

    /// The rows built now.
    pub fn rows(world: &mut World) -> usize {
        world.query::<&ConsoleRow>().iter(world).count()
    }
}
