//! The code editor (I4): a `.gobo`, `.goboi`, `.wesl` or `.wgsl` document in the stage's place.
//!
//! It is **not** the shell's text field. The text model is `prism_studio_core::editor` (pure,
//! tested: multi-cursor, auto-close, auto-indent, comment toggling, folding, bracket matching, find
//! and replace); this module draws it and feeds it keys and the pointer:
//!
//! * the text is one `Text` with a coloured `TextSpan` per run of a colour, for the **visible rows
//!   only** (a window with slack, rebuilt when the scroll leaves it); the selection, the carets, the
//!   bracket pair, the find hits and the diagnostics' squiggles are plain rectangles under and over
//!   it, in text coordinates, inside a content node that the scroll moves;
//! * keys and the pointer are observed on the view and queued in [`Editors`]; the exclusive system
//!   [`process`] runs them in the frame, edits go to the document as the typing gesture
//!   (`Document::type_text`, so undo, save and the dirty dot are the document manager's), and the
//!   view follows the document's revision, mapping its selections when an undo, a redo or a reload
//!   changed the text;
//! * what lives per document (carets, scroll, folds, the find state) lives in [`Editors`], keyed by
//!   the document, so a rebuilt view (a tab switch, an undo that rebuilds the region) comes back
//!   where it was;
//! * the language features (completion, hover, signature help, definition, references, rename,
//!   outline, quick fixes) are asked from the analysis worker and applied when the answer comes
//!   (`popups`); nothing here waits for it.
//!
//! Layout of a view: breadcrumb, find bar, the body (gutter and text), the list of diagnostics.

use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

use bevy::input::ButtonInput;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::input_focus::{FocusCause, FocusedInput, InputFocus};
use bevy::picking::cursor::EntityCursor;
use bevy::picking::events::{
    PointerDrag, PointerDragEnd, PointerMove, PointerOut, PointerPress, PointerRelease,
    PointerScroll,
};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::text::LineHeight;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::window::SystemCursorIcon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::common::inert;
use prism_studio_core::editor::{self, Fold, Lang, Motion, Outcome, Sel};
use prism_studio_core::highlight;
use prism_studio_core::script::{ScriptToken, TokenClass};

use crate::model::Studio;
use crate::ui;

pub mod keys;
mod popups;
mod render;

use keys::{Cmd, KeyEv, Mods, command_of};

/// The editor's line height, px.
pub const LINE_PX: f32 = 17.0;
/// The editor's font size, px.
pub const FONT_PX: f32 = 12.0;
/// The advance of a character of the monospace font, px.
pub const ADV: f32 = FONT_PX * 0.6;
/// Where the text starts inside the view, px.
pub const PAD_X: f32 = 10.0;
/// Where the text starts inside the view, px.
pub const PAD_Y: f32 = 6.0;
/// The gutter's width: breakpoint, line number, fold marker.
pub const GUTTER_W: f32 = 66.0;
/// Columns a tab shows as.
pub const TAB: usize = 4;
/// A text longer than this is not highlighted token by token.
pub const HIGHLIGHT_LIMIT: usize = 256 * 1024;

// ---- components ------------------------------------------------------------------------------

/// The root of a code editor (breadcrumb, find bar, body, diagnostics).
#[derive(Component, Clone, Debug)]
pub struct CodeRoot {
    /// The document.
    pub rel: String,
}

/// The focusable, clipping view of the text. Keys and the pointer are observed here.
#[derive(Component, Clone, Debug)]
pub struct CodeView {
    /// The document.
    pub rel: String,
}

/// The node the scroll moves: the text and its rectangles are its children.
#[derive(Component, Clone, Debug)]
pub struct CodeContent {
    /// The document.
    pub rel: String,
}

/// The gutter.
#[derive(Component, Clone, Debug)]
pub struct CodeGutter {
    /// The document.
    pub rel: String,
}

/// The gutter's scrolled content.
#[derive(Component, Clone, Debug)]
pub struct GutterContent {
    /// The document.
    pub rel: String,
}

/// The layer of text spans, and what it was built from.
#[derive(Component, Clone, Debug)]
pub struct TextLayer {
    /// The document.
    pub rel: String,
    /// The revision of the text the layer shows.
    pub rev: u64,
}

/// The layer of rectangles (selection, carets, hits, squiggles).
#[derive(Component, Clone, Debug)]
pub struct DecorLayer {
    /// The document.
    pub rel: String,
}

/// A caret rectangle (blinks).
#[derive(Component, Clone, Copy, Debug)]
pub struct CaretRect;

/// The body row (gutter and view): popups are positioned in its coordinates.
#[derive(Component, Clone, Debug)]
pub struct Body {
    /// The document.
    pub rel: String,
}

/// The status line and the list of diagnostics under the editor.
#[derive(Component, Clone, Debug)]
pub struct Diagnostics {
    /// The document.
    pub rel: String,
}

/// A diagnostic's underline.
#[derive(Component, Clone, Copy, Debug)]
pub struct SquiggleRect;

/// A diagnostic's mark in the gutter.
#[derive(Component, Clone, Copy, Debug)]
pub struct GutterMark(pub usize);

/// A breakpoint's red dot in the gutter.
#[derive(Component)]
pub struct BreakDot(pub u32);

/// The band on the line the debugger stopped at.
#[derive(Component)]
pub struct StoppedBand(pub u32);

/// A scrollbar thumb of the view.
#[derive(Component, Clone, Debug)]
pub struct Thumb {
    /// The document.
    pub rel: String,
    /// The vertical one.
    pub vertical: bool,
}

/// The breadcrumb bar.
#[derive(Component, Clone, Debug)]
pub struct Breadcrumb {
    /// The document.
    pub rel: String,
}

// ---- state -----------------------------------------------------------------------------------

/// A mouse selection in progress.
#[derive(Clone, Debug)]
pub struct Drag {
    /// Where it started.
    pub anchor: usize,
    /// By chars (1), words (2) or lines (3).
    pub count: u8,
    /// The word or line first selected (a double or triple click extends by whole units).
    pub unit: (usize, usize),
}

/// The find state of one editor.
#[derive(Clone, Debug, Default)]
pub struct Find {
    /// The bar is open.
    pub open: bool,
    /// The replace row is open.
    pub replace: bool,
    /// What to find.
    pub query: String,
    /// What to put there.
    pub repl: String,
    /// A regular expression.
    pub regex: bool,
    /// Case sensitive.
    pub case: bool,
    /// Whole words.
    pub word: bool,
    /// The matches in the text.
    pub hits: Vec<std::ops::Range<usize>>,
    /// The current match.
    pub cur: Option<usize>,
    /// Why the pattern is bad.
    pub err: Option<String>,
    /// What `hits` was computed from: `(revision, query, flags)`.
    pub key: (u64, String, u8),
    /// The bar must take the focus (set when it opens).
    pub focus: bool,
}

/// What an editor of one document keeps while it is not on screen.
#[derive(Clone, Debug)]
pub struct EditorState {
    /// The selections (carets), sorted; the last is the primary.
    pub sels: Vec<Sel>,
    /// The scroll, px.
    pub scroll: Vec2,
    /// The start lines of the folded blocks.
    pub folded: BTreeSet<usize>,
    /// The document revision the state follows.
    pub rev: u64,
    /// The text the state follows.
    pub text: String,
    /// Its language.
    pub lang: Lang,
    /// Byte offset of each line.
    pub starts: Vec<usize>,
    /// Which bytes are in a comment or a string.
    pub mask: Vec<bool>,
    /// The blocks that can fold.
    pub folds: Vec<Fold>,
    /// The lines shown, in order (the folded ones left out).
    pub rows: Vec<usize>,
    /// The row of each line (a hidden line has the row of the fold's header).
    pub row_of: Vec<usize>,
    /// The widest line, in columns.
    pub max_vcol: usize,
    /// The coloured tokens of `text`.
    pub tokens: Vec<ScriptToken>,
    /// The last analysis's tokens and the text they are for (they move with the typing).
    pub analysis: (String, Vec<ScriptToken>),
    /// `Studio::scripts.rev` and revision the tokens were last taken from the analysis at.
    pub analysis_key: (u64, u64),
    /// The diagnostics of the text (empty while the analysis is of an older text).
    pub diags: Vec<prism_studio_core::script::ScriptDiag>,
    /// The analysis is of this text.
    pub current: bool,
    /// The module and the number of behaviours of the project, for the status line.
    pub behaviours: (String, usize),
    /// The outline of the file (a request per analysis).
    pub symbols: Vec<prism_studio_core::script_lsp::Symbol>,
    /// The enclosing names of the caret, for the breadcrumb.
    pub crumbs: Vec<String>,
    /// The find state.
    pub find: Find,
    /// A mouse selection in progress.
    pub drag: Option<Drag>,
    /// The caret is to be scrolled into view.
    pub reveal: bool,
    /// When the caret last moved (it shows solid for a moment).
    pub moved: Instant,
    /// The revision the outline of a shader was made for (shaders are scanned here, lexically).
    pub symbols_rev: u64,
    /// `Studio::undone` when the state last followed the document.
    pub undone: u64,
}

