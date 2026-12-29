//! Paths are computed from evaluated dimensions. They can be parameterized
//! just like the rest of the feature tree.
use super::{
    Args, Brep, Diagnostic, Expr, Feature, Plane, Result, Sketch, Vec2, Vec3, axes, vector,
};
use springrep::{
    geom::{BSpline, Curve},
    profile::{Profile, Segment},
    sweep::{self, Helix, Leg},
};
use std::{collections::BTreeMap, f64::consts::TAU};
pub(super) fn hand(a: &Args) -> Result<f64> {
    match a.word("hand", "right")? {
        "left" => Ok(-1.),
        "right" => Ok(1.),
        _ => Err(Diagnostic::new("unknown winding direction")),
    }
}
fn helix(pitch: f64, sign: f64) -> Helix {
    Helix {
        origin: Vec3::ZERO,
        axis: Vec3::Z,
        rise: pitch / TAU,
        sign,
    }
}
fn turns(v: f64) -> Result<f64> {
    if v <= 0. || v > 100. {
        return Err(Diagnostic::new("invalid number of turns"));
    }
    Ok(v * TAU)
}
pub(super) fn screw(id: &str, sketch: &Sketch, e: &Expr) -> Result<Brep> {
    let ("helix", a) = e.call()? else {
        return Err(Diagnostic::new("expected a helix"));
    };
    a.validate(0..=0, &["pitch", "turns", "about", "hand"])?;
    let [p] = sketch.profiles.as_slice() else {
        return Err(Diagnostic::new("expected one helical cutter"));
    };
    if a.word("about", "z")? != "z" {
        return Err(Diagnostic::new("only Z-axis helical cuts are supported"));
    }
    let h = helix(a.get("pitch")?.positive()?, hand(a)?);
    Ok(sweep::helix(
        p,
        &sketch.plane,
        &h,
        turns(a.get("turns")?.scalar()?)?,
        id,
    )?)
}
pub(super) fn thread(
    id: &str,
    a: &Args,
    features: &BTreeMap<String, Feature>,
    warnings: &mut Vec<String>,
) -> Result<Brep> {
    a.validate(1..=1, &["from", "pitch", "length", "hand"])?;
    let stock = a.pos[0]
        .name()?
        .strip_suffix(".sides")
        .ok_or_else(|| Diagnostic::new("expected cylinder.sides"))?;
    let invalid = || Diagnostic::new("expected an end of the extruded cylinder");
    let (sketch, height, cut) = features
        .get(stock)
        .and_then(|f| f.tool.as_ref())
        .ok_or_else(invalid)?;
    if *cut {
        return Err(invalid());
    }
    let [profile] = sketch.profiles.as_slice() else {
        return Err(invalid());
    };
    let [lp] = profile.loops.as_slice() else {
        return Err(invalid());
    };
    let [seg] = lp.segments.as_slice() else {
        return Err(invalid());
    };
    let Segment::Circle { center, radius, .. } = seg.segment else {
        return Err(invalid());
    };
    let (_, cap) = a
        .get("from")?
        .name()?
        .split_once('.')
        .filter(|(name, _)| *name == stock)
        .ok_or_else(invalid)?;
    let plane = sketch.plane;
    let start = plane.at(center.x, center.y);
    let forward = plane.z * height.signum();
    let end = match cap {
        "start" => false,
        "end" => true,
        "top" | "bottom" | "front" | "back" | "left" | "right" => {
            let dot = axes(cap, 0.)?.z.dot(forward);
            if dot.abs() < 1. - 1e-9 {
                return Err(invalid());
            }
            dot > 0.
        }
        _ => return Err(invalid()),
    };
    let axis = if end {
        Plane::new(start, forward, plane.x)?
    } else {
        Plane::new(start + plane.z * *height, -forward, plane.x)?
    };
    let height = height.abs();
    let pitch = a.get("pitch")?.positive()?;
    let length = a.get("length")?.positive()?;
    let depth = 17. * 3_f64.sqrt() * pitch / 48.;
    if length > height || length < pitch / 2. || depth >= radius {
        return Err(Diagnostic::new("invalid thread dimensions"));
    }
    let z = height - length + pitch * 7. / 16.;
    let (outer, inner) = (radius + 0.05 * pitch, radius - depth);
    let half_width = pitch * (7. / 16. + 0.05 / 3_f64.sqrt());
    let cutter = flanks(z, (outer, half_width), (inner, pitch / 12.));
    warnings.push(
        "External thread uses a flat-root 60 degree helical cut without tolerance class or runout."
            .into(),
    );
    groove(id, &axis, &cutter, pitch, length, hand(a)?)
}

