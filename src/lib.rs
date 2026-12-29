#![cfg_attr(feature="brep",doc = include_str!("../README.md"))]
#![forbid(unsafe_code)]

mod document;
mod geometry;
#[cfg(feature = "brep")]
mod language;
mod lexer;
pub mod mechanics;
mod mesh;
mod parser;
mod step;

use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

pub use document::{Domain, MODULES, ModuleInfo, SourceHeader};
pub use mechanics::{Body as Solid, Details, Frame};

pub type Overrides = BTreeMap<String, f64>;

#[derive(Debug, Serialize, PartialEq)]
pub struct Diagnostic {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl Diagnostic {
    pub(crate) fn new(message: impl ToString) -> Self {
        Self {
            line: 1,
            column: 1,
            message: message.to_string(),
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.message)
    }
}
impl std::error::Error for Diagnostic {}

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
    pub fn step(&self) -> String {
        match &self.solid {
            Solid::Prism(p) => step::encode(&self.title, p),
            #[cfg(feature = "brep")]
            Solid::Brep(b) => b.step.clone(),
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

/// Compile self-contained source. No file access is granted to the program.
pub fn compile(source: &str, overrides: &Overrides) -> Result<Model, Diagnostic> {
    document::compile::<mechanics::Mechanics>(source, None, overrides, None)
}

/// Resolve a file and its sibling dependencies, evaluating one assembly pose.
pub fn compile_file(
    path: &Path,
    overrides: &Overrides,
    pose: Option<&str>,
) -> Result<Model, Diagnostic> {
    let source = document::read(path)?;
    document::compile::<mechanics::Mechanics>(&source, Some(path), overrides, pose)
}
