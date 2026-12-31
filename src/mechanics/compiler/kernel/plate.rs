//! Put disjoint through holes in the extrusion profile. This keeps the
//! cylindrical walls analytic without a separate boolean cut per bore.
use super::super::{check_plate_length, syntax::plate_face};
use super::{Args, Diagnostic, Expr, Geometry, Result, Sketch, Transform, Vec2, axes, profile};
use springrep::{
    profile::{NamedSegment, Profile},
    sweep,
};
use std::f64::consts::PI;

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
    check_plate_length(e)?;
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
                if let Some(r) = a.opt("corner") {
                    check_plate_length(r)?;
                }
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

    pub(super) fn drill(&mut self, id: &str, a: &Args) -> Result<()> {
        let Some((base, sketch, _)) = &mut self.extrusion else {
            return Err(Diagnostic::new("extrude before drilling"));
        };
        let (_, face) = plate_face(a.pos[0].name()?)
            .filter(|(name, _)| *name == base.as_str())
            .ok_or_else(|| Diagnostic::new(format!("expected '{base}' top or bottom face")))?;
        let plane = axes(face, 0.)?;
        let radius = dimension(a.get("d")?, "hole diameter")? * 0.5;
        let at = a.get("at")?;
        check_plate_length(at)?;
        for p in profile::locations(at)? {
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
