//! The tiny arithmetic a kit's numbers are written in: `"w/2 + 0.6"`, `"roof(w*0.2, -d*0.1) + 1"`.
//!
//! Numbers, `+ - * /`, brackets, the variables of the building (`w` width, `d` depth, `h` height, `top` the highest point of its walls and roof) and
//! `roof(x, z)`, the height of the roof surface over that spot of the building's plan (so a chimney can stand on a roof of any shape).
use serde::Deserialize;

/// A number of a kit: a plain number or an expression in a string.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Num {
    N(f32),
    S(String),
}

impl Default for Num {
    fn default() -> Self {
        Num::N(0.0)
    }
}

impl From<f32> for Num {
    fn from(v: f32) -> Self {
        Num::N(v)
    }
}

/// What an expression can ask about the building it is written for.
pub trait Scope {
    fn var(&self, name: &str) -> Option<f32>;
    fn roof(&self, x: f32, z: f32) -> f32;
}

impl Num {
    pub fn eval(&self, scope: &dyn Scope) -> Result<f32, String> {
        match self {
            Num::N(v) => Ok(*v),
            Num::S(s) => eval(s, scope),
        }
    }
}

pub fn eval(src: &str, scope: &dyn Scope) -> Result<f32, String> {
    let mut p = Parser { s: src.as_bytes(), i: 0, scope };
    let v = p.sum()?;
    p.skip();
    if p.i < p.s.len() {
        return Err(format!("`{src}`: unexpected `{}`", &src[p.i..]));
    }
    Ok(v)
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    scope: &'a dyn Scope,
}

impl Parser<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.skip();
        if self.s.get(self.i) == Some(&c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn sum(&mut self) -> Result<f32, String> {
        let mut v = self.product()?;
        loop {
            if self.eat(b'+') {
                v += self.product()?;
            } else if self.eat(b'-') {
                v -= self.product()?;
            } else {
                return Ok(v);
            }
        }
    }
    fn product(&mut self) -> Result<f32, String> {
        let mut v = self.factor()?;
        loop {
            if self.eat(b'*') {
                v *= self.factor()?;
            } else if self.eat(b'/') {
                let d = self.factor()?;
                v = if d == 0.0 { 0.0 } else { v / d };
            } else {
                return Ok(v);
            }
        }
    }
    fn factor(&mut self) -> Result<f32, String> {
        if self.eat(b'-') {
            return Ok(-self.factor()?);
        }
        if self.eat(b'(') {
            let v = self.sum()?;
            return if self.eat(b')') { Ok(v) } else { Err("a bracket is not closed".into()) };
        }
        self.skip();
        let start = self.i;
        while self.i < self.s.len() && (self.s[self.i].is_ascii_alphanumeric() || self.s[self.i] == b'.' || self.s[self.i] == b'_') {
            self.i += 1;
        }
        let word = std::str::from_utf8(&self.s[start..self.i]).unwrap_or("");
        if word.is_empty() {
            return Err(format!("`{}`: a number was expected", String::from_utf8_lossy(self.s)));
        }
        if let Ok(n) = word.parse::<f32>() {
            return Ok(n);
        }
        if word == "roof" && self.eat(b'(') {
            let x = self.sum()?;
            if !self.eat(b',') {
                return Err("roof(x, z) takes two numbers".into());
            }
            let z = self.sum()?;
            if !self.eat(b')') {
                return Err("a bracket is not closed".into());
            }
            return Ok(self.scope.roof(x, z));
        }
        self.scope.var(word).ok_or_else(|| format!("unknown name `{word}`"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct S;
    impl Scope for S {
        fn var(&self, n: &str) -> Option<f32> {
            match n {
                "w" => Some(8.0),
                "d" => Some(6.0),
                _ => None,
            }
        }
        fn roof(&self, x: f32, z: f32) -> f32 {
            4.0 + x * 0.0 + z * 0.0
        }
    }

    #[test]
    fn arithmetic_and_roof() {
        assert_eq!(eval("w/2 + 0.5", &S).unwrap(), 4.5);
        assert_eq!(eval("-d*(1+1)", &S).unwrap(), -12.0);
        assert_eq!(eval("roof(w*0.2, -d) + 1", &S).unwrap(), 5.0);
        assert!(eval("w +", &S).is_err());
        assert!(eval("q", &S).is_err());
    }
}
