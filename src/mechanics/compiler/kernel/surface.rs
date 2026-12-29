//! Cut a height field sampled on a rectangular grid. The tool closes beyond
//! the body in the requested direction so only the interpolant touches it.
use super::{Args, Brep, Diagnostic, Part, Result, Vec3, extremum, measure, vector};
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

impl Part {
    pub(super) fn surface_tool(&self, id: &str, a: &Args) -> Result<Brep> {
        a.validate(0..=0, &["surface", "toward"])?;
        let n = axis(vector(a.get("toward")?, true)?)?;
        let rows = a.get("surface")?.list()?;
        let nu = rows.len();
        let nv = rows
            .first()
            .map(|e| e.list())
            .transpose()?
            .map_or(0, |r| r.len());
        if !(2..=64).contains(&nu) || !(2..=64).contains(&nv) {
            return Err(Diagnostic::new("expected a 2..64 by 2..64 point grid"));
        }
        let mut samples = Vec::with_capacity(nu * nv);
        for row in rows {
            let r = row.list()?;
            if r.len() != nv {
                return Err(Diagnostic::new("surface rows differ in length"));
            }
            for e in r {
                samples.push(vector(e, false)?);
            }
        }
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
        // A quadratic sampled densely still needs only three points per
        // direction. Check the whole grid before removing redundant knots.
        let mut nu = nu;
        let mut nv = nv;
        if nu > 3 && nv > 3 && nu % 2 == 1 && nv % 2 == 1 {
            let quadratic = |start: usize, stride: usize, length: usize| {
                let point = |i| samples[start + i * stride];
                let (a, b, c) = (point(0), point(length / 2), point(length - 1));
                (0..length).all(|i| {
                    let t = i as f64 / (length - 1) as f64;
                    let mid = b * 2. - (a + c) * 0.5;
                    (a * ((1. - t) * (1. - t)) + mid * (2. * t * (1. - t)) + c * (t * t) - point(i))
                        .norm()
                        < 1e-9
                })
            };
            if (0..nu).all(|i| quadratic(i * nv, 1, nv)) && (0..nv).all(|j| quadratic(j, nv, nu)) {
                samples = samples
                    .chunks_exact(nv)
                    .step_by(nu / 2)
                    .flat_map(|r| r.iter().step_by(nv / 2).copied())
                    .collect();
                (nu, nv) = (3, 3);
            }
        }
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
        Ok(sew::sew(&faces, 1e-7, id)?)
    }
}
