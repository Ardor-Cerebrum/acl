//! The mechanics module has two evaluators. The small ACL evaluator retains
//! exact prism exports. PartUp evaluates general feature histories and assemblies.
mod project;
mod source;

use crate::{Diagnostic, Model, Overrides, Parameter, SourceHeader, geometry, mesh};
use partup::{CompileOptions, ir};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

type Result<T> = std::result::Result<T, Diagnostic>;
const OPTIONS: CompileOptions = CompileOptions {
    max_import_bytes: Some(16 * 1024 * 1024),
};

#[derive(Debug, Serialize)]
pub struct Frame {
    pub origin_mm: [f64; 3],
    pub x: [f64; 3],
    pub z: [f64; 3],
}
impl From<&ir::Frame> for Frame {
    fn from(f: &ir::Frame) -> Self {
        Self {
            origin_mm: f.origin,
            x: f.x,
            z: f.z,
        }
    }
}

#[derive(Debug, Serialize, Default)]
pub struct Details {
    pub assembly: bool,
    pub frames: BTreeMap<String, Frame>,
    pub dependencies: Vec<String>,
    pub poses: Vec<String>,
    pub frame_sets: BTreeMap<String, Vec<Frame>>,
    pub checks: Vec<Value>,
    pub warnings: Vec<String>,
    pub metadata: Value,
    pub pose: Option<String>,
}

#[derive(Debug, Serialize)]
pub enum Body {
    Prism(geometry::Solid),
    Brep(Box<Brep>),
}

#[derive(Debug, Serialize)]
pub struct Brep {
    size: [f64; 3],
    volume: f64,
    pub solids: usize,
    #[serde(skip)]
    pub(crate) step: String,
}

impl Body {
    pub fn size_mm(&self) -> [f64; 3] {
        match self {
            Self::Prism(p) => p.size_mm(),
            Self::Brep(b) => b.size,
        }
    }
    pub fn volume_mm3(&self) -> f64 {
        match self {
            Self::Prism(p) => p.volume_mm3(),
            Self::Brep(b) => b.volume,
        }
    }
    pub fn solids(&self) -> usize {
        match self {
            Self::Prism(_) => 1,
            Self::Brep(b) => b.solids,
        }
    }
    /// The original prism path knows the number of drilled cylinders. General
    /// cuts can intersect and merge, so a B-rep has no such count.
    pub fn drilled_holes(&self) -> Option<usize> {
        match self {
            Self::Prism(p) => Some(p.hole_count()),
            Self::Brep(_) => None,
        }
    }
}

impl Brep {
    pub(crate) fn stl(&self) -> std::result::Result<Vec<u8>, String> {
        // PartUp keeps its kernel handle private. Tessellate the actual STEP
        // output and refuse partial imports, open meshes and precision loss.
        let import =
            springrep::step::read(self.step.as_bytes(), "acl").map_err(|e| e.to_string())?;
        if !import.rejected.is_empty() || import.brep.solid_ids().count() != self.solids {
            return Err("incomplete STEP round trip for STL".into());
        }
        let span = self.size.into_iter().fold(0.0_f64, f64::max);
        let m = springrep::mesh::tessellate(
            &import.brep,
            &springrep::mesh::MeshOptions::new((span / 5000.).clamp(0.0001, 0.05), 0.08),
        )
        .map_err(|e| e.to_string())?;
        if m.triangles.is_empty() || m.triangles.len() > 3_000_000 {
            return Err("empty or excessive tessellation".into());
        }
        let points: Vec<_> = m
            .positions
            .iter()
            .map(|v| [v.x, v.y, v.z].map(|n| (n as f32) as f64))
            .collect();
        let faces: Vec<_> = m.triangles.iter().map(|t| t.map(|n| n as usize)).collect();
        mesh::write_mesh(&points, &faces)
    }
}

fn diagnostic(e: partup::Error, source: &str) -> Diagnostic {
    let (line, column) = e.location().resolve_line_col(source).unwrap_or((1, 1));
    let mut message = e.message().to_owned();
    if let Some(file) = e.file() {
        message = format!("{file}: {message}");
    }
    if let Some(hint) = e.hint() {
        message.push_str(&format!(" ({hint})"));
    }
    Diagnostic {
        line,
        column,
        message,
    }
}

fn parameters(params: &[ir::Parameter]) -> Vec<Parameter> {
    params
        .iter()
        .map(|p| Parameter {
            name: p.name.clone(),
            kind: p.kind.as_str().to_lowercase(),
            value: p.value,
            range: p.bounded.then_some(p.range),
            label: (!p.label.is_empty()).then(|| p.label.clone()),
        })
        .collect()
}

fn metadata(m: &ir::Metadata) -> Value {
    let routes: Vec<_> = m.routes.iter().map(|r| {
        let steps: Vec<_> = r.steps.iter().map(|s| {
            json!({
                "operation":s.name, "process":s.process, "walls":s.walls,
                "infill_percent":s.infill_percent, "layer_mm":s.layer_mm,
                "supports":s.supports, "stock":s.stock
            })
        }).collect();
        json!({"steps":steps, "material":r.material.as_ref().map(|a|&a.name), "warning":r.warning})
    }).collect();
    let material = m.material.as_ref().map(|a| {
        json!({"name":a.name,"density_g_mm3":a.density_g_mm3,
        "modulus_mpa":a.modulus_mpa,"yield_mpa":a.yield_mpa,"ultimate_mpa":a.ultimate_mpa})
    });
    json!({"mass_g":m.mass_g,"center_of_mass_mm":m.center_of_mass_mm,"bought":m.bought,
        "designation":m.designation,"color":m.color,"routes":routes,"material":material,"threads":m.threads})
}

