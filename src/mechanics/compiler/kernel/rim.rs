use super::{Brep, Diagnostic, Result};
use springrep::{
    blend,
    geom::{Curve, Surface},
    measure,
    topo::{EdgeId, FaceId},
};

fn sides(b: &Brep, e: EdgeId) -> impl Iterator<Item = FaceId> + '_ {
    b.edge_uses(e).iter().map(|&c| b.coedge_face(c))
}

/// Cut a straight ledge narrower than the setback before a neighbouring
/// bevel consumes its edge. Then work from the broadest arc down.
/// Re-find each subsequent run geometrically, since edge IDs change at
/// every step. The kernel follows smooth continuations automatically.
pub(super) fn chamfer_rim(b: &Brep, edges: &[EdgeId], d: f64, id: &str) -> Result<Brep> {
    let err = || Diagnostic::new("expected a complete planar outer rim");
    let &first = edges.first().ok_or_else(err)?;
    let face = sides(b, first)
        .find(|&f| {
            let face = b.face(f);
            matches!(face.surface, Surface::Plane(_))
                && face.loops.len() == 1
                && b.lp(face.loops[0]).coedges.len() == edges.len()
                && edges.iter().all(|&e| sides(b, e).any(|g| f == g))
        })
        .ok_or_else(err)?;
    if !(3..=128).contains(&edges.len()) {
        return Err(err());
    }
    let f = b.face(face);
    let Surface::Plane(p) = &f.surface else {
        return Err(err());
    };
    let n = if f.reversed { -p.frame.z } else { p.frame.z };
    let mut order = Vec::new();
    for &e in edges {
        let edge = b.edge(e);
        let c = edge.curve.as_ref().ok_or_else(err)?;
        let priority = match c {
            Curve::Circle(a) => a.radius,
            Curve::Line(_) if c.eval(edge.range.0).dist(c.eval(edge.range.1)) < d => f64::INFINITY,
            Curve::Line(_) => 0.,
            _ => return Err(err()),
        };
        let point = c.eval((edge.range.0 + edge.range.1) / 2.);
        let other = sides(b, e).find(|&g| g != face).ok_or_else(err)?;
        match &b.face(other).surface {
            Surface::Plane(s) if s.frame.z.dot(n).abs() < 1e-8 => (),
            Surface::Cylinder(s) if s.frame.z.cross(n).norm() < 1e-8 => (),
            _ => return Err(err()),
        }
        order.push((priority, point));
    }
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut stock = b.clone();
    for &(_, p) in &order {
        let pick = stock.edge_ids().find(|&e| {
            let x = stock.edge(e);
            x.curve
                .as_ref()
                .is_some_and(|c| c.eval(c.project(p, x.range.0, x.range.1)).dist(p) < 1e-6)
        });
        if let Some(e) = pick {
            stock = blend::chamfer_edges(&stock, &[e], d, id)?;
        }
    }
    // A tangent run can take another edge with it. Verify that the bevel
    // reaches the required depth on every original side, including those
    // without an independent tool, and leaves a single shell.
    if stock.solid_ids().count() != b.solid_ids().count()
        || measure::volume(&stock) >= measure::volume(b)
    {
        return Err(err());
    }
    let faces = stock
        .face_ids()
        .filter(|&f| stock.face(f).names.iter().any(|name| name.feature == id))
        .collect::<Vec<_>>();
    for (_, p) in order {
        let foot = p - n * d;
        if !faces
            .iter()
            .any(|&f| super::finish::distance_to(&stock, f, foot).is_ok_and(|d| d < 1e-5))
        {
            return Err(Diagnostic::new("incomplete chamfer around rim"));
        }
    }
    Ok(stock)
}

