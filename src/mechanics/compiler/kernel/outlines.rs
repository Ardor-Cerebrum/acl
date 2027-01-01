//! Numerical constructions specific to ACL, in sketch millimetres.
use super::{Args, Diagnostic, Expr, Result, Vec2, point};
use crate::schema::mechanics as schema;
use crate::{Warning, WarningCode};
use springrep::profile::{NamedSegment, Profile, region::Region};
use std::f64::consts::{PI, TAU};

pub(super) fn gear(a: &Args, warnings: &mut Vec<Warning>) -> Result<Region> {
    a.validate(
        1..=1,
        &[
            "module",
            "shift",
            "backlash",
            "turn",
            "inside",
            "pressure_angle",
            "arcs",
            "segments",
        ],
    )?;
    let teeth = a.pos[0].count()?;
    let module = a.get("module")?.positive()?;
    let shift = a.opt("shift").map(Expr::scalar).transpose()?.unwrap_or(0.);
    let backlash = a.length("backlash", 0.)?;
    let pressure = a
        .opt("pressure_angle")
        .map(Expr::angle)
        .transpose()?
        .unwrap_or(20_f64.to_radians());
    let inside = a.flag("inside")?;
    let arcs = a.flag("arcs")?;
    let steps = a.opt("segments").map(Expr::count).transpose()?.unwrap_or(4);
    let invalid = || Diagnostic::new("invalid gear dimensions");
    if !(3..=128).contains(&teeth)
        || steps > 32
        || teeth * (steps + 2) * 2 > 4096
        || !(0. < pressure && pressure < PI / 2.)
        || backlash < 0.
        || shift.abs() > 1.
    {
        return Err(invalid());
    }
    let n = teeth as f64;
    let radius = n * module / 2.;
    // The inside profile is a space cutter. Positive shift raises both radii.
    // The specified transverse backlash opens a space and narrows a tooth.
    let (dedendum, addendum) = if inside { (1., 1.25) } else { (1.25, 1.) };
    let root = radius + module * (shift - dedendum);
    let tip = radius + module * (shift + addendum);
    let base = radius * pressure.cos();
    if root <= 0. || tip <= base || (inside && root < base) {
        return Err(invalid());
    }
    let relief = if inside { backlash } else { -backlash };
    let roll = |r: f64| ((r / base).powi(2) - 1.).max(0.).sqrt();
    let (lo, hi) = (roll(root), roll(tip));
    // A chord intrudes into the tooth space. In roll coordinates the
    // involute's normal acceleration is rb * u and the linear interpolation
    // error is bounded by rb * max(u) * step² / 8. A rotation by epsilon
    // adds rb * epsilon of normal relief. External teeth already lose
    // material to chording, so only open the internal cutter.
    let step = (hi - lo) / steps as f64;
    let compensation = if inside && !arcs {
        hi * step * step / 8.
    } else {
        0.
    };
    let half = (PI / 2. + 2. * shift * pressure.tan() + relief / module) / n + pressure.tan()
        - pressure
        + compensation;
    let angle = |u: f64| half - u + u.atan();
    if angle(lo) >= PI / n || angle(hi) <= 0. {
        return Err(invalid());
    }
    let mut pts = Vec::new();
    let mut curves = Vec::new();
    let gap = TAU / n - 2. * angle(lo);
    for tooth in 0..teeth {
        let axis = TAU * tooth as f64 / n;
        for side in [-1., 1.] {
            let point = |r: f64, u: f64| {
                let a = axis + side * angle(u);
                Vec2::new(r * a.cos(), r * a.sin())
            };
            let involute = |u: f64| point(base * u.hypot(1.), u);
            let station = |i: usize| {
                let j = if side < 0. { i } else { steps - i };
                lo + (hi - lo) * (j as f64 / steps as f64)
            };
            if root < base && side < 0. {
                if !arcs {
                    pts.push(point(root, lo));
                } else {
                    curves.push(NamedSegment::line(point(root, lo), involute(lo), "root"));
                }
            }
            for i in 0..=steps {
                let u = station(i);
                let p = involute(u);
                if !arcs {
                    pts.push(p);
                } else if i < steps {
                    let v = station(i + 1);
                    let q = involute(v);
                    let (c, _) = super::profile::through(p, involute((u + v) / 2.), q)?;
                    let (x, y) = (p - c, q - c);
                    let sweep = x.cross(y).atan2(x.dot(y));
                    curves.push(NamedSegment::arc(
                        c,
                        x.norm(),
                        x.y.atan2(x.x),
                        sweep,
                        "flank",
                    ));
                }
            }
            if root < base && side > 0. {
                if !arcs {
                    pts.push(point(root, lo));
                } else {
                    curves.push(NamedSegment::line(involute(lo), point(root, lo), "root"));
                }
            }
            if arcs {
                curves.push(if side < 0. {
                    NamedSegment::arc(Vec2::ZERO, tip, axis - angle(hi), 2. * angle(hi), "tip")
                } else {
                    NamedSegment::arc(Vec2::ZERO, root, axis + angle(lo), gap, "root")
                });
            }
        }
    }
    let method = if arcs { "fitted arcs" } else { "chords" };
    let kind = if inside { "Internal" } else { "Spur" };
    warnings.push(Warning::new(WarningCode::GearProfile, format!("{kind} gear uses {steps} {method} per involute flank. Check tooth thickness, undercut and backlash.")));
    if arcs {
        Ok(Region::of(&Profile::outline(curves))?)
    } else {
        Ok(Region::polygon(&pts))
    }
}
pub(super) fn stroke(a: &Args, warnings: &mut Vec<Warning>) -> Result<Vec<Vec2>> {
    a.validate_signature(&schema::STROKE_POINTS)?;
    let p = a.pos[0]
        .list()?
        .iter()
        .map(|v| {
            let p = point(v)?;
            Ok([p.x, p.y])
        })
        .collect::<Result<Vec<_>>>()?;
    let radius = a.get("width")?.positive()? / 2.;
    let vertices = miter(&p, radius).ok_or_else(|| Diagnostic::new("invalid open stroke"))?;
    // A flat-ended mitered strip has area width × centreline length.
    // Tight turns can trim an inside corner and break this identity.
    let length: f64 = p
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    let area = vertices
        .windows(2)
        .map(|w| (w[0] - vertices[0]).cross(w[1] - vertices[0]))
        .sum::<f64>()
        .abs()
        / 2.;
    let target = length * radius * 2.;
    if vertices.len() != 2 * p.len() || (area - target).abs() > 1e-9 * target.max(1.) {
        warnings.push(Warning::new(
            WarningCode::TrimmedStroke,
            "A tight turn trimmed the inside of a mitered stroke. Check the local width.",
        ));
    }
    Ok(vertices)
}
// Offset both sides of a literal open polyline. At interior vertices solve
// dot(displacement, normal) = half_width for the two adjacent normals.
fn miter(p: &[[f64; 2]], radius: f64) -> Option<Vec<Vec2>> {
    if p.len() < 2 || p.first() == p.last() {
        return None;
    }
    let mut normals = Vec::new();
    for w in p.windows(2) {
        let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let d = dx.hypot(dy);
        if d < 1e-8 {
            return None;
        }
        normals.push([-dy / d, dx / d]);
    }
    let mut left = Vec::new();
    let mut right = Vec::new();
    for (i, [x, y]) in p.iter().enumerate() {
        let a = normals[i.saturating_sub(1)];
        let b = normals[i.min(normals.len() - 1)];
        let scale = 1. + a[0] * b[0] + a[1] * b[1];
        if scale < 1e-6 {
            return None;
        }
        let [u, v] = [0, 1].map(|k| radius * (a[k] + b[k]) / scale);
        left.push([x + u, y + v]);
        right.push([x - u, y - v]);
    }
    trim_reversed(&mut left, p);
    trim_reversed(&mut right, p);
    left.extend(right.into_iter().rev());
    Some(left.into_iter().map(|[x, y]| Vec2::new(x, y)).collect())
}

// A short segment at an inside corner may reverse when offset. Its two
// adjacent segments then meet before the miter. Trim just that local loop.
fn trim_reversed(side: &mut Vec<[f64; 2]>, path: &[[f64; 2]]) {
    let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
    for i in (1..path.len() - 2).rev() {
        if i + 2 >= side.len() {
            continue;
        }
        let dir = sub(path[i + 1], path[i]);
        let actual = sub(side[i + 1], side[i]);
        if dir[0] * actual[0] + dir[1] * actual[1] >= 0. {
            continue;
        }
        let start = side[i - 1];
        let ab = sub(side[i], start);
        let cd = sub(side[i + 2], side[i + 1]);
        let delta = sub(side[i + 1], start);
        let det = cross(ab, cd);
        let (t, u) = (cross(delta, cd) / det, cross(delta, ab) / det);
        if (0.0..1.0).contains(&t) && (0.0..1.0).contains(&u) {
            side[i] = [start[0] + t * ab[0], start[1] + t * ab[1]];
            side.remove(i + 1);
        }
    }
}
