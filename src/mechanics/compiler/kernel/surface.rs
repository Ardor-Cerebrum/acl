//! Interpolate surface grids for height-field cuts and normal-offset skins.
use super::{
    Args, Brep, Diagnostic, Expr, Part, Plane, Result, Vec2, Vec3, extremum, measure, vector,
};
use crate::schema::mechanics as schema;
use crate::{Warning, WarningCode};
use springrep::{
    geom::{BSpline, NurbsSurface},
    sew::{self, Piece},
};

fn axis(v: Vec3) -> Result<Vec3> {
    v.unit()
        .ok_or_else(|| Diagnostic::new("expected a nonzero grid direction"))
}
fn parameters(n: usize) -> Vec<f64> {
    (0..n).map(|i| i as f64 / (n - 1) as f64).collect()
}

fn samples(grid: &Expr) -> Result<(Vec<Vec3>, usize, usize)> {
    let rows = grid.list()?;
    let nu = rows.len();
    let nv = rows
        .first()
        .map(Expr::list)
        .transpose()?
        .map_or(0, |r| r.len());
    if !(2..=64).contains(&nu) || !(2..=64).contains(&nv) {
        return Err(Diagnostic::new("expected a 2..64 by 2..64 point grid"));
    }
    let mut points = Vec::with_capacity(nu * nv);
    for row in rows {
        let r = row.list()?;
        if r.len() != nv {
            return Err(Diagnostic::new("surface rows differ in length"));
        }
        for point in r {
            points.push(vector(point, false)?);
        }
    }
    Ok((points, nu, nv))
}

// Parameterize the whole family of sections together. Give boundary
// curves twice the weight of an interior curve when spacing the knots.
fn stations(points: &[Vec3], count: usize, stride: usize) -> Result<Vec<f64>> {
    let across = points.len() / count;
    let step = if stride == 1 { count } else { 1 };
    let mut t = vec![0.];
    for i in 1..count {
        let mut gap = 0.;
        for j in 0..across {
            let k = i * stride + j * step;
            let d = points[k].dist(points[k - stride]);
            if d < 1e-8 {
                return Err(Diagnostic::new("repeated skin station"));
            }
            let weight = if j == 0 || j + 1 == across { 2. } else { 1. };
            gap += weight * d.sqrt();
        }
        t.push(t[i - 1] + gap);
    }
    let end = t[count - 1];
    for x in &mut t {
        *x /= end;
    }
    Ok(t)
}

fn interpolate(samples: &[Vec3], u: &[f64], v: &[f64]) -> Result<NurbsSurface> {
    let (nu, nv) = (u.len(), v.len());
    let rows = samples
        .chunks_exact(nv)
        .map(|row| BSpline::interpolate_at(row, v))
        .collect::<springrep::Result<Vec<_>>>()?;
    let mut control = vec![Vec3::ZERO; nu * nv];
    let mut knots_u = vec![];
    for j in 0..nv {
        let column: Vec<_> = rows.iter().map(|row| row.control_points()[j]).collect();
        let spline = BSpline::interpolate_at(&column, u)?;
        if j == 0 {
            knots_u = spline.knots().to_vec();
        }
        for (i, &p) in spline.control_points().iter().enumerate() {
            control[i * nv + j] = p;
        }
    }
    Ok(NurbsSurface::new(
        ((nu - 1).min(3), (nv - 1).min(3)),
        (knots_u, rows[0].knots().to_vec()),
        (nu, nv),
        control,
        None,
    )?)
}

