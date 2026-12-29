//! ACL syntax. No source rewriting. Keep the location of each operation in
//! the original input, including in mixed-dialect projects.
use super::{Diagnostic, Result};
use crate::lexer::Token;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unit {
    Scalar,
    Length,
    Angle,
    Mass,
    Area,
    Density,
    Pressure,
    Torque,
    Speed,
    AnglePerLength,
    LengthPerAngle,
}
impl Unit {
    fn read(word: &str) -> Option<(Self, f64)> {
        use Unit::*;
        Some(match word {
            "mm" => (Length, 1.),
            "cm" => (Length, 10.),
            "m" => (Length, 1000.),
            "inch" => (Length, 25.4),
            "deg" => (Angle, 1.),
            "rad" => (Angle, 180. / std::f64::consts::PI),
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
pub(super) enum Expr {
    Num(f64, Unit),
    Name(String),
    Text(String),
    List(Vec<Expr>),
    Call(String, Args),
    Binary(String, Box<Expr>, Box<Expr>),
}
#[derive(Default, Clone, Debug)]
pub(super) struct Args {
    pub pos: Vec<Expr>,
    pub named: BTreeMap<String, Expr>,
}
impl Args {
    pub fn validate(&self, count: std::ops::RangeInclusive<usize>, keys: &[&str]) -> Result<()> {
        if !count.contains(&self.pos.len()) {
            return Err(Diagnostic::new(format!(
                "expected {count:?} positional arguments, got {}",
                self.pos.len()
            )));
        }
        if let Some(k) = self.named.keys().find(|k| !keys.contains(&k.as_str())) {
            return Err(Diagnostic::new(format!("unknown argument '{k}'")));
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
#[derive(Debug)]
pub(super) struct Statement {
    pub line: usize,
    pub column: usize,
    pub name: String,
    pub kind: Kind,
}
#[derive(Debug)]
pub(super) enum Kind {
    Param(Option<String>, Expr, Option<Expr>, Option<String>),
    Let(Expr),
    Use(Expr),
    Sketch(Expr, Vec<(String, Expr)>),
    Feature(Expr),
    Frame(Expr),
    Joint(Expr),
    Fit(Expr),
    Pose(Args),
    Check(Expr),
    Material(String, Args),
    Color(Vec<Expr>, String),
    Bought,
    Designation(String),
    Mass(Expr),
    Com(Expr),
    BuyOption,
    Route(Vec<(String, Args)>, Option<(String, Args)>, Option<String>),
}
pub(super) struct Program {
    pub title: String,
    pub body: Vec<Statement>,
}
pub(super) fn parse(tokens: &[Token], header: &crate::SourceHeader) -> Result<Program> {
    let mut p = Parser {
        tokens,
        i: if tokens[2].text == "module" { 5 } else { 3 },
    };
    let title = p.string()?;
    p.need("{")?;
    let mut body = Vec::new();
    while !p.eat("}") {
        let start = p.current();
        let mut name = String::new();
        let kw = p.ident()?;
        let kind = match kw.as_str() {
            "param" => {
                name = p.ident()?;
                let ty = if p.eat(":") { Some(p.ident()?) } else { None };
                if header.dialect == "partdown 2" && ty.is_none() {
                    return Err(start.error("expected explicit parameter type"));
                }
                p.need("=")?;
                let value = p.expr()?;
                let bounds = if p.eat("in") { Some(p.expr()?) } else { None };
                let label = if p.quoted() { Some(p.string()?) } else { None };
                Kind::Param(ty, value, bounds, label)
            }
            "sketch" => {
                name = p.ident()?;
                p.need("on")?;
                let plane = p.expr()?;
                p.need("{")?;
                let mut items = Vec::new();
                while !p.eat("}") {
                    let id = p.ident()?;
                    p.need("=")?;
                    items.push((id, p.expr()?));
                }
                Kind::Sketch(plane, items)
            }
            "let" | "use" | "frame" | "joint" | "fit" | "pose" => {
                name = p.ident()?;
                p.need("=")?;
                match kw.as_str() {
                    "let" => Kind::Let(p.expr()?),
                    "use" => Kind::Use(p.expr()?),
                    "frame" => Kind::Frame(p.expr()?),
                    "joint" => Kind::Joint(p.expr()?),
                    "fit" => Kind::Fit(p.expr()?),
                    _ => {
                        p.need("[")?;
                        Kind::Pose(p.pose()?)
                    }
                }
            }
            "check" => Kind::Check(p.expr()?),
            "material" => {
                let (s, a) = p.material()?;
                Kind::Material(s, a)
            }
            "bought" => Kind::Bought,
            "or" if p.eat("bought") => Kind::BuyOption,
            "com" => Kind::Com(p.expr()?),
            "designation" => Kind::Designation(p.string()?),
            "mass" => Kind::Mass(p.expr()?),
            "color" => {
                let mut subjects = Vec::new();
                if !p.quoted() {
                    loop {
                        let name = p.reference()?;
                        subjects.push(if p.at("(") {
                            Expr::Call(name, p.options()?)
                        } else {
                            Expr::Name(name)
                        });
                        if !p.eat("+") {
                            break;
                        }
                    }
                }
                Kind::Color(subjects, p.string()?)
            }
            "or" | "made" => {
                if kw == "or" {
                    p.need("made")?
                }
                p.need("by")?;
                let mut steps = Vec::new();
                loop {
                    let op = if p.quoted() { p.string()? } else { p.ident()? };
                    steps.push((op, p.options()?));
                    if !p.eat("then") {
                        break;
                    }
                }
                let mut material = None;
                let mut warning = None;
                while p.eat(",") {
                    match p.ident()?.as_str() {
                        "material" if material.is_none() => material = Some(p.material()?),
                        "warning" if warning.is_none() => warning = Some(p.string()?),
                        _ => return Err(p.current().error("expected one material or warning")),
                    }
                }
                Kind::Route(steps, material, warning)
            }
            _ => {
                name = kw;
                p.need("=")?;
                Kind::Feature(p.expr()?)
            }
        };
        body.push(Statement {
            line: start.line,
            column: start.column,
            name,
            kind,
        });
    }
    if !p.at("") {
        return Err(p.current().error("unexpected input"));
    }
    Ok(Program { title, body })
}
struct Parser<'a> {
    tokens: &'a [Token<'a>],
    i: usize,
}
impl<'a> Parser<'a> {
    fn current(&self) -> Token<'a> {
        self.tokens[self.i]
    }
    fn at(&self, s: &str) -> bool {
        self.current().text == s
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.at(s) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn need(&mut self, s: &str) -> Result<()> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(self
                .current()
                .error(format!("expected '{s}', got '{}'", self.current().text)))
        }
    }
    fn ident(&mut self) -> Result<String> {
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
    fn quoted(&self) -> bool {
        self.current().text.starts_with('"')
    }
    fn string(&mut self) -> Result<String> {
        let t = self.current();
        let v = serde_json::from_str(t.text).map_err(|_| t.error("expected a quoted string"))?;
        self.i += 1;
        Ok(v)
    }
    fn reference(&mut self) -> Result<String> {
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
    fn material(&mut self) -> Result<(String, Args)> {
        Ok((self.string()?, self.options()?))
    }
    fn options(&mut self) -> Result<Args> {
        if self.eat("(") {
            self.args(")", 0)
        } else {
            Ok(Args::default())
        }
    }
    fn pose(&mut self) -> Result<Args> {
        let mut values = Args::default();
        while !self.eat("]") {
            let t = self.current();
            let key = self.reference()?;
            self.need(":")?;
            if values.named.insert(key.clone(), self.expr()?).is_some() {
                return Err(t.error(format!("duplicate pose coordinate '{key}'")));
            }
            if !self.eat(",") {
                self.need("]")?;
                break;
            }
        }
        Ok(values)
    }
    fn args(&mut self, end: &str, depth: usize) -> Result<Args> {
        let mut a = Args::default();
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
    fn expr(&mut self) -> Result<Expr> {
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
                Box::new(Expr::Num(-1., Unit::Scalar)),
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
                .unwrap_or((Unit::Scalar, 1.));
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
                if let Expr::Num(x, Unit::Scalar) = a {
                    a = Expr::Num(x * scale, unit)
                } else if let Expr::Binary(operator, l, r) = &mut a
                    && operator == "*"
                    && matches!(**l, Expr::Num(-1., Unit::Scalar))
                    && let Expr::Num(x, Unit::Scalar) = **r
                {
                    **r = Expr::Num(x * scale, unit);
                }
            }
            a = Expr::Binary(op, Box::new(a), Box::new(b));
        }
        Ok(a)
    }
}