/// A stopped bevel or round on two planes. Join a constant section to
/// two lofts whose starting tangents follow the edge, ending on the
/// original vertices. No planar end face remains on the exposed edge.
pub(super) fn fade(
    b: &Brep,
    e: EdgeId,
    size: f64,
    runout: f64,
    round: bool,
    id: &str,
) -> Result<Brep> {
    use springrep::{
        boolean,
        loft::{self, EndCondition, LoftOptions, Section},
        math::{Frame, Vec2},
        profile::{NamedSegment as S, Profile},
        sweep,
    };
    use std::f64::consts::FRAC_PI_2;
    let err =
        || Diagnostic::new("runout requires a straight square edge longer than twice the runout");
    let edge = b.edge(e);
    let [left, right] = b.edge_uses(e) else {
        return Err(err());
    };
    let normal = |co| {
        let f = b.face(b.coedge_face(co));
        let Surface::Plane(s) = &f.surface else {
            return Err(err());
        };
        Ok(if f.reversed { -s.frame.z } else { s.frame.z })
    };
    let (a, c) = (normal(*left)?, normal(*right)?);
    let start = b.vertex(b.coedge_start(*left)).point;
    let end = b.vertex(b.coedge_end(*left)).point;
    let length = start.dist(end);
    if !matches!(edge.curve, Some(Curve::Line(_))) || length <= 2. * runout || a.dot(c).abs() > 1e-9
    {
        return Err(err());
    }
    let axis = (end - start) / length;
    let convex = a.cross(c).dot(axis) > 0.;
    let x = if convex { -a } else { a };
    let y = if convex { -c } else { c };
    let section = |r: f64| {
        Profile::outline(vec![
            S::line(Vec2::ZERO, Vec2::new(r, 0.), "a"),
            if round {
                S::arc(Vec2::new(r, r), r, -FRAC_PI_2, -FRAC_PI_2, "round")
            } else {
                S::line(Vec2::new(r, 0.), Vec2::new(0., r), "bevel")
            },
            S::line(Vec2::new(0., r), Vec2::ZERO, "b"),
        ])
    };
    let base = Frame::new(start + axis * runout, axis, if convex { x } else { y })?;
    let mut tool = sweep::extrude(&section(size), &base, length - 2. * runout, id)?;
    for (tip, z) in [(start, -axis), (end, axis)] {
        let frame = Frame::new(
            tip - z * runout,
            z,
            if z.cross(x).dot(y) > 0. { x } else { y },
        )?;
        let stations = [
            Section::new(section(size), frame),
            Section::new(section(0.5 * size), frame.translated(z * (runout * 0.5))),
        ];
        let options = LoftOptions::default()
            .start(EndCondition::Normal { magnitude: 1. })
            .parameters(vec![0., 0.5, 1.]);
        let stop = loft::loft_with(&stations, Some(tip), false, &options, id)?;
        tool = boolean::union(&tool, &stop)?;
    }
    let out = if convex {
        boolean::difference(b, &tool)?
    } else {
        boolean::union(b, &tool)?
    };
    let delta = measure::volume(&out) - measure::volume(b);
    let wanted = measure::volume(&tool);
    if out.solid_ids().count() != b.solid_ids().count()
        || (delta.abs() - wanted).abs() > 1e-6 * wanted.max(1.)
    {
        return Err(Diagnostic::new(
            "runout crosses other material or exceeds its supports",
        ));
    }
    super::surface::checked(out)
}

/// Terminate a concave quarter round at the limits of the selected
/// planar supports. Resolve all edges on the original body before adding
/// material. Reject overlapping rounds or any change in solid count.
pub(super) fn stopped_round(b: &Brep, edges: &[EdgeId], r: f64, id: &str) -> Result<Brep> {
    if !(1..=2).contains(&edges.len()) {
        return Err(Diagnostic::new("expected one inside edge or a pair"));
    }
    let mut stock = b.clone();
    for &edge in edges {
        let tool = round_section(b, edge, r, id)?;
        let volume = measure::volume(&stock) + measure::volume(&tool);
        stock = springrep::boolean::union(&stock, &tool)?;
        if stock.solid_ids().count() != b.solid_ids().count()
            || (measure::volume(&stock) - volume).abs() > 1e-8 * volume
        {
            return Err(Diagnostic::new("inside round intersects other material"));
        }
    }
    Ok(stock)
}

