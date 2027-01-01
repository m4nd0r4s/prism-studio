//! Drawing the code editor: the text window, the rectangles, the gutter, the breadcrumb, the
//! diagnostics list. Everything is rebuilt only when what it shows changed (a key per layer).

use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};

use bevy::input_focus::InputFocus;
use bevy::text::LineHeight;
use bevy::ui::ComputedNode;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::common::inert;
use prism_studio_core::editor::{self, Lang};
use prism_studio_core::highlight;
use prism_studio_core::script::{ScriptDiag, Sev, TokenClass};

use super::*;
use crate::commands::StudioCommand;

/// A view whose layers were drawn once.
#[derive(Component)]
struct Drawn;

/// What a layer was built from (a hash), kept on the layer.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Built(pub u64);

const SELECTION: Color = Color::srgba(0.42, 0.5, 1.0, 0.34);
const LINE_HI: Color = Color::srgba(1.0, 1.0, 1.0, 0.04);
const HIT: Color = Color::srgba(1.0, 0.78, 0.2, 0.26);
const HIT_CUR: Color = Color::srgba(1.0, 0.78, 0.2, 0.6);
const BRACKET: Color = Color::srgba(0.5, 0.8, 1.0, 0.30);

fn hash_of(f: impl FnOnce(&mut std::collections::hash_map::DefaultHasher)) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    f(&mut h);
    h.finish()
}

