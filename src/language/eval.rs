//! Unit-aware constant evaluation for ACL modules. Numeric and
//! geometric expressions share syntax. Only calls known here are folded.
use super::{Args, Diagnostic, Expr, Result, Unit};
use crate::Parameter;
use Unit::*;
use std::collections::BTreeMap;

pub(crate) type Scope = BTreeMap<String, Expr>;

impl Expr {
    /// Imported literals must not change the unit rules of a newer dialect.
    #[cfg(feature = "brep")]
    pub(crate) fn resolve_bare_literals(&mut self) {
        match self {
            Self::Num(n, LegacyBare) => *self = Self::Num(*n, Scalar),
            Self::List(values) => values.iter_mut().for_each(Self::resolve_bare_literals),
            _ => {}
        }
    }

    pub fn name(&self) -> Result<&str> {
        match self {
            Self::Name(n) => Ok(n),
            _ => Err(Diagnostic::new("expected a name")),
        }
    }
    pub fn text(&self) -> Result<&str> {
        match self {
            Self::Text(n) => Ok(n),
            _ => Err(Diagnostic::new("expected a string")),
        }
    }
    pub fn list(&self) -> Result<&[Expr]> {
        match self {
            Self::List(a) => Ok(a),
            _ => Err(Diagnostic::new("expected a list")),
        }
    }
    pub fn call(&self) -> Result<(&str, &Args)> {
        match self {
            Self::Call(n, a) => Ok((n, a)),
            _ => Err(Diagnostic::new("expected a function call")),
        }
    }
    fn is_bare(&self) -> bool {
        matches!(self, Self::Num(_, Bare | LegacyBare))
    }
    pub fn number(&self) -> Result<(f64, Unit)> {
        match self {
            Self::Num(n, Bare | LegacyBare) if n.is_finite() => Ok((*n, Scalar)),
            Self::Num(n, u) if n.is_finite() => Ok((*n, *u)),
            Self::Name(n) => Err(Diagnostic::new(format!("unknown dimension '{n}'"))),
            _ => Err(Diagnostic::new("expected a finite number")),
        }
    }
    pub fn value(&self, expected: Unit) -> Result<f64> {
        let (v, u) = self.number()?;
        match (u, expected) {
            (Scalar, Length) if !self.is_bare() => Err(Diagnostic::new(
                "incompatible units, expected a length, found a ratio",
            )),
            (Scalar, Length | Angle | Mass) => Ok(v),
            _ if u == expected => Ok(v),
            _ => Err(Diagnostic::new(format!(
                "incompatible units, expected {expected:?}, got {u:?}"
            ))),
        }
    }
    pub fn scalar(&self) -> Result<f64> {
        self.value(Scalar)
    }
    pub fn count(&self) -> Result<usize> {
        let n = self.scalar()?;
        if n.fract() != 0. || !(1. ..=1024.).contains(&n) {
            return Err(Diagnostic::new("invalid count"));
        }
        Ok(n as usize)
    }
    pub fn mm(&self) -> Result<f64> {
        let v = self.value(Length)?;
        if v.abs() > 1e6 {
            return Err(Diagnostic::new("length exceeds 1000000 mm"));
        }
        Ok(v)
    }
    pub fn positive(&self) -> Result<f64> {
        let n = self.mm()?;
        if n < 1e-6 {
            return Err(Diagnostic::new("expected a positive length"));
        }
        Ok(n)
    }
    pub fn angle(&self) -> Result<f64> {
        Ok(self.value(Angle)?.to_radians())
    }
    pub fn boolean(&self) -> Result<bool> {
        match self.name()? {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(Diagnostic::new("expected a Boolean")),
        }
    }
    pub fn range(&self, unit: Unit) -> Result<[f64; 2]> {
        if let Self::Binary(op, l, r) = self
            && op == ".."
        {
            let pair = [l.value(unit)?, r.value(unit)?];
            if pair[0] <= pair[1] {
                return Ok(pair);
            }
        }
        Err(Diagnostic::new("invalid parameter range"))
    }
}
impl Args {
    pub fn flag(&self, name: &str) -> Result<bool> {
        Ok(self
            .opt(name)
            .map(Expr::boolean)
            .transpose()?
            .unwrap_or(false))
    }
    pub fn word<'a>(&'a self, name: &str, default: &'a str) -> Result<&'a str> {
        Ok(self
            .opt(name)
            .map(Expr::name)
            .transpose()?
            .unwrap_or(default))
    }
    pub fn length(&self, name: &str, default: f64) -> Result<f64> {
        Ok(self.opt(name).map(Expr::mm).transpose()?.unwrap_or(default))
    }
    pub fn diameter(&self) -> Result<f64> {
        match (self.opt("d"), self.opt("r")) {
            (Some(d), None) => d.positive(),
            (None, Some(r)) => Ok(2. * r.positive()?),
            _ => Err(Diagnostic::new("specify one diameter or radius")),
        }
    }
    pub fn expand(&self, scope: &Scope, budget: &mut usize, depth: usize) -> Result<Self> {
        let mut out = Args {
            partdown2: self.partdown2,
            ..Args::default()
        };
        for v in &self.pos {
            out.pos.push(expand(v, scope, budget, depth + 1)?)
        }
        for (k, v) in &self.named {
            out.named
                .insert(k.clone(), expand(v, scope, budget, depth + 1)?);
        }
        Ok(out)
    }
}

