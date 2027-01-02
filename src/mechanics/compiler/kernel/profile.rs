use super::{Args, Diagnostic, Expr, Result, Vec2, font, outlines, point};
use crate::schema::mechanics as schema;
use crate::{Warning, WarningCode};
use springrep::profile::{
    NamedSegment, Profile,
    region::{Geom, Op, Region},
};
use springrep::{geom::BSpline, math::Vec3, profile::Segment};
use std::{
    collections::{BTreeMap, BTreeSet},
    f64::consts::{PI, TAU},
};

fn center(a: &Args) -> Result<Vec2> {
    Ok(a.opt("center")
        .map(point)
        .transpose()?
        .unwrap_or(Vec2::ZERO))
}
fn polar(angle: f64) -> Vec2 {
    Vec2::new(angle.cos(), angle.sin())
}
fn direction(v: Vec2) -> f64 {
    v.y.atan2(v.x)
}
fn map(mut r: Region, move_point: impl Fn(Vec2) -> Vec2, reflect: bool) -> Region {
    for lp in &mut r.loops {
        for s in &mut lp.segs {
            s.geom = match s.geom {
                Geom::Line { a, b } => Geom::Line {
                    a: move_point(a),
                    b: move_point(b),
                },
                Geom::Arc { c, r, a0, sweep } => {
                    let start = move_point(c + polar(a0) * r);
                    let c = move_point(c);
                    Geom::Arc {
                        c,
                        r,
                        a0: direction(start - c),
                        sweep: if reflect { -sweep } else { sweep },
                    }
                }
            };
            if reflect {
                s.geom = s.geom.reversed()
            }
        }
        if reflect {
            lp.segs.reverse()
        }
    }
    r
}
fn turn(p: Vec2, o: Vec2, angle: f64) -> Vec2 {
    let v = p - o;
    o + v * angle.cos() + v.perp() * angle.sin()
}
fn round(r: &mut Region, radii: &[f64]) -> Result<()> {
    for (li, lp) in r.loops.iter_mut().enumerate() {
        for (i, s) in lp.segs.iter_mut().enumerate() {
            s.names = [format!("{li}_{i}")].into_iter().collect();
        }
    }
    for li in 0..r.loops.len() {
        let n = r.loops[li].segs.len();
        if n <= 1 {
            continue;
        }
        if radii.len() != 1 && radii.len() != n {
            return Err(Diagnostic::new("expected one corner radius per vertex"));
        }
        let segments = &r.loops[li].segs;
        let tangents: Vec<_> = (0..n)
            .map(|i| {
                segments[(i + n - 1) % n]
                    .geom
                    .tangent(1.)
                    .dot(segments[i].geom.tangent(0.))
                    > 1. - 1e-10
            })
            .collect();
        for (i, tangent) in tangents.into_iter().enumerate() {
            if tangent {
                continue;
            }
            let radius = radii[i % radii.len()];
            if radius < 0. {
                return Err(Diagnostic::new("negative corner radius"));
            }
            if radius > 0. {
                r.fillet(
                    &format!("{li}_{}", (i + n - 1) % n),
                    &format!("{li}_{i}"),
                    radius,
                )?;
            }
        }
    }
    Ok(())
}
pub(super) fn inner_meridian(profile: &Profile, axis: &str, at: f64, wall: f64) -> Result<Profile> {
    let half = Region::of(profile)?;
    let other = map(
        half.clone(),
        |p| {
            if axis == "x" {
                Vec2::new(p.x, 2. * at - p.y)
            } else {
                Vec2::new(2. * at - p.x, p.y)
            }
        },
        true,
    );
    let inner = half.combine(&other, Op::Add)?.merged().offset(-wall)?;
    let inside = inner.combine(&half, Op::Intersect)?.merged();
    inside.check_simple()?;
    let mut profiles = inside.profiles()?;
    if profiles.len() != 1 {
        return Err(Diagnostic::new("expected one inner meridian"));
    }
    Ok(profiles.remove(0))
}
fn polygon(mut pts: Vec<Vec2>, corner: Option<&Expr>) -> Result<Region> {
    if pts.len() > 3 && pts.first() == pts.last() {
        pts.pop();
    }
    if !(3..=4096).contains(&pts.len()) {
        return Err(Diagnostic::new("expected 3 to 4096 vertices"));
    }
    let mut r = Region::polygon(&pts);
    if let Some(c) = corner {
        let mut radii = match c {
            Expr::List(items) => items.iter().map(Expr::mm).collect::<Result<Vec<_>>>()?,
            _ => vec![c.mm()?],
        };
        if r.loops[0].segs[0].geom.start() != pts[0] {
            radii.reverse()
        }
        round(&mut r, &radii)?
    }
    Ok(r)
}

