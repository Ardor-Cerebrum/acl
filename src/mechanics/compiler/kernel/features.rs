use super::{
    Args, Brep, Details, Diagnostic, Expr, Feature, Geometry, Part, Plane, Result, Sketch, Vec3,
    axes, extremum, measure, paths, profile, vector,
};
use springrep::{
    blend, boolean, distance, loft, pick, primitive, sweep,
    topo::{EdgeId, FaceId},
};
use std::f64::consts::TAU;

fn stack(parts: Vec<Brep>) -> Result<Brep> {
    let mut out = Brep::new();
    for b in parts {
        out.append(&b);
    }
    if out.solid_ids().next().is_none() {
        return Err(Diagnostic::new("empty feature"));
    }
    Ok(out)
}
fn caps(p: Plane, h: f64) -> Result<(Plane, Plane)> {
    let z = p.z * h.signum();
    Ok((
        Plane::new(p.origin, -z, p.x)?,
        Plane::new(p.origin + p.z * h, z, p.x)?,
    ))
}
impl Part {
    pub(in crate::mechanics::compiler) fn import(&mut self, id: &str, g: Geometry) -> Result<()> {
        self.apply(id, g.body, false, None)
    }
    fn apply(
        &mut self,
        id: &str,
        shape: Brep,
        remove: bool,
        tool: Option<(Sketch, f64, bool)>,
    ) -> Result<()> {
        let bounds = measure::bbox(&shape);
        let caps = tool
            .as_ref()
            .map(|(s, h, _)| caps(s.plane, *h))
            .transpose()?;
        let new = if remove {
            boolean::difference(self.body()?, &shape)?
        } else if let Some(body) = &self.solid {
            boolean::union(body, &shape)?
        } else {
            shape
        };
        if new.solid_ids().next().is_none() {
            return Err(Diagnostic::new(format!("'{id}' removed the entire part")));
        }
        self.solid = Some(new);
        self.features
            .insert(id.into(), Feature { bounds, caps, tool });
        Ok(())
    }
    fn through_depth(&self, p: Plane) -> Result<f64> {
        let b = measure::bbox(self.body()?);
        let depth = extremum(&b, -p.z) + p.origin.dot(p.z);
        if depth <= 0. {
            return Err(Diagnostic::new("cut points away from part"));
        }
        Ok(depth + 1.)
    }
    fn get_sketch(&self, e: &Expr) -> Result<&Sketch> {
        let name = e.name()?;
        self.sketches
            .get(name)
            .ok_or_else(|| Diagnostic::new(format!("unknown sketch '{name}'")))
    }
    fn linear(&mut self, id: &str, s: Sketch, h: f64, cut: bool) -> Result<()> {
        let shapes = s
            .profiles
            .iter()
            .map(|p| sweep::extrude(p, &s.plane, h, id))
            .collect::<springrep::Result<Vec<_>>>()?;
        self.apply(id, stack(shapes)?, cut, Some((s, h, cut)))
    }
    pub(in crate::mechanics::compiler) fn feature(
        &mut self,
        id: &str,
        k: &str,
        a: &Args,
        d: &mut Details,
    ) -> Result<()> {
        match k {
            "cut" if a.opt("axis").is_some() => self.revolve(id, a, true),
            "extrude" | "cut" => {
                let remove = k == "cut";
                a.validate(
                    if remove { 1..=1 } else { 2..=2 },
                    if remove {
                        &["depth", "both", "along", "from"]
                    } else {
                        &["down", "both"]
                    },
                )?;
                let mut sketch = self.get_sketch(&a.pos[0])?.clone();
                if let Some(path) = a.opt("along") {
                    a.validate(1..=1, &["along"])?;
                    let shape = paths::screw(id, &sketch, path)?;
                    return self.apply(id, shape, true, None);
                }
                if remove && a.opt("depth").is_none() {
                    a.validate(1..=1, &[])?;
                    // Through cuts cross both sides of a sketch, even when the
                    // plane lies inside the workpiece. Include a 1 mm runout.
                    let b = measure::bbox(self.body()?);
                    let normal = sketch.plane.z;
                    let high = extremum(&b, normal) + 1.;
                    let low = -extremum(&b, -normal) - 1.;
                    sketch.plane = sketch
                        .plane
                        .translated(normal * (high - sketch.plane.origin.dot(normal)));
                    return self.linear(id, sketch, low - high, true);
                }
                if let Some(offset) = a.opt("from") {
                    a.validate(1..=1, &["depth", "from"])?;
                    sketch.plane = sketch.plane.translated(sketch.plane.z * -offset.mm()?);
                }
                let mut h = if remove {
                    -a.get("depth")?.positive()?
                } else {
                    a.pos[1].positive()?
                };
                if a.flag("both")? {
                    if a.flag("down")? {
                        return Err(Diagnostic::new("both and down conflict"));
                    }
                    sketch.plane = sketch.plane.translated(sketch.plane.z * (-h * 0.5));
                } else if a.flag("down")? {
                    h = -h
                }
                self.linear(id, sketch, h, remove)
            }
            "revolve" => self.revolve(id, a, false),
            "loft" => {
                a.validate(1..=1, &["ruled"])?;
                let mut sections = Vec::new();
                for e in a.pos[0].list()? {
                    let s = self.get_sketch(e)?;
                    let [p] = s.profiles.as_slice() else {
                        return Err(Diagnostic::new(
                            "loft requires a single profile per section",
                        ));
                    };
                    sections.push(loft::Section::new(p.clone(), s.plane));
                }
                self.apply(
                    id,
                    loft::loft(&sections, a.flag("ruled")?, id)?,
                    false,
                    None,
                )
            }
            "mirror" => {
                a.validate(1..=1, &["across"])?;
                let (mut s, h, cut) = self
                    .features
                    .get(a.pos[0].name()?)
                    .and_then(|f| f.tool.clone())
                    .ok_or_else(|| Diagnostic::new("expected a linear feature"))?;
                let n = axes(a.get("across")?.name()?, 0.)?.z;
                let flip = |v: Vec3| v - n * (2. * v.dot(n));
                s.plane = Plane::new(flip(s.plane.origin), -flip(s.plane.z), flip(s.plane.x))?;
                self.linear(id, s, -h, cut)
            }
            "hole" => self.hole(id, a, d),
            "chamfer" | "fillet" => {
                a.validate(2..=2, &[])?;
                let (name, selectors) = a.pos[0].call()?;
                if name != "edges" {
                    return Err(Diagnostic::new("expected edges()"));
                }
                let edges = self.select(selectors)?;
                let distance = a.pos[1].positive()?;
                let body = self.body()?;
                self.solid = Some(if k == "chamfer" {
                    blend::chamfer_edges(body, &edges, distance, id)?
                } else {
                    blend::fillet_edges(body, &edges, distance, id)?
                });
                Ok(())
            }
            "tube" => self.apply(id, paths::tube(id, a, &mut d.warnings)?, false, None),
            "thread" => {
                let tool = paths::thread(id, a, &self.features, &mut d.warnings)?;
                self.apply(id, tool, true, None)
            }
            _ => Err(Diagnostic::new(format!(
                "unsupported solid operation '{k}'"
            ))),
        }
    }