// A ring of ruled strips is closed by a planar loop at each end.
pub(super) fn sewn_tool(id: &str, strips: &Expr) -> Result<Brep> {
    let strips = strips.list()?;
    if !(3..=32).contains(&strips.len()) {
        return Err(Diagnostic::new(
            "expected a closed ring of 3..32 ruled surfaces",
        ));
    }
    let mut faces = Vec::new();
    let mut ends: [Vec<sew::Span>; 2] = Default::default();
    for strip in strips {
        let [left, right] = strip.list()? else {
            return Err(Diagnostic::new("expected a pair of rails"));
        };
        let (left, right) = (left.list()?, right.list()?);
        if left.len() != right.len() || !(2..=512).contains(&left.len()) {
            return Err(Diagnostic::new(
                "expected two matching rails of 2..512 samples",
            ));
        }
        let points = left
            .iter()
            .chain(right)
            .map(|p| vector(p, false))
            .collect::<Result<Vec<_>>>()?;
        let n = left.len();
        for (which, i) in [0, n - 1].into_iter().enumerate() {
            ends[which].push(sew::Span::line(points[i], points[n + i])?);
        }
        let wall = interpolate(&points, &[0., 1.], &parameters(n))?;
        faces.push(Piece::whole(wall, "side")?);
    }
    for end in ends {
        faces.push(Piece::planar(vec![end], "end")?);
    }
    Ok(sew::sew(&faces, 1e-7, id)?)
}

fn bisect(t: &[f64]) -> Vec<f64> {
    t.windows(2)
        .flat_map(|w| [w[0], (w[0] + w[1]) * 0.5])
        .chain([1.])
        .collect()
}

// The normal offset is generally not a spline. Validate between the
// interpolation stations and refine the approximation before sewing.
fn offset_skin(
    surface: &NurbsSurface,
    mut u: Vec<f64>,
    mut v: Vec<f64>,
    direction: Vec3,
    depth: f64,
) -> Result<NurbsSurface> {
    let offset = |a, b| {
        let (p, du, dv) = surface.d1(a, b);
        let normal = axis(du.cross(dv))?;
        if normal.dot(direction) <= 1e-8 {
            return Err(Diagnostic::new("folded skin grid"));
        }
        Ok((p - normal * depth, normal))
    };
    let tolerance = (depth.abs() * 0.001).min(0.002);
    loop {
        let mut points = Vec::with_capacity(u.len() * v.len());
        for &a in &u {
            for &b in &v {
                points.push(offset(a, b)?.0);
            }
        }
        let inner = interpolate(&points, &u, &v)?;
        let fine_u = bisect(&u);
        let fine_v = bisect(&v);
        let mut error: f64 = 0.;
        for &a in &fine_u {
            for &b in &fine_v {
                let (target, normal) = offset(a, b)?;
                let (p, du, dv) = inner.d1(a, b);
                // A double inversion preserves the normal but reverses both
                // principal stretches. Test their sum as well as their product.
                let (_, x, y) = surface.d1(a, b);
                if du.cross(dv).dot(normal) <= 0. || (du.cross(y) + x.cross(dv)).dot(normal) <= 0. {
                    return Err(Diagnostic::new("skin offset folds at this thickness"));
                }
                error = error.max(p.dist(target));
            }
        }
        if error <= tolerance {
            return Ok(inner);
        }
        if fine_u.len().max(fine_v.len()) > 129 {
            return Err(Diagnostic::new("skin offset exceeds sampling tolerance"));
        }
        u = fine_u;
        v = fine_v;
    }
}

fn curved_skin(
    id: &str,
    points: &[Vec3],
    nu: usize,
    nv: usize,
    direction: Vec3,
    depth: f64,
) -> Result<Brep> {
    use springrep::sew::Span;
    let u = stations(points, nu, nv)?;
    let v = stations(points, nv, 1)?;
    let outer = interpolate(points, &u, &v)?;
    let inner = offset_skin(&outer, u, v, direction, depth)?;
    let outer = Piece::whole(outer, "surface")?;
    let inner = Piece::whole(inner, "inner")?;
    let mut faces = vec![];
    for (a, b) in outer.loops()[0].iter().zip(&inner.loops()[0]) {
        let wall = sew::coons(&[
            a.clone(),
            Span::line(a.curve.eval(a.t1), b.curve.eval(b.t1))?,
            Span::new(b.curve.clone(), b.t1, b.t0),
            Span::line(b.curve.eval(b.t0), a.curve.eval(a.t0))?,
        ])?;
        faces.push(Piece::whole(wall, "wall")?);
    }
    faces.extend([outer, inner]);
    checked(sew::sew(&faces, 1e-7, id)?)
}

