//! Cut a height field sampled on a rectangular grid. The tool closes beyond
//! the body in the requested direction so only the interpolant touches it.
use super::{
    Args, Brep, Diagnostic, Expr, Part, Plane, Result, Vec2, Vec3, extremum, measure, vector,
};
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

// The two grid directions orient the exposed face. Preserve this order
// even when the part lies on an inclined plane or the grid is reversed.
pub(super) fn skin(id: &str, a: &Args, cut: bool) -> Result<Brep> {
    let grid = if cut {
        a.validate(0..=0, &["skin", "side", "thick"])?;
        a.get("skin")?
    } else {
        a.validate(1..=1, &["side", "thick"])?;
        &a.pos[0]
    };
    if a.word("side", "inside")? != "inside" {
        return Err(Diagnostic::new("only inward skin thickness is supported"));
    }
    let depth = a.get("thick")?.positive()?;
    let (points, nu, nv) = samples(grid)?;
    let origin = points[0];
    let du = points[(nu - 1) * nv] - origin;
    let dv = points[nv - 1] - origin;
    let plane = Plane::new(origin, axis(du.cross(dv))?, axis(du)?)?;
    for (stride, n, direction) in [(nv, nu, du), (1, nv, dv)] {
        let dir = axis(direction)?;
        let mut previous = 0.;
        for i in 1..n {
            let v = points[i * stride] - origin;
            if v.dot(dir) <= previous || v.cross(dir).norm() > 1e-7 {
                return Err(Diagnostic::new(
                    "expected straight, increasing skin grid axes",
                ));
            }
            previous = v.dot(dir);
        }
    }
    for (i, p) in points.iter().enumerate() {
        if (*p - points[i / nv * nv] - (points[i % nv] - origin)).norm() > 1e-7 {
            return Err(Diagnostic::new("expected a planar parallelogram skin grid"));
        }
    }
    let u = Vec2::new(du.norm(), 0.);
    let v = Vec2::new(dv.dot(plane.x), dv.dot(plane.y));
    let profile = springrep::profile::Profile::polygon(&[Vec2::ZERO, u, u + v, v], &["side"; 4]);
    Ok(sweep::extrude(&profile, &plane, -depth, id)?)
}

impl Part {
    pub(super) fn surface_tool(&self, id: &str, a: &Args) -> Result<(Brep, bool)> {
        a.validate(0..=0, &["surface", "toward"])?;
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
        // Interpolation is linear in the samples. Solve each row and then
        // each column of its control points to obtain the two spline bases.
        let lines = samples
            .chunks_exact(nv)
            .map(|r| BSpline::interpolate_at(r, &v))
            .collect::<springrep::Result<Vec<_>>>()?;
        let mut control = vec![Vec3::ZERO; nu * nv];
        let mut knots_u = vec![];
        for j in 0..nv {
            let column: Vec<_> = lines.iter().map(|l| l.control_points()[j]).collect();
            let spline = BSpline::interpolate_at(&column, &u)?;
            if j == 0 {
                knots_u = spline.knots().to_vec()
            }
            for (i, &p) in spline.control_points().iter().enumerate() {
                control[i * nv + j] = p;
            }
        }
        let knots_v = lines[0].knots().to_vec();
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
        let mut faces = vec![patch(
            &knots_u,
            &knots_v,
            nu,
            nv,
            control.clone(),
            "surface",
        )?];
        let corners = [0, nv - 1, (nu - 1) * nv, nu * nv - 1].map(|i| top(control[i]));
        faces.push(patch(&linear, &linear, 2, 2, corners.to_vec(), "cap")?);
        for (knots, start, stride, len) in [
            (&knots_u, 0, nv, nu),
            (&knots_u, nv - 1, nv, nu),
            (&knots_v, 0, 1, nv),
            (&knots_v, (nu - 1) * nv, 1, nv),
        ] {
            let wall = (0..len)
                .flat_map(|i| {
                    let p = control[start + i * stride];
                    [p, top(p)]
                })
                .collect();
            faces.push(patch(knots, &linear, len, 2, wall, "wall")?);
        }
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
