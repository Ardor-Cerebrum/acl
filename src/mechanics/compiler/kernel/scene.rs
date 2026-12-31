use super::super::{
    Design, Details, Expr, Result,
    scene::{Edge, Face, Mesh, Source, Transform},
};
use super::{Geometry, Part, Vec3, sculpt::Sample};
use springrep::topo::FaceId;
use std::collections::BTreeMap;

pub(in crate::mechanics::compiler) type FaceColors = BTreeMap<FaceId, String>;

impl Part {
    // Resolve named targets before the feature bounds are released. A target
    // removed by a later cut has no surviving faces to colour.
    pub(in crate::mechanics::compiler) fn face_colors(&self, details: &Details) -> FaceColors {
        let mut colors = FaceColors::default();
        if let Some(targets) = details.metadata["colors"].as_object() {
            for (name, color) in targets {
                if let (Ok(faces), Some(color)) =
                    (self.faces(&Expr::Name(name.clone())), color.as_str())
                {
                    for id in faces {
                        colors.insert(id, color.to_owned());
                    }
                }
            }
        }
        colors
    }
}

impl Geometry {
    pub(in crate::mechanics::compiler) fn transforms(&self) -> BTreeMap<String, Transform> {
        self.leaves
            .iter()
            .map(|(path, t)| {
                let mut matrix = [[0.; 4]; 4];
                for (i, v) in t.t.to_array().into_iter().enumerate() {
                    matrix[i][..3].copy_from_slice(&t.r[i]);
                    matrix[i][3] = v;
                }
                matrix[3][3] = 1.;
                (path.clone(), matrix)
            })
            .collect()
    }
}

impl Sample {
    fn scene_face(&self) -> Face {
        // A sampled surface has no persistent analytic edges or face names.
        let points = self.positions().collect::<Vec<_>>();
        let mut normals = vec![Vec3::ZERO; points.len()];
        let mut triangles = Vec::with_capacity(self.surface.triangles.len());
        for face in self.faces() {
            let [a, b, c] = face.map(|i| points[i]);
            let normal = (b - a).cross(c - a);
            for i in face {
                normals[i] += normal;
            }
            triangles.push(face.map(|i| i as u32));
        }
        let float = |p: Vec3| p.to_array().map(|v| v as f32);
        Face {
            features: vec![],
            color: None,
            positions_mm: points.into_iter().map(float).collect(),
            normals: normals
                .into_iter()
                .map(|n| float(n.unit().unwrap_or(Vec3::Z)))
                .collect(),
            triangles,
        }
    }
}

impl Design {
    pub(in crate::mechanics::compiler) fn scene_mesh(&self) -> Result<Mesh> {
        let mut mesh = Mesh {
            file: self.file.clone(),
            color: self.details.metadata["color"].as_str().map(str::to_owned),
            material: self.material.clone(),
            sampled: self.geometry.sampled(),
            features: BTreeMap::new(),
            faces: vec![],
            edges: vec![],
        };
        if mesh.sampled {
            mesh.faces = self
                .geometry
                .samples
                .iter()
                .map(Sample::scene_face)
                .collect();
            return Ok(mesh);
        }
        let display = springrep::mesh::display::display(&self.geometry.body)?;
        mesh.faces.reserve(display.faces.len());
        for (id, face) in display.ids.into_iter().zip(display.faces) {
            let mut names = Vec::new();
            for name in &self.geometry.body.face(id).names {
                if let Some(&(line, column)) = self.features.get(&name.feature) {
                    mesh.features
                        .entry(name.feature.clone())
                        .or_insert_with(|| Source {
                            file: self.file.clone(),
                            line,
                            column,
                        });
                    names.push(name.feature.clone());
                }
            }
            names.dedup();
            mesh.faces.push(Face {
                features: names,
                color: self.face_colors.get(&id).cloned(),
                positions_mm: face.positions,
                normals: face.normals,
                triangles: face.triangles,
            });
        }
        mesh.edges = display
            .edges
            .into_iter()
            .zip(display.edge_faces)
            .zip(display.edge_split)
            .map(|((points, faces), split)| Edge {
                points_mm: points
                    .into_iter()
                    .map(|p| p.to_array().map(|v| v as f32))
                    .collect(),
                faces,
                split,
            })
            .collect();
        Ok(mesh)
    }
}
