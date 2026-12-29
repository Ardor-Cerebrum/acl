//! Geometric constructions for literal, unambiguous Partdown 3 profiles.
//! The generated features go through the same dimensional and solid checks.
use super::{Edits, Result, Token, Tokens, args, field, number, span};
use std::{
    f64::consts::{PI, TAU},
    fmt::Write,
};

fn literal(v: Tokens<'_>, length: bool) -> Option<f64> {
    let (sign, v) = match v {
        [a, tail @ ..] if a.text == "-" => (-1., tail),
        _ => (1., v),
    };
    let n = v.first()?.text.parse::<f64>().ok()?;
    if n == 0.
        && (v.len() == 1
            || (length && v.len() == 2 && matches!(v[1].text, "mm" | "cm" | "inch" | "m")))
    {
        return Some(0.);
    }
    Some(sign * number(v, length)?)
}
fn vector(v: Tokens<'_>) -> Option<[f64; 2]> {
    if v.first()?.text != "[" {
        return None;
    }
    let (a, end) = args(v).ok()?;
    if a.len() != 2 || end + 1 != v.len() {
        return None;
    }
    Some([literal(a[0], true)?, literal(a[1], true)?])
}
fn points(v: Tokens<'_>) -> Option<Vec<[f64; 2]>> {
    if v.first()?.text != "[" {
        return None;
    }
    let (a, end) = args(v).ok()?;
    if end + 1 != v.len() || a.len() > 1024 {
        return None;
    }
    a.iter().map(|p| vector(p)).collect()
}
fn polygon(points: &[[f64; 2]]) -> String {
    let mut s = "polygon([".to_string();
    for (i, [x, y]) in points.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        write!(s, "[{x:.10},{y:.10}]").unwrap();
    }
    s.push_str("])");
    s
}

// Spur gear, 20 degree pressure angle, positive or negative profile shift.
// Four chords per flank in roll-angle space, as observed in a ShapeKit export.
// No claim about a hob, the root fillet or meshing under load.
fn shifted_gear(a: &[Tokens<'_>]) -> Option<String> {
    let teeth = a.first()?.first()?.text.parse::<usize>().ok()?;
    if a[0].len() != 1 || !(3..=128).contains(&teeth) {
        return None;
    }
    let module = number(field(a, "module")?, true)?;
    let shift = literal(field(a, "shift")?, false)?;
    let backlash = match (field(a, "backlash"), a.len()) {
        (Some(val), 4) => literal(val, true)?,
        (None, 3) => 0.,
        _ => return None,
    };
    let n = teeth as f64;
    let pressure = 20_f64.to_radians();
    let radius = n * module / 2.;
    let root = radius + module * (shift - 1.25);
    let tip = radius + module * (1. + shift);
    let base = radius * pressure.cos();
    if root <= 0. || tip <= base || backlash < 0. || shift.abs() > 1. {
        return None;
    }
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
    Some(polygon(&outline))
}

// Offset both sides of a literal open polyline. At interior vertices solve
// dot(displacement, normal) = half_width for the two adjacent normals.
fn stroke(before: Tokens<'_>, a: &[Tokens<'_>]) -> Option<String> {
    if a.len() != 2 {
        return None;
    }
    let radius = number(field(a, "width")?, true)? / 2.;
    let seq = match a[0] {
        [key] => {
            let pos = before.windows(4).rposition(|w| {
                w[0].text == "let" && w[1].text == key.text && w[2].text == "=" && w[3].text == "["
            })? + 3;
            let (_, end) = args(&before[pos..]).ok()?;
            &before[pos..=pos + end]
        }
        p => p,
    };
    let p = points(seq)?;
    if p.len() < 3 || p.first() == p.last() {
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
    trim_reversed(&mut left, &p);
    trim_reversed(&mut right, &p);
    left.extend(right.into_iter().rev());
    Some(polygon(&left))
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

// Split only overlapping *recesses*, and only if their pilots remain
// disjoint and the operation name is not subsequently used as a group.
fn recesses(src: &str, t: Tokens<'_>, idx: usize, end: usize, a: &[Tokens<'_>]) -> Option<String> {
    if idx < 2 || t[idx - 1].text != "=" {
        return None;
    }
    let id = t[idx - 2].text;
    if t[end + 1..].iter().any(|token| token.text == id) {
        return None;
    }
    let d = number(field(a, "d")?, true)?;
    let rim = number(
        field(a, "counterbore_d").or_else(|| field(a, "countersink_d"))?,
        true,
    )?;
    let at = field(a, "at")?;
    let centers = points(at)?;
    if !(2..=64).contains(&centers.len()) {
        return None;
    }
    let mut merge = false;
    for (i, p) in centers.iter().enumerate() {
        for q in &centers[..i] {
            let dist = (p[0] - q[0]).hypot(p[1] - q[1]);
            if dist <= d {
                return None;
            }
            merge |= dist < rim;
        }
    }
    if !merge {
        return None;
    }
    let call = span(&t[idx..=end]);
    if call.len() * centers.len() > 64 * 1024 {
        return None;
    }
    let location = span(at);
    let mut out = String::new();
    for (i, point) in args(at).ok()?.0.iter().enumerate() {
        if i > 0 {
            write!(out, " acl_recess_{id}_{i} = ").unwrap();
        }
        out.push_str(&src[call.start..location.start]);
        out.push_str(&src[span(point)]);
        out.push_str(&src[location.end..call.end]);
    }
    Some(out)
}

// Coordinates rounded to four decimal places can place a preceding line
// end a few nanometres off the arc. Project only within 0.00005 mm.
fn project(line: Tokens<'_>, a: &[Tokens<'_>]) -> Option<String> {
    let [x, y] = vector(line)?;
    let [u, v] = vector(a.first()?)?;
    let [cx, cy] = vector(field(a, "center")?)?;
    let r = (x - cx).hypot(y - cy);
    let target = (u - cx).hypot(v - cy);
    if r < 1e-4 || !(1e-9..=0.00005).contains(&(r - target).abs()) {
        return None;
    }
    let sx = cx + (x - cx) * target / r;
    let sy = cy + (y - cy) * target / r;
    Some(format!("[{sx:.12} mm, {sy:.12} mm]"))
}

