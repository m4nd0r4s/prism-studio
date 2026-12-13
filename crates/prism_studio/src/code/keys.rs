//! The code editor's keymap: a key event as a [`Cmd`]. A pure function, so it is tested and the
//! observer can tell which keys the editor takes (the rest, `Cmd+K`, `Cmd+S`, `Cmd+Z`, reach the
//! shell).

use bevy::input::keyboard::{Key, KeyCode};
use prism_studio_core::editor::Motion;

/// The modifiers held with a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    /// Cmd on macOS, Ctrl elsewhere.
    pub cmd: bool,
    /// Ctrl on macOS (Ctrl elsewhere is `cmd`).
    pub ctrl: bool,
    /// Option / Alt.
    pub alt: bool,
    /// Shift.
    pub shift: bool,
}

/// A key press, with its modifiers.
#[derive(Clone, Debug)]
pub struct KeyEv {
    /// The logical key.
    pub key: Key,
    /// The physical key.
    pub code: KeyCode,
    /// The text it types, if any.
    pub text: Option<String>,
    /// The modifiers.
    pub mods: Mods,
}

/// What a key does in the editor.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    /// Typed text.
    Type(String),
    /// Enter.
    Enter,
    /// Tab.
    Tab,
    /// Shift+Tab.
    BackTab,
    /// Backspace.
    Backspace,
    /// Delete the word before.
    BackspaceWord,
    /// Delete to the start of the line.
    BackspaceLine,
    /// Delete.
    Delete,
    /// A caret motion, extending the selection when the flag is set.
    Move(Motion, bool),
    /// PageUp (-1) or PageDown (1).
    Page(i32, bool),
    /// Select everything.
    SelectAll,
    /// Copy.
    Copy,
    /// Cut.
    Cut,
    /// Paste.
    Paste,
    /// Toggle line comments.
    Comment,
    /// Indent the lines.
    Indent,
    /// Outdent the lines.
    Outdent,
    /// Move the lines up (`true`) or down.
    MoveLines(bool),
    /// Duplicate the lines.
    Duplicate,
    /// Delete the lines.
    DeleteLines,
    /// Add the next occurrence of the selection.
    AddNext,
    /// Select every occurrence.
    SelectOccurrences,
    /// Open the find bar (`true`: with replace).
    Find(bool),
    /// The next match (`true`) or the previous.
    FindNext(bool),
    /// Cmd+P.
    QuickOpen,
    /// Cmd+Shift+O.
    Outline,
    /// Ctrl+G.
    GotoLine,
    /// Cmd+Shift+F.
    ProjectSearch,
    /// F12.
    Definition,
    /// Shift+F12.
    References,
    /// F2.
    Rename,
    /// Ctrl+Space.
    Complete,
    /// Cmd+.
    Actions,
    /// Cmd+Shift+Space.
    Signature,
    /// Fold the block at the caret.
    Fold,
    /// Unfold the block at the caret.
    Unfold,
    /// Esc.
    Escape,
}

fn letter(ev: &KeyEv, c: char) -> bool {
    match &ev.key {
        Key::Character(s) if s.is_ascii() => {
            s.chars().next().is_some_and(|x| x.eq_ignore_ascii_case(&c))
        }
        Key::Character(_) => {
            let code = match c {
                'a' => KeyCode::KeyA,
                'c' => KeyCode::KeyC,
                'x' => KeyCode::KeyX,
                'v' => KeyCode::KeyV,
                'd' => KeyCode::KeyD,
                'f' => KeyCode::KeyF,
                'g' => KeyCode::KeyG,
                'l' => KeyCode::KeyL,
                'o' => KeyCode::KeyO,
                'p' => KeyCode::KeyP,
                'k' => KeyCode::KeyK,
                _ => return false,
            };
            ev.code == code
        }
        _ => false,
    }
}

fn is_ch(ev: &KeyEv, chars: &[&str]) -> bool {
    match &ev.key {
        Key::Character(s) => chars.contains(&s.as_str()),
        _ => false,
    }
}