fn slot(a: &Args) -> Result<Region> {
    a.validate_signature(&schema::SLOT)?;
    let (p, q) = (point(a.get("from")?)?, point(a.get("to")?)?);
    let r = a.get("width")?.positive()? / 2.;
    let s = a
        .opt("end_width")
        .map(Expr::positive)
        .transpose()?
        .unwrap_or(r * 2.)
        / 2.;
    tapered_slot(p, q, r, s)
}

fn tapered_slot(p: Vec2, q: Vec2, r: f64, s: f64) -> Result<Region> {
    let d = p.dist(q);
    if d <= (r - s).abs() {
        return Err(Diagnostic::new("slot ends must have distinct tangents"));
    }
    let alpha = ((r - s) / d).acos();
    let start = direction(q - p) - alpha;
    let end = start + 2. * alpha;
    let (u, v) = (polar(start), polar(end));
    let path = Profile::outline(vec![
        NamedSegment::line(p + u * r, q + u * s, "side"),
        NamedSegment::arc(q, s, start, 2. * alpha, "side"),
        NamedSegment::line(q + v * s, p + v * r, "side"),
        NamedSegment::arc(p, r, end, TAU - 2. * alpha, "side"),
    ]);
    Ok(Region::of(&path)?)
}

pub(super) fn through(p: Vec2, m: Vec2, q: Vec2) -> Result<(Vec2, f64)> {
    let u = m - p;
    let v = q - p;
    let det = u.cross(v);
    if det.abs() < 1e-12 || det.abs() < 1e-10 * u.norm() * v.norm() {
        return Err(Diagnostic::new("collinear arc points"));
    }
    let sign = det.signum();
    let center = p + (u.perp() * v.dot(v) - v.perp() * u.dot(u)) * (0.5 / det);
    Ok((center, sign))
}

fn arc(p: Vec2, q: Vec2, b: &Args) -> Result<(Vec2, f64, f64)> {
    b.validate(1..=1, &["center", "radius", "way", "through"])?;
    let mut sign = match b.word("way", "ccw")? {
        "ccw" => 1.,
        "cw" => -1.,
        _ => return Err(Diagnostic::new("invalid arc direction")),
    };
    let c = if let Some(v) = b.opt("through") {
        b.validate(1..=1, &["through"])?;
        let m = point(v)?;
        let (c, orientation) = through(p, m, q)?;
        sign = orientation;
        c
    } else {
        match (b.opt("center"), b.opt("radius")) {
            (Some(c), None) => point(c)?,
            (None, Some(r)) => {
                let d = p.dist(q);
                let r = r.positive()?;
                if d > 2. * r + 1e-9 || d < 1e-9 {
                    return Err(Diagnostic::new("invalid arc radius"));
                }
                (p + q) * 0.5 + (q - p).perp() * (sign * (r * r - d * d * 0.25).max(0.).sqrt() / d)
            }
            _ => return Err(Diagnostic::new("expected either arc radius or center")),
        }
    };
    let r = q.dist(c);
    Ok((c, r, sign))
}

const SPLINE_TOLERANCE_MM: f64 = 0.002;

fn path_stroke(a: &Args, warnings: &mut Vec<Warning>) -> Result<Region> {
    a.validate_signature(&schema::STROKE_PATH)?;
    let half = a.get("width")?.positive()? / 2.;
    let mut start = point(&a.pos[0])?;
    if let [_, Expr::Call(name, args)] = a.pos.as_slice()
        && name == "spline"
    {
        let curve = spline_run(start, SplineContext::Stroke, args, warnings)?;
        let mut chords = Vec::new();
        if args.partdown2 {
            let budget = SPLINE_TOLERANCE_MM / 2.;
            flatten_spline(&curve, &mut chords, warnings, budget)?;
            chords = merge_chords(&chords, budget);
        } else {
            flatten_spline(&curve, &mut chords, warnings, SPLINE_TOLERANCE_MM)?;
        }
        let strips = chords
            .iter()
            .map(|chord| tapered_slot(chord.segment.start(), chord.segment.end(), half, half))
            .collect::<Result<Vec<_>>>()?;
        return combine(strips);
    }
    let mut out = Region::default();
    for (i, element) in a.pos[1..].iter().enumerate() {
        let ("arc", arg) = element.call()? else {
            return Err(Diagnostic::new("expected arc in stroke"));
        };
        arg.validate(1..=1, &["center", "radius", "way", "through"])?;
        let end = point(&arg.pos[0])?;
        let (c, r, sign) = arc(start, end, arg)?;
        if r <= half || (start.dist(c) - r).abs() > 1e-7 || start.dist(end) < 1e-8 {
            return Err(Diagnostic::new("invalid stroked arc"));
        }
        let (p, q) = if sign > 0. {
            (start, end)
        } else {
            (end, start)
        };
        let angle = direction(p - c);
        let sweep = (direction(q - c) - angle).rem_euclid(TAU);
        let cap = angle + sweep;
        let shape = Region::of(&Profile::outline(vec![
            NamedSegment::arc(c, r + half, angle, sweep, "outer"),
            NamedSegment::arc(q, half, cap, PI, "end"),
            NamedSegment::arc(c, r - half, cap, -sweep, "inner"),
            NamedSegment::arc(p, half, angle + PI, PI, "start"),
        ]))?;
        out = if i == 0 {
            shape
        } else {
            out.combine(&shape, Op::Add)?
        };
        start = end;
    }
    Ok(out)
}