impl EditorState {
    fn new(text: &str, rev: u64, lang: Lang) -> EditorState {
        let mut s = EditorState {
            sels: vec![Sel::caret(0)],
            scroll: Vec2::ZERO,
            folded: BTreeSet::new(),
            rev,
            text: String::new(),
            lang,
            starts: vec![0],
            mask: Vec::new(),
            folds: Vec::new(),
            rows: Vec::new(),
            row_of: Vec::new(),
            max_vcol: 0,
            tokens: Vec::new(),
            analysis: (String::new(), Vec::new()),
            analysis_key: (u64::MAX, 0),
            symbols_rev: u64::MAX,
            diags: Vec::new(),
            current: false,
            behaviours: (String::new(), 0),
            symbols: Vec::new(),
            crumbs: Vec::new(),
            find: Find::default(),
            drag: None,
            reveal: false,
            moved: Instant::now(),
            undone: 0,
        };
        s.set_text(text);
        s
    }

    /// Takes `text` as the shown text and rebuilds what is derived from it.
    pub fn set_text(&mut self, text: &str) {
        let old = std::mem::take(&mut self.text);
        self.text = text.to_string();
        self.starts = editor::line_starts(&self.text);
        self.mask = editor::quiet_mask(&self.text);
        self.folds = editor::fold_ranges(&self.text, &self.mask);
        let starts: BTreeSet<usize> = self.folds.iter().map(|f| f.start).collect();
        self.folded.retain(|l| starts.contains(l));
        self.relayout();
        self.max_vcol = self
            .text
            .split('\n')
            .map(|l| vcol_of(l, l.len()))
            .max()
            .unwrap_or(0);
        // the colours follow the typing at once: the analysis's, moved; the lexer for the rest
        let moved = shift_tokens(&self.analysis.0, &self.analysis.1, &self.text);
        self.tokens = lex_tokens(self.lang, &self.text, &moved);
        let _ = old;
    }

    /// The rows after a fold changed.
    pub fn relayout(&mut self) {
        let lines = self.starts.len();
        self.rows = editor::visible_lines(lines, &self.folds, &self.folded);
        self.row_of = vec![0; lines];
        let mut r = 0;
        for l in 0..lines {
            if self.rows.get(r + 1).is_some_and(|n| *n <= l) {
                r += 1;
            }
            self.row_of[l] = r;
        }
    }

    /// The primary selection.
    pub fn primary(&self) -> Sel {
        self.sels.last().copied().unwrap_or_default()
    }

    /// The 0-based line of byte `off`.
    pub fn line_of(&self, off: usize) -> usize {
        self.starts
            .partition_point(|s| *s <= off.min(self.text.len()))
            .saturating_sub(1)
    }

    /// The text of 0-based `line`.
    pub fn line_str(&self, line: usize) -> &str {
        let Some(&s) = self.starts.get(line) else {
            return "";
        };
        let e = self.starts.get(line + 1).map_or(self.text.len(), |n| n - 1);
        &self.text[s..e.max(s)]
    }

    /// `(line, display column)` of byte `off`.
    pub fn line_vcol(&self, off: usize) -> (usize, usize) {
        let l = self.line_of(off);
        let s = self.starts[l];
        (l, vcol_of(self.line_str(l), off.saturating_sub(s)))
    }

    /// The byte offset at a pixel of the text area (`p` is in content coordinates).
    pub fn offset_at_px(&self, p: Vec2) -> usize {
        let row = (((p.y - PAD_Y) / LINE_PX).floor().max(0.0) as usize)
            .min(self.rows.len().saturating_sub(1));
        let line = self.rows.get(row).copied().unwrap_or(0);
        let vcol = ((p.x - PAD_X) / ADV).round().max(0.0) as usize;
        self.starts[line] + byte_of_vcol(self.line_str(line), vcol)
    }

    /// The content size in px.
    pub fn content_size(&self) -> Vec2 {
        Vec2::new(
            PAD_X * 2.0 + self.max_vcol as f32 * ADV + 24.0,
            PAD_Y * 2.0 + self.rows.len() as f32 * LINE_PX,
        )
    }

    /// Unfolds what hides `line`.
    pub fn reveal_line(&mut self, line: usize) {
        let hides: Vec<usize> = self
            .folds
            .iter()
            .filter(|f| self.folded.contains(&f.start) && line > f.start && line < f.end)
            .map(|f| f.start)
            .collect();
        if !hides.is_empty() {
            for h in hides {
                self.folded.remove(&h);
            }
            self.relayout();
        }
    }
}

/// The display column of byte `col` of `line` (a tab goes to the next multiple of [`TAB`]).
pub fn vcol_of(line: &str, col: usize) -> usize {
    let mut v = 0;
    for (i, c) in line.char_indices() {
        if i >= col {
            break;
        }
        v = if c == '\t' {
            (v / TAB + 1) * TAB
        } else {
            v + 1
        };
    }
    v
}

/// The byte of the char at display column `vcol` (the nearest boundary; the end of the line past it).
pub fn byte_of_vcol(line: &str, vcol: usize) -> usize {
    let mut v = 0;
    for (i, c) in line.char_indices() {
        let w = if c == '\t' {
            (v / TAB + 1) * TAB - v
        } else {
            1
        };
        // the char is hit when the column is closer to its start than to its end
        if vcol <= v || (vcol - v) * 2 < w {
            return i;
        }
        v += w;
    }
    line.len()
}

/// The coloured tokens of `text` for `lang`: lexical for every token, refined by the analysis's.
pub fn lex_tokens(lang: Lang, text: &str, semantic: &[ScriptToken]) -> Vec<ScriptToken> {
    if text.len() > HIGHLIGHT_LIMIT {
        return Vec::new();
    }
    match lang {
        Lang::Gobo => highlight::gobo_tokens(text, semantic),
        Lang::Wesl => prism_studio_core::wesl_lang::tokens(text),
        Lang::Ron | Lang::Toml | Lang::Json | Lang::Markdown => {
            prism_studio_core::text_lang::tokens(lang, text)
        }
        Lang::Plain => Vec::new(),
    }
}