fn sev_color(theme: &PrismTheme, s: Sev) -> Color {
    theme.color(match s {
        Sev::Error => token::STATUS_ERROR,
        Sev::Warning => token::STATUS_WARNING,
    })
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

fn find_entity<C: Component>(world: &mut World, pick: impl Fn(&C) -> bool) -> Option<Entity> {
    let mut q = world.query::<(Entity, &C)>();
    q.iter(world).find(|(_, c)| pick(c)).map(|(e, _)| e)
}

/// Every frame, for every editor on screen.
pub fn sync(world: &mut World) {
    let mut q = world.query::<&CodeRoot>();
    let rels: Vec<String> = q.iter(world).map(|r| r.rel.clone()).collect();
    for rel in rels {
        sync_one(world, &rel);
    }
}

fn sync_one(world: &mut World, rel: &str) {
    let Some(view) = find_entity::<CodeView>(world, |v| v.rel == rel) else {
        return;
    };
    let laid_out = world
        .get::<ComputedNode>(view)
        .map(|n| n.size() * n.inverse_scale_factor())
        .filter(|s| s.x >= 8.0 && s.y >= 8.0);
    // a view built again (a save, a stop of the debugger) has no size in its first frame: it is
    // drawn at the size of the one it replaces, or the text would be gone for that frame
    let first = !world.entity(view).contains::<Drawn>();
    let last = world.resource::<Editors>().view_size;
    let Some(size) = laid_out.or(last.filter(|_| first)) else {
        return;
    };
    if first {
        world.entity_mut(view).insert(Drawn);
    }
    if last != Some(size) {
        world.resource_mut::<Editors>().view_size = Some(size);
    }
    // the analysis: diagnostics, tokens, the status line
    take_analysis(world, rel);
    let focused = world.resource::<InputFocus>().get() == Some(view);
    let theme = world.resource::<PrismTheme>().clone();
    let (abs_marks, breaks, stopped, marks) = {
        let studio = world.resource::<Studio>();
        let abs = studio.debug_path(rel).unwrap_or_default();
        let (b, h) = crate::debug_ui::gutter_marks(&studio.debug, &abs);
        (abs.clone(), b, h, studio.debug.marks(&abs))
    };
    let _ = abs_marks;
    let Some(st) = state(world, rel) else { return };
    // the scroll: reveal the caret, then keep inside the content
    let content = st.content_size();
    if st.reveal {
        let (line, vcol) = st.line_vcol(st.primary().head);
        let row = st.row_of.get(line).copied().unwrap_or(0);
        let y = PAD_Y + row as f32 * LINE_PX;
        let x = PAD_X + vcol as f32 * ADV;
        if y < st.scroll.y {
            st.scroll.y = y - LINE_PX;
        } else if y + LINE_PX * 2.0 > st.scroll.y + size.y {
            st.scroll.y = y + LINE_PX * 2.0 - size.y;
        }
        if x < st.scroll.x + 2.0 * ADV {
            st.scroll.x = (x - 8.0 * ADV).max(0.0);
        } else if x + 4.0 * ADV > st.scroll.x + size.x {
            st.scroll.x = x + 8.0 * ADV - size.x;
        }
        st.reveal = false;
    }
    let max_y = (content.y - size.y + size.y * 0.4).max(0.0);
    let max_x = (content.x - size.x).max(0.0);
    st.scroll.y = st.scroll.y.clamp(0.0, max_y);
    st.scroll.x = st.scroll.x.clamp(0.0, max_x);
    let scroll = st.scroll;
    // the window of rows that the layers hold: the visible ones with slack
    let first = (scroll.y / LINE_PX).floor().max(0.0) as usize;
    let visible = (size.y / LINE_PX).ceil() as usize + 2;
    let total = st.rows.len();
    let w0 = first.saturating_sub(12);
    let w1 = (first + visible + 12).min(total);
    let st_clone_needed = true;
    let _ = st_clone_needed;
    let snapshot = Snapshot::of(st);
    let _ = (content, max_y, max_x);

    // the content nodes follow the scroll
    if let Some(c) = find_entity::<CodeContent>(world, |c| c.rel == rel)
        && let Some(mut n) = world.get_mut::<Node>(c)
    {
        let (l, t) = (Val::Px(-scroll.x), Val::Px(-scroll.y));
        if n.left != l {
            n.left = l;
        }
        if n.top != t {
            n.top = t;
        }
    }
    if let Some(g) = find_entity::<GutterContent>(world, |c| c.rel == rel)
        && let Some(mut n) = world.get_mut::<Node>(g)
    {
        let t = Val::Px(-scroll.y);
        if n.top != t {
            n.top = t;
        }
    }

    // the text layer
    if let Some(layer) = find_entity::<TextLayer>(world, |l| l.rel == rel) {
        let key = Built(hash_of(|h| {
            snapshot.rev.hash(h);
            snapshot.tokens_id.hash(h);
            snapshot.folded.hash(h);
            (w0, w1).hash(h);
        }));
        if world.get::<Built>(layer) != Some(&key) {
            let spans = text_runs(world, rel, w0, w1);
            despawn_children(world, layer);
            if let Some(mut n) = world.get_mut::<Node>(layer) {
                n.top = Val::Px(PAD_Y + w0 as f32 * LINE_PX);
            }
            ui::build(world, |c, theme| {
                for (s, color) in spans {
                    c.spawn((
                        TextSpan::new(s),
                        mono(theme),
                        LineHeight::Px(LINE_PX),
                        TextColor(color),
                        ChildOf(layer),
                    ));
                }
            });
            world.entity_mut(layer).insert((
                key,
                TextLayer {
                    rel: rel.to_string(),
                    rev: snapshot.rev,
                },
            ));
        }
    }

    // the rectangles
    if let Some(layer) = find_entity::<DecorLayer>(world, |l| l.rel == rel) {
        let key = Built(hash_of(|h| {
            snapshot.rev.hash(h);
            snapshot.sels.hash(h);
            snapshot.folded.hash(h);
            (w0, w1).hash(h);
            snapshot.find_key.hash(h);
            snapshot.diag_key.hash(h);
            focused.hash(h);
            (size.x as i32).hash(h);
        }));
        if world.get::<Built>(layer) != Some(&key) {
            despawn_children(world, layer);
            let rects = decor(world, rel, &theme, w0, w1, size.x, focused);
            ui::build(world, |c, _| {
                for r in rects {
                    let e = c
                        .spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(r.x),
                                top: Val::Px(r.y),
                                width: Val::Px(r.w),
                                height: Val::Px(r.h),
                                ..default()
                            },
                            BackgroundColor(r.color),
                            inert(),
                            ChildOf(layer),
                        ))
                        .id();
                    if r.caret {
                        c.entity(e).insert(CaretRect);
                    }
                    if r.squiggle {
                        c.entity(e).insert(SquiggleRect);
                    }
                }
            });
            world.entity_mut(layer).insert(key);
        }
    }

    // the gutter
    if let Some(g) = find_entity::<GutterContent>(world, |l| l.rel == rel) {
        let key = Built(hash_of(|h| {
            snapshot.rev.hash(h);
            snapshot.folded.hash(h);
            (w0, w1).hash(h);
            snapshot.diag_key.hash(h);
            marks.hash(h);
            snapshot.fold_starts.hash(h);
        }));
        if world.get::<Built>(g) != Some(&key) {
            despawn_children(world, g);
            let lines: Vec<usize> = snapshot.rows[w0..w1].to_vec();
            let diags = snapshot.diags.clone();
            ui::build(world, |c, theme| {
                gutter(
                    c,
                    theme,
                    g,
                    w0,
                    &lines,
                    &diags,
                    &breaks,
                    stopped,
                    &snapshot.fold_starts,
                    &snapshot.folded,
                );
            });
            world.entity_mut(g).insert(key);
        }
    }

    // the caret blinks (solid for a moment after it moved)
    blink(world, rel, focused);
    thumbs(world, rel, size, content, scroll);
    breadcrumb(world, rel, &theme);
    diagnostics_list(world, rel);
}