enum SplineContext {
    Stroke,
    Path(Option<Vec2>),
}

fn spline_run(
    start: Vec2,
    context: SplineContext,
    b: &Args,
    warnings: &mut Vec<Warning>,
) -> Result<BSpline> {
    b.validate(1..=1, &["smooth"])?;
    let pts = b.pos[0].list()?;
    if pts.is_empty() || pts.len() > 512 {
        return Err(Diagnostic::new("expected 1 to 512 spline stations"));
    }
    let smooth = b.opt("smooth").is_some();
    let catmull_rom = b.partdown2 && matches!(context, SplineContext::Stroke) && !smooth;
    let mut p = start;
    let mut points = vec![Vec3::new(p.x, p.y, 0.)];
    let mut knots = vec![0.];
    for v in pts {
        let q = point(v)?;
        let gap = q.dist(p);
        if gap < 1e-8 {
            return Err(Diagnostic::new("repeated spline station"));
        }
        let step = if catmull_rom { 1. } else { gap.sqrt() };
        knots.push(knots.last().unwrap() + step);
        points.push(Vec3::new(q.x, q.y, 0.));
        p = q;
    }
    if catmull_rom {
        let last = points.len() - 1;
        return cubic_spans(&points, &knots, |i| {
            (points[(i + 1).min(last)] - points[i.saturating_sub(1)]) * 0.5
        });
    }
    let curve = BSpline::interpolate_at(&points, &knots)?;
    if !smooth {
        return Ok(curve);
    }
    if b.word("smooth", "")? != "start" {
        return Err(Diagnostic::new("expected smooth: start"));
    }
    let SplineContext::Path(Some(previous)) = context else {
        return Err(Diagnostic::new("smooth start needs a preceding line"));
    };
    let delta = start - previous;
    let t = Vec3::new(delta.x, delta.y, 0.)
        .unit()
        .ok_or_else(|| Diagnostic::new("zero tangent"))?;
    warnings.push(Warning::new(
        WarningCode::SplineTangent,
        "Spline start matches the preceding line with an estimated tangent magnitude.",
    ));
    cubic_spans(&points, &knots, |i| {
        let tangent = curve.eval_ders(knots[i], 1)[1];
        if i == 0 { t * tangent.norm() } else { tangent }
    })
}

fn cubic_spans(points: &[Vec3], knots: &[f64], tangent: impl Fn(usize) -> Vec3) -> Result<BSpline> {
    let mut control = vec![points[0]];
    let mut params = vec![0.; 4];
    let mut start = tangent(0);
    for (i, w) in knots.windows(2).enumerate() {
        let size = (w[1] - w[0]) / 3.;
        let end = tangent(i + 1);
        control.extend([
            points[i] + start * size,
            points[i + 1] - end * size,
            points[i + 1],
        ]);
        params.extend([w[1]; 3]);
        start = end;
    }
    params.push(*knots.last().unwrap());
    Ok(BSpline::new(3, params, control)?)
}

fn merge_chords(chords: &[NamedSegment], tolerance: f64) -> Vec<NamedSegment> {
    let mut result = Vec::new();
    let mut pending = vec![chords];
    while let Some(span) = pending.pop() {
        let a = span[0].segment.start();
        let (last, interior) = span.split_last().unwrap();
        let b = last.segment.end();
        let line = Geom::Line { a, b };
        let farthest = interior
            .iter()
            .enumerate()
            .map(|(i, chord)| (i + 1, line.closest(chord.segment.end()).0))
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((index, distance)) = farthest
            && (distance > tolerance || a.dist(b) < 1e-8)
        {
            let (left, right) = span.split_at(index);
            pending.extend([right, left]);
        } else {
            result.push(NamedSegment::line(a, b, "side"));
        }
    }
    result
}

