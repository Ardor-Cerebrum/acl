use serde::Serialize;
use std::{
    fmt,
    path::{Path, PathBuf},
};

#[derive(Debug, Copy, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidDesign,
    InvalidSelection,
    InvalidParameter,
    CheckFailed,
    ImportFailed,
    Electrical,
    Layout,
    UnavailableCapability,
    ExportFailed,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Diagnostic {
    pub code: ErrorCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<PathBuf>,
    /// Importers in entry-to-parent order. The offending file is separate.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub import_chain: Vec<PathBuf>,
    pub line: usize,
    pub column: usize,
    pub message: Box<str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// Evidence for the check that stopped evaluation. The location is on this diagnostic.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<Box<serde_json::Value>>,
}

impl Diagnostic {
    pub(crate) fn export(error: impl ToString) -> Self {
        Self::new(error).code(ErrorCode::ExportFailed)
    }

    pub(crate) fn new(message: impl ToString) -> Self {
        Self {
            code: ErrorCode::InvalidDesign,
            file: None,
            import_chain: Vec::new(),
            line: 1,
            column: 1,
            message: message.to_string().into_boxed_str(),
            choices: Vec::new(),
            check: None,
        }
    }

    /// Fall back to the statement only when a child has no location of its own.
    pub(crate) fn at_statement(mut self, line: usize, column: usize) -> Self {
        if self.file.is_none() && (self.line, self.column) == (1, 1) {
            self.line = line;
            self.column = column;
        }
        self
    }

    pub(crate) fn in_file(mut self, path: &Path) -> Self {
        if self.file.is_none() {
            self.file = Some(path.to_owned());
        } else {
            self.import_chain.insert(0, path.to_owned());
        }
        self
    }

    pub(crate) fn code(mut self, code: ErrorCode) -> Self {
        if self.code == ErrorCode::InvalidDesign {
            self.code = code;
        }
        self
    }

    pub(crate) fn choices(mut self, names: impl IntoIterator<Item = impl ToString>) -> Self {
        self.choices = names.into_iter().take(32).map(|n| n.to_string()).collect();
        self.code(ErrorCode::InvalidSelection)
    }

    #[cfg(any(feature = "brep", feature = "electronics"))]
    pub(crate) fn with_check(mut self, evidence: serde_json::Value) -> Self {
        self.check = Some(Box::new(evidence));
        self
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(path) = &self.file {
            write!(f, "{}:", path.display())?;
        }
        write!(f, "{}:{}: {}", self.line, self.column, self.message)
    }
}
impl std::error::Error for Diagnostic {}

#[derive(Debug, Copy, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Note,
    Review,
    Risk,
}

#[derive(Debug, Copy, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum WarningCode {
    PointColor,
    NoMaterialRemoved,
    ArcProjection,
    EllipseChords,
    SplineChords,
    SplineTangent,
    GridInterpolation,
    SampledSurface,
    TrimmedStroke,
    ThreadPilot,
    ThreadProfile,
    ThreadFit,
    GearProfile,
    SpringPitch,
    BendDefaults,
    ChamferEnds,
    RoundEnds,
    RoundIntersection,
    OffsetThickness,
    HeadOverlap,
    LineContact,
    MeshRepair,
    SampledMotion,
}

/// A notice at the original source statement, retained across assembly imports.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Warning {
    pub file: Option<PathBuf>,
    pub line: usize,
    pub column: usize,
    pub code: WarningCode,
    pub severity: Severity,
    pub message: String,
}

#[cfg(feature = "brep")]
impl Warning {
    pub(crate) fn new(code: WarningCode, message: impl Into<String>) -> Self {
        use WarningCode::*;
        let severity = match code {
            PointColor => Severity::Note,
            NoMaterialRemoved | MeshRepair | HeadOverlap | LineContact | OffsetThickness
            | SampledMotion | ThreadFit => Severity::Risk,
            ArcProjection | EllipseChords | SplineChords | SplineTangent | GridInterpolation
            | SampledSurface | TrimmedStroke | ThreadPilot | ThreadProfile | GearProfile
            | SpringPitch | BendDefaults | ChamferEnds | RoundEnds | RoundIntersection => {
                Severity::Review
            }
        };
        Self {
            file: None,
            line: 0,
            column: 0,
            code,
            severity,
            message: message.into(),
        }
    }

    pub(crate) fn locate(&mut self, path: Option<&Path>, line: usize, column: usize) {
        if self.line == 0 {
            self.file = path.map(Path::to_owned);
            self.line = line;
            self.column = column;
        }
    }
}