/// What a frame needs of the state, without borrowing it.
struct Snapshot {
    rev: u64,
    tokens_id: (usize, usize, u64),
    folded: Vec<usize>,
    sels: Vec<(usize, usize)>,
    find_key: (usize, Option<usize>, bool),
    diag_key: (usize, bool),
    rows: Vec<usize>,
    diags: Vec<ScriptDiag>,
    fold_starts: Vec<usize>,
}

impl Snapshot {
    fn of(st: &EditorState) -> Snapshot {
        Snapshot {
            rev: st.rev,
            tokens_id: (
                st.tokens.len(),
                st.tokens.last().map_or(0, |t| t.end),
                hash_of(|h| {
                    for t in st.tokens.iter().step_by(7) {
                        (t.start, t.class as u8).hash(h);
                    }
                }),
            ),
            folded: st.folded.iter().copied().collect(),
            sels: st.sels.iter().map(|s| (s.anchor, s.head)).collect(),
            find_key: (st.find.hits.len(), st.find.cur, st.find.open),
            diag_key: (st.diags.len(), st.current),
            rows: st.rows.clone(),
            diags: st.diags.clone(),
            fold_starts: st.folds.iter().map(|f| f.start).collect(),
        }
    }
}

/// Takes the latest analysis into the state: diagnostics, the colours, the status line, the outline.
fn take_analysis(world: &mut World, rel: &str) {
    let lang = Lang::of(rel);
    if lang == Lang::Wesl
        && let Some(st) = state(world, rel)
        && st.symbols_rev != st.rev
        && (st.symbols.is_empty() || st.moved.elapsed().as_millis() > 250)
    {
        // a shader's outline is a lexical scan, made when the typing paused
        st.symbols = super::popups::wesl_symbols(&st.text);
        st.symbols_rev = st.rev;
    }
    let (key, current, diags, tokens, behaviours, doc_rev) = {
        let studio = world.resource::<Studio>();
        let Some(doc) = studio.session().and_then(|s| s.docs().get(rel)) else {
            return;
        };
        let doc_rev = doc.revision();
        let key = (studio.scripts.rev, doc_rev);
        let current = studio.scripts.revs.get(rel) == Some(&doc_rev);
        let report = studio.scripts.report(rel);
        let ed = world.resource::<Editors>();
        if ed.docs.get(rel).is_some_and(|s| s.analysis_key == key) {
            return;
        }
        (
            key,
            current,
            report.map(|r| r.diagnostics.clone()).unwrap_or_default(),
            report.map(|r| r.tokens.clone()).unwrap_or_default(),
            report
                .map(|r| (r.module.clone(), r.table.behaviours.len()))
                .unwrap_or_default(),
            doc_rev,
        )
    };
    let Some(st) = state(world, rel) else { return };
    st.analysis_key = key;
    st.current = current;
    st.behaviours = behaviours;
    if current {
        st.diags = diags;
        if lang == Lang::Gobo && !tokens.is_empty() && st.text.len() <= HIGHLIGHT_LIMIT {
            st.analysis = (st.text.clone(), tokens.clone());
            st.tokens = tokens;
        }
        // a fresh analysis: the outline is asked again
        super::popups::request_outline(world, rel, doc_rev);
    } else {
        st.diags.clear();
    }
}