fn flatten_span(
    curve: &BSpline,
    from: f64,
    to: f64,
    out: &mut Vec<NamedSegment>,
    tol: f64,
) -> Result<()> {
    let a = curve.eval_ders(from, 1);
    let b = curve.eval_ders(to, 1);
    let chord = b[0] - a[0];
    let error = |v: Vec3| (v * (to - from) - chord).norm() / 3.;
    if out.len() >= 4096 {
        return Err(Diagnostic::new("too many sketch segments"));
    }
    if error(a[1]).max(error(b[1])) <= tol {
        let xy = |p: Vec3| Vec2::new(p.x, p.y);
        out.push(NamedSegment::line(xy(a[0]), xy(b[0]), "side"));
        return Ok(());
    }
    let mid = (from + to) * 0.5;
    if mid <= from || mid >= to {
        return Err(Diagnostic::new("cannot meet the spline chord tolerance"));
    }
    flatten_span(curve, from, mid, out, tol)?;
    flatten_span(curve, mid, to, out, tol)
}

fn flatten_spline(
    curve: &BSpline,
    segments: &mut Vec<NamedSegment>,
    warnings: &mut Vec<Warning>,
    tol: f64,
) -> Result<()> {
    let (start, end) = curve.domain();
    for span in curve.knots().windows(2) {
        if span[0] >= start && span[1] <= end && span[0] < span[1] {
            flatten_span(curve, span[0], span[1], segments, tol)?;
        }
    }
    warnings.push(Warning::new(
        WarningCode::SplineChords,
        "Boolean sketch uses spline chords with a 0.002 mm deviation limit before clipping.",
    ));
    Ok(())
}

fn closed_spline(a: &Args, warnings: &mut Vec<Warning>) -> Result<Region> {
    a.validate_signature(&schema::SPLINE_PROFILE)?;
    let mut stations = locations(&a.pos[0])?;
    if stations.len() > 3 && stations.first() == stations.last() {
        stations.pop();
    }
    if !(3..=512).contains(&stations.len()) {
        return Err(Diagnostic::new("expected 3 to 512 closed spline stations"));
    }
    let points: Vec<_> = stations.iter().map(|p| Vec3::new(p.x, p.y, 0.)).collect();
    let curve = BSpline::interpolate_periodic(&points)?;
    let mut segments = Vec::new();
    flatten_spline(&curve, &mut segments, warnings, SPLINE_TOLERANCE_MM)?;
    Region::of(&Profile::outline(segments)).map_err(Into::into)
}

fn path_segments(a: &Args, warnings: &mut Vec<Warning>, native: bool) -> Result<Vec<NamedSegment>> {
    const MAX_PROJECTION_MM: f64 = 0.00005;
    a.validate_signature(&schema::PATH)?;
    let origin = point(&a.pos[0])?;
    let mut first = origin;
    let mut p = origin;
    let mut segments = Vec::new();
    let mut last_line = None;
    for (i, e) in a.pos.iter().enumerate().skip(1) {
        let (name, b) = e.call()?;
        if name == "spline" {
            let curve = spline_run(p, SplineContext::Path(last_line), b, warnings)?;
            let end = curve.eval(curve.domain().1);
            if native {
                segments.push(NamedSegment::new(
                    Segment::Spline {
                        curve,
                        reversed: false,
                    },
                    "side",
                ));
            } else {
                flatten_spline(&curve, &mut segments, warnings, SPLINE_TOLERANCE_MM)?
            }
            p = Vec2::new(end.x, end.y);
            last_line = None;
            continue;
        }
        b.validate(
            1..=1,
            if name == "arc" {
                &["center", "radius", "way", "through"]
            } else {
                &[]
            },
        )?;
        let mut q = point(&b.pos[0])?;
        match name {
            "line" => {
                if i + 1 == a.pos.len() && q == origin {
                    q = first;
                }
                segments.push(NamedSegment::line(p, q, "side"));
                last_line = Some(p);
            }
            "arc" => {
                let (c, r, sign) = arc(p, q, b)?;
                let distance = p.dist(c);
                if r < 1e-8 || distance < 1e-8 {
                    return Err(Diagnostic::new("arc endpoint coincides with its centre"));
                }
                let err = (distance - r).abs();
                if distance > r + MAX_PROJECTION_MM || distance < r - MAX_PROJECTION_MM {
                    return Err(Diagnostic::new(format!(
                        "Path segment {i} arc radii differ by {err:.9} mm (limit {MAX_PROJECTION_MM} mm). Check the centre and endpoints."
                    )));
                }
                if err > 1e-9 {
                    p = c + (p - c) * (r / distance);
                    if let Some(prev) = last_line {
                        segments.pop();
                        segments.push(NamedSegment::line(prev, p, "side"));
                    } else if segments.is_empty() {
                        first = p;
                    } else {
                        return Err(Diagnostic::new(format!(
                            "Path segment {i} arc starts {err:.9} mm off its circle. Adjust the shared curve endpoint."
                        )));
                    }
                    warnings.push(Warning::new(
                        WarningCode::ArcProjection,
                        format!(
                            "Projected the start of arc segment {i} by {err:.9} mm to [{:.9}, {:.9}] mm (limit {MAX_PROJECTION_MM} mm).",
                            p.x, p.y
                        ),
                    ));
                }
                let start = direction(p - c);
                let delta = (sign * (direction(q - c) - start)).rem_euclid(TAU) * sign;
                segments.push(NamedSegment::arc(c, r, start, delta, "side"));
                last_line = None;
            }
            _ => return Err(Diagnostic::new("expected line or arc")),
        }
        p = q;
    }
    if p.dist(first) > 1e-8 {
        if p == origin {
            return Err(Diagnostic::new(
                "cannot move the path start away from the closing curve",
            ));
        }
        segments.push(NamedSegment::line(p, first, "side"))
    }
    Ok(segments)
}
fn path(a: &Args, warnings: &mut Vec<Warning>) -> Result<Region> {
    Ok(Region::of(&Profile::outline(path_segments(a, warnings, false)?))?.outline_ccw())
}