fn round_section(b: &Brep, e: EdgeId, r: f64, id: &str) -> Result<Brep> {
    use springrep::{
        boolean,
        distance::{Nearest, Selection},
        math::{Frame, Vec2},
        profile::{NamedSegment as S, Profile},
        sheet, sweep,
    };
    use std::f64::consts::FRAC_PI_2;
    let err = || Diagnostic::new("expected a supported straight inside edge");
    let edge = b.edge(e);
    if !matches!(edge.curve, Some(Curve::Line(_))) {
        return Err(err());
    }
    let [left, right] = b.edge_uses(e) else {
        return Err(err());
    };
    let (a, c) = (b.coedge_face(*left), b.coedge_face(*right));
    let normal = |id| {
        let f = b.face(id);
        let Surface::Plane(p) = &f.surface else {
            return Err(err());
        };
        Ok(if f.reversed { -p.frame.z } else { p.frame.z })
    };
    let (x, y) = (normal(a)?, normal(c)?);
    let z = x.cross(y);
    let origin = b.vertex(b.coedge_start(*left)).point;
    let finish = b.vertex(b.coedge_end(*left)).point;
    let dir = finish - origin;
    if x.dot(y).abs() > 1e-9 || z.dot(dir) >= 0. {
        return Err(err());
    }
    for end in [edge.start, edge.end] {
        let pt = b.vertex(end).point;
        let meets_round = b.edge_ids().any(|other| {
            let e = b.edge(other);
            if e.start != end && e.end != end {
                return false;
            }
            sides(b, other).any(|f| f == a || f == c)
                && sides(b, other).any(|f| {
                    let face = b.face(f);
                    if !matches!(face.surface, Surface::Cylinder(_) | Surface::Torus(_)) {
                        return false;
                    }
                    let uv = face.surface.project(pt);
                    let n = face.surface.normal(uv.x, uv.y);
                    let n = if face.reversed { -n } else { n };
                    x.dot(n) > 1. - 1e-9 || y.dot(n) > 1. - 1e-9
                })
        });
        if !meets_round {
            return Err(err());
        }
    }
    let section = Profile::outline(vec![
        S::line(Vec2::ZERO, Vec2::new(r, 0.), "a"),
        S::arc(Vec2::new(r, r), r, -FRAC_PI_2, -FRAC_PI_2, "round"),
        S::line(Vec2::new(0., r), Vec2::ZERO, "b"),
    ]);
    let mut tool = sweep::extrude(&section, &Frame::new(finish, z, x)?, dir.norm(), id)?;
    for (face, offset) in [(a, y), (c, x)] {
        let target = Nearest::of(b, &Selection::face(face))?;
        let on_face = |s: f64| -> Result<bool> {
            Ok(target.to(origin + dir * s + offset * r)?.distance <= 1e-7)
        };
        if !on_face(0.5)? {
            return Err(err());
        }
        // A rounded boundary may clip the setback near either end.
        // Use the actual trimmed face as a prism. Its bore and edge
        // curves bound the added material even between the probes.
        if b.face(face).loops.len() > 1 || !on_face(0.)? || !on_face(1.)? {
            let support = sheet::from_faces(b, &[face])?;
            let limit = sheet::thicken(&support, 2. * r, 0., sheet::Corners::Sharp, id)?;
            tool = boolean::intersection(&tool, &limit)?;
            if tool.solid_ids().count() != 1 {
                return Err(err());
            }
        } else {
            for k in 1..8 {
                if !on_face(k as f64 / 8.)? {
                    return Err(err());
                }
            }
        }
    }
    Ok(tool)
}

