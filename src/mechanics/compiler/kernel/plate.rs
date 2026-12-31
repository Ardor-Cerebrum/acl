//! Put disjoint through holes in the extrusion profile. This keeps the
//! cylindrical walls analytic without a separate boolean cut per bore.
use super::super::{Kind, Program};
use super::{
    Args, Diagnostic, Expr, Geometry, Plane, Result, Sketch, Transform, Vec2, features, profile,
};
use springrep::{
    profile::{NamedSegment, Profile},
    sweep,
};
use std::f64::consts::PI;

// Keep 3D drill points, per-corner radii and generated patterns on the
// general path. A name can refer to a list introduced by a prior let.
fn plain_value(e: &Expr) -> bool {
    match e {
        Expr::Num(..) | Expr::Name(_) => true,
        Expr::Binary(op, a, b) if matches!(op.as_str(), "+" | "-" | "*" | "/") => {
            plain_value(a) && plain_value(b)
        }
        Expr::List(items) => {
            (items.len() == 2 || items.iter().all(|e| matches!(e, Expr::List(_))))
                && items.iter().all(plain_value)
        }
        _ => false,
    }
}

// Only fuse a centred XY extrusion and plain through holes. References
// to intermediate geometry need the normal feature evaluation order.
pub(in super::super) fn can_sweep_plate(program: &Program) -> bool {
    let mut operations = program
        .body
        .iter()
        .filter(|s| match &s.kind {
            Kind::Material(..)
            | Kind::Param(..)
            | Kind::Designation(_)
            | Kind::Mass(_)
            | Kind::Com(_)
            | Kind::Bought
            | Kind::BuyOption
            | Kind::Route { .. } => false,
            Kind::Let(value) => !plain_value(value),
            Kind::Color(targets, _) => !targets.is_empty(),
            Kind::Frame(Expr::Call(op, args)) if op == "place" && s.name != "xy" => {
                !args.pos.is_empty() && !on_cap(args)
            }
            Kind::Check(Expr::Binary(_, left, _)) => !plain_value(left),
            _ => true,
        })
        .map(|s| &s.kind);
    let Some(Kind::Sketch(Expr::Name(plane), items)) = operations.next() else {
        return false;
    };
    let [(_, Expr::Call(shape, args))] = items.as_slice() else {
        return false;
    };
    let supported = match shape.as_str() {
        "rect" => {
            args.named.keys().all(|k| k == "corner")
                && args
                    .opt("corner")
                    .is_none_or(|r| !matches!(r, Expr::List(_)) && plain_value(r))
        }
        "circle" => args.named.len() == 1 && args.opt("d").is_some(),
        _ => false,
    };
    let Some(Kind::Feature(Expr::Call(op, extrusion), _)) = operations.next() else {
        return false;
    };
    if plane != "xy" || !supported || op != "extrude" || extrusion.opt("down").is_some() {
        return false;
    }
    operations.all(|statement| {
        let Kind::Feature(Expr::Call(op, args), _) = statement else {
            return false;
        };
        op == "hole"
            && on_cap(args)
            && args.named.len() == 2
            && args.opt("at").is_some_and(plain_value)
            && args.opt("d").is_some()
    })
}

fn on_cap(args: &Args) -> bool {
    matches!(&args.pos[..], [Expr::Name(n)] if plate_face(n).is_some())
}

// On a positive XY extrusion each cap has both a world and a feature name.
fn plate_face(selector: &str) -> Option<(&str, &str)> {
    match selector.split_once('.')? {
        (base, "top" | "xy" | "end") => Some((base, "top")),
        (base, "bottom" | "start") => Some((base, "bottom")),
        _ => None,
    }
}

const CLEARANCE: f64 = 1e-6;

// Preserve the chord error of at least 96 segments per full circle.
pub(super) const ANGLE: f64 = 2. * PI / 96.;

#[derive(Clone, Debug)]
pub(super) struct Drilling {
    pub holes: usize,
    pub deflection: f64,
}

pub(super) struct Plate {
    half: Vec2,
    corner: f64,
    extrusion: Option<(String, Sketch, f64)>,
    holes: Vec<(Vec2, f64)>,
    wall: f64,
}

pub(super) fn dimension(e: &Expr, name: &str) -> Result<f64> {
    let n = e.mm()?;
    if n < 0.001 {
        return Err(Diagnostic::new(format!("{name} must be at least 0.001 mm")));
    }
    Ok(n)
}

// Two semicircles give each cylindrical face a bounded angular interval
// and keep a shared edge on both sides of a STEP seam.
fn circle(center: Vec2, radius: f64, name: &str) -> Profile {
    Profile::outline(vec![
        NamedSegment::arc(center, radius, 0., PI, name),
        NamedSegment::arc(center, radius, PI, PI, name),
    ])
}