fn calculate(op: &str, left: &Expr, right: &Expr) -> Result<Expr> {
    let (a, u) = left.number()?;
    let (b, v) = right.number()?;
    if op == "/" && b == 0. {
        return Err(Diagnostic::new("division by zero"));
    }
    let same_dimension =
        u == v || (left.is_bare() && v == Length) || (right.is_bare() && u == Length);
    let common = if u == Scalar { v } else { u };
    let (n, unit) = match op {
        "+" | "-" if same_dimension || (a == 0. && u == Scalar) || (b == 0. && v == Scalar) => {
            (if op == "+" { a + b } else { a - b }, common)
        }
        "min" if same_dimension => (a.min(b), common),
        "max" if same_dimension => (a.max(b), common),
        "*" if u == Scalar => (a * b, v),
        "*" if v == Scalar => (a * b, u),
        "*" if u == Length && v == Length => (a * b, Area),
        "*" if matches!((u, v), (AnglePerLength, Length) | (Length, AnglePerLength)) => {
            (a * b, Angle)
        }
        "*" if matches!((u, v), (LengthPerAngle, Angle) | (Angle, LengthPerAngle)) => {
            (a * b, Length)
        }
        "/" if u == Angle && v == Length => (a / b, AnglePerLength),
        "/" if u == Length && v == Angle => (a / b, LengthPerAngle),
        "/" if u == v => (a / b, Scalar),
        "/" if v == Scalar => (a / b, u),
        "/" if u == Area && v == Length => (a / b, Length),
        _ => {
            return Err(Diagnostic::new(format!(
                "incompatible units in {u:?} {op} {v:?}"
            )));
        }
    };
    // Literal arithmetic can still supply an offset. Only Partdown 2
    // extends this to scaled offsets such as 1.524 / tan(60 deg).
    let unit = match (unit, left, op, right) {
        (Scalar, Expr::Num(_, LegacyBare), "*" | "/", _)
        | (Scalar, _, "*", Expr::Num(_, LegacyBare))
        | (Scalar, Expr::Num(_, LegacyBare), _, Expr::Num(_, LegacyBare)) => LegacyBare,
        (Scalar, _, _, _) if left.is_bare() && right.is_bare() => Bare,
        _ => unit,
    };
    finite(n, unit)
}
fn finite(n: f64, u: Unit) -> Result<Expr> {
    if n.is_finite() {
        Ok(Expr::Num(n, u))
    } else {
        Err(Diagnostic::new("non-finite arithmetic result"))
    }
}
fn math(name: &str, a: Args) -> Result<Expr> {
    match name {
        "sin" | "cos" | "tan" => {
            a.validate(1..=1, &[])?;
            let r = a.pos[0].angle()?;
            finite(
                match name {
                    "sin" => r.sin(),
                    "cos" => r.cos(),
                    _ => r.tan(),
                },
                Scalar,
            )
        }
        "atan" | "asin" | "acos" => {
            a.validate(1..=1, &[])?;
            let t = a.pos[0].scalar()?;
            finite(
                match name {
                    "atan" => t.atan(),
                    "asin" => t.asin(),
                    _ => t.acos(),
                }
                .to_degrees(),
                Angle,
            )
        }
        "atan2" => {
            a.validate(2..=2, &[])?;
            let (y, u) = a.pos[0].number()?;
            let x = a.pos[1].value(u)?;
            finite(y.atan2(x).to_degrees(), Angle)
        }
        "sqrt" => {
            a.validate(1..=1, &[])?;
            let (x, u) = a.pos[0].number()?;
            finite(
                x.sqrt(),
                match u {
                    Scalar => Scalar,
                    Area => Length,
                    _ => return Err(Diagnostic::new("sqrt expects an area or scalar")),
                },
            )
        }
        "abs" => {
            a.validate(1..=1, &[])?;
            let Expr::Num(n, unit) = a.pos[0] else {
                return Err(Diagnostic::new("abs expects a number"));
            };
            finite(n.abs(), unit)
        }
        "min" | "max" => {
            a.validate(2..=2, &[])?;
            if a.partdown2 {
                return calculate(name, &a.pos[0], &a.pos[1]);
            }
            // ACL 1 and Partdown 3 take the second argument in the first's unit.
            let (x, u) = a.pos[0].number()?;
            let y = a.pos[1].value(u)?;
            let unit = if a.pos.iter().all(Expr::is_bare) {
                Bare
            } else {
                u
            };
            finite(if name == "min" { x.min(y) } else { x.max(y) }, unit)
        }
        _ => Ok(Expr::Call(name.into(), a)),
    }
}

