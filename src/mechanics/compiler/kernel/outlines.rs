//! Numerical constructions specific to ACL, in sketch millimetres.
use super::{Args, Diagnostic, Expr, Result, Vec2, point};
use std::f64::consts::{PI, TAU};
pub(super) fn gear(a: &Args) -> Result<Vec<Vec2>> {
    a.validate(1..=1, &["module", "shift", "backlash", "turn", "inside"])?;
    let teeth = a.pos[0].count()?;
    let module = a.get("module")?.positive()?;
    let shift = a.opt("shift").map(Expr::scalar).transpose()?.unwrap_or(0.);
    let backlash = a.length("backlash", 0.)?;
    if !(3..=128).contains(&teeth) {
        return Err(Diagnostic::new("expected 3 to 128 gear teeth"));
    }
    let inside = a.flag("inside")?;
    if inside && shift != 0. {
        return Err(Diagnostic::new(
            "profile shift on an internal gear is unsupported",
        ));
    }
    shifted_gear(teeth, module, shift, backlash, inside)
        .ok_or_else(|| Diagnostic::new("invalid gear dimensions"))
}
// Spur gear, 20 degree pressure angle, positive or negative profile shift.
// Four chords per flank in roll-angle space, as observed in a ShapeKit export.
// No claim about a hob, the root fillet or meshing under load.
fn shifted_gear(
    teeth: usize,
    module: f64,
    shift: f64,
    backlash: f64,
    inside: bool,
) -> Option<Vec<Vec2>> {
    let n = teeth as f64;
    let pressure = 20_f64.to_radians();
    let radius = n * module / 2.;
    // An internal profile is the cutter for the space between teeth.
    // Backlash widens that space. Its outer radius reaches the dedendum.
    let (root, tip) = if inside {
        (radius - module, radius + 1.25 * module)
    } else {
        (
            radius + module * (shift - 1.25),
            radius + module * (1. + shift),
        )
    };
    let base = radius * pressure.cos();
    if root <= 0. || tip <= base || backlash < 0. || shift.abs() > 1. || (inside && root < base) {
        return None;
    }
    let backlash = if inside { -backlash } else { backlash };
    let half =
        (PI / 2. + 2. * shift * pressure.tan() - backlash / module) / n + pressure.tan() - pressure;
    let roll = |r: f64| ((r / base).powi(2) - 1.).max(0.).sqrt();
    let angle = |u: f64| half - u + u.atan();
    let (lo, hi) = (roll(root), roll(tip));
    if angle(lo) >= PI / n || angle(hi) <= 0. {
        return None;
    }
    let mut outline = Vec::new();
    for tooth in 0..teeth {
        let axis = TAU * tooth as f64 / n;
        for side in [-1., 1.] {
            let point = |r: f64, u: f64| {
                let a = axis + side * angle(u);
                [r * a.cos(), r * a.sin()]
            };
            if root < base && side < 0. {
                outline.push(point(root, lo));
            }
            for i in 0..=4 {
                let fraction = (if side < 0. { i } else { 4 - i }) as f64 / 4.;
                let u = lo + (hi - lo) * fraction;
                outline.push(point(base * u.hypot(1.), u));
            }
            if root < base && side > 0. {
                outline.push(point(root, lo));
            }
        }
    }
    Some(outline.into_iter().map(|[x, y]| Vec2::new(x, y)).collect())
}
pub(super) fn stroke(a: &Args, warnings: &mut Vec<String>) -> Result<Vec<Vec2>> {
    a.validate(1..=1, &["width"])?;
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
        warnings.push(
            "A tight turn trimmed the inside of a mitered stroke. Check the local width.".into(),
        );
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
