//! Highlighting for the code editor (I4): the one theme table, the Gobo lexer and the merge with
//! gobo-lsp's semantic tokens.
//!
//! Every token of a text gets a [`TokenClass`]: the semantic tokens of gobo-lsp say what an
//! identifier *is* (a function, a parameter, a field, a type of the host), and the lexer here covers
//! the rest (keywords split by role, strings with their escapes and `{}` interpolations and format
//! specs, colour literals, doc comments, operators, punctuation, paths) and is the fallback for an
//! identifier the analysis does not resolve. The WESL lexer is in `wesl_lang` and speaks the same
//! vocabulary.
//!
//! [`color`] is the theme: ONE table, a dark palette tuned to the Studio's surfaces (the editor
//! paints [`BG`], the darkest field colour). A test keeps every pairing at WCAG contrast 4.5 or
//! better. Swapping the theme is replacing [`color`] and [`BG`].

use crate::script::{ScriptToken, TokenClass as C};

/// The editor surface (`field.bg.edit` of the Studio theme).
pub const BG: [u8; 3] = [0x14, 0x16, 0x1c];

/// Every class, for the theme tests and the legend.
pub const ALL: &[C] = &[
    C::Keyword,
    C::KeywordControl,
    C::KeywordDecl,
    C::KeywordStorage,
    C::Type,
    C::TypeParam,
    C::Namespace,
    C::Function,
    C::Method,
    C::Macro,
    C::Builtin,
    C::Parameter,
    C::Variable,
    C::Property,
    C::Constant,
    C::EnumMember,
    C::Number,
    C::ColorLit,
    C::String,
    C::StringEscape,
    C::Interpolation,
    C::FormatSpec,
    C::Comment,
    C::DocComment,
    C::Operator,
    C::Punctuation,
    C::Ident,
    C::Decorator,
    C::Link,
    C::Heading,
    C::Emphasis,
    C::Code,
    C::Other,
];

/// The text colour of a class, sRGB bytes. The whole theme is this table.
pub const fn color(c: C) -> [u8; 3] {
    match c {
        // purple: control flow; lavender: the other keywords; pink: declarations; coral: storage
        C::KeywordControl => [0xc7, 0x92, 0xea],
        C::Keyword => [0xa9, 0xa1, 0xe1],
        C::KeywordDecl => [0xff, 0x7e, 0xb6],
        C::KeywordStorage => [0xf7, 0x8c, 0x6c],
        // yellow: types; sky: paths; blue: functions; teal: what the language/host provides
        C::Type => [0xff, 0xcb, 0x6b],
        C::TypeParam => [0xe8, 0xc2, 0x7a],
        C::Namespace => [0x7d, 0xcf, 0xff],
        C::Function => [0x82, 0xaa, 0xff],
        C::Method => [0x7f, 0xb4, 0xff],
        C::Macro => [0xc7, 0x92, 0xea],
        C::Builtin => [0x4f, 0xd6, 0xbe],
        // peach: parameters; pale blue: locals; rose: fields
        C::Parameter => [0xf9, 0xa9, 0x8b],
        C::Variable => [0xc8, 0xd3, 0xf5],
        C::Property => [0xee, 0x9a, 0xa5],
        // orange: constants and numbers; mint: variants; green: strings
        C::Constant => [0xff, 0x9e, 0x64],
        C::EnumMember => [0x73, 0xda, 0xca],
        C::Number => [0xff, 0x9e, 0x64],
        C::ColorLit => [0xff, 0x9a, 0xc1],
        C::String => [0x9e, 0xce, 0x6a],
        C::StringEscape => [0x89, 0xdd, 0xff],
        C::Interpolation => [0xff, 0x9e, 0x64],
        C::FormatSpec => [0xc3, 0xe8, 0x8d],
        C::Comment => [0x7a, 0x84, 0x9c],
        C::DocComment => [0x93, 0xa0, 0xbe],
        C::Operator => [0x89, 0xdd, 0xff],
        C::Decorator => [0xd7, 0xa1, 0xff],
        // links: vivid cyan (the clickable); Markdown: headings amber, emphasis sand, code sage
        C::Link => [0x2d, 0xb8, 0xff],
        C::Heading => [0xff, 0xa6, 0x6c],
        C::Emphasis => [0xe5, 0xc0, 0x7b],
        C::Code => [0xa8, 0xd8, 0x8a],
        // plain on purpose: brackets, commas and identifiers nothing resolved
        C::Punctuation => [0x8d, 0x96, 0xa8],
        C::Ident | C::Other => [0xd4, 0xd9, 0xe4],
    }
}

