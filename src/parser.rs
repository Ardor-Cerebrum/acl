use std::collections::{BTreeMap, BTreeSet};

use crate::geometry::{Point, Profile, Solid};
use crate::lexer::Token;
use crate::{Diagnostic, Model, Overrides, Parameter, SourceHeader};

type Result<T> = std::result::Result<T, Diagnostic>;

/// Literals without units take on mm at a length boundary. Keep ratios
/// distinct to catch dimensional errors in parameter formulas.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Bare,
    Length,
    Ratio,
}

#[derive(Clone, Copy)]
struct Number {
    value: f64,
    kind: Kind,
}

impl Number {
    fn as_length(self, at: Token) -> Result<f64> {
        if self.kind == Kind::Ratio {
            return Err(at.error("expected a length, found a ratio"));
        }
        Ok(self.value)
    }

    fn combine(self, op: Token, rhs: Self) -> Result<Self> {
        use Kind::*;
        let (a, b) = (self.kind, rhs.kind);
        let kind = match op.text {
            "+" | "-" if a == b || b == Bare => a,
            "+" | "-" if a == Bare => b,
            "*" if a == Length && b == Length => return Err(op.error("area is not a length")),
            "*" if a == Length || b == Length => Length,
            "/" if rhs.value == 0. => return Err(op.error("division by zero")),
            "/" if a == Length && b == Length => Ratio,
            "/" if b == Length => return Err(op.error("inverse lengths are unsupported")),
            "/" if a == Length => Length,
            "*" | "/" if a == Ratio || b == Ratio => Ratio,
            "*" | "/" => Bare,
            _ => return Err(op.error("cannot add or subtract lengths and ratios")),
        };
        let value = match op.text {
            "+" => self.value + rhs.value,
            "-" => self.value - rhs.value,
            "*" => self.value * rhs.value,
            "/" => self.value / rhs.value,
            _ => unreachable!(),
        };
        if !value.is_finite() {
            return Err(op.error("non-finite result"));
        }
        Ok(Self { value, kind })
    }
}

fn scale(unit: &str) -> Option<f64> {
    match unit {
        "mm" => Some(1.),
        "cm" => Some(10.),
        "m" => Some(1000.),
        "inch" => Some(25.4),
        _ => None,
    }
}

struct Parser<'a> {
    tokens: &'a [Token<'a>],
    pos: usize,
    names: BTreeSet<&'a str>,
    numbers: BTreeMap<&'a str, Number>,
    locations: BTreeMap<&'a str, Vec<Point>>,
}

/// Keep semantic errors in the original, limited stock grammar. Everything
/// else is handed to the feature compiler, including new sketch functions.
#[cfg(feature = "brep")]
pub(crate) fn prism_syntax(t: &[Token]) -> bool {
    if t.iter().filter(|t| t.text == "sketch").count() != 1
        || t.iter().filter(|t| t.text == "extrude").count() != 1
    {
        return false;
    }
    let mut in_sketch = false;
    let mut shapes = 0;
    for w in t.windows(2) {
        match w[0].text {
            "sketch" => in_sketch = true,
            "}" => in_sketch = false,
            "=" if in_sketch => shapes += 1,
            _ => {}
        }
        if shapes > 1 {
            return false;
        }
        let (a, b) = (w[0].text, w[1].text);
        match (a, b) {
            ("on", plane) if plane != "xy" => return false,
            (".", cap) if cap != "top" => return false,
            (name, "(")
                if name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    && !matches!(name, "rect" | "circle" | "extrude" | "hole") =>
            {
                return false;
            }
            (
                "frame" | "use" | "check" | "made" | "bought" | "designation" | "color" | "mass"
                | "deg" | "rad" | "kg" | "g" | "&",
                _,
            ) => return false,
            (")", "+" | "-") => return false,
            _ => {}
        }
    }
    t.windows(3).all(|w| {
        w[1].text != ":"
            || matches!(w[0].text, "corner" | "d" | "both" | "at")
            || matches!(w[2].text, "count" | "length" | "ratio")
    })
}

