//! Last resort for a closed STL with small local folds. Only vertices of
//! crossing faces may move. Connectivity, winding and triangle count stay fixed.
use springrep::{
    math::{Aabb, Vec3},
    mesh,
    topo::Brep,
};
use std::collections::{HashMap, HashSet};

type Tri = [usize; 3];

pub(super) struct Repair {
    pub body: Brep,
    pub count: usize,
    pub shift: f64,
    pub volume_percent: f64,
}

fn edges([a, b, c]: Tri) -> [(usize, usize); 3] {
    [(a, b), (b, c), (c, a)]
}

// Clip the segment to the triangle plane and its three inward half-spaces.
// This also works for coplanar folds. The tiny margin is only for locating
// candidates. SpringRep independently validates the resulting solid.
fn pierces(p: Vec3, q: Vec3, [a, b, c]: [Vec3; 3]) -> bool {
    let n = (b - a).cross(c - a);
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    let mut clip = |at: Vec3, normal: Vec3| {
        let margin = 1e-10 * normal.norm();
        let d = (p - at).dot(normal) + margin;
        let e = (q - at).dot(normal) + margin;
        if d < 0. && e < 0. {
            return false;
        }
        if d < 0. {
            lo = lo.max(d / (d - e));
        } else if e < 0. {
            hi = hi.min(d / (d - e));
        }
        lo <= hi
    };
    clip(a, n)
        && clip(a, -n)
        && clip(a, n.cross(b - a))
        && clip(b, n.cross(c - b))
        && clip(c, n.cross(a - c))
}

fn bounds(points: &[Vec3]) -> Aabb {
    let mut b = Aabb::EMPTY;
    for &p in points {
        b.add(p);
    }
    b
}

fn crossings(p: &[Vec3], faces: &[Tri]) -> Option<HashSet<usize>> {
    let hit = |f: Tri, g: Tri| {
        edges(f).into_iter().any(|(i, j)| {
            !g.contains(&i) && !g.contains(&j) && pierces(p[i], p[j], g.map(|k| p[k]))
        })
    };
    let mut sorted: Vec<_> = faces
        .iter()
        .map(|&t| (bounds(&t.map(|i| p[i])), t))
        .collect();
    sorted.sort_unstable_by(|a, b| a.0.min.x.total_cmp(&b.0.min.x));
    let mut dirty = HashSet::new();
    // Bound even a pathological input with every box spanning the sweep.
    let mut budget = 40_000_000usize;
    for (i, &(a, f)) in sorted.iter().enumerate() {
        for &(b, g) in &sorted[i + 1..] {
            if b.min.x > a.max.x {
                break;
            }
            budget = budget.checked_sub(1)?;
            if b.min.y > a.max.y || b.max.y < a.min.y || b.min.z > a.max.z || b.max.z < a.min.z {
                continue;
            }
            if hit(f, g) || hit(g, f) {
                dirty.extend(f);
                dirty.extend(g);
            }
        }
    }
    Some(dirty)
}

fn volume(p: &[Vec3], faces: &[Tri]) -> f64 {
    faces
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| p[i] - p[0]);
            a.dot(b.cross(c))
        })
        .sum::<f64>()
        / 6.
}

fn limited(d: Vec3, max: f64) -> Vec3 {
    let length = d.norm();
    if length > max { d * (max / length) } else { d }
}

struct Surface {
    vertices: Vec<Vec3>,
    faces: Vec<Tri>,
    neighbors: Vec<Vec<usize>>,
}

fn closed_surface(corners: &[Vec3]) -> Option<Surface> {
    let mut ids = HashMap::new();
    let mut original = Vec::new();
    let mut faces = Vec::new();
    let mut directed = HashSet::new();
    for t in corners.as_chunks::<3>().0 {
        let face = t.map(|p| {
            let key = p.to_array().map(|c| if c == 0. { 0 } else { c.to_bits() });
            *ids.entry(key).or_insert_with(|| {
                original.push(p);
                original.len() - 1
            })
        });
        let [a, b, c] = *t;
        if (b - a).cross(c - a).norm2() == 0.
            || !edges(face).into_iter().all(|e| directed.insert(e))
        {
            return None;
        }
        faces.push(face);
    }
    // An open boundary or inconsistent winding is not a fold.
    let mut neighbors = vec![vec![]; original.len()];
    for &t in &faces {
        for (a, b) in edges(t) {
            if !directed.contains(&(b, a)) {
                return None;
            }
            neighbors[a].push(b);
        }
    }
    Some(Surface {
        vertices: original,
        faces,
        neighbors,
    })
}

pub(super) fn local(corners: &[Vec3]) -> Option<Repair> {
    let Surface {
        vertices: original,
        faces,
        neighbors,
    } = closed_surface(corners)?;
    let before = bounds(&original);
    let cap = (before.diagonal() * 0.005).min(0.08);
    let mut points = original.clone();
    let mut moved = HashSet::new();
    let mut step = 0.001_f64;
    // Simultaneous Laplacian updates start at one micron. Increase the
    // allowance only for unresolved intersections, never beyond the total cap.
    const PASSES: usize = 12;
    for pass in 0..=PASSES {
        let dirty = crossings(&points, &faces)?;
        if dirty.is_empty() {
            break;
        }
        moved.extend(dirty.iter().copied());
        if pass == PASSES || moved.len() > points.len() / 20 {
            return None;
        }
        let mut next = points.clone();
        for i in dirty {
            let mut delta = Vec3::ZERO;
            for &j in &neighbors[i] {
                delta += points[j] - points[i];
            }
            let target = points[i] + limited(delta * (0.5 / neighbors[i].len() as f64), step);
            let p = original[i];
            // Reserve the rounding error of the final STL coordinates.
            let room = cap - (p.norm() + cap) * f32::EPSILON as f64;
            if room <= 0. {
                return None;
            }
            let v = p + limited(target - p, room);
            next[i] = Vec3::from_array(v.to_array().map(|c| c as f32 as f64));
        }
        points = next;
        step = (step * 2.).min(0.04);
    }
    let shift = moved
        .iter()
        .map(|&i| points[i].dist(original[i]))
        .fold(0., f64::max);
    let after = bounds(&points);
    let v = volume(&original, &faces);
    let change = volume(&points, &faces) / v - 1.;
    if shift == 0.
        || shift > cap
        || v <= 0.
        || !change.is_finite()
        || change.abs() > 0.001
        || before.min.dist(after.min) > 0.05
        || before.max.dist(after.max) > 0.05
        || ((after.max - after.min) - (before.max - before.min)).norm() > 0.05
    {
        return None;
    }
    let triangles: Vec<_> = faces.iter().map(|t| t.map(|v| v as u32)).collect();
    let body = mesh::solid(&points, &triangles).ok()?;
    if body.face_count() != faces.len() || body.vertex_ids().count() != points.len() {
        return None;
    }
    Some(Repair {
        body,
        count: moved.len(),
        shift,
        volume_percent: 100. * change,
    })
}