pub(super) fn locations(e: &Expr) -> Result<Vec<Vec2>> {
    let mut out = Vec::new();
    match e {
        Expr::List(seq) if matches!(seq.first(), Some(Expr::Num(..))) => out.push(point(e)?),
        Expr::List(seq) => {
            for v in seq {
                out.push(point(v)?)
            }
        }
        Expr::Call(kind, a) => match kind.as_str() {
            "grid" => {
                a.validate_signature(&schema::GRID)?;
                let c = center(a)?;
                let step = point(a.get("step")?)?;
                let [nx, ny] = a.get("count")?.list()? else {
                    return Err(Diagnostic::new("expected two grid counts"));
                };
                let (nx, ny) = (nx.count()?, ny.count()?);
                if nx * ny > 1024 {
                    return Err(Diagnostic::new("grid exceeds 1024 points"));
                }
                for j in 0..ny {
                    for i in 0..nx {
                        out.push(
                            c + Vec2::new(
                                (i as f64 - (nx - 1) as f64 * 0.5) * step.x,
                                (j as f64 - (ny - 1) as f64 * 0.5) * step.y,
                            ),
                        );
                    }
                }
            }
            "row" => {
                a.validate_signature(&schema::ROW)?;
                let (p, q) = (point(a.get("from")?)?, point(a.get("to")?)?);
                let n = a.get("count")?.count()?;
                for i in 0..n {
                    out.push(p.lerp(q, i as f64 / (n - 1).max(1) as f64))
                }
            }
            "ring" => {
                a.validate_signature(&schema::RING)?;
                let n = a.get("count")?.count()?;
                let start = a.opt("start").map(Expr::angle).transpose()?.unwrap_or(0.);
                let (c, r) = (center(a)?, a.diameter()? / 2.);
                let step = a
                    .opt("step")
                    .map(Expr::angle)
                    .transpose()?
                    .unwrap_or(TAU / n as f64);
                for i in 0..n {
                    out.push(c + polar(start + step * i as f64) * r)
                }
            }
            "mirrored" => {
                a.validate_signature(&schema::MIRRORED)?;
                let axis = a.get("across")?.name()?;
                if !matches!(axis, "x" | "y" | "both") {
                    return Err(Diagnostic::new("invalid mirror axis"));
                }
                for p in locations(&a.pos[0])? {
                    out.push(p);
                    if axis != "y" {
                        out.push(Vec2::new(p.x, -p.y))
                    }
                    if axis != "x" {
                        out.push(Vec2::new(-p.x, p.y))
                    }
                    if axis == "both" {
                        out.push(p * (-1.))
                    }
                }
            }
            "spread" => {
                a.validate_signature(&schema::SPREAD)?;
                let (shape, boundary) = a.pos[0].call()?;
                let c = center(boundary)?;
                let step = a.get("step")?.positive()?;
                let margin = a.length("margin", 0.)?;
                let stagger = a.flag("stagger")?;
                let (hw, hh, r) = match shape {
                    "circle" => {
                        boundary.validate(0..=0, &["center", "d", "r"])?;
                        let radius = boundary.diameter()? / 2. - margin;
                        (radius, radius, radius)
                    }
                    "rect" => {
                        boundary.validate(2..=2, &["center", "corner"])?;
                        (
                            boundary.pos[0].positive()? / 2. - margin,
                            boundary.pos[1].positive()? / 2. - margin,
                            (boundary.length("corner", 0.)? - margin).max(0.),
                        )
                    }
                    _ => return Err(Diagnostic::new("spread requires a rectangle or circle")),
                };
                let dy = if stagger {
                    step * 3_f64.sqrt() / 2.
                } else {
                    step
                };
                if margin < 0. || hw < 0. || hh < 0. || (hw / step + 1.) * (hh / dy + 1.) > 1024. {
                    return Err(Diagnostic::new("invalid spread extent"));
                }
                let (nx, ny) = ((hw / step).ceil() as i32, (hh / dy).floor() as i32);
                for j in -ny..=ny {
                    for i in -nx..=nx {
                        let x = step * (i as f64 + if stagger && j % 2 != 0 { 0.5 } else { 0. });
                        let y = dy * j as f64;
                        if (x.abs() - hw + r).max(0.).hypot((y.abs() - hh + r).max(0.)) <= r + 1e-9
                        {
                            out.push(c + Vec2::new(x, y))
                        }
                    }
                }
            }
            _ => return Err(Diagnostic::new(format!("unknown point generator '{kind}'"))),
        },
        _ => return Err(Diagnostic::new("expected point or point list")),
    }
    if out.is_empty() || out.len() > 1024 {
        return Err(Diagnostic::new("expected 1 to 1024 points"));
    }
    Ok(out)
}

