//! Shared model types. The analytic stock compiler can be built on its own.
use crate::{
    Diagnostic, Domain, Format, Model,
    document::{Input, Module, ModuleInfo},
    geometry, parser,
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
    AssemblySession, AssemblyState, Brep, Dependencies, Dependency, Preview, scene,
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

#[derive(Debug, Serialize)]
pub enum Body {
    Prism(geometry::Solid),
    #[cfg(feature = "brep")]
    Brep(Box<Brep>),
}

impl Body {
    /// True if any part is represented by a sampled mesh and cannot be exported to STEP.
    pub fn is_sampled(&self) -> bool {
        match self {
            Self::Prism(_) => false,
            #[cfg(feature = "brep")]
            Self::Brep(b) => b.is_sampled(),
        }
    }
    pub fn size_mm(&self) -> [f64; 3] {
        match self {
            Self::Prism(p) => p.size_mm(),
            #[cfg(feature = "brep")]
            Self::Brep(b) => b.size,
        }
    }
    pub fn volume_mm3(&self) -> f64 {
        match self {
            Self::Prism(p) => p.volume_mm3(),
            #[cfg(feature = "brep")]
            Self::Brep(b) => b.volume,
        }
    }
    pub fn solids(&self) -> usize {
        match self {
            Self::Prism(_) => 1,
            #[cfg(feature = "brep")]
            Self::Brep(b) => b.solids,
        }
    }
    /// The original prism path knows the number of drilled cylinders. General
    /// cuts can intersect and merge, so a B-rep has no such count.
    pub fn drilled_holes(&self) -> Option<usize> {
        match self {
            Self::Prism(p) => Some(p.hole_count()),
            #[cfg(feature = "brep")]
            Self::Brep(_) => None,
        }
    }
}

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

#[cfg(not(feature = "brep"))]
pub(crate) fn requires_brep(name: &str) -> bool {
    BREP_OPERATIONS.contains(&name) && !Mechanics::INFO.operations.contains(&name)
}

pub(crate) struct Mechanics;
impl Module for Mechanics {
    type Output = Model;
    const INFO: ModuleInfo = ModuleInfo {
        domain: Domain::Mechanics,
        name: "mechanics",
        inputs: &["acl 1", "partdown 2", "partdown 3"],
        kinds: if cfg!(feature = "brep") {
            &["part", "assembly"]
        } else {
            &["part"]
        },
        operations: if cfg!(feature = "brep") {
            BREP_OPERATIONS
        } else {
            &["sketch", "rect", "circle", "extrude", "hole"]
        },
        checks: if cfg!(feature = "brep") {
            &[
                "parameter_range",
                "hole_boundary",
                "hole_overlap",
                "constraint",
                "clearance",
                "no_collisions",
            ]
        } else {
            &["parameter_range", "hole_boundary", "hole_overlap"]
        },
        outputs: &[Format::Step, Format::Stl],
        #[cfg(feature = "brep")]
        guide: include_str!("../../docs/guide.md"),
        #[cfg(not(feature = "brep"))]
        guide: concat!(
            "# Stock parts\n\nUse a centred rectangle, an extrusion and through holes.\n\n```text\n",
            include_str!("../../examples/jig.acl"),
            "```\n\nRun `acl check FILE --json` and `acl sweep FILE --json`.\n"
        ),
    };
    fn compile(input: Input<'_>) -> Result<Model, Diagnostic> {
        if input.pose.is_some() && !input.header.assembly {
            return Err(Diagnostic::new("pose requires an assembly"));
        }
        #[cfg(not(feature = "brep"))]
        {
            let _ = (input.source, input.path);
            parser::compile(input.tokens, &input.header, input.overrides)
        }
        #[cfg(feature = "brep")]
        {
            if !input.header.assembly {
                // Keep the original exact prism writer and diagnostics for its grammar.
                match parser::compile(input.tokens, &input.header, input.overrides) {
                    Ok(m) => return Ok(m),
                    Err(e) if parser::prism_syntax(input.tokens) => return Err(e),
                    Err(native) if native.message.starts_with("unsupported operation") => {
                        return compiler::build(input).map_err(|e| {
                            if e.message.starts_with("unsupported solid operation") {
                                native
                            } else {
                                e
                            }
                        });
                    }
                    _ => {}
                }
            }
            compiler::build(input)
        }
    }
}