// ---- text ------------------------------------------------------------------------------------

/// The coloured runs of the rows `w0..w1`: `(text, colour)`, the newlines inside.
fn text_runs(world: &mut World, rel: &str, w0: usize, w1: usize) -> Vec<(String, Color)> {
    let Some(st) = state(world, rel) else {
        return Vec::new();
    };
    let plain = rgb(highlight::color(TokenClass::Ident));
    let comment = rgb(highlight::color(TokenClass::Comment));
    let mut runs: Vec<(String, Color)> = Vec::new();
    let push = |runs: &mut Vec<(String, Color)>, s: &str, color: Color| {
        if s.is_empty() {
            return;
        }
        match runs.last_mut() {
            Some((t, c)) if *c == color => t.push_str(s),
            _ => runs.push((s.to_string(), color)),
        }
    };
    // a text too big to lex whole (a 1 MB schema) is lexed where it is on screen
    let windowed: Vec<ScriptToken> = if st.text.len() > HIGHLIGHT_LIMIT
        && matches!(
            st.lang,
            Lang::Ron | Lang::Toml | Lang::Json | Lang::Markdown
        )
        && w0 < w1
    {
        let a = st.starts[st.rows[w0]];
        let last = st.rows[w1 - 1];
        let b = st.starts[last] + st.line_str(last).len();
        prism_studio_core::text_lang::tokens(st.lang, &st.text[a..b])
            .into_iter()
            .map(|t| ScriptToken {
                start: t.start + a,
                end: t.end + a,
                class: t.class,
            })
            .collect()
    } else {
        Vec::new()
    };
    let tokens: &[ScriptToken] = if windowed.is_empty() {
        &st.tokens
    } else {
        &windowed
    };
    for row in w0..w1 {
        let line = st.rows[row];
        let ls = st.starts[line];
        let le = ls + st.line_str(line).len();
        let mut vcol = 0;
        let mut at = ls;
        let mut seg = |runs: &mut Vec<(String, Color)>, a: usize, b: usize, color: Color| {
            if a >= b {
                return;
            }
            let s = &st.text[a..b];
            if s.contains('\t') {
                let mut out = String::with_capacity(s.len() + 6);
                for ch in s.chars() {
                    if ch == '\t' {
                        let n = (vcol / TAB + 1) * TAB - vcol;
                        out.extend(std::iter::repeat_n(' ', n));
                        vcol += n;
                    } else {
                        out.push(ch);
                        vcol += 1;
                    }
                }
                push(runs, &out, color);
            } else {
                vcol += s.chars().count();
                push(runs, s, color);
            }
        };
        let first = tokens.partition_point(|t| t.end <= ls);
        for t in &tokens[first..] {
            if t.start >= le {
                break;
            }
            let (a, b) = (t.start.max(ls), t.end.min(le));
            if a < at || a >= b {
                continue;
            }
            seg(&mut runs, at, a, plain);
            seg(&mut runs, a, b, rgb(highlight::color(t.class)));
            at = b;
        }
        seg(&mut runs, at, le, plain);
        if st.folded.contains(&line) {
            push(&mut runs, " ...", comment);
        }
        if row + 1 < st.rows.len() {
            push(&mut runs, "\n", plain);
        }
    }
    runs
}

// ---- rectangles ------------------------------------------------------------------------------

struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Color,
    caret: bool,
    squiggle: bool,
}