fn checks(list: &[ir::CheckResult]) -> Vec<Value> {
    list.iter()
        .map(|c| {
            json!({"name":c.name,"kind":c.kind,"passed":c.passed,
        "measured":c.measured,"limit":c.limit,"unit":c.unit,"detail":c.detail})
        })
        .collect()
}

pub(crate) fn build(
    input: &str,
    path: Option<&Path>,
    header: SourceHeader,
    vars: &Overrides,
    pose: Option<&str>,
) -> Result<Model> {
    let mut details = Details {
        assembly: header.assembly,
        pose: pose.map(str::to_owned),
        ..Details::default()
    };
    let project = project::prepare(input, path, pose, &mut details)?;
    let src = project.source.as_str();
    let fail = |e| diagnostic(e, src);
    let (title, params, material, measure, step) = if header.assembly {
        let path = project.path.as_deref().ok_or_else(|| {
            Diagnostic::new("assembly requires an input file and sibling components")
        })?;
        let tokens = crate::lexer::lex(src)?;
        details.poses = tokens
            .windows(4)
            .filter(|w| w[0].text == "pose" && w[2].text == "=" && w[3].text == "[")
            .map(|w| w[1].text.to_owned())
            .collect();
        let assembly = partup::compile_assembly_with_options(src, path, vars, OPTIONS)
            .map_err(|error|{
                let mut diag = fail(error);
                // The fast build stops at the first collision. In that case
                // give the designer the complete list without allowing export.
                if diag.message.contains("no_collisions failed") &&
                    let Ok(report) = partup::integrate_assembly(src,path,vars,&BTreeMap::new(),
                        None,&mut partup::ComponentCache::default(),OPTIONS) &&
                    let Some(check) = report.assembly.checks.iter().find(|c|c.kind=="no_collisions" && !c.passed) {
                        diag.message.clone_from(&check.detail);
                        for (name, relation) in &report.assembly.relationships {
                            if let partup::Relationship::Threaded {fastener, recipient}=relation {
                                diag.message.push_str(&format!(". Declared fit {name} ({fastener}, {recipient}) does not waive collisions"));
                            }
                        }
                }
                diag
            })?;
        let contract =
            partup::inspect_assembly_contract(src, path, vars, &BTreeMap::new(), OPTIONS)
                .map_err(fail)?;
        details.frames = assembly
            .frames
            .iter()
            .map(|(k, f)| (k.clone(), f.into()))
            .collect();
        details.checks = checks(&assembly.checks);
        let components: Vec<_> = contract
            .components
            .iter()
            .map(|c| {
                let file = project.original_names.get(&c.file).unwrap_or(&c.file);
                json!({"id":c.id, "file":file, "copies":c.copies,
                   "nested":c.nested, "frames":c.published_frames})
            })
            .collect();
        let joints: Vec<_> = contract
            .joints
            .iter()
            .map(|j| {
                json!({"name":j.name,"kind":j.kind,"parent":j.parent,"child":j.child,
            "angle_deg":j.angle_deg,"travel_mm":j.travel_mm})
            })
            .collect();
        let relationships: BTreeMap<_, _> = assembly
            .relationships
            .iter()
            .map(|(name, relation)| {
                use partup::Relationship::*;
                (
                    name,
                    match relation {
                        Threaded {
                            fastener,
                            recipient,
                        } => json!({"kind":"threaded","fastener":fastener,"recipient":recipient}),
                        PinSlot {
                            slot,
                            pin,
                            same_way,
                        } => json!({"kind":"pin_slot","slot":slot,"pin":pin,"same_way":same_way}),
                        Motor { drive, driven } => {
                            json!({"kind":"motor","drive":drive,"driven":driven})
                        }
                    },
                )
            })
            .collect();
        details.metadata =
            json!({"components":components,"joints":joints,"relationships":relationships});
        let step = assembly.export_step().map_err(fail)?;
        (
            assembly.name,
            parameters(&assembly.parameters),
            None,
            assembly.measurements,
            step,
        )
    } else {
        let ast = partup::parse(src).map_err(fail)?;
        let part = match project.path.as_deref() {
            Some(p) => partup::compile_at_with_options(&ast, vars, p, OPTIONS),
            None => partup::compile(&ast, vars),
        }
        .map_err(fail)?;
        let m = part.model();
        details.metadata = metadata(&m.metadata);
        details.frame_sets = m
            .frame_sets
            .iter()
            .map(|(k, set)| (k.clone(), set.iter().map(Frame::from).collect()))
            .collect();
        details.checks = checks(&m.checks);
        details.frames = m
            .frames
            .iter()
            .map(|(k, f)| (k.clone(), f.into()))
            .collect();
        details
            .warnings
            .extend(part.warnings().iter().map(|w| w.message.clone()));
        if !m.metadata.threads.is_empty() {
            details
                .warnings
                .push("Tapped holes use pilot diameters. Thread flanks are not modelled.".into());
        }
        (
            m.name.clone(),
            parameters(&m.parameters),
            m.metadata.material.as_ref().map(|a| a.name.clone()),
            m.measurements(),
            part.export_step().map_err(fail)?,
        )
    };
    if measure.solids == 0
        || !measure.volume.is_finite()
        || measure.volume <= 0.
        || measure
            .dimensions
            .iter()
            .any(|n| !n.is_finite() || *n <= 0.)
    {
        return Err(Diagnostic::new("invalid solid measurements"));
    }
    details.warnings.sort();
    details.warnings.dedup();
    let solid = Body::Brep(Box::new(Brep {
        step,
        volume: measure.volume,
        size: measure.dimensions,
        solids: measure.solids,
    }));
    Ok(Model {
        domain: header.domain,
        dialect: header.dialect,
        title,
        material,
        parameters: params,
        solid,
        details,
    })
}