fn expand(e: &Expr, scope: &Scope, budget: &mut usize, depth: usize) -> Result<Expr> {
    if depth > 64 || *budget == 0 {
        return Err(Diagnostic::new("expression expansion limit exceeded"));
    }
    *budget -= 1;
    let sub = |v: &Expr, b: &mut usize| expand(v, scope, b, depth + 1);
    match e {
        Expr::Name(s) => {
            if let Some(v) = scope.get(s) {
                return copy_value(v, budget);
            }
            if let Some((id, index)) = s.strip_suffix(']').and_then(|s| s.split_once('['))
                && let Some(v) = scope.get(id)
            {
                let ix = index.parse::<usize>().map_err(Diagnostic::new)?;
                return copy_value(
                    v.list()?
                        .get(ix)
                        .ok_or_else(|| Diagnostic::new("index out of bounds"))?,
                    budget,
                );
            }
            Ok(e.clone())
        }
        Expr::List(v) => v
            .iter()
            .map(|v| sub(v, budget))
            .collect::<Result<_>>()
            .map(Expr::List),
        Expr::Call(name, a) if name == "plot" => {
            // The body is evaluated in the scope of each sample, never at the call site.
            a.validate(1..=1, &["from", "to", "at", "count"])?;
            let key = a.pos[0].name()?;
            let from = sub(a.get("from")?, budget)?;
            let to = sub(a.get("to")?, budget)?;
            let (lo, unit) = from.number()?;
            let hi = to.value(unit)?;
            let unit = if from.is_bare() && to.is_bare() {
                Bare
            } else {
                unit
            };
            let n = sub(a.get("count")?, budget)?.count()?;
            if n < 2 || key.contains(['.', '[']) {
                return Err(Diagnostic::new(
                    "plot expects a variable and at least two samples",
                ));
            }
            let mut local = Scope::new();
            for (k, v) in scope {
                local.insert(k.clone(), copy_value(v, budget)?);
            }
            let body = a.get("at")?;
            let mut points = Vec::with_capacity(n);
            for i in 0..n {
                let u = i as f64 / (n - 1) as f64;
                local.insert(key.into(), Expr::Num(lo * (1. - u) + hi * u, unit));
                points.push(expand(body, &local, budget, depth + 1)?);
            }
            Ok(Expr::List(points))
        }
        Expr::Call(name, a) => {
            let a = a.expand(scope, budget, depth)?;
            if let Some(Expr::Call(k, f)) = scope.get(name)
                && k == "formula"
            {
                a.validate(f.pos.len()..=f.pos.len(), &[])?;
                let mut local = Scope::new();
                for (k, v) in scope {
                    local.insert(k.clone(), copy_value(v, budget)?);
                }
                for (key, value) in f.pos.iter().zip(a.pos) {
                    local.insert(key.name()?.into(), value);
                }
                return expand(f.get("is")?, &local, budget, depth + 1);
            }
            math(name, a)
        }
        Expr::Binary(op, l, r) => {
            let (l, r) = (sub(l, budget)?, sub(r, budget)?);
            if op == "[]" {
                let index = r.scalar()?;
                if index < 0. || index.fract() != 0. {
                    return Err(Diagnostic::new("invalid list index"));
                }
                return copy_value(
                    l.list()?
                        .get(index as usize)
                        .ok_or_else(|| Diagnostic::new("index out of bounds"))?,
                    budget,
                );
            }
            if matches!(op.as_str(), "+" | "-" | "*" | "/")
                && matches!(l, Expr::Num(..))
                && matches!(r, Expr::Num(..))
            {
                return calculate(op, &l, &r);
            }
            Ok(Expr::Binary(op.clone(), Box::new(l), Box::new(r)))
        }
        _ => Ok(e.clone()),
    }
}

