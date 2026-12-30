//! A renderer can keep one set of local meshes and apply successive world transforms.
use super::super::{Design, Result, Unit};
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

/// A snapshot. The static assets are shared across all snapshots from one session.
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
    /// Look up the local mesh of a picked instance. Face and edge indices are local to it.
    pub fn mesh(&self, path: &str) -> Option<&Mesh> {
        self.assets
            .geometries
            .get(&self.assets.instances.get(path)?.geometry)
    }

    /// Compare any two poses of this session, including skipped frames and a reset to rest.
    pub fn changes_since(&self, previous: &Self) -> Result<Delta<'_>> {
        if !Arc::ptr_eq(&self.assets, &previous.assets) {
            return Err(Diagnostic::new(
                "different assembly session, send the full scene",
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
    pub geometries: BTreeMap<String, Mesh>,
    /// Keys are qualified declaration names. Only independent joints can be driven.
    pub joints: BTreeMap<String, Joint>,
}

#[derive(Debug, Serialize)]
pub struct Source {
    pub file: String,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Serialize)]
pub struct Instance {
    pub geometry: String,
    /// The use statement in the containing assembly.
    pub source: Source,
    /// A reflection is already included in the world matrix. Reverse winding once.
    pub mirror: Option<String>,
}

/// A pair of actual frame paths. A single joint can place multiple copies.
#[derive(Debug, Serialize)]
pub struct Connection {
    pub parent: String,
    pub child: String,
}

#[derive(Debug, Serialize)]
pub struct Joint {
    pub kind: String,
    pub connections: Vec<Connection>,
    /// Millimetres for prismatic joints, degrees for revolute joints.
    pub limit: Option<[f64; 2]>,
    pub follows: Option<String>,
    pub motor: Option<String>,
    pub source: Source,
}

#[derive(Debug, Serialize)]
pub struct Mesh {
    pub file: String,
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
    pub(in crate::mechanics::compiler) fn build(mechanism: &Mechanism) -> Result<Self> {
        let mut assets = Self::default();
        assets.collect(mechanism, "")?;
        Ok(assets)
    }

    fn collect(&mut self, mechanism: &Mechanism, prefix: &str) -> Result<()> {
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
            let (kind, args) = joint.expr.call()?;
            let mut connections = joint.connections(&mechanism.components)?;
            for pair in &mut connections {
                pair.parent.insert_str(0, prefix);
                pair.child.insert_str(0, prefix);
            }
            let qualified = |key| {
                args.opt(key)
                    .map(|e| e.name().map(|n| format!("{prefix}{n}")))
                    .transpose()
            };
            let unit = if kind == "revolute" {
                Unit::Angle
            } else {
                Unit::Length
            };
            self.joints.insert(
                format!("{prefix}{}", joint.name),
                Joint {
                    kind: kind.to_owned(),
                    connections,
                    limit: args.opt("limit").map(|e| e.range(unit)).transpose()?,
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
            if let Some(child) = &design.mechanism {
                self.collect(child, &format!("{path}."))?;
                continue;
            }
            let geometry = geometry_id(design);
            if let Entry::Vacant(entry) = self.geometries.entry(geometry.clone()) {
                entry.insert(
                    design
                        .geometry
                        .scene_mesh(design)
                        .map_err(|e| e.in_file(design.file.as_ref()))?,
                );
            }
            self.instances.insert(
                path,
                Instance {
                    geometry,
                    source: source(component.line, component.column),
                    mirror: component.mirror.clone(),
                },
            );
        }
        Ok(())
    }
}

// Names resolve to sibling files. Evaluated parameters also distinguish board envelopes.
fn geometry_id(design: &Design) -> String {
    let mut id = design.file.clone();
    for parameter in &design.params {
        id.push_str(&format!(";{}={}", parameter.name, parameter.value));
    }
    id
}
