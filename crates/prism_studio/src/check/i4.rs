//! I4 in the scripted check: the script editor as a real code editor, on Volley's own scripts
//! (`ship.gobo`, `bullets.gobo`, `game.gobo`) and on one shader (`shard.wesl`). Keys are the real
//! key messages the focused editor observes; what only a pointer can do (a click at a place) is
//! queued as the pointer's own events would be (the real mouse path is I3's).
//!
//! Every feature has its own step: the colours, completion (members, module paths, keywords,
//! snippets, fuzzy, doc, Tab/Enter), signature help, hover, definition (F12 and Cmd+click, across
//! files), references, rename, diagnostics and quick fixes, the outline and the breadcrumb, find and
//! replace (regex, case, word), find in project, go to line, quick open, toggle comment, bracket
//! matching, auto-close and auto-indent, folding, multi-cursor, per-tab memory, copy and paste, the
//! keystroke budget with the completion popup open and the analysis slow, and the same for WESL.

use super::*;
use crate::code::testing as ed;
use prism_studio_core::highlight;
use prism_studio_core::script::TokenClass;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

const SHIP: &str = "scripts/ship.gobo";
const BULLETS: &str = "scripts/bullets.gobo";
const GAME: &str = "scripts/game.gobo";
const SHARD: &str = "assets/materials/shard.wesl";

/// ship.gobo as it is on disk (the steps put it back after each edit).
static ORIG: Mutex<String> = Mutex::new(String::new());
static MARK: AtomicUsize = AtomicUsize::new(0);
static SCROLL: AtomicU64 = AtomicU64::new(0);
static CLIP: Mutex<Option<String>> = Mutex::new(None);

const SHIFT: KeyCode = KeyCode::ShiftLeft;
const ALT: KeyCode = KeyCode::AltLeft;
const CTRL: KeyCode = KeyCode::ControlLeft;

// ---- helpers ---------------------------------------------------------------------------------

fn off(w: &World, rel: &str, needle: &str) -> usize {
    doc_text(w, rel).find(needle).unwrap_or(usize::MAX)
}

/// The caret at `needle` (+ `delta` bytes), on `rel`.
fn place(w: &mut World, rel: &str, needle: &str, delta: usize) {
    let at = off(w, rel, needle).saturating_add(delta);
    ed::set_caret(w, rel, at.min(doc_text(w, rel).len()));
}

fn caret_line(w: &mut World, rel: &str) -> String {
    let t = doc_text(w, rel);
    let at = ed::sels(w, rel).last().map_or(0, |s| s.1).min(t.len());
    let s = t[..at].rfind('\n').map_or(0, |i| i + 1);
    let e = t[at..].find('\n').map_or(t.len(), |i| at + i);
    t[s..e].to_string()
}

fn put_back(w: &mut World, rel: &str) {
    let o = ORIG.lock().unwrap().clone();
    ed::set_text(w, rel, &o);
}

fn code(c: char) -> KeyCode {
    match c {
        'a' => KeyCode::KeyA,
        'b' => KeyCode::KeyB,
        'c' => KeyCode::KeyC,
        'd' => KeyCode::KeyD,
        'e' => KeyCode::KeyE,
        'f' => KeyCode::KeyF,
        'g' => KeyCode::KeyG,
        'h' => KeyCode::KeyH,
        'i' => KeyCode::KeyI,
        'j' => KeyCode::KeyJ,
        'k' => KeyCode::KeyK,
        'l' => KeyCode::KeyL,
        'm' => KeyCode::KeyM,
        'n' => KeyCode::KeyN,
        'o' => KeyCode::KeyO,
        'p' => KeyCode::KeyP,
        'q' => KeyCode::KeyQ,
        'r' => KeyCode::KeyR,
        's' => KeyCode::KeyS,
        't' => KeyCode::KeyT,
        'u' => KeyCode::KeyU,
        'v' => KeyCode::KeyV,
        'w' => KeyCode::KeyW,
        'x' => KeyCode::KeyX,
        'y' => KeyCode::KeyY,
        'z' => KeyCode::KeyZ,
        '0' => KeyCode::Digit0,
        '1' => KeyCode::Digit1,
        '3' => KeyCode::Digit3,
        '.' => KeyCode::Period,
        ' ' => KeyCode::Space,
        _ => KeyCode::Unidentified(bevy::input::keyboard::NativeKeyCode::Unidentified),
    }
}

/// Real key messages for letters, digits, `.` and space; the typed message for the rest (a shifted
/// key has no entry in the harness' key table).
fn typed(p: &mut Prog, rel: &'static str, s: &str) {
    for c in s.chars() {
        if code(c) != KeyCode::Unidentified(bevy::input::keyboard::NativeKeyCode::Unidentified) {
            p.keys(&[], code(c), 1);
        } else {
            p.act(1, "type", move |w, _| ed::type_text(w, rel, &c.to_string()));
        }
    }
}

fn key(p: &mut Prog, mods: &'static [KeyCode], k: KeyCode) {
    p.keys(mods, k, 2);
}

fn close(a: Color, b: Color) -> bool {
    let (a, b) = (a.to_srgba(), b.to_srgba());
    (a.red - b.red).abs() < 0.01
        && (a.green - b.green).abs() < 0.01
        && (a.blue - b.blue).abs() < 0.01
}

fn texts_of(w: &mut World) -> Vec<String> {
    w.query::<&Text>().iter(w).map(|t| t.0.clone()).collect()
}

// ---- the sections ----------------------------------------------------------------------------

pub fn on_volley(p: &mut Prog, shots: &Option<PathBuf>) {
    open_ship(p);
    colours(p, shots);
    completion(p);
    signature(p);
    hover(p);
    navigation(p);
    rename(p);
    diagnostics(p);
    editing(p);
    folding_and_cursors(p);
    clipboard(p);
    find(p);
    prompts(p);
    memory(p);
    budget(p);
    wesl(p, shots);
    file_types(p, shots);
}

fn open_ship(p: &mut Prog) {
    p.act(2, "I4: open ship.gobo", |w, _| {
        *ORIG.lock().unwrap() = doc_text_or_disk(w, SHIP);
        w.write_message(StudioCommand::OpenDocument {
            rel: SHIP.into(),
            line: None,
        });
    });
    p.until("I4: the editor shows ship.gobo, analysed", 30, |w| {
        ed::rel(w).as_deref() == Some(SHIP) && ed::analysed(w, SHIP) && !ed::spans(w).is_empty()
    });
    // (the outline is the analysis' second answer: it comes a moment after the first)
    p.until("I4: the outline is computed", 30, |w| {
        ed::symbols(w, SHIP).len() >= 4
    });
    p.act(4, "I4: the editor has the focus", |w, r| {
        ed::focus(w);
        r.ok(ed::view(w).is_some(), "the code view exists");
        r.ok(
            ed::symbols(w, SHIP).len() >= 4,
            format!(
                "the outline of ship.gobo is on the editor ({:?})",
                ed::symbols(w, SHIP)
            ),
        );
    });
}

fn doc_text_or_disk(w: &World, rel: &str) -> String {
    let t = doc_text(w, rel);
    if t.is_empty() {
        fs::read_to_string(session(w).root().join(rel)).unwrap_or_default()
    } else {
        t
    }
}