fn decor(
    world: &mut World,
    rel: &str,
    theme: &PrismTheme,
    w0: usize,
    w1: usize,
    view_w: f32,
    focused: bool,
) -> Vec<Rect> {
    let Some(st) = state(world, rel) else {
        return Vec::new();
    };
    let mut out: Vec<Rect> = Vec::new();
    let width = view_w.max(st.content_size().x);
    let row_y = |row: usize| PAD_Y + row as f32 * LINE_PX;
    let in_window = |row: usize| row >= w0 && row < w1;
    // the lines of the carets
    let mut seen_rows = BTreeSet::new();
    for s in &st.sels {
        if s.is_empty() {
            let row = st.row_of[st.line_of(s.head)];
            if in_window(row) && seen_rows.insert(row) {
                out.push(Rect {
                    x: 0.0,
                    y: row_y(row),
                    w: width,
                    h: LINE_PX,
                    color: LINE_HI,
                    caret: false,
                    squiggle: false,
                });
            }
        }
    }
    // find hits (the visible window only)
    if st.find.open && !st.find.hits.is_empty() {
        let first_line = st.rows.get(w0).copied().unwrap_or(0);
        let last_line = st.rows.get(w1.saturating_sub(1)).copied().unwrap_or(0);
        let lo = st.starts[first_line];
        let hi = st
            .starts
            .get(last_line + 1)
            .copied()
            .unwrap_or(st.text.len());
        let from = st.find.hits.partition_point(|h| h.end <= lo);
        for (i, h) in st.find.hits.iter().enumerate().skip(from) {
            if h.start >= hi {
                break;
            }
            let color = if st.find.cur == Some(i) { HIT_CUR } else { HIT };
            span_rects(st, h.start, h.end, color, &mut out, w0, w1, false);
        }
    }
    // selections
    for s in &st.sels {
        if !s.is_empty() {
            span_rects(st, s.start(), s.end(), SELECTION, &mut out, w0, w1, true);
        }
    }
    // the bracket pair at the primary caret
    let p = st.primary();
    if p.is_empty()
        && let Some((a, b)) = editor::match_bracket(&st.text, &st.mask, p.head)
    {
        for at in [a, b] {
            span_rects(st, at, at + 1, BRACKET, &mut out, w0, w1, false);
        }
    }
    // squiggles
    if st.current {
        for d in &st.diags {
            let (line, vcol) = st.line_vcol(d.start);
            let row = st.row_of.get(line).copied().unwrap_or(usize::MAX);
            if !in_window(row) || st.rows.get(row) != Some(&line) {
                continue;
            }
            let end = d
                .end
                .min(editor::line_end(&st.text, d.start))
                .max(d.start + 1);
            let (_, vend) = st.line_vcol(end.min(st.text.len()));
            let cols = vend.saturating_sub(vcol).max(1);
            out.push(Rect {
                x: PAD_X + vcol as f32 * ADV,
                y: row_y(row) + LINE_PX - 3.0,
                w: cols as f32 * ADV,
                h: 2.0,
                color: sev_color(theme, d.severity),
                caret: false,
                squiggle: true,
            });
        }
    }
    // the carets
    if focused {
        for s in &st.sels {
            let (line, vcol) = st.line_vcol(s.head);
            let row = st.row_of.get(line).copied().unwrap_or(0);
            if in_window(row) {
                out.push(Rect {
                    x: PAD_X + vcol as f32 * ADV - 1.0,
                    y: row_y(row) + 1.0,
                    w: 2.0,
                    h: LINE_PX - 2.0,
                    color: Color::srgb(0.9, 0.92, 0.96),
                    caret: true,
                    squiggle: false,
                });
            }
        }
    }
    out
}

/// The rectangles of `start..end`, one per row; `nl` extends a row that the range goes on past.
#[allow(clippy::too_many_arguments)]
fn span_rects(
    st: &EditorState,
    start: usize,
    end: usize,
    color: Color,
    out: &mut Vec<Rect>,
    w0: usize,
    w1: usize,
    nl: bool,
) {
    let (l0, l1) = (st.line_of(start), st.line_of(end));
    for line in l0..=l1 {
        let row = st.row_of[line];
        if st.rows.get(row) != Some(&line) || row < w0 || row >= w1 {
            continue;
        }
        let s = st.starts[line];
        let text = st.line_str(line);
        let a = if line == l0 { start - s } else { 0 };
        let b = if line == l1 { end - s } else { text.len() };
        let (va, vb) = (vcol_of(text, a), vcol_of(text, b));
        let extra = if nl && line < l1 { ADV * 0.6 } else { 0.0 };
        let w = (vb.saturating_sub(va)) as f32 * ADV + extra;
        if w <= 0.0 {
            continue;
        }
        out.push(Rect {
            x: PAD_X + va as f32 * ADV,
            y: PAD_Y + row as f32 * LINE_PX,
            w,
            h: LINE_PX,
            color,
            caret: false,
            squiggle: false,
        });
    }
}

