//! Resolve edits against the current solid. A witness picks a surviving face,
//! so geometry removed by an earlier operation cannot be selected again.
use super::{Args, Brep, Diagnostic, Expr, Part, Result, Vec3, vector};
use springrep::{
    blend, boolean, distance, edit, sweep,
    topo::{EdgeId, FaceId},
};
use std::collections::BTreeSet;

fn distance_to(b: &Brep, f: FaceId, p: Vec3) -> Result<f64> {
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
    pub(super) fn finish_edges(&self, id: &str, kind: &str, a: &Args) -> Result<Brep> {
        let body = self.body()?;
        if kind == "chamfer"
            && let Expr::List(v) = &a.pos[1]
        {
            a.validate(2..=2, &["along"])?;
            let [first, second] = v.as_slice() else {
                return Err(Diagnostic::new("expected two chamfer distances"));
            };
            let edges = self.edge_set(&a.pos[0])?;
            let face = self.face(a.get("along")?)?;
            return Ok(blend::chamfer_with(
                body,
                blend::Edges::OnFace(&edges, face),
                blend::ChamferSize::Two(first.positive()?, second.positive()?),
                &Default::default(),
                id,
            )?);
        }
        a.validate(2..=2, &[])?;
        let edges = self.edge_set(&a.pos[0])?;
        let distance = a.pos[1].positive()?;
        Ok(if kind == "chamfer" {
            blend::chamfer_edges(body, &edges, distance, id)?
        } else {
            blend::fillet_edges(body, &edges, distance, id)?
        })
    }
    pub(super) fn shell(&self, id: &str, a: &Args) -> Result<Brep> {
        a.validate(0..=0, &["open", "wall"])?;
        let open = a
            .opt("open")
            .map(|e| self.faces(e))
            .transpose()?
            .unwrap_or_default();
        let faces: Vec<_> = open.into_iter().collect();
        let wall = a.get("wall")?.positive()?;
        let body = self.body()?;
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
        a.validate(1..=1, &["angle", "from"])?;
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
