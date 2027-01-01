use super::{
    Args, Brep, Details, Diagnostic, Expr, Feature, Geometry, Part, Plane, Result, Sketch, Vec3,
    axes, extremum, measure, paths, profile, threads, vector,
};
use crate::{Warning, WarningCode};
use springrep::{
    boolean, distance, loft, primitive, sweep,
    topo::{EdgeId, FaceId, FaceName},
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
fn no_removal(id: &str) -> Warning {
    Warning::new(
        WarningCode::NoMaterialRemoved,
        format!("'{id}' removes no material. Check its position and direction"),
    )
}
pub(super) fn caps(p: Plane, h: f64) -> Result<(Plane, Plane)> {
    // Look at each cap from outside. A reversed vertical face keeps
    // world up, so horizontal coordinates flip. The underside of an
    // XY sketch keeps X, and its local Y points the other way.
    let cap = |origin, normal: Vec3| {
        let reverse = normal.dot(p.z) < 0. && p.y.z.abs() > 1. - 1e-9;
        Plane::new(origin, normal, if reverse { -p.x } else { p.x })
    };
    let z = p.z * h.signum();
    Ok((cap(p.origin, -z)?, cap(p.origin + p.z * h, z)?))
}
impl Part {
    pub(super) fn import(&mut self, id: &str, g: Geometry, cut: bool) -> Result<()> {
        self.revolution = None;
        // Imported names belong to another document. Bind surviving faces to the
        // local import before a boolean can mix them with same-named local features.
        let mut stock = std::sync::Arc::unwrap_or_clone(g.body);
        stock.rename_faces(|name| [FaceName::new(id, &name.face)]);
        let unnamed: Vec<_> = stock
            .face_ids()
            .filter(|&f| stock.face(f).names.is_empty())
            .collect();
        for face in unnamed {
            stock.set_face_names(face, [FaceName::new(id, "surface")].into());
        }
        self.apply(id, stock, cut, None)
    }
    pub(super) fn apply(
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
        if let Some(stock) = self.sampled.take() {
            self.sampled = Some(stock.apply(&shape, remove)?);
        } else {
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
            if remove && self.cut_warning.is_none() {
                self.check_removal(id, &new)?;
            }
            self.solid = Some(new);
        }
        self.features
            .insert(id.into(), Feature { bounds, caps, tool });
        Ok(())
    }
    fn check_removal(&mut self, id: &str, new: &Brep) -> Result<()> {
        let old = self.body()?;
        // A new wall or a change in solid count usually settles this cheaply.
        // Mirrored cutters can retain the source feature's names.
        if new.solid_ids().count() != old.solid_ids().count()
            || new
                .face_ids()
                .any(|f| new.face(f).names.iter().any(|n| n.feature == id))
        {
            return Ok(());
        }
        let before = measure::volume(old);
        if before - measure::volume(new) <= before.abs() * 32. * f64::EPSILON {
            self.cut_warning = Some(no_removal(id));
        }
        Ok(())
    }
    fn loft(&self, id: &str, sketches: &Expr, ruled: bool) -> Result<Brep> {
        let mut sections = Vec::new();
        for e in sketches.list()? {
            let s = self.get_sketch(e)?;
            let [p] = s.profiles.as_slice() else {
                return Err(Diagnostic::new(
                    "loft requires a single profile per section",
                ));
            };
            sections.push(loft::Section::new(p.clone(), s.plane));
        }
        Ok(loft::loft(&sections, ruled, id)?)
    }
    fn cut_group(&self, e: &Expr) -> Option<Brep> {
        if let Expr::Binary(op, a, b) = e
            && op == "+"
        {
            let mut tool = self.cut_group(a)?;
            tool.append(&self.cut_group(b)?);
            Some(tool)
        } else {
            self.cuts.get(e.name().ok()?).cloned()
        }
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
        self.sketches.get(name).ok_or_else(|| {
            Diagnostic::new(format!("unknown sketch '{name}'")).choices(self.sketches.keys())
        })
    }
    fn extruded(id: &str, s: &Sketch, h: f64) -> Result<Brep> {
        let shapes = s
            .profiles
            .iter()
            .map(|p| sweep::extrude(p, &s.plane, h, id))
            .collect::<springrep::Result<Vec<_>>>()?;
        stack(shapes)
    }
    fn linear(&mut self, id: &str, s: Sketch, h: f64, cut: bool) -> Result<()> {
        self.apply(id, Self::extruded(id, &s, h)?, cut, Some((s, h, cut)))
    }
    fn spin(&mut self, id: &str, a: &Args) -> Result<()> {
        // The original feature is already in the body and counts as copy zero.
        let rotations = self.rotations(a)?.skip(1);
        let (s, h, cut) = self
            .features
            .get(a.pos[0].name()?)
            .and_then(|f| f.tool.as_ref())
            .ok_or_else(|| Diagnostic::new("spin expects an extrusion or a linear cut"))?;
        let source = Self::extruded(id, s, *h)?;
        if source.face_ids().count() * rotations.len() > 16384 {
            return Err(Diagnostic::new("too many pattern faces"));
        }
        let mut copies = rotations.map(|t| {
            let mut copy = source.clone();
            copy.transform(&t);
            copy
        });
        let first = copies
            .next()
            .ok_or_else(|| Diagnostic::new("spin needs at least two instances"))?;
        let pattern = copies.try_fold(first, |body, next| boolean::union(&body, &next))?;
        self.apply(id, pattern, *cut, None)
    }
    pub(in crate::mechanics::compiler) fn feature(
        &mut self,
        id: &str,
        k: &str,
        a: &Args,
        d: &mut Details,
        operation: (usize, usize),
    ) -> Result<()> {
        let result = self.apply_feature(id, k, a, d, operation);
        if result.is_ok() {
            self.history.push(id.to_owned())
        }
        result
    }
    fn trim(&mut self, id: &str, plane: Plane, positive: bool, require_split: bool) -> Result<()> {
        if !require_split && let Some(stock) = self.sampled.take() {
            self.sampled = Some(stock.trim(plane, positive)?);
            return Ok(());
        }
        let (above, below) = boolean::split(self.body()?, plane.origin, plane.z)?;
        if require_split
            && (above.solid_ids().next().is_none() || below.solid_ids().next().is_none())
        {
            return Err(Diagnostic::new("split plane must pass through the solid"));
        }
        let (mut kept, removed) = if positive {
            (above, below)
        } else {
            (below, above)
        };
        if kept.solid_ids().next().is_none() {
            return Err(Diagnostic::new("plane cut removed the entire part"));
        }
        if removed.solid_ids().next().is_none() {
            self.cut_warning = Some(no_removal(id));
        }
        kept.rename_faces(|n| {
            let mut f = n.clone();
            if f.feature == "half" && !self.features.contains_key("half") {
                f.feature = id.to_owned()
            }
            [f]
        });
        self.features.insert(
            id.into(),
            Feature {
                bounds: measure::bbox(&kept),
                caps: None,
                tool: None,
            },
        );
        self.solid = Some(kept);
        Ok(())
    }
    fn apply_feature(
        &mut self,
        id: &str,
        k: &str,
        a: &Args,
        d: &mut Details,
        operation: (usize, usize),
    ) -> Result<()> {
        match k {
            "sculpt" => self.sculpt(a, d),
            "split" => {
                a.validate(0..=0, &["by", "half"])?;
                let positive = match a.get("half")?.scalar()? {
                    0. => false,
                    1. => true,
                    _ => return Err(Diagnostic::new("expected half 0 or 1")),
                };
                self.trim(id, self.plane(a.get("by")?)?, positive, true)
            }
            "cut" if a.opt("below").is_some() => {
                a.validate(0..=0, &["below"])?;
                self.trim(id, self.plane(a.get("below")?)?, true, false)
            }
            "cut" if a.opt("above").is_some() => {
                a.validate(0..=0, &["above"])?;
                self.trim(id, self.plane(a.get("above")?)?, false, false)
            }
            "skin" => self.apply(
                id,
                super::surface::skin(id, a, false, &mut d.diagnostics)?,
                false,
                None,
            ),
            "cut" if a.opt("sew").is_some() => {
                a.validate(0..=0, &["sew"])?;
                let tool = super::surface::sewn_tool(id, a.get("sew")?)?;
                d.diagnostics.push(Warning::new(
                    WarningCode::GridInterpolation,
                    "Ruled cutter uses interpolated sample rails with planar ends.",
                ));
                self.apply(id, tool, true, None)
            }
            "cut" if a.opt("skin").is_some() => self.apply(
                id,
                super::surface::skin(id, a, true, &mut d.diagnostics)?,
                true,
                None,
            ),
            "cut" if a.opt("surface").is_some() => {
                let (tool, quadratic) = self.surface_tool(id, a)?;
                if !quadratic {
                    d.diagnostics.push(Warning::new(
                        WarningCode::GridInterpolation,
                        "Surface cut uses a tensor-product interpolant through the sampled grid.",
                    ));
                }
                self.apply(id, tool, true, None)
            }
            "cut" if a.opt("loft").is_some() => {
                a.validate(0..=0, &["loft", "ruled"])?;
                let tool = self.loft(id, a.get("loft")?, a.flag("ruled")?)?;
                self.cuts.insert(id.into(), tool.clone());
                self.apply(id, tool, true, None)
            }
            "cut" if a.pos.is_empty() && a.opt("along").is_some() => {
                self.apply(id, paths::tube(id, a, &mut d.diagnostics)?, true, None)
            }
            "cut" if a.flag("outside")? => {
                a.validate(1..=1, &["outside"])?;
                let mut s = self.get_sketch(&a.pos[0])?.clone();
                let b = measure::bbox(self.body()?);
                let high = extremum(&b, s.plane.z) + 1.;
                let low = -extremum(&b, -s.plane.z) - 1.;
                s.plane = s
                    .plane
                    .translated(s.plane.z * (low - s.plane.origin.dot(s.plane.z)));
                let tools = s
                    .profiles
                    .iter()
                    .map(|p| sweep::extrude(p, &s.plane, high - low, id))
                    .collect::<springrep::Result<Vec<_>>>()?;
                let tool = stack(tools)?;
                let trimmed = boolean::intersection(self.body()?, &tool)?;
                if self.history.len() == 1 && s.profiles.len() == 1 {
                    self.side_trim = Some((s, high - low, tool));
                }
                if trimmed.solid_ids().next().is_none() {
                    return Err(Diagnostic::new("outside cut removed entire part"));
                }
                self.check_removal(id, &trimmed)?;
                self.features.insert(
                    id.into(),
                    Feature {
                        bounds: measure::bbox(&trimmed),
                        tool: None,
                        caps: None,
                    },
                );
                self.solid = Some(trimmed);
                Ok(())
            }
            "cut" if a.opt("axis").is_some() => self.revolve(id, a, true),
            "extrude" | "cut" => {
                let remove = k == "cut";
                a.validate(
                    if remove { 1..=1 } else { 2..=2 },
                    if remove {
                        &["depth", "both", "along", "from", "outside"]
                    } else {
                        &["down", "both"]
                    },
                )?;
                let mut sketch = self.get_sketch(&a.pos[0])?.clone();
                if let Some(path) = a.opt("along") {
                    a.validate(1..=1, &["along"])?;
                    let shape = self.screw(id, &sketch, path)?;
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
                } else if self.plate.is_some() {
                    super::plate::dimension(&a.pos[1], "extrusion")?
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
                if let Some(plate) = &mut self.plate {
                    plate.defer_extrusion(id, sketch, h);
                    return Ok(());
                }
                self.linear(id, sketch, h, remove)
            }
            "flange" => self.flange(id, a, d),
            "unfold" => self.unfold(id, a),
            "revolve" => self.revolve(id, a, false),
            "spin" => self.spin(id, a),
            "loft" => {
                a.validate(1..=1, &["ruled"])?;
                self.apply(id, self.loft(id, &a.pos[0], a.flag("ruled")?)?, false, None)
            }
            "mirror" => {
                a.validate(1..=1, &["across"])?;
                fn names(e: &Expr, out: &mut Vec<String>) -> Result<()> {
                    if let Expr::Binary(op, l, r) = e
                        && op == "+"
                    {
                        names(l, out)?;
                        names(r, out)
                    } else {
                        out.push(e.name()?.to_string());
                        Ok(())
                    }
                }
                let mut refs = vec![];
                names(&a.pos[0], &mut refs)?;
                let add = if refs.len() > 1 && self.history == refs {
                    Some(self.body()?.clone())
                } else if refs.len() == 1 {
                    self.additions.get(&refs[0]).cloned()
                } else {
                    None
                };
                if let Some(mut stock) = add {
                    let v = axes(a.get("across")?.name()?, 0.)?.z;
                    stock.transform_similar(
                        [
                            [1. - 2. * v.x.abs(), 0., 0.],
                            [0., 1. - 2. * v.y.abs(), 0.],
                            [0., 0., 1. - 2. * v.z.abs()],
                        ],
                        Vec3::ZERO,
                    )?;
                    return self.apply(id, stock, false, None);
                }
                if let Some(mut tool) = self.cut_group(&a.pos[0]) {
                    let v = axes(a.get("across")?.name()?, 0.)?.z;
                    tool.transform_similar(
                        [
                            [1. - 2. * v.x.abs(), 0., 0.],
                            [0., 1. - 2. * v.y.abs(), 0.],
                            [0., 0., 1. - 2. * v.z.abs()],
                        ],
                        Vec3::ZERO,
                    )?;
                    self.cuts.insert(id.into(), tool.clone());
                    return self.apply(id, tool, true, None);
                }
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
                self.solid = Some(self.finish_edges(id, k, a, d)?);
                self.features.insert(
                    id.into(),
                    Feature {
                        bounds: measure::bbox(self.body()?),
                        caps: None,
                        tool: None,
                    },
                );
                Ok(())
            }
            "shell" => {
                let body = super::surface::checked(self.shell(id, a, d)?)?;
                self.features.insert(
                    id.into(),
                    Feature {
                        bounds: measure::bbox(&body),
                        caps: None,
                        tool: None,
                    },
                );
                self.solid = Some(body);
                Ok(())
            }
            "draft" => {
                self.solid = Some(self.draft(a)?);
                Ok(())
            }
            "tube" => {
                let shape = paths::tube(id, a, &mut d.diagnostics)?;
                self.additions.insert(id.into(), shape.clone());
                self.apply(id, shape, false, None)
            }
            "thread" => self.thread(id, a, d),
            _ => Err(
                Diagnostic::new(format!("unsupported solid operation '{k}'"))
                    .at_statement(operation.0, operation.1),
            ),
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
        if self.solid.is_none() && !remove && (angle - TAU).abs() < 1e-10 && parts.len() == 1 {
            self.revolution = Some(a.clone());
        }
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
                "modeled",
                "class",
                "runout",
                "hand",
                "counterbore_d",
                "counterbore_depth",
                "countersink_d",
                "countersink_angle",
            ],
        )?;
        if let Some(plate) = &mut self.plate {
            return plate.drill(id, a);
        }
        let f = self.plane(&a.pos[0])?;
        let at = a.get("at")?;
        let coords = at.list().ok();
        let points = if coords.is_some_and(|v| v.len() == 3 && matches!(v[0], Expr::Num(..))) {
            let local = f.to_local(vector(at, false)?);
            if local.z.abs() > 1e-6 {
                return Err(Diagnostic::new("drill point must be on the selected plane"));
            }
            vec![super::Vec2::new(local.x, local.y)]
        } else {
            profile::locations(at)?
        };
        if matches!(&a.pos[0],Expr::Call(k,_) if k.ends_with(".near")) {
            let face = self.face(&a.pos[0])?;
            for p in &points {
                self.check_drilling(face, f.at(p.x, p.y))?;
            }
        }
        let modeled = a.flag("modeled")?;
        let runout = a
            .opt("runout")
            .map(Expr::positive)
            .transpose()?
            .unwrap_or(0.);
        if runout > 0. && (!modeled || a.opt("depth").is_none()) {
            return Err(Diagnostic::new("runout requires a modeled blind thread"));
        }
        if !modeled && (a.opt("hand").is_some() || a.opt("class").is_some()) {
            return Err(Diagnostic::new("hand or class requires a modeled thread"));
        }
        let mut tap = None;
        let diameter = match (a.opt("thread"), a.opt("d")) {
            (None, Some(d)) if a.opt("modeled").is_none() => d.positive()?,
            (Some(t), None) => {
                let spec = t.text()?;
                let thread = threads::Metric::parse(spec)?;
                d.metadata["threads"][id] = serde_json::json!(spec);
                if modeled {
                    let sign = paths::hand(a)?;
                    let class = a.opt("class").map(Expr::text).transpose()?;
                    threads::tolerance(thread.major, thread.pitch, class, true)?;
                    tap = Some((thread, sign));
                    d.metadata["thread_geometry"][id] = serde_json::json!({
                        "class":class,"runout_mm":runout,"major_mm":thread.major, "minor_mm":thread.minor(), "pitch_mm":thread.pitch,
                        "hand":if sign > 0. { "right" } else { "left" }
                    });
                    if class.is_none() || (a.opt("depth").is_some() && runout == 0.) {
                        d.diagnostics.push(Warning::new(WarningCode::ThreadProfile, "Internal thread uses a basic 60 degree profile with unspecified class or abrupt runout."));
                    }
                    thread.minor()
                } else {
                    d.metadata["pilot_diameters_mm"][id] = serde_json::json!(thread.drill);
                    d.diagnostics.push(Warning::new(
                        WarningCode::ThreadPilot,
                        "Tapped holes use pilot diameters. Thread flanks are not modelled.",
                    ));
                    thread.drill
                }
            }
            _ => return Err(Diagnostic::new("hole requires a diameter or thread")),
        };
        let h = match a.opt("depth") {
            Some(h) => h.positive()?,
            None => self.through_depth(f)?,
        };
        if a.opt("countersink_angle").is_some() && a.opt("countersink_d").is_none() {
            return Err(Diagnostic::new("countersink_angle requires countersink_d"));
        }
        let seat = match (
            a.opt("counterbore_d"),
            a.opt("counterbore_depth"),
            a.opt("countersink_d"),
        ) {
            (Some(d), Some(depth), None) => Some((d.positive()?, depth.positive()?, false)),
            (None, None, Some(d)) => {
                let angle = a
                    .opt("countersink_angle")
                    .map(Expr::angle)
                    .transpose()?
                    .unwrap_or(std::f64::consts::FRAC_PI_2);
                if angle <= 0. || angle >= std::f64::consts::PI {
                    return Err(Diagnostic::new("invalid countersink angle"));
                }
                Some((
                    d.positive()?,
                    (d.positive()? - diameter) * 0.5 / (angle * 0.5).tan(),
                    true,
                ))
            }
            (None, None, None) => None,
            _ => return Err(Diagnostic::new("invalid recess arguments")),
        };
        if seat.is_some_and(|(d, depth, _)| d <= diameter || depth >= h) {
            return Err(Diagnostic::new("invalid recess depth or diameter"));
        }
        let mut spacing = f64::INFINITY;
        for (i, p) in points.iter().enumerate() {
            for q in &points[..i] {
                spacing = spacing.min(p.dist(*q));
            }
        }
        if let Some((thread, _)) = tap
            && (seat.is_some() || spacing <= thread.major)
        {
            return Err(Diagnostic::new(
                "modeled threads require separate holes without recesses",
            ));
        }
        if spacing <= diameter {
            // A later blind cut can enlarge the mouths of an existing pattern.
            // Keep rejecting intersections of the pilots themselves.
            let counterbore = seat.is_none()
                && a.opt("depth").is_some()
                && self.drills.iter().any(|(k, axes)| {
                    let (previous, depth) = self.pilot_sizes[k];
                    previous < diameter
                        && depth > h
                        && axes.len() == points.len()
                        && axes.iter().zip(&points).all(|(axis, p)| {
                            axis.origin.dist(f.at(p.x, p.y)) < 1e-7 && axis.z.dot(f.z) > 1. - 1e-9
                        })
                });
            if !counterbore {
                return Err(Diagnostic::new("overlapping pilot holes"));
            }
        }
        let mouth = seat.map_or(diameter, |(diameter, _, _)| diameter);
        if spacing < mouth {
            let overlap = mouth - spacing;
            d.metadata["recess_overlap_mm"][id] = serde_json::json!(overlap);
            d.diagnostics.push(Warning::new(WarningCode::HeadOverlap, format!(
                "{id}: head recesses overlap by up to {overlap:.4} mm. Check fastener head clearance."
            )));
        }
        self.pilot_sizes.insert(id.into(), (diameter, h));
        self.drills.insert(
            id.into(),
            points
                .iter()
                .map(|p| f.translated(f.at(p.x, p.y) - f.origin))
                .collect(),
        );
        let mut tools = Vec::new();
        let mut grooves = Vec::new();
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
            if let Some((thread, sign)) = tap {
                let depth = if a.opt("depth").is_none() {
                    h + thread.pitch
                } else {
                    h
                };
                grooves.push(thread.tap(id, &axis, depth, sign, runout)?);
                let extent =
                    extremum(&measure::bbox(self.body()?), axis.z) - axis.origin.dot(axis.z);
                self.threads.push(threads::Thread {
                    axis,
                    major: thread.major,
                    pitch: thread.pitch,
                    inside: true,
                    hand: sign,
                    allowance: 0.,
                    start: 0.,
                    end: extent.min(depth - if runout > 0. { runout } else { thread.pitch }),
                });
            }
            tools.push(tool);
        }
        // A batch can remove material even if one of its bores misses. A drill
        // that consumes a whole solid may leave no cylindrical wall to inspect.
        if tools.len() > 1
            && let Some(stock) = &self.solid
        {
            for (i, tool) in tools.iter().enumerate() {
                if boolean::intersection(stock, tool)?
                    .solid_ids()
                    .next()
                    .is_none()
                {
                    self.cut_warning = Some(no_removal(&format!("{id}[{i}]")));
                    break;
                }
            }
        }
        if seat.is_none() && spacing > diameter {
            self.apply(id, stack(tools)?, true, None)?;
            if !grooves.is_empty() {
                self.apply(id, stack(grooves)?, true, None)?;
            }
        } else {
            for b in tools {
                self.apply(id, b, true, None)?
            }
        }
        Ok(())
    }
    pub(super) fn selected(&self, b: &Brep, f: FaceId, e: &Expr) -> Result<bool> {
        if let Expr::Binary(op, a, c) = e
            && op == "+"
        {
            return Ok(self.selected(b, f, a)? || self.selected(b, f, c)?);
        }
        if let Expr::Call(name, args) = e
            && let Some(id) = name.strip_suffix(".side")
        {
            args.validate(1..=1, &[])?;
            let side = args.pos[0].name()?;
            let Some((s, _, _)) = self.features.get(id).and_then(|f| f.tool.as_ref()) else {
                return Err(Diagnostic::new("expected a linear feature"));
            };
            if !side.starts_with("edge[")
                || !s
                    .profiles
                    .iter()
                    .flat_map(|p| &p.loops)
                    .flat_map(|l| &l.segments)
                    .any(|seg| seg.names.contains(side))
            {
                return Err(Diagnostic::new("unknown polygon edge"));
            }
            return Ok(b
                .face(f)
                .names
                .iter()
                .any(|n| n.feature == id && n.face == side));
        }
        let s = e.name()?;
        let (id, selector) = s.split_once('.').unwrap_or((s, ""));
        let face = b.face(f);
        if !self.features.contains_key(id) {
            return Err(
                Diagnostic::new(format!("unknown feature '{id}'")).choices(self.features.keys())
            );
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
            "floor" if matches!(self.features[id].tool, Some((_, _, true))) => face
                .names
                .iter()
                .any(|n| n.feature == id && n.face == "end"),
            "start" | "end" | "inner" | "outer" | "surface" => face
                .names
                .iter()
                .any(|n| n.feature == id && n.face == selector),
            _ => {
                let target = axes(selector, 0.)
                    .map_err(|_| {
                        // A dimension can remove a face. Only offer selectors
                        // that still match a face of this feature on this body.
                        let names = [
                            "top", "bottom", "front", "back", "left", "right", "start", "end",
                            "sides", "inner", "outer", "surface",
                        ];
                        let choices =
                            names
                                .into_iter()
                                .map(|key| format!("{id}.{key}"))
                                .filter(|key| {
                                    let expr = Expr::Name(key.clone());
                                    b.face_ids()
                                        .any(|f| self.selected(b, f, &expr).unwrap_or(false))
                                });
                        Diagnostic::new(format!("unknown face selector '{s}'")).choices(choices)
                    })?
                    .z;
                let bounds = measure::face_bbox(b, f);
                let h = extremum(&self.features[id].bounds, target);
                (extremum(&bounds, target) - h).abs() < 1e-6
                    && (extremum(&bounds, -target) + h).abs() < 1e-6
            }
        })
    }
    pub(super) fn select(&self, a: &Args) -> Result<Vec<EdgeId>> {
        a.validate(0..=3, &["near"])?;
        let b = self.body()?;
        let mut selected = Vec::new();
        let mut terms = &a.pos[..];
        let convex = match terms.last() {
            Some(Expr::Name(n)) if n == "concave" || n == "convex" => {
                terms = &terms[..terms.len() - 1];
                Some(n == "convex")
            }
            _ => None,
        };
        if terms.len() > 2 || (terms.is_empty() && a.opt("near").is_none() && convex.is_none()) {
            return Err(Diagnostic::new("invalid edge selector"));
        }
        let circular = matches!(terms.get(1), Some(Expr::Name(n)) if n == "circular");
        for ed in b.edge_ids() {
            let edge = b.edge(ed);
            if edge.is_degenerate() {
                continue;
            }
            let [u, v] = b.edge_uses(ed) else { continue };
            let (l, r) = (b.coedge_face(*u), b.coedge_face(*v));
            if let Some(want_convex) = convex {
                let Some(curve) = edge.curve.as_ref() else {
                    continue;
                };
                let (pt, vel) = curve.d1((edge.range.0 + edge.range.1) * 0.5);
                let normal = |id| {
                    let face = b.face(id);
                    let uv = face.surface.project(pt);
                    let v = face.surface.normal(uv.x, uv.y);
                    if face.reversed { -v } else { v }
                };
                let Some(dir) = vel.unit() else { continue };
                let dir = if b.coedge(*u).reversed { -dir } else { dir };
                let turn = normal(l).cross(dir).dot(normal(r));
                if !turn.is_finite() || turn.abs() < 1e-7 || (turn < 0.) != want_convex {
                    continue;
                }
            }
            let on = |f, i| self.selected(b, f, &terms[i]);
            let ok = match terms.len() {
                0 => true,
                1 => on(l, 0)? != on(r, 0)?,
                _ if circular => {
                    matches!(edge.curve, Some(springrep::geom::Curve::Circle(_)))
                        && (on(l, 0)? || on(r, 0)?)
                }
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

    pub(in crate::mechanics::compiler) fn check(&self, e: &Expr) -> Result<serde_json::Value> {
        let Expr::Binary(op, l, r) = e else {
            return Err(Diagnostic::new("expected a numeric design check"));
        };
        let (a, u, kind) = if let Expr::Call(k, args) = l.as_ref()
            && k == "thickness"
        {
            args.validate(2..=2, &[])?;
            let body = self.body()?;
            let pick = |e| self.face(e).map(distance::Selection::face);
            let gap = distance::closest(body, &pick(&args.pos[0])?, body, &pick(&args.pos[1])?)?;
            (gap.distance, super::super::Unit::Length, "thickness")
        } else {
            let (a, u) = l.number()?;
            (a, u, "comparison")
        };
        super::super::compare(kind, op, (a, u), r)
    }
}