pub(super) fn checked(body: Brep) -> Result<Brep> {
    if !springrep::check::self_crossings(&body).is_empty() {
        return Err(Diagnostic::new("offset produces a self-intersecting wall"));
    }
    Ok(body)
}

pub(super) fn inward(a: &Args) -> Result<bool> {
    match a.word("side", "inside")? {
        "inside" => Ok(true),
        "outside" => Ok(false),
        _ => Err(Diagnostic::new("expected side:inside or side:outside")),
    }
}

// The two grid directions orient the exposed face. Preserve this order
// even when the part lies on an inclined plane or the grid is reversed.
pub(super) fn skin(id: &str, a: &Args, cut: bool, warnings: &mut Vec<Warning>) -> Result<Brep> {
    let grid = if cut {
        a.validate_signature(&schema::CUT_SKIN)?;
        a.get("skin")?
    } else {
        a.validate_signature(&schema::SKIN)?;
        &a.pos[0]
    };
    let depth = a.get("thick")?.positive()? * if inward(a)? { 1. } else { -1. };
    let (points, nu, nv) = samples(grid)?;
    let origin = points[0];
    let du = points[(nu - 1) * nv] - origin;
    let dv = points[nv - 1] - origin;
    let plane = Plane::new(origin, axis(du.cross(dv))?, axis(du)?)?;
    let y_axis = axis(dv)?;
    let flat = points.iter().enumerate().all(|(i, p)| {
        let x = points[i / nv * nv] - origin;
        let y = points[i % nv] - origin;
        (*p - origin - x - y).norm() <= 1e-7
            && x.cross(plane.x).norm() <= 1e-7
            && y.cross(y_axis).norm() <= 1e-7
    });
    if !flat {
        let body = curved_skin(id, &points, nu, nv, plane.z, depth)?;
        warnings.push(Warning::new(
            WarningCode::OffsetThickness,
            "Curved skin uses a sampled normal offset. Check local thickness before manufacture.",
        ));
        return Ok(body);
    }
    for (stride, n, direction) in [(nv, nu, du), (1, nv, dv)] {
        let dir = axis(direction)?;
        let mut previous = 0.;
        for i in 1..n {
            let v = points[i * stride] - origin;
            if v.dot(dir) <= previous {
                return Err(Diagnostic::new(
                    "expected straight, increasing skin grid axes",
                ));
            }
            previous = v.dot(dir);
        }
    }
    let u = Vec2::new(du.norm(), 0.);
    let v = Vec2::new(dv.dot(plane.x), dv.dot(plane.y));
    let profile = springrep::profile::Profile::polygon(&[Vec2::ZERO, u, u + v, v], &["side"; 4]);
    Ok(sweep::extrude(&profile, &plane, -depth, id)?)
}