pub(crate) fn compile(
    tokens: &[Token],
    header: &SourceHeader,
    overrides: &Overrides,
) -> Result<Model> {
    Parser {
        tokens,
        pos: crate::document::body_start(tokens),
        names: BTreeSet::new(),
        numbers: BTreeMap::new(),
        locations: BTreeMap::new(),
    }
    .part(header, overrides)
}

impl<'a> Parser<'a> {
    fn here(&self) -> Token<'a> {
        self.tokens[self.pos]
    }
    fn take(&mut self) -> Token<'a> {
        let t = self.here();
        if !t.text.is_empty() {
            self.pos += 1;
        }
        t
    }
    fn accept(&mut self, s: &str) -> bool {
        if self.here().text != s {
            return false;
        }
        self.take();
        true
    }
    fn expect(&mut self, s: &str) -> Result<()> {
        if self.accept(s) {
            Ok(())
        } else {
            Err(self.here().error(format!("expected '{s}'")))
        }
    }
    fn name(&mut self) -> Result<&'a str> {
        let t = self.take();
        if !t
            .text
            .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        {
            return Err(t.error("expected an identifier"));
        }
        Ok(t.text)
    }
    fn declare(&mut self) -> Result<&'a str> {
        let at = self.here();
        let name = self.name()?;
        if !self.names.insert(name) {
            return Err(at.error(format!("duplicate name '{name}'")));
        }
        Ok(name)
    }
    fn string(&mut self) -> Result<String> {
        let t = self.take();
        serde_json::from_str(t.text).map_err(|_| t.error("expected a quoted string"))
    }

    fn expr(&mut self, min: u8, depth: u8) -> Result<Number> {
        let at = self.here();
        if depth > 64 {
            return Err(at.error("expression nesting exceeds 64"));
        }
        let mut left = if self.accept("-") {
            let mut v = self.expr(3, depth + 1)?;
            v.value = -v.value;
            v
        } else if self.accept("(") {
            let v = self.expr(0, depth + 1)?;
            self.expect(")")?;
            v
        } else if at.text.starts_with(|c: char| c.is_ascii_digit()) {
            self.take();
            let mut value = at
                .text
                .parse::<f64>()
                .map_err(|_| at.error("invalid number"))?;
            let mut kind = Kind::Bare;
            if let Some(factor) = scale(self.here().text) {
                self.take();
                value *= factor;
                kind = Kind::Length;
            }
            if !value.is_finite() {
                return Err(at.error("non-finite number"));
            }
            Number { value, kind }
        } else {
            let id = self.name()?;
            *self
                .numbers
                .get(id)
                .ok_or_else(|| at.error(format!("unknown dimension '{id}'")))?
        };
        loop {
            let prec = match self.here().text {
                "+" | "-" => 1,
                "*" | "/" => 2,
                _ => break,
            };
            if prec < min {
                break;
            }
            let op = self.take();
            left = left.combine(op, self.expr(prec + 1, depth + 1)?)?;
        }
        Ok(left)
    }

    fn length(&mut self) -> Result<f64> {
        let at = self.here();
        self.expr(0, 0)?.as_length(at)
    }
    fn parameter(&mut self, v2: bool, overrides: &Overrides) -> Result<Parameter> {
        let at = self.here();
        let name = self.declare()?;
        let declared = if self.accept(":") {
            Some(self.name()?)
        } else if v2 {
            return Err(at.error("Partdown 2 requires an explicit parameter type"));
        } else {
            None
        };
        self.expect("=")?;
        let default = self.expr(0, 0)?;
        let kind = declared.unwrap_or(if default.kind == Kind::Length {
            "length"
        } else {
            "ratio"
        });
        let dimension = match kind {
            "length" => Kind::Length,
            "ratio" | "count" => Kind::Ratio,
            _ => return Err(at.error(format!("unsupported parameter type '{kind}'"))),
        };
        let check = |n: Number| {
            if n.kind != Kind::Bare && n.kind != dimension {
                return Err(at.error(format!("incompatible units for '{name}'")));
            }
            if !n.value.is_finite() || (kind == "count" && n.value.fract() != 0.) {
                return Err(at.error(format!("invalid {kind} value for '{name}'")));
            }
            Ok(n.value)
        };
        let range = if self.accept("in") {
            let low = self.expr(0, 0)?;
            self.expect("..")?;
            let start = self.pos;
            let high = self.expr(0, 0)?;
            let mut min = check(low)?;
            // A single trailing unit in a literal range applies to both bounds.
            if low.kind == Kind::Bare && high.kind == Kind::Length && self.pos == start + 2 {
                min *= scale(self.tokens[start + 1].text).unwrap_or(1.);
            }
            let max = check(high)?;
            if !min.is_finite() || min > max {
                return Err(at.error("invalid parameter range"));
            }
            Some([min, max])
        } else {
            None
        };
        let label = if self.here().text.starts_with('"') {
            Some(self.string()?)
        } else {
            None
        };
        let value = overrides.get(name).copied().unwrap_or(default.value);
        let number = Number {
            kind: dimension,
            value,
        };
        for n in [default, number] {
            let v = check(n)?;
            if let Some([min, max]) = range
                && !(min..=max).contains(&v)
            {
                return Err(at
                    .error(format!("'{name}' outside range {min}..{max}, got {v}"))
                    .code(crate::ErrorCode::InvalidParameter));
            }
        }
        self.numbers.insert(name, number);
        Ok(Parameter {
            name: name.to_string(),
            kind: kind.to_string(),
            value,
            range,
            label,
        })
    }

    fn point_body(&mut self) -> Result<Point> {
        let x = self.length()?;
        self.expect(",")?;
        let y = self.length()?;
        self.expect("]")?;
        Ok([x, y])
    }

    fn points(&mut self) -> Result<Vec<Point>> {
        if !self.accept("[") {
            let at = self.here();
            let key = self.name()?;
            return self
                .locations
                .get(key)
                .cloned()
                .ok_or_else(|| at.error("unknown point list"));
        }
        if self.here().text != "[" {
            return Ok(vec![self.point_body()?]);
        }
        let mut result = Vec::new();
        loop {
            self.expect("[")?;
            if result.len() == 64 {
                return Err(self.here().error("at most 64 points"));
            }
            result.push(self.point_body()?);
            if !self.accept(",") {
                break;
            }
        }
        self.expect("]")?;
        Ok(result)
    }

    fn sketch(&mut self) -> Result<Profile> {
        self.expect("on")?;
        self.expect("xy")?;
        self.expect("{")?;
        self.name()?;
        self.expect("=")?;
        let op = self.take();
        self.expect("(")?;
        let profile = match op.text {
            "rect" => {
                let width = self.length()?;
                self.expect(",")?;
                let height = self.length()?;
                let corner = if self.accept(",") {
                    self.expect("corner")?;
                    self.expect(":")?;
                    self.length()?
                } else {
                    0.
                };
                Profile::Rect {
                    width,
                    height,
                    corner,
                }
            }
            "circle" => {
                self.expect("d")?;
                self.expect(":")?;
                Profile::Circle {
                    radius: self.length()? / 2.,
                }
            }
            _ => return Err(op.error("expected rect or circle")),
        };
        profile.validate().map_err(|msg| op.error(msg))?;
        self.expect(")")?;
        self.expect("}")?;
        Ok(profile)
    }

    fn extrude(&mut self, sketch: &str, profile: Profile) -> Result<Solid> {
        let at = self.here();
        self.expect("(")?;
        self.expect(sketch)?;
        self.expect(",")?;
        let height = self.length()?;
        let both = if self.accept(",") {
            self.expect("both")?;
            self.expect(":")?;
            if self.accept("true") {
                true
            } else {
                self.expect("false")?;
                false
            }
        } else {
            false
        };
        self.expect(")")?;
        Solid::extrude(profile, height, both).map_err(|msg| at.error(msg))
    }

    fn hole(&mut self, body: &str, solid: &mut Solid) -> Result<()> {
        let at = self.here();
        self.expect("(")?;
        self.expect(body)?;
        self.expect(".")?;
        self.expect("top")?;
        self.expect(",")?;
        self.expect("at")?;
        self.expect(":")?;
        let positions = self.points()?;
        self.expect(",")?;
        self.expect("d")?;
        self.expect(":")?;
        let diameter = self.length()?;
        self.expect(")")?;
        for p in positions {
            solid.drill(p, diameter).map_err(|msg| at.error(msg))?;
        }
        Ok(())
    }

    fn part(&mut self, header: &SourceHeader, overrides: &Overrides) -> Result<Model> {
        let title = self.string()?;
        self.expect("{")?;
        let mut parameters = Vec::new();
        let mut material = None;
        let mut sketch = None;
        let mut solid = None;
        let mut body = "";
        while !self.accept("}") {
            let at = self.here();
            match at.text {
                "" => return Err(at.error("expected '}'")),
                "param" => {
                    self.take();
                    parameters.push(self.parameter(header.dialect == "partdown 2", overrides)?);
                }
                "let" => {
                    self.take();
                    let name = self.declare()?;
                    self.expect("=")?;
                    if self.here().text == "[" {
                        let points = self.points()?;
                        self.locations.insert(name, points);
                    } else {
                        let n = self.expr(0, 0)?;
                        self.numbers.insert(name, n);
                    }
                }
                "material" => {
                    self.take();
                    if material.is_some() {
                        return Err(at.error("duplicate material"));
                    }
                    material = Some(self.string()?);
                }
                "sketch" => {
                    self.take();
                    if solid.is_some() || sketch.is_some() {
                        return Err(at.error("only one sketch is supported"));
                    }
                    let name = self.declare()?;
                    sketch = Some((name, self.sketch()?));
                }
                _ => {
                    let id = self.declare()?;
                    self.expect("=")?;
                    let op = self.take();
                    match op.text {
                        "extrude" => {
                            let (name, profile) = sketch
                                .take()
                                .ok_or_else(|| op.error("expected a preceding sketch"))?;
                            solid = Some(self.extrude(name, profile)?);
                            body = id;
                        }
                        "hole" => self.hole(
                            body,
                            solid
                                .as_mut()
                                .ok_or_else(|| op.error("extrude before drilling"))?,
                        )?,
                        #[cfg(not(feature = "brep"))]
                        name if crate::mechanics::requires_brep(name) => {
                            return Err(op
                                .error(format!("'{name}' requires the brep feature"))
                                .code(crate::ErrorCode::UnavailableCapability));
                        }
                        _ => return Err(op.error(format!("unsupported operation '{}'", op.text))),
                    }
                }
            }
        }
        if !self.here().text.is_empty() {
            return Err(self.here().error("unexpected input after part"));
        }
        let solid = solid.ok_or_else(|| self.here().error("missing extrusion"))?;
        let declared: BTreeSet<_> = parameters.iter().map(|p| &p.name).collect();
        for key in overrides.keys() {
            if !declared.contains(key) {
                return Err(self.tokens[0]
                    .error(format!("unknown parameter '{key}'"))
                    .code(crate::ErrorCode::InvalidParameter)
                    .choices(declared));
            }
        }
        Ok(Model {
            domain: header.domain,
            dialect: header.dialect.clone(),
            title,
            material,
            parameters,
            solid: crate::Solid::Prism(solid),
            details: Default::default(),
        })
    }
}
