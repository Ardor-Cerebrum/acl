//! A bounded Cartesian lattice and a conforming tetrahedral isosurface.
use super::{Aabb, Diagnostic, Result, Vec3, mask::Mask, shape::Source};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy)]
pub(super) struct Lattice {
    pub bounds: Aabb,
    pub step: f64,
    size: [usize; 3],
}

impl Lattice {
    pub fn new(bounds: Aabb, detail: f64) -> Result<Self> {
        if detail < 1e-6 || !detail.is_finite() {
            return Err(Diagnostic::new("expected positive sculpt detail"));
        }
        let extent = (bounds.max - bounds.min).to_array();
        // The legacy field grid budgets both cells and the longest axis.
        // The origin and the effective pitch affect where thin masks meet.
        let step = detail
            .max((extent.iter().product::<f64>() / 950_000.).cbrt())
            .max(extent.into_iter().fold(0., f64::max) / 320.);
        let size = extent.map(|x| (x / step).ceil() as usize);
        if !step.is_finite() || size.contains(&0) {
            return Err(Diagnostic::new("invalid sculpt dimensions or resolution"));
        }
        let size = size.map(|n| n + 2);
        Ok(Self { bounds, step, size })
    }
    fn point(&self, i: usize) -> Vec3 {
        let [nx, ny, _] = self.size;
        self.bounds.min
            + Vec3::new((i % nx) as f64, (i / nx % ny) as f64, (i / nx / ny) as f64) * self.step
    }
    fn corners(&self) -> [usize; 8] {
        let [x, y, _] = self.size;
        let z = x * y;
        [0, 1, x, x + 1, z, z + 1, z + x, z + x + 1]
    }
}

#[derive(Debug)]
pub(super) struct Grid {
    pub layout: Lattice,
    values: Vec<f32>,
}

impl Grid {
    pub fn sample(source: &Source, detail: f64) -> Result<Self> {
        let pad = Vec3::new(detail, detail, detail) * 2.;
        let bounds = Aabb {
            min: source.bounds.min - pad,
            max: source.bounds.max + pad,
        };
        let layout = Lattice::new(bounds, detail)?;
        let n = layout.size.iter().product();
        let mut values = Vec::with_capacity(n);
        for i in 0..n {
            let v = source.sample(layout.point(i)) as f32;
            if !v.is_finite() {
                return Err(Diagnostic::new("non-finite sculpt sample"));
            }
            values.push(v);
        }
        Ok(Self { layout, values })
    }

    fn interpolate(&self, p: Vec3) -> f64 {
        let grid = self.layout;
        let q = ((p - grid.bounds.min) / grid.step).to_array();
        let [i, j, k] = q.map(|v| v.floor() as usize);
        let [nx, ny, nz] = grid.size;
        if i >= nx - 1 || j >= ny - 1 || k >= nz - 1 {
            return -grid.step;
        }
        let [x, y, z] = q.map(f64::fract);
        let start = i + nx * (j + ny * k);
        let c = grid.corners().map(|n| self.values[start + n] as f64);
        let mix = |a, b, t: f64| a * (1. - t) + b * t;
        let plane = |s: usize| mix(mix(c[s], c[s + 1], x), mix(c[s + 2], c[s + 3], x), y);
        mix(plane(0), plane(4), z)
    }

    pub fn extract(
        &self,
        grid: Lattice,
        masks: &[Vec<Mask>],
    ) -> Result<(Vec<Vec3>, Vec<[usize; 3]>)> {
        let [nx, ny, nz] = grid.size;
        let mut values = Vec::with_capacity(nx * ny * nz);
        for i in 0..nx * ny * nz {
            let p = grid.point(i);
            let d = if grid.step == self.layout.step {
                self.values[i] as f64
            } else {
                self.interpolate(p)
            };
            values.push(masked(p, d, masks)?);
        }
        let mut surface = Contour {
            grid,
            source: self,
            masks,
            values,
            vertices: HashMap::new(),
            points: vec![],
            faces: vec![],
        };
        let offsets = grid.corners();
        for z in 0..nz - 1 {
            for y in 0..ny - 1 {
                for x in 0..nx - 1 {
                    let index = x + nx * (y + ny * z);
                    let cube = offsets.map(|n| index + n);
                    let side = surface.values[index] > 0.;
                    if cube.iter().all(|&n| (surface.values[n] > 0.) == side) {
                        continue;
                    }
                    // Every cell uses the same body diagonal, so neighbouring
                    // tetrahedra agree on both the face split and its vertices.
                    for pair in [1, 3, 2, 6, 4, 5, 1].windows(2) {
                        surface.tetra([index, cube[pair[0]], cube[pair[1]], cube[7]])?;
                    }
                    if surface.faces.len() > 1_000_000 {
                        return Err(Diagnostic::new(
                            "sculpt surface exceeds one million triangles",
                        ));
                    }
                }
            }
        }
        if surface.faces.is_empty() {
            return Err(Diagnostic::new("empty sculpt surface"));
        }
        Ok((surface.points, surface.faces))
    }
}