/// `tokens` of `old`, moved to where they are in `new`: what lies before the edit stays, what lies
/// after it moves by the change in length, what the edit touched is dropped.
pub fn shift_tokens(old: &str, tokens: &[ScriptToken], new: &str) -> Vec<ScriptToken> {
    if tokens.is_empty() {
        return Vec::new();
    }
    let (prefix, old_end, new_end) = diff_span(old, new);
    let delta = new_end as isize - old_end as isize;
    tokens
        .iter()
        .filter_map(|t| {
            if t.end <= prefix {
                Some(*t)
            } else if t.start >= old_end {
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

/// What changed between `old` and `new`: the common prefix's length, where the changed part ends
/// in `old` and where it ends in `new`.
pub fn diff_span(old: &str, new: &str) -> (usize, usize, usize) {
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
    (prefix, old.len() - suffix, new.len() - suffix)
}

/// A hash of anything, for the keys that say whether a layer must be built again.
pub(crate) fn render_hash<T: std::hash::Hash>(t: &T) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

/// What the editors keep, and what the observers queue for [`process`].
#[derive(Resource, Default)]
pub struct Editors {
    /// Per document.
    pub docs: HashMap<String, EditorState>,
    /// Input waiting for [`process`].
    pub queue: Vec<Input>,
    /// Popups, prompts and the answers they wait for.
    pub popup: popups::Popup,
    /// The editor view had the focus last frame (a rebuilt view takes it back).
    pub had_focus: Option<String>,
    /// The size the last drawn view had: a view built again is drawn at it in its first frame.
    pub view_size: Option<Vec2>,
}

/// Something the user did, queued by an observer.
#[derive(Clone, Debug)]
pub enum Input {
    /// A key pressed in the view of `rel`.
    Key(String, KeyEv),
    /// A button pressed in the view: the position in the view, the click count, the modifiers.
    Press(String, Vec2, u8, Mods),
    /// The pointer dragged with the primary button down.
    Drag(String, Vec2),
    /// The primary button was released.
    Release(String),
    /// The wheel or the trackpad.
    Scroll(String, Vec2),
    /// The pointer moved over the view.
    Hover(String, Vec2),
    /// The pointer left the view.
    Leave(String),
    /// A press in the gutter: the position in the gutter.
    Gutter(String, Vec2),
}

// ---- observers -------------------------------------------------------------------------------

fn mods_of(keys: &ButtonInput<Key>) -> Mods {
    let mac = cfg!(target_os = "macos");
    let (sup, ctrl) = (keys.pressed(Key::Super), keys.pressed(Key::Control));
    Mods {
        cmd: if mac { sup } else { ctrl },
        ctrl: if mac { ctrl } else { false },
        alt: keys.pressed(Key::Alt),
        shift: keys.pressed(Key::Shift),
    }
}

/// The view-local position of a window position, for the node with this computed size and transform.
fn local_of(window: Vec2, node: &ComputedNode, gt: &UiGlobalTransform) -> Vec2 {
    let inv = node.inverse_scale_factor();
    (window / inv.max(1e-6) - (gt.translation - node.size() * 0.5)) * inv
}

fn on_key(
    mut ev: On<FocusedInput<KeyboardInput>>,
    views: Query<&CodeView>,
    keys: Res<ButtonInput<Key>>,
    mut ed: ResMut<Editors>,
) {
    let Ok(v) = views.get(ev.focused_entity) else {
        return;
    };
    let kev = KeyEv {
        key: ev.input.logical_key.clone(),
        code: ev.input.key_code,
        text: ev.input.text.as_ref().map(|t| t.to_string()),
        mods: mods_of(&keys),
    };
    if command_of(&kev, cfg!(target_os = "macos")).is_none() {
        return;
    }
    // the editor takes the key (Tab does not move the focus out of it)
    ev.propagate(false);
    if ev.input.state == ButtonState::Pressed {
        ed.queue.push(Input::Key(v.rel.clone(), kev));
    }
}

fn on_press(
    mut ev: On<PointerPress>,
    views: Query<(&CodeView, &ComputedNode, &UiGlobalTransform)>,
    gutters: Query<(&CodeGutter, &ComputedNode, &UiGlobalTransform)>,
    keys: Res<ButtonInput<Key>>,
    mut ed: ResMut<Editors>,
    mut focus: ResMut<InputFocus>,
) {
    if ev.button != PointerButton::Primary {
        return;
    }
    if let Ok((v, node, gt)) = views.get(ev.entity) {
        ev.propagate(false);
        focus.set(ev.entity, FocusCause::Pressed);
        let local = local_of(ev.pointer.position, node, gt);
        ed.queue
            .push(Input::Press(v.rel.clone(), local, ev.count, mods_of(&keys)));
    } else if let Ok((g, node, gt)) = gutters.get(ev.entity) {
        ev.propagate(false);
        let local = local_of(ev.pointer.position, node, gt);
        ed.queue.push(Input::Gutter(g.rel.clone(), local));
    }
}

fn on_drag(
    mut ev: On<PointerDrag>,
    views: Query<(&CodeView, &ComputedNode, &UiGlobalTransform)>,
    mut ed: ResMut<Editors>,
) {
    if ev.button != PointerButton::Primary {
        return;
    }
    if let Ok((v, node, gt)) = views.get(ev.entity) {
        ev.propagate(false);
        let local = local_of(ev.pointer.position, node, gt);
        ed.queue.push(Input::Drag(v.rel.clone(), local));
    }
}

fn on_release(ev: On<PointerRelease>, views: Query<&CodeView>, mut ed: ResMut<Editors>) {
    if let Ok(v) = views.get(ev.entity) {
        ed.queue.push(Input::Release(v.rel.clone()));
    }
}

fn on_drag_end(ev: On<PointerDragEnd>, views: Query<&CodeView>, mut ed: ResMut<Editors>) {
    if let Ok(v) = views.get(ev.entity) {
        ed.queue.push(Input::Release(v.rel.clone()));
    }
}

fn on_scroll(
    mut ev: On<PointerScroll>,
    views: Query<&CodeView>,
    gutters: Query<&CodeGutter>,
    mut ed: ResMut<Editors>,
) {
    let rel = views
        .get(ev.entity)
        .map(|v| v.rel.clone())
        .or_else(|_| gutters.get(ev.entity).map(|g| g.rel.clone()));
    let Ok(rel) = rel else { return };
    ev.propagate(false);
    let k = match ev.unit {
        bevy::input::mouse::MouseScrollUnit::Line => LINE_PX * 3.0,
        bevy::input::mouse::MouseScrollUnit::Pixel => 1.0,
    };
    ed.queue.push(Input::Scroll(rel, Vec2::new(ev.x, ev.y) * k));
}

fn on_move(
    ev: On<PointerMove>,
    views: Query<(&CodeView, &ComputedNode, &UiGlobalTransform)>,
    mut ed: ResMut<Editors>,
) {
    if let Ok((v, node, gt)) = views.get(ev.entity) {
        let local = local_of(ev.pointer.position, node, gt);
        ed.queue.push(Input::Hover(v.rel.clone(), local));
    }
}

fn on_out(ev: On<PointerOut>, views: Query<&CodeView>, mut ed: ResMut<Editors>) {
    if let Ok(v) = views.get(ev.entity) {
        ed.queue.push(Input::Leave(v.rel.clone()));
    }
}

/// Registers the editor: its observers, its state, and the systems that run it every frame.
pub fn plugin(app: &mut App) {
    app.init_resource::<Editors>()
        .init_resource::<popups::Popup>()
        .add_observer(on_key)
        .add_observer(on_press)
        .add_observer(on_drag)
        .add_observer(on_release)
        .add_observer(on_drag_end)
        .add_observer(on_scroll)
        .add_observer(on_move)
        .add_observer(on_out);
    popups::plugin(app);
}

// ---- building --------------------------------------------------------------------------------

pub(crate) fn mono(theme: &PrismTheme) -> TextFont {
    let mut f = theme.text(TextRole::MonoSmall);
    f.font_size = bevy::text::FontSize::Px(FONT_PX);
    f
}

pub(crate) fn rgb(c: [u8; 3]) -> Color {
    Color::srgb_u8(c[0], c[1], c[2])
}

/// The editor of the active document, into `parent`.
pub fn build(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio, rel: &str) {
    if studio.session().and_then(|s| s.docs().get(rel)).is_none() {
        return;
    }
    let root = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                min_width: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            CodeRoot {
                rel: rel.to_string(),
            },
            ui::tid("studio.script"),
            ChildOf(parent),
        ))
        .id();
    c.spawn((
        Node {
            height: Val::Px(24.0),
            flex_shrink: 0.0,
            padding: UiRect::axes(Val::Px(12.0), Val::Px(0.0)),
            align_items: AlignItems::Center,
            column_gap: Val::Px(4.0),
            border: UiRect::bottom(Val::Px(1.0)),
            ..default()
        },
        BorderColor::all(theme.color(token::BORDER_SUBTLE)),
        Breadcrumb {
            rel: rel.to_string(),
        },
        ui::tid("studio.script.breadcrumb"),
        ChildOf(root),
    ));
    popups::build_find_bar(c, theme, root, rel);
    let body = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                min_width: Val::Px(0.0),
                ..default()
            },
            Body {
                rel: rel.to_string(),
            },
            BackgroundColor(rgb(highlight::BG)),
            ui::tid("studio.script.body"),
            ChildOf(root),
        ))
        .id();
    let gutter = c
        .spawn((
            Node {
                width: Val::Px(GUTTER_W),
                flex_shrink: 0.0,
                overflow: Overflow::clip(),
                border: UiRect::right(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(theme.color(token::BORDER_SUBTLE)),
            CodeGutter {
                rel: rel.to_string(),
            },
            ui::tid("studio.script.gutter"),
            ChildOf(body),
        ))
        .id();
    c.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Px(GUTTER_W),
            ..default()
        },
        GutterContent {
            rel: rel.to_string(),
        },
        inert(),
        ChildOf(gutter),
    ));
    let view = c
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_width: Val::Px(0.0),
                overflow: Overflow::clip(),
                ..default()
            },
            CodeView {
                rel: rel.to_string(),
            },
            TabIndex(0),
            bevy::picking::hover::Hovered::default(),
            EntityCursor::System(SystemCursorIcon::Text),
            ui::tid("studio.script.view"),
            ChildOf(body),
        ))
        .id();
    let content = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                ..default()
            },
            CodeContent {
                rel: rel.to_string(),
            },
            inert(),
            ChildOf(view),
        ))
        .id();
    c.spawn((
        Text::new(""),
        mono(theme),
        LineHeight::Px(LINE_PX),
        TextColor(rgb(highlight::color(TokenClass::Ident))),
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
        TextLayer {
            rel: rel.to_string(),
            rev: u64::MAX,
        },
        inert(),
        ui::tid("studio.script.text"),
        ChildOf(content),
    ));
    c.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            ..default()
        },
        DecorLayer {
            rel: rel.to_string(),
        },
        inert(),
        ui::tid("studio.script.decor"),
        ChildOf(content),
    ));
    for vertical in [true, false] {
        c.spawn((
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                border_radius: BorderRadius::all(Val::Px(3.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.16)),
            Thumb {
                rel: rel.to_string(),
                vertical,
            },
            inert(),
            ChildOf(view),
        ));
    }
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
        bevy::ui_widgets::ScrollArea,
        Diagnostics {
            rel: rel.to_string(),
        },
        ui::tid("studio.script.diagnostics"),
        ChildOf(root),
    ));
}

