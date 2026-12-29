//! Two-dimensional expressions. Only unconsumed sketch bindings contribute
//! to the result, so construction geometry is never extruded by accident.
use super::{Args, Diagnostic, Expr, Result, Vec2, font, outlines, point};
use springrep::profile::{
    NamedSegment, Profile,
    region::{Geom, Op, Region},
};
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
        for i in 0..n {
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
    a.validate(0..=0, &["from", "to", "width", "end_width"])?;
    let (p, q) = (point(a.get("from")?)?, point(a.get("to")?)?);
    let r = a.get("width")?.positive()? / 2.;
    let s = a
        .opt("end_width")
        .map(Expr::positive)
        .transpose()?
        .unwrap_or(r * 2.)
        / 2.;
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

fn path(a: &Args, warnings: &mut Vec<String>) -> Result<Region> {
    a.validate(2..=4096, &[])?;
    let first = point(&a.pos[0])?;
    let mut p = first;
    let mut segments = Vec::new();
    let mut last_line = None;
    for e in &a.pos[1..] {
        let (name, b) = e.call()?;
        b.validate(
            1..=1,
            if name == "arc" {
                &["center", "radius", "way"]
            } else {
                &[]
            },
        )?;
        let q = point(&b.pos[0])?;
        match name {
            "line" => {
                segments.push(NamedSegment::line(p, q, "side"));
                last_line = Some(p);
            }
            "arc" => {
                let sign = match b.word("way", "ccw")? {
                    "ccw" => 1.,
                    "cw" => -1.,
                    _ => return Err(Diagnostic::new("invalid arc direction")),
                };
                let c = match (b.opt("center"), b.opt("radius")) {
                    (Some(c), None) => point(c)?,
                    (None, Some(r)) => {
                        let d = p.dist(q);
                        let r = r.positive()?;
                        if d > 2. * r + 1e-9 || d < 1e-9 {
                            return Err(Diagnostic::new("invalid arc radius"));
                        }
                        (p + q) * 0.5
                            + (q - p).perp() * (sign * (r * r - d * d * 0.25).max(0.).sqrt() / d)
                    }
                    _ => return Err(Diagnostic::new("expected either arc radius or center")),
                };
                let r = q.dist(c);
                let err = (p.dist(c) - r).abs();
                if err > 0.00005 || r < 1e-8 {
                    return Err(Diagnostic::new("endpoints are not on the same arc"));
                }
                if err > 1e-9
                    && let Some(prev) = last_line
                {
                    p = c + (p - c) * (r / p.dist(c));
                    segments.pop();
                    segments.push(NamedSegment::line(prev, p, "side"));
                    warnings.push(
                        "Projected a rounded line endpoint onto its arc within 0.00005 mm.".into(),
                    );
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
        segments.push(NamedSegment::line(p, first, "side"))
    }
    Ok(Region::of(&Profile::outline(segments))?.outline_ccw())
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
                a.validate(0..=0, &["count", "step", "center"])?;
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
                a.validate(0..=0, &["count", "from", "to"])?;
                let (p, q) = (point(a.get("from")?)?, point(a.get("to")?)?);
                let n = a.get("count")?.count()?;
                for i in 0..n {
                    out.push(p.lerp(q, i as f64 / (n - 1).max(1) as f64))
                }
            }
            "ring" => {
                a.validate(0..=0, &["center", "count", "d", "r", "start"])?;
                let n = a.get("count")?.count()?;
                let start = a.opt("start").map(Expr::angle).transpose()?.unwrap_or(0.);
                let (c, r) = (center(a)?, a.diameter()? / 2.);
                for i in 0..n {
                    out.push(c + polar(start + TAU * i as f64 / n as f64) * r)
                }
            }
            "mirrored" => {
                a.validate(1..=1, &["across"])?;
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
                a.validate(1..=1, &["step", "margin", "stagger"])?;
                let ("rect", rect) = a.pos[0].call()? else {
                    return Err(Diagnostic::new("spread requires a rectangle"));
                };
                rect.validate(2..=2, &["center", "corner"])?;
                let c = center(rect)?;
                let step = a.get("step")?.positive()?;
                let margin = a.length("margin", 0.)?;
                let stagger = a.flag("stagger")?;
                let (hw, hh) = (
                    rect.pos[0].positive()? / 2. - margin,
                    rect.pos[1].positive()? / 2. - margin,
                );
                let r = (rect.length("corner", 0.)? - margin).max(0.);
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
impl SketchBuilder {
    fn region(&mut self, e: &Expr, w: &mut Vec<String>) -> Result<Region> {
        if let Expr::Name(s) = e {
            self.used.insert(s.clone());
            return self
                .shapes
                .get(s)
                .cloned()
                .ok_or_else(|| Diagnostic::new(format!("unknown sketch binding '{s}'")));
        }
        if let Expr::Binary(op, l, r) = e {
            let op = match op.as_str() {
                "+" => Op::Add,
                "-" => Op::Cut,
                "&" => Op::Intersect,
                _ => return Err(Diagnostic::new("invalid profile operator")),
            };
            return Ok(self.region(l, w)?.combine(&self.region(r, w)?, op)?);
        }
        let (k, a) = e.call()?;
        match k {
            "rect" => {
                a.validate(2..=2, &["center", "corner"])?;
                let (width, height) = (a.pos[0].positive()?, a.pos[1].positive()?);
                let mut r = Region::of(&Profile::rect(center(a)?, width, height))?;
                if let Some(c) = a.opt("corner") {
                    let radii = match c {
                        Expr::List(v) => v.iter().map(Expr::mm).collect::<Result<Vec<_>>>()?,
                        _ => vec![c.mm()?],
                    };
                    round(&mut r, &radii)?
                }
                Ok(r)
            }
            "circle" => {
                a.validate(0..=0, &["center", "d", "r"])?;
                Ok(Region::of(&Profile::circle(center(a)?, a.diameter()?))?)
            }
            "polygon" => {
                a.validate(1..=1, &["corner"])?;
                polygon(locations(&a.pos[0])?, a.opt("corner"))
            }
            "ngon" => {
                a.validate(1..=1, &["center", "across", "r", "d", "start"])?;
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
            "turn" => {
                a.validate(2..=2, &["center"])?;
                let (o, angle) = (center(a)?, a.pos[1].angle()?);
                Ok(map(
                    self.region(&a.pos[0], w)?,
                    |p| turn(p, o, angle),
                    false,
                ))
            }
            "mirror" => {
                a.validate(1..=1, &["across"])?;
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
            "text" => font::text(a, w),
            "gear" => {
                w.push(
                    "Spur gear uses four chords per involute flank. Verify undercut and backlash."
                        .into(),
                );
                polygon(outlines::gear(a)?, None)
            }
            "stroke" => {
                let vertices = outlines::stroke(a)?;
                if a.pos[0].list()?.len() > 2 {
                    w.push("Polyline stroke uses flat ends and miter joins.".into());
                }
                polygon(vertices, None)
            }
            _ => Err(Diagnostic::new(format!("unsupported profile '{k}'"))),
        }
    }
}
pub(super) fn sketch(
    items: Vec<(String, Expr)>,
    warnings: &mut Vec<String>,
) -> Result<Vec<Profile>> {
    let mut s = SketchBuilder::default();
    let mut ids = Vec::new();
    for (id, e) in items {
        let mut r = s.region(&e, warnings)?;
        for lp in &mut r.loops {
            for seg in &mut lp.segs {
                seg.names = [id.clone()].into_iter().collect()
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