/// The colour of each token class, in `ship.gobo`. The layer holds the rows on screen only: the
/// cases are walked in three places of the file (its top, `update`, `reload`), a wheel scroll apart.
fn colours(p: &mut Prog, shots: &Option<PathBuf>) {
    type Case = (&'static str, &'static str, TokenClass);
    fn walk(w: &mut World, r: &mut Report, cases: &[Case]) {
        let t = doc_text(w, SHIP);
        for (anchor, needle, class) in cases {
            let Some(a) = t.find(anchor) else {
                r.ok(false, format!("{anchor:?} is in ship.gobo"));
                continue;
            };
            let o = a + anchor.find(needle).unwrap_or(0);
            let got = ed::colour_at(w, o);
            let want = crate::code::rgb(highlight::color(*class));
            r.ok(
                got.is_some_and(|c| close(c, want)),
                format!("{needle:?} is a {class:?} (colour {got:?}, wanted {want:?})"),
            );
        }
    }
    p.act(6, "I4: every token class has its own colour", |w, r| {
        let t = doc_text(w, SHIP);
        let shown = ed::layer_text(w);
        r.ok(
            shown.len() > 600 && t.starts_with(&shown[..200.min(shown.len())]),
            format!(
                "the layer shows the text ({} of {} bytes)",
                shown.len(),
                t.len()
            ),
        );
        walk(
            w,
            r,
            &[
                ("struct Ship {", "struct", TokenClass::KeywordDecl),
                ("var cd: float", "var", TokenClass::KeywordStorage),
                ("@behaviour(requires", "@behaviour", TokenClass::Decorator),
                ("Play::Running)", "Running", TokenClass::EnumMember),
                ("9.0", "9.0", TokenClass::Number),
                ("// The ship", "// The ship", TokenClass::Comment),
                ("@unit(\"s\") cooldown", "\"s\"", TokenClass::String),
            ],
        );
    });
    p.act(2, "I4: scroll to `update`", |w, _| {
        ed::scroll_by(w, SHIP, -34.0 * 17.0)
    });
    p.act(8, "I4: the colours in `update`", |w, r| {
        walk(
            w,
            r,
            &[
                ("if input::pressed", "if", TokenClass::KeywordControl),
                ("fire_player(x", "fire_player", TokenClass::Function),
                ("self.speed * dt", "speed", TokenClass::Property),
                ("dt: float, var t", "dt", TokenClass::Parameter),
                ("var t: Transform", "Transform", TokenClass::Type),
                ("let config", "config", TokenClass::Variable),
            ],
        );
    });
    p.act(2, "I4: scroll to the strings", |w, _| {
        ed::scroll_by(w, SHIP, -30.0 * 17.0)
    });
    p.act(8, "I4: strings and interpolation are coloured", |w, r| {
        walk(
            w,
            r,
            &[
                ("\"ship reloaded", "\"ship reloaded", TokenClass::String),
                ("{self.speed", "{", TokenClass::Interpolation),
            ],
        );
        ed::scroll_by(w, SHIP, 3000.0);
    });
    p.shot(shots, "i4-ship-gobo");
}

fn completion(p: &mut Prog) {
    // a new line inside `reload`: auto-indent, then `self.`
    p.act(2, "I4: Enter after `{` indents the next line", |w, r| {
        place(
            w,
            SHIP,
            "fn reload(var self) {",
            "fn reload(var self) {".len(),
        );
        MARK.store(off(w, SHIP, "fn reload(var self) {"), Ordering::SeqCst);
        let _ = r;
    });
    key(p, &[], KeyCode::Enter);
    p.act(
        2,
        "I4: auto-indent put the caret at the body's indent",
        |w, r| {
            let l = caret_line(w, SHIP);
            r.ok(
                l == "        ",
                format!("the new line is indented to the body ({} spaces)", l.len()),
            );
        },
    );
    typed(p, SHIP, "self.");
    p.until("I4: `self.` lists the members of the behaviour", 20, |w| {
        ed::completion(w).is_some_and(|c| c.0.iter().any(|l| l == "cooldown"))
    });
    p.act(2, "I4: members after a dot", |w, r| {
        let (labels, _, kind, _) = ed::completion(w).unwrap();
        for m in ["speed", "cooldown", "grace", "cd", "invuln"] {
            r.ok(
                labels.iter().any(|l| l == m),
                format!("`self.` offers {m} ({labels:?})"),
            );
        }
        r.ok(
            kind != "Keyword",
            format!("the first member is a field or method ({kind})"),
        );
    });
    typed(p, SHIP, "cldn");
    p.until(
        "I4: the typed letters narrow the list by fuzzy match",
        10,
        |w| ed::completion(w).is_some_and(|c| c.0.first().is_some_and(|l| l == "cooldown")),
    );
    p.act(2, "I4: fuzzy: cldn finds cooldown", |w, r| {
        let (labels, ..) = ed::completion(w).unwrap();
        r.ok(
            labels[0] == "cooldown",
            format!("cldn → cooldown first ({labels:?})"),
        );
        r.ok(labels.len() < 8, "the list narrowed");
    });
    key(p, &[], KeyCode::Tab);
    p.act(2, "I4: Tab accepts the item", |w, r| {
        r.ok(
            doc_text(w, SHIP).contains("        self.cooldown\n"),
            format!("`self.cooldown` is typed ({:?})", caret_line(w, SHIP)),
        );
        r.ok(ed::completion(w).is_none(), "the list is closed");
    });
    // a module path
    key(p, &[], KeyCode::Enter);
    typed(p, SHIP, "math::");
    p.until("I4: `math::` lists the functions of the module", 20, |w| {
        ed::completion(w).is_some_and(|c| c.0.iter().any(|l| l == "clamp"))
    });
    p.act(2, "I4: module paths", |w, r| {
        let (labels, _, _, _) = ed::completion(w).unwrap();
        for m in ["clamp", "max", "min"] {
            r.ok(
                labels.iter().any(|l| l == m),
                format!("`math::` offers {m} ({labels:?})"),
            );
        }
        let docs = ed::completion_kinds(w).iter().filter(|k| k.2 > 0).count();
        r.ok(
            docs > 0,
            format!("{docs} items carry a doc for the preview"),
        );
    });
    typed(p, SHIP, "ma");
    p.until("I4: ma narrows to max", 10, |w| {
        ed::completion(w).is_some_and(|c| c.0.first().is_some_and(|l| l == "max"))
    });
    p.act(
        2,
        "I4: the preview shows the selected item's doc",
        |w, r| {
            let (_, _, _, doc) = ed::completion(w).unwrap();
            r.ok(
                !doc.is_empty(),
                format!("max has a doc ({} bytes)", doc.len()),
            );
        },
    );
    key(p, &[], KeyCode::Enter);
    p.act(2, "I4: Enter accepts too", |w, r| {
        r.ok(
            caret_line(w, SHIP).trim() == "math::max("
                || caret_line(w, SHIP).trim().starts_with("math::max"),
            format!("`math::max` is typed ({:?})", caret_line(w, SHIP)),
        );
        r.ok(ed::completion(w).is_none(), "the list is closed");
    });
    // keywords and snippets, at the top of a statement
    p.act(2, "I4: back to the original, a new statement", |w, _| {
        put_back(w, SHIP);
        place(
            w,
            SHIP,
            "fn reload(var self) {",
            "fn reload(var self) {".len(),
        );
    });
    key(p, &[], KeyCode::Enter);
    typed(p, SHIP, "le");
    p.until("I4: `le` offers keywords", 20, |w| {
        ed::completion(w).is_some()
    });
    p.act(2, "I4: keywords and snippets", |w, r| {
        let kinds = ed::completion_kinds(w);
        r.ok(
            kinds.iter().any(|k| k.0 == "let" && k.1 == "Keyword"),
            format!(
                "`let` is offered as a keyword ({:?})",
                kinds.iter().take(12).collect::<Vec<_>>()
            ),
        );
        r.ok(
            kinds.iter().any(|k| k.1 == "Snippet"),
            "at least one snippet is offered in a body",
        );
    });
    key(p, &[], KeyCode::Escape);
    p.act(2, "I4: Esc closes the list", |w, r| {
        r.ok(ed::completion(w).is_none(), "the list is closed by Esc");
        put_back(w, SHIP);
    });
}