// ---- the frame -------------------------------------------------------------------------------

/// Every frame: the queued input, then the views follow the document and the analysis.
pub fn sync(world: &mut World) {
    process(world);
    popups::tick(world);
    render::sync(world);
    keep_focus(world);
}

/// A rebuilt view (the region is built again by a tab switch, an undo or a reload) takes the
/// focus back when the one that had it is gone.
fn keep_focus(world: &mut World) {
    let focus = world
        .resource::<InputFocus>()
        .get()
        .filter(|e| world.get_entity(*e).is_ok());
    let mut q = world.query::<(Entity, &CodeView)>();
    let views: Vec<(Entity, String)> = q.iter(world).map(|(e, v)| (e, v.rel.clone())).collect();
    let on_view = focus.and_then(|f| views.iter().find(|(e, _)| *e == f).map(|(_, r)| r.clone()));
    if let Some(rel) = on_view {
        world.resource_mut::<Editors>().had_focus = Some(rel);
        return;
    }
    let Some(rel) = world.resource::<Editors>().had_focus.clone() else {
        return;
    };
    // the focus went somewhere on purpose: a find or prompt field, another widget
    if focus.is_some() {
        world.resource_mut::<Editors>().had_focus = None;
        return;
    }
    if let Some((e, _)) = views.iter().find(|(_, r)| *r == rel) {
        world
            .resource_mut::<InputFocus>()
            .set(*e, FocusCause::Navigated);
    }
}

/// The state of `rel`, created from the document's text on first use, and brought up to the
/// document: a change the editor did not make (undo, redo, reload) moves the carets with it.
pub(crate) fn state<'a>(world: &'a mut World, rel: &str) -> Option<&'a mut EditorState> {
    let (text, rev, undone) = {
        let studio = world.resource::<Studio>();
        let doc = studio.session()?.docs().get(rel)?;
        (doc.text().to_string(), doc.revision(), studio.undone)
    };
    let lang = Lang::of(rel);
    let moved_under_us = world
        .resource::<Editors>()
        .docs
        .get(rel)
        .is_some_and(|st| st.rev != rev || st.text != text);
    if moved_under_us {
        // an undo, a redo or a reload: a completion list was made for the text before it
        world.resource_mut::<popups::Popup>().completion = None;
    }
    let ed = world.resource_mut::<Editors>().into_inner();
    let st = ed
        .docs
        .entry(rel.to_string())
        .or_insert_with(|| EditorState::new(&text, rev, lang));
    if st.rev != rev || st.text != text {
        // not our edit: map the selections across the difference
        let (prefix, old_end, new_end) = diff_span(&st.text, &text);
        let map = |o: usize| -> usize {
            if o <= prefix {
                o
            } else if o >= old_end {
                (o as isize + new_end as isize - old_end as isize) as usize
            } else {
                new_end
            }
        };
        for s in &mut st.sels {
            s.anchor = map(s.anchor).min(text.len());
            s.head = map(s.head).min(text.len());
            s.goal = None;
        }
        st.set_text(&text);
        st.rev = rev;
        st.reveal = st.undone != undone;
    }
    st.undone = undone;
    Some(st)
}

// ---- the public surface (checks, commands) ---------------------------------------------------

/// The byte offset of the primary caret of the editor of `rel`.
pub fn caret(world: &mut World, rel: &str) -> Option<usize> {
    state(world, rel).map(|s| s.primary().head)
}