/// A circular edge normal to its cylinder axis has an exact section in
/// the meridian plane. Adjacent sectors meet at their shared vertices.
/// At an open end of a chamfer the setback track on the cylinder can
/// continue past the planar face. Find its first exit on the original
/// trimmed support, bounded by one setback. Keep a square termination.
pub(super) fn sectors(
    b: &Brep,
    mut stock: Brep,
    edges: &[EdgeId],
    r: f64,
    round: bool,
    id: &str,
) -> Result<Brep> {
    use springrep::{
        boolean,
        math::{Frame, Vec2},
        profile::{NamedSegment as S, Profile},
        sweep,
    };
    use std::f64::consts::FRAC_PI_2;
    let err = || Diagnostic::new("expected convex circular rims on perpendicular supports");
    if !(1..=128).contains(&edges.len()) {
        return Err(err());
    }
    let mut volume = measure::volume(&stock);
    for &e in edges {
        let edge = b.edge(e);
        let Some(curve @ Curve::Circle(c)) = &edge.curve else {
            return Err(err());
        };
        let [u, v] = b.edge_uses(e) else {
            return Err(err());
        };
        let (left, right) = (b.coedge_face(*u), b.coedge_face(*v));
        let (cap, cylinder, sign) = if matches!(b.face(left).surface, Surface::Plane(_)) {
            (left, right, 1.)
        } else {
            (right, left, -1.)
        };
        let (cap, cyl) = (b.face(cap), b.face(cylinder));
        let (Surface::Plane(p), Surface::Cylinder(w)) = (&cap.surface, &cyl.surface) else {
            return Err(err());
        };
        if p.frame.z.cross(c.frame.z).norm() > 1e-8
            || w.frame.z.cross(c.frame.z).norm() > 1e-8
            || (!cyl.reversed && c.radius <= r)
        {
            return Err(err());
        }
        let (a, z) = edge.range;
        let x = if cap.reversed { p.frame.z } else { -p.frame.z };
        let extend = |t: f64, direction: f64| -> Result<f64> {
            if round || edge.start == edge.end {
                return Ok(t);
            }
            let vertex = if direction < 0. { edge.start } else { edge.end };
            if edges.iter().any(|&other| {
                other != e && [b.edge(other).start, b.edge(other).end].contains(&vertex)
            }) {
                return Ok(t);
            }
            use springrep::distance::{Nearest, Selection};
            let wall = Nearest::of(b, &Selection::face(cylinder))?;
            let on_wall = |u: f64| -> Result<bool> {
                Ok(wall.to(curve.eval(t + direction * u) + x * r)?.distance < 1e-9)
            };
            // If the setback is already outside the cylinder, search
            // towards the middle of this arc for the start of contact.
            let inside = on_wall(0.)?;
            let span = if inside {
                r / c.radius
            } else {
                -(r / c.radius).min((z - a) * 0.5)
            };
            let mut lo = 0.;
            for i in 1..=8 {
                let mut hi = span * i as f64 / 8.;
                if on_wall(hi)? != inside {
                    for _ in 0..36 {
                        let mid = (lo + hi) / 2.;
                        if on_wall(mid)? == inside {
                            lo = mid;
                        } else {
                            hi = mid;
                        }
                    }
                    if !inside {
                        return Ok(t + direction * hi);
                    }
                    if lo * c.radius > 1e-6 {
                        return Ok(t + direction * lo);
                    }
                    break;
                }
                lo = hi;
            }
            if inside { Ok(t) } else { Err(err()) }
        };
        let (a, z) = (extend(a, -1.)?, extend(z, 1.)?);
        let (origin, velocity) = curve.d1(a);
        let radial = (origin - c.frame.origin) / c.radius;
        let y = if cyl.reversed { radial } else { -radial };
        let tangent = if b.coedge(*u).reversed {
            -velocity
        } else {
            velocity
        };
        if sign * x.cross(tangent).dot(y) >= 0. || z <= a {
            return Err(err());
        }
        let plane = Frame::new(origin, x.cross(y), x)?;
        let profile = Profile::outline(vec![
            S::line(Vec2::ZERO, Vec2::new(r, 0.), "face"),
            if round {
                S::arc(Vec2::new(r, r), r, -FRAC_PI_2, -FRAC_PI_2, "round")
            } else {
                S::line(Vec2::new(r, 0.), Vec2::new(0., r), "bevel")
            },
            S::line(Vec2::new(0., r), Vec2::ZERO, "wall"),
        ]);
        let wedge = sweep::revolve(&profile, &plane, c.frame.origin, c.frame.z, z - a, id)?;
        stock = boolean::difference(&stock, &wedge)?;
        let next = measure::volume(&stock);
        if stock.solid_ids().count() != b.solid_ids().count() || !(0.0..volume).contains(&next) {
            return Err(err());
        }
        volume = next;
    }
    Ok(stock)
}

