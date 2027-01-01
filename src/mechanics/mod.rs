//! Mechanical models and their verification details.
#[cfg(feature = "brep")]
use crate::{
    Diagnostic, Domain, Format, Model,
    document::{Input, Module, ModuleInfo},
};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[cfg(feature = "brep")]
mod compiler;
#[cfg(feature = "brep")]
pub(crate) use compiler::Project;
#[cfg(feature = "brep")]
pub use compiler::{
    AssemblySession, AssemblyState, Brep, Dependencies, Dependency, Preview, PreviewFraming,
    RenderedPreview, View, scene,
};

#[derive(Clone, Debug, Serialize)]
pub struct Frame {
    pub origin_mm: [f64; 3],
    pub x: [f64; 3],
    pub z: [f64; 3],
}
#[derive(Clone, Debug, Serialize, Default)]
pub struct Details {
    pub assembly: bool,
    pub frames: BTreeMap<String, Frame>,
    pub dependencies: Vec<String>,
    pub poses: Vec<String>,
    pub frame_sets: BTreeMap<String, Vec<Frame>>,
    pub checks: Vec<Value>,
    pub warnings: Vec<String>,
    pub diagnostics: Vec<crate::Warning>,
    pub metadata: Value,
    pub pose: Option<String>,
}

/// A single pose can be inspected and drawn without exposing an exportable design.
#[cfg(feature = "brep")]
pub struct PosePreview {
    design: crate::Design,
    pub image: Preview,
}

#[cfg(feature = "brep")]
impl PosePreview {
    pub fn inspect(&self) -> crate::Inspection<'_> {
        self.design.inspect()
    }
}

#[cfg(feature = "brep")]
pub type Body = Box<Brep>;

#[cfg(feature = "brep")]
const BREP_OPERATIONS: &[&str] = &[
    "sketch",
    "rect",
    "circle",
    "extrude",
    "hole",
    "revolve",
    "cut",
    "loft",
    "split",
    "skin",
    "sculpt",
    "mirror",
    "flange",
    "unfold",
    "fillet",
    "chamfer",
    "shell",
    "draft",
    "tube",
    "thread",
    "import",
    "frame",
    "joint",
    "fit",
    "pose",
    "assembly_session",
    "scene",
    "preview_png",
    #[cfg(feature = "electronics")]
    "board_import",
];

#[cfg(feature = "brep")]
pub(crate) struct Mechanics;
#[cfg(feature = "brep")]
impl Module for Mechanics {
    type Output = Model;
    const INFO: ModuleInfo = ModuleInfo {
        domain: Domain::Mechanics,
        name: "mechanics",
        inputs: &["acl 1", "partdown 2", "partdown 3"],
        kinds: &["part", "assembly"],
        operations: BREP_OPERATIONS,
        checks: &[
            "parameter_range",
            "hole_boundary",
            "hole_overlap",
            "constraint",
            "clearance",
            "no_collisions",
        ],
        outputs: &[Format::Step, Format::Stl],
        guide: include_str!("../../docs/guide.md"),
    };
    fn compile(input: Input<'_>) -> Result<Model, Diagnostic> {
        if input.pose.is_some() && !input.header.assembly {
            return Err(Diagnostic::new("pose requires an assembly"));
        }
        compiler::build(input)
    }
}
