//! Compile the coordinate-dependent part of a cut once, before visiting the lattice.
use super::{Diagnostic, Expr, Result, Vec3};
use crate::language::eval::{self, Scope};

#[derive(Clone, Debug)]
pub(super) struct Mask {
    expr: Scalar,
    depth: bool,
}

#[derive(Clone, Debug)]
enum Scalar {
    Constant(f64),
    Coord(usize),
    Inside,
    Binary(Op, Box<[Scalar; 2]>),
}
#[derive(Clone, Copy, Debug)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
}

impl Scalar {
    fn parse(e: &Expr, scope: &Scope, depth: &mut bool, budget: &mut usize) -> Result<Self> {
        *budget = budget
            .checked_sub(1)
            .ok_or_else(|| Diagnostic::new("field expression too large"))?;
        let mut read = |v: &Expr| Self::parse(v, scope, depth, budget);
        match e {
            Expr::Name(id) if id == "inside" => {
                *depth = true;
                Ok(Self::Inside)
            }
            Expr::Name(id) if matches!(id.as_str(), "x" | "y" | "z") => {
                Ok(Self::Coord((id.as_bytes()[0] - b'x') as usize))
            }
            Expr::Binary(op, l, r) if op != "[]" => {
                let op = match op.as_str() {
                    "+" => Op::Add,
                    "-" => Op::Sub,
                    "*" => Op::Mul,
                    "/" => Op::Div,
                    _ => return Err(Diagnostic::new("unsupported field operator")),
                };
                Ok(Self::Binary(op, Box::new([read(l)?, read(r)?])))
            }
            Expr::Call(name, a) if name == "min" || name == "max" => {
                a.validate(2..=64, &[])?;
                let op = if name == "min" { Op::Min } else { Op::Max };
                let mut v = read(&a.pos[0])?;
                for x in &a.pos[1..] {
                    v = Self::Binary(op, Box::new([v, read(x)?]));
                }
                Ok(v)
            }
            _ => Ok(Self::Constant(eval::resolve(e, scope, budget)?.mm()?)),
        }
    }
    fn constant(&self) -> bool {
        match self {
            Self::Constant(_) => true,
            Self::Binary(_, terms) => terms.iter().all(Self::constant),
            _ => false,
        }
    }
    fn value(&self, p: Vec3, inside: f64) -> Result<f64> {
        Ok(match self {
            Self::Constant(c) => *c,
            Self::Coord(i) => p.to_array()[*i],
            Self::Inside => inside,
            Self::Binary(op, pair) => {
                let a = pair[0].value(p, inside)?;
                let b = pair[1].value(p, inside)?;
                let v = match op {
                    Op::Add => a + b,
                    Op::Sub => a - b,
                    Op::Mul => a * b,
                    Op::Div => a / b,
                    Op::Min => a.min(b),
                    Op::Max => a.max(b),
                };
                if !v.is_finite() {
                    return Err(Diagnostic::new("non-finite field expression"));
                }
                v
            }
        })
    }
}

/// Only unconditional cuts with a constant depth bound constrain the
/// whole shell. Local masks may leave different thicknesses at each point.
pub(super) fn shell_thickness(cuts: &[Vec<Mask>]) -> Result<Option<f64>> {
    let (mut outer, mut inner) = (0.0_f64, f64::INFINITY);
    for layer in cuts {
        let [cut] = layer.as_slice() else { continue };
        let Scalar::Binary(Op::Sub, terms) = &cut.expr else {
            continue;
        };
        match terms.as_ref() {
            [Scalar::Inside, d] if d.constant() => inner = inner.min(d.value(Vec3::ZERO, 0.)?),
            [d, Scalar::Inside] if d.constant() => outer = outer.max(d.value(Vec3::ZERO, 0.)?),
            _ => {}
        }
    }
    if inner <= outer {
        return Err(Diagnostic::new("depth cuts leave no sculpt wall"));
    }
    Ok(inner.is_finite().then_some(inner - outer))
}

impl Mask {
    pub fn parse(e: &Expr, scope: &Scope, budget: &mut usize) -> Result<Self> {
        let Expr::Binary(op, l, r) = e else {
            return Err(Diagnostic::new("expected a field inequality"));
        };
        let (x, y) = match op.as_str() {
            ">" | ">=" => (l, r),
            "<" | "<=" => (r, l),
            _ => return Err(Diagnostic::new("expected a field inequality")),
        };
        let mut depth = false;
        let left = Scalar::parse(x, scope, &mut depth, budget)?;
        let right = Scalar::parse(y, scope, &mut depth, budget)?;
        Ok(Self {
            expr: Scalar::Binary(Op::Sub, Box::new([left, right])),
            depth,
        })
    }
    pub fn distance(&self, p: Vec3, inside: f64) -> Result<f64> {
        let v = self.expr.value(p, inside)?;
        if self.depth {
            return Ok(v);
        }
        // A dimensionless inequality needs a local scale in mm near its zero set.
        let epsilon = 0.01;
        let change = |axis: Vec3| self.expr.value(p + axis * epsilon, inside).map(|u| u - v);
        let normal = Vec3::new(change(Vec3::X)?, change(Vec3::Y)?, change(Vec3::Z)?);
        Ok(v * epsilon / normal.norm().max(1e-10))
    }
}