pub(crate) fn copy_value(v: &Expr, budget: &mut usize) -> Result<Expr> {
    fn charge(v: &Expr, depth: usize, budget: &mut usize) -> Result<()> {
        let cost = match v {
            Expr::Text(s) | Expr::Name(s) => 1 + s.len() / 16,
            _ => 1,
        };
        if depth > 64 || *budget < cost {
            return Err(Diagnostic::new("expression expansion limit exceeded"));
        }
        *budget -= cost;
        match v {
            Expr::List(xs) => {
                for x in xs {
                    charge(x, depth + 1, budget)?
                }
            }
            Expr::Call(_, args) => {
                for x in args.pos.iter().chain(args.named.values()) {
                    charge(x, depth + 1, budget)?
                }
            }
            Expr::Binary(_, l, r) => {
                charge(l, depth + 1, budget)?;
                charge(r, depth + 1, budget)?;
            }
            _ => {}
        }
        Ok(())
    }
    charge(v, 0, budget)?;
    Ok(v.clone())
}

pub(crate) fn resolve(e: &Expr, scope: &Scope, budget: &mut usize) -> Result<Expr> {
    expand(e, scope, budget, 0)
}

pub(crate) fn parameter(
    name: &str,
    ty: Option<&str>,
    value: &Expr,
    range: Option<&Expr>,
    label: Option<&str>,
    override_value: Option<&Expr>,
) -> Result<(Parameter, Expr)> {
    let kind = ty.unwrap_or(match value.number()?.1 {
        Length => "length",
        Angle => "angle",
        Mass => "mass",
        Scalar => "ratio",
        Area => {
            return Err(Diagnostic::new(
                "an area is not a supported parameter dimension",
            ));
        }
        _ => return Err(Diagnostic::new("unsupported parameter dimension")),
    });
    let u = match kind {
        "length" => Length,
        "angle" => Angle,
        "mass" => Mass,
        "count" | "ratio" | "number" => Scalar,
        _ => return Err(Diagnostic::new("unsupported parameter type")),
    };
    let range = range.map(|r| r.range(u)).transpose()?;
    let check = |v: &Expr| -> Result<f64> {
        let n = v.value(u)?;
        if let Some([lo, hi]) = range
            && (n < lo || n > hi)
        {
            return Err(
                Diagnostic::new(format!("{name} outside range {lo}..{hi}, got {n}"))
                    .code(crate::ErrorCode::InvalidParameter),
            );
        }
        if kind == "count" && (n.fract() != 0. || n < 0. && !range.is_some_and(|[lo, _]| lo < 0.)) {
            return Err(Diagnostic::new("invalid count").code(crate::ErrorCode::InvalidParameter));
        }
        Ok(n)
    };
    let default = check(value)?;
    let value = override_value.map(check).transpose()?.unwrap_or(default);
    Ok((
        Parameter {
            name: name.into(),
            kind: kind.into(),
            value,
            range,
            label: Some(label.unwrap_or(name).into()),
        },
        Expr::Num(value, u),
    ))
}