fn signature(p: &mut Prog) {
    p.act(2, "I4: a call on a new line", |w, _| {
        place(
            w,
            SHIP,
            "fn reload(var self) {",
            "fn reload(var self) {".len(),
        );
    });
    key(p, &[], KeyCode::Enter);
    typed(p, SHIP, "math::clamp");
    p.act(
        2,
        "I4: `(` closes itself and asks for the signature",
        |w, r| {
            ed::type_text(w, SHIP, "(");
            let l = caret_line(w, SHIP);
            r.ok(l.trim() == "math::clamp()", format!("auto-close: {l:?}"));
        },
    );
    p.until("I4: signature help is shown", 20, |w| {
        ed::signature(w).is_some()
    });
    p.act(
        2,
        "I4: signature help names the function and the first parameter",
        |w, r| {
            let (label, active) = ed::signature(w).unwrap();
            r.ok(
                label.contains("clamp"),
                format!("the signature is clamp's ({label})"),
            );
            r.ok(
                active == 0,
                format!("the first parameter is active ({active})"),
            );
        },
    );
    p.act(
        2,
        "I4: after a comma the next parameter is active",
        |w, _| {
            ed::type_text(w, SHIP, "1");
            ed::type_text(w, SHIP, ",");
        },
    );
    p.until("I4: the second parameter is active", 20, |w| {
        ed::signature(w).is_some_and(|s| s.1 == 1)
    });
    p.act(
        2,
        "I4: `)` types over the closing one, and the help goes",
        |w, r| {
            let before = doc_text(w, SHIP).len();
            ed::type_text(w, SHIP, "2");
            ed::type_text(w, SHIP, ")");
            let l = caret_line(w, SHIP);
            r.ok(
                l.trim() == "math::clamp(1,2)" && doc_text(w, SHIP).len() == before + 1,
                format!("`)` overtyped: {l:?}"),
            );
            r.ok(ed::signature(w).is_none(), "the help is closed after `)`");
            put_back(w, SHIP);
        },
    );
}

fn hover(p: &mut Prog) {
    p.act(2, "I4: the pointer rests on a name", |w, _| {
        let at = off(w, SHIP, "fire_player(x") + 3;
        ed::hover(w, SHIP, at);
    });
    p.until("I4: a tooltip appears after the pause", 20, |w| {
        ed::popups(w).1.is_some()
    });
    p.act(2, "I4: the tooltip has the signature", |w, r| {
        let tip = ed::popups(w).1.unwrap();
        r.ok(
            tip.contains("fire_player"),
            format!("hover tells the function ({:?})", tip.lines().next()),
        );
    });
    p.act(2, "I4: moving away clears it", |w, r| {
        let out = Vec2::new(-50.0, -50.0);
        w.resource_mut::<crate::code::Editors>()
            .queue
            .push(crate::code::Input::Hover(SHIP.into(), out));
        let _ = r;
    });
    p.act(4, "I4: the tooltip is gone", |w, r| {
        r.ok(
            ed::popups(w).1.is_none(),
            "the tooltip closed when the pointer left",
        );
    });
}

fn navigation(p: &mut Prog) {
    // F12 on a call of another file's function
    p.act(2, "I4: the caret on `fire_player`", |w, _| {
        place(w, SHIP, "fire_player(x", 3);
    });
    key(p, &[], KeyCode::F12);
    p.until("I4: F12 opens bullets.gobo at the definition", 20, |w| {
        ed::rel(w).as_deref() == Some(BULLETS)
    });
    p.act(4, "I4: the caret is on `fn fire_player`", |w, r| {
        let l = caret_line(w, BULLETS);
        r.ok(
            l.contains("fn fire_player"),
            format!("go to definition lands on it ({l:?})"),
        );
        r.ok(
            session(w).docs().get(SHIP).is_some() && session(w).docs().get(BULLETS).is_some(),
            "both files are open tabs",
        );
    });
    // Cmd+click on a type
    p.act(2, "I4: back to ship.gobo", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: SHIP.into(),
            line: None,
        });
    });
    p.until("I4: ship.gobo is on screen", 10, |w| {
        ed::rel(w).as_deref() == Some(SHIP)
    });
    p.act(2, "I4: Cmd+click on `ArenaLimits`", |w, _| {
        let at = off(w, SHIP, "= res<ArenaLimits>()") + "= res<".len() + 2;
        ed::click(w, SHIP, at, true, false, 1);
    });
    p.until("I4: Cmd+click opens game.gobo at the type", 20, |w| {
        ed::rel(w).as_deref() == Some(GAME)
    });
    p.act(4, "I4: the caret is on `struct ArenaLimits`", |w, r| {
        let l = caret_line(w, GAME);
        r.ok(
            l.contains("ArenaLimits"),
            format!("Cmd+click lands on the definition ({l:?})"),
        );
    });
    // references
    p.act(2, "I4: back, the caret on `ArenaLimits`", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: SHIP.into(),
            line: None,
        });
    });
    p.until("I4: ship.gobo again", 10, |w| {
        ed::rel(w).as_deref() == Some(SHIP)
    });
    p.act(2, "I4: Shift+F12 on `ArenaLimits`", |w, _| {
        ed::focus(w);
        place(w, SHIP, "res<ArenaLimits>()", 6);
    });
    key(p, &[SHIFT], KeyCode::F12);
    p.until("I4: the references list is shown", 20, |w| {
        ed::prompt(w).is_some_and(|p| p.0 == "References" && p.1.len() >= 3)
    });
    p.act(
        2,
        "I4: the list holds uses in more than one file",
        |w, r| {
            let (_, rows, _) = ed::prompt(w).unwrap();
            let all: String = rows.iter().map(|x| format!("{} {}\n", x.0, x.1)).collect();
            r.ok(
                all.contains("ship.gobo"),
                format!("ship.gobo uses it ({} rows)", rows.len()),
            );
            r.ok(all.contains("game.gobo"), "game.gobo defines or uses it");
        },
    );
    key(p, &[], KeyCode::Escape);
    p.act(2, "I4: Esc closes the list", |w, r| {
        r.ok(ed::prompt(w).is_none(), "the references list closed");
    });
    // outline and breadcrumb
    p.act(2, "I4: the caret inside `update`", |w, _| {
        ed::focus(w);
        place(w, SHIP, "self.cd = math::max(self.cd - dt", 5);
    });
    p.act(4, "I4: the breadcrumb names where the caret is", |w, r| {
        let c = ed::crumbs(w, SHIP);
        r.ok(c == ["Ship", "on update"], format!("breadcrumb: {c:?}"));
    });
    key(p, &[COMMAND, SHIFT], KeyCode::KeyO);
    p.until("I4: the outline opens", 20, |w| {
        ed::prompt(w).is_some_and(|p| p.0 == "Outline" && !p.1.is_empty())
    });
    p.act(2, "I4: the outline lists the symbols", |w, r| {
        let (_, rows, _) = ed::prompt(w).unwrap();
        for n in ["Ship", "update", "message", "reload"] {
            r.ok(
                rows.iter().any(|x| x.0.contains(n)),
                format!(
                    "the outline has {n} ({:?})",
                    rows.iter().map(|x| &x.0).collect::<Vec<_>>()
                ),
            );
        }
        ed::set_prompt(w, "mess");
    });
    p.until("I4: the outline filters", 10, |w| {
        ed::prompt(w).is_some_and(|p| p.1.first().is_some_and(|x| x.0.contains("message")))
    });
    key(p, &[], KeyCode::Enter);
    p.act(2, "I4: Enter goes to the symbol", |w, r| {
        let l = caret_line(w, SHIP);
        r.ok(
            l.contains("@on(message)"),
            format!("the caret is on the `message` handler ({l:?})"),
        );
        r.ok(ed::prompt(w).is_none(), "the outline closed");
    });
}

fn rename(p: &mut Prog) {
    p.act(2, "I4: F2 on the field `invuln`", |w, _| {
        ed::focus(w);
        place(w, SHIP, "var invuln: float", 6);
    });
    key(p, &[], KeyCode::F2);
    p.until("I4: the rename box opens", 20, |w| {
        ed::prompt(w).is_some_and(|p| p.0.starts_with("Rename"))
    });
    p.act(2, "I4: the new name", |w, _| ed::set_prompt(w, "shield"));
    key(p, &[], KeyCode::Enter);
    p.until("I4: every use is renamed", 20, |w| {
        let t = doc_text(w, SHIP);
        !t.contains("invuln") && t.contains("shield")
    });
    p.act(2, "I4: rename changed the uses and nothing else", |w, r| {
        let want = ORIG.lock().unwrap().replace("invuln", "shield");
        r.ok(
            doc_text(w, SHIP) == want,
            "the text is the original with `invuln` → `shield`",
        );
        r.ok(ed::prompt(w).is_none(), "the box closed");
        put_back(w, SHIP);
    });
}