pub(super) fn bottom(b: &Brep, base: &str) -> Vec<EdgeId> {
    cap_edges(b, base, "start")
}

fn cap_edges(b: &Brep, base: &str, side: &str) -> Vec<EdgeId> {
    let cap = springrep::topo::FaceName::new(base, side);
    b.edge_ids()
        .filter(|&e| {
            sides(b, e)
                .filter(|&f| b.face(f).names.contains(&cap))
                .count()
                == 1
        })
        .collect()
}

fn intersection_edges(b: &Brep, base: &str, trim: &str) -> Vec<EdgeId> {
    let wall = |e, name: &str| {
        sides(b, e).any(|f| {
            b.face(f)
                .names
                .iter()
                .any(|n| n.feature == name && !matches!(n.face.as_str(), "start" | "end"))
        })
    };
    b.edge_ids()
        .filter(|&e| wall(e, base) && wall(e, trim))
        .collect()
}

/// Continue the final cubic span past the stock for the longitudinal
/// roll. Keep the original stop plane for the separate vertical rounds.
fn extend_trim(
    side: &super::Sketch,
    depth: f64,
    stock: &Brep,
    r: f64,
    trim: &str,
) -> Result<(Brep, f64)> {
    use springrep::{geom::BSpline, profile::Segment, sweep};
    let err = || Diagnostic::new("expected a cubic ending at a vertical stop");
    let [profile] = side.profiles.as_slice() else {
        return Err(err());
    };
    let mut profile = profile.clone();
    let [outline] = profile.loops.as_mut_slice() else {
        return Err(err());
    };
    let [.., top, wall, floor] = outline.segments.as_mut_slice() else {
        return Err(err());
    };
    let (
        Segment::Spline {
            curve,
            reversed: false,
        },
        Segment::Line { a, b },
        Segment::Line { a: foot, b: last },
    ) = (&mut top.segment, &mut wall.segment, &mut floor.segment)
    else {
        return Err(err());
    };
    if curve.degree() != 3
        || (a.x - b.x).abs() > 1e-8
        || (foot.y - last.y).abs() > 1e-8
        || a.y <= b.y
    {
        return Err(err());
    }
    let mut knots = curve.knots().to_vec();
    let mut ctrl = curve.control_points().to_vec();
    let n = knots.len();
    let span = knots[n - 5];
    // A triple knot isolates the last Bézier segment.
    if knots[n - 7..n - 4] != [span; 3] {
        return Err(err());
    }
    let t = curve.domain().1;
    let [p, v, acc] = curve.eval_ders(t, 2);
    let plane = side.plane;
    let stop = plane.at(a.x, a.y).dot(plane.x);
    let excess = super::extremum(&measure::bbox(stock), plane.x) - stop;
    if excess <= 0. || v.x <= 1e-8 {
        return Err(err());
    }
    let dt = (excess + r) / v.x;
    let m = ctrl.len();
    let cubic = (p - ctrl[m - 2] * 3. + ctrl[m - 3] * 3. - ctrl[m - 4]) * (dt / (t - span)).powi(3);
    let q = p + v * dt + acc * (dt * dt / 2.) + cubic;
    if dt > t - span || q.x <= a.x + excess || q.y < a.y {
        return Err(err());
    }
    ctrl.extend([
        p + v * (dt / 3.),
        p + v * (2. * dt / 3.) + acc * (dt * dt / 6.),
        q,
    ]);
    knots.pop();
    knots.extend([t + dt; 4]);
    *curve = BSpline::new(3, knots, ctrl)?;
    *a = super::Vec2::new(q.x, q.y);
    b.x = q.x;
    *foot = *b;
    Ok((sweep::extrude(&profile, &plane, depth, trim)?, stop))
}