fn blink(world: &mut World, rel: &str, focused: bool) {
    let Some(st) = state(world, rel) else { return };
    let since = st.moved.elapsed().as_secs_f32();
    // solid for a moment after a move, then 530 ms on, 530 ms off
    let on = since < 0.6 || ((since - 0.6) % 1.06) < 0.53;
    super::popups::set_blinking(world, focused);
    let want = if on {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    let mut q = world.query_filtered::<&mut Visibility, With<CaretRect>>();
    for mut v in q.iter_mut(world) {
        if *v != want {
            *v = want;
        }
    }
}

fn thumbs(world: &mut World, rel: &str, size: Vec2, content: Vec2, scroll: Vec2) {
    let mut q = world.query::<(&Thumb, &mut Node)>();
    for (t, mut n) in q.iter_mut(world) {
        if t.rel != rel {
            continue;
        }
        let (view, total, at) = if t.vertical {
            (size.y, content.y + size.y * 0.4, scroll.y)
        } else {
            (size.x, content.x, scroll.x)
        };
        if total <= view + 1.0 {
            if n.display != Display::None {
                n.display = Display::None;
            }
            continue;
        }
        let len = (view / total * view).max(24.0);
        let pos = at / (total - view).max(1.0) * (view - len);
        n.display = Display::Flex;
        if t.vertical {
            n.right = Val::Px(2.0);
            n.top = Val::Px(pos);
            n.width = Val::Px(6.0);
            n.height = Val::Px(len);
        } else {
            n.bottom = Val::Px(2.0);
            n.left = Val::Px(pos);
            n.height = Val::Px(6.0);
            n.width = Val::Px(len);
        }
    }
}

// ---- the gutter ------------------------------------------------------------------------------

/// The most rows that get a breakpoint click target.
#[allow(clippy::too_many_arguments)]
fn gutter(
    c: &mut Commands,
    theme: &PrismTheme,
    g: Entity,
    w0: usize,
    lines: &[usize],
    diags: &[ScriptDiag],
    breaks: &BTreeSet<u32>,
    stopped: Option<u32>,
    fold_starts: &[usize],
    folded: &[usize],
) {
    let numbers = lines
        .iter()
        .map(|l| (l + 1).to_string())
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
            left: Val::Px(14.0),
            top: Val::Px(PAD_Y + w0 as f32 * LINE_PX),
            width: Val::Px(34.0),
            ..default()
        },
        inert(),
        ui::tid("studio.script.numbers"),
        ChildOf(g),
    ));
    let mut marked: Vec<(usize, Sev)> = Vec::new();
    for d in diags {
        match marked.iter_mut().find(|(l, _)| *l == d.line) {
            Some(m) => m.1 = m.1.min(d.severity),
            None => marked.push((d.line, d.severity)),
        }
    }
    for (i, &line) in lines.iter().enumerate() {
        let y = PAD_Y + (w0 + i) as f32 * LINE_PX;
        let n = (line + 1) as u32;
        if breaks.contains(&n) {
            c.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(3.0),
                    top: Val::Px(y + 4.0),
                    width: Val::Px(9.0),
                    height: Val::Px(9.0),
                    border_radius: BorderRadius::all(Val::Px(5.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::STATUS_ERROR)),
                inert(),
                BreakDot(n),
                ui::tid(format!("studio.script.bpdot.{n}")),
                ChildOf(g),
            ));
        }
        if stopped == Some(n) {
            c.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(y),
                    width: Val::Px(GUTTER_W - 20.0),
                    height: Val::Px(LINE_PX),
                    ..default()
                },
                BackgroundColor(theme.color(token::STATUS_WARNING).with_alpha(0.35)),
                inert(),
                StoppedBand(n),
                ui::tid("studio.script.stopped"),
                ChildOf(g),
            ));
        }
        if let Some((_, sev)) = marked.iter().find(|(l, _)| *l == line + 1) {
            c.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(GUTTER_W - 22.0),
                    top: Val::Px(y + 1.0),
                    width: Val::Px(3.0),
                    height: Val::Px(LINE_PX - 2.0),
                    border_radius: BorderRadius::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(sev_color(theme, *sev)),
                inert(),
                GutterMark(line + 1),
                ui::tid(format!("studio.script.mark.{}", line + 1)),
                ChildOf(g),
            ));
        }
        if fold_starts.contains(&line) {
            let is_folded = folded.contains(&line);
            let e = ui::icon(
                c,
                theme,
                g,
                if is_folded {
                    Icon::ChevronRight
                } else {
                    Icon::ChevronDown
                },
                10.0,
                token::TEXT_TERTIARY,
            );
            c.entity(e).insert((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(GUTTER_W - 15.0),
                    top: Val::Px(y + 3.0),
                    ..default()
                },
                ui::tid(format!("studio.script.fold.{}", line + 1)),
            ));
        }
    }
}