fn diagnostics(p: &mut Prog) {
    p.act(2, "I4: a mistake", |w, _| {
        let o = ORIG.lock().unwrap().clone();
        let bad = o.replace(
            "log::info(\"ship reloaded",
            "let broken = self.nothing_here\n        log::info(\"ship reloaded",
        );
        ed::set_text(w, SHIP, &bad);
    });
    p.until("I4: the diagnostics follow the typing", 20, |w| {
        ed::analysed(w, SHIP) && !ed::diags(w, SHIP).is_empty()
    });
    p.act(4, "I4: squiggles, gutter marks and the list", |w, r| {
        let d = ed::diags(w, SHIP);
        r.ok(
            d.iter()
                .any(|x| x.1 == "Error" && x.2.contains("nothing_here")),
            format!("the mistake is an error ({d:?})"),
        );
        r.ok(
            ed::squiggles(w) >= 1,
            format!("{} underlines are drawn", ed::squiggles(w)),
        );
        r.ok(!ed::gutter_marks(w).is_empty(), "the gutter marks the line");
        r.ok(
            texts_of(w).iter().any(|t| t.contains("nothing_here")),
            "the list below the text has the message",
        );
    });
    p.act(2, "I4: an unused local", |w, _| {
        let o = ORIG.lock().unwrap().clone();
        let bad = o.replace(
            "log::info(\"ship reloaded",
            "let unused_thing = 1\n        log::info(\"ship reloaded",
        );
        ed::set_text(w, SHIP, &bad);
    });
    p.until("I4: the lint is found", 20, |w| {
        ed::analysed(w, SHIP)
            && ed::diags(w, SHIP)
                .iter()
                .any(|d| d.2.contains("unused_thing"))
    });
    p.act(2, "I4: Cmd+. on the unused local", |w, _| {
        ed::focus(w);
        place(w, SHIP, "unused_thing", 2);
    });
    key(p, &[COMMAND], KeyCode::Period);
    p.until("I4: the quick fix menu opens", 20, |w| {
        !ed::menu(w).is_empty()
    });
    p.act(2, "I4: the menu offers the rename", |w, r| {
        let m = ed::menu(w);
        r.ok(
            m.iter().any(|t| t.contains("_unused_thing")),
            format!("quick fix: {m:?}"),
        );
    });
    key(p, &[], KeyCode::Enter);
    p.until("I4: the fix is applied", 20, |w| {
        doc_text(w, SHIP).contains("let _unused_thing")
    });
    p.act(2, "I4: a refactor on an export", |w, _| {
        put_back(w, SHIP);
        ed::focus(w);
        place(w, SHIP, "cooldown: float = 0.28", 2);
    });
    key(p, &[COMMAND], KeyCode::Period);
    p.until("I4: the menu has the @range action", 20, |w| {
        ed::menu(w).iter().any(|t| t.contains("@range"))
    });
    key(p, &[], KeyCode::Enter);
    p.until("I4: `@range` was added", 20, |w| {
        doc_text(w, SHIP).contains("@range(0, 1) export")
    });
    p.act(2, "I4: back to the original", |w, _| put_back(w, SHIP));
}

fn editing(p: &mut Prog) {
    // toggle comment
    p.act(2, "I4: Cmd+/ comments the line", |w, _| {
        ed::focus(w);
        place(w, SHIP, "self.cd = math::max(self.cd - dt", 8);
    });
    key(p, &[COMMAND], KeyCode::Slash);
    p.act(2, "I4: the line is a comment", |w, r| {
        let l = caret_line(w, SHIP);
        r.ok(
            l.trim_start().starts_with("// self.cd"),
            format!("commented: {l:?}"),
        );
    });
    key(p, &[COMMAND], KeyCode::Slash);
    p.act(2, "I4: Cmd+/ again uncomments", |w, r| {
        r.ok(
            doc_text(w, SHIP) == *ORIG.lock().unwrap(),
            "back to the original text",
        );
        let a = off(w, SHIP, "self.cd = math::max(self.cd - dt");
        let b = off(w, SHIP, "let x = math::clamp");
        ed::set_sel(w, SHIP, a, b + 6);
    });
    key(p, &[COMMAND], KeyCode::Slash);
    p.act(2, "I4: three lines at once", |w, r| {
        let t = doc_text(w, SHIP);
        let o = ORIG.lock().unwrap().clone();
        let a = o.find("self.cd = math::max(self.cd - dt").unwrap_or(0);
        let b = o.find("let x = math::clamp").unwrap_or(0) + 6;
        let lines = o[a..b].lines().count();
        let commented = t
            .lines()
            .filter(|l| l.trim_start().starts_with("// ") && !o.contains(l.trim_start()))
            .count();
        r.ok(
            lines >= 3 && commented == lines,
            format!("{commented} of the {lines} selected lines became comments"),
        );
        put_back(w, SHIP);
    });
    // brackets
    p.act(
        2,
        "I4: the caret after a bracket highlights the pair",
        |w, r| {
            ed::focus(w);
            place(w, SHIP, "struct Ship {", 0);
            let away = ed::decor_rects(w);
            place(w, SHIP, "struct Ship {", "struct Ship {".len());
            MARK.store(away, Ordering::SeqCst);
            let _ = r;
        },
    );
    p.act(4, "I4: the pair is drawn", |w, r| {
        let with = ed::decor_rects(w);
        let away = MARK.load(Ordering::SeqCst);
        r.ok(
            with == away + 2,
            format!("the pair adds two rectangles: {away} away, {with} at the brace"),
        );
    });
    // auto-close, auto-indent, overtype
    p.act(2, "I4: auto-close for quotes and brackets", |w, r| {
        place(
            w,
            SHIP,
            "fn reload(var self) {",
            "fn reload(var self) {".len(),
        );
        ed::enter(w, SHIP);
        ed::type_text(w, SHIP, "[");
        let l = caret_line(w, SHIP);
        r.ok(l.trim() == "[]", format!("`[` closes: {l:?}"));
        ed::type_text(w, SHIP, "\"");
        let l = caret_line(w, SHIP);
        r.ok(
            l.trim() == "[\"\"]",
            format!("`\"` closes inside it: {l:?}"),
        );
    });
    key(p, &[], KeyCode::Backspace);
    p.act(2, "I4: Backspace between a pair takes both", |w, r| {
        let l = caret_line(w, SHIP);
        r.ok(
            l.trim() == "[]",
            format!("the pair of quotes went together: {l:?}"),
        );
        put_back(w, SHIP);
    });
    // block auto-indent after `{`
    p.act(2, "I4: Enter between braces opens a block", |w, _| {
        place(
            w,
            SHIP,
            "fn reload(var self) {",
            "fn reload(var self) {".len(),
        );
        ed::enter(w, SHIP);
    });
    p.act(
        2,
        "I4: the body line is indented one level deeper than `fn`",
        |w, r| {
            let l = caret_line(w, SHIP);
            r.ok(l == "        ", format!("indent is 8 ({} spaces)", l.len()));
            put_back(w, SHIP);
        },
    );
}