/// Restrict the corner tools to the common straight span of the two
/// supports. Leave a 1 μm relief before the upper blend to avoid a
/// zero-thickness contact with its sloping trim curve.
fn stop_rounds(
    stock: &Brep,
    tall: &Brep,
    plane: super::Plane,
    stop: f64,
    r: f64,
    id: &str,
) -> Result<Brep> {
    use springrep::boolean;
    let err = || Diagnostic::new("incomplete vertical round at a side trim");
    let up = plane.y;
    let verticals = |b: &Brep| {
        b.edge_ids()
            .filter(|&e| {
                let edge = b.edge(e);
                let p = b.vertex(edge.start).point;
                let q = b.vertex(edge.end).point;
                matches!(edge.curve, Some(Curve::Line(_)))
                    && (p.dot(plane.x) - stop).abs() < 1e-7
                    && (p - q).cross(up).norm() < 1e-7
                    && p.dist(q) > r
            })
            .collect::<Vec<_>>()
    };
    let (_, end) = boolean::split(tall, plane.x * stop, plane.x)?;
    let cuts = verticals(&end);
    let edges = verticals(stock);
    if cuts.len() != 2 || edges.len() != cuts.len() {
        return Err(err());
    }
    let mut lo = f64::NEG_INFINITY;
    let mut hi = f64::INFINITY;
    for e in edges {
        let edge = stock.edge(e);
        let a = stock.vertex(edge.start).point.dot(up);
        let b = stock.vertex(edge.end).point.dot(up);
        lo = lo.max(a.min(b));
        hi = hi.min(a.max(b));
    }
    if hi - lo <= r {
        return Err(err());
    }
    let rounded = blend::fillet_edges(&end, &cuts, r, id)?;
    let tool = boolean::difference(&end, &rounded)?;
    let (tool, _) = boolean::split(&tool, up * lo, up)?;
    let (_, tool) = boolean::split(&tool, up * (hi - 0.001), up)?;
    let result = boolean::difference(stock, &tool)?;
    let removed = measure::volume(stock) - measure::volume(&result);
    let expected = measure::volume(&tool);
    if removed <= 0. || (removed - expected).abs() > 1e-6 * expected.max(1.) {
        return Err(err());
    }
    Ok(result)
}

