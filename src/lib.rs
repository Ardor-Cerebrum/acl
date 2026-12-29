#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]
mod geometry;
mod lexer;
mod mesh;
mod parser;
mod step;

use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt;

pub use geometry::Solid;

/// Override keys must be declared parameters. Lengths use millimetres.
pub type Overrides = BTreeMap<String, f64>;

#[derive(Debug, Serialize, PartialEq)]
pub struct Diagnostic {
    pub line: usize,
    pub column: usize,
    pub message: String,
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
    pub dialect: String,
    pub title: String,
    pub material: Option<String>,
    pub parameters: Vec<Parameter>,
    pub solid: Solid,
}

impl Model {
    pub fn step(&self) -> String {
        step::encode(&self.title, &self.solid)
    }

    /// Binary STL. Reject a mesh that loses features at f32 precision.
    pub fn stl(&self) -> Result<Vec<u8>, String> {
        mesh::encode(&self.solid)
    }
}

pub fn compile(source: &str, overrides: &Overrides) -> Result<Model, Diagnostic> {
    parser::compile(source, overrides)
}
