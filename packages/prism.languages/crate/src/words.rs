//! The texts: the `.lang` file, plurals and values, and which language answers.
use std::collections::BTreeMap;

/// One `.lang` file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Language {
    /// `pt-BR`, from the name of the file.
    pub code: String,
    /// What it calls itself (`language = Português`).
    pub name: String,
    /// The one that is written first (`source = yes`): what another language lacks comes from it.
    pub source: bool,
    texts: BTreeMap<String, String>,
}

fn is_key(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

impl Language {
    /// Reads `key = text` lines; the errors say the line.
    pub fn parse(code: &str, file: &str) -> (Language, Vec<String>) {
        let mut l = Language { code: code.into(), name: code.into(), ..Default::default() };
        let mut wrong = Vec::new();
        for (i, line) in file.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, text)) = line.split_once('=').map(|(k, t)| (k.trim(), t.trim())) else {
                wrong.push(format!("line {}: `key = text` expected", i + 1));
                continue;
            };
            match key {
                "language" => l.name = text.into(),
                "source" => l.source = text == "yes",
                _ if !is_key(key) => wrong.push(format!("line {}: `{key}`: a key has letters, digits, `.`, `_` and `-`", i + 1)),
                _ => {
                    if l.texts.insert(key.into(), text.replace("\\n", "\n")).is_some() {
                        wrong.push(format!("line {}: `{key}` is there twice", i + 1));
                    }
                }
            }
        }
        (l, wrong)
    }

    /// The text of a key for a count: `fish.zero` for none if it is written, else the form the language wants.
    fn text(&self, key: &str, count: Option<f64>) -> Option<&str> {
        let of = |form: &str| self.texts.get(&format!("{key}.{form}"));
        count
            .and_then(|n| of("zero").filter(|_| n == 0.0).or_else(|| of(form(&self.code, n))))
            .or_else(|| self.texts.get(key))
            .or_else(|| of("other"))
            .map(String::as_str)
    }
}

/// `pt-BR` -> `pt`.
fn base(code: &str) -> &str {
    code.split(['-', '_']).next().unwrap_or(code)
}

/// Which plural form a language uses for a number (Unicode's rules, for the languages games are made in).
fn form(code: &str, n: f64) -> &'static str {
    let whole = n.fract() == 0.0;
    let i = n.abs().trunc() as u64;
    let (d, h) = (i % 10, i % 100);
    let few = (2..=4).contains(&d) && !(12..=14).contains(&h);
    match base(code) {
        "ja" | "zh" | "ko" | "vi" | "th" | "id" | "ms" => "other",
        "fr" => if i < 2 { "one" } else { "other" },
        "pt" => if if code.ends_with("PT") { n == 1.0 } else { i < 2 } { "one" } else { "other" },
        "ru" | "uk" | "be" => match () {
            _ if !whole => "other",
            _ if d == 1 && h != 11 => "one",
            _ if few => "few",
            _ => "many",
        },
        "sr" | "hr" | "bs" => match () {
            _ if !whole => "other",
            _ if d == 1 && h != 11 => "one",
            _ if few => "few",
            _ => "other",
        },
        "pl" => match () {
            _ if !whole => "other",
            _ if i == 1 => "one",
            _ if few => "few",
            _ => "many",
        },
        "cs" | "sk" => match () {
            _ if !whole => "many",
            _ if i == 1 => "one",
            _ if (2..=4).contains(&i) => "few",
            _ => "other",
        },
        "ar" => match () {
            _ if !whole => "other",
            _ if i == 0 => "zero",
            _ if i == 1 => "one",
            _ if i == 2 => "two",
            _ if (3..=10).contains(&h) => "few",
            _ if h >= 11 => "many",
            _ => "other",
        },
        _ => if n == 1.0 { "one" } else { "other" },
    }
}

/// `fish.caught(n=3, who=Ana)` -> the key and its values.
fn call(text: &str) -> Option<(&str, Vec<(&str, &str)>)> {
    let (key, values) = match text.split_once('(') {
        Some((key, rest)) => (key, rest.strip_suffix(')')?),
        None => (text, ""),
    };
    let mut args: Vec<(&str, &str)> = Vec::new();
    // a comma inside a value ("Ana, the Bold") is one: what starts a value is `name=`
    let mut rest = values;
    while !rest.is_empty() {
        let (name, value) = rest.split_once('=')?;
        let end = value.match_indices(", ").map(|(i, _)| i).find(|&i| value[i + 2..].split_once('=').is_some_and(|(n, _)| is_key(n)));
        args.push((name.trim(), &value[..end.unwrap_or(value.len())]));
        rest = end.map_or("", |i| &value[i + 2..]);
    }
    is_key(key).then_some((key, args))
}

