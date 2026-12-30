use crate::{Path, Result, digest, ensure, fs};
use anyhow::Context;
use base64::{Engine, engine::general_purpose::STANDARD};
use num_bigint::BigInt;
use serde::Deserialize;

fn point(bytes: &[u8]) -> [f32; 3] {
    std::array::from_fn(|i| f32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap()))
}

pub fn volume(path: &Path) -> Result<f64> {
    let bytes = fs::read(path)?;
    let count = u32::from_le_bytes(
        bytes
            .get(80..84)
            .context("missing STL header")?
            .try_into()?,
    ) as usize;
    let (faces, remainder) = bytes[84..].as_chunks::<50>();
    ensure!(
        count > 0 && faces.len() == count && remainder.is_empty(),
        "invalid binary STL length"
    );
    // Sum signed tetrahedra with compensation for nearly cancelling triangles.
    let (mut sum, mut correction) = (0.0, 0.0);
    for face in faces {
        let [x, y, z] = point(&face[12..]).map(f64::from);
        let [a, b, c] = point(&face[24..]).map(f64::from);
        let [i, j, k] = point(&face[36..]).map(f64::from);
        let delta =
            (x * (b * k - j * c) + y * (i * c - k * a) + z * (a * j - i * b)) / 6. - correction;
        let next = sum + delta;
        correction = (next - sum) - delta;
        sum = next;
    }
    ensure!(sum.is_finite() && sum > 0., "invalid signed STL volume");
    Ok(sum)
}

#[derive(Deserialize)]
struct Witness {
    path: String,
    sha256: String,
    #[serde(flatten)]
    test: Crossing,
}
#[derive(Copy, Clone, Deserialize)]
enum Crossing {
    #[serde(rename = "coplanar_crossing")]
    Coplanar {
        triangles: [usize; 2],
        edges: [usize; 2],
    },
    #[serde(rename = "strict_crossing")]
    Strict {
        face_triangle: usize,
        edge_triangle: usize,
        edge_index: usize,
    },
}
type P = [BigInt; 3];
fn sub(a: &P, b: &P) -> P {
    std::array::from_fn(|i| &a[i] - &b[i])
}
fn dot(a: &P, b: &P) -> BigInt {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn cross(a: &P, b: &P) -> P {
    std::array::from_fn(|i| {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        &a[j] * &b[k] - &a[k] * &b[j]
    })
}
fn triangle(bytes: &[u8], id: usize) -> Result<[P; 3]> {
    let offset = 84 + 50 * id + 12;
    let data = bytes.get(offset..offset + 36).context("missing triangle")?;
    // Every finite binary32 coordinate is an exact multiple of 2^-149.
    Ok(std::array::from_fn(|i| {
        point(&data[12 * i..]).map(|v| {
            let bits = v.to_bits();
            let exp = (bits >> 23) & 255;
            let mantissa = (bits & 0x7fffff) | if exp == 0 { 0 } else { 1 << 23 };
            let int = BigInt::from(mantissa) << exp.saturating_sub(1);
            if v.is_sign_negative() { -int } else { int }
        })
    }))
}

fn intersects(bytes: &[u8], case: Crossing) -> Result<bool> {
    let zero = BigInt::default();
    match case {
        Crossing::Coplanar {
            triangles: [a, b],
            edges: [i, j],
        } => {
            let (a, b) = (triangle(bytes, a)?, triangle(bytes, b)?);
            ensure!(a.iter().chain(&b).all(|v| v[2] == a[0][2]), "not coplanar");
            let (p, q, x, y) = (&a[i], &a[(i + 1) % 3], &b[j], &b[(j + 1) % 3]);
            let side = |a: &P, b: &P, c: &P| cross(&sub(b, a), &sub(c, a))[2].clone();
            Ok(side(p, q, x) * side(p, q, y) < zero && side(x, y, p) * side(x, y, q) < zero)
        }
        Crossing::Strict {
            face_triangle,
            edge_triangle,
            edge_index: i,
        } => {
            let [a, b, c] = triangle(bytes, face_triangle)?;
            let edge = triangle(bytes, edge_triangle)?;
            let (p, q) = (&edge[i], &edge[(i + 1) % 3]);
            let n = cross(&sub(&b, &a), &sub(&c, &a));
            let d = sub(q, p);
            let signs = [(&a, &b), (&b, &c), (&c, &a)]
                .map(|(x, y)| dot(&d, &cross(&sub(x, p), &sub(y, p))));
            Ok(dot(&n, &sub(p, &a)) * dot(&n, &sub(q, &a)) < zero
                && (signs.iter().all(|s| s > &zero) || signs.iter().all(|s| s < &zero)))
        }
    }
}

pub fn run(root: &Path) -> Result<()> {
    let tests: Vec<Witness> = serde_json::from_str(include_str!("../mesh-crossings.json"))?;
    for t in &tests {
        let data = fs::read(root.join(&t.path))?;
        ensure!(digest(&data) == t.sha256, "changed mesh: {}", t.path);
        ensure!(
            intersects(&STANDARD.decode(data.trim_ascii())?, t.test)?,
            "crossing missing: {}",
            t.path
        );
    }
    println!("{} input mesh crossings confirmed", tests.len());
    Ok(())
}