/// The command a key press is, on macOS (`mac`) or elsewhere.
pub fn command_of(ev: &KeyEv, mac: bool) -> Option<Cmd> {
    let m = ev.mods;
    let sh = m.shift;
    // Cmd (Ctrl off macOS) chords
    if m.cmd && !m.ctrl {
        if m.alt {
            if is_ch(ev, &["[", "{"]) || ev.code == KeyCode::BracketLeft {
                return Some(Cmd::Fold);
            }
            if is_ch(ev, &["]", "}"]) || ev.code == KeyCode::BracketRight {
                return Some(Cmd::Unfold);
            }
            if letter(ev, 'f') || ev.code == KeyCode::KeyF {
                return Some(Cmd::Find(true));
            }
        }
        if !m.alt {
            if letter(ev, 'a') {
                return Some(Cmd::SelectAll);
            }
            if letter(ev, 'c') {
                return Some(Cmd::Copy);
            }
            if letter(ev, 'x') {
                return Some(Cmd::Cut);
            }
            if letter(ev, 'v') {
                return Some(Cmd::Paste);
            }
            if is_ch(ev, &["/", "?"]) || ev.code == KeyCode::Slash {
                return Some(Cmd::Comment);
            }
            if letter(ev, 'd') && !sh {
                return Some(Cmd::AddNext);
            }
            if letter(ev, 'l') && sh {
                return Some(Cmd::SelectOccurrences);
            }
            if letter(ev, 'f') {
                return Some(if sh {
                    Cmd::ProjectSearch
                } else {
                    Cmd::Find(false)
                });
            }
            if letter(ev, 'g') {
                return Some(if mac {
                    Cmd::FindNext(!sh)
                } else {
                    Cmd::GotoLine
                });
            }
            if letter(ev, 'p') && !sh {
                return Some(Cmd::QuickOpen);
            }
            if letter(ev, 'o') && sh {
                return Some(Cmd::Outline);
            }
            if letter(ev, 'k') && sh {
                return Some(Cmd::DeleteLines);
            }
            if is_ch(ev, &["]", "}"]) || ev.code == KeyCode::BracketRight {
                return Some(Cmd::Indent);
            }
            if is_ch(ev, &["[", "{"]) || ev.code == KeyCode::BracketLeft {
                return Some(Cmd::Outdent);
            }
            if ev.key == Key::Space {
                return Some(if sh { Cmd::Signature } else { Cmd::Complete });
            }
            if is_ch(ev, &["."]) || ev.code == KeyCode::Period {
                return Some(Cmd::Actions);
            }
        }
    }
    if m.ctrl && !m.cmd && mac {
        if letter(ev, 'g') {
            return Some(Cmd::GotoLine);
        }
        if ev.key == Key::Space {
            return Some(Cmd::Complete);
        }
    }
    // the line and word keys
    let word = if mac { m.alt } else { m.cmd };
    let line = mac && m.cmd;
    match ev.key {
        Key::F12 => {
            return Some(if sh { Cmd::References } else { Cmd::Definition });
        }
        Key::F2 => return Some(Cmd::Rename),
        Key::F3 => return Some(Cmd::FindNext(!sh)),
        Key::Escape => return Some(Cmd::Escape),
        Key::Enter if !m.cmd => return Some(Cmd::Enter),
        Key::Tab if !m.cmd && !m.alt && !m.ctrl => {
            return Some(if sh { Cmd::BackTab } else { Cmd::Tab });
        }
        Key::Backspace => {
            return Some(if line {
                Cmd::BackspaceLine
            } else if word {
                Cmd::BackspaceWord
            } else {
                Cmd::Backspace
            });
        }
        Key::Delete => return Some(Cmd::Delete),
        Key::ArrowUp if m.alt && !m.cmd && !sh => return Some(Cmd::MoveLines(true)),
        Key::ArrowDown if m.alt && !m.cmd && !sh => return Some(Cmd::MoveLines(false)),
        Key::ArrowUp | Key::ArrowDown if m.alt && !m.cmd && sh => return Some(Cmd::Duplicate),
        Key::ArrowLeft => {
            let mv = if line {
                Motion::LineStart
            } else if word {
                Motion::WordLeft
            } else {
                Motion::Left
            };
            return Some(Cmd::Move(mv, sh));
        }
        Key::ArrowRight => {
            let mv = if line {
                Motion::LineEnd
            } else if word {
                Motion::WordRight
            } else {
                Motion::Right
            };
            return Some(Cmd::Move(mv, sh));
        }
        Key::ArrowUp => {
            let mv = if m.cmd {
                Motion::DocStart
            } else {
                Motion::Up(1)
            };
            return Some(Cmd::Move(mv, sh));
        }
        Key::ArrowDown => {
            let mv = if m.cmd {
                Motion::DocEnd
            } else {
                Motion::Down(1)
            };
            return Some(Cmd::Move(mv, sh));
        }
        Key::Home => {
            let mv = if m.cmd {
                Motion::DocStart
            } else {
                Motion::LineStart
            };
            return Some(Cmd::Move(mv, sh));
        }
        Key::End => {
            let mv = if m.cmd {
                Motion::DocEnd
            } else {
                Motion::LineEnd
            };
            return Some(Cmd::Move(mv, sh));
        }
        Key::PageUp => return Some(Cmd::Page(-1, sh)),
        Key::PageDown => return Some(Cmd::Page(1, sh)),
        _ => {}
    }
    // typed text (Alt types characters on macOS; AltGr is Ctrl+Alt elsewhere)
    if !m.cmd && (mac || !m.ctrl || m.alt) {
        if let Some(t) = &ev.text
            && !t.is_empty()
            && !t.chars().any(char::is_control)
        {
            return Some(Cmd::Type(t.clone()));
        }
        if ev.key == Key::Space {
            return Some(Cmd::Type(" ".into()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(key: Key, code: KeyCode, text: Option<&str>, mods: Mods) -> KeyEv {
        KeyEv {
            key,
            code,
            text: text.map(str::to_string),
            mods,
        }
    }
    fn ch(c: &str, code: KeyCode, mods: Mods) -> KeyEv {
        ev(Key::Character(c.into()), code, Some(c), mods)
    }
    const CMD: Mods = Mods {
        cmd: true,
        ctrl: false,
        alt: false,
        shift: false,
    };

    #[test]
    fn chords_map_to_commands() {
        let c = |e: &KeyEv| command_of(e, true);
        assert_eq!(c(&ch("a", KeyCode::KeyA, CMD)), Some(Cmd::SelectAll));
        assert_eq!(c(&ch("/", KeyCode::Slash, CMD)), Some(Cmd::Comment));
        assert_eq!(c(&ch("f", KeyCode::KeyF, CMD)), Some(Cmd::Find(false)));
        assert_eq!(
            c(&ch("f", KeyCode::KeyF, Mods { alt: true, ..CMD })),
            Some(Cmd::Find(true))
        );
        assert_eq!(
            c(&ch("F", KeyCode::KeyF, Mods { shift: true, ..CMD })),
            Some(Cmd::ProjectSearch)
        );
        assert_eq!(c(&ch("p", KeyCode::KeyP, CMD)), Some(Cmd::QuickOpen));
        assert_eq!(
            c(&ch("o", KeyCode::KeyO, Mods { shift: true, ..CMD })),
            Some(Cmd::Outline)
        );
        let ctrl = Mods {
            cmd: false,
            ctrl: true,
            ..CMD
        };
        assert_eq!(c(&ch("g", KeyCode::KeyG, ctrl)), Some(Cmd::GotoLine));
        // the shell's chords are not the editor's
        assert_eq!(c(&ch("k", KeyCode::KeyK, CMD)), None);
        assert_eq!(c(&ch("s", KeyCode::KeyS, CMD)), None);
        assert_eq!(c(&ch("z", KeyCode::KeyZ, CMD)), None);
    }

    #[test]
    fn typing_and_motion() {
        let none = Mods::default();
        assert_eq!(
            command_of(&ch("a", KeyCode::KeyA, none), true),
            Some(Cmd::Type("a".into()))
        );
        assert_eq!(
            command_of(&ev(Key::Space, KeyCode::Space, Some(" "), none), true),
            Some(Cmd::Type(" ".into()))
        );
        let alt = Mods { alt: true, ..none };
        assert_eq!(
            command_of(&ev(Key::ArrowLeft, KeyCode::ArrowLeft, None, alt), true),
            Some(Cmd::Move(Motion::WordLeft, false))
        );
        assert_eq!(
            command_of(&ev(Key::ArrowLeft, KeyCode::ArrowLeft, None, CMD), true),
            Some(Cmd::Move(Motion::LineStart, false))
        );
        let shift = Mods {
            shift: true,
            ..none
        };
        assert_eq!(
            command_of(&ev(Key::Tab, KeyCode::Tab, None, shift), true),
            Some(Cmd::BackTab)
        );
        assert_eq!(
            command_of(&ev(Key::F12, KeyCode::F12, None, shift), true),
            Some(Cmd::References)
        );
        // Cmd+letter types nothing
        assert_eq!(command_of(&ch("q", KeyCode::KeyQ, CMD), true), None);
    }
}
