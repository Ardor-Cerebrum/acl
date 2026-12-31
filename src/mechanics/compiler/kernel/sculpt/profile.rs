//! Round an entire sampled outline. A rolling disk can swallow a short
//! segment between adjacent corners, unlike independent edge fillets.
use super::{Diagnostic, Result};
use clipper2_rust::{EndType, JoinType, PathsD, PointD, inflate_paths_d, simplify_paths};
use springrep::{
    math::Vec2,
    profile::region::{Geom, Loop, Region, Seg},
};

pub(in crate::mechanics::compiler::kernel) fn round_profile(
    region: &Region,
    radius: f64,
) -> Result<Region> {
    const CHORD: f64 = 0.005;
    const MAX_SEGMENTS: usize = 16_384;
    let mut paths = PathsD::new();
    let mut remaining = MAX_SEGMENTS;
    for lp in &region.loops {
        let mut path = Vec::new();
        for seg in &lp.segs {
            let n = match seg.geom {
                Geom::Line { .. } => 1,
                Geom::Arc { r, sweep, .. } => {
                    let angle = 2. * (1. - (CHORD / r).min(0.25)).acos();
                    (sweep.abs() / angle).ceil().max(1.) as usize
                }
            };
            remaining = remaining
                .checked_sub(n)
                .ok_or_else(|| Diagnostic::new("too many rounded profile segments"))?;
            for i in 0..n {
                let p = seg.geom.at(i as f64 / n as f64);
                path.push(PointD::new(p.x, p.y));
            }
        }
        paths.push(path);
    }
    // Open then close with the same disk. Keep holes in the same winding
    // convention as the kernel when rebuilding the loops.
    for delta in [-radius, 2. * radius, -radius] {
        paths = inflate_paths_d(
            &paths,
            delta,
            JoinType::Round,
            EndType::Polygon,
            2.,
            6,
            CHORD,
        );
        if paths.is_empty() || paths.iter().map(Vec::len).sum::<usize>() > MAX_SEGMENTS {
            return Err(Diagnostic::new("empty or excessive rounded profile"));
        }
    }
    let mut result = Region::default();
    for path in simplify_paths(&paths, 0.001, true) {
        if path.len() < 3 {
            return Err(Diagnostic::new("degenerate rounded profile"));
        }
        let segs = path
            .iter()
            .zip(path.iter().cycle().skip(1))
            .map(|(p, q)| Seg {
                geom: Geom::Line {
                    a: Vec2::new(p.x, p.y),
                    b: Vec2::new(q.x, q.y),
                },
                names: Default::default(),
            })
            .collect();
        result.loops.push(Loop { segs });
    }
    Ok(result)
}