impl Plate {
    pub(super) fn from_outline(shape: &Expr) -> Result<Self> {
        let (kind, a) = shape.call()?;
        let (half, corner) = match kind {
            "rect" => {
                a.validate(2..=2, &["corner"])?;
                let half = Vec2::new(
                    dimension(&a.pos[0], "width")?,
                    dimension(&a.pos[1], "height")?,
                ) * 0.5;
                let r = a.length("corner", 0.)?;
                if r != 0. && (r < 0.001 || 2. * r >= 2. * half.x.min(half.y) - CLEARANCE) {
                    return Err(Diagnostic::new(
                        "corner must be zero or a positive radius less than half the shorter side",
                    ));
                }
                (half, r)
            }
            "circle" => {
                let r = dimension(a.get("d")?, "diameter")? * 0.5;
                (Vec2::new(r, r), r)
            }
            _ => return Err(Diagnostic::new("expected a rectangle or circle")),
        };
        Ok(Self {
            half,
            corner,
            extrusion: None,
            holes: vec![],
            wall: f64::INFINITY,
        })
    }
    pub(super) fn defer_extrusion(&mut self, id: &str, mut sketch: Sketch, h: f64) {
        // A rectangle's corner radius is strictly smaller than either half-span.
        if self.corner == self.half.x {
            let p = &mut sketch.profiles[0];
            *p = circle(Vec2::ZERO, self.corner, &p.loops[0].segments[0].label());
        }
        self.extrusion = Some((id.into(), sketch, h));
    }

    // End planes are known before the sweep. Use the same outward axes
    // for a frame and a bore, including the lower face of a centred part.
    pub(super) fn cap(&self, selector: &str) -> Result<Plane> {
        let Some((base, sketch, h)) = &self.extrusion else {
            return Err(Diagnostic::new("extrude before selecting a plate face"));
        };
        let (_, face) = plate_face(selector)
            .filter(|(name, _)| *name == base.as_str())
            .ok_or_else(|| Diagnostic::new(format!("expected '{base}' top or bottom face")))?;
        let (start, end) = features::caps(sketch.plane, *h)?;
        Ok(if face == "top" { end } else { start })
    }

    pub(super) fn drill(&mut self, id: &str, a: &Args) -> Result<()> {
        let plane = self.cap(a.pos[0].name()?)?;
        let (_, sketch, _) = self.extrusion.as_mut().expect("cap requires an extrusion");
        let radius = dimension(a.get("d")?, "hole diameter")? * 0.5;
        for p in profile::locations(a.get("at")?)? {
            // Both bores and walls use the sketch axes. In particular,
            // positive Y on the bottom face is negative Y in the sketch.
            let local = sketch.plane.to_local(plane.at(p.x, p.y));
            let p = Vec2::new(local.x, local.y);
            if self.holes.len() >= 64 {
                return Err(Diagnostic::new("at most 64 holes per part"));
            }
            let x = p.x.abs() - self.half.x + self.corner;
            let y = p.y.abs() - self.half.y + self.corner;
            let clearance = self.corner - x.max(0.).hypot(y.max(0.)) - x.max(y).min(0.);
            if clearance <= radius + CLEARANCE {
                return Err(Diagnostic::new(
                    "hole crosses or touches the outside boundary",
                ));
            }
            self.wall = self.wall.min(clearance - radius);
            for (q, r) in &self.holes {
                let gap = p.dist(*q) - r - radius;
                if gap <= CLEARANCE {
                    return Err(Diagnostic::new("holes overlap or touch"));
                }
                self.wall = self.wall.min(gap);
            }
            self.holes.push((p, radius));
            sketch.profiles[0].loops.extend(circle(p, radius, id).loops);
        }
        Ok(())
    }

    pub(super) fn finish(self) -> Result<Geometry> {
        let (id, sketch, h) = self
            .extrusion
            .ok_or_else(|| Diagnostic::new("missing extrusion"))?;
        let body = sweep::extrude(&sketch.profiles[0], &sketch.plane, h, &id)?;
        let radius = self
            .holes
            .iter()
            .map(|(_, r)| *r)
            .chain([self.corner])
            .filter(|r| *r > 0.)
            .fold(f64::INFINITY, f64::min);
        let sag = radius * (1. - (ANGLE / 2.).cos());
        Ok(Geometry {
            body: body.into(),
            drilling: Some(Drilling {
                holes: self.holes.len(),
                deflection: sag.min(self.wall / 2.),
            }),
            leaves: vec![(String::new(), Transform::IDENTITY)],
            ..Geometry::default()
        })
    }
}
