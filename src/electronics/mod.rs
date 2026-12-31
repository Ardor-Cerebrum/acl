//! A two-layer carrier with explicit packages, pins and routed nets.
//! Parsing and electrical checks are independent of the solid modeller.
mod check;
mod export;
mod parse;

use crate::{
    Diagnostic, Domain, Format, Parameter,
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
        domain: Domain::Electronics,
        name: "electronics",
        kinds: &["board"],
        inputs: &["acl 1"],
        operations: &[
            "outline",
            "mounts",
            "component",
            "pad",
            "port",
            "net",
            #[cfg(feature = "brep")]
            "board_envelope",
            #[cfg(feature = "brep")]
            "preview_png",
        ],
        checks: &[
            "parameter_range",
            "connectivity",
            "voltage",
            "clearance",
            "min_track",
        ],
        outputs: if cfg!(feature = "brep") {
            &[Format::KicadPcb, Format::Json, Format::Step, Format::Stl]
        } else {
            &[Format::KicadPcb, Format::Json]
        },
        guide: include_str!("../../docs/electronics.md"),
    };
    fn compile(input: Input<'_>) -> Result<Board> {
        if input.pose.is_some() {
            return Err(Diagnostic::new("pose requires an assembly"));
        }
        let board = parse::parse(input)?;
        check::validate(&board).map_err(|err| {
            let err = err.code(crate::ErrorCode::Layout);
            let kind = if err.code == crate::ErrorCode::Electrical {
                "electrical"
            } else {
                "layout"
            };
            err.with_check(serde_json::json!({"kind":kind,"status":"failed"}))
        })?;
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
    #[serde(flatten)]
    location: Location,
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
    #[serde(flatten)]
    location: Location,
}

#[derive(Debug, Serialize)]
struct Port {
    #[serde(flatten)]
    location: Location,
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
    #[serde(flatten)]
    location: Location,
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
    #[serde(flatten)]
    location: Location,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Layer {
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, Serialize)]
struct Location {
    line: usize,
    // Board JSON exposes the line. Diagnostics also need the precise column.
    #[serde(skip)]
    column: usize,
}

impl From<crate::lexer::Token<'_>> for Location {
    fn from(token: crate::lexer::Token<'_>) -> Self {
        Self {
            line: token.line,
            column: token.column,
        }
    }
}

fn at(location: Location, message: impl ToString) -> Diagnostic {
    Diagnostic::new(message).at_statement(location.line, location.column)
}
