//! ACL lettering. Regenerate the ASCII outlines with `cargo xtask font`.
//! Font copyright and redistribution terms in docs/notices/dejavu.txt.
use super::{Args, Diagnostic, Result, Vec2, point};
use crate::schema::mechanics as schema;
use springrep::profile::region::Region;
use std::{collections::BTreeMap, sync::OnceLock};

type Lettering = (f64, BTreeMap<String, (f64, Vec<Vec<[f64; 2]>>)>);
static BOLD: OnceLock<Lettering> = OnceLock::new();
static SANS: OnceLock<Lettering> = OnceLock::new();
pub(super) fn text(a: &Args) -> Result<Region> {
    a.validate_signature(&schema::TEXT)?;
    let text = a.pos[0].text()?;
    if text.len() > 256 || text.trim().is_empty() {
        return Err(Diagnostic::new("invalid lettering length"));
    }
    let (font, data) = match a.word("font", "bold")? {
        "bold" => (&BOLD, include_str!("lettering.json")),
        "sans" => (&SANS, include_str!("sans.json")),
        _ => return Err(Diagnostic::new("unknown font")),
    };
    let (cap, glyphs) = font.get_or_init(|| serde_json::from_str(data).expect("bundled font"));
    let scale = a.get("height")?.positive()? / cap;
    let at = a.opt("at").map(point).transpose()?.unwrap_or(Vec2::ZERO);
    let glyphs = text
        .chars()
        .map(|c| {
            glyphs
                .get(&c.to_string())
                .ok_or_else(|| Diagnostic::new(format!("unsupported character '{c}'")))
        })
        .collect::<Result<Vec<_>>>()?;
    let width = glyphs.iter().map(|g| g.0).sum::<f64>() * scale;
    let mut x = at.x
        - match a.word("align", "left")? {
            "left" => 0.,
            "center" => width / 2.,
            "right" => width,
            _ => return Err(Diagnostic::new("invalid alignment")),
        };
    let mut r = Region::default();
    for (advance, loops) in glyphs {
        for lp in loops {
            let points = lp
                .iter()
                .map(|[u, v]| Vec2::new(x + u * scale, at.y + v * scale))
                .collect::<Vec<_>>();
            let mut contour = Region::polygon(&points);
            // TrueType exteriors wind clockwise, counters anticlockwise.
            let area = points
                .iter()
                .zip(points.iter().cycle().skip(1))
                .map(|(p, q)| p.cross(*q))
                .sum::<f64>();
            if area > 0. {
                let segments = &mut contour.loops[0].segs;
                segments.reverse();
                for s in segments {
                    s.geom = s.geom.reversed()
                }
            }
            r.loops.extend(contour.loops);
        }
        x += advance * scale;
    }
    Ok(r)
}