/// The classes the theme leaves plain on purpose: a token of these is not "uncoloured".
pub const fn is_plain(c: C) -> bool {
    matches!(c, C::Punctuation | C::Ident | C::Other)
}

fn lin(v: u8) -> f32 {
    let c = f32::from(v) / 255.0;
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG relative luminance.
pub fn luminance(c: [u8; 3]) -> f32 {
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// WCAG contrast ratio of two sRGB colours.
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

// ---- Gobo keywords ---------------------------------------------------------------------------

/// The class of a Gobo keyword by role.
pub fn keyword_class(word: &str) -> Option<C> {
    Some(match word {
        "if" | "else" | "while" | "for" | "loop" | "match" | "return" | "break" | "continue"
        | "wait_until" => C::KeywordControl,
        "fn" | "struct" | "enum" | "trait" | "impl" | "validate" => C::KeywordDecl,
        "let" | "var" | "export" | "data" => C::KeywordStorage,
        "use" | "as" | "in" | "and" | "or" | "not" => C::Keyword,
        _ => return None,
    })
}

/// A word that declares when a name follows it (`coro tick()`, `message Hit`).
fn contextual_decl(word: &str) -> bool {
    matches!(
        word,
        "coro" | "system" | "component" | "resource" | "message" | "event" | "test"
    )
}

// ---- shared pieces of the lexers -------------------------------------------------------------

/// The end of the number that starts at `i`: digits, `_`, one fraction (a `.` followed by a digit,
/// so `1..3` stays a range), an exponent, a hex literal, a type suffix (`1u`, `2.0f`).
pub fn number_end(b: &[u8], mut i: usize) -> usize {
    if b[i] == b'0' && matches!(b.get(i + 1), Some(b'x' | b'X')) {
        i += 2;
        while i < b.len() && (b[i].is_ascii_hexdigit() || b[i] == b'_') {
            i += 1;
        }
    } else {
        while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'_') {
            i += 1;
        }
        if b.get(i) == Some(&b'.') && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
            i += 1;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'_') {
                i += 1;
            }
        }
        if matches!(b.get(i), Some(b'e' | b'E')) {
            let mut j = i + 1;
            if matches!(b.get(j), Some(b'+' | b'-')) {
                j += 1;
            }
            if b.get(j).is_some_and(u8::is_ascii_digit) {
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                i = j;
            }
        }
    }
    // a type suffix (`u`, `i`, `f`, `h`, `u32`, `f32`)
    if matches!(b.get(i), Some(b'u' | b'i' | b'f' | b'h')) {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if !b
            .get(j)
            .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
        {
            i = j;
        }
    }
    i
}

/// The operator or punctuation token that starts at `i` (`text[i]` is neither a letter, a digit,
/// a quote nor whitespace): its length and class.
pub fn op_or_punct(text: &str, i: usize) -> (usize, C) {
    let rest = &text[i..];
    for op in [
        "..=", "<<=", ">>=", "=>", "->", "||", "&&", "??", "?=", "..", "==", "!=", "<=", ">=",
        "+=", "-=", "*=", "/=", "%=", "<<", ">>", "|=", "&=", "^=", "++", "--",
    ] {
        if rest.starts_with(op) {
            return (op.len(), C::Operator);
        }
    }
    if rest.starts_with("::") {
        return (2, C::Punctuation);
    }
    let c = rest.chars().next().unwrap_or(' ');
    let class = match c {
        '+' | '-' | '*' | '/' | '%' | '=' | '<' | '>' | '!' | '?' | '&' | '|' | '^' | '~' => {
            C::Operator
        }
        _ => C::Punctuation,
    };
    (c.len_utf8(), class)
}