/// Writes the values into `{name}`; a brace that names none stays.
fn fill(text: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        match after.split_once('}').and_then(|(name, tail)| Some((args.iter().find(|a| a.0 == name)?.1, tail))) {
            Some((value, tail)) => {
                out.push_str(value);
                rest = tail;
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out + rest
}

/// Every language of the game and the one that speaks.
#[derive(Clone, Debug, Default)]
pub struct Words {
    pub languages: Vec<Language>,
    /// The code of the one that speaks.
    pub current: String,
}

impl Words {
    pub fn get(&self, code: &str) -> Option<&Language> {
        self.languages.iter().find(|l| l.code == code)
    }

    /// The one that is written first: `source = yes`, else English, else the first file.
    pub fn source(&self) -> Option<&Language> {
        (self.languages.iter().find(|l| l.source)).or_else(|| self.languages.iter().find(|l| base(&l.code) == "en")).or(self.languages.first())
    }

    /// The language of the game for somebody whose system speaks `wanted` (`pt_PT.UTF-8`): the same, or another of its family.
    pub fn closest(&self, wanted: &str) -> Option<&Language> {
        let wanted = wanted.split('.').next().unwrap_or(wanted).replace('_', "-");
        let same = |f: &dyn Fn(&str) -> bool| self.languages.iter().find(|l| f(&l.code));
        same(&|c| c.eq_ignore_ascii_case(&wanted))
            .or_else(|| same(&|c| c.eq_ignore_ascii_case(base(&wanted))))
            .or_else(|| same(&|c| base(c).eq_ignore_ascii_case(base(&wanted))))
    }

    /// The text for `key` or `key(name=value, …)`; `None`: no language has it.
    pub fn say(&self, what: &str) -> Option<String> {
        let (key, args) = call(what)?;
        let count = args.iter().find(|a| a.0 == "n").and_then(|a| a.1.trim().parse().ok());
        let text = (self.get(&self.current)).into_iter().chain(self.closest(base(&self.current))).chain(self.source()).find_map(|l| l.text(key, count))?;
        Some(fill(text, &args))
    }

    /// The keys a language lacks, compared with the source. Plural forms count as one text.
    pub fn missing(&self, code: &str) -> Vec<String> {
        let (Some(l), Some(source)) = (self.get(code), self.source()) else { return Vec::new() };
        let bare = |key: &str| {
            let plural = key.rsplit_once('.').filter(|(k, f)| ["zero", "one", "two", "few", "many"].contains(f) && source.texts.contains_key(&format!("{k}.other")));
            plural.map_or(key, |(k, _)| k).trim_end_matches(".other").to_string()
        };
        let mut keys: Vec<String> = source.texts.keys().map(|k| bare(k)).collect();
        keys.dedup();
        keys.retain(|k| l.text(k, None).is_none());
        keys
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: &str = "language = English\nplay = Play\nfish.one = {who} caught one fish\nfish.other = {who} caught {n} fish\nonly = Only here";
    const PT: &str = "# o primeiro\nlanguage = Português\nsource = yes\nplay = Jogar\nfish.zero = {who} não pegou nada\nfish.one = {who} pegou {n} peixe\nfish.other = {who} pegou {n} peixes\ntwo = a\\nb";

    fn words(current: &str) -> Words {
        let languages = [("en", EN), ("pt-BR", PT)].map(|(c, t)| {
            let (l, wrong) = Language::parse(c, t);
            assert!(wrong.is_empty(), "{wrong:?}");
            l
        });
        Words { languages: languages.into(), current: current.into() }
    }

    #[test]
    fn a_text_has_values_and_plurals() {
        let w = words("pt-BR");
        let say = |t: &str| w.say(t).unwrap();
        assert_eq!(say("play"), "Jogar");
        assert_eq!(say("fish(n=0, who=Ana)"), "Ana não pegou nada");
        assert_eq!(say("fish(n=1, who=Ana)"), "Ana pegou 1 peixe");
        assert_eq!(say("fish(n=12, who=Ana, a Brava)"), "Ana, a Brava pegou 12 peixes");
        assert_eq!(say("two"), "a\nb");
        assert_eq!(words("en").say("fish(n=1, who=Bo)").unwrap(), "Bo caught one fish");
    }

    #[test]
    fn what_a_language_lacks_comes_from_the_source() {
        let w = words("en");
        assert_eq!(w.say("two").as_deref(), Some("a\nb"));
        assert_eq!(w.say("nothing"), None);
        assert_eq!(w.missing("en"), ["two"]);
        assert!(w.missing("pt-BR").is_empty());
        assert_eq!(words("pt-BR").say("only"), None, "the source lacks nothing: this is a mistake to see");
    }

    #[test]
    fn the_player_gets_the_closest_language() {
        let w = words("en");
        for (system, code) in [("pt-BR", "pt-BR"), ("pt_PT.UTF-8", "pt-BR"), ("PT", "pt-BR"), ("en-GB", "en")] {
            assert_eq!(w.closest(system).map(|l| l.code.as_str()), Some(code), "{system}");
        }
        assert!(w.closest("de-DE").is_none());
        assert_eq!(w.source().unwrap().code, "pt-BR");
    }

    #[test]
    fn plural_forms_are_those_of_the_language() {
        for (code, n, want) in [
            ("ru", 1.0, "one"), ("ru", 11.0, "many"), ("ru", 22.0, "few"), ("ru", 25.0, "many"), ("ru", 1.5, "other"),
            ("pl", 1.0, "one"), ("pl", 21.0, "many"), ("pl", 3.0, "few"), ("cs", 5.0, "other"),
            ("fr", 0.0, "one"), ("pt-BR", 0.0, "one"), ("pt-PT", 0.0, "other"), ("en", 0.0, "other"), ("ja", 1.0, "other"),
            ("ar", 2.0, "two"), ("ar", 103.0, "few"), ("ar", 100.0, "other"), ("de", 1.0, "one"),
        ] {
            assert_eq!(form(code, n), want, "{code} {n}");
        }
    }

    #[test]
    fn a_wrong_line_is_told() {
        let (_, wrong) = Language::parse("en", "play = Play\njust words\na b = c\nplay = Again");
        assert_eq!(wrong.len(), 3, "{wrong:?}");
        assert!(wrong[0].starts_with("line 2") && wrong[2].contains("twice"));
    }
}
