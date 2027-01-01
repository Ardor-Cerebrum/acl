//! Retain the original field through mask cuts. Plane trims and feature
//! booleans convert it to a mesh, which can only be exported as STL.
mod grid;
mod mask;
mod profile;
mod shape;
use super::{
    Aabb, Args, Brep, Details, Diagnostic, Expr, Geometry, Part, Plane, Result, Transform, Vec3,
    mesh, vector,
};
use crate::schema::mechanics as schema;
use crate::{
    Warning, WarningCode,
    language::eval::{self, Scope},
};
use boolmesh::prelude::{Manifold, OpType, compute_boolean};
use grid::{Grid, Lattice};
use mask::Mask;
pub(super) use profile::round_profile;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub(super) struct Field {
    source: Arc<Grid>,
    layout: Lattice,
    cuts: Vec<Vec<Mask>>,
}

impl Field {
    fn mesh(&self) -> Result<Manifold> {
        let (points, triangles) = self.source.extract(self.layout, &self.cuts)?;
        manifold(&points, &triangles)
    }
}

fn manifold(points: &[Vec3], faces: &[[usize; 3]]) -> Result<Manifold> {
    let coords = points.iter().flat_map(|p| p.to_array()).collect::<Vec<_>>();
    Manifold::new(&coords, faces.as_flattened()).map_err(Diagnostic::new)
}

pub(super) enum Stock {
    Field(Field),
    Imported(Arc<Surface>),
    Mesh(Box<Manifold>),
}

impl Stock {
    fn mesh(self) -> Result<Box<Manifold>> {
        match self {
            Self::Field(f) => f.mesh().map(Box::new),
            Self::Imported(s) => manifold(&s.points, &s.triangles).map(Box::new),
            Self::Mesh(m) => Ok(m),
        }
    }
    fn boolean(self, tool: &Brep, op: OpType) -> Result<Self> {
        let mesh = mesh::tessellate(tool, &mesh::MeshOptions::new(0.01, 0.08))?;
        let faces = mesh
            .triangles
            .iter()
            .map(|t| t.map(|n| n as usize))
            .collect::<Vec<_>>();
        let tool = manifold(&mesh.positions, &faces)?;
        let stock = self.mesh()?;
        let result = compute_boolean(&stock, &tool, op).map_err(Diagnostic::new)?;
        if result.nf == 0 || result.nf > 1_000_000 {
            return Err(Diagnostic::new("empty or excessive sculpt surface"));
        }
        Ok(Self::Mesh(Box::new(result)))
    }
    pub fn apply(self, tool: &Brep, cut: bool) -> Result<Self> {
        self.boolean(tool, if cut { OpType::Subtract } else { OpType::Add })
    }
    pub fn trim(self, plane: Plane, positive: bool) -> Result<Self> {
        let m = self.mesh()?;
        let mut span = 0.0_f64;
        let mut far = 0.0_f64;
        let mut near = f64::INFINITY;
        let axis = if positive { plane.z } else { -plane.z };
        for p in &m.ps {
            let d = Vec3::from_array(p.to_array()) - plane.origin;
            span = span.max(d.norm());
            near = near.min(d.dot(axis));
            far = far.max(d.dot(axis));
        }
        if near >= 0. {
            return Ok(Self::Mesh(m));
        }
        if far <= 0. {
            return Err(Diagnostic::new("plane cut removed the entire part"));
        }
        let side = 2. * span + 2.;
        let clip = springrep::sweep::extrude(
            &springrep::profile::Profile::rect(super::Vec2::new(0., 0.), side, side),
            &Plane::new(plane.origin, axis, plane.x)?,
            far + 1.,
            "trim",
        )?;
        Self::Mesh(m).boolean(&clip, OpType::Intersect)
    }
    pub fn finish(self) -> Result<Geometry> {
        let source = match &self {
            Self::Field(f) => Some(f.clone()),
            _ => None,
        };
        let m = self.mesh()?;
        let surface = Surface::new(&m, source)?;
        Ok(Geometry {
            samples: vec![Sample {
                surface: Arc::new(surface),
                pose: Transform::IDENTITY,
            }],
            leaves: vec![(String::new(), Transform::IDENTITY)],
            ..Geometry::default()
        })
    }
}

#[derive(Debug)]
pub(super) struct Surface {
    pub points: Vec<Vec3>,
    pub triangles: Vec<[usize; 3]>,
    pub volume: f64,
    pub solids: usize,
    source: Option<Field>,
}

