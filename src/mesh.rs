use crate::geometry::{Edge, Point, Solid};
use std::collections::BTreeMap;
use std::f64::consts::TAU;

type Vertex = [f64; 3];
pub(crate) const DEGENERATE: &str = "degenerate triangle at STL precision";

// Sample each quarter arc with 24 chords. Round xy to STL precision before
// triangulating so a collapsed edge cannot silently become a zero-area face.
fn ring(edges: &[Edge]) -> Vec<Point> {
    let mut result = Vec::new();
    for edge in edges {
        let [x, y] = edge.start;
        result.push([x, y]);
        if let Some([cx, cy]) = edge.center {
            let steps = if edges.len() == 2 { 48 } else { 24 };
            let dx = x - cx;
            let dy = y - cy;
            for i in 1..steps {
                let (s, c) = (TAU * i as f64 / 96.).sin_cos();
                result.push([cx + c * dx - s * dy, cy + s * dx + c * dy]);
            }
        }
    }
    result
        .iter_mut()
        .flatten()
        .for_each(|v| *v = (*v as f32) as f64);
    result
}

fn normal(a: Vertex, b: Vertex, c: Vertex) -> Result<Vertex, String> {
    let [x, y, z] = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let [u, v, w] = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [y * w - z * v, z * u - x * w, x * v - y * u];
    let length = n[0].hypot(n[1]).hypot(n[2]);
    if !length.is_finite() || length == 0. {
        return Err(DEGENERATE.into());
    }
    Ok(n.map(|a| a / length))
}

pub(crate) fn write_mesh(vertices: &[Vertex], faces: &[[usize; 3]]) -> Result<Vec<u8>, String> {
    let mut edges = BTreeMap::new();
    let mut bytes = vec![0; 80];
    bytes.extend((faces.len() as u32).to_le_bytes());
    for &[i, j, k] in faces {
        for (from, to) in [(i, j), (j, k), (k, i)] {
            let count = edges
                .entry((from.min(to), from.max(to)))
                .or_insert([0u32; 2]);
            count[usize::from(from > to)] += 1;
        }
        let (a, b, c) = (vertices[i], vertices[j], vertices[k]);
        for p in [normal(a, b, c)?, a, b, c] {
            for v in p {
                bytes.extend((v as f32).to_le_bytes());
            }
        }
        bytes.extend([0; 2]);
    }
    if !edges.values().all(|n| *n == [1, 1]) {
        return Err("STL mesh is not closed and oriented".into());
    }
    Ok(bytes)
}

pub(crate) fn encode(solid: &Solid) -> Result<Vec<u8>, String> {
    let rings: Vec<_> = solid.contours().iter().map(|r| ring(r)).collect();
    let outer = &rings[0];
    // A hole close to a curved edge may fit the analytic solid but cross
    // an inscribed chord. Do not send such a part to a slicer.
    for (a, b) in outer.iter().zip(outer.iter().cycle().skip(1)) {
        for p in rings.iter().skip(1).flatten() {
            if (b[0] - a[0]) * (p[1] - a[1]) <= (b[1] - a[1]) * (p[0] - a[0]) {
                return Err("insufficient wall at STL resolution".into());
            }
        }
    }
    let mut coords = Vec::new();
    let mut starts = Vec::new();
    for r in &rings {
        starts.push(coords.len() / 2);
        coords.extend(r.iter().flatten().copied());
    }
    let cap = earcutr::earcut(&coords, &starts[1..], 2).map_err(|_| "cap triangulation failed")?;
    let n = coords.len() / 2;
    let mut vertices = Vec::with_capacity(2 * n);
    for z in solid.z {
        vertices.extend(
            rings
                .iter()
                .flatten()
                .map(|[x, y]| [*x, *y, (z as f32) as f64]),
        );
    }
    let mut faces = Vec::new();
    let (triangles, remainder) = cap.as_chunks::<3>();
    if !remainder.is_empty() {
        return Err("incomplete cap triangle".into());
    }
    for &[a, b, c] in triangles {
        if normal(vertices[a], vertices[b], vertices[c])?[2] <= 0. {
            return Err("invalid cap orientation".into());
        }
        faces.push([a, c, b]);
        faces.push([a + n, b + n, c + n]);
    }
    for (index, ring) in rings.iter().enumerate() {
        let start = starts[index];
        for i in 0..ring.len() {
            let a = start + i;
            let b = start + (i + 1) % ring.len();
            let (a, b) = if index == 0 { (a, b) } else { (b, a) };
            faces.push([a, b, b + n]);
            faces.push([a, b + n, a + n]);
        }
    }
    write_mesh(&vertices, &faces)
}