    fn revolve(&mut self, id: &str, a: &Args, remove: bool) -> Result<()> {
        a.validate(1..=1, &["axis", "at", "angle"])?;
        let s = self.get_sketch(&a.pos[0])?;
        let f = s.plane;
        let (dir, perp) = match a.get("axis")?.name()? {
            "x" => (f.x, f.y),
            "y" => (-f.y, f.x),
            _ => return Err(Diagnostic::new("expected x or y axis")),
        };
        let origin = f.origin + perp * a.length("at", 0.)?;
        let angle = a.opt("angle").map(Expr::angle).transpose()?.unwrap_or(TAU);
        let parts = s
            .profiles
            .iter()
            .map(|p| sweep::revolve(p, &f, origin, dir, angle, id))
            .collect::<springrep::Result<Vec<_>>>()?;
        self.apply(id, stack(parts)?, remove, None)
    }
    fn hole(&mut self, id: &str, a: &Args, d: &mut Details) -> Result<()> {
        a.validate(
            1..=1,
            &[
                "at",
                "d",
                "depth",
                "thread",
                "counterbore_d",
                "counterbore_depth",
                "countersink_d",
            ],
        )?;
        let f = self.plane(&a.pos[0])?;
        let points = profile::locations(a.get("at")?)?;
        let diameter = match (a.opt("thread"), a.opt("d")) {
            (None, Some(d)) => d.positive()?,
            (Some(t), None) => {
                let spec = t.text()?;
                let drill = match spec {
                    "M2" => 1.6,
                    "M2.5" => 2.05,
                    "M3" => 2.5,
                    "M4" => 3.3,
                    "M5" => 4.2,
                    "M6" => 5.,
                    "M8" => 6.8,
                    "M10" => 8.5,
                    _ => return Err(Diagnostic::new("unsupported thread designation")),
                };
                d.metadata["threads"][id] = serde_json::json!(spec);
                d.warnings.push(
                    "Tapped holes use pilot diameters. Thread flanks are not modelled.".into(),
                );
                drill
            }
            _ => return Err(Diagnostic::new("hole requires a diameter or thread")),
        };
        let h = match a.opt("depth") {
            Some(h) => h.positive()?,
            None => self.through_depth(f)?,
        };
        let seat = match (
            a.opt("counterbore_d"),
            a.opt("counterbore_depth"),
            a.opt("countersink_d"),
        ) {
            (Some(d), Some(depth), None) => Some((d.positive()?, depth.positive()?, false)),
            (None, None, Some(d)) => Some((d.positive()?, (d.positive()? - diameter) * 0.5, true)),
            (None, None, None) => None,
            _ => return Err(Diagnostic::new("invalid recess arguments")),
        };
        if seat.is_some_and(|(d, depth, _)| d <= diameter || depth >= h) {
            return Err(Diagnostic::new("invalid recess depth or diameter"));
        }
        for (i, p) in points.iter().enumerate() {
            for q in &points[..i] {
                if p.dist(*q) <= diameter {
                    return Err(Diagnostic::new("overlapping pilot holes"));
                }
                if seat.is_some_and(|(d, _, _)| p.dist(*q) < d) {
                    d.warnings.push("Intersecting head recesses cut sequentially. Check fastener head clearance.".into())
                }
            }
        }
        let mut tools = Vec::new();
        for &p in &points {
            let axis = Plane::new(f.at(p.x, p.y), -f.z, f.x)?;
            let mut tool = primitive::cylinder(&axis, diameter / 2., h, id)?;
            if let Some((width, depth, cone)) = seat {
                let head = if cone {
                    primitive::cone(&axis, width / 2., diameter / 2., depth, id)?
                } else {
                    primitive::cylinder(&axis, width / 2., depth, id)?
                };
                tool = boolean::union(&tool, &head)?;
            }
            tools.push(tool);
        }
        if seat.is_none() {
            self.apply(id, stack(tools)?, true, None)
        } else {
            for b in tools {
                self.apply(id, b, true, None)?
            }
            Ok(())
        }
    }
    fn selected(&self, b: &Brep, f: FaceId, e: &Expr) -> Result<bool> {
        if let Expr::Binary(op, a, c) = e
            && op == "+"
        {
            return Ok(self.selected(b, f, a)? || self.selected(b, f, c)?);
        }
        let s = e.name()?;
        let (id, selector) = s.split_once('.').unwrap_or((s, ""));
        let face = b.face(f);
        if !self.features.contains_key(id) {
            return Err(Diagnostic::new(format!("unknown feature '{id}'")));
        }
        if !face.names.iter().any(|n| n.feature == id) {
            return Ok(false);
        }
        Ok(match selector {
            "" => true,
            "walls" | "sides" => face
                .names
                .iter()
                .any(|n| n.feature == id && !matches!(n.face.as_str(), "start" | "end")),
            "start" | "end" => face
                .names
                .iter()
                .any(|n| n.feature == id && n.face == selector),
            _ => {
                let target = axes(selector, 0.)?.z;
                let bounds = measure::face_bbox(b, f);
                let h = extremum(&self.features[id].bounds, target);
                (extremum(&bounds, target) - h).abs() < 1e-6
                    && (extremum(&bounds, -target) + h).abs() < 1e-6
            }
        })
    }
    fn select(&self, a: &Args) -> Result<Vec<EdgeId>> {
        a.validate(0..=3, &["near"])?;
        let b = self.body()?;
        let mut selected = Vec::new();
        let mut terms = &a.pos[..];
        let convex = if terms
            .last()
            .is_some_and(|e| matches!(e,Expr::Name(n) if n=="convex"))
        {
            terms = &terms[..terms.len() - 1];
            Some(pick::convex_edges(b)?)
        } else {
            None
        };
        if terms.len() > 2 || (terms.is_empty() && a.opt("near").is_none() && convex.is_none()) {
            return Err(Diagnostic::new("invalid edge selector"));
        }
        for ed in b.edge_ids() {
            if b.edge(ed).is_degenerate() || convex.as_ref().is_some_and(|c| !c.contains(&ed)) {
                continue;
            }
            let [u, v] = b.edge_uses(ed) else { continue };
            let (l, r) = (b.coedge_face(*u), b.coedge_face(*v));
            let on = |f, i| self.selected(b, f, &terms[i]);
            let ok = match terms.len() {
                0 => true,
                1 => on(l, 0)? != on(r, 0)?,
                _ => (on(l, 0)? && on(r, 1)?) || (on(l, 1)? && on(r, 0)?),
            };
            if ok {
                selected.push(ed)
            }
        }
        if selected.is_empty() {
            return Err(Diagnostic::new("no matching edges"));
        }
        if let Some(near) = a.opt("near") {
            let p = vector(near, false)?;
            let mut best = f64::INFINITY;
            let mut chosen = selected[0];
            for e in selected {
                let s = distance::Selection::edge(e);
                let d = distance::Nearest::of(b, &s)?.to(p)?.distance;
                if d < best {
                    best = d;
                    chosen = e
                }
            }
            return Ok(vec![chosen]);
        }
        Ok(selected)
    }

    pub(in crate::mechanics::compiler) fn check(&self, e: &Expr, d: &mut Details) -> Result<()> {
        let Expr::Binary(op, l, r) = e else {
            return Err(Diagnostic::new("expected a numeric design check"));
        };
        let (a, u) = l.number()?;
        let b = r.value(u)?;
        let passed = match op.as_str() {
            "<" => a < b,
            "<=" => a <= b,
            ">" => a > b,
            ">=" => a >= b,
            _ => return Err(Diagnostic::new("unknown comparison")),
        };
        if !passed {
            return Err(Diagnostic::new(format!(
                "design check failed: {a} {op} {b}"
            )));
        }
        d.checks.push(serde_json::json!({"kind":"comparison","passed":true,"measured":a,"limit":b,"unit":format!("{u:?}"),"name":op}));
        Ok(())
    }
}