impl super::Part {
    /// A side profile may cross the stock cap, interrupting a tangent
    /// fillet run. Reconstruct only a known extrusion, orthogonal outside
    /// cut and complete bottom fillet. Intersect the rounded continuation
    /// with the original stock, including the independently rounded ends.
    pub(super) fn trimmed_round(
        &self,
        b: &Brep,
        edges: &[EdgeId],
        r: f64,
        id: &str,
    ) -> Result<(Brep, bool)> {
        use springrep::{boolean, sweep};
        let err = || Diagnostic::new("expected a complete rim on a side-trimmed extrusion");
        let [base, trim, lower] = self.history.as_slice() else {
            return Err(err());
        };
        let (side, depth, tool) = self.side_trim.as_ref().ok_or_else(err)?;
        let axis = side.plane.z;
        let low = self.lower_round.ok_or_else(err)?;
        let Some((s, h, false)) = self.features.get(base).and_then(|f| f.tool.as_ref()) else {
            return Err(err());
        };
        let [profile] = s.profiles.as_slice() else {
            return Err(err());
        };
        let up = s.plane.z * h.signum();
        let high = super::extremum(&measure::bbox(tool), up) - s.plane.origin.dot(up);
        if up.dot(axis).abs() > 1e-8
            || high <= h.abs()
            || intersection_edges(b, base, trim) != edges
        {
            return Err(err());
        }
        let mut vertical = Vec::new();
        let mut links = Vec::new();
        let mut arcs = Vec::new();
        for &e in edges {
            let edge = b.edge(e);
            match &edge.curve {
                Some(Curve::Line(_)) => {
                    let delta = b.vertex(edge.end).point - b.vertex(edge.start).point;
                    if delta.cross(axis).norm() < 1e-8 {
                        links.push(e);
                    } else if delta.cross(up).norm() < 1e-8 {
                        vertical.push(b.vertex(edge.start).point);
                    }
                }
                Some(Curve::Circle(c)) if c.frame.z.cross(axis).norm() < 1e-8 => arcs.push(e),
                _ => (),
            }
        }
        if links.is_empty() {
            return Err(err());
        }
        let mut ends = blend::fillet_edges(b, &links, r, id)?;
        if !arcs.is_empty() {
            ends = sectors(b, ends, &arcs, r, true, id)?;
        }
        let tall = sweep::extrude(profile, &s.plane, h.signum() * (high + r), base)?;
        let (full, stop) = if vertical.is_empty() {
            (boolean::intersection(&tall, tool)?, None)
        } else {
            if vertical.len() != 2 || side.plane.y.dot(up) < 1. - 1e-9 {
                return Err(err());
            }
            let (extended, stop) = extend_trim(side, *depth, &tall, r, trim)?;
            if vertical
                .iter()
                .any(|p| (p.dot(side.plane.x) - stop).abs() > 1e-7)
            {
                return Err(err());
            }
            (boolean::intersection(&tall, &extended)?, Some(stop))
        };
        let full = blend::fillet_edges(&full, &bottom(&full, base), low, lower)?;
        let seeds = intersection_edges(&full, base, trim)
            .into_iter()
            .filter(|&e| {
                let edge = full.edge(e);
                let v = full.vertex(edge.end).point - full.vertex(edge.start).point;
                matches!(edge.curve, Some(Curve::Line(_)))
                    && v.dot(axis).abs() < 1e-8
                    && v.cross(up).norm() > 1e-8
            })
            .collect::<Vec<_>>();
        if seeds.is_empty() {
            return Err(err());
        }
        let long = blend::fillet_edges(&full, &seeds, r, id)?;
        // Where the profile rises above the extrusion, the cap takes
        // over as support. Clipping against a flat cap truncates the roll.
        let stock = sweep::extrude(profile, &s.plane, *h, base)?;
        let cap = blend::fillet_edges(&stock, &cap_edges(&stock, base, "end"), r, id)?;
        let long = boolean::intersection(&long, &cap)?;
        let result = boolean::intersection(&long, &ends)?;
        let result = match stop {
            Some(s) => stop_rounds(&result, &tall, side.plane, s, r, id)?,
            None => result,
        };
        if result.solid_ids().count() != b.solid_ids().count()
            || measure::volume(&result) >= measure::volume(&ends)
        {
            return Err(err());
        }
        // A seed may fail to reach another disconnected run. Require
        // evidence that every selected edge left the boundary.
        let boundary = springrep::distance::Nearest::boundary(&result)?;
        for &e in edges {
            let original = b.edge(e);
            let c = original.curve.as_ref().ok_or_else(err)?;
            let p = c.eval((original.range.0 + original.range.1) * 0.5);
            if boundary.to(p)?.distance <= 1e-7 {
                return Err(Diagnostic::new("unrounded side profile edge"));
            }
        }
        Ok((result, stop.is_some()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use springrep::{
        math::{Frame, Vec3},
        primitive,
    };

    #[test]
    fn meridian_bevel_removes_the_analytic_annulus() {
        let p = Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap();
        let b = primitive::cylinder(&p, 5., 8., "blank").unwrap();
        let ring = bottom(&b, "blank");
        assert!(!ring.is_empty());
        let cut = sectors(&b, b.clone(), &ring, 1., false, "edge").unwrap();
        let removed = measure::volume(&b) - measure::volume(&cut);
        assert!((removed - std::f64::consts::PI * (5. - 1. / 3.)).abs() < 1e-6);
        assert!(sectors(&b, b.clone(), &ring, 5., false, "oversized").is_err());
    }
}
