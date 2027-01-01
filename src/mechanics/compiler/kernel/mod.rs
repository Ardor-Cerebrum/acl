//! Sole bridge to the B-rep library. Neither the parser nor the assembly
//! solver knows about kernel handles, file formats or tessellation options.
mod contact;
mod features;
mod finish;
mod font;
mod import;
mod outlines;
mod paths;
mod plate;
pub(super) use plate::can_sweep_plate;
mod profile;
mod rim;
mod scene;
mod sculpt;
pub(super) use scene::FaceColors;
mod sheet;
mod surface;
mod threads;
use super::{Args, Details, Diagnostic, Expr, Frame, Result};
use crate::Warning;
use crate::schema::mechanics as schema;
use springrep::{
    math::{Aabb, Frame as Plane, Transform, Vec2, Vec3},
    measure, mesh, step,
    topo::Brep,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, OnceLock},
};

impl From<springrep::Error> for Diagnostic {
    fn from(e: springrep::Error) -> Self {
        Self::new(e)
    }
}
#[derive(Debug, Clone, Default)]
pub(super) struct Geometry {
    drilling: Option<plate::Drilling>,
    body: Arc<Brep>,
    samples: Vec<sculpt::Sample>,
    groups: Arc<BTreeMap<String, Self>>,
    joined: OnceLock<Arc<Brep>>,
    bounds: OnceLock<Aabb>,
    threads: Vec<threads::Thread>,
    leaves: Vec<(String, Transform)>,
}
pub(super) struct Placement(Transform);
impl Geometry {
    pub fn read(data: &[u8], feature: &str) -> Result<Self> {
        let input = step::read(data, feature)?;
        if !input.rejected.is_empty() {
            return Err(Diagnostic::new("incomplete STEP import"));
        }
        Ok(Self {
            body: input.brep.into(),
            ..Self::default()
        })
    }
    fn bodies(&self) -> impl Iterator<Item = &Self> {
        self.groups
            .is_empty()
            .then_some(self)
            .into_iter()
            .chain(self.groups.values())
    }
    /// A joint edit needs placements and measurements. Only build a compound
    /// when an export or geometric check asks for the entire component.
    fn brep(&self) -> &Brep {
        if self.groups.is_empty() {
            return &self.body;
        }
        self.joined.get_or_init(|| {
            let mut joined = Brep::new();
            self.for_each_part(&mut |part| {
                joined.append(&part.body);
            });
            Arc::new(joined)
        })
    }
    fn for_each_part(&self, visit: &mut impl FnMut(&Self)) {
        if self.groups.is_empty() {
            visit(self);
        } else {
            for group in self.groups.values() {
                group.for_each_part(visit);
            }
        }
    }
    pub fn sampled(&self) -> bool {
        !self.samples.is_empty()
    }
    fn bounds(&self) -> &Aabb {
        self.bounds.get_or_init(|| {
            if !self.groups.is_empty() {
                let mut bounds = Aabb::EMPTY;
                for group in self.groups.values() {
                    bounds.union(group.bounds());
                }
                return bounds;
            }
            let mut bounds = measure::bbox(&self.body);
            for sample in &self.samples {
                for p in sample.positions() {
                    bounds.add(p);
                }
            }
            bounds
        })
    }
    pub fn size(&self) -> Result<[f64; 3]> {
        let b = self.bounds();
        let size = (b.max - b.min).to_array();
        if size.iter().any(|x| !x.is_finite() || *x <= 0.) {
            return Err(Diagnostic::new("invalid solid measurements"));
        }
        Ok(size)
    }
    pub fn measure(&self) -> Result<([f64; 3], f64, usize)> {
        let mut volume = 0.;
        let mut solids = 0;
        self.for_each_part(&mut |part| {
            volume += measure::volume(&part.body);
            solids += part.body.solid_ids().count();
        });
        for sample in &self.samples {
            volume += sample.surface.volume;
            solids += sample.surface.solids;
        }
        if solids == 0 || !volume.is_finite() || volume <= 0. {
            return Err(Diagnostic::new("invalid solid measurements"));
        }
        Ok((self.size()?, volume, solids))
    }
    pub fn step(&self, name: &str) -> Result<String> {
        if self.sampled() {
            return Err(Diagnostic::export(
                "STEP export requires analytic solids. A sampled sculpt is available as STL or scene geometry.",
            ));
        }
        if self.groups.is_empty() {
            return step::write(&self.body, name).map_err(Diagnostic::export);
        }
        let parts = self
            .groups
            .iter()
            .map(|(id, group)| step::Part::new(id, group.brep(), None))
            .collect::<Vec<_>>();
        let instances = self
            .groups
            .keys()
            .enumerate()
            .map(|(i, id)| step::Instance::new(id, i, Transform::IDENTITY))
            .collect::<Vec<_>>();
        step::write_assembly(name, &parts, &instances).map_err(Diagnostic::export)
    }
    pub fn drilled_holes(&self) -> Option<usize> {
        self.drilling.as_ref().map(|plate| plate.holes)
    }

