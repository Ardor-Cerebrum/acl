//! Expressions, dimensions and bounded constant evaluation shared by ACL modules.
//! A module consumes its own statements and leaves expressions to this cursor.
pub(crate) mod eval;
#[cfg(all(test, feature = "brep", feature = "electronics"))]
mod grammar;
use crate::{Diagnostic, lexer::Token};
use std::collections::BTreeMap;
type Result<T> = std::result::Result<T, Diagnostic>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Unit {
    Scalar,
    /// A literal in an implicit millimetre context, before its unit is known.
    Bare,
    /// Partdown 2 also permits implicit offsets scaled by a factor.
    LegacyBare,
    Length,
    Angle,
    Mass,
    Voltage,
    Area,
    Density,
    Pressure,
    Torque,
    Speed,
    AnglePerLength,
    LengthPerAngle,
}
impl Unit {
    #[cfg(feature = "brep")]
    pub(crate) fn symbol(self) -> &'static str {
        match self {
            Self::Scalar | Self::Bare | Self::LegacyBare => "1",
            Self::Length => "mm",
            Self::Area => "mm²",
            Self::Angle => "deg",
            Self::Mass => "g",
            Self::Voltage => "V",
            Self::Density => "g/mm³",
            Self::Pressure => "MPa",
            Self::Torque => "Nm",
            Self::Speed => "deg/s",
            Self::AnglePerLength => "deg/mm",
            Self::LengthPerAngle => "mm/deg",
        }
    }

    fn read(word: &str) -> Option<(Self, f64)> {
        use Unit::*;
        Some(match word {
            "mm" => (Length, 1.),
            "cm" => (Length, 10.),
            "m" => (Length, 1000.),
            "inch" => (Length, 25.4),
            "deg" => (Angle, 1.),
            "rad" => (Angle, 180. / std::f64::consts::PI),
            "V" => (Voltage, 1.),
            "mV" => (Voltage, 0.001),
            "g" => (Mass, 1.),
            "kg" => (Mass, 1000.),
            "Nm" => (Torque, 1.),
            "MPa" => (Pressure, 1.),
            "GPa" => (Pressure, 1000.),
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Expr {
    Num(f64, Unit),
    Name(String),
    Text(String),
    List(Vec<Expr>),
    Call(String, Args),
    Binary(String, Box<Expr>, Box<Expr>),
}
#[derive(Default, Clone, Debug)]
pub(crate) struct Args {
    pub pos: Vec<Expr>,
    pub named: BTreeMap<String, Expr>,
    // Calls keep their source dialect when expanded in an importing file.
    pub partdown2: bool,
}
impl Args {
    /// Share argument names and arity with the published ACL 1 signature.
    pub fn validate_signature(&self, sig: &crate::OperationSignature) -> Result<()> {
        self.validate_keys(
            sig.min_positional..=sig.max_positional,
            sig.named.iter().map(|p| p.name),
        )
    }
    pub fn validate(&self, count: std::ops::RangeInclusive<usize>, keys: &[&str]) -> Result<()> {
        self.validate_keys(count, keys.iter().copied())
    }
    fn validate_keys<'a>(
        &self,
        count: std::ops::RangeInclusive<usize>,
        keys: impl Iterator<Item = &'a str> + Clone,
    ) -> Result<()> {
        if !count.contains(&self.pos.len()) {
            return Err(Diagnostic::new(format!(
                "expected {count:?} positional arguments, got {}",
                self.pos.len()
            )));
        }
        if let Some(k) = self
            .named
            .keys()
            .find(|k| !keys.clone().any(|key| key == k.as_str()))
        {
            return Err(Diagnostic::new(format!("unknown argument '{k}'")).choices(keys));
        }
        Ok(())
    }
    pub fn get(&self, k: &str) -> Result<&Expr> {
        self.named
            .get(k)
            .ok_or_else(|| Diagnostic::new(format!("expected '{k}'")))
    }
    pub fn opt(&self, k: &str) -> Option<&Expr> {
        self.named.get(k)
    }
}
pub(crate) struct Parser<'a> {
    tokens: &'a [Token<'a>],
    i: usize,
    literal: Unit,
}
impl<'a> Parser<'a> {
    pub(crate) fn new(tokens: &'a [Token<'a>], header: &crate::SourceHeader) -> Self {
        let literal = if header.dialect == "partdown 2" {
            Unit::LegacyBare
        } else {
            Unit::Bare
        };
        Self {
            tokens,
            i: crate::document::body_start(tokens),
            literal,
        }
    }
    pub(crate) fn current(&self) -> Token<'a> {
        self.tokens[self.i]
    }
    pub(crate) fn at(&self, s: &str) -> bool {
        self.current().text == s
    }
    pub(crate) fn eat(&mut self, s: &str) -> bool {
        if self.at(s) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    pub(crate) fn need(&mut self, s: &str) -> Result<()> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(self
                .current()
                .error(format!("expected '{s}', got '{}'", self.current().text)))
        }
    }
    pub(crate) fn ident(&mut self) -> Result<String> {
        let t = self.current();
        if !t
            .text
            .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        {
            return Err(t.error("expected an identifier"));
        }
        self.i += 1;
        Ok(t.text.into())
    }
    pub(crate) fn quoted(&self) -> bool {
        self.current().text.starts_with('"')
    }
    pub(crate) fn string(&mut self) -> Result<String> {
        let t = self.current();
        let v = serde_json::from_str(t.text).map_err(|_| t.error("expected a quoted string"))?;
        self.i += 1;
        Ok(v)
    }
    pub(crate) fn reference(&mut self) -> Result<String> {
        let mut s = self.ident()?;
        loop {
            if self.eat(".") {
                s.push('.');
                s.push_str(&self.ident()?)
            } else if self.eat("[") {
                let ix = self
                    .current()
                    .text
                    .parse::<usize>()
                    .map_err(|_| self.current().error("expected a nonnegative index"))?;
                self.i += 1;
                self.need("]")?;
                s.push_str(&format!("[{ix}]"))
            } else {
                break;
            }
        }
        Ok(s)
    }
    pub(crate) fn options(&mut self) -> Result<Args> {
        if self.eat("(") {
            self.args(")", 0)
        } else {
            Ok(Args::default())
        }
    }
    fn args(&mut self, end: &str, depth: usize) -> Result<Args> {
        let mut a = Args {
            partdown2: self.literal == Unit::LegacyBare,
            ..Args::default()
        };
        while !self.eat(end) {
            let t = self.current();
            if self.tokens.get(self.i + 1).is_some_and(|n| n.text == ":") {
                let key = self.ident()?;
                self.need(":")?;
                if a.named
                    .insert(key.clone(), self.binary(0, depth + 1)?)
                    .is_some()
                {
                    return Err(t.error(format!("duplicate argument '{key}'")));
                }
            } else {
                if !a.named.is_empty() {
                    return Err(t.error("positional argument after named argument"));
                }
                a.pos.push(self.binary(0, depth + 1)?)
            }
            if !self.eat(",") {
                self.need(end)?;
                break;
            }
        }
        Ok(a)
    }
    pub(crate) fn expr(&mut self) -> Result<Expr> {
        self.binary(0, 0)
    }
    fn binary(&mut self, min: u8, depth: usize) -> Result<Expr> {
        let t = self.current();
        if depth > 48 {
            return Err(t.error("expression nesting limit exceeded"));
        }
        let mut a = if self.eat("-") {
            Expr::Binary(
                "*".into(),
                Box::new(Expr::Num(-1., Unit::Bare)),
                Box::new(self.binary(6, depth + 1)?),
            )
        } else if self.eat("(") {
            let v = self.binary(0, depth + 1)?;
            self.need(")")?;
            v
        } else if self.eat("[") {
            let list = self.args("]", depth)?;
            if !list.named.is_empty() {
                return Err(t.error("expected list items"));
            }
            Expr::List(list.pos)
        } else if self.quoted() {
            Expr::Text(self.string()?)
        } else if let Ok(n) = t.text.parse::<f64>() {
            if !n.is_finite() {
                return Err(t.error("expected finite number"));
            }
            self.i += 1;
            let (mut u, mut factor) = Unit::read(self.current().text)
                .inspect(|_| self.i += 1)
                .unwrap_or((self.literal, 1.));
            if self.at("/")
                && let Some(next) = self.tokens.get(self.i + 1)
            {
                let rate = match (u, next.text, Unit::read(next.text)) {
                    (Unit::Angle, "s", _) => Some((Unit::Speed, 1.)),
                    (Unit::Angle, _, Some((Unit::Length, scale))) => {
                        Some((Unit::AnglePerLength, scale))
                    }
                    (Unit::Length, _, Some((Unit::Angle, scale))) => {
                        Some((Unit::LengthPerAngle, scale))
                    }
                    _ => None,
                };
                if let Some((unit, scale)) = rate {
                    u = unit;
                    factor /= scale;
                    self.i += 2;
                }
            }
            if u == Unit::Mass
                && self.at("/")
                && let Some(scale) = self.tokens.get(self.i + 1).and_then(|t| match t.text {
                    "m3" => Some(1e9),
                    "cm3" => Some(1e3),
                    "mm3" => Some(1.),
                    _ => None,
                })
            {
                self.i += 2;
                factor /= scale;
                u = Unit::Density;
            }
            Expr::Num(n * factor, u)
        } else {
            let name = self.reference()?;
            if self.eat("(") {
                Expr::Call(name, self.args(")", depth)?)
            } else {
                Expr::Name(name)
            }
        };
        let mut chain = depth;
        while self.eat("[") {
            chain += 1;
            if chain > 48 {
                return Err(t.error("too many nested index operations"));
            }
            let index = self.binary(0, chain)?;
            self.need("]")?;
            a = Expr::Binary("[]".into(), Box::new(a), Box::new(index));
        }
        loop {
            let op = self.current().text;
            let precedence = match op {
                "<" | ">" => 1,
                ".." => 2,
                "+" | "-" => 3,
                "&" => 4,
                "*" | "/" => 5,
                _ => break,
            };
            if precedence < min {
                break;
            }
            self.i += 1;
            let op = if matches!(op, "<" | ">") && self.eat("=") {
                format!("{op}=")
            } else {
                op.into()
            };
            chain += 1;
            if chain > 48 {
                return Err(t.error("expression nesting limit exceeded"));
            }
            let begin = self.i;
            let b = self.binary(precedence + 1, chain)?;
            // A trailing unit on a range of literals applies to both bounds.
            if op == ".."
                && self.i == begin + 2
                && let Some((unit, scale)) = Unit::read(self.tokens[begin + 1].text)
            {
                if let Expr::Num(x, Unit::Bare | Unit::LegacyBare) = a {
                    a = Expr::Num(x * scale, unit)
                } else if let Expr::Binary(operator, l, r) = &mut a
                    && operator == "*"
                    && matches!(**l, Expr::Num(-1., Unit::Bare))
                    && let Expr::Num(x, Unit::Bare | Unit::LegacyBare) = **r
                {
                    **r = Expr::Num(x * scale, unit);
                }
            }
            a = Expr::Binary(op, Box::new(a), Box::new(b));
        }
        Ok(a)
    }
}