fn flanks(z: f64, (outer, a): (f64, f64), (inner, b): (f64, f64)) -> Profile {
    Profile::polygon(
        &[
            Vec2::new(outer, z - a),
            Vec2::new(inner, z - b),
            Vec2::new(inner, z + b),
            Vec2::new(outer, z + a),
        ],
        &["flank"; 4],
    )
}

fn groove(
    id: &str,
    axis: &Plane,
    cutter: &Profile,
    pitch: f64,
    length: f64,
    sign: f64,
) -> Result<Brep> {
    let mut tool = sweep::helix(
        cutter,
        &axes("xz", 0.)?,
        &helix(pitch, sign),
        turns(length / pitch)?,
        id,
    )?;
    tool.transform(&axis.to_transform());
    Ok(tool)
}

#[derive(Clone, Copy)]
pub(super) struct Metric {
    pub major: f64,
    pub pitch: f64,
    pub drill: f64,
}

impl Metric {
    pub fn parse(spec: &str) -> Result<Self> {
        let (size, step) = spec
            .split_once(['x', '×'])
            .map_or((spec, None), |(size, step)| (size, Some(step)));
        let invalid = || Diagnostic::new("unsupported metric thread designation");
        let (major, coarse, drill) = match size {
            "M1.6" => (1.6, 0.35, 1.25),
            "M2" => (2., 0.4, 1.6),
            "M2.5" => (2.5, 0.45, 2.05),
            "M3" => (3., 0.5, 2.5),
            "M4" => (4., 0.7, 3.3),
            "M5" => (5., 0.8, 4.2),
            "M6" => (6., 1., 5.),
            "M8" => (8., 1.25, 6.8),
            "M10" => (10., 1.5, 8.5),
            "M12" => (12., 1.75, 10.2),
            "M14" => (14., 2., 12.),
            "M16" => (16., 2., 14.),
            "M18" => (18., 2.5, 15.5),
            "M20" => (20., 2.5, 17.5),
            "M22" => (22., 2.5, 19.5),
            "M24" => (24., 3., 21.),
            _ => return Err(invalid()),
        };
        let pitch = match step {
            None => coarse,
            Some(s) => s.parse::<f64>().map_err(|_| invalid())?,
        };
        let drill = match (size, pitch) {
            (_, p) if p == coarse => drill,
            ("M6", 0.75) => 5.25,
            ("M8", 1.) => 7.,
            ("M10", 1.25) => 8.75,
            ("M12", 1.5) => 10.5,
            _ => return Err(invalid()),
        };
        Ok(Self {
            major,
            pitch,
            drill,
        })
    }
    pub fn minor(self) -> f64 {
        self.major - 5. * 3_f64.sqrt() * self.pitch / 8.
    }
    pub fn tap(self, id: &str, axis: &Plane, depth: f64, sign: f64) -> Result<Brep> {
        let p = self.pitch;
        if depth < p {
            return Err(Diagnostic::new("thread needs at least one pitch of depth"));
        }
        // The 60° flanks cross the basic minor diameter at ±3P/8.
        // Extend slightly into the bore to give the boolean a clean overlap.
        let (outer, inner) = (self.major / 2., self.minor() / 2. - 0.04 * p);
        let (a, b) = (p / 16., p * (3. / 8. + 0.04 / 3_f64.sqrt()));
        let cutter = flanks(-0.5 * p, (outer, a), (inner, b));
        groove(id, axis, &cutter, p, depth, sign)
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
fn coil(id: &str, p: &Profile, a: &Args, warnings: &mut Vec<String>) -> Result<Brep> {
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
        warnings.push("Variable pitch uses linear interpolation and a sampled spline. Verify the coil before fabrication.".into());
        return spline(id, p, BSpline::interpolate_bessel(&pts)?);
    }
    constant(pitch.positive()?, t.scalar()?)
}
pub(super) fn tube(id: &str, a: &Args, warnings: &mut Vec<String>) -> Result<Brep> {
    a.validate(0..=1, &["along", "bend", "d", "r", "wall"])?;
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