fn masked(p: Vec3, d: f64, masks: &[Vec<Mask>]) -> Result<f64> {
    let mut v = d;
    for layer in masks {
        let mut keep = f64::INFINITY;
        for expr in layer {
            keep = keep.min(expr.distance(p, d)?);
        }
        v = v.min(-keep);
    }
    if !v.is_finite() {
        return Err(Diagnostic::new("non-finite sculpt surface"));
    }
    Ok(v)
}

struct Contour<'a> {
    source: &'a Grid,
    masks: &'a [Vec<Mask>],
    grid: Lattice,
    values: Vec<f64>,
    vertices: HashMap<(usize, usize), usize>,
    points: Vec<Vec3>,
    faces: Vec<[usize; 3]>,
}

impl Contour<'_> {
    fn crossing(&mut self, a: usize, b: usize) -> Result<usize> {
        // The first endpoint is always inside. Adjacent tetrahedra share one root.
        if let Some(&index) = self.vertices.get(&(a, b)) {
            return Ok(index);
        }
        let (p, q) = (self.grid.point(a), self.grid.point(b));
        let mut t = self.values[a] / (self.values[a] - self.values[b]);
        if !self.masks.is_empty() {
            // Minima of the field and the cut constraints have corners. Locate
            // the zero on the original field without adding cells or triangles.
            let (mut lo, mut hi) = (0., 1.);
            let (mut positive, mut negative) = (self.values[a], self.values[b]);
            for step in 0..12 {
                let point = p.lerp(q, t);
                let value = masked(point, self.source.interpolate(point), self.masks)?;
                if value.abs() <= self.grid.step * 1e-7 {
                    break;
                }
                if value > 0. {
                    lo = t;
                    positive = value;
                } else {
                    hi = t;
                    negative = value;
                }
                // Linear interpolation converges quickly on smooth segments.
                // Fall back to bisection if a corner stalls the estimate.
                t = if step < 3 {
                    lo + (hi - lo) * positive / (positive - negative)
                } else {
                    (lo + hi) * 0.5
                };
            }
        }
        // Keep ties off the corner to avoid welding surfaces in binary STL.
        let index = self.points.len();
        self.points.push(p.lerp(q, t.clamp(0.001, 0.999)));
        self.vertices.insert((a, b), index);
        Ok(index)
    }
    fn tetra(&mut self, v: [usize; 4]) -> Result<()> {
        let mut order = [0; 4];
        let mut count = 0;
        let mut end = 4;
        for i in v {
            if self.values[i] > 0. {
                order[count] = i;
                count += 1;
            } else {
                end -= 1;
                order[end] = i;
            }
        }
        if count == 0 || count == 4 {
            return Ok(());
        }
        let [a, b, c, d] = order;
        let out = self.grid.point(d) - self.grid.point(a);
        let triangle = |s: &mut Self, i: usize, j: usize, k: usize| {
            let p: Vec3 = s.points[i];
            if (s.points[j] - p).cross(s.points[k] - p).dot(out) > 0. {
                s.faces.push([i, j, k]);
            } else {
                s.faces.push([i, k, j]);
            }
        };
        let ad = self.crossing(a, d)?;
        if count == 1 {
            let ab = self.crossing(a, b)?;
            let ac = self.crossing(a, c)?;
            triangle(self, ad, ab, ac);
        } else {
            let bd = self.crossing(b, d)?;
            if count == 3 {
                let cd = self.crossing(c, d)?;
                triangle(self, ad, bd, cd);
            } else {
                let ac = self.crossing(a, c)?;
                let bc = self.crossing(b, c)?;
                triangle(self, ad, ac, bc);
                triangle(self, ad, bc, bd);
            }
        }
        Ok(())
    }
}