impl Part {
    pub(super) fn surface_tool(&self, id: &str, a: &Args) -> Result<(Brep, bool)> {
        a.validate_signature(&schema::CUT_SURFACE)?;
        let n = axis(vector(a.get("toward")?, true)?)?;
        let (points, nu, nv) = samples(a.get("surface")?)?;
        self.grid_tool(id, n, points, nu, nv)
    }
    fn grid_tool(
        &self,
        id: &str,
        n: Vec3,
        mut samples: Vec<Vec3>,
        nu: usize,
        nv: usize,
    ) -> Result<(Brep, bool)> {
        let bounds = measure::bbox(self.body()?);
        let flat = |p: Vec3| p - n * p.dot(n);
        let o = flat(samples[0]);
        let du = flat(samples[(nu - 1) * nv]) - o;
        let dv = flat(samples[nv - 1]) - o;
        let (u, v) = (parameters(nu), parameters(nv));
        if axis(du)?.dot(axis(dv)?).abs() > 1e-8
            || samples
                .iter()
                .enumerate()
                .any(|(i, &p)| (flat(p) - o - du * u[i / nv] - dv * v[i % nv]).norm() > 1e-6)
        {
            return Err(Diagnostic::new(
                "expected an evenly spaced rectangular surface grid",
            ));
        }
        for d in [du, dv] {
            let dir = axis(d)?;
            if -extremum(&bounds, -dir) < dir.dot(o) - 1e-6
                || extremum(&bounds, dir) > dir.dot(o + d) + 1e-6
            {
                return Err(Diagnostic::new(
                    "surface must span the part in both directions",
                ));
            }
        }
        // On a uniform grid a quadratic has vanishing third differences.
        // Test every row and column, including the samples we will discard.
        let quadratic = |start: usize, stride: usize, len: usize| {
            let at = |i| samples[start + i * stride];
            (0..len - 3).all(|i| (at(i + 3) - at(i) - (at(i + 2) - at(i + 1)) * 3.).norm() < 1e-10)
        };
        let exact = nu >= 4
            && nv >= 4
            && (0..nu).all(|i| quadratic(i * nv, 1, nv))
            && (0..nv).all(|j| quadratic(j, nv, nu));
        let (nu, nv) = if exact && nu % 2 == 1 && nv % 2 == 1 {
            samples = samples
                .chunks_exact(nv)
                .step_by(nu / 2)
                .flat_map(|r| r.iter().step_by(nv / 2).copied())
                .collect();
            (3, 3)
        } else {
            (nu, nv)
        };
        let (u, v) = (parameters(nu), parameters(nv));
        let surface = interpolate(&samples, &u, &v)?;
        let control = surface.control_points();
        let (knots_u, knots_v) = surface.knots();
        let far = control
            .iter()
            .map(|p| p.dot(n))
            .fold(extremum(&bounds, n), f64::max)
            + 1.;
        let top = |p: Vec3| flat(p) + n * far;
        let patch = |ku: &[f64], kv: &[f64], su: usize, sv: usize, pts: Vec<Vec3>, name: &str| {
            Piece::whole(
                NurbsSurface::new(
                    (ku.len() - su - 1, kv.len() - sv - 1),
                    (ku.to_vec(), kv.to_vec()),
                    (su, sv),
                    pts,
                    None,
                )?,
                name,
            )
        };
        let linear = [0., 0., 1., 1.];
        let mut faces = vec![];
        let corners = [0, nv - 1, (nu - 1) * nv, nu * nv - 1].map(|i| top(control[i]));
        faces.push(patch(&linear, &linear, 2, 2, corners.to_vec(), "cap")?);
        for (knots, start, stride, len) in [
            (knots_u, 0, nv, nu),
            (knots_u, nv - 1, nv, nu),
            (knots_v, 0, 1, nv),
            (knots_v, (nu - 1) * nv, 1, nv),
        ] {
            let wall = (0..len)
                .flat_map(|i| {
                    let p = control[start + i * stride];
                    [p, top(p)]
                })
                .collect();
            faces.push(patch(knots, &linear, len, 2, wall, "wall")?);
        }
        faces.insert(0, Piece::whole(surface, "surface")?);
        Ok((sew::sew(&faces, 1e-7, id)?, exact))
    }
}

use springrep::{
    blend, boolean,
    geom::Surface,
    profile::region::Region,
    sweep,
    topo::{EdgeId, FaceId, FaceName},
};