    pub fn stl(&self, size: [f64; 3]) -> std::result::Result<Vec<u8>, String> {
        let chord = (size.into_iter().fold(0., f64::max) / 5000.).clamp(0.0001, 0.05);
        if let Some(plate) = &self.drilling {
            // A binary32 coordinate can move by half a step on each axis.
            // Reserve that much of the error budget before tessellating.
            let rounding = size[..2]
                .iter()
                .map(|&span| {
                    let x = (span / 2.) as f32;
                    f64::from(x.next_up() - x) / 2.
                })
                .fold(0.0, f64::hypot);
            let remaining = plate.deflection - rounding;
            if remaining <= 0. {
                return Err(
                    "insufficient precision for the requested radius or wall in STL".into(),
                );
            }
            return self.tessellate(chord.min(remaining), plate::ANGLE);
        }
        // A valid face may have a sliver triangle that collapses on conversion
        // to STL floats. Retessellate more finely and validate the whole mesh.
        self.tessellate(chord, 0.08).or_else(|err| {
            if err == crate::mesh::DEGENERATE {
                self.tessellate(chord * 0.5, 0.04)
                    .map_err(|retry| format!("{err}. Finer tessellation failed: {retry}"))
            } else {
                Err(err)
            }
        })
    }
    fn tessellate(&self, chord: f64, angle: f64) -> std::result::Result<Vec<u8>, String> {
        let mut points = Vec::new();
        let mut faces = Vec::new();
        const LIMIT: usize = 3_000_000;
        // Count all components on overflow, but retain at most LIMIT triangles.
        let mut count = 0usize;
        let options = mesh::MeshOptions::new(chord, angle);
        for group in self.bodies() {
            for sample in &group.samples {
                count += sample.surface.triangles.len();
                if count > LIMIT {
                    continue;
                }
                let base = points.len();
                points.extend(
                    sample
                        .positions()
                        .map(|p| p.to_array().map(|n| n as f32 as f64)),
                );
                faces.extend(sample.faces().map(|f| f.map(|n| base + n)));
            }
            let body = group.brep();
            if body.solid_ids().next().is_none() {
                continue;
            }
            let m = mesh::tessellate(body, &options).map_err(|e| e.to_string())?;
            if m.triangles.is_empty() {
                return Err("empty tessellation".into());
            }
            count += m.triangles.len();
            if count > LIMIT {
                continue;
            }
            let base = points.len();
            points.extend(
                m.positions
                    .iter()
                    .map(|v| v.to_array().map(|n| (n as f32) as f64)),
            );
            faces.extend(m.triangles.iter().map(|t| t.map(|n| base + n as usize)));
        }
        if count > LIMIT {
            return Err(format!(
                "STL requires {count} triangles, exceeding the limit of {LIMIT}"
            ));
        }
        // A collapsed edge on a drilled profile can erase a specified corner
        // or thin wall. Refuse that loss even if the shell could stay closed.
        if self.drilling.is_some() {
            return crate::mesh::write_mesh(&points, &faces);
        }
        let mut stl = crate::mesh::write_quantized(&points, &mut faces)?;
        if self.sampled() {
            let label = b"ACL sampled surface (mm)";
            stl[..label.len()].copy_from_slice(label);
        }
        Ok(stl)
    }
    /// Reflect a private copy. Keep the two declared frame axes and derive
    /// the third from their cross product when solving a mate.
    pub fn reflect(
        &mut self,
        plane: &str,
        details: &mut Details,
        previous: Option<&Self>,
    ) -> Result<()> {
        let index = match plane {
            "yz" => 0,
            "xz" => 1,
            "xy" => 2,
            _ => return Err(Diagnostic::new("expected xy, xz or yz as mirror plane")),
        };
        let mut matrix = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        matrix[index][index] = -1.;
        let reflection = Transform {
            r: matrix,
            t: Vec3::ZERO,
        };
        *self = self.transformed(&reflection, true, previous)?;
        for frame in details
            .frames
            .values_mut()
            .chain(details.frame_sets.values_mut().flatten())
        {
            frame.origin_mm[index] *= -1.;
            frame.x[index] *= -1.;
            frame.z[index] *= -1.;
        }
        Ok(())
    }
    pub fn group(&self, id: &str) -> Option<&Self> {
        self.groups.get(id)
    }