/// Moves the caret of `rel` to `line`/`col` (1-based, columns in chars), scrolls it into view and
/// gives the editor the focus. Returns whether the editor exists.
pub fn goto(world: &mut World, rel: &str, line: usize, col: usize) -> bool {
    let mut q = world.query::<(Entity, &CodeView)>();
    let Some(view) = q.iter(world).find(|(_, v)| v.rel == rel).map(|(e, _)| e) else {
        return false;
    };
    let Some(st) = state(world, rel) else {
        return false;
    };
    let off = editor::offset_at(&st.text, line.saturating_sub(1), col.saturating_sub(1));
    st.sels = vec![Sel::caret(off)];
    st.reveal = true;
    st.moved = Instant::now();
    // a goto centres the line, as the old editor did
    let l = st.line_of(off);
    st.reveal_line(l);
    let row = st.row_of.get(l).copied().unwrap_or(0);
    st.scroll.y = (row.saturating_sub(6) as f32) * LINE_PX;
    world
        .resource_mut::<InputFocus>()
        .set(view, FocusCause::Navigated);
    true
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

// ---- input -----------------------------------------------------------------------------------

/// Applies the queued input.
fn process(world: &mut World) {
    let inputs = std::mem::take(&mut world.resource_mut::<Editors>().queue);
    for i in inputs {
        match i {
            Input::Key(rel, ev) => key(world, &rel, ev),
            Input::Press(rel, p, count, mods) => press(world, &rel, p, count, mods),
            Input::Drag(rel, p) => drag(world, &rel, p),
            Input::Release(rel) => {
                if let Some(st) = state(world, &rel) {
                    st.drag = None;
                }
            }
            Input::Scroll(rel, d) => scroll(world, &rel, d),
            Input::Hover(rel, p) => popups::hover(world, &rel, p),
            Input::Leave(_) => popups::hover_out(world),
            Input::Gutter(rel, p) => gutter_press(world, &rel, p),
        }
    }
}

fn scroll(world: &mut World, rel: &str, d: Vec2) {
    if let Some(st) = state(world, rel) {
        st.scroll.y -= d.y;
        st.scroll.x -= d.x;
        // the bounds are applied when the view size is known (render)
    }
    popups::hover_out(world);
}

fn press(world: &mut World, rel: &str, p: Vec2, count: u8, mods: Mods) {
    popups::close_transient(world);
    let Some(st) = state(world, rel) else { return };
    let at = st.offset_at_px(p + st.scroll);
    let text = st.text.clone();
    st.moved = Instant::now();
    st.reveal = false;
    if mods.cmd && !mods.alt && !mods.shift {
        st.sels = vec![Sel::caret(at)];
        popups::goto_definition(world, rel, at);
        return;
    }
    if count >= 3 {
        let s = editor::select_line(&text, at);
        st.drag = Some(Drag {
            anchor: s.anchor,
            count: 3,
            unit: (s.start(), s.end()),
        });
        replace_primary(st, s, false);
    } else if count == 2 {
        let s = editor::select_word(&text, at);
        st.drag = Some(Drag {
            anchor: s.anchor,
            count: 2,
            unit: (s.start(), s.end()),
        });
        replace_primary(st, s, mods.alt);
    } else if mods.shift {
        let anchor = st.primary().anchor;
        let n = st.sels.len();
        st.sels[n - 1] = Sel::range(anchor, at);
        st.drag = Some(Drag {
            anchor,
            count: 1,
            unit: (at, at),
        });
    } else {
        replace_primary(st, Sel::caret(at), mods.alt);
        st.drag = Some(Drag {
            anchor: at,
            count: 1,
            unit: (at, at),
        });
    }
    end_gesture(world, rel);
}

/// Replaces the primary selection by `s`, or adds it as another when `add`.
fn replace_primary(st: &mut EditorState, s: Sel, add: bool) {
    if add {
        st.sels.push(s);
        st.sels = editor::normalize(std::mem::take(&mut st.sels));
    } else {
        st.sels = vec![s];
    }
}

fn drag(world: &mut World, rel: &str, p: Vec2) {
    let Some(st) = state(world, rel) else { return };
    let Some(d) = st.drag.clone() else { return };
    let at = st.offset_at_px(p + st.scroll);
    let text = st.text.clone();
    let head = match d.count {
        2 => {
            let w = editor::select_word(&text, at);
            if at < d.unit.0 { w.start() } else { w.end() }
        }
        3 => {
            let l = editor::select_line(&text, at);
            if at < d.unit.0 { l.start() } else { l.end() }
        }
        _ => at,
    };
    let anchor = match d.count {
        2 | 3 if head < d.unit.0 => d.unit.1,
        2 | 3 => d.unit.0,
        _ => d.anchor,
    };
    let n = st.sels.len();
    st.sels[n - 1] = Sel::range(anchor, head);
    st.moved = Instant::now();
    // the view scrolls while the pointer is outside it (render clamps)
    let view_h = world_view_height(world, rel);
    if let Some(st) = state(world, rel) {
        if p.y < 0.0 {
            st.scroll.y += p.y * 0.5;
        } else if p.y > view_h {
            st.scroll.y += (p.y - view_h) * 0.5;
        }
    }
}

fn world_view_height(world: &mut World, rel: &str) -> f32 {
    let mut q = world.query::<(&CodeView, &ComputedNode)>();
    q.iter(world)
        .find(|(v, _)| v.rel == rel)
        .map_or(400.0, |(_, n)| n.size().y * n.inverse_scale_factor())
}

fn gutter_press(world: &mut World, rel: &str, p: Vec2) {
    let Some(st) = state(world, rel) else { return };
    let row = (((p.y + st.scroll.y - PAD_Y) / LINE_PX).floor().max(0.0)) as usize;
    let Some(&line) = st.rows.get(row) else {
        return;
    };
    if p.x >= GUTTER_W - 20.0 {
        // the fold marker
        if let Some(f) = st.folds.iter().find(|f| f.start == line) {
            let start = f.start;
            if !st.folded.remove(&start) {
                st.folded.insert(start);
                // a caret inside the block moves to its header
                for s in &mut st.sels {
                    let l = editor::line_of(&st.text, s.head);
                    if l > f.start && l < f.end {
                        *s = Sel::caret(editor::line_end(&st.text, st.starts[f.start]));
                    }
                }
            }
            st.relayout();
        }
    } else {
        let command =
            crate::commands::StudioCommand::Debug(crate::debug_ui::DebugCmd::ToggleBreakpoint {
                rel: rel.to_string(),
                line: (line + 1) as u32,
            });
        world.write_message(command);
    }
}

fn end_gesture(world: &mut World, rel: &str) {
    if let Some(doc) = world
        .resource_mut::<Studio>()
        .session
        .as_mut()
        .and_then(|s| s.docs_mut().get_mut(rel))
    {
        doc.end_gesture();
    }
}

/// How an edit enters the document's history.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Typed: the keystrokes between two other actions are one undo step.
    Typing,
    /// Its own step, with this label.
    Step(&'static str),
}

/// Gives the document the text of `out` and the editor its selections. `false` when the document
/// refused (it is read-only).
fn commit(world: &mut World, rel: &str, out: Outcome, kind: Kind) -> bool {
    let ok = {
        let mut studio = world.resource_mut::<Studio>();
        let Some(doc) = studio
            .session
            .as_mut()
            .and_then(|s| s.docs_mut().get_mut(rel))
        else {
            return false;
        };
        if doc.read_only().is_some() {
            return false;
        }
        let r = match kind {
            Kind::Typing => doc.type_text(&out.text),
            Kind::Step(l) => doc.replace_text(&out.text, l),
        };
        match r {
            Ok(()) => {
                let rev = doc.revision();
                studio.revs.bar += 1;
                Some(rev)
            }
            Err(e) => {
                warn!("edit refused: {e}");
                None
            }
        }
    };
    let Some(rev) = ok else { return false };
    // the worker has the text before any question about it: the frame's sync would be too late
    let sent = world.resource::<Studio>().session().and_then(|s| {
        let d = s.docs().get(rel)?;
        Some((s.project().root().join(rel), d.text().to_string()))
    });
    if let Some((file, text)) = sent
        && let Some(mut rt) = world.get_non_send_mut::<crate::scripts::ScriptRuntime>()
    {
        rt.push_text(rel, file, &text, rev);
    }
    let undone = world.resource::<Studio>().undone;
    let analysis_current = world
        .resource::<Studio>()
        .scripts
        .revs
        .get(rel)
        .is_some_and(|r| *r == rev);
    let _ = analysis_current;
    if let Some(st) = world.resource_mut::<Editors>().docs.get_mut(rel) {
        st.set_text(&out.text);
        st.sels = out.sels;
        st.rev = rev;
        st.undone = undone;
        st.reveal = true;
        st.moved = Instant::now();
        let caret = st.primary().head;
        let line = st.line_of(caret);
        st.reveal_line(line);
    }
    true
}

/// Runs `f` on the text and selections of `rel` and commits what it made.
fn edit(
    world: &mut World,
    rel: &str,
    kind: Kind,
    f: impl FnOnce(&str, &[Sel], Lang) -> Option<Outcome>,
) -> bool {
    let Some(st) = state(world, rel) else {
        return false;
    };
    let (text, sels, lang) = (st.text.clone(), st.sels.clone(), st.lang);
    match f(&text, &sels, lang) {
        Some(out) => commit(world, rel, out, kind),
        None => false,
    }
}

fn set_sels(world: &mut World, rel: &str, sels: Vec<Sel>) {
    end_gesture(world, rel);
    if let Some(st) = state(world, rel) {
        st.sels = sels;
        st.reveal = true;
        st.moved = Instant::now();
        let caret = st.primary().head;
        let line = st.line_of(caret);
        st.reveal_line(line);
    }
}

fn clipboard_text(world: &mut World) -> Option<String> {
    let mut clip = world.get_resource_mut::<bevy::clipboard::Clipboard>()?;
    clip.fetch_text().poll_result()?.ok()
}

fn set_clipboard(world: &mut World, text: &str) {
    if let Some(mut clip) = world.get_resource_mut::<bevy::clipboard::Clipboard>()
        && let Err(e) = clip.set_text(text.to_string())
    {
        warn!("the clipboard refused the text: {e:?}");
    }
}

fn key(world: &mut World, rel: &str, ev: KeyEv) {
    let Some(cmd) = command_of(&ev, cfg!(target_os = "macos")) else {
        return;
    };
    state(world, rel);
    if popups::on_cmd(world, rel, &cmd) {
        return;
    }
    run(world, rel, cmd);
}

/// Does `cmd` in the editor of `rel`.
pub(crate) fn run(world: &mut World, rel: &str, cmd: Cmd) {
    let typed_char = match &cmd {
        Cmd::Type(s) => Some(s.clone()),
        _ => None,
    };
    let changed = match cmd {
        Cmd::Type(s) => edit(world, rel, Kind::Typing, |t, sels, lang| {
            editor::type_text(t, sels, &s, lang)
        }),
        Cmd::Enter => edit(world, rel, Kind::Typing, |t, sels, lang| {
            editor::newline(t, sels, lang)
        }),
        Cmd::Tab => edit(world, rel, Kind::Typing, |t, sels, _| editor::tab(t, sels)),
        Cmd::BackTab | Cmd::Outdent => edit(world, rel, Kind::Step("Outdent"), |t, sels, _| {
            editor::outdent(t, sels)
        }),
        Cmd::Indent => edit(world, rel, Kind::Step("Indent"), |t, sels, _| {
            editor::indent(t, sels)
        }),
        Cmd::Backspace => edit(world, rel, Kind::Typing, |t, sels, _| {
            editor::backspace(t, sels)
        }),
        Cmd::BackspaceWord => edit(world, rel, Kind::Typing, |t, sels, _| {
            editor::delete_word_back(t, sels)
        }),
        Cmd::BackspaceLine => edit(world, rel, Kind::Step("Delete"), |t, sels, _| {
            editor::delete_to_line_start(t, sels)
        }),
        Cmd::Delete => edit(world, rel, Kind::Typing, |t, sels, _| {
            editor::delete_forward(t, sels)
        }),
        Cmd::DeleteLines => edit(world, rel, Kind::Step("Delete line"), |t, sels, _| {
            editor::delete_lines(t, sels)
        }),
        Cmd::Comment => edit(world, rel, Kind::Step("Toggle comment"), |t, sels, lang| {
            editor::toggle_comment(t, sels, lang)
        }),
        Cmd::MoveLines(up) => edit(world, rel, Kind::Step("Move lines"), |t, sels, _| {
            editor::move_lines(t, sels, up)
        }),
        Cmd::Duplicate => edit(world, rel, Kind::Step("Duplicate lines"), |t, sels, _| {
            editor::duplicate_lines(t, sels)
        }),
        Cmd::Cut => {
            let Some(st) = state(world, rel) else { return };
            let (text, sels) = (st.text.clone(), st.sels.clone());
            let (clip, out) = editor::cut(&text, &sels);
            set_clipboard(world, &clip);
            match out {
                Some(out) => commit(world, rel, out, Kind::Step("Cut")),
                None => false,
            }
        }
        Cmd::Copy => {
            let Some(st) = state(world, rel) else { return };
            let (clip, _) = editor::copy_text(&st.text, &st.sels);
            set_clipboard(world, &clip);
            false
        }
        Cmd::Paste => {
            let Some(clip) = clipboard_text(world) else {
                return;
            };
            edit(world, rel, Kind::Step("Paste"), |t, sels, lang| {
                editor::type_text(t, sels, &clip, lang)
            })
        }
        Cmd::Move(m, extend) => {
            let Some(st) = state(world, rel) else { return };
            let sels = editor::motion(&st.text, &st.sels, m, extend);
            set_sels(world, rel, sels);
            false
        }
        Cmd::Page(dir, extend) => {
            let rows = (world_view_height(world, rel) / LINE_PX).floor().max(1.0) as usize - 1;
            let Some(st) = state(world, rel) else { return };
            let m = if dir < 0 {
                Motion::Up(rows)
            } else {
                Motion::Down(rows)
            };
            let sels = editor::motion(&st.text, &st.sels, m, extend);
            st.scroll.y += dir as f32 * rows as f32 * LINE_PX;
            set_sels(world, rel, sels);
            false
        }
        Cmd::SelectAll => {
            let Some(st) = state(world, rel) else { return };
            let n = st.text.len();
            set_sels(world, rel, vec![Sel::range(0, n)]);
            false
        }
        Cmd::AddNext => {
            let Some(st) = state(world, rel) else { return };
            if let Some(v) = editor::add_next_occurrence(&st.text, &st.sels) {
                set_sels(world, rel, v);
            }
            false
        }
        Cmd::SelectOccurrences => {
            let Some(st) = state(world, rel) else { return };
            if let Some(v) = editor::select_all_occurrences(&st.text, &st.sels) {
                set_sels(world, rel, v);
            }
            false
        }
        Cmd::Fold | Cmd::Unfold => {
            fold(world, rel, cmd == Cmd::Fold);
            false
        }
        Cmd::Escape => {
            if !popups::escape(world, rel) {
                let Some(st) = state(world, rel) else { return };
                if st.sels.len() > 1 {
                    let p = st.primary();
                    set_sels(world, rel, vec![p]);
                } else if !st.primary().is_empty() {
                    let h = st.primary().head;
                    set_sels(world, rel, vec![Sel::caret(h)]);
                }
            }
            false
        }
        other => {
            popups::run(world, rel, other);
            false
        }
    };
    if changed {
        popups::after_edit(world, rel, typed_char.as_deref());
    } else if let Some(t) = typed_char {
        let _ = t;
    }
}

fn fold(world: &mut World, rel: &str, fold: bool) {
    let Some(st) = state(world, rel) else { return };
    let line = st.line_of(st.primary().head);
    if fold {
        // the innermost block that holds the line and is not folded yet
        let best = st
            .folds
            .iter()
            .filter(|f| f.start <= line && line < f.end && !st.folded.contains(&f.start))
            .max_by_key(|f| f.start)
            .copied();
        if let Some(f) = best {
            st.folded.insert(f.start);
            st.relayout();
            let end = editor::line_end(&st.text, st.starts[f.start]);
            st.sels = vec![Sel::caret(end)];
        }
    } else {
        let at = st
            .folds
            .iter()
            .filter(|f| st.folded.contains(&f.start) && f.start <= line && line < f.end)
            .map(|f| f.start)
            .max();
        if let Some(s) = at {
            st.folded.remove(&s);
            st.relayout();
        }
    }
}

/// Where the name at the caret of `rel` is declared: asks the worker (the answer goes there).
pub fn definition(world: &mut World, rel: &str) -> Option<()> {
    let at = caret(world, rel)?;
    popups::goto_definition(world, rel, at);
    Some(())
}

/// What the scripted checks use: the editor driven without a window's input.
pub mod testing {
    use super::*;

    /// The view of the editor on screen.
    pub fn view(w: &mut World) -> Option<Entity> {
        w.query::<(Entity, &CodeView)>()
            .iter(w)
            .next()
            .map(|(e, _)| e)
    }

    /// The document of the editor on screen.
    pub fn rel(w: &mut World) -> Option<String> {
        w.query::<&CodeView>().iter(w).next().map(|v| v.rel.clone())
    }

    /// Replaces the whole text as typing does (one paste over a select-all).
    pub fn set_text(w: &mut World, rel: &str, text: &str) {
        run(w, rel, Cmd::SelectAll);
        run(w, rel, Cmd::Type(text.to_string()));
    }

    /// Puts the caret at byte `at`.
    pub fn set_caret(w: &mut World, rel: &str, at: usize) {
        if let Some(st) = state(w, rel) {
            st.sels = vec![Sel::caret(at)];
            st.reveal = true;
        }
    }

    /// The selections of the editor, as `(anchor, head)`.
    pub fn sels(w: &mut World, rel: &str) -> Vec<(usize, usize)> {
        state(w, rel)
            .map(|s| s.sels.iter().map(|s| (s.anchor, s.head)).collect())
            .unwrap_or_default()
    }

    /// The text the editor shows.
    pub fn text(w: &mut World, rel: &str) -> String {
        state(w, rel).map(|s| s.text.clone()).unwrap_or_default()
    }

    /// The coloured runs of the text layer.
    pub fn spans(w: &mut World) -> Vec<(String, Color)> {
        let Some(l) = w
            .query::<(Entity, &TextLayer)>()
            .iter(w)
            .next()
            .map(|(e, _)| e)
        else {
            return Vec::new();
        };
        let kids: Vec<Entity> = w
            .get::<Children>(l)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        kids.into_iter()
            .filter_map(|k| Some((w.get::<TextSpan>(k)?.0.clone(), w.get::<TextColor>(k)?.0)))
            .collect()
    }

    /// The text layer's entity.
    pub fn text_layer(w: &mut World) -> Option<Entity> {
        w.query::<(Entity, &TextLayer)>()
            .iter(w)
            .next()
            .map(|(e, _)| e)
    }

    /// How many underlines the editor draws.
    pub fn squiggles(w: &mut World) -> usize {
        w.query::<&SquiggleRect>().iter(w).count()
    }

    /// Gives the editor of `rel` the focus.
    pub fn focus(w: &mut World) {
        if let Some(v) = view(w) {
            w.resource_mut::<InputFocus>().set(v, FocusCause::Navigated);
        }
    }

    /// Types `s` as the keyboard does (auto-close, indent and the completion triggers follow).
    pub fn type_text(w: &mut World, rel: &str, s: &str) {
        for c in s.chars() {
            run(w, rel, Cmd::Type(c.to_string()));
        }
    }

    /// Enter, as the key does it (the new line is indented).
    pub fn enter(w: &mut World, rel: &str) {
        run(w, rel, Cmd::Enter);
    }

    /// Selects `anchor..head`.
    pub fn set_sel(w: &mut World, rel: &str, anchor: usize, head: usize) {
        if let Some(st) = state(w, rel) {
            st.sels = vec![Sel {
                anchor,
                head,
                goal: None,
            }];
        }
    }

    /// A click on the fold chevron of 1-based `line`.
    pub fn click_fold(w: &mut World, rel: &str, line: usize) -> bool {
        let Some(st) = state(w, rel) else {
            return false;
        };
        let Some(row) = st.rows.iter().position(|&l| l + 1 == line) else {
            return false;
        };
        let y = PAD_Y + row as f32 * LINE_PX + LINE_PX * 0.5 - st.scroll.y;
        w.resource_mut::<Editors>().queue.push(Input::Gutter(
            rel.to_string(),
            Vec2::new(GUTTER_W - 10.0, y),
        ));
        true
    }

    /// The clipboard's text, when it has any.
    pub fn clipboard(w: &mut World) -> Option<String> {
        clipboard_text(w)
    }

    /// Puts `text` on the clipboard.
    pub fn set_clipboard_text(w: &mut World, text: &str) {
        set_clipboard(w, text);
    }

    /// How many caret rectangles are drawn.
    pub fn carets(w: &mut World) -> usize {
        w.query::<&CaretRect>().iter(w).count()
    }

    /// How many rectangles the decoration layer holds (selection, hits, brackets, squiggles, carets).
    pub fn decor_rects(w: &mut World) -> usize {
        let Some(l) = w
            .query::<(Entity, &DecorLayer)>()
            .iter(w)
            .next()
            .map(|(e, _)| e)
        else {
            return 0;
        };
        w.get::<Children>(l).map_or(0, |c| c.len())
    }

    /// The signature help shown: its label and the active parameter.
    pub fn signature(w: &World) -> Option<(String, usize)> {
        w.resource::<popups::Popup>()
            .sig
            .as_ref()
            .map(|s| (s.sig.label.clone(), s.sig.active))
    }

    /// Where byte `off` is, in the view's coordinates (the pointer position that hits it).
    pub fn local_of(w: &mut World, rel: &str, off: usize) -> Vec2 {
        let Some(st) = state(w, rel) else {
            return Vec2::ZERO;
        };
        let line = st.line_of(off);
        let row = st.row_of.get(line).copied().unwrap_or(0);
        let (_, vcol) = st.line_vcol(off);
        Vec2::new(
            PAD_X + vcol as f32 * ADV + ADV * 0.5 - st.scroll.x,
            PAD_Y + row as f32 * LINE_PX + LINE_PX * 0.5 - st.scroll.y,
        )
    }

    /// A press with the modifiers held, on byte `off`, as the pointer sends it.
    pub fn click(w: &mut World, rel: &str, off: usize, cmd: bool, alt: bool, count: u8) {
        let at = local_of(w, rel, off);
        let mods = Mods {
            cmd,
            alt,
            ..Mods::default()
        };
        let mut ed = w.resource_mut::<Editors>();
        ed.queue
            .push(Input::Press(rel.to_string(), at, count, mods));
        ed.queue.push(Input::Release(rel.to_string()));
    }

    /// The pointer rests on byte `off` (the tooltip comes after the pause).
    pub fn hover(w: &mut World, rel: &str, off: usize) {
        let at = local_of(w, rel, off);
        w.resource_mut::<Editors>()
            .queue
            .push(Input::Hover(rel.to_string(), at));
    }

    /// A wheel scroll, in px.
    pub fn scroll_by(w: &mut World, rel: &str, dy: f32) {
        w.resource_mut::<Editors>()
            .queue
            .push(Input::Scroll(rel.to_string(), Vec2::new(0.0, dy)));
    }

    /// The completion list: the labels shown, the selected row, its kind and its documentation.
    pub fn completion(w: &World) -> Option<(Vec<String>, usize, String, String)> {
        let c = w.resource::<popups::Popup>().completion.as_ref()?;
        let sel = c.shown.get(c.sel).map(|(i, _)| &c.items[*i]);
        Some((
            c.shown
                .iter()
                .map(|(i, _)| c.items[*i].label.clone())
                .collect(),
            c.sel,
            sel.map_or(String::new(), |i| format!("{:?}", i.kind)),
            sel.map_or(String::new(), |i| i.doc.clone()),
        ))
    }

    /// The kinds of everything the completion offered, before the typed prefix filtered it.
    pub fn completion_kinds(w: &World) -> Vec<(String, String, usize)> {
        w.resource::<popups::Popup>()
            .completion
            .as_ref()
            .map(|c| {
                c.items
                    .iter()
                    .map(|i| (i.label.clone(), format!("{:?}", i.kind), i.doc.len()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The titles of the quick fix menu.
    pub fn menu(w: &World) -> Vec<String> {
        w.resource::<popups::Popup>()
            .menu
            .as_ref()
            .map(|m| m.actions.iter().map(|a| a.title.clone()).collect())
            .unwrap_or_default()
    }

    /// An open prompt: its kind, the rows shown (label, detail) and the note.
    pub type PromptView = (String, Vec<(String, String)>, String);

    /// The prompt open.
    pub fn prompt(w: &World) -> Option<PromptView> {
        let p = w.resource::<popups::Popup>().prompt.as_ref()?;
        Some((
            format!("{:?}", p.kind),
            p.shown
                .iter()
                .map(|(i, _)| (p.items[*i].label.clone(), p.items[*i].detail.clone()))
                .collect(),
            p.note.clone(),
        ))
    }

    /// Types into the prompt's field.
    pub fn set_prompt(w: &mut World, text: &str) {
        popups::set_prompt_text(w, text);
    }

    /// Types into the find bar's query (or the replace field).
    pub fn set_find(w: &mut World, rel: &str, replace: bool, text: &str) {
        popups::set_find_text(w, rel, replace, text);
    }

    /// Clicks a find bar toggle: `regex`, `case` or `word`.
    pub fn find_toggle(w: &mut World, rel: &str, which: &str) {
        let act = match which {
            "regex" => popups::FindAct::Regex,
            "case" => popups::FindAct::Case,
            _ => popups::FindAct::Word,
        };
        w.resource_mut::<popups::Popup>()
            .fclicks
            .push((rel.to_string(), act));
    }

    /// The find state: `(regex, case, word, error)`.
    pub fn find_flags(w: &mut World, rel: &str) -> (bool, bool, bool, Option<String>) {
        state(w, rel).map_or((false, false, false, None), |s| {
            (s.find.regex, s.find.case, s.find.word, s.find.err.clone())
        })
    }

    /// The breadcrumb: the symbols around the caret.
    pub fn crumbs(w: &mut World, rel: &str) -> Vec<String> {
        state(w, rel).map(|s| popups::crumbs(s)).unwrap_or_default()
    }

    /// The outline symbols the worker answered: `(name, line)`.
    pub fn symbols(w: &mut World, rel: &str) -> Vec<(String, usize)> {
        state(w, rel)
            .map(|s| s.symbols.iter().map(|y| (y.name.clone(), y.line)).collect())
            .unwrap_or_default()
    }

    /// How many fold chevrons the gutter could show.
    pub fn fold_count(w: &mut World, rel: &str) -> usize {
        state(w, rel).map_or(0, |s| s.folds.len())
    }

    /// The colour of the layer's run that shows byte `off` of the document (tabs are shown as
    /// spaces up to the next stop of four, and the layer holds the visible rows only).
    pub fn colour_at(w: &mut World, off: usize) -> Option<Color> {
        let layer: String = spans(w).into_iter().map(|(t, _)| t).collect();
        let runs = spans(w);
        let rel = rel(w)?;
        let text = state(w, &rel)?.text.clone();
        let expand = |s: &str| -> String {
            let mut out = String::new();
            let mut col = 0usize;
            for c in s.chars() {
                match c {
                    '\n' => {
                        out.push(c);
                        col = 0;
                    }
                    '\t' => {
                        let n = 4 - col % 4;
                        out.push_str(&" ".repeat(n));
                        col += n;
                    }
                    _ => {
                        out.push(c);
                        col += 1;
                    }
                }
            }
            out
        };
        let ex = expand(&text);
        let probe: String = layer.chars().take(60).collect();
        let base = ex.find(&probe)?;
        let target = expand(&text[..off.min(text.len())])
            .len()
            .checked_sub(base)?;
        let mut at = 0usize;
        for (t, c) in runs {
            if target < at + t.len() {
                return Some(c);
            }
            at += t.len();
        }
        None
    }

    /// The whole text of the layer's runs.
    pub fn layer_text(w: &mut World) -> String {
        spans(w).into_iter().map(|(t, _)| t).collect()
    }

    /// The current analysis of `rel` is of the document's text.
    pub fn analysed(w: &mut World, rel: &str) -> bool {
        state(w, rel).is_some_and(|s| s.current)
    }

    /// The diagnostics of `rel`: `(line, severity name, message)`.
    pub fn diags(w: &mut World, rel: &str) -> Vec<(usize, String, String)> {
        state(w, rel)
            .map(|s| {
                s.diags
                    .iter()
                    .map(|d| (d.line, format!("{:?}", d.severity), d.message.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// A click in the gutter on 1-based `line`, as the pointer sends it: a breakpoint toggles.
    /// False when the line is not on screen.
    pub fn click_gutter(w: &mut World, rel: &str, line: u32) -> bool {
        let Some(st) = state(w, rel) else {
            return false;
        };
        let Some(row) = st.rows.iter().position(|&l| l + 1 == line as usize) else {
            return false;
        };
        let y = PAD_Y + row as f32 * LINE_PX + LINE_PX * 0.5 - st.scroll.y;
        w.resource_mut::<Editors>()
            .queue
            .push(Input::Gutter(rel.to_string(), Vec2::new(8.0, y)));
        true
    }

    /// The line (1-based) the gutter marks as stopped.
    pub fn stopped_line(w: &mut World) -> Option<u32> {
        w.query::<&StoppedBand>().iter(w).next().map(|b| b.0)
    }

    /// How many breakpoint dots the gutter shows.
    pub fn breakpoint_dots(w: &mut World) -> usize {
        w.query::<&BreakDot>().iter(w).count()
    }

    /// The lines of the diagnostic marks in the gutter.
    pub fn gutter_marks(w: &mut World) -> Vec<usize> {
        w.query::<&GutterMark>().iter(w).map(|m| m.0).collect()
    }

    /// The view's size in px.
    pub fn view_size(w: &mut World) -> Vec2 {
        let Some(v) = view(w) else { return Vec2::ZERO };
        w.get::<ComputedNode>(v)
            .map(|n| n.size() * n.inverse_scale_factor())
            .unwrap_or_default()
    }

    /// The scroll of the editor, px.
    pub fn scroll(w: &mut World, rel: &str) -> Vec2 {
        state(w, rel).map(|s| s.scroll).unwrap_or_default()
    }

    /// The state of the find bar: `(open, query, hits, current)`.
    pub fn find(w: &mut World, rel: &str) -> (bool, String, usize, Option<usize>) {
        state(w, rel).map_or((false, String::new(), 0, None), |s| {
            (
                s.find.open,
                s.find.query.clone(),
                s.find.hits.len(),
                s.find.cur,
            )
        })
    }

    /// The folded start lines.
    pub fn folded(w: &mut World, rel: &str) -> Vec<usize> {
        state(w, rel)
            .map(|s| s.folded.iter().copied().collect())
            .unwrap_or_default()
    }

    /// The number of rows the editor shows.
    pub fn rows(w: &mut World, rel: &str) -> usize {
        state(w, rel).map_or(0, |s| s.rows.len())
    }

    /// The popups: `(completion rows, tip, signature, menu rows, prompt kind)`.
    pub fn popups(
        w: &World,
    ) -> (
        Vec<String>,
        Option<String>,
        Option<String>,
        usize,
        Option<String>,
    ) {
        let p = w.resource::<popups::Popup>();
        (
            p.completion
                .as_ref()
                .map(|c| {
                    c.shown
                        .iter()
                        .map(|(i, _)| c.items[*i].label.clone())
                        .collect()
                })
                .unwrap_or_default(),
            p.tip.as_ref().map(|t| t.text.clone()),
            p.sig.as_ref().map(|s| s.sig.label.clone()),
            p.menu.as_ref().map_or(0, |m| m.actions.len()),
            p.prompt.as_ref().map(|p| format!("{:?}", p.kind)),
        )
    }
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
        let old = "let a = 1";
        let toks = [tok(0, 3), tok(8, 9)];
        assert_eq!(
            shift_tokens(old, &toks, "let ab = 1"),
            [tok(0, 3), tok(9, 10)]
        );
        assert_eq!(shift_tokens(old, &toks, "lext a = 1"), [tok(9, 10)]);
        assert_eq!(
            shift_tokens("let ab = 1", &[tok(0, 3), tok(9, 10)], "let a = 1"),
            [tok(0, 3), tok(8, 9)]
        );
        assert_eq!(shift_tokens("é = 1", &[tok(5, 6)], "éé = 1"), [tok(7, 8)]);
    }

    #[test]
    fn columns_count_tabs_as_stops() {
        assert_eq!(vcol_of("\tx", 1), 4);
        assert_eq!(vcol_of("  \tx", 3), 4);
        assert_eq!(vcol_of("ab", 2), 2);
        assert_eq!(byte_of_vcol("\tx", 4), 1);
        assert_eq!(byte_of_vcol("\tx", 2), 1);
        assert_eq!(byte_of_vcol("\tx", 1), 0);
        assert_eq!(byte_of_vcol("abc", 99), 3);
        assert_eq!(byte_of_vcol("abc", 1), 1);
    }

    #[test]
    fn rows_skip_folded_lines() {
        let text = "fn f() {\n  a\n  b\n}\nlet x = 1\n";
        let mut s = EditorState::new(text, 1, Lang::Gobo);
        assert_eq!(s.rows, [0, 1, 2, 3, 4, 5]);
        s.folded.insert(0);
        s.relayout();
        assert_eq!(s.rows, [0, 3, 4, 5]);
        assert_eq!(s.row_of[1], 0);
        assert_eq!(s.row_of[3], 1);
    }
}