fn is_const_name(w: &str) -> bool {
    w.len() > 1
        && w.chars().any(|c| c.is_ascii_uppercase())
        && w.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

// ---- the Gobo lexer --------------------------------------------------------------------------

/// Every token of a Gobo text but whitespace, classified lexically (the fallback and the base the
/// semantic tokens refine).
pub fn gobo_lex(text: &str) -> Vec<ScriptToken> {
    let b = text.as_bytes();
    let mut out: Vec<ScriptToken> = Vec::new();
    // brace depth inside each open `{}` of a string
    let mut interp: Vec<u32> = Vec::new();
    // the last significant token (byte range)
    let mut prev: Option<(usize, usize)> = None;
    let mut i = 0;
    macro_rules! push {
        ($s:expr, $e:expr, $c:expr) => {{
            out.push(ScriptToken {
                start: $s,
                end: $e,
                class: $c,
            });
            prev = Some(($s, $e));
        }};
    }
    while i < b.len() {
        let c = b[i];
        match c {
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            b'/' if b.get(i + 1) == Some(&b'/') => {
                let e = text[i..].find('\n').map_or(b.len(), |n| i + n);
                let doc = text[i..e].starts_with("///") && !text[i..e].starts_with("////");
                push!(i, e, if doc { C::DocComment } else { C::Comment });
                i = e;
            }
            b'"' => i = string(text, i, i, false, &mut interp, &mut out, &mut prev),
            b'{' if !interp.is_empty() => {
                *interp.last_mut().unwrap() += 1;
                push!(i, i + 1, C::Punctuation);
                i += 1;
            }
            b'}' if interp.last() == Some(&0) => {
                // closes an interpolation: the string goes on
                out.push(ScriptToken {
                    start: i,
                    end: i + 1,
                    class: C::Interpolation,
                });
                i = string(text, i + 1, i + 1, true, &mut interp, &mut out, &mut prev);
            }
            b'}' if !interp.is_empty() => {
                *interp.last_mut().unwrap() -= 1;
                push!(i, i + 1, C::Punctuation);
                i += 1;
            }
            b':' if interp.last() == Some(&0) && b.get(i + 1) != Some(&b':') => {
                let mut j = i;
                while j < b.len() && !matches!(b[j], b'}' | b'\n' | b'"') {
                    j += 1;
                }
                push!(i, j, C::FormatSpec);
                i = j;
            }
            b'#' if {
                let d = b[i + 1..]
                    .iter()
                    .take_while(|c| c.is_ascii_hexdigit())
                    .count();
                (d == 6 || d == 8)
                    && !b
                        .get(i + 1 + d)
                        .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
            } =>
            {
                let mut j = i + 1;
                while j < b.len() && b[j].is_ascii_hexdigit() {
                    j += 1;
                }
                push!(i, j, C::ColorLit);
                i = j;
            }
            b'@' => {
                let mut j = i + 1;
                while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                    j += 1;
                }
                push!(i, j, C::Decorator);
                i = j;
            }
            b'0'..=b'9' => {
                // the digits after `a.` are a tuple index, not a number with a fraction
                let after_dot = prev.is_some_and(|(s, e)| &text[s..e] == "." && e == i);
                let j = if after_dot {
                    let mut j = i;
                    while j < b.len() && b[j].is_ascii_digit() {
                        j += 1;
                    }
                    j
                } else {
                    number_end(b, i)
                };
                push!(i, j, C::Number);
                i = j;
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let mut j = i;
                while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                    j += 1;
                }
                let class = gobo_word(text, i, j, prev);
                push!(i, j, class);
                i = j;
            }
            _ => {
                let (n, class) = op_or_punct(text, i);
                push!(i, i + n, class);
                i += n;
            }
        }
    }
    out
}

/// A string piece: from `from` (the opening quote, or the byte after the `}` that closes an
/// interpolation) up to the closing quote or the next `{`. Returns where the lexing goes on.
fn string(
    text: &str,
    from: usize,
    seg_start: usize,
    cont: bool,
    interp: &mut Vec<u32>,
    out: &mut Vec<ScriptToken>,
    prev: &mut Option<(usize, usize)>,
) -> usize {
    let b = text.as_bytes();
    let mut i = if cont { from } else { from + 1 };
    let mut seg = seg_start;
    let flush = |out: &mut Vec<ScriptToken>, s: usize, e: usize, c: C| {
        if s < e {
            out.push(ScriptToken {
                start: s,
                end: e,
                class: c,
            });
        }
    };
    while i < b.len() {
        match b[i] {
            b'\\' => {
                flush(out, seg, i, C::String);
                let e =
                    (i + 1 + text[i + 1..].chars().next().map_or(0, char::len_utf8)).min(b.len());
                flush(out, i, e, C::StringEscape);
                i = e;
                seg = e;
            }
            b'"' => {
                flush(out, seg, i + 1, C::String);
                if cont {
                    interp.pop();
                }
                *prev = Some((seg, i + 1));
                return i + 1;
            }
            b'{' => {
                flush(out, seg, i, C::String);
                flush(out, i, i + 1, C::Interpolation);
                if !cont {
                    interp.push(0);
                }
                *prev = Some((i, i + 1));
                return i + 1;
            }
            b'\n' => {
                // unterminated: the line ends the string
                flush(out, seg, i, C::String);
                if cont {
                    interp.pop();
                }
                return i;
            }
            _ => i += 1,
        }
    }
    flush(out, seg, b.len(), C::String);
    if cont {
        interp.pop();
    }
    b.len()
}