    pub fn placed(&self, placement: Option<&Placement>, previous: Option<&Self>) -> Result<Self> {
        self.transformed(
            &placement.map_or(Transform::IDENTITY, |p| p.0),
            false,
            previous,
        )
    }
    fn transformed(&self, t: &Transform, mirror: bool, previous: Option<&Self>) -> Result<Self> {
        if *t == Transform::IDENTITY && previous.is_none() {
            return Ok(self.clone());
        }
        // The same path within a parameter revision always has the same source.
        // A changed group can still share all its stationary children.
        if let Some(previous) = previous
            && previous.leaves.len() == self.leaves.len()
            && self
                .leaves
                .iter()
                .zip(&previous.leaves)
                .all(|((name, local), (other, world))| name == other && local.then(t) == *world)
        {
            return Ok(previous.clone());
        }
        if !self.groups.is_empty() {
            let mut groups = BTreeMap::new();
            for (id, group) in self.groups.iter() {
                let cached = previous.and_then(|prev| prev.group(id));
                groups.insert(id.clone(), group.transformed(t, mirror, cached)?);
            }
            return Self::assembly(groups);
        }
        if *t == Transform::IDENTITY {
            return Ok(self.clone());
        }
        let mut leaves = self.leaves.clone();
        for (_, local) in &mut leaves {
            *local = local.then(t);
        }
        let mut body = Arc::clone(&self.body);
        if mirror {
            Arc::make_mut(&mut body).transform_similar(t.r, t.t)?;
        } else {
            Arc::make_mut(&mut body).transform(t);
        }
        let mut samples = self.samples.clone();
        for sample in &mut samples {
            sample.pose = sample.pose.then(t);
        }
        let mut threads = self.threads.clone();
        for thread in &mut threads {
            thread.axis = thread.axis.transformed(t);
            if mirror {
                let a = thread.axis;
                thread.axis = Plane::new(a.origin, a.z, a.x)?;
                thread.hand *= -1.;
            }
        }
        Ok(Self {
            body,
            samples,
            threads,
            leaves,
            ..Self::default()
        })
    }
    pub fn assembly(placed: BTreeMap<String, Self>) -> Result<Self> {
        if placed.is_empty() {
            return Err(Diagnostic::new("empty assembly"));
        }
        let mut result = Self::default();
        for (name, g) in &placed {
            for (path, transform) in &g.leaves {
                let path = if path.is_empty() {
                    name.clone()
                } else {
                    format!("{name}.{path}")
                };
                result.leaves.push((path, *transform));
            }
            result.threads.extend_from_slice(&g.threads);
            result.samples.extend_from_slice(&g.samples);
        }
        result.groups = Arc::new(placed);
        Ok(result)
    }
    pub fn reach(&self, axis: &Frame) -> f64 {
        let b = self.bounds();
        b.center().dist(Vec3::from_array(axis.origin_mm)) + (b.max - b.min).norm() * 0.5
    }
}