impl Part {
    pub(super) fn grid_edges(&self, b: &Brep) -> Vec<EdgeId> {
        let surface = |f: FaceId| {
            b.face(f)
                .names
                .iter()
                .any(|n| n.feature == self.history[1] && n.face == "surface")
        };
        b.edge_ids()
            .filter(|&e| {
                b.edge_uses(e)
                    .iter()
                    .filter(|&&c| surface(b.coedge_face(c)))
                    .count()
                    == 1
            })
            .collect()
    }

    /// For a prism capped by a sampled surface and rounded around its entire
    /// rim, the inner shape is the inset profile capped by a parallel surface
    /// with the rolling radius reduced by the wall. Rebuild in that order to
    /// avoid trying to move the seam curves of the individual blend patches.
    pub(super) fn grid_cavity(&self, id: &str, open: FaceId, wall: f64) -> Result<Option<Brep>> {
        let Some(radius) = self.rounded_grid else {
            return Ok(None);
        };
        if self.history.len() != 3 || radius <= wall {
            return Ok(None);
        }
        let b = self.body()?;
        let (base, cap) = (&self.history[0], &self.history[1]);
        let Some((sketch, h, false)) = self.features.get(base).and_then(|f| f.tool.as_ref()) else {
            return Ok(None);
        };
        if !b.face(open).names.contains(&FaceName::new(base, "start"))
            || sketch.profiles.len() != 1
            || b.face_ids()
                .any(|f| b.face(f).names.contains(&FaceName::new(base, "end")))
        {
            return Ok(None);
        }
        let mut grid = b
            .face_ids()
            .filter(|&f| b.face(f).names.contains(&FaceName::new(cap, "surface")));
        let Some(f) = grid.next() else {
            return Ok(None);
        };
        let Surface::Nurbs(s) = &b.face(f).surface else {
            return Ok(None);
        };
        if grid.next().is_some() {
            return Ok(None);
        }
        let dir = sketch.plane.z * h.signum();
        let (u, v) = {
            let flat = |p: Vec3| p - dir * p.dot(dir);
            let o = s.eval(0., 0.);
            (flat(s.eval(1., 0.) - o), flat(s.eval(0., 1.) - o))
        };
        if u.norm() <= 4. * wall || v.norm() <= 4. * wall || u.dot(v).abs() > 1e-6 {
            return Ok(None);
        }
        const N: usize = 11;
        let mut samples = Vec::with_capacity(N * N);
        for i in 0..N {
            for j in 0..N {
                // Leave one wall of margin for the normal's lateral shift.
                let at = |k: usize, d: Vec3| {
                    let m = wall / d.norm();
                    m + (1. - 2. * m) * k as f64 / (N - 1) as f64
                };
                let (a, c) = (at(i, u), at(j, v));
                let target = s.eval(a, c);
                let (mut x, mut y) = (a, c);
                for step in 0..24 {
                    let (p, dx, dy) = s.d1(x, y);
                    let normal = axis(dx.cross(dy))?;
                    let inward = p - normal * wall.copysign(normal.dot(dir));
                    let error = target - inward;
                    if (error - dir * error.dot(dir)).norm() < 1e-9 {
                        samples.push(inward);
                        break;
                    }
                    x += error.dot(u) / u.dot(u);
                    y += error.dot(v) / v.dot(v);
                    if step == 23 || !(0.0..=1.).contains(&x) || !(0.0..=1.).contains(&y) {
                        return Ok(None);
                    }
                }
            }
        }
        let (cutter, _) = self.grid_tool(cap, dir, samples, N, N)?;
        let inset = Region::of(&sketch.profiles[0])?.offset(-wall)?.profiles()?;
        let [profile] = inset.as_slice() else {
            return Ok(None);
        };
        let blank = sweep::extrude(profile, &sketch.plane, *h, base)?;
        let clipped = boolean::difference(&blank, &cutter)?;
        let edges = self.grid_edges(&clipped);
        let mut inner = blend::fillet_edges(&clipped, &edges, radius - wall, "rim")?;
        inner.rename_faces(|_| [FaceName::new(id, "inner")]);
        Ok(Some(inner))
    }
}
