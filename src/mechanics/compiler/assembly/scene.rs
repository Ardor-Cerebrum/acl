//! A renderer can keep one set of local meshes and apply successive world transforms.
use super::super::{Design, Details, Geometry, Result};
use super::Mechanism;
use crate::{Diagnostic, Warning};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, btree_map::Entry},
    sync::Arc,
};

/// Row-major matrix acting on a column [x, y, z, 1]. Translation is in millimetres.
pub type Transform = [[f64; 4]; 4];

/// A snapshot. The static assets are shared across poses of one parameter revision.
#[derive(Debug, Serialize)]
pub struct Scene {
    pub assets: Arc<Assets>,
    pub transforms: BTreeMap<String, Transform>,
    pub checks: Vec<Value>,
    pub diagnostics: Vec<Warning>,
}

/// Absolute replacements since a previous snapshot. Missing fields are unchanged.
#[derive(Debug, Serialize)]
pub struct Delta<'a> {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub transforms: BTreeMap<&'a str, &'a Transform>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<&'a [Value]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<&'a [Warning]>,
}

impl Scene {
    pub(in crate::mechanics::compiler) fn placed(
        assets: Arc<Assets>,
        geometry: &Geometry,
        details: &Details,
    ) -> Self {
        Self {
            assets,
            transforms: geometry.transforms(),
            checks: details.checks.clone(),
            diagnostics: details.diagnostics.clone(),
        }
    }

    /// Look up the local mesh of a picked instance. Face and edge indices are local to it.
    pub fn mesh(&self, path: &str) -> Option<&Mesh> {
        self.assets
            .geometries
            .get(&self.assets.instances.get(path)?.geometry)
            .map(Arc::as_ref)
    }

