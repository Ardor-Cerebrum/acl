#![cfg_attr(feature="brep",doc = include_str!("../README.md"))]
#![forbid(unsafe_code)]

mod document;
#[cfg(feature = "electronics")]
pub mod electronics;
mod geometry;
#[cfg(any(feature = "brep", feature = "electronics"))]
#[cfg_attr(not(feature = "brep"), allow(dead_code))]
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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

impl Diagnostic {
    pub(crate) fn new(message: impl ToString) -> Self {
        Self {
            line: 1,
            column: 1,
            message: message.to_string(),
            choices: Vec::new(),
        }
    }

    pub(crate) fn choices(mut self, names: impl IntoIterator<Item = impl ToString>) -> Self {
        self.choices = names.into_iter().take(32).map(|n| n.to_string()).collect();
        self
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
    document::compile(&document::read(path)?, Some(path), overrides, pose)
}

pub fn compile(source: &str, overrides: &Overrides) -> Result<Model, Diagnostic> {
    compile_design(source, overrides)?.mechanics()
}

pub fn compile_file(
    path: &Path,
    overrides: &Overrides,
    pose: Option<&str>,
) -> Result<Model, Diagnostic> {
    compile_design_file(path, overrides, pose)?.mechanics()
}
