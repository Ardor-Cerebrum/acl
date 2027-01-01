//! Resolve edits against the current solid. A witness picks a surviving face,
//! so geometry removed by an earlier operation cannot be selected again.
use super::{Args, Brep, Diagnostic, Expr, Part, Result, Vec3, vector};
use crate::schema::mechanics as schema;
use crate::{Warning, WarningCode};
use springrep::{
    blend, boolean, distance, edit, sweep,
    topo::{EdgeId, FaceId},
};
use std::collections::BTreeSet;

pub(super) fn distance_to(b: &Brep, f: FaceId, p: Vec3) -> Result<f64> {
    Ok(distance::Nearest::of(b, &distance::Selection::face(f))?
        .to(p)?
        .distance)
}
impl Part {
    pub(super) fn faces(&self, expr: &Expr) -> Result<BTreeSet<FaceId>> {
        let b = self.body()?;
        if let Expr::Binary(op, left, right) = expr
            && op == "+"
        {
            let mut ids = self.faces(left)?;
            ids.extend(self.faces(right)?);
            return Ok(ids);
        }
        if let Expr::Call(key, a) = expr
            && let Some(name) = key.strip_suffix(".near")
        {
            a.validate(1..=1, &[])?;
            let p = vector(&a.pos[0], false)?;
            let candidates = if let Some((owner, dir)) = name.split_once('.')
                && let Ok(axis) = super::axes(dir, 0.)
            {
                self.faces(&Expr::Name(owner.into()))?
                    .into_iter()
                    .filter(|&f| {
                        let face = b.face(f);
                        if let springrep::geom::Surface::Plane(pl) = &face.surface {
                            let n = if face.reversed {
                                -pl.frame.z
                            } else {
                                pl.frame.z
                            };
                            return n.dot(axis.z) > 1. - 1e-8;
                        }
                        false
                    })
                    .collect()
            } else {
                self.faces(&Expr::Name(name.to_string()))?
            };
            let mut matches = BTreeSet::new();
            for f in candidates {
                if distance_to(b, f, p)? < 1e-6 {
                    matches.insert(f);
                }
            }
            if matches.len() != 1 {
                return Err(Diagnostic::new("expected a point on one surviving face"));
            }
            return Ok(matches);
        }
        let mut ids = BTreeSet::new();
        for f in b.face_ids() {
            if self.selected(b, f, expr)? {
                ids.insert(f);
            }
        }
        if ids.is_empty() {
            return Err(Diagnostic::new("no matching faces"));
        }
        Ok(ids)
    }
    pub(super) fn face(&self, e: &Expr) -> Result<FaceId> {
        let mut ids = self.faces(e)?;
        if ids.len() != 1 {
            return Err(Diagnostic::new("expected exactly one face"));
        }
        Ok(ids.pop_first().unwrap())
    }
    pub(super) fn check_drilling(&self, f: FaceId, origin: Vec3) -> Result<()> {
        if distance_to(self.body()?, f, origin)? > 1e-6 {
            return Err(Diagnostic::new("drill centre is outside the selected face"));
        }
        Ok(())
    }
    fn edge_set(&self, e: &Expr) -> Result<Vec<EdgeId>> {
        if let Expr::Binary(op, l, r) = e
            && op == "+"
        {
            let mut edges = self.edge_set(l)?;
            edges.extend(self.edge_set(r)?);
            edges.sort_unstable();
            edges.dedup();
            return Ok(edges);
        }
        let ("edges", selectors) = e.call()? else {
            return Err(Diagnostic::new("expected edges()"));
        };
        self.select(selectors)
    }
    pub(super) fn finish_edges(
        &mut self,
        id: &str,
        kind: &str,
        a: &Args,
        details: &mut super::Details,
    ) -> Result<Brep> {
        if let Some(length) = a.opt("runout") {
            a.validate(2..=2, &["runout"])?;
            let edges = self.edge_set(&a.pos[0])?;
            let [edge] = edges.as_slice() else {
                return Err(Diagnostic::new("runout requires a single edge"));
            };
            return super::rim::fade(
                self.body()?,
                *edge,
                a.pos[1].positive()?,
                length.positive()?,
                kind == "fillet",
                id,
            );
        }
        if kind == "chamfer"
            && (a.opt("angle").is_some() || matches!(a.pos.get(1), Some(Expr::List(_))))
        {
            a.validate(2..=2, &["along", "angle"])?;
            let size = if let Some(angle) = a.opt("angle") {
                blend::ChamferSize::DistanceAngle {
                    distance: a.pos[1].positive()?,
                    angle: angle.angle()?,
                }
            } else {
                let [first, second] = a.pos[1].list()? else {
                    return Err(Diagnostic::new("expected two chamfer distances"));
                };
                blend::ChamferSize::Two(first.positive()?, second.positive()?)
            };
            let edges = self.edge_set(&a.pos[0])?;
            let face = self.face(a.get("along")?)?;
            return Ok(blend::chamfer_with(
                self.body()?,
                blend::Edges::OnFace(&edges, face),
                size,
                &Default::default(),
                id,
            )?);
        }
        if kind == "fillet" && matches!(a.pos.get(1), Some(Expr::List(_))) {
            a.validate(2..=2, &["from", "law"])?;
            let [first, second] = a.pos[1].list()? else {
                return Err(Diagnostic::new("expected two endpoint radii"));
            };
            let radius = blend::Radius::Variable {
                from: vector(a.get("from")?, false)?,
                r_from: first.positive()?,
                r_to: second.positive()?,
            };
            let law = match a.word("law", "smooth")? {
                "smooth" => blend::Law::Cubic,
                "linear" => blend::Law::Linear,
                _ => return Err(Diagnostic::new("expected smooth or linear fillet law")),
            };
            let edges = self.edge_set(&a.pos[0])?;
            return Ok(blend::fillet_with(
                self.body()?,
                blend::Edges::Ids(&edges),
                radius,
                &blend::FilletOptions::default().law(law),
                id,
            )?);
        }
        if kind == "fillet" && a.opt("continuity").is_some() {
            a.validate(2..=2, &["continuity", "center"])?;
            if a.get("continuity")?.name()? != "g2" {
                return Err(Diagnostic::new("expected continuity:g2"));
            }
            let edges = self.edge_set(&a.pos[0])?;
            return Ok(blend::fillet_g2(
                self.body()?,
                &edges,
                a.pos[1].positive()?,
                a.get("center")?.positive()?,
                id,
            )?);
        }
        a.validate(2..=2, &[])?;
        let body = self.body()?;
        let edges = self.edge_set(&a.pos[0])?;
        let distance = a.pos[1].positive()?;
        if kind == "chamfer" {
            let error = match blend::chamfer_edges(body, &edges, distance, id) {
                Ok(stock) => return Ok(stock),
                Err(error) => error,
            };
            if let Ok(stock) = super::rim::chamfer_rim(body, &edges, distance, id) {
                return Ok(stock);
            }
            if !matches!(error, springrep::Error::Unsupported(_))
                && !(matches!(error, springrep::Error::InvalidInput(_))
                    && self.stopped_at == Some(self.history.len()))
            {
                return Err(error.into());
            }
            let stock = super::rim::sectors(body, body.clone(), &edges, distance, false, id)
                .map_err(|_| error)?;
            details.diagnostics.push(Warning::new(WarningCode::ChamferEnds, format!("{id}: circular chamfers have square ends at the cylinder setback limits. Check the joints with adjacent blends.")));
            return Ok(stock);
        }

        let finished = match blend::fillet_edges(body, &edges, distance, id) {
            Ok(stock) => stock,
            Err(error @ (springrep::Error::Unsupported(_) | springrep::Error::InvalidInput(_))) => {
                if matches!(error, springrep::Error::Unsupported(_))
                    && let Ok((stock, stopped)) = self.trimmed_round(body, &edges, distance, id)
                {
                    if stopped {
                        details.diagnostics.push(Warning::new(WarningCode::RoundEnds, format!("{id}: vertical rounds stop 0.001 mm before the top transition. Check the square ends.")));
                    }
                    details.diagnostics.push(Warning::new(WarningCode::RoundIntersection, format!("{id}: intersected the rounded side profile, stock cap and ends. Inspect the transitions between rounds.")));
                    return Ok(stock);
                }
                let stock =
                    super::rim::stopped_round(body, &edges, distance, id).map_err(|_| error)?;
                self.stopped_at = Some(self.history.len() + 1);
                details.diagnostics.push(Warning::new(WarningCode::RoundEnds, format!("{id}: inside fillet stops at the support boundaries. Check the ends against adjacent rounds.")));
                return Ok(stock);
            }
            Err(error) => return Err(error.into()),
        };
        if let [base, _] = self.history.as_slice() {
            if self.grid_edges(body) == edges {
                self.rounded_grid = Some(distance);
            } else if self.side_trim.is_some() && super::rim::bottom(body, base) == edges {
                self.lower_round = Some(distance);
            }
        }
        Ok(finished)
    }
    pub(super) fn shell(&self, id: &str, a: &Args, details: &mut super::Details) -> Result<Brep> {
        a.validate_signature(&schema::SHELL)?;
        let open = a
            .opt("open")
            .map(|e| self.faces(e))
            .transpose()?
            .unwrap_or_default();
        let faces: Vec<_> = open.into_iter().collect();
        let wall = a.get("wall")?.positive()?;
        let body = self.body()?;
        let inward = super::surface::inward(a)?;
        if let Some(exceptions) = a.opt("except") {
            let sign = if inward { -1. } else { 1. };
            // A removed face stays on its original plane as a cap on the cutter.
            // The other surfaces retreat by the local wall thickness.
            let mut offsets = std::collections::HashMap::new();
            for entry in exceptions.list()? {
                let [target, thickness] = entry.list()? else {
                    return Err(Diagnostic::new(
                        "expected [face, thickness] in shell except",
                    ));
                };
                let thickness = thickness.positive()?;
                for f in self.faces(target)? {
                    if faces.contains(&f) || offsets.insert(f, sign * thickness).is_some() {
                        return Err(Diagnostic::new("duplicate or open face in shell except"));
                    }
                }
            }
            if !offsets.is_empty() {
                for face in body.face_ids().filter(|f| !faces.contains(f)) {
                    offsets.entry(face).or_insert(sign * wall);
                }
                let mut offset = edit::offset_faces(body, &offsets)?;
                let label = if inward { "inner" } else { "outer" };
                offset.rename_faces(|_| [springrep::topo::FaceName::new(id, label)]);
                return Ok(if inward {
                    boolean::difference(body, &offset)?
                } else {
                    boolean::difference(&offset, body)?
                });
            }
        }
        if !inward {
            return Ok(edit::shell(body, &faces, wall, edit::Wall::Outward, id)?);
        }
        if let [open] = faces.as_slice()
            && let Some(inner) = self.grid_cavity(id, *open, wall)?
        {
            let out = boolean::difference(body, &inner)?;
            details.diagnostics.push(Warning::new(WarningCode::OffsetThickness, "Rounded height-field shell uses a sampled inward normal offset. Check local wall thickness before manufacture."));
            return Ok(out);
        }
        match edit::shell(body, &faces, wall, edit::Wall::Inward, id) {
            Ok(stock) => Ok(stock),
            Err(err) => {
                let Some(turn) = self
                    .revolution
                    .as_ref()
                    .filter(|_| self.history.len() == 1 && faces.is_empty())
                else {
                    return Err(err.into());
                };
                let s = &self.sketches[turn.pos[0].name()?];
                let axis = turn.get("axis")?.name()?;
                let at = turn.length("at", 0.)?;
                let inside = super::profile::inner_meridian(&s.profiles[0], axis, at, wall)?;
                let f = s.plane;
                let (dir, radial) = if axis == "x" { (f.x, f.y) } else { (-f.y, f.x) };
                let tool = sweep::revolve(
                    &inside,
                    &f,
                    f.origin + radial * at,
                    dir,
                    std::f64::consts::TAU,
                    id,
                )?;
                Ok(boolean::difference(body, &tool)?)
            }
        }
    }
    pub(super) fn draft(&self, a: &Args) -> Result<Brep> {
        a.validate_signature(&schema::DRAFT)?;
        let angle = a.get("angle")?.angle()?;
        if !(1e-10..std::f64::consts::FRAC_PI_2).contains(&angle.abs()) {
            return Err(Diagnostic::new(
                "draft requires a nonzero angle below 90 degrees",
            ));
        }
        let plane = self.plane(a.get("from")?)?;
        let faces: Vec<_> = self.faces(&a.pos[0])?.into_iter().collect();
        Ok(edit::draft(self.body()?, &faces, &plane, angle)?)
    }
}