#[derive(Default)]
struct SketchBuilder {
    sampled: bool,
    shapes: BTreeMap<String, Region>,
    used: BTreeSet<String>,
}
fn combine(regions: impl IntoIterator<Item = Region>) -> Result<Region> {
    let mut iter = regions.into_iter();
    let mut r = iter.next().ok_or_else(|| Diagnostic::new("empty sketch"))?;
    for other in iter {
        r = r.combine(&other, Op::Add)?
    }
    Ok(r)
}
fn operation(op: &str) -> Result<Op> {
    match op {
        "+" => Ok(Op::Add),
        "-" => Ok(Op::Cut),
        "&" => Ok(Op::Intersect),
        _ => Err(Diagnostic::new("invalid profile operator")),
    }
}
impl SketchBuilder {
    fn region(&mut self, e: &Expr, w: &mut Vec<Warning>) -> Result<Region> {
        if let Expr::Name(s) = e {
            self.used.insert(s.clone());
            return self
                .shapes
                .get(s)
                .cloned()
                .ok_or_else(|| Diagnostic::new(format!("unknown sketch binding '{s}'")));
        }
        if let Expr::Binary(op, l, r) = e {
            let op = operation(op)?;
            return Ok(self.region(l, w)?.combine(&self.region(r, w)?, op)?);
        }
        let (k, a) = e.call()?;
        match k {
            "rect" => {
                a.validate_signature(&schema::RECT)?;
                let (width, height) = (a.pos[0].positive()?, a.pos[1].positive()?);
                let o = center(a)?;
                let mut r = Region::of(&Profile::rect(o, width, height))?;
                if let Some(c) = a.opt("corner") {
                    let radii = match c {
                        Expr::List(v) => v.iter().map(Expr::mm).collect::<Result<Vec<_>>>()?,
                        _ => vec![c.mm()?],
                    };
                    round(&mut r, &radii)?
                }
                if let Some(angle) = a.opt("turn") {
                    let angle = angle.angle()?;
                    r = map(r, |p| turn(p, o, angle), false);
                }
                Ok(r)
            }
            "ellipse" => {
                a.validate_signature(&schema::ELLIPSE)?;
                let (rx, ry) = (a.pos[0].positive()? / 2., a.pos[1].positive()? / 2.);
                let c = center(a)?;
                w.push(Warning::new(
                    WarningCode::EllipseChords,
                    "Boolean sketch approximates the ellipse with 256 chords.",
                ));
                polygon(
                    (0..256)
                        .map(|i| {
                            let t = TAU * i as f64 / 256.;
                            c + Vec2::new(rx * t.cos(), ry * t.sin())
                        })
                        .collect(),
                    None,
                )
            }
            "circle" => {
                a.validate_signature(&schema::CIRCLE)?;
                Ok(Region::of(&Profile::circle(center(a)?, a.diameter()?))?)
            }
            "spline" => closed_spline(a, w),
            "polygon" => {
                a.validate_signature(&schema::POLYGON)?;
                polygon(locations(&a.pos[0])?, a.opt("corner"))
            }
            "ngon" => {
                a.validate_signature(&schema::NGON)?;
                let n = a.pos[0].count()?;
                if n < 3 {
                    return Err(Diagnostic::new("ngon requires at least three sides"));
                }
                let c = center(a)?;
                let r = if let Some(d) = a.opt("across") {
                    d.positive()? / (2. * (PI / n as f64).cos())
                } else {
                    a.diameter()? / 2.
                };
                let start = a.opt("start").map(Expr::angle).transpose()?.unwrap_or(0.);
                polygon(
                    (0..n)
                        .map(|i| c + polar(start + TAU * i as f64 / n as f64) * r)
                        .collect(),
                    None,
                )
            }
            "round" | "offset" => {
                a.validate(2..=2, &[])?;
                let mut r = self.region(&a.pos[0], w)?;
                let d = a.pos[1].mm()?;
                if k == "round" && self.sampled && d > 0. {
                    return super::sculpt::round_profile(&r, d);
                }
                if k == "round" {
                    round(&mut r, &[d])?
                } else if d != 0. {
                    r = r.offset(d)?
                }
                Ok(r)
            }
            "repeat" | "spin" => {
                let spin = k == "spin";
                a.validate(1..=1, if spin { &["count", "center"] } else { &["at"] })?;
                let r = self.region(&a.pos[0], w)?;
                let positions = if spin {
                    Vec::new()
                } else {
                    locations(a.get("at")?)?
                };
                let count = if spin {
                    a.get("count")?.count()?
                } else {
                    positions.len()
                };
                if r.segs().count() * count > 16384 {
                    return Err(Diagnostic::new("too many pattern segments"));
                }
                let o = center(a)?;
                combine((0..count).map(|i| {
                    map(
                        r.clone(),
                        |p| {
                            if spin {
                                turn(p, o, TAU * i as f64 / count as f64)
                            } else {
                                p + positions[i]
                            }
                        },
                        false,
                    )
                }))
            }
            "move" => {
                a.validate_signature(&schema::MOVE)?;
                let by = point(a.get("by")?)?;
                Ok(map(self.region(&a.pos[0], w)?, |p| p + by, false))
            }
            "turn" => {
                a.validate_signature(&schema::TURN)?;
                let angle = match (a.pos.get(1), a.opt("angle")) {
                    (Some(angle), None) | (None, Some(angle)) => angle.angle()?,
                    _ => return Err(Diagnostic::new("specify one turn angle")),
                };
                let o = center(a)?;
                Ok(map(
                    self.region(&a.pos[0], w)?,
                    |p| turn(p, o, angle),
                    false,
                ))
            }
            "mirror" => {
                a.validate_signature(&schema::MIRROR_PROFILE)?;
                let axis = a.get("across")?.name()?;
                if !matches!(axis, "x" | "y") {
                    return Err(Diagnostic::new("invalid mirror axis"));
                }
                Ok(map(
                    self.region(&a.pos[0], w)?,
                    |p| {
                        if axis == "x" {
                            Vec2::new(p.x, -p.y)
                        } else {
                            Vec2::new(-p.x, p.y)
                        }
                    },
                    true,
                ))
            }
            "slot" => slot(a),
            "path" => path(a, w),
            "text" => font::text(a),
            "gear" => {
                let region = outlines::gear(a, w)?;
                let angle = a.opt("turn").map(Expr::angle).transpose()?.unwrap_or(0.);
                Ok(map(region, |p| turn(p, Vec2::ZERO, angle), false))
            }
            "stroke" if a.pos.len() > 1 => path_stroke(a, w),
            "stroke" => polygon(outlines::stroke(a, w)?, None),
            _ => Err(Diagnostic::new(format!("unsupported profile '{k}'"))),
        }
    }
}
fn ellipse(id: &str, a: &Args, clip: Option<(&str, &Args)>) -> Result<Vec<Profile>> {
    a.validate(2..=2, &["center"])?;
    let c = center(a)?;
    let rx = a.pos[0].positive()? / 2.;
    let ry = a.pos[1].positive()? / 2.;
    let disk = Profile::named_circle(Vec2::ZERO, 2. * rx, id);
    let mut profiles = if let Some((op, b)) = clip {
        b.validate(2..=2, &["center"])?;
        let d = center(b)? - c;
        let rect = Profile::rect(
            Vec2::new(d.x, d.y * rx / ry),
            b.pos[0].positive()?,
            b.pos[1].positive()? * rx / ry,
        );
        let result = Region::of(&disk)?
            .combine(&Region::of(&rect)?, operation(op)?)?
            .merged();
        result.check_simple()?;
        result.profiles()?
    } else {
        vec![disk]
    };
    let restore = |p: Vec2| c + Vec2::new(p.x, p.y * ry / rx);
    let arc = |start: f64, sweep: f64| {
        if (rx - ry).abs() < 1e-10 {
            if sweep.abs() == TAU {
                return Segment::Circle {
                    center: c,
                    radius: rx,
                    ccw: sweep > 0.,
                };
            }
            return Segment::Arc {
                center: c,
                radius: rx,
                start,
                sweep,
            };
        }
        let rotation = if rx < ry { PI / 2. } else { 0. };
        Segment::Ellipse {
            center: c,
            rotation,
            major: rx.max(ry),
            minor: rx.min(ry),
            start: if sweep.abs() == TAU {
                0.
            } else {
                start - rotation
            },
            sweep,
        }
    };
    for edge in profiles
        .iter_mut()
        .flat_map(|p| &mut p.loops)
        .flat_map(|l| &mut l.segments)
    {
        let segment = match edge.segment {
            Segment::Line { a, b } => Segment::Line {
                a: restore(a),
                b: restore(b),
            },
            Segment::Arc { start, sweep, .. } => arc(start, sweep),
            Segment::Circle { ccw, .. } => arc(0., if ccw { TAU } else { -TAU }),
            _ => return Err(Diagnostic::new("unexpected ellipse boundary")),
        };
        *edge = NamedSegment::new(segment, id);
    }
    if profiles.is_empty() {
        return Err(Diagnostic::new("empty ellipse profile"));
    }
    Ok(profiles)
}