impl Surface {
    fn new(m: &Manifold, source: Option<Field>) -> Result<Self> {
        if m.hs
            .iter()
            .any(|e| e.tail >= m.ps.len() || e.pair >= m.hs.len())
        {
            return Err(Diagnostic::new("open or invalid sculpt surface"));
        }
        let points: Vec<_> =
            m.ps.iter()
                .map(|v| Vec3::from_array(v.to_array()))
                .collect();
        let triangles: Vec<_> =
            m.hs.as_chunks::<3>()
                .0
                .iter()
                .map(|t| [t[0].tail, t[1].tail, t[2].tail])
                .collect();
        // Each outward connected shell contributes one body. Inward shells
        // enclose voids and contribute negative signed volume instead.
        let mut seen = vec![false; triangles.len()];
        let mut solids = 0;
        let mut volume = 0.;
        let mut stack = vec![];
        for seed in 0..triangles.len() {
            if seen[seed] {
                continue;
            }
            let origin = points[triangles[seed][0]];
            let mut sum = 0.;
            stack.push(seed);
            while let Some(i) = stack.pop() {
                if std::mem::replace(&mut seen[i], true) {
                    continue;
                }
                let [a, b, c] = triangles[i].map(|j| points[j] - origin);
                sum += a.dot(b.cross(c));
                for edge in &m.hs[3 * i..3 * i + 3] {
                    stack.push(edge.pair / 3);
                }
            }
            solids += usize::from(sum > 0.);
            volume += sum / 6.;
        }
        if volume <= 0. || !volume.is_finite() {
            return Err(Diagnostic::new("invalid sculpt volume"));
        }
        Ok(Self {
            points,
            triangles,
            source,
            volume,
            solids,
        })
    }
}

#[derive(Debug, Clone)]
pub(super) struct Sample {
    pub surface: Arc<Surface>,
    pub pose: Transform,
}

impl Sample {
    pub fn positions(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.surface.points.iter().map(|&p| self.pose.point(p))
    }
    pub fn faces(&self) -> impl Iterator<Item = [usize; 3]> + '_ {
        let t = self.pose;
        let reverse = t
            .vector(Vec3::X)
            .cross(t.vector(Vec3::Y))
            .dot(t.vector(Vec3::Z))
            < 0.;
        self.surface.triangles.iter().copied().map(move |mut f| {
            if reverse {
                f.swap(1, 2);
            }
            f
        })
    }
}

impl Part {
    pub(super) fn sculpt(&mut self, a: &Args, d: &mut Details) -> Result<()> {
        a.validate_signature(&schema::SCULPT)?;
        if self.solid.is_some() || self.sampled.is_some() {
            return Err(Diagnostic::new("sculpt must be the initial stock"));
        }
        let source =
            shape::Source::parse(self, a.pos[0].list()?, a.length("blend", 0.)?, &mut 512)?;
        let grid = Grid::sample(&source, a.length("detail", 1.)?)?;
        let layout = grid.layout;
        self.sampled = Some(Stock::Field(Field {
            source: Arc::new(grid),
            layout,
            cuts: vec![],
        }));
        d.diagnostics.push(Warning::new(
            WarningCode::SampledSurface,
            format!("Sculpt samples a field at {} mm. Check the mesh before use. STEP export is unavailable.", layout.step),
        ));
        Ok(())
    }
    pub(in crate::mechanics::compiler) fn field_cut(
        &mut self,
        a: &Args,
        scope: &Scope,
        budget: &mut usize,
        details: &mut Details,
    ) -> Result<()> {
        a.validate_signature(&schema::CUT_WHERE)?;
        let Some(Stock::Field(field)) = &mut self.sampled else {
            return Err(Diagnostic::new(
                "cut(where:) requires a sculpt field before mesh operations",
            ));
        };
        let exprs = a.get("where")?.list()?;
        if exprs.is_empty() || field.cuts.len() >= 32 {
            return Err(Diagnostic::new(
                "expected a non-empty field mask within the cut limit",
            ));
        }
        let limit = (*budget).min(512);
        let mut remaining = limit;
        let cut = exprs
            .iter()
            .map(|v| Mask::parse(v, scope, &mut remaining))
            .collect::<Result<Vec<_>>>()?;
        *budget -= limit - remaining;
        if let Some(e) = a.opt("detail") {
            let detail = eval::resolve(e, scope, budget)?.positive()?;
            let next = Lattice::new(field.layout.bounds, detail)?;
            if next.step > detail && next.step != field.layout.step {
                let pitch = next.step;
                details.diagnostics.push(Warning::new(
                    WarningCode::SampledSurface,
                    format!("Grid limit raised the cut spacing from {detail} mm to {pitch:.4} mm."),
                ));
            }
            field.layout = next;
        }
        field.cuts.push(cut);
        Ok(())
    }
    pub(super) fn import_sample(&mut self, g: Geometry, a: &Args) -> Result<()> {
        let [sample] = g.samples.as_slice() else {
            return Err(Diagnostic::new("expected one sampled part"));
        };
        if self.solid.is_some()
            || self.sampled.is_some()
            || !a.named.is_empty()
            || sample.pose != Transform::IDENTITY
        {
            return Err(Diagnostic::new(
                "sampled imports require untransformed initial stock",
            ));
        }
        let s = &sample.surface;
        self.sampled = Some(match &s.source {
            Some(f) => Stock::Field(f.clone()),
            None => Stock::Imported(s.clone()),
        });
        Ok(())
    }
}