/// The lexical class of the word `text[s..e]`, from what comes before and after it.
fn gobo_word(text: &str, s: usize, e: usize, prev: Option<(usize, usize)>) -> C {
    let word = &text[s..e];
    let before = prev.map_or("", |(a, z)| &text[a..z]);
    let after = text[e..].trim_start_matches([' ', '\t']);
    let next = after.chars().next();
    let upper = word.chars().next().is_some_and(char::is_uppercase);
    if before == "." {
        return if next == Some('(') {
            C::Method
        } else if upper {
            C::Type
        } else {
            C::Property
        };
    }
    if matches!(word, "true" | "false") {
        return C::Constant;
    }
    if word == "self" {
        return C::Parameter;
    }
    if let Some(k) = keyword_class(word) {
        return k;
    }
    if contextual_decl(word)
        && before != "::"
        && before != "("
        && next.is_some_and(|c| c.is_alphabetic() || c == '_')
    {
        return C::KeywordDecl;
    }
    if before == "@" {
        return C::Decorator;
    }
    if after.starts_with("::") {
        return if upper { C::Type } else { C::Namespace };
    }
    if next == Some('(') {
        return if upper { C::Type } else { C::Function };
    }
    if is_const_name(word) {
        return C::Constant;
    }
    if upper {
        return C::Type;
    }
    C::Ident
}

// ---- semantic tokens -------------------------------------------------------------------------

/// The class of one of gobo-lsp's semantic tokens: its type name, its modifier bits (the legend's
/// order) and the word.
pub fn from_semantic(ty: &str, mods: u32, word: &str) -> C {
    let documentation = mods & (1 << 7) != 0;
    match ty {
        "keyword" => keyword_class(word).unwrap_or(C::Keyword),
        "type" | "class" | "struct" | "interface" | "enum" => C::Type,
        "typeParameter" => C::TypeParam,
        "namespace" => C::Namespace,
        "function" | "method" => {
            if ty == "method" {
                C::Method
            } else {
                C::Function
            }
        }
        "macro" => C::Macro,
        "parameter" => C::Parameter,
        "variable" => C::Variable,
        "property" | "event" => C::Property,
        "enumMember" => C::EnumMember,
        "number" => C::Number,
        "string" => C::String,
        "comment" => {
            if documentation {
                C::DocComment
            } else {
                C::Comment
            }
        }
        "operator" => C::Operator,
        "decorator" => C::Decorator,
        _ => C::Other,
    }
}

/// The lexical tokens refined by the semantic ones: an identifier-like token the analysis
/// classified takes its class. Literals, comments, keywords and punctuation stay lexical.
pub fn merge(lex: Vec<ScriptToken>, semantic: &[ScriptToken]) -> Vec<ScriptToken> {
    let by_start: std::collections::HashMap<usize, C> =
        semantic.iter().map(|t| (t.start, t.class)).collect();
    lex.into_iter()
        .map(|mut t| {
            let refinable = matches!(
                t.class,
                C::Ident
                    | C::Type
                    | C::Function
                    | C::Method
                    | C::Namespace
                    | C::Property
                    | C::Constant
                    | C::Variable
                    | C::Parameter
                    | C::EnumMember
            );
            if refinable
                && let Some(&c) = by_start.get(&t.start)
                && !matches!(
                    c,
                    C::Other | C::Keyword | C::KeywordControl | C::KeywordDecl
                )
            {
                t.class = c;
            }
            t
        })
        .collect()
}

