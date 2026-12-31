//! Imported stock stays within the same file and geometry limits as native parts.
mod repair;

use super::{Args, Diagnostic, Expr, Geometry, Part, Result, Transform, Vec3, mesh, vector};
use crate::{Warning, WarningCode};
use base64::{Engine, engine::general_purpose::STANDARD};
use springrep::edit::{Affine, affine};

const MAX_TRIANGLES: usize = 100_000;
fn invalid() -> Diagnostic {
    Diagnostic::new("expected a finite, closed STL mesh")
}
fn binary(bytes: &[u8]) -> Option<&[u8]> {
    let n = u32::from_le_bytes(bytes.get(80..84)?.try_into().ok()?) as usize;
    (n > 0 && n <= MAX_TRIANGLES && bytes.len() == 84 + 50 * n).then(|| &bytes[84..])
}
fn vertices(data: &[u8]) -> Result<Vec<Vec3>> {
    if let Some(records) = binary(data) {
        let number = |v: &[u8]| f32::from_le_bytes(v[..4].try_into().unwrap()) as f64;
        return Ok(records
            .as_chunks::<50>()
            .0
            .iter()
            .flat_map(|rec| rec[12..48].as_chunks::<12>().0.iter())
            .map(|v| Vec3::new(number(v), number(&v[4..]), number(&v[8..])))
            .collect());
    }
    let s = std::str::from_utf8(data).map_err(|_| invalid())?.trim();
    // Some exported projects store a binary STL as a single base64 string.
    if !s.starts_with("solid ") && !s.starts_with("solid\n") && !s.starts_with("solid\r") {
        let bytes = STANDARD.decode(s).map_err(|_| invalid())?;
        binary(&bytes).ok_or_else(invalid)?;
        return vertices(&bytes);
    }
    let mut lines = s.lines();
    lines.next();
    let mut points = Vec::new();
    let mut words = lines.flat_map(str::split_ascii_whitespace);
    loop {
        let word = words.next().ok_or_else(invalid)?;
        if word == "endsolid" {
            let header = s.lines().next().unwrap().split_ascii_whitespace().skip(1);
            let rest: Vec<_> = words.collect();
            if !rest.is_empty() && !header.eq(rest) {
                return Err(invalid());
            }
            break;
        }
        if word != "facet" || words.next() != Some("normal") || points.len() >= MAX_TRIANGLES * 3 {
            return Err(invalid());
        }
        let num = |w: Option<&str>| {
            w.and_then(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .ok_or_else(invalid)
        };
        for _ in 0..3 {
            num(words.next())?;
        }
        if words.next() != Some("outer") || words.next() != Some("loop") {
            return Err(invalid());
        }
        for _ in 0..3 {
            if words.next() != Some("vertex") {
                return Err(invalid());
            }
            points.push(Vec3::new(
                num(words.next())?,
                num(words.next())?,
                num(words.next())?,
            ))
        }
        if words.next() != Some("endloop") || words.next() != Some("endfacet") {
            return Err(invalid());
        }
    }
    Ok(points)
}
impl Geometry {
    pub(in crate::mechanics::compiler) fn stl_stock(
        data: &[u8],
        file: &str,
        warnings: &mut Vec<Warning>,
    ) -> Result<Self> {
        let points = vertices(data)?;
        if points.is_empty()
            || points
                .iter()
                .any(|p| !p.norm().is_finite() || p.norm() > 1e6)
        {
            return Err(invalid());
        }
        let tris = (0..points.len() as u32)
            .step_by(3)
            .map(|i| [i, i + 1, i + 2])
            .collect::<Vec<_>>();
        let body = match mesh::solid(&points, &tris) {
            Ok(body) => body,
            Err(err @ springrep::Error::InvalidResult(_)) => {
                let repaired = repair::local(&points).ok_or(err)?;
                warnings.push(Warning::new(WarningCode::MeshRepair, format!(
                    "Repaired STL self-intersections in '{file}' by moving {} vertices. Maximum displacement {:.6} mm, signed volume change {:+.3e}%. Verify the fit.",
                    repaired.count, repaired.shift, repaired.volume_percent
                )));
                repaired.body
            }
            Err(err) => return Err(err.into()),
        };
        let g = Self {
            body: body.into(),
            ..Self::default()
        };
        g.measure()?;
        Ok(g)
    }
}
impl Part {
    pub(in crate::mechanics::compiler) fn import_stock(
        &mut self,
        id: &str,
        mut g: Geometry,
        a: &Args,
    ) -> Result<()> {
        if g.sampled() {
            return self.import_sample(g, a);
        }
        let cut = a.opt("import").is_some();
        if cut {
            // A cutter's origin is given in its own coordinates. Bring that
            // frame to the workpiece origin without changing the shared source.
            if let Some(origin) = a.opt("origin") {
                let placement = match origin {
                    Expr::List(_) => Transform::translation(-vector(origin, false)?),
                    _ => self.plane(origin)?.to_transform().inverse(),
                };
                std::sync::Arc::make_mut(&mut g.body).transform(&placement);
            }
        } else if let Some(scale) = a.opt("scale") {
            let factors = vector(scale, true)?;
            let [x, y, z] = factors.to_array();
            if x <= 0. || y <= 0. || z <= 0. {
                return Err(Diagnostic::new("expected positive scale factors"));
            }
            let o = match a.opt("origin") {
                None => Vec3::ZERO,
                Some(e @ Expr::List(_)) => vector(e, false)?,
                Some(e) => self.plane(e)?.origin,
            };
            let map = Affine {
                m: [[x, 0., 0.], [0., y, 0.], [0., 0., z]],
                t: Vec3::new((1. - x) * o.x, (1. - y) * o.y, (1. - z) * o.z),
            };
            g.body = affine(&g.body, &map)?.into();
        } else if a.opt("origin").is_some() {
            return Err(Diagnostic::new("origin requires scale"));
        }
        self.import(id, g, cut)
    }
}