fn folding_and_cursors(p: &mut Prog) {
    p.act(2, "I4: folds exist for the blocks", |w, r| {
        let n = ed::fold_count(w, SHIP);
        r.ok(n >= 4, format!("{n} foldable blocks (struct, impl, fns)"));
        ed::focus(w);
        place(w, SHIP, "fn update", 3);
        MARK.store(ed::rows(w, SHIP), Ordering::SeqCst);
    });
    key(p, &[COMMAND, ALT], KeyCode::BracketLeft);
    p.act(2, "I4: Cmd+Opt+[ folds the block", |w, r| {
        let was = MARK.load(Ordering::SeqCst);
        let now = ed::rows(w, SHIP);
        r.ok(
            now < was,
            format!("the block is folded: {was} rows → {now}"),
        );
        r.ok(ed::folded(w, SHIP).len() == 1, "one fold is kept");
    });
    key(p, &[COMMAND, ALT], KeyCode::BracketRight);
    p.act(2, "I4: Cmd+Opt+] unfolds it", |w, r| {
        r.ok(
            ed::rows(w, SHIP) == MARK.load(Ordering::SeqCst),
            "all rows are back",
        );
        let line = doc_text(w, SHIP)[..off(w, SHIP, "fn update")]
            .matches('\n')
            .count()
            + 1;
        r.ok(
            ed::click_fold(w, SHIP, line),
            "the chevron of `fn update` is on screen",
        );
    });
    p.act(4, "I4: the chevron folds, and again unfolds", |w, r| {
        r.ok(
            ed::rows(w, SHIP) < MARK.load(Ordering::SeqCst),
            "a click on the chevron folded it",
        );
        let line = doc_text(w, SHIP)[..off(w, SHIP, "fn update")]
            .matches('\n')
            .count()
            + 1;
        ed::click_fold(w, SHIP, line);
    });
    p.act(4, "I4: unfolded by the second click", |w, r| {
        r.ok(
            ed::rows(w, SHIP) == MARK.load(Ordering::SeqCst),
            "the second click unfolded it",
        );
    });
    // multi-cursor
    p.act(
        2,
        "I4: a double click selects a word, Cmd+D adds the next",
        |w, _| {
            let at = off(w, SHIP, "self.cd = math") + 1;
            ed::click(w, SHIP, at, false, false, 2);
        },
    );
    key(p, &[COMMAND], KeyCode::KeyD);
    key(p, &[COMMAND], KeyCode::KeyD);
    p.act(2, "I4: three carets on `self`", |w, r| {
        let s = ed::sels(w, SHIP);
        r.ok(
            s.len() == 3,
            format!("Cmd+D ×2 after a word select: {} selections", s.len()),
        );
        let t = doc_text(w, SHIP);
        r.ok(
            s.iter()
                .all(|(a, b)| &t[(*a).min(*b)..(*a).max(*b)] == "self"),
            "each selects `self`",
        );
        r.ok(
            ed::carets(w) == 3,
            format!("{} carets are drawn", ed::carets(w)),
        );
        ed::type_text(w, SHIP, "me");
    });
    p.act(2, "I4: typing edits every place", |w, r| {
        let o = ORIG.lock().unwrap().clone();
        let t = doc_text(w, SHIP);
        // the word double-clicked and the next two after it
        let first = o.find("self.cd = math").unwrap_or(0);
        let mut want = o[..first].to_string();
        let mut rest = &o[first..];
        for _ in 0..3 {
            let i = rest.find("self").unwrap_or(0);
            want.push_str(&rest[..i]);
            want.push_str("me");
            rest = &rest[i + 4..];
        }
        want.push_str(rest);
        r.ok(
            t == want,
            "the clicked `self` and the next two were typed over at once",
        );
        put_back(w, SHIP);
        ed::set_caret(w, SHIP, off(w, SHIP, "fn update"));
    });
    p.act(2, "I4: Opt+click adds a caret", |w, _| {
        let a = off(w, SHIP, "fn update");
        ed::click(w, SHIP, a, false, false, 1);
        let b = off(w, SHIP, "fn reload");
        ed::click(w, SHIP, b, false, true, 1);
    });
    p.act(4, "I4: two carets", |w, r| {
        r.ok(
            ed::sels(w, SHIP).len() == 2,
            format!("{} carets after Opt+click", ed::sels(w, SHIP).len()),
        );
    });
    key(p, &[], KeyCode::Escape);
    p.act(2, "I4: Esc keeps one caret", |w, r| {
        r.ok(
            ed::sels(w, SHIP).len() == 1,
            "Esc collapses to the main caret",
        );
        // Cmd+Shift+L selects every occurrence
        let at = off(w, SHIP, "speed");
        ed::set_sel(w, SHIP, at, at + 5);
    });
    key(p, &[COMMAND, SHIFT], KeyCode::KeyL);
    p.act(2, "I4: Cmd+Shift+L selects them all", |w, r| {
        let n = doc_text(w, SHIP).matches("speed").count();
        r.ok(
            ed::sels(w, SHIP).len() == n && n >= 3,
            format!("{} selections for {n} occurrences", ed::sels(w, SHIP).len()),
        );
        ed::set_caret(w, SHIP, 0);
    });
}

fn clipboard(p: &mut Prog) {
    p.act(
        2,
        "I4: copy and paste: the user's clipboard is kept and put back",
        |w, _| {
            *CLIP.lock().unwrap() = ed::clipboard(w);
            ed::focus(w);
            let a = off(w, SHIP, "struct Ship");
            ed::set_sel(w, SHIP, a, a + "struct Ship".len());
        },
    );
    key(p, &[COMMAND], KeyCode::KeyC);
    p.act(
        2,
        "I4: Cmd+C puts the selection on the clipboard",
        |w, r| {
            let c = ed::clipboard(w);
            r.ok(
                c.as_deref() == Some("struct Ship"),
                format!("the clipboard has the text ({c:?})"),
            );
            ed::set_caret(w, SHIP, doc_text(w, SHIP).len());
        },
    );
    key(p, &[COMMAND], KeyCode::KeyV);
    p.act(2, "I4: Cmd+V pastes at the caret", |w, r| {
        let t = doc_text(w, SHIP);
        r.ok(
            t.ends_with("struct Ship"),
            format!("pasted at the end ({:?})", &t[t.len().saturating_sub(24)..]),
        );
        // cut
        let n = t.len();
        ed::set_sel(w, SHIP, n - "struct Ship".len(), n);
    });
    key(p, &[COMMAND], KeyCode::KeyX);
    p.act(2, "I4: Cmd+X cuts", |w, r| {
        r.ok(
            doc_text(w, SHIP) == *ORIG.lock().unwrap(),
            "the pasted text is gone",
        );
        r.ok(
            ed::clipboard(w).as_deref() == Some("struct Ship"),
            "and it is on the clipboard",
        );
        // a multi-line copy
        ed::set_sel(w, SHIP, 0, off(w, SHIP, "use bevy::Transform"));
    });
    key(p, &[COMMAND], KeyCode::KeyC);
    p.act(2, "I4: a multi-line selection copies whole", |w, r| {
        let c = ed::clipboard(w).unwrap_or_default();
        r.ok(
            c.lines().count() >= 4 && c.starts_with("// The ship"),
            format!("{} lines on the clipboard", c.lines().count()),
        );
        // put the user's clipboard back
        let old = CLIP.lock().unwrap().clone();
        if let Some(t) = old {
            ed::set_clipboard_text(w, &t);
        }
        ed::set_caret(w, SHIP, 0);
    });
}

