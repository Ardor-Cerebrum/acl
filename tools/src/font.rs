use crate::{Path, Result, ensure, fs};
use anyhow::Context;
use std::collections::BTreeMap;
use ttf_parser::{Face, OutlineBuilder};

// Keep the four steps per quadratic segment used by the committed outlines.
#[derive(Default)]
struct Pen {
    contours: Vec<Vec<[i32; 2]>>,
    last: [f32; 2],
    cubic: bool,
}
impl Pen {
    fn emit(&mut self, x: f32, y: f32) {
        self.contours
            .last_mut()
            .unwrap()
            .push([x, y].map(|p| p.round_ties_even() as i32));
    }
}
impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.contours.push(vec![]);
        self.line_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.emit(x, y);
        self.last = [x, y];
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        for i in 1..=4 {
            let t = i as f32 / 4.;
            let q =
                |u: f32, v: f32, w: f32| u * (1. - t).powi(2) + 2. * v * t * (1. - t) + w * t * t;
            self.emit(q(self.last[0], a, x), q(self.last[1], b, y));
        }
        self.last = [x, y];
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        self.cubic = true;
    }
    fn close(&mut self) {
        let points = self.contours.last_mut().unwrap();
        if points.first() == points.last() {
            points.pop();
        }
        // TrueType may contain isolated points with no printable outline.
        if points.len() < 2 {
            self.contours.pop();
        }
    }
}

pub fn run(dir: &Path, out: &Path) -> Result<()> {
    fs::create_dir_all(out)?;
    for (src, dest) in [
        ("DejaVuSans-Bold.ttf", "lettering.json"),
        ("DejaVuSans.ttf", "sans.json"),
    ] {
        let data = fs::read(dir.join(src))?;
        let face = Face::parse(&data, 0)?;
        let glyph = |c| face.glyph_index(c).with_context(|| format!("missing {c}"));
        let cap = face
            .glyph_bounding_box(glyph('H')?)
            .context("missing capital H")?
            .y_max;
        let mut chars = BTreeMap::new();
        for c in ' '..='~' {
            let id = glyph(c)?;
            let mut pen = Pen::default();
            face.outline_glyph(id, &mut pen);
            ensure!(!pen.cubic, "expected quadratic TrueType outlines");
            chars.insert(
                c,
                (
                    face.glyph_hor_advance(id).context("missing width")?,
                    pen.contours,
                ),
            );
        }
        let mut text = serde_json::to_string(&(cap, chars))?;
        text.push('\n');
        fs::write(out.join(dest), text)?;
    }
    Ok(())
}
