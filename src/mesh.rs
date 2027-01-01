use std::collections::BTreeMap;

type Vertex = [f64; 3];
pub(crate) const DEGENERATE: &str = "degenerate triangle at STL precision";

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
    if let Some(((i, j), _)) = edges.iter().find(|(_, n)| **n != [1, 1]) {
        let [x, y, z] = [0, 1, 2].map(|k| (vertices[*i][k] + vertices[*j][k]) * 0.5);
        return Err(format!(
            "STL mesh is not closed and oriented near [{x:.3}, {y:.3}, {z:.3}] mm"
        ));
    }
    Ok(bytes)
}

/// STL stores coordinates in binary32. A tiny edge of a curved patch can
/// become a point in that representation. Contract only an existing edge
/// with exactly equal endpoints. The link test prevents merging distinct
/// shells, pinches and the disappearance of a tetrahedron. No other
/// positions move. Recheck every triangle and oriented edge on output.
pub(crate) fn write_quantized(
    vertices: &[Vertex],
    faces: &mut Vec<[usize; 3]>,
) -> Result<Vec<u8>, String> {
    use std::collections::BTreeSet;
    let mut pairs = BTreeSet::new();
    for &[i, j, k] in faces.iter() {
        for (a, b) in [(i, j), (j, k), (k, i)] {
            if vertices[a] == vertices[b] {
                pairs.insert((a.min(b), a.max(b)));
            }
        }
    }
    if pairs.len() > 128 {
        return Err(DEGENERATE.into());
    }
    let mut merged = BTreeMap::new();
    for (mut a, mut b) in pairs {
        if a == b {
            return Err(DEGENERATE.into());
        }
        // A cluster may collapse onto one binary32 vertex. Resolve both
        // endpoints before applying the link test to the remaining mesh.
        while let Some(&v) = merged.get(&a) {
            a = v;
        }
        while let Some(&v) = merged.get(&b) {
            b = v;
        }
        if a == b {
            continue;
        }
        let mut adjacent = [BTreeSet::new(), BTreeSet::new()];
        let mut links = [BTreeSet::new(), BTreeSet::new()];
        let mut opposite = Vec::new();
        for face in faces.iter() {
            for (i, v) in [a, b].into_iter().enumerate() {
                if let Some(at) = face.iter().position(|&n| n == v) {
                    let (x, y) = (face[(at + 1) % 3], face[(at + 2) % 3]);
                    adjacent[i].extend([x, y]);
                    links[i].insert((x.min(y), x.max(y)));
                }
            }
            if face.contains(&a) && face.contains(&b) {
                opposite.push(*face.iter().find(|&&v| v != a && v != b).ok_or(DEGENERATE)?);
            }
        }
        opposite.sort_unstable();
        if opposite.len() != 2
            || opposite[0] == opposite[1]
            || !links[0].is_disjoint(&links[1])
            || !adjacent[0].intersection(&adjacent[1]).eq(opposite.iter())
        {
            return Err(DEGENERATE.into());
        }
        merged.insert(b, a);
        faces.retain_mut(|face| {
            if face.contains(&a) && face.contains(&b) {
                return false;
            }
            for v in face {
                if *v == b {
                    *v = a;
                }
            }
            true
        });
    }
    split_collinear(vertices, faces)?;
    write_mesh(vertices, faces)
}

fn split_collinear(vertices: &[Vertex], faces: &mut [[usize; 3]]) -> Result<(), String> {
    // Three distinct vertices can round onto one line. Split the face
    // across the long edge at the middle vertex, preserving its exact area.
    let mut splits = 0;
    for i in 0..faces.len() {
        let [p, q, r] = faces[i].map(|v| vertices[v]);
        if normal(p, q, r).is_ok() {
            continue;
        }
        splits += 1;
        if splits > 128 {
            return Err(DEGENERATE.into());
        }
        let [u, v, w] = faces[i];
        let [a, m, b] = [[u, v, w], [v, w, u], [w, u, v]]
            .into_iter()
            .find(|&[a, m, b]| {
                let (a, m, b) = (vertices[a], vertices[m], vertices[b]);
                m != a
                    && m != b
                    && (0..3).all(|k| (a[k].min(b[k])..=a[k].max(b[k])).contains(&m[k]))
            })
            .ok_or(DEGENERATE)?;
        let mut neighbors = faces.iter().enumerate().filter_map(|(j, t)| {
            let k = t.iter().position(|&v| v == a)?;
            (t[(k + 1) % 3] == b).then_some((j, t[(k + 2) % 3]))
        });
        let (j, d) = neighbors.next().ok_or(DEGENERATE)?;
        if neighbors.next().is_some() || faces.iter().any(|t| t.contains(&d) && t.contains(&m)) {
            return Err(DEGENERATE.into());
        }
        normal(vertices[a], vertices[m], vertices[d])?;
        normal(vertices[m], vertices[b], vertices[d])?;
        faces[i] = [a, m, d];
        faces[j] = [m, b, d];
    }
    Ok(())
}

#[cfg(test)]
mod quantization {
    use super::*;
    #[test]
    fn exact_edge_contraction_preserves_closed_shells() {
        let p = [
            [0., 0., 0.],
            [1., 0., 0.],
            [0., 1., 0.],
            [0., 0., 1.],
            [0., 0., 0.],
        ];
        let mut split = vec![
            [0, 2, 4],
            [4, 2, 1],
            [0, 4, 3],
            [4, 1, 3],
            [0, 3, 2],
            [1, 2, 3],
        ];
        let bytes = write_quantized(&p, &mut split).unwrap();
        assert_eq!(bytes.len(), 84 + 4 * 50);
        // Identical coordinates on an independent body stay independent.
        let mut q = p.to_vec();
        q.extend(p);
        let mut both = split.clone();
        both.extend(split.iter().map(|f| f.map(|i| i + p.len())));
        assert_eq!(write_quantized(&q, &mut both).unwrap().len(), 84 + 8 * 50);
        // A second collapse can remove an edge still waiting in the queue.
        let mut cluster = p.to_vec();
        cluster.push(p[0]);
        let mut patch = vec![
            [0, 4, 2],
            [0, 2, 1],
            [0, 1, 3],
            [0, 3, 5],
            [1, 2, 3],
            [5, 3, 2],
            [5, 2, 4],
            [4, 0, 5],
        ];
        let bytes = write_quantized(&cluster, &mut patch).unwrap();
        assert_eq!(bytes.len(), 84 + 4 * 50);
        // The offset is lost only when the fifth point becomes binary32.
        let mut rounded = p.map(|[x, y, z]| [x, y + 1., z]);
        rounded[4] = [0.5, 1. + 1e-8, 0.];
        let rounded = rounded.map(|pt| pt.map(|x| x as f32 as f64));
        let mut sliver = vec![
            [0, 2, 4],
            [4, 2, 1],
            [0, 4, 1],
            [0, 1, 3],
            [1, 2, 3],
            [2, 0, 3],
        ];
        assert_eq!(write_mesh(&rounded, &sliver).unwrap_err(), DEGENERATE);
        let bytes = write_quantized(&rounded, &mut sliver).unwrap();
        assert_eq!(bytes.len(), 84 + 6 * 50);
        // A collapsed tetrahedron has no representable interior.
        let mut flat = p;
        flat[1] = flat[0];
        assert!(write_quantized(&flat, &mut split).is_err());
    }
}