fn find(p: &mut Prog) {
    key(p, &[COMMAND], KeyCode::KeyF);
    p.act(2, "I4: Cmd+F opens the bar, the query is typed", |w, r| {
        r.ok(ed::find(w, SHIP).0, "the find bar is open");
        ed::set_find(w, SHIP, false, "self");
    });
    p.until("I4: hits are found", 10, |w| ed::find(w, SHIP).2 > 0);
    p.act(2, "I4: every `self` is a hit (case blind)", |w, r| {
        let want = ORIG.lock().unwrap().to_lowercase().matches("self").count();
        let (_, q, n, cur) = ed::find(w, SHIP);
        r.ok(n == want, format!("{n} hits for {q:?}, expected {want}"));
        r.ok(cur.is_some(), "one is current");
    });
    key(p, &[], KeyCode::Enter);
    p.act(2, "I4: Enter goes to the next hit", |w, r| {
        let c = ed::find(w, SHIP).3;
        r.ok(
            c.is_some_and(|c| c >= 1),
            format!("current hit moved ({c:?})"),
        );
        ed::find_toggle(w, SHIP, "word");
        ed::set_find(w, SHIP, false, "cd");
    });
    p.until("I4: whole words: `cd` hits", 10, |w| {
        ed::find(w, SHIP).1 == "cd"
    });
    p.act(2, "I4: whole-word option", |w, r| {
        let t = ORIG.lock().unwrap().clone();
        let words = t
            .match_indices("cd")
            .filter(|(i, _)| {
                let b = t.as_bytes();
                let pre = *i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
                let post =
                    i + 2 >= b.len() || !(b[i + 2].is_ascii_alphanumeric() || b[i + 2] == b'_');
                pre && post
            })
            .count();
        let n = ed::find(w, SHIP).2;
        r.ok(
            n == words && words > 0,
            format!("{n} whole-word hits of `cd`, expected {words}"),
        );
        ed::find_toggle(w, SHIP, "word");
        ed::find_toggle(w, SHIP, "case");
        ed::set_find(w, SHIP, false, "SELF");
    });
    p.until("I4: case on, `SELF` has no hit", 10, |w| {
        let f = ed::find(w, SHIP);
        f.1 == "SELF" && f.2 == 0
    });
    p.act(2, "I4: case option", |w, r| {
        r.ok(
            ed::find(w, SHIP).2 == 0,
            "`SELF` matches nothing when case counts",
        );
        ed::find_toggle(w, SHIP, "case");
        ed::find_toggle(w, SHIP, "regex");
        ed::set_find(w, SHIP, false, r"self\.(cd|grace)\b");
    });
    p.until("I4: the regex has hits", 10, |w| ed::find(w, SHIP).2 > 0);
    p.act(2, "I4: regex option", |w, r| {
        let t = ORIG.lock().unwrap().clone();
        let want = t.matches("self.cd").count() + t.matches("self.grace").count();
        let n = ed::find(w, SHIP).2;
        r.ok(n == want, format!("{n} regex hits, expected {want}"));
        ed::set_find(w, SHIP, false, "(");
    });
    p.until("I4: a bad pattern says why", 10, |w| {
        ed::find_flags(w, SHIP).3.is_some()
    });
    p.act(2, "I4: the bad pattern has no hits and an error", |w, r| {
        r.ok(ed::find(w, SHIP).2 == 0, "no hits for a bad pattern");
        ed::find_toggle(w, SHIP, "regex");
        ed::set_find(w, SHIP, false, "grace");
    });
    key(p, &[COMMAND, ALT], KeyCode::KeyF);
    p.act(2, "I4: Cmd+Opt+F opens replace", |w, _| {
        ed::set_find(w, SHIP, true, "wait");
    });
    key(p, &[COMMAND, ALT], KeyCode::Enter);
    p.until("I4: Replace all", 10, |w| {
        !doc_text(w, SHIP).contains("grace")
    });
    p.act(
        2,
        "I4: Replace all changed every hit and nothing else",
        |w, r| {
            let want = ORIG.lock().unwrap().replace("grace", "wait");
            r.ok(doc_text(w, SHIP) == want, "every `grace` became `wait`");
        },
    );
    key(p, &[], KeyCode::Escape);
    p.act(2, "I4: Esc closes the bar", |w, r| {
        r.ok(!ed::find(w, SHIP).0, "the bar is closed");
        put_back(w, SHIP);
    });
}

fn prompts(p: &mut Prog) {
    // go to line
    p.act(2, "I4: Ctrl+G", |w, _| ed::focus(w));
    key(p, &[CTRL], KeyCode::KeyG);
    p.until("I4: the go-to-line box opens", 10, |w| {
        ed::prompt(w).is_some_and(|p| p.0 == "Goto")
    });
    p.act(2, "I4: line 30", |w, _| ed::set_prompt(w, "30"));
    key(p, &[], KeyCode::Enter);
    p.act(2, "I4: the caret is on line 30", |w, r| {
        let t = doc_text(w, SHIP);
        let at = ed::sels(w, SHIP).last().map_or(0, |s| s.1);
        let line = t[..at].matches('\n').count() + 1;
        r.ok(line == 30, format!("go to line 30 → line {line}"));
    });
    // project search
    key(p, &[COMMAND, SHIFT], KeyCode::KeyF);
    p.until("I4: the project search opens", 10, |w| {
        ed::prompt(w).is_some_and(|p| p.0 == "Project")
    });
    p.act(2, "I4: search the project", |w, _| {
        ed::set_prompt(w, "fire_player")
    });
    key(p, &[], KeyCode::Enter);
    p.until("I4: matches in several files", 20, |w| {
        ed::prompt(w).is_some_and(|p| p.1.len() >= 2)
    });
    p.act(2, "I4: the results name files and lines", |w, r| {
        let (_, rows, _) = ed::prompt(w).unwrap();
        let all: String = rows.iter().map(|x| format!("{} {}\n", x.0, x.1)).collect();
        r.ok(
            all.contains("bullets.gobo") && all.contains("ship.gobo"),
            format!("{} results in bullets and ship", rows.len()),
        );
    });
    key(p, &[], KeyCode::Enter);
    p.until("I4: Enter opens the file at the match", 20, |w| {
        ed::prompt(w).is_none() && ed::rel(w).is_some()
    });
    p.act(2, "I4: the caret is on a match", |w, r| {
        let rel = ed::rel(w).unwrap();
        let l = caret_line(w, &rel);
        r.ok(l.contains("fire_player"), format!("{rel}: {l:?}"));
    });
    // quick open
    key(p, &[COMMAND], KeyCode::KeyP);
    p.until("I4: quick open", 10, |w| {
        ed::prompt(w).is_some_and(|p| p.0 == "QuickOpen")
    });
    p.act(2, "I4: type a part of a file name", |w, r| {
        let (_, rows, _) = ed::prompt(w).unwrap();
        r.ok(
            rows.len() >= 8,
            format!("every project file is listed ({} rows)", rows.len()),
        );
        ed::set_prompt(w, "dir");
    });
    p.until("I4: the list narrows to the director", 10, |w| {
        ed::prompt(w).is_some_and(|p| p.1.first().is_some_and(|x| x.0.contains("director.gobo")))
    });
    key(p, &[], KeyCode::Enter);
    p.until("I4: quick open opened director.gobo", 20, |w| {
        ed::rel(w).as_deref() == Some("scripts/director.gobo")
    });
    p.act(2, "I4: back to ship.gobo", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: SHIP.into(),
            line: None,
        });
    });
    p.until("I4: ship.gobo", 10, |w| ed::rel(w).as_deref() == Some(SHIP));
}

fn memory(p: &mut Prog) {
    p.act(2, "I4: a caret and a scroll in ship.gobo", |w, _| {
        ed::focus(w);
        place(w, SHIP, "fn message", 4);
        ed::scroll_by(w, SHIP, -80.0);
    });
    p.act(4, "I4: remember them", |w, r| {
        let s = ed::scroll(w, SHIP);
        SCROLL.store(s.y.to_bits() as u64, Ordering::SeqCst);
        MARK.store(ed::sels(w, SHIP)[0].1, Ordering::SeqCst);
        r.ok(
            s.y > 20.0,
            format!("the wheel scrolled the text ({} px)", s.y),
        );
        w.write_message(StudioCommand::OpenDocument {
            rel: BULLETS.into(),
            line: None,
        });
    });
    p.until("I4: bullets.gobo in the editor", 10, |w| {
        ed::rel(w).as_deref() == Some(BULLETS)
    });
    p.act(2, "I4: back", |w, r| {
        let l = caret_line(w, BULLETS);
        r.ok(
            l.contains("fire_player"),
            format!("bullets.gobo kept its own caret ({l:?})"),
        );
        w.write_message(StudioCommand::OpenDocument {
            rel: SHIP.into(),
            line: None,
        });
    });
    p.until("I4: ship.gobo again", 10, |w| {
        ed::rel(w).as_deref() == Some(SHIP)
    });
    p.act(6, "I4: the tab remembers its caret and scroll", |w, r| {
        let s = ed::scroll(w, SHIP);
        r.ok(
            f32::from_bits(SCROLL.load(Ordering::SeqCst) as u32) - s.y < 1.0 && s.y > 20.0,
            format!("the scroll is where it was ({} px)", s.y),
        );
        r.ok(
            ed::sels(w, SHIP)[0].1 == MARK.load(Ordering::SeqCst),
            "the caret is where it was",
        );
    });
}

