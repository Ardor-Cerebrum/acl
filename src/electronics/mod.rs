//! A two-layer carrier with explicit packages, pins and routed nets.
//! Parsing and electrical checks are independent of the solid modeller.
mod check;
mod export;
mod parse;

use crate::{
    Diagnostic, Parameter,
    document::{Input, Module, ModuleInfo},
};
use serde::Serialize;
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, Diagnostic>;
type Point = [f64; 2];

pub(crate) struct Electronics;
impl Module for Electronics {
    type Output = Board;
    const INFO: ModuleInfo = ModuleInfo {
        name: "electronics",
        kinds: &["board"],
    };
    fn compile(input: Input<'_>) -> Result<Board> {
        if input.pose.is_some() {
            return Err(Diagnostic::new("pose requires an assembly"));
        }
        let board = parse::parse(input)?;
        check::validate(&board).map_err(|e| e.code(crate::ErrorCode::Layout))?;
        Ok(board)
    }
}

#[derive(Debug, Serialize)]
pub struct Board {
    pub title: String,
    pub parameters: Vec<Parameter>,
    outline: Outline,
    holes: Vec<Hole>,
    components: BTreeMap<String, Component>,
    nets: BTreeMap<String, Net>,
}

#[derive(Debug, Serialize)]
struct Outline {
    size_mm: Point,
    thickness_mm: f64,
    clearance_mm: f64,
    min_track_mm: f64,
}

#[derive(Debug, Serialize)]
struct Hole {
    line: usize,
    center_mm: Point,
    drill_mm: f64,
}

#[derive(Debug, Serialize)]
struct Component {
    value: String,
    center_mm: Point,
    size_mm: [f64; 3],
    pins: BTreeMap<String, Pad>,
    ports: BTreeMap<String, Port>,
    line: usize,
}

#[derive(Debug, Serialize)]
struct Port {
    line: usize,
    offset_mm: [f64; 3],
    size_mm: Point,
}

#[derive(Debug, Serialize)]
struct Pad {
    number: usize,
    offset_mm: Point,
    diameter_mm: f64,
    drill_mm: Option<f64>,
    role: Role,
    voltage_v: Option<f64>,
    line: usize,
}
impl Pad {
    fn center(&self, part: &Component) -> Point {
        std::array::from_fn(|i| self.offset_mm[i] + part.center_mm[i])
    }
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Role {
    PowerOut,
    PowerIn,
    Input,
    Output,
    Io,
    Passive,
    Nc,
}

#[derive(Debug, Serialize)]
struct Net {
    pins: Vec<String>,
    points_mm: Vec<Point>,
    width_mm: f64,
    layer: Layer,
    line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Layer {
    Top,
    Bottom,
}

fn at(line: usize, message: impl ToString) -> Diagnostic {
    Diagnostic {
        line,
        ..Diagnostic::new(message)
    }
}