pub(super) fn sketch(
    items: Vec<(String, Expr)>,
    warnings: &mut Vec<Warning>,
    sampled: bool,
) -> Result<Vec<Profile>> {
    if let [(id, Expr::Call(k, a))] = items.as_slice()
        && k == "path"
        && a.pos
            .iter()
            .any(|e| matches!(e,Expr::Call(k,_) if k=="spline"))
    {
        let mut segments = path_segments(a, warnings, true)?;
        for seg in &mut segments {
            seg.names = [id.clone()].into_iter().collect();
        }
        return Ok(vec![Profile::outline(segments)]);
    }
    if let [(id, expr)] = items.as_slice() {
        match expr {
            Expr::Call(k, a) if k == "ellipse" => return ellipse(id, a, None),
            Expr::Binary(op, left, right)
                if let Expr::Call(k, a) = left.as_ref()
                    && k == "ellipse"
                    && let Expr::Call(m, b) = right.as_ref()
                    && m == "rect"
                    && b.opt("corner").is_none()
                    && b.opt("turn").is_none() =>
            {
                return ellipse(id, a, Some((op, b)));
            }
            _ => {}
        }
    }
    let mut s = SketchBuilder {
        sampled,
        ..SketchBuilder::default()
    };
    let mut ids = Vec::new();
    for (id, e) in items {
        let mut r = s.region(&e, warnings)?;
        let vertices = if let Expr::Call(name, a) = &e
            && name == "polygon"
        {
            Some(locations(&a.pos[0])?)
        } else {
            None
        };
        for lp in &mut r.loops {
            for seg in &mut lp.segs {
                seg.names = [id.clone()].into_iter().collect();
                if let Some(points) = &vertices
                    && let Geom::Line { a, b } = seg.geom
                {
                    let p = (a + b) * 0.5;
                    for (ix, (&x, &y)) in
                        points.iter().zip(points.iter().cycle().skip(1)).enumerate()
                    {
                        let d = y - x;
                        let length2 = d.dot(d);
                        let t = (p - x).dot(d) / length2;
                        if (0.0..=1.0).contains(&t) && p.dist(x + d * t) < 1e-7 {
                            seg.names.insert(format!("edge[{ix}]"));
                            break;
                        }
                    }
                }
            }
        }
        if s.shapes.insert(id.clone(), r).is_some() {
            return Err(Diagnostic::new(format!("duplicate profile '{id}'")));
        }
        ids.push(id);
    }
    let r = combine(
        ids.iter()
            .filter(|id| !s.used.contains(*id))
            .map(|id| s.shapes.remove(id).unwrap()),
    )?
    .merged();
    if r.loops.is_empty() {
        return Err(Diagnostic::new("empty sketch result"));
    }
    r.check_simple()?;
    Ok(r.profiles()?)
}
