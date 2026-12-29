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
fn hand(a: &Args) -> Result<f64> {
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
    a.validate(1..=1, &["from", "pitch", "length"])?;
    let stock = a.pos[0]
        .name()?
        .strip_suffix(".sides")
        .ok_or_else(|| Diagnostic::new("expected cylinder.sides"))?;
    let invalid = || Diagnostic::new("expected the top of a centred upright cylinder");
    let (sketch, height, cut) = features
        .get(stock)
        .and_then(|f| f.tool.as_ref())
        .ok_or_else(invalid)?;
    if *cut || sketch.plane != Plane::WORLD || a.get("from")?.name()? != format!("{stock}.top") {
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
    if center.norm() > 1e-9 {
        return Err(invalid());
    }
    let pitch = a.get("pitch")?.positive()?;
    let length = a.get("length")?.positive()?;
    let depth = 17. * 3_f64.sqrt() * pitch / 48.;
    if length > *height || length < pitch / 2. || depth >= radius {
        return Err(Diagnostic::new("invalid thread dimensions"));
    }
    let z = height - length + pitch * 7. / 16.;
    let (outer, inner) = (radius + 0.05 * pitch, radius - depth);
    let a = pitch * (7. / 16. + 0.05 / 3_f64.sqrt());
    let b = pitch / 12.;
    let cutter = Profile::polygon(
        &[
            Vec2::new(outer, z - a),
            Vec2::new(inner, z - b),
            Vec2::new(inner, z + b),
            Vec2::new(outer, z + a),
        ],
        &["flank"; 4],
    );
    warnings.push(
        "External thread uses a flat-root 60 degree helical cut without tolerance class or runout."
            .into(),
    );
    Ok(sweep::helix(
        &cutter,
        &axes("xz", 0.)?,
        &helix(pitch, 1.),
        turns(length / pitch)?,
        id,
    )?)
}

fn spline(id: &str, p: &Profile, points: &[Vec3]) -> Result<Brep> {
    if !(2..=5120).contains(&points.len()) {
        return Err(Diagnostic::new("expected 2 to 5120 spline points"));
    }
    let path = Curve::BSpline(BSpline::interpolate_bessel(points)?);
    let domain = path.domain();
    let (start, tangent) = path.d1(domain.0);
    let frame = Plane::from_axis(start, tangent)?;
    Ok(sweep::along_curve(p, &frame, &path, domain, 0., id)?)
}
fn coil(id: &str, p: &Profile, a: &Args, warnings: &mut Vec<String>) -> Result<Brep> {
    a.validate(0..=0, &["d", "r", "pitch", "turns", "hand"])?;
    let r = a.diameter()? / 2.;
    let sign = hand(a)?;
    let t = a.get("turns")?;
    let pitch = a.get("pitch")?;
    if let Expr::List(spans) = t {
        let knots = pitch
            .list()?
            .iter()
            .map(Expr::positive)
            .collect::<Result<Vec<_>>>()?;
        if spans.is_empty() || spans.len() > 256 || spans.len() + 1 != knots.len() {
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
        return spline(id, p, &pts);
    }
    let h = helix(pitch.positive()?, sign);
    let f = Plane::new(Vec3::X * r, Vec3::new(0., sign * r, h.rise), Vec3::X)?;
    Ok(sweep::helix(p, &f, &h, turns(t.scalar()?)?, id)?)
}
pub(super) fn tube(id: &str, a: &Args, warnings: &mut Vec<String>) -> Result<Brep> {
    a.validate(0..=0, &["along", "bend", "d", "r"])?;
    let profile = Profile::circle(Vec2::ZERO, a.diameter()?);
    let path = a.get("along")?;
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
            return spline(id, &profile, &points);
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