/// Keystrokes with the completion list open and the analysis made slow: the main schedule's share
/// of a keystroke's frame stays under the budget.
fn budget(p: &mut Prog) {
    use std::sync::Arc;
    let samples = Arc::new(Mutex::new(Vec::<f64>::new()));
    p.act(
        2,
        "I4: the list open on `self.`, the analysis slow",
        |w, _| {
            put_back(w, SHIP);
            ed::focus(w);
            place(
                w,
                SHIP,
                "fn reload(var self) {",
                "fn reload(var self) {".len(),
            );
            ed::enter(w, SHIP);
            let mut rt = w.non_send_mut::<crate::scripts::ScriptRuntime>();
            rt.set_delay(500);
            rt.debounce = std::time::Duration::ZERO;
        },
    );
    typed(p, SHIP, "self.");
    p.until("I4: the list is open", 20, |w| ed::completion(w).is_some());
    let letters = ['c', 'o', 'o', 'l', 'd', 'o', 'w', 'n'];
    for i in 0..41 {
        let samples = samples.clone();
        p.act(0, "I4: a keystroke with the list open", move |w, r| {
            if i > 0 {
                samples.lock().unwrap().push(super::frame_ms());
            }
            if i < 40 {
                // type and delete: the list stays open and refilters on every key
                let c = letters[i % letters.len()];
                if i % 2 == 0 {
                    super::chord(w, &[], code(c), true);
                    super::chord(w, &[], code(c), false);
                } else {
                    super::chord(w, &[], KeyCode::Backspace, true);
                    super::chord(w, &[], KeyCode::Backspace, false);
                }
            }
            let _ = r;
        });
    }
    p.act(4, "I4: the budget holds with the popup open", move |w, r| {
        let mut v = samples.lock().unwrap().clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let pct = |q: f64| v[((v.len() as f64 * q) as usize).min(v.len() - 1)];
        let (p50, p95, max) = (pct(0.5), pct(0.95), v[v.len() - 1]);
        eprintln!("I4 keystroke frames with the list open and a slow analysis: p50 {p50:.1} ms, p95 {p95:.1} ms, max {max:.1} ms ({} keys)", v.len());
        r.ok(
            p95 < super::i3::KEYSTROKE_P95_MS,
            format!("p95 of {} keystrokes with the list open and 500 ms analyses is {p95:.1} ms (p50 {p50:.1}, max {max:.1}); the budget is {} ms", v.len(), super::i3::KEYSTROKE_P95_MS),
        );
        r.ok(ed::completion(w).is_some(), "the list stayed open through the keys");
        let mut rt = w.non_send_mut::<crate::scripts::ScriptRuntime>();
        rt.set_delay(0);
        rt.debounce = std::time::Duration::from_millis(300);
    });
    key(p, &[], KeyCode::Escape);
    p.act(2, "I4: back to the original", |w, _| put_back(w, SHIP));
}

fn wesl(p: &mut Prog, shots: &Option<PathBuf>) {
    p.act(2, "I4: open the shader", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: SHARD.into(),
            line: None,
        });
    });
    p.until("I4: shard.wesl is in the editor", 30, |w| {
        ed::rel(w).as_deref() == Some(SHARD) && !ed::spans(w).is_empty()
    });
    p.act(6, "I4: the shader is coloured", |w, r| {
        ed::focus(w);
        let t = doc_text(w, SHARD);
        let cases: &[(&str, &str, TokenClass)] = &[
            ("import bevy_prism", "import", TokenClass::KeywordDecl),
            ("fn spectrum", "fn", TokenClass::KeywordDecl),
            ("var s =", "var", TokenClass::KeywordStorage),
            ("return 0.5", "return", TokenClass::KeywordControl),
            ("vec3<f32>", "vec3", TokenClass::Builtin),
            ("cos(6.28", "cos", TokenClass::Builtin),
            ("6.2831853", "6.2831853", TokenClass::Number),
            ("// A prismatic", "// A prismatic", TokenClass::Comment),
        ];
        for (anchor, needle, class) in cases {
            let Some(a) = t.find(anchor) else {
                r.ok(false, format!("{anchor:?} is in shard.wesl"));
                continue;
            };
            let o = a + anchor.find(needle).unwrap_or(0);
            let got = ed::colour_at(w, o);
            let want = crate::code::rgb(highlight::color(*class));
            r.ok(
                got.is_some_and(|c| close(c, want)),
                format!("WESL {needle:?} is a {class:?} (colour {got:?}, wanted {want:?})"),
            );
        }
        r.ok(
            ed::symbols(w, SHARD).len() >= 2,
            format!(
                "the outline has the functions ({:?})",
                ed::symbols(w, SHARD)
            ),
        );
        let notes = texts_of(w);
        r.ok(
            notes.iter().any(|t| t.contains("wgsl-analyzer")),
            "the status line says which WESL support is on",
        );
    });
    p.shot(shots, "i4-shard-wesl");
    // completion
    p.act(2, "I4: WESL completion: builtins", |w, _| {
        place(
            w,
            SHARD,
            "var s = default_surface();",
            "var s = default_surface();".len(),
        );
        ed::enter(w, SHARD);
    });
    typed(p, SHARD, "norm");
    p.until("I4: `norm` lists builtin functions", 20, |w| {
        ed::completion(w).is_some()
    });
    p.act(2, "I4: normalize is offered", |w, r| {
        let (labels, ..) = ed::completion(w).unwrap();
        r.ok(
            labels.iter().any(|l| l == "normalize"),
            format!("WGSL builtins: {labels:?}"),
        );
    });
    key(p, &[], KeyCode::Escape);
    typed(p, SHARD, "malize s");
    p.act(2, "I4: keywords, types and imported items", |w, _| {
        ed::enter(w, SHARD);
        ed::type_text(w, SHARD, "v");
    });
    typed(p, SHARD, "ec");
    p.until("I4: `vec` lists the vector types", 20, |w| {
        ed::completion(w).is_some_and(|c| c.0.iter().any(|l| l.starts_with("vec3")))
    });
    key(p, &[], KeyCode::Escape);
    p.act(2, "I4: imported modules' functions", |w, _| {
        ed::enter(w, SHARD);
        ed::type_text(w, SHARD, "s");
    });
    typed(p, SHARD, "hard");
    p.act(2, "I4: `shard::` is the material's bindings", |w, _| {
        ed::type_text(w, SHARD, ":");
        ed::type_text(w, SHARD, ":");
    });
    p.until("I4: the material's bindings are offered", 20, |w| {
        ed::completion(w).is_some_and(|c| c.0.iter().any(|l| l == "params"))
    });
    key(p, &[], KeyCode::Tab);
    typed(p, SHARD, ".");
    p.until(
        "I4: the material's parameters are offered after `params.`",
        20,
        |w| ed::completion(w).is_some_and(|c| c.0.iter().any(|l| l == "hue")),
    );
    key(p, &[], KeyCode::Escape);
    p.act(2, "I4: back to the original", |w, _| {
        let o = fs::read_to_string(session(w).root().join(SHARD)).unwrap_or_default();
        ed::set_text(w, SHARD, &o);
    });
    // toggle comment
    p.act(2, "I4: Cmd+/ in WESL", |w, _| {
        place(w, SHARD, "var s = default_surface();", 4);
    });
    key(p, &[COMMAND], KeyCode::Slash);
    p.act(2, "I4: `//` comments the WESL line", |w, r| {
        let l = caret_line(w, SHARD);
        r.ok(l.trim_start().starts_with("// var s"), format!("{l:?}"));
    });
    key(p, &[COMMAND], KeyCode::Slash);
    // diagnostics on save
    p.act(2, "I4: a mistake in the shader, saved", |w, _| {
        let o = fs::read_to_string(session(w).root().join(SHARD)).unwrap_or_default();
        let bad = o.replace("s.alpha = 1.0;", "s.alpha = missing_name;");
        ed::set_text(w, SHARD, &bad);
        w.write_message(StudioCommand::Save);
    });
    p.until("I4: the error is found and mapped to its line", 30, |w| {
        ed::diags(w, SHARD).iter().any(|d| d.1 == "Error")
    });
    p.act(
        4,
        "I4: the diagnostic is on the line of the mistake",
        |w, r| {
            let d = ed::diags(w, SHARD);
            let line = doc_text(w, SHARD)
                .lines()
                .position(|l| l.contains("missing_name"))
                .map_or(0, |i| i + 1);
            r.ok(
                d.iter().any(|x| x.0 == line && x.1 == "Error"),
                format!("the error is on line {line} ({d:?})"),
            );
            r.ok(ed::squiggles(w) >= 1, "the line is underlined");
            let o = fs::read_to_string(session(w).root().join(SHARD)).unwrap_or_default();
            let _ = o;
        },
    );
    p.act(2, "I4: fix it and save again", |w, _| {
        let t = doc_text(w, SHARD).replace("missing_name", "1.0");
        ed::set_text(w, SHARD, &t);
        w.write_message(StudioCommand::Save);
    });
    p.until("I4: the shader is clean", 30, |w| {
        ed::diags(w, SHARD).iter().all(|d| d.1 != "Error")
    });
    p.act(2, "I4: done with the shader", |w, r| {
        r.ok(
            ed::diags(w, SHARD).iter().all(|d| d.1 != "Error"),
            "no error left",
        );
    });
}

