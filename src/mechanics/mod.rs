//! Shared model types. The analytic stock compiler can be built on its own.
use crate::{
    Diagnostic, Model,
    document::{Input, Module, ModuleInfo},
    geometry, parser,
};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[cfg(feature = "brep")]
mod compiler;
#[cfg(feature = "brep")]
pub use compiler::Brep;
#[cfg(feature = "brep")]
pub(crate) use compiler::build;

#[derive(Clone, Debug, Serialize)]
pub struct Frame {
    pub origin_mm: [f64; 3],
    pub x: [f64; 3],
    pub z: [f64; 3],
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

pub(crate) struct Mechanics;
impl Module for Mechanics {
    type Output = Model;
    const INFO: ModuleInfo = ModuleInfo {
        name: "mechanics",
        kinds: if cfg!(feature = "brep") {
            &["part", "assembly"]
        } else {
            &["part"]
        },
    };
    fn compile(input: Input<'_>) -> Result<Model, Diagnostic> {
        let Input {
            source,
            tokens,
            dialect,
            kind,
            path,
            overrides,
            pose,
        } = input;
        if pose.is_some() && kind != "assembly" {
            return Err(Diagnostic::new("pose requires an assembly"));
        }
        #[cfg(not(feature = "brep"))]
        {
            let _ = (source, path, dialect);
            parser::compile(tokens, overrides)
        }
        #[cfg(feature = "brep")]
        {
            let header = crate::SourceHeader {
                domain: crate::Domain::Mechanics,
                dialect,
                assembly: kind == "assembly",
            };
            if !header.assembly {
                // Keep the original exact prism writer and diagnostics for its grammar.
                match parser::compile(tokens, overrides) {
                    Ok(m) => return Ok(m),
                    Err(e) if parser::prism_syntax(tokens) => return Err(e),
                    Err(native) if native.message.starts_with("unsupported operation") => {
                        return build(source, tokens, path, header, overrides, pose).map_err(|e| {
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
            build(source, tokens, path, header, overrides, pose)
        }
    }
}