impl From<Plane> for Frame {
    fn from(f: Plane) -> Self {
        Self {
            origin_mm: f.origin.to_array(),
            x: f.x.to_array(),
            z: f.z.to_array(),
        }
    }
}
impl Frame {
    pub(super) fn world() -> Self {
        Plane::WORLD.into()
    }
    fn plane(&self) -> Result<Plane> {
        Ok(Plane::new(
            Vec3::from_array(self.origin_mm),
            Vec3::from_array(self.z),
            Vec3::from_array(self.x),
        )?)
    }
    pub(super) fn mate(
        &self,
        parent: &Frame,
        same: bool,
        travel: f64,
        angle: f64,
        [x, y]: [f64; 2],
    ) -> Result<Placement> {
        let p = parent.plane()?;
        let mut f = Plane::new(
            p.origin + p.z * travel,
            if same { p.z } else { -p.z },
            p.radial(angle.to_radians()),
        )?;
        // The two components describe one rotation in the parent's tangent plane.
        let tilt = x.hypot(y);
        if tilt > 0. {
            f = f.transformed(&Transform::rotation(
                f.origin,
                p.x * x + p.y * y,
                tilt.to_radians(),
            ));
        }
        Ok(Placement(
            self.plane()?
                .to_transform()
                .inverse()
                .then(&f.to_transform()),
        ))
    }
    pub(super) fn local_offset(&self, offset: &Frame) -> Result<Self> {
        offset.placed(&Placement(self.plane()?.to_transform()))
    }
    pub(super) fn placed(&self, t: &Placement) -> Result<Self> {
        Ok(self.plane()?.transformed(&t.0).into())
    }
}
fn point(e: &Expr) -> Result<Vec2> {
    let [x, y] = e.list()? else {
        return Err(Diagnostic::new("expected [x,y]"));
    };
    Ok(Vec2::new(x.mm()?, y.mm()?))
}
fn vector(e: &Expr, direction: bool) -> Result<Vec3> {
    let [x, y, z] = e.list()? else {
        return Err(Diagnostic::new("expected [x,y,z]"));
    };
    let f = |v: &Expr| if direction { v.scalar() } else { v.mm() };
    Ok(Vec3::new(f(x)?, f(y)?, f(z)?))
}
fn axes(id: &str, d: f64) -> Result<Plane> {
    let (n, x) = match id {
        "xy" | "top" => (Vec3::Z, Vec3::X),
        "bottom" => (-Vec3::Z, Vec3::X),
        "xz" | "front" => (-Vec3::Y, Vec3::X),
        "back" => (Vec3::Y, -Vec3::X),
        "yz" | "right" => (Vec3::X, Vec3::Y),
        "left" => (-Vec3::X, -Vec3::Y),
        _ => {
            return Err(Diagnostic::new(format!("unknown plane '{id}'")).choices([
                "xy", "yz", "xz", "top", "bottom", "front", "back", "left", "right",
            ]));
        }
    };
    Ok(Plane::new(n * d, n, x)?)
}
fn extremum(b: &Aabb, n: Vec3) -> f64 {
    let min = b.min.to_array();
    let max = b.max.to_array();
    n.to_array()
        .iter()
        .enumerate()
        .map(|(i, d)| d * if *d < 0. { min[i] } else { max[i] })
        .sum()
}
#[derive(Clone)]
struct Sketch {
    plane: Plane,
    profiles: Vec<springrep::profile::Profile>,
}
struct Feature {
    bounds: Aabb,
    caps: Option<(Plane, Plane)>,
    tool: Option<(Sketch, f64, bool)>,
}
#[derive(Default)]
pub(super) struct Part {
    pub(super) cut_warning: Option<Warning>,
    plate: Option<plate::Plate>,
    sampled: Option<sculpt::Stock>,
    pub frames: BTreeMap<String, Frame>,
    sketches: BTreeMap<String, Sketch>,
    cuts: BTreeMap<String, Brep>,
    additions: BTreeMap<String, Brep>,
    history: Vec<String>,
    revolution: Option<Args>,
    rounded_grid: Option<f64>,
    side_trim: Option<(Sketch, f64, Brep)>,
    lower_round: Option<f64>,
    bends: Vec<sheet::Bend>,
    blank: Option<Brep>,
    threads: Vec<threads::Thread>,
    stopped_at: Option<usize>,
    pilot_sizes: BTreeMap<String, (f64, f64)>,
    drills: BTreeMap<String, Vec<Plane>>,
    features: BTreeMap<String, Feature>,
    solid: Option<Brep>,
}
impl Part {
    fn rotation_axis(&self, about: &Expr) -> Result<Plane> {
        match about {
            Expr::Name(axis) if axis == "x" => axes("yz", 0.),
            Expr::Name(axis) if axis == "y" => axes("back", 0.),
            Expr::Name(axis) if axis == "z" => Ok(Plane::WORLD),
            _ => self.plane(about),
        }
    }
    fn rotations(&self, a: &Args) -> Result<impl ExactSizeIterator<Item = Transform> + use<>> {
        a.validate(1..=1, &["about", "count"])?;
        let axis = self.rotation_axis(a.get("about")?)?;
        let n = a.get("count")?.count()?;
        Ok((0..n).map(move |i| {
            Transform::rotation(
                axis.origin,
                axis.z,
                std::f64::consts::TAU * i as f64 / n as f64,
            )
        }))
    }
    pub fn spin_frames(&self, a: &Args) -> Result<Vec<Frame>> {
        let rotations = self.rotations(a)?;
        let source = self.plane(&a.pos[0])?;
        Ok(rotations.map(|t| source.transformed(&t).into()).collect())
    }
    fn plane(&self, e: &Expr) -> Result<Plane> {
        if let Expr::Name(id) = e {
            if let Some(f) = self.frames.get(id) {
                return f.plane();
            }
            if let Some((part, face)) = id.split_once('.') {
                if let Some(plate) = &self.plate {
                    return plate.cap(id);
                }
                let feature = self.features.get(part).ok_or_else(|| {
                    Diagnostic::new(format!("unknown feature '{part}'"))
                        .choices(self.features.keys())
                })?;
                if face == "floor"
                    && let Some((sketch, h, true)) = &feature.tool
                {
                    return Ok(sketch.plane.translated(sketch.plane.z * *h));
                }
                if matches!(face, "start" | "end") {
                    let (a, b) = feature
                        .caps
                        .ok_or_else(|| Diagnostic::new("feature has no cap"))?;
                    return Ok(if face == "start" { a } else { b });
                }
                let n = axes(face, 0.)?.z;
                return axes(face, extremum(&feature.bounds, n));
            }
            return axes(id, 0.);
        }
        let (name, a) = e.call()?;
        if let Some(base) = name.strip_suffix(".near") {
            let face = self.face(e)?;
            let reference = self.plane(&Expr::Name(base.into()))?;
            let p = vector(&a.pos[0], false)?;
            self.check_drilling(face, p)?;
            return Ok(
                reference.translated(reference.z * ((p - reference.origin).dot(reference.z)))
            );
        }
        if let Some(id) = name.strip_suffix(".side") {
            a.validate(1..=1, &[])?;
            let v = a.pos[0].name()?;
            let (outline, dir) = v
                .rsplit_once('.')
                .ok_or_else(|| Diagnostic::new("expected a profile side"))?;
            let Some((s, _, _)) = self.features.get(id).and_then(|f| f.tool.as_ref()) else {
                return Err(Diagnostic::new("expected a linear feature"));
            };
            if !s
                .profiles
                .iter()
                .flat_map(|p| &p.loops)
                .flat_map(|l| &l.segments)
                .any(|seg| seg.names.contains(outline))
            {
                return Err(Diagnostic::new("unknown profile side"));
            }
            let (n, x) = match dir {
                "left" => (-s.plane.x, -s.plane.y),
                "right" => (s.plane.x, s.plane.y),
                "bottom" => (-s.plane.y, s.plane.x),
                "top" => (s.plane.y, -s.plane.x),
                _ => return Err(Diagnostic::new("expected side direction")),
            };
            return Ok(Plane::new(
                n * extremum(&self.features[id].bounds, n),
                n,
                x,
            )?);
        }
        if name == "place" {
            return self.frame(e)?.plane();
        }
        a.validate(1..=1, &[])?;
        axes(name, a.pos[0].mm()?)
    }
    pub fn axes_for(&self, a: &Args) -> Result<Vec<Frame>> {
        a.validate_signature(&schema::AXIS)?;
        let centers = self
            .drills
            .get(a.pos[0].name()?)
            .ok_or_else(|| Diagnostic::new("unknown drilling feature"))?;
        let cap = self.plane(a.get("at")?)?;
        let x = a
            .opt("x")
            .map(|e| vector(e, true))
            .transpose()?
            .unwrap_or(cap.x);
        centers
            .iter()
            .map(|c| {
                let scale = c.z.dot(cap.z);
                if scale.abs() < 1. - 1e-7 {
                    return Err(Diagnostic::new("hole axis is not normal to face"));
                }
                let o = c.origin + c.z * ((cap.origin - c.origin).dot(cap.z) / scale);
                Ok(Plane::new(o, cap.z, x)?.into())
            })
            .collect()
    }
    pub fn frame(&self, e: &Expr) -> Result<Frame> {
        let (k, a) = e.call()?;
        if k != "place" {
            return Err(Diagnostic::new("expected place()"));
        }
        let (origin, normal, default_x) = if a.pos.is_empty() {
            a.validate_signature(&schema::PLACE_WORLD)?;
            let z = vector(a.get("z")?, true)?;
            let x = if z.cross(Vec3::X).norm() < 1e-8 {
                Vec3::Y
            } else {
                Vec3::X
            };
            (vector(a.get("origin")?, false)?, z, x)
        } else {
            a.validate_signature(&schema::PLACE_FACE)?;
            let f = self.plane(&a.pos[0])?;
            let at = a.opt("at").map(point).transpose()?.unwrap_or(Vec2::ZERO);
            (f.at(at.x, at.y), f.z, f.x)
        };
        let x = a
            .opt("x")
            .map(|e| vector(e, true))
            .transpose()?
            .unwrap_or(default_x);
        Ok(Plane::new(origin, normal, x)?.into())
    }
    pub fn sketch(
        &mut self,
        id: &str,
        plane: &Expr,
        items: Vec<(String, Expr)>,
        drill_profile: bool,
        warnings: &mut Vec<Warning>,
    ) -> Result<()> {
        let plane = self.plane(plane)?;
        if drill_profile {
            self.plate = Some(plate::Plate::from_outline(&items[0].1)?);
        }
        let profiles = profile::sketch(items, warnings, self.sampled.is_some())?;
        self.sketches.insert(id.into(), Sketch { plane, profiles });
        Ok(())
    }
    fn body(&self) -> Result<&Brep> {
        if self.sampled.is_some() {
            return Err(Diagnostic::new(
                "this operation requires an analytic solid, found a sampled surface",
            ));
        }
        self.solid
            .as_ref()
            .ok_or_else(|| Diagnostic::new("operation requires a solid"))
    }
    pub fn line_contact(&self) -> Option<(Vec<&str>, [f64; 3])> {
        let body = self.solid.as_ref()?;
        body.edge_ids().find_map(|id| {
            let uses = body.edge_uses(id);
            let edge = body.edge(id);
            let curve = edge.curve.as_ref().filter(|_| uses.len() > 2)?;
            let features: BTreeSet<_> = uses
                .iter()
                .flat_map(|&c| &body.face(body.coedge_face(c)).names)
                .map(|n| n.feature.as_str())
                .collect();
            let at = curve.eval((edge.range.0 + edge.range.1) * 0.5);
            Some((features.into_iter().collect(), at.to_array()))
        })
    }
    pub fn finish(self) -> Result<Geometry> {
        if let Some(s) = self.sampled {
            return s.finish();
        }
        if let Some(plate) = self.plate {
            return plate.finish();
        }
        Ok(Geometry {
            body: self
                .solid
                .ok_or_else(|| Diagnostic::new("part has no solid"))?
                .into(),
            threads: self.threads,
            leaves: vec![(String::new(), Transform::IDENTITY)],
            ..Geometry::default()
        })
    }
}