    /// Compare poses and placement-only edits. Geometry or joint changes require a full scene.
    pub fn changes_since(&self, previous: &Self) -> Result<Delta<'_>> {
        if !Arc::ptr_eq(&self.assets, &previous.assets) && !self.assets.compatible(&previous.assets)
        {
            return Err(Diagnostic::new(
                "different assembly assets, send the full scene",
            ));
        }
        Ok(Delta {
            transforms: self
                .transforms
                .iter()
                .filter(|(id, matrix)| previous.transforms.get(*id) != Some(*matrix))
                .map(|(id, matrix)| (id.as_str(), matrix))
                .collect(),
            checks: (self.checks != previous.checks).then_some(&self.checks),
            diagnostics: (self.diagnostics != previous.diagnostics).then_some(&self.diagnostics),
        })
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Assets {
    /// Keys are fully qualified leaf instance paths, including copy indices.
    pub instances: BTreeMap<String, Instance>,
    /// One unplaced mesh per source file and resolved parameter set.
    pub geometries: BTreeMap<String, Arc<Mesh>>,
    /// Keys are qualified declaration names. Only independent joints can be driven.
    pub joints: BTreeMap<String, Joint>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Source {
    pub file: String,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Instance {
    pub geometry: String,
    /// The use statement in the containing assembly.
    pub source: Source,
    /// A reflection is already included in the world matrix. Reverse winding once.
    pub mirror: Option<String>,
}

/// A pair of actual frame paths. A single joint can place multiple copies.
#[derive(Debug, Serialize, PartialEq)]
pub struct Connection {
    pub parent: String,
    pub child: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Joint {
    pub kind: String,
    pub connections: Vec<Connection>,
    /// Millimetres for prismatic joints, degrees for revolute joints.
    pub limit: Option<[f64; 2]>,
    /// Maximum magnitude of the two tilt components of a ball joint.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tilt_limit_deg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub twist: Option<bool>,
    pub follows: Option<String>,
    pub motor: Option<String>,
    pub source: Source,
}

#[derive(Debug, Default, Serialize)]
pub struct Mesh {
    pub file: String,
    /// True for a sampled surface with no underlying analytic faces.
    pub sampled: bool,
    pub color: Option<String>,
    pub material: Option<String>,
    pub features: BTreeMap<String, Source>,
    pub faces: Vec<Face>,
    pub edges: Vec<Edge>,
}

#[derive(Debug, Serialize)]
pub struct Face {
    /// Generating feature names, when the kernel retained their provenance.
    pub features: Vec<String>,
    pub color: Option<String>,
    pub positions_mm: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Zero-based indices into this face's positions and normals.
    pub triangles: Vec<[u32; 3]>,
}

#[derive(Debug, Serialize)]
pub struct Edge {
    pub points_mm: Vec<[f32; 3]>,
    /// Indices of adjacent faces in the same mesh.
    pub faces: Vec<usize>,
    pub split: bool,
}

impl Assets {
    fn compatible(&self, other: &Self) -> bool {
        self.instances == other.instances
            && self.joints == other.joints
            && self.geometries.len() == other.geometries.len()
            && self.geometries.iter().all(|(id, mesh)| {
                other
                    .geometries
                    .get(id)
                    .is_some_and(|old| Arc::ptr_eq(old, mesh))
            })
    }

    pub(in crate::mechanics::compiler) fn build(mechanism: &Mechanism) -> Result<Self> {
        let mut assets = Self::default();
        assets.collect(mechanism, "", None)?;
        Ok(assets)
    }

    fn collect(
        &mut self,
        mechanism: &Mechanism,
        prefix: &str,
        inherited: Option<&str>,
    ) -> Result<()> {
        let file = mechanism
            .plan
            .source
            .as_deref()
            .and_then(|p| p.file_name())
            .unwrap_or_default()
            .to_string_lossy();
        let source = |line, column| Source {
            file: file.to_string(),
            line,
            column,
        };
        for joint in &mechanism.plan.joints {
            let args = &joint.args;
            let connections = joint
                .bindings
                .iter()
                .map(|binding| Connection {
                    parent: format!("{prefix}{}", binding.parent),
                    child: format!("{prefix}{}.{}", binding.owner, binding.frame),
                })
                .collect();
            let qualified = |key| {
                args.opt(key)
                    .map(|e| e.name().map(|n| format!("{prefix}{n}")))
                    .transpose()
            };
            self.joints.insert(
                format!("{prefix}{}", joint.name),
                Joint {
                    kind: joint.kind.clone(),
                    connections,
                    limit: joint.limit,
                    tilt_limit_deg: joint.tilt_limit,
                    twist: joint.tilt_limit.map(|_| joint.motion.is_some()),
                    follows: qualified("follows")?,
                    motor: qualified("motor")?,
                    source: source(joint.line, joint.column),
                },
            );
        }
        for (path, owner) in &mechanism.instance_owners {
            let component = &mechanism.components[owner];
            let design = &component.design;
            let path = format!("{prefix}{path}");
            // Each reflection reverses winding. Two reflections form a rotation.
            let mirror = inherited.xor(component.mirror.as_deref());
            if let Some(child) = &design.mechanism {
                self.collect(child, &format!("{path}."), mirror)?;
                continue;
            }
            let geometry = geometry_id(design);
            if let Entry::Vacant(entry) = self.geometries.entry(geometry.clone()) {
                entry.insert(design.shared_mesh()?);
            }
            self.instances.insert(
                path,
                Instance {
                    geometry,
                    source: source(component.line, component.column),
                    mirror: mirror.map(str::to_owned),
                },
            );
        }
        Ok(())
    }
}

impl Design {
    fn shared_mesh(&self) -> Result<Arc<Mesh>> {
        if let Some(mesh) = self.mesh.get() {
            return Ok(Arc::clone(mesh));
        }
        let mesh = Arc::new(
            self.scene_mesh()
                .map_err(|e| e.in_file(self.file.as_ref()))?,
        );
        self.mesh.set(Arc::clone(&mesh)).unwrap();
        Ok(mesh)
    }
}

// Names resolve to sibling files. Evaluated parameters also distinguish board envelopes.
fn geometry_id(design: &Design) -> String {
    let mut id = design.file.clone();
    for parameter in design.parameters() {
        id.push_str(&format!(";{}={}", parameter.name, parameter.value));
    }
    id
}
