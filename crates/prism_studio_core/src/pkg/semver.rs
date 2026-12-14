//! Versions and version requirements (K1), small on purpose: `1.2.3`, `1.2.3-beta.1`, and the
//! requirements `^1.2`, `~1.2.3`, `>=1.0, <2`, `=1.2.3`, `1.2` (a caret, as in Cargo) and `*`.
//!
//! No build metadata, no `||`. A pre-release version only matches a requirement that names a
//! pre-release of the same `major.minor.patch` (Cargo's rule), so `^1.0` never picks `1.1.0-beta`.

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A version, `major.minor.patch` with an optional pre-release tag.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// `beta.1` of `1.0.0-beta.1`.
    pub pre: Option<String>,
}

impl Version {
    pub fn new(major: u64, minor: u64, patch: u64) -> Version {
        Version {
            major,
            minor,
            patch,
            pre: None,
        }
    }

    fn triple(&self) -> (u64, u64, u64) {
        (self.major, self.minor, self.patch)
    }
}

fn parse_num(part: &str, what: &str, whole: &str) -> Result<u64, String> {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!(
            "`{whole}` is not a version: the {what} must be a number"
        ));
    }
    if part.len() > 1 && part.starts_with('0') {
        return Err(format!(
            "`{whole}` is not a version: the {what} has a leading zero"
        ));
    }
    part.parse()
        .map_err(|_| format!("`{whole}` is not a version: the {what} is too large"))
}