pub(super) fn expand(
    src: &str,
    t: &[Token<'_>],
    edits: &mut Edits,
    warnings: &mut Vec<String>,
) -> Result<()> {
    for (idx, w) in t.windows(2).enumerate() {
        if w[1].text != "(" || !matches!(w[0].text, "gear" | "stroke" | "hole" | "edges" | "line") {
            continue;
        }
        let (a, n) = args(&t[idx + 1..])?;
        let end = idx + 1 + n;
        let (replacement, warning) = match w[0].text {
            "gear" => (
                shifted_gear(&a),
                "Shifted gear uses four chords per involute flank. Verify undercut and backlash before manufacture.",
            ),
            "stroke" => (
                stroke(&t[..idx], &a),
                "Polyline stroke uses flat ends and miter joins.",
            ),
            "hole" => (
                recesses(src, t, idx, end, &a),
                "Intersecting head recesses cut sequentially. Check fastener head clearance.",
            ),
            "edges"
                if a.len() == 3
                    && a[0].len() == 3
                    && a[1].len() == 3
                    && a[0][0].text == a[1][0].text
                    && a[0][1].text == "."
                    && a[1][1].text == "."
                    && matches!(a[0][2].text, "top" | "bottom")
                    && a[1][2].text == "sides"
                    && a[2][0].text == "near"
                    && field(&a, "near").is_some()
                    && t[..idx].windows(3).any(|w| {
                        w[0].text == a[0][0].text && w[1].text == "=" && w[2].text == "extrude"
                    }) =>
            {
                (
                    Some(format!("edges({})", &src[span(a[2])])),
                    "Qualified edge selection uses the global near point. Check that the selected edge is on the intended rim.",
                )
            }
            "line"
                if a.len() == 1
                    && t.get(end + 1).is_some_and(|k| k.text == ",")
                    && t.get(end + 2).is_some_and(|k| k.text == "arc")
                    && t.get(end + 3).is_some_and(|k| k.text == "(") =>
            {
                let (arc, _) = args(&t[end + 3..])?;
                if let Some(corrected) = project(a[0], &arc) {
                    edits.push((span(a[0]), corrected));
                    warnings.push(
                        "Projected a rounded line endpoint onto its arc by at most 0.00005 mm."
                            .into(),
                    );
                }
                continue;
            }
            _ => continue,
        };
        if let Some(s) = replacement {
            edits.push((span(&t[idx..=end]), s));
            warnings.push(warning.into());
        }
    }
    Ok(())
}
