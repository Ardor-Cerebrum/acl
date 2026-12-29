//! Sole bridge to the B-rep library. Neither the parser nor the assembly
//! solver knows about kernel handles, file formats or tessellation options.
mod features;
mod finish;
mod font;
mod import;
mod outlines;
mod paths;
mod profile;
mod sheet;
mod surface;
use super::{Args, Details, Diagnostic, Expr, Frame, Result};
use springrep::{
    math::{Aabb, Frame as Plane, Transform, Vec2, Vec3},
    measure, mesh, overlap, step,
    topo::Brep,
};
use std::collections::BTreeMap;

impl From<springrep::Error> for Diagnostic {
    fn from(e: springrep::Error) -> Self {
        Self::new(e)
    }
}
#[derive(Debug, Clone, Default)]
pub(super) struct Geometry {
    body: Brep,
    groups: Vec<(String, Brep)>,
}
pub(super) struct Placement(Transform);
impl Geometry {
    pub fn read(data: &[u8], feature: &str) -> Result<Self> {
        let input = step::read(data, feature)?;
        if !input.rejected.is_empty() {
            return Err(Diagnostic::new("incomplete STEP import"));
        }
        Ok(Self {
            body: input.brep,
            ..Self::default()
        })
    }
    pub fn measure(&self) -> Result<([f64; 3], f64, usize)> {
        let n = self.body.solid_ids().count();
        let b = measure::bbox(&self.body);
        let size = (b.max - b.min).to_array();
        let v = measure::volume(&self.body);
        if n == 0 || !v.is_finite() || v <= 0. || size.iter().any(|x| !x.is_finite() || *x <= 0.) {
            return Err(Diagnostic::new("invalid solid measurements"));
        }
        Ok((size, v, n))
    }
    pub fn step(&mut self, name: &str) -> Result<String> {
        if self.groups.is_empty() {
            return Ok(step::write(&self.body, name)?);
        }
        let parts = self
            .groups
            .iter()
            .map(|(id, b)| step::Part::new(id, b, None))
            .collect::<Vec<_>>();
        let instances = self
            .groups
            .iter()
            .enumerate()
            .map(|(i, (id, _))| step::Instance::new(id, i, Transform::IDENTITY))
            .collect::<Vec<_>>();
        let output = step::write_assembly(name, &parts, &instances)?;
        // The joined body is sufficient for meshing after STEP export.
        self.groups.clear();
        Ok(output)
    }
    pub fn stl(&self, size: [f64; 3]) -> std::result::Result<Vec<u8>, String> {
        let chord = (size.into_iter().fold(0., f64::max) / 5000.).clamp(0.0001, 0.05);
        // A valid face may have a sliver triangle that collapses on conversion
        // to STL floats. Retessellate more finely and validate the whole mesh.
        self.tessellate(chord, 0.08).or_else(|err| {
            if err == crate::mesh::DEGENERATE {
                self.tessellate(chord * 0.5, 0.04)
            } else {
                Err(err)
            }
        })
    }
    fn tessellate(&self, chord: f64, angle: f64) -> std::result::Result<Vec<u8>, String> {
        let m = mesh::tessellate(&self.body, &mesh::MeshOptions::new(chord, angle))
            .map_err(|e| e.to_string())?;
        if m.triangles.is_empty() || m.triangles.len() > 3_000_000 {
            return Err("empty or excessive tessellation".into());
        }
        let points = m
            .positions
            .iter()
            .map(|v| v.to_array().map(|n| (n as f32) as f64))
            .collect::<Vec<_>>();
        let faces = m
            .triangles
            .iter()
            .map(|t| t.map(|n| n as usize))
            .collect::<Vec<_>>();
        crate::mesh::write_mesh(&points, &faces)
    }
    pub fn placed(&self, t: &Placement) -> Self {
        let mut body = self.body.clone();
        body.transform(&t.0);
        Self {
            body,
            ..Self::default()
        }
    }
    pub fn assembly(placed: BTreeMap<String, Self>) -> Result<Self> {
        if placed.is_empty() {
            return Err(Diagnostic::new("empty assembly"));
        }
        let mut result = Self::default();
        for (name, g) in placed {
            result.body.append(&g.body);
            result.groups.push((name, g.body));
        }
        Ok(result)
    }
    pub fn clearance(&self, b: &Self) -> Result<f64> {
        Ok(match overlap::between(&self.body, &b.body)? {
            overlap::Meeting::Shared(_) | overlap::Meeting::Touching => 0.,
            overlap::Meeting::Apart(d) => d,
        })
    }
    pub fn collides(&self, b: &Self) -> Result<bool> {
        let a = overlap::Body::new(self.body.clone())?;
        let b = overlap::Body::new(b.body.clone())?;
        Ok(matches!(
            overlap::overlap(&a, &b, &Transform::IDENTITY)?,
            overlap::Overlap::Shared(_)
        ))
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
    ) -> Result<Placement> {
        let p = parent.plane()?;
        let f = Plane::new(
            p.origin + p.z * travel,
            if same { p.z } else { -p.z },
            p.radial(angle.to_radians()),
        )?;
        Ok(Placement(
            self.plane()?
                .to_transform()
                .inverse()
                .then(&f.to_transform()),
        ))
    }
    pub(super) fn local_offset(&self, e: &Expr) -> Result<Self> {
        let offset = Part::default().frame(e)?;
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
        _ => return Err(Diagnostic::new(format!("unknown plane '{id}'"))),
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
    pub frames: BTreeMap<String, Frame>,
    sketches: BTreeMap<String, Sketch>,
    cuts: BTreeMap<String, Brep>,
    additions: BTreeMap<String, Brep>,
    history: Vec<String>,
    revolution: Option<Args>,
    pilot_sizes: BTreeMap<String, (f64, f64)>,
    drills: BTreeMap<String, Vec<Plane>>,
    features: BTreeMap<String, Feature>,
    solid: Option<Brep>,
}
impl Part {
    // A cap keeps the sketch's coordinate labels when the drilling normal
    // is reversed. Mirror local Y once when constructing a right-handed frame.
    fn reverse_y(&self, e: &Expr) -> bool {
        let key = match e {
            Expr::Name(k) => k.as_str(),
            Expr::Call(k, _) => k.strip_suffix(".near").unwrap_or(""),
            _ => return false,
        };
        key.split_once('.').is_some_and(|(id, side)| {
            self.features
                .get(id)
                .and_then(|v| v.tool.as_ref())
                .is_some_and(|(_, h, _)| (side == "end" && *h < 0.) || (side == "start" && *h > 0.))
        })
    }
    fn plane(&self, e: &Expr) -> Result<Plane> {
        if let Expr::Name(id) = e {
            if let Some(f) = self.frames.get(id) {
                return f.plane();
            }
            if let Some((part, face)) = id.split_once('.') {
                let feature = self
                    .features
                    .get(part)
                    .ok_or_else(|| Diagnostic::new(format!("unknown feature '{part}'")))?;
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
        a.validate(1..=1, &["at", "x"])?;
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
            a.validate(0..=0, &["origin", "z", "x"])?;
            let z = vector(a.get("z")?, true)?;
            let x = if z.cross(Vec3::X).norm() < 1e-8 {
                Vec3::Y
            } else {
                Vec3::X
            };
            (vector(a.get("origin")?, false)?, z, x)
        } else {
            a.validate(1..=1, &["at", "x"])?;
            let f = self.plane(&a.pos[0])?;
            let at = a.opt("at").map(point).transpose()?.unwrap_or(Vec2::ZERO);
            (
                f.at(
                    at.x,
                    if self.reverse_y(&a.pos[0]) {
                        -at.y
                    } else {
                        at.y
                    },
                ),
                f.z,
                f.x,
            )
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
        warnings: &mut Vec<String>,
    ) -> Result<()> {
        let reverse = self.reverse_y(plane);
        let plane = self.plane(plane)?;
        let profiles = profile::sketch(items, warnings, reverse)?;
        self.sketches.insert(id.into(), Sketch { plane, profiles });
        Ok(())
    }
    fn body(&self) -> Result<&Brep> {
        self.solid
            .as_ref()
            .ok_or_else(|| Diagnostic::new("operation requires a solid"))
    }
    pub fn finish(self) -> Result<Geometry> {
        Ok(Geometry {
            body: self
                .solid
                .ok_or_else(|| Diagnostic::new("part has no solid"))?,
            groups: vec![],
        })
    }
}