fn valid_pre(pre: &str) -> bool {
    !pre.is_empty()
        && pre
            .split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

impl FromStr for Version {
    type Err = String;

    fn from_str(s: &str) -> Result<Version, String> {
        let s = s.trim();
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let parts: Vec<&str> = core.split('.').collect();
        if parts.len() != 3 {
            return Err(format!(
                "`{s}` is not a version: write major.minor.patch, like 1.2.0"
            ));
        }
        let pre = match pre {
            Some(p) if valid_pre(p) => Some(p.to_string()),
            Some(_) => {
                return Err(format!(
                    "`{s}` is not a version: the pre-release tag is not valid"
                ));
            }
            None => None,
        };
        Ok(Version {
            major: parse_num(parts[0], "major", s)?,
            minor: parse_num(parts[1], "minor", s)?,
            patch: parse_num(parts[2], "patch", s)?,
            pre,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(p) = &self.pre {
            write!(f, "-{p}")?;
        }
        Ok(())
    }
}

fn cmp_pre(a: &Option<String>, b: &Option<String>) -> Ordering {
    match (a, b) {
        (None, None) => Ordering::Equal,
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some(a), Some(b)) => {
            let mut x = a.split('.');
            let mut y = b.split('.');
            loop {
                match (x.next(), y.next()) {
                    (None, None) => return Ordering::Equal,
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (Some(p), Some(q)) => {
                        let o = match (p.parse::<u64>(), q.parse::<u64>()) {
                            (Ok(p), Ok(q)) => p.cmp(&q),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => p.cmp(q),
                        };
                        if o != Ordering::Equal {
                            return o;
                        }
                    }
                }
            }
        }
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.triple()
            .cmp(&other.triple())
            .then_with(|| cmp_pre(&self.pre, &other.pre))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Serialize for Version {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Version, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Exact,
    Greater,
    GreaterEq,
    Less,
    LessEq,
    Caret,
    Tilde,
}

/// A partial version: `1`, `1.2` or `1.2.3[-pre]`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Partial {
    major: u64,
    minor: Option<u64>,
    patch: Option<u64>,
    pre: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Comparator {
    op: Op,
    v: Partial,
}

/// One parsed comparator: operator tag, major, optional minor, optional patch, optional pre-release.
type Part = (u8, u64, Option<u64>, Option<u64>, Option<String>);

/// A version requirement: comparators that must all hold.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VersionReq {
    text: String,
    parts: Vec<Part>,
}

impl Comparator {
    fn matches(&self, v: &Version) -> bool {
        let p = &self.v;
        let lo = Version {
            major: p.major,
            minor: p.minor.unwrap_or(0),
            patch: p.patch.unwrap_or(0),
            pre: p.pre.clone(),
        };
        match self.op {
            Op::Exact => {
                v.major == p.major
                    && p.minor.is_none_or(|m| v.minor == m)
                    && p.patch.is_none_or(|x| v.patch == x)
                    && (p.patch.is_none() || v.pre == p.pre)
            }
            Op::Greater => match (p.minor, p.patch) {
                (None, _) => v.major > p.major,
                (Some(m), None) => (v.major, v.minor) > (p.major, m),
                (Some(_), Some(_)) => *v > lo,
            },
            Op::GreaterEq => *v >= lo,
            Op::Less => *v < lo,
            Op::LessEq => match (p.minor, p.patch) {
                (None, _) => v.major <= p.major,
                (Some(m), None) => (v.major, v.minor) <= (p.major, m),
                (Some(_), Some(_)) => *v <= lo,
            },
            Op::Caret => {
                if *v < lo {
                    return false;
                }
                // the first non-zero part may not change
                if p.major > 0 || p.minor.is_none() {
                    v.major == p.major
                } else if p.minor.unwrap_or(0) > 0 || p.patch.is_none() {
                    v.major == 0 && v.minor == p.minor.unwrap_or(0)
                } else {
                    v.major == 0 && v.minor == 0 && v.patch == p.patch.unwrap_or(0)
                }
            }
            Op::Tilde => {
                if *v < lo {
                    return false;
                }
                match p.minor {
                    None => v.major == p.major,
                    Some(m) => v.major == p.major && v.minor == m,
                }
            }
        }
    }

    /// The comparator names a pre-release of exactly this `major.minor.patch`.
    fn allows_pre(&self, v: &Version) -> bool {
        self.v.pre.is_some()
            && self.v.major == v.major
            && self.v.minor == Some(v.minor)
            && self.v.patch == Some(v.patch)
    }
}

fn op_code(op: Op) -> u8 {
    op as u8
}

fn op_of(code: u8) -> Op {
    [
        Op::Exact,
        Op::Greater,
        Op::GreaterEq,
        Op::Less,
        Op::LessEq,
        Op::Caret,
        Op::Tilde,
    ][code as usize]
}

fn parse_partial(s: &str, whole: &str) -> Result<Partial, String> {
    let s = s.trim();
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) if valid_pre(p) => (c, Some(p.to_string())),
        Some(_) => {
            return Err(format!(
                "`{whole}` is not a version requirement: bad pre-release tag in `{s}`"
            ));
        }
        None => (s, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts.is_empty() || parts.len() > 3 {
        return Err(format!(
            "`{whole}` is not a version requirement: `{s}` has too many parts"
        ));
    }
    let num = |i: usize, what| -> Result<Option<u64>, String> {
        match parts.get(i) {
            None => Ok(None),
            Some(&"*") | Some(&"x") => Ok(None),
            Some(p) => parse_num(p, what, whole).map(Some),
        }
    };
    let major = num(0, "major")?.ok_or_else(|| {
        format!("`{whole}` is not a version requirement: the major version is missing")
    })?;
    let minor = num(1, "minor")?;
    if minor.is_none() && parts.len() > 2 {
        return Err(format!(
            "`{whole}` is not a version requirement: `{s}` has a wildcard before the patch"
        ));
    }
    let patch = if minor.is_some() {
        num(2, "patch")?
    } else {
        None
    };
    if pre.is_some() && patch.is_none() {
        return Err(format!(
            "`{whole}` is not a version requirement: a pre-release needs major.minor.patch"
        ));
    }
    Ok(Partial {
        major,
        minor,
        patch,
        pre,
    })
}

impl VersionReq {
    /// Matches every version.
    pub fn any() -> VersionReq {
        VersionReq {
            text: "*".into(),
            parts: Vec::new(),
        }
    }

    /// `=<v>`: exactly this one.
    pub fn exact(v: &Version) -> VersionReq {
        format!("={v}").parse().expect("an exact requirement")
    }

    fn comparators(&self) -> impl Iterator<Item = Comparator> + '_ {
        self.parts
            .iter()
            .map(|(op, major, minor, patch, pre)| Comparator {
                op: op_of(*op),
                v: Partial {
                    major: *major,
                    minor: *minor,
                    patch: *patch,
                    pre: pre.clone(),
                },
            })
    }

    /// Whether `v` satisfies every comparator.
    pub fn matches(&self, v: &Version) -> bool {
        let cs: Vec<Comparator> = self.comparators().collect();
        if !cs.iter().all(|c| c.matches(v)) {
            return false;
        }
        v.pre.is_none() || cs.iter().any(|c| c.allows_pre(v))
    }

    /// The requirement as written.
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl FromStr for VersionReq {
    type Err = String;

    fn from_str(s: &str) -> Result<VersionReq, String> {
        let text = s.trim();
        if text.is_empty() {
            return Err("an empty version requirement (use `*` for any version)".into());
        }
        if text == "*" {
            return Ok(VersionReq::any());
        }
        let mut parts = Vec::new();
        for raw in text.split(',') {
            let raw = raw.trim();
            let (op, rest) = if let Some(r) = raw.strip_prefix(">=") {
                (Op::GreaterEq, r)
            } else if let Some(r) = raw.strip_prefix("<=") {
                (Op::LessEq, r)
            } else if let Some(r) = raw.strip_prefix('>') {
                (Op::Greater, r)
            } else if let Some(r) = raw.strip_prefix('<') {
                (Op::Less, r)
            } else if let Some(r) = raw.strip_prefix('=') {
                (Op::Exact, r)
            } else if let Some(r) = raw.strip_prefix('^') {
                (Op::Caret, r)
            } else if let Some(r) = raw.strip_prefix('~') {
                (Op::Tilde, r)
            } else {
                (Op::Caret, raw)
            };
            let p = parse_partial(rest, text)?;
            parts.push((op_code(op), p.major, p.minor, p.patch, p.pre));
        }
        Ok(VersionReq {
            text: text.to_string(),
            parts,
        })
    }
}

impl fmt::Display for VersionReq {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl Serialize for VersionReq {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.text)
    }
}

impl<'de> Deserialize<'de> for VersionReq {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<VersionReq, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        s.parse().unwrap()
    }

    fn req(s: &str) -> VersionReq {
        s.parse().unwrap()
    }

    #[test]
    fn versions_parse_print_and_order() {
        assert_eq!(v("1.2.3").to_string(), "1.2.3");
        assert_eq!(v("1.0.0-beta.2").to_string(), "1.0.0-beta.2");
        assert!(v("1.0.0-alpha") < v("1.0.0-alpha.1"));
        assert!(v("1.0.0-alpha.1") < v("1.0.0-beta"));
        assert!(v("1.0.0-beta.2") < v("1.0.0-beta.11"));
        assert!(v("1.0.0-rc.1") < v("1.0.0"));
        assert!(v("1.9.0") < v("1.10.0"));
        for bad in ["1", "1.2", "1.2.x", "01.2.3", "1.2.3-", "a.b.c", "1.2.3.4"] {
            assert!(bad.parse::<Version>().is_err(), "{bad}");
        }
        assert!(
            "1.2"
                .parse::<Version>()
                .unwrap_err()
                .contains("major.minor.patch")
        );
    }

    #[test]
    fn caret_follows_cargo() {
        let r = req("^1.2.3");
        assert!(r.matches(&v("1.2.3")) && r.matches(&v("1.9.0")));
        assert!(!r.matches(&v("1.2.2")) && !r.matches(&v("2.0.0")));
        let r = req("^0.2.3");
        assert!(r.matches(&v("0.2.9")) && !r.matches(&v("0.3.0")));
        let r = req("^0.0.3");
        assert!(r.matches(&v("0.0.3")) && !r.matches(&v("0.0.4")));
        // a bare number is a caret
        assert!(req("1.2").matches(&v("1.7.0")) && !req("1.2").matches(&v("2.0.0")));
        assert!(req("^1").matches(&v("1.99.0")) && !req("^1").matches(&v("0.9.0")));
        assert!(req("^0").matches(&v("0.5.0")) && !req("^0").matches(&v("1.0.0")));
    }

    #[test]
    fn tilde_exact_ranges_and_any() {
        let r = req("~1.2.3");
        assert!(r.matches(&v("1.2.9")) && !r.matches(&v("1.3.0")) && !r.matches(&v("1.2.2")));
        assert!(req("~1").matches(&v("1.9.0")) && !req("~1").matches(&v("2.0.0")));
        assert!(req("=1.2.3").matches(&v("1.2.3")) && !req("=1.2.3").matches(&v("1.2.4")));
        let r = req(">=1.0, <2");
        assert!(r.matches(&v("1.5.0")) && !r.matches(&v("2.0.0")) && !r.matches(&v("0.9.0")));
        assert!(req("*").matches(&v("9.9.9")));
        assert!(req(">1.2").matches(&v("1.3.0")) && !req(">1.2").matches(&v("1.2.9")));
        assert!(req("<=1.2").matches(&v("1.2.9")) && !req("<=1.2").matches(&v("1.3.0")));
    }

    #[test]
    fn a_pre_release_only_matches_a_requirement_that_names_it() {
        assert!(!req("^1.0").matches(&v("1.1.0-beta")));
        assert!(req("^1.1.0-beta").matches(&v("1.1.0-beta.2")));
        assert!(req("^1.1.0-beta").matches(&v("1.1.0")));
        assert!(!req("^1.1.0-beta").matches(&v("1.2.0-beta")));
    }

    #[test]
    fn bad_requirements_say_why() {
        for bad in ["", "^", "^a", ">=", "1.2.3.4", "^1.x.3", "^1-beta"] {
            let e = bad.parse::<VersionReq>();
            assert!(e.is_err(), "{bad:?} should not parse");
        }
        assert!(req(">=1.0, <2").to_string().contains("<2"));
    }

    #[test]
    fn serde_goes_through_the_text() {
        let j = serde_json::to_string(&v("1.2.3")).unwrap();
        assert_eq!(j, "\"1.2.3\"");
        let back: VersionReq = serde_json::from_str("\"^1.2\"").unwrap();
        assert_eq!(back, req("^1.2"));
    }
}
