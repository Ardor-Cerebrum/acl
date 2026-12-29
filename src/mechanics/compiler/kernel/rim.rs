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

/// A closed rim can have several mitres competing at a short arc. Cut
/// the broad arcs first, while their full cylindrical supports survive.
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
        let radius = match c {
            Curve::Circle(a) => a.radius,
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
        order.push((radius, point));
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

/// A single requested straight inside corner can terminate at two
/// existing tangent rounds. When following the rounds carries the
/// rolling ball off the support, bound the section to the selected edge.
/// Both contact tracks must lie on the original planar supports.
pub(super) fn stopped_round(b: &Brep, edges: &[EdgeId], r: f64, id: &str) -> Result<Brep> {
    use springrep::{
        boolean,
        math::{Frame, Vec2},
        profile::{NamedSegment as S, Profile},
        sweep,
    };
    use std::f64::consts::FRAC_PI_2;
    let err = || Diagnostic::new("expected a supported straight inside edge");
    let [e] = edges else { return Err(err()) };
    let edge = b.edge(*e);
    if !matches!(edge.curve, Some(Curve::Line(_))) {
        return Err(err());
    }
    let [left, right] = b.edge_uses(*e) else {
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
            let fs = sides(b, other).collect::<Vec<_>>();
            fs.iter().any(|&f| f == a || f == c)
                && fs.iter().any(|&f| {
                    let face = b.face(f);
                    if !matches!(face.surface, Surface::Cylinder(_)) {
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
    for k in 0..=8 {
        let p = origin + dir * (k as f64 / 8.);
        for (face, offset) in [(a, y), (c, x)] {
            if super::finish::distance_to(b, face, p + offset * r)? > 1e-6 {
                return Err(err());
            }
        }
    }
    let section = Profile::outline(vec![
        S::line(Vec2::ZERO, Vec2::new(r, 0.), "a"),
        S::arc(Vec2::new(r, r), r, -FRAC_PI_2, -FRAC_PI_2, "round"),
        S::line(Vec2::new(0., r), Vec2::ZERO, "b"),
    ]);
    let tool = sweep::extrude(&section, &Frame::new(finish, z, x)?, dir.norm(), id)?;
    let out = boolean::union(b, &tool)?;
    let volume = measure::volume(b) + measure::volume(&tool);
    if out.solid_ids().count() != b.solid_ids().count()
        || (measure::volume(&out) - volume).abs() > 1e-8 * volume
    {
        return Err(err());
    }
    Ok(out)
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
        let Some(Curve::Circle(c)) = &edge.curve else {
            return Err(err());
        };
        let [u, v] = b.edge_uses(e) else {
            return Err(err());
        };
        let (left, right) = (b.face(b.coedge_face(*u)), b.face(b.coedge_face(*v)));
        let (cap, cyl, sign) = if matches!(left.surface, Surface::Plane(_)) {
            (left, right, 1.)
        } else {
            (right, left, -1.)
        };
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
        let curve = edge.curve.as_ref().ok_or_else(err)?;
        let x = if cap.reversed { p.frame.z } else { -p.frame.z };
        let cylinder = if sign > 0. {
            b.coedge_face(*v)
        } else {
            b.coedge_face(*u)
        };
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
            if !on_wall(0.)? {
                return Err(err());
            }
            let mut lo = 0.;
            for i in 1..=8 {
                let mut hi = (r / c.radius) * (i as f64 / 8.);
                if !on_wall(hi)? {
                    for _ in 0..36 {
                        let mid = (lo + hi) / 2.;
                        if on_wall(mid)? {
                            lo = mid;
                        } else {
                            hi = mid;
                        }
                    }
                    if lo * c.radius > 1e-6 {
                        return Ok(t + direction * lo);
                    }
                    break;
                }
                lo = hi;
            }
            Ok(t)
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
    let start = springrep::topo::FaceName::new(base, "start");
    b.edge_ids()
        .filter(|&e| {
            sides(b, e)
                .filter(|&f| b.face(f).names.contains(&start))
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
    ) -> Result<Brep> {
        use springrep::{boolean, sweep};
        let err = || Diagnostic::new("expected a complete rim on a side-trimmed extrusion");
        let [base, trim, lower] = self.history.as_slice() else {
            return Err(err());
        };
        let (axis, tool) = self.side_trim.as_ref().ok_or_else(err)?;
        let low = self.lower_round.ok_or_else(err)?;
        let Some((s, h, false)) = self.features.get(base).and_then(|f| f.tool.as_ref()) else {
            return Err(err());
        };
        let [profile] = s.profiles.as_slice() else {
            return Err(err());
        };
        let up = s.plane.z * h.signum();
        let high = super::extremum(&measure::bbox(tool), up) - s.plane.origin.dot(up);
        if up.dot(*axis).abs() > 1e-8
            || high <= h.abs()
            || intersection_edges(b, base, trim) != edges
        {
            return Err(err());
        }
        let mut links = Vec::new();
        let mut arcs = Vec::new();
        for &e in edges {
            let edge = b.edge(e);
            match &edge.curve {
                Some(Curve::Line(_)) => {
                    let delta = b.vertex(edge.end).point - b.vertex(edge.start).point;
                    if delta.cross(*axis).norm() < 1e-8 {
                        links.push(e);
                    }
                }
                Some(Curve::Circle(c)) if c.frame.z.cross(*axis).norm() < 1e-8 => arcs.push(e),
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
        let full = boolean::intersection(&tall, tool)?;
        let full = blend::fillet_edges(&full, &bottom(&full, base), low, lower)?;
        let seeds = intersection_edges(&full, base, trim)
            .into_iter()
            .filter(|&e| {
                let edge = full.edge(e);
                let v = full.vertex(edge.end).point - full.vertex(edge.start).point;
                matches!(edge.curve, Some(Curve::Line(_)))
                    && v.dot(*axis).abs() < 1e-8
                    && v.cross(up).norm() > 1e-8
            })
            .collect::<Vec<_>>();
        if seeds.is_empty() {
            return Err(err());
        }
        let long = blend::fillet_edges(&full, &seeds, r, id)?;
        let result = boolean::intersection(&long, &ends)?;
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
        Ok(result)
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
