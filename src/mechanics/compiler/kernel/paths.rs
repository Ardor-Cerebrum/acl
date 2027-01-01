//! Paths are computed from evaluated dimensions. They can be parameterized
//! just like the rest of the feature tree.
use super::{Args, Brep, Diagnostic, Expr, Part, Plane, Result, Sketch, Vec2, Vec3, vector};
use crate::schema::mechanics as schema;
use crate::{Warning, WarningCode};
use springrep::{
    geom::{BSpline, Curve},
    profile::Profile,
    sweep::{self, Helix, Leg},
};
use std::f64::consts::TAU;
pub(super) fn hand(a: &Args) -> Result<f64> {
    match a.word("hand", "right")? {
        "left" => Ok(-1.),
        "right" => Ok(1.),
        _ => Err(Diagnostic::new("unknown winding direction")),
    }
}
pub(super) fn helix(pitch: f64, sign: f64) -> Helix {
    Helix {
        origin: Vec3::ZERO,
        axis: Vec3::Z,
        rise: pitch / TAU,
        sign,
    }
}
pub(super) fn turns(v: f64) -> Result<f64> {
    if v <= 0. || v > 100. {
        return Err(Diagnostic::new("invalid number of turns"));
    }
    Ok(v * TAU)
}
impl Part {
    pub(super) fn screw(&self, id: &str, sketch: &Sketch, e: &Expr) -> Result<Brep> {
        let ("helix", a) = e.call()? else {
            return Err(Diagnostic::new("expected a helix"));
        };
        a.validate(0..=0, &["pitch", "turns", "about", "hand"])?;
        let [p] = sketch.profiles.as_slice() else {
            return Err(Diagnostic::new("expected one helical cutter"));
        };
        let mut h = helix(a.get("pitch")?.positive()?, hand(a)?);
        if let Some(about) = a.opt("about") {
            let frame = self.rotation_axis(about)?;
            h.origin = frame.origin;
            h.axis = frame.z;
        }
        Ok(sweep::helix(
            p,
            &sketch.plane,
            &h,
            turns(a.get("turns")?.scalar()?)?,
            id,
        )?)
    }
}
// Free tube ends have zero second derivative. Chord length sets the
// parameter scale, so adding a long span need not tilt a distant port.
fn tube_path(points: &[Vec3]) -> Result<BSpline> {
    if !(2..=5120).contains(&points.len()) {
        return Err(Diagnostic::new("expected 2 to 5120 spline points"));
    }
    let last = points.len() - 1;
    let mut knots = vec![0.; 4];
    let mut t = 0.;
    for pair in points.windows(2) {
        let h = (pair[1] - pair[0]).norm();
        if h < 1e-8 {
            return Err(Diagnostic::new("repeated tube station"));
        }
        t += h;
        knots.push(t);
    }
    knots.extend([t; 3]);
    let span = |i: usize| knots[i + 4] - knots[i + 3];
    let slope = |i: usize| (points[i + 1] - points[i]) / span(i);

    // Tridiagonal solve for the natural cubic's second derivatives.
    let mut upper = vec![0.; points.len()];
    let mut second = vec![Vec3::ZERO; points.len()];
    for i in 1..last {
        let (a, b) = (span(i - 1), span(i));
        let pivot = 2. * (a + b) - a * upper[i - 1];
        upper[i] = b / pivot;
        second[i] = ((slope(i) - slope(i - 1)) * 6. - second[i - 1] * a) / pivot;
    }
    for i in (1..last).rev() {
        second[i] = second[i] - second[i + 1] * upper[i];
    }

    // Each interior B-spline control point is the cubic blossom at
    // three consecutive knots. A clamped end repeats the end knot.
    let mut control = vec![points[0]];
    for i in 0..last {
        let a = if i == 0 { 0. } else { span(i - 1) };
        let b = span(i);
        let tangent = slope(i) - (second[i] * 2. + second[i + 1]) * (b / 6.);
        control.push(points[i] + tangent * ((b - a) / 3.) - second[i] * (a * b / 6.));
    }
    let h = span(last - 1);
    let end = slope(last - 1) + second[last - 1] * (h / 6.);
    control.extend([points[last] - end * (h / 3.), points[last]]);
    Ok(BSpline::new(3, knots, control)?)
}
fn spline(id: &str, p: &Profile, curve: BSpline) -> Result<Brep> {
    let path = Curve::BSpline(curve);
    let domain = path.domain();
    let (start, tangent) = path.d1(domain.0);
    let frame = Plane::from_axis(start, tangent)?;
    Ok(sweep::along_curve(p, &frame, &path, domain, 0., id)?)
}
fn coil(id: &str, p: &Profile, a: &Args, warnings: &mut Vec<Warning>) -> Result<Brep> {
    a.validate(0..=0, &["d", "r", "pitch", "turns", "hand"])?;
    let r = a.diameter()? / 2.;
    let sign = hand(a)?;
    let constant = |pitch: f64, count: f64| -> Result<Brep> {
        let h = helix(pitch, sign);
        let f = Plane::new(Vec3::X * r, Vec3::new(0., sign * r, h.rise), Vec3::X)?;
        Ok(sweep::helix(p, &f, &h, turns(count)?, id)?)
    };
    let t = a.get("turns")?;
    let pitch = a.get("pitch")?;
    if let Expr::List(spans) = t {
        let knots = pitch
            .list()?
            .iter()
            .map(Expr::positive)
            .collect::<Result<Vec<_>>>()?;
        if spans.is_empty() || spans.len() > 256 {
            return Err(Diagnostic::new("expected 1 to 256 turn intervals"));
        }
        if (knots.len() == spans.len() || knots.len() == spans.len() + 1)
            && knots.iter().all(|&pitch| pitch == knots[0])
        {
            let total = spans.iter().try_fold(0., |sum, span| {
                let count = span.scalar()?;
                turns(count)?;
                Ok::<_, Diagnostic>(sum + count)
            })?;
            return constant(knots[0], total);
        }
        if spans.len() + 1 != knots.len() {
            return Err(Diagnostic::new(
                "expected one more pitch knot than turn intervals",
            ));
        }
        let mut pts = vec![Vec3::new(r, 0., 0.)];
        let (mut t, mut z) = (0., 0.);
        for (v, k) in spans.iter().zip(knots.windows(2)) {
            let n = v.scalar()?;
            turns(n)?;
            turns(n + t)?;
            let count = (n * 48.).ceil() as usize;
            for i in 1..=count {
                let u = i as f64 / count as f64;
                let (sin, cos) = (TAU * sign * (t + n * u)).sin_cos();
                let h = z + n * u * (k[0] + u * (k[1] - k[0]) / 2.);
                pts.push(Vec3::new(r * cos, r * sin, h));
            }
            t += n;
            z += n * (k[0] + k[1]) / 2.;
        }
        warnings.push(Warning::new(WarningCode::SpringPitch, "Variable pitch uses linear interpolation and a sampled spline. Verify the coil before fabrication."));
        return spline(id, p, BSpline::interpolate_bessel(&pts)?);
    }
    constant(pitch.positive()?, t.scalar()?)
}
pub(super) fn tube(id: &str, a: &Args, warnings: &mut Vec<Warning>) -> Result<Brep> {
    a.validate_signature(&schema::TUBE)?;
    let path = match (a.pos.first(), a.opt("along")) {
        (Some(p), None) | (None, Some(p)) => p,
        _ => return Err(Diagnostic::new("tube requires exactly one path")),
    };
    let diameter = a.diameter()?;
    let mut profile = Profile::circle(Vec2::ZERO, diameter);
    if let Some(wall) = a.opt("wall") {
        let bore = diameter - 2. * wall.positive()?;
        if bore <= 0. {
            return Err(Diagnostic::new("tube wall must be smaller than the radius"));
        }
        profile = profile.with_holes(Profile::named_circle(Vec2::ZERO, bore, "bore").loops);
    }
    if let Expr::Call(k, b) = path {
        if a.opt("bend").is_some() {
            return Err(Diagnostic::new("bend requires a polyline"));
        }
        if k == "helix" {
            let mut settings = b.clone();
            let about = settings.named.remove("about");
            let mut result = coil(id, &profile, &settings, warnings)?;
            if let Some(e) = about {
                let plane = super::Part::default().plane(&e)?;
                result.transform(&plane.to_transform());
            }
            return Ok(result);
        }
        if k == "spline" {
            b.validate(1..=1, &[])?;
            let points = b.pos[0]
                .list()?
                .iter()
                .map(|v| vector(v, false))
                .collect::<Result<Vec<_>>>()?;
            return spline(id, &profile, tube_path(&points)?);
        }
        return Err(Diagnostic::new("unknown tube path"));
    }
    let points = path
        .list()?
        .iter()
        .map(|v| vector(v, false))
        .collect::<Result<Vec<_>>>()?;
    if !(2..=1024).contains(&points.len()) {
        return Err(Diagnostic::new("invalid tube path length"));
    }
    let frame = Plane::from_axis(points[0], points[1] - points[0])?;
    let radius = a.length("bend", 0.)?;
    if radius < 0. {
        return Err(Diagnostic::new("invalid bend radius"));
    }
    let mut legs = Vec::new();
    let mut trim = 0.;
    for (i, p) in points.windows(2).enumerate() {
        let v = p[1] - p[0];
        let mut length = v.norm() - trim;
        let mut bend = None;
        trim = 0.;
        if let Some(next) = points.get(i + 2) {
            let u = *next - p[1];
            let angle = v.angle(u);
            if angle > 1e-8 {
                let axis = v
                    .cross(u)
                    .unit()
                    .ok_or_else(|| Diagnostic::new("path reversal"))?;
                trim = radius * (angle * 0.5).tan();
                length -= trim;
                bend = Some(if radius > 0. {
                    Leg::Arc {
                        radius,
                        angle,
                        axis,
                    }
                } else {
                    Leg::Miter { angle, axis }
                })
            }
        }
        if length <= 0. {
            return Err(Diagnostic::new("tube bend exceeds segment length"));
        }
        legs.push(Leg::Line { length });
        legs.extend(bend);
    }
    Ok(sweep::along(&profile, &frame, &legs, id)?)
}
