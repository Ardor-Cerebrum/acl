#![cfg_attr(feature="brep",doc = include_str!("../README.md"))]
#![forbid(unsafe_code)]

mod diagnostics;
mod document;
#[cfg(feature = "electronics")]
pub mod electronics;
mod export;
mod geometry;
#[cfg(any(feature = "brep", feature = "electronics"))]
#[cfg_attr(not(feature = "brep"), allow(dead_code))]
mod language;
mod lexer;
pub mod mechanics;
mod mesh;
mod parser;
mod session;
mod step;
#[cfg(all(feature = "brep", target_arch = "wasm32", target_os = "unknown"))]
mod web;

use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

pub use diagnostics::{Diagnostic, ErrorCode, Severity, Warning, WarningCode};
pub use document::{DEFAULT_MODULE, Domain, MODULES, ModuleInfo, SourceHeader};
pub use export::{Format, Inspection, PreparedExport};
pub use mechanics::{Body as Solid, Details, Frame};
pub use session::DesignSession;

pub type Overrides = BTreeMap<String, f64>;

#[derive(Debug, Serialize)]
pub struct Parameter {
    pub name: String,
    pub kind: String,
    pub value: f64,
    pub range: Option<[f64; 2]>,
    pub label: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Model {
    pub domain: Domain,
    pub dialect: String,
    pub title: String,
    pub material: Option<String>,
    pub parameters: Vec<Parameter>,
    pub solid: Solid,
    pub details: Details,
}

impl Model {
    /// Serialize the evaluated geometry only when STEP is requested.
    pub fn step(&self) -> Result<String, Diagnostic> {
        match &self.solid {
            Solid::Prism(p) => Ok(step::encode(&self.title, p)),
            #[cfg(feature = "brep")]
            Solid::Brep(b) => b.step(&self.title),
        }
    }

    pub fn stl(&self) -> Result<Vec<u8>, String> {
        match &self.solid {
            Solid::Prism(p) => mesh::encode(p),
            #[cfg(feature = "brep")]
            Solid::Brep(b) => b.stl(),
        }
    }
}

/// A compiled ACL document. Electrical checks do not require a solid.
#[derive(Debug)]
pub enum Design {
    Mechanics(Box<Model>),
    #[cfg(feature = "electronics")]
    Board(electronics::Board),
}

impl Design {
    pub fn parameters(&self) -> &[Parameter] {
        match self {
            Self::Mechanics(m) => &m.parameters,
            #[cfg(feature = "electronics")]
            Self::Board(b) => &b.parameters,
        }
    }

    fn mechanics(self) -> Result<Model, Diagnostic> {
        match self {
            Self::Mechanics(m) => Ok(*m),
            #[cfg(feature = "electronics")]
            Self::Board(_) => Err(Diagnostic::new(
                "expected a mechanical design, use compile_design for boards",
            )),
        }
    }
}

/// Compile self-contained source without file access.
pub fn compile_design(source: &str, overrides: &Overrides) -> Result<Design, Diagnostic> {
    document::compile(source, None, overrides, None)
}

/// Resolve a file and its sibling dependencies, evaluating one assembly pose.
pub fn compile_design_file(
    path: &Path,
    overrides: &Overrides,
    pose: Option<&str>,
) -> Result<Design, Diagnostic> {
    document::read(path)
        .and_then(|source| document::compile(&source, Some(path), overrides, pose))
        .map_err(|e| e.in_file(path))
}

pub fn compile(source: &str, overrides: &Overrides) -> Result<Model, Diagnostic> {
    compile_design(source, overrides)?.mechanics()
}

pub fn compile_file(
    path: &Path,
    overrides: &Overrides,
    pose: Option<&str>,
) -> Result<Model, Diagnostic> {
    compile_design_file(path, overrides, pose)?
        .mechanics()
        .map_err(|e| e.in_file(path))
}