/// The Gobo tokens of `text` for the editor: lexical, refined by the semantic ones.
pub fn gobo_tokens(text: &str, semantic: &[ScriptToken]) -> Vec<ScriptToken> {
    merge(gobo_lex(text), semantic)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes(text: &str) -> Vec<(&str, C)> {
        gobo_lex(text)
            .into_iter()
            .map(|t| (&text[t.start..t.end], t.class))
            .collect()
    }

    #[test]
    fn every_pairing_has_contrast() {
        for &c in ALL {
            let r = contrast(color(c), BG);
            assert!(r >= 4.5, "{c:?} has contrast {r:.2} on the editor surface");
        }
    }

    #[test]
    fn classes_have_distinct_colours_where_it_matters() {
        let distinct = [
            C::KeywordControl,
            C::KeywordDecl,
            C::KeywordStorage,
            C::Type,
            C::Function,
            C::Parameter,
            C::Property,
            C::String,
            C::Comment,
            C::Namespace,
        ];
        for (i, a) in distinct.iter().enumerate() {
            for b in &distinct[i + 1..] {
                assert_ne!(color(*a), color(*b), "{a:?} and {b:?} share a colour");
            }
        }
    }

    #[test]
    fn lexes_roles() {
        let t = classes(
            "@on(update)\nfn tick(var self, dt: float) {\n  let x = math::max(1, 2.5) // hi\n}",
        );
        let get = |w: &str| t.iter().find(|(s, _)| *s == w).map(|(_, c)| *c);
        assert_eq!(get("fn"), Some(C::KeywordDecl));
        assert_eq!(get("var"), Some(C::KeywordStorage));
        assert_eq!(get("let"), Some(C::KeywordStorage));
        assert_eq!(get("self"), Some(C::Parameter));
        assert_eq!(get("tick"), Some(C::Function));
        assert_eq!(get("math"), Some(C::Namespace));
        assert_eq!(get("max"), Some(C::Function));
        assert_eq!(get("2.5"), Some(C::Number));
        assert_eq!(get("// hi"), Some(C::Comment));
        assert_eq!(get("@on"), Some(C::Decorator));
        assert_eq!(get("="), Some(C::Operator));
        assert_eq!(get("{"), Some(C::Punctuation));
    }

    #[test]
    fn lexes_strings_with_interpolation_and_escapes() {
        let src = r#"log::info("a\n{self.speed:0.0} b {x} \"q\"")"#;
        let t = classes(src);
        assert!(t.contains(&("\\n", C::StringEscape)), "{t:?}");
        assert!(t.contains(&("{", C::Interpolation)), "{t:?}");
        assert!(t.contains(&("}", C::Interpolation)), "{t:?}");
        assert!(t.contains(&(":0.0", C::FormatSpec)), "{t:?}");
        assert!(t.contains(&("speed", C::Property)), "{t:?}");
        assert!(t.contains(&("x", C::Ident)), "{t:?}");
        assert!(t.contains(&("\\\"", C::StringEscape)), "{t:?}");
        assert!(
            t.iter().any(|(s, c)| *c == C::String && s.contains(" b ")),
            "{t:?}"
        );
    }

    #[test]
    fn colour_literals_and_ranges() {
        let t = classes("let c = #a78bfa80\nfor i in 0..3 { }\nlet v = a.0");
        assert!(t.contains(&("#a78bfa80", C::ColorLit)), "{t:?}");
        assert!(t.contains(&("0", C::Number)));
        assert!(t.contains(&("..", C::Operator)));
        assert!(t.contains(&("3", C::Number)));
    }

    #[test]
    fn doc_comments_and_contextual_words() {
        let t = classes("/// docs\ncoro spawn_wave() { }\nlet m = Phase::Playing");
        assert!(t.contains(&("/// docs", C::DocComment)));
        assert!(t.contains(&("coro", C::KeywordDecl)));
        assert!(t.contains(&("Phase", C::Type)));
        assert!(t.contains(&("Playing", C::Type)));
    }

    #[test]
    fn semantic_refines_identifiers_only() {
        let text = "fn f(a: float) { a }";
        let lex = gobo_lex(text);
        let sem = vec![ScriptToken {
            start: 5,
            end: 6,
            class: C::Parameter,
        }];
        let m = merge(lex, &sem);
        let a = m.iter().find(|t| t.start == 5).unwrap();
        assert_eq!(a.class, C::Parameter);
        let f = m.iter().find(|t| t.start == 0).unwrap();
        assert_eq!(f.class, C::KeywordDecl);
    }

    #[test]
    fn covers_every_non_whitespace_byte() {
        let src = include_str!("../tests/fixtures/ship.gobo");
        let toks = gobo_lex(src);
        let mut covered = vec![false; src.len()];
        for t in &toks {
            for c in &mut covered[t.start..t.end] {
                *c = true;
            }
        }
        for (i, ch) in src.char_indices() {
            if !ch.is_whitespace() {
                assert!(covered[i], "byte {i} ({ch:?}) is in no token");
            }
        }
    }
}