/// The other text files the editor opens: RON, TOML, JSON and Markdown are coloured by the same
/// theme table, and a path in a RON string opens its file on Cmd+click.
fn file_types(p: &mut Prog, shots: &Option<PathBuf>) {
    const ARENA: &str = "assets/levels/arena.scene.ron";
    const PREFAB: &str = "assets/prefabs/ship.prefab.ron";
    p.act(2, "I4: open the arena scene as text", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: ARENA.into(),
            line: Some(1),
        });
    });
    p.until("I4: the scene is in the editor", 30, |w| {
        ed::rel(w).as_deref() == Some(ARENA) && !ed::spans(w).is_empty()
    });
    p.act(6, "I4: RON is coloured by role", |w, r| {
        ed::focus(w);
        let cases: &[(&str, &str, TokenClass)] = &[
            ("// The arena", "// The arena", TokenClass::Comment),
            ("role: Level", "role", TokenClass::Property),
            ("role: Level", "Level", TokenClass::EnumMember),
            ("name: \"Arena\"", "\"Arena\"", TokenClass::String),
            ("version: 1", "1", TokenClass::Number),
            ("\"Camera3d\": ()", "\"Camera3d\"", TokenClass::Type),
            (
                "\"Tonemapping\": AcesFitted",
                "AcesFitted",
                TokenClass::EnumMember,
            ),
            ("Custom(Srgba(", "Custom", TokenClass::Type),
        ];
        coloured(w, ARENA, cases, r);
        no_plain_words(w, ARENA, r);
    });
    p.shot(shots, "i4-ron");
    p.act(2, "I4: scroll down to the prefab reference", |w, _| {
        ed::scroll_by(w, ARENA, -30.0 * 17.0);
    });
    p.until("I4: the prefab reference is on screen", 10, |w| {
        let at = off(w, ARENA, "prefabs/ship.prefab.ron");
        ed::colour_at(w, at).is_some()
    });
    p.act(2, "I4: an asset path in a string is a link", |w, r| {
        let cases: &[(&str, &str, TokenClass)] = &[(
            "of: \"prefabs/ship.prefab.ron\"",
            "\"prefabs/ship.prefab.ron\"",
            TokenClass::Link,
        )];
        coloured(w, ARENA, cases, r);
        no_plain_words(w, ARENA, r);
    });
    p.act(2, "I4: Cmd+click on a prefab path opens it", |w, _| {
        let at = off(w, ARENA, "prefabs/ship.prefab.ron") + 4;
        ed::click(w, ARENA, at, true, false, 1);
    });
    p.until("I4: the prefab is open", 30, |w| {
        session(w).docs().active() == Some(PREFAB)
    });
    p.act(2, "I4: the prefab opened", |w, r| {
        r.ok(
            session(w).docs().get(PREFAB).is_some(),
            "Cmd+click on `prefabs/ship.prefab.ron` opened that file",
        );
    });
    for (rel, cases) in [
        (
            "Prism.toml",
            vec![
                ("[project]", "project", TokenClass::Namespace),
                ("name          = \"volley\"", "name", TokenClass::Property),
                (
                    "name          = \"volley\"",
                    "\"volley\"",
                    TokenClass::String,
                ),
                ("format = 1", "1", TokenClass::Number),
                (
                    "# the manifest format",
                    "# the manifest format",
                    TokenClass::Comment,
                ),
                ("= \"stock\"", "\"stock\"", TokenClass::String),
            ],
        ),
        (
            ".prism/schema/game.json",
            vec![
                ("\"kind\": \"Value\"", "\"kind\"", TokenClass::Property),
                ("\"kind\": \"Value\"", "\"Value\"", TokenClass::String),
                ("\"items\": false", "false", TokenClass::Constant),
            ],
        ),
        (
            "README.md",
            vec![
                ("# Volley", "# Volley", TokenClass::Heading),
                ("**Prism**", "**Prism**", TokenClass::Emphasis),
                (
                    "![gameplay](docs/img/volley-5.png)",
                    "docs/img/volley-5.png",
                    TokenClass::Link,
                ),
            ],
        ),
    ] {
        let first = cases[0].0;
        let name = rel;
        p.act(2, "I4: open a text file", move |w, _| {
            w.write_message(StudioCommand::OpenDocument {
                rel: name.into(),
                line: Some(1),
            });
        });
        p.until("I4: it is in the editor", 30, move |w| {
            // (the colours of a big file come a moment after its text)
            ed::rel(w).as_deref() == Some(name)
                && !ed::spans(w).is_empty()
                && doc_text(w, name)
                    .find(first)
                    .is_some_and(|at| ed::colour_at(w, at).is_some())
        });
        p.act(6, "I4: it is coloured by role", move |w, r| {
            coloured(w, name, &cases, r);
            if !name.ends_with(".md") {
                no_plain_words(w, name, r);
            }
        });
        p.shot(
            shots,
            if name == "Prism.toml" {
                "i4-toml"
            } else if name == "README.md" {
                "i4-md"
            } else {
                "i4-json"
            },
        );
    }
}

fn coloured(w: &mut World, rel: &str, cases: &[(&str, &str, TokenClass)], r: &mut Report) {
    let t = doc_text(w, rel);
    for (anchor, needle, class) in cases {
        let Some(a) = t.find(anchor) else {
            r.ok(false, format!("{anchor:?} is in {rel}"));
            continue;
        };
        let o = a + anchor.find(needle).unwrap_or(0);
        let got = ed::colour_at(w, o);
        let want = crate::code::rgb(highlight::color(*class));
        r.ok(
            got.is_some_and(|c| close(c, want)),
            format!("{rel}: {needle:?} is a {class:?} (colour {got:?}, wanted {want:?})"),
        );
    }
}

/// No word of the visible text is left in the plain colour (punctuation has its own).
fn no_plain_words(w: &mut World, rel: &str, r: &mut Report) {
    let plain = [
        highlight::color(TokenClass::Ident),
        highlight::color(TokenClass::Other),
    ];
    let bad: Vec<String> = ed::spans(w)
        .into_iter()
        .filter(|(t, c)| {
            t.chars().any(|ch| ch.is_alphanumeric())
                && plain.iter().any(|p| close(*c, crate::code::rgb(*p)))
        })
        .map(|(t, _)| t)
        .take(5)
        .collect();
    r.ok(
        bad.is_empty(),
        format!("{rel}: no word falls back to the plain colour ({bad:?})"),
    );
}