// ---- the breadcrumb --------------------------------------------------------------------------

fn breadcrumb(world: &mut World, rel: &str, theme: &PrismTheme) {
    let Some(bar) = find_entity::<Breadcrumb>(world, |b| b.rel == rel) else {
        return;
    };
    let Some(st) = state(world, rel) else { return };
    let crumbs = super::popups::crumbs(st);
    let key = Built(hash_of(|h| crumbs.hash(h)));
    if world.get::<Built>(bar) == Some(&key) {
        return;
    }
    despawn_children(world, bar);
    let path: Vec<String> = rel.split('/').map(str::to_string).collect();
    ui::build(world, |c, _| {
        let n = path.len();
        let mut parts: Vec<(String, bool)> = path
            .into_iter()
            .enumerate()
            .map(|(i, s)| (s, i + 1 == n))
            .collect();
        parts.extend(crumbs.iter().map(|s| (s.clone(), false)));
        let total = parts.len();
        for (i, (s, is_file)) in parts.into_iter().enumerate() {
            let tone = if i + 1 == total || is_file {
                token::TEXT_PRIMARY
            } else {
                token::TEXT_TERTIARY
            };
            ui::label(c, theme, bar, TextRole::Small, tone, s);
            if i + 1 < total {
                ui::icon(c, theme, bar, Icon::ChevronRight, 9.0, token::TEXT_TERTIARY);
            }
        }
    });
    world.entity_mut(bar).insert(key);
}

// ---- the diagnostics list --------------------------------------------------------------------

fn diagnostics_list(world: &mut World, rel: &str) {
    let Some(list) = find_entity::<Diagnostics>(world, |d| d.rel == rel) else {
        return;
    };
    let Some(st) = state(world, rel) else { return };
    let key = Built(hash_of(|h| {
        (st.rev, st.current, st.diags.len(), st.behaviours.1).hash(h);
        st.diags.first().map(|d| d.start).hash(h);
    }));
    let (current, diags, behaviours, lang) =
        (st.current, st.diags.clone(), st.behaviours.clone(), st.lang);
    if world.get::<Built>(list) == Some(&key) {
        return;
    }
    // a stale analysis keeps the last list on screen: only a current one replaces it
    if !current && world.get::<Built>(list).is_some() {
        return;
    }
    despawn_children(world, list);
    let rel_s = rel.to_string();
    ui::build(world, |c, theme| {
        status_and_list(c, theme, list, &rel_s, &diags, &behaviours, lang);
    });
    world.entity_mut(list).insert(key);
}

fn status_and_list(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    rel: &str,
    diags: &[ScriptDiag],
    behaviours: &(String, usize),
    lang: Lang,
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
    let info = if lang == Lang::Wesl {
        if super::popups::wgsl_analyzer_on_path() {
            "wgsl-analyzer is on PATH; the built-in checks run on save".to_string()
        } else {
            "built-in WESL/WGSL support (wgsl-analyzer not found) \u{b7} checked on save"
                .to_string()
        }
    } else {
        let module = if behaviours.0.is_empty() {
            "script".to_string()
        } else {
            format!("module {}", behaviours.0)
        };
        format!(
            "{module} \u{b7} {} behaviour{} in the project \u{b7} F12 goes to definition",
            behaviours.1,
            if behaviours.1 == 1 { "" } else { "s" }
        )
    };
    let l = ui::label(c, theme, row, TextRole::Small, token::TEXT_TERTIARY, info);
    c.entity(l).insert(ui::tid("studio.script.info"));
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
