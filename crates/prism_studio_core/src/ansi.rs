//! ANSI SGR text (what `--message-format=json-diagnostic-rendered-ansi` puts in a diagnostic's
//! `rendered`) as styled runs, for the Build output (docs/studio-ux.md §10.2). Only colours and
//! bold are kept; everything else (cursor moves, other escapes) is dropped.

/// The 16 base colours; the 256-colour and truecolour forms fold into them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
}

/// A run of text with one style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub fg: Option<Color>,
    pub bold: bool,
}

fn base(n: u32) -> Option<Color> {
    Some(match n % 8 {
        0 => Color::Black,
        1 => Color::Red,
        2 => Color::Green,
        3 => Color::Yellow,
        4 => Color::Blue,
        5 => Color::Magenta,
        6 => Color::Cyan,
        _ => Color::White,
    })
}

/// A 256-colour index as a base colour (the cube and the greys fold to the nearest hue).
fn xterm(n: u32) -> Option<Color> {
    match n {
        0..=15 => base(n),
        16..=231 => {
            let n = n - 16;
            let (r, g, b) = (n / 36, (n / 6) % 6, n % 6);
            let max = r.max(g).max(b);
            if max == 0 {
                return Some(Color::Black);
            }
            let on = |c: u32| c * 2 >= max.max(1) && c > 0;
            Some(match (on(r), on(g), on(b)) {
                (true, false, false) => Color::Red,
                (false, true, false) => Color::Green,
                (true, true, false) => Color::Yellow,
                (false, false, true) => Color::Blue,
                (true, false, true) => Color::Magenta,
                (false, true, true) => Color::Cyan,
                _ => Color::White,
            })
        }
        _ => None,
    }
}

/// Splits `s` into runs. Escapes that are not colours or bold are removed; the text is kept whole.
pub fn parse(s: &str) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let (mut fg, mut bold) = (None, false);
    let mut text = String::new();
    let flush = |out: &mut Vec<Span>, text: &mut String, fg: Option<Color>, bold: bool| {
        if !text.is_empty() {
            out.push(Span {
                text: std::mem::take(text),
                fg,
                bold,
            });
        }
    };
    let mut it = s.chars().peekable();
    while let Some(ch) = it.next() {
        if ch != '\u{1b}' {
            text.push(ch);
            continue;
        }
        if it.peek() != Some(&'[') {
            continue;
        }
        it.next();
        let mut params = String::new();
        let mut last = ' ';
        for c in it.by_ref() {
            if ('\u{20}'..='\u{3f}').contains(&c) {
                params.push(c);
            } else {
                last = c;
                break;
            }
        }
        if last != 'm' {
            continue;
        }
        flush(&mut out, &mut text, fg, bold);
        let codes: Vec<u32> = if params.is_empty() {
            vec![0]
        } else {
            params.split(';').map(|p| p.parse().unwrap_or(0)).collect()
        };
        let mut i = 0;
        while i < codes.len() {
            match codes[i] {
                0 => {
                    fg = None;
                    bold = false;
                }
                1 => bold = true,
                22 => bold = false,
                30..=37 => fg = base(codes[i] - 30),
                39 => fg = None,
                90..=97 => fg = base(codes[i] - 90),
                38 => match codes.get(i + 1) {
                    Some(5) => {
                        fg = codes.get(i + 2).and_then(|n| xterm(*n));
                        i += 2;
                    }
                    Some(2) => {
                        fg = None;
                        i += 4;
                    }
                    _ => {}
                },
                _ => {}
            }
            i += 1;
        }
    }
    flush(&mut out, &mut text, fg, bold);
    out
}

/// The text without any escape.
pub fn strip(s: &str) -> String {
    parse(s).into_iter().map(|s| s.text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_bold_and_reset() {
        let spans = parse("\u{1b}[0m\u{1b}[1m\u{1b}[38;5;9merror[E0308]\u{1b}[0m: mismatched\n");
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].text, "error[E0308]");
        assert_eq!((spans[0].fg, spans[0].bold), (Some(Color::Red), true));
        assert_eq!(spans[1].text, ": mismatched\n");
        assert_eq!((spans[1].fg, spans[1].bold), (None, false));
    }

    #[test]
    fn basic_and_bright_codes_and_blue_arrows() {
        let s = parse("\u{1b}[33mwarning\u{1b}[0m \u{1b}[94m-->\u{1b}[0m x");
        assert_eq!(s[0].fg, Some(Color::Yellow));
        assert_eq!(s[2].fg, Some(Color::Blue));
        assert_eq!(strip("\u{1b}[1;31mhi\u{1b}[0m"), "hi");
    }

    #[test]
    fn xterm_cube_folds_to_hues() {
        assert_eq!(xterm(9), Some(Color::Red));
        assert_eq!(xterm(12), Some(Color::Blue));
        assert_eq!(xterm(196), Some(Color::Red));
        assert_eq!(xterm(46), Some(Color::Green));
    }

    #[test]
    fn other_escapes_are_dropped_and_text_is_kept() {
        assert_eq!(strip("a\u{1b}[2Kb\u{1b}[?25lx c"), "abx c");
        assert_eq!(strip("plain"), "plain");
    }
}
