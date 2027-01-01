//! Inspect a checked design or select an output. Only 3D board exports need a solid.
#[cfg(feature = "electronics")]
use crate::electronics::Electronics;
use crate::{Design, Diagnostic, ErrorCode, ModuleInfo, document::Module};
#[cfg(feature = "brep")]
use crate::{Model, mechanics::Mechanics};
use serde::Serialize;
use serde_json::{Value, json};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(into = "&'static str")]
pub enum Format {
    Step,
    Stl,
    KicadPcb,
    Json,
}

impl From<Format> for &'static str {
    fn from(format: Format) -> Self {
        match format {
            Format::Step => "step",
            Format::Stl => "stl",
            Format::KicadPcb => "kicad_pcb",
            Format::Json => "json",
        }
    }
}

impl ModuleInfo {
    /// Resolve a file extension against the outputs of this build.
    pub fn format(&self, extension: &str) -> Result<Format, Diagnostic> {
        let ext = if extension.eq_ignore_ascii_case("stp") {
            "step"
        } else {
            extension
        };
        self.outputs
            .iter()
            .copied()
            .find(|&f| ext.eq_ignore_ascii_case(f.into()))
            .ok_or_else(|| self.unsupported(extension))
    }

    fn unsupported(&self, extension: &str) -> Diagnostic {
        Diagnostic::new(format!(
            "{} cannot export '.{extension}' in this build",
            self.name
        ))
        .code(ErrorCode::UnavailableCapability)
        .choices(self.outputs.iter().copied().map(<&str>::from))
    }
}

/// A borrowed view of the document and any geometry selected for export.
pub struct Inspection<'a> {
    source: &'a Design,
    #[cfg(feature = "brep")]
    model: Option<&'a Model>,
}

/// Selected output before encoding. Callers can enforce a warning policy first.
pub struct PreparedExport<'a> {
    source: &'a Design,
    format: Format,
    #[cfg(all(feature = "electronics", feature = "brep"))]
    envelope: Option<Box<Model>>,
}

impl Design {
    pub fn module(&self) -> &'static ModuleInfo {
        match *self {
            #[cfg(feature = "brep")]
            Self::Mechanics(_) => &Mechanics::INFO,
            #[cfg(feature = "electronics")]
            Self::Board(_) => &Electronics::INFO,
        }
    }

    pub fn inspect(&self) -> Inspection<'_> {
        #[cfg(feature = "brep")]
        let model = match self {
            Self::Mechanics(model) => Some(model.as_ref()),
            #[cfg(feature = "electronics")]
            Self::Board(_) => None,
        };
        Inspection {
            source: self,
            #[cfg(feature = "brep")]
            model,
        }
    }

    pub fn prepare_export(&self, format: Format) -> Result<PreparedExport<'_>, Diagnostic> {
        if !self.module().outputs.contains(&format) {
            return Err(self.module().unsupported(format.into()));
        }
        Ok(PreparedExport {
            source: self,
            format,
            #[cfg(all(feature = "electronics", feature = "brep"))]
            envelope: match self {
                Self::Board(board) if matches!(format, Format::Step | Format::Stl) => {
                    Some(Box::new(board.mechanical_model()?))
                }
                _ => None,
            },
        })
    }

    pub fn export(&self, format: Format) -> Result<Vec<u8>, Diagnostic> {
        self.prepare_export(format)?.encode()
    }
}

impl PreparedExport<'_> {
    pub fn inspect(&self) -> Inspection<'_> {
        #[cfg(all(feature = "electronics", feature = "brep"))]
        if let Some(model) = self.envelope.as_deref() {
            return Inspection {
                source: self.source,
                model: Some(model),
            };
        }
        self.source.inspect()
    }

    pub fn encode(&self) -> Result<Vec<u8>, Diagnostic> {
        #[cfg(feature = "brep")]
        if let Some(model) = self.inspect().model {
            return match self.format {
                Format::Step => Ok(model.step()?.into_bytes()),
                Format::Stl => model.stl().map_err(Diagnostic::export),
                _ => Err(self.source.module().unsupported(self.format.into())),
            };
        }
        #[cfg(feature = "electronics")]
        if let Some(board) = self.source.board() {
            match self.format {
                Format::KicadPcb => return Ok(board.kicad().into_bytes()),
                Format::Json => {
                    return serde_json::to_vec_pretty(board).map_err(Diagnostic::export);
                }
                _ => {}
            }
        }
        Err(self.source.module().unsupported(self.format.into()))
    }
}

impl<'a> Inspection<'a> {
    pub fn parameters(&self) -> &'a [crate::Parameter] {
        self.source.parameters()
    }

    pub fn details(&self) -> Option<&'a crate::Details> {
        #[cfg(feature = "brep")]
        {
            self.model.map(|model| &model.details)
        }
        #[cfg(not(feature = "brep"))]
        {
            None
        }
    }

    fn title(&self) -> &str {
        match *self.source {
            #[cfg(feature = "brep")]
            Design::Mechanics(ref model) => &model.title,
            #[cfg(feature = "electronics")]
            Design::Board(ref board) => &board.title,
        }
    }

    /// Results apply to the root design only. A nested check cannot clear the whole assembly.
    pub fn verification(&self) -> Value {
        let mut status = json!({"strength":"unsupported", "thermal":"unsupported"});
        #[cfg(feature = "brep")]
        if let Some(model) = self.model {
            status["geometry"] = "passed".into();
            for kind in ["clearance", "no_collisions"] {
                let mut checks = model
                    .details
                    .checks
                    .iter()
                    .filter(|check| check["kind"] == kind && check.get("instance").is_none())
                    .peekable();
                let passed = checks.peek().is_some() && checks.all(|c| c["passed"] == true);
                status[kind] = if passed { "passed" } else { "not_run" }.into();
            }
        }
        #[cfg(feature = "electronics")]
        if self.source.board().is_some() {
            status["electrical"] = "passed".into();
            status["layout"] = "passed".into();
        }
        status
    }

    /// The same fields as `acl info --json`, without the CLI status or output path.
    pub fn report(&self) -> Value {
        let mut report = json!({"module":self.source.module().name, "title":self.title(),
            "parameters":self.parameters(),"verification":self.verification()});
        #[cfg(feature = "brep")]
        if let Some(model) = self.model {
            report["dialect"] = json!(model.dialect);
            report["material"] = json!(model.material);
            report["size_mm"] = json!(model.solid.size_mm());
            report["volume_mm3"] = json!(model.solid.volume_mm3());
            report["holes"] = json!(model.solid.drilled_holes());
            report["solids"] = json!(model.solid.solids());
            report["details"] = json!(model.details);
        }
        #[cfg(feature = "electronics")]
        if let Some(board) = self.source.board()
            && self.details().is_none()
        {
            report["dialect"] = json!("acl 1");
            report["board"] = json!(board);
        }
        report
    }
}

impl fmt::Display for Inspection<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let title = self.title();
        #[cfg(feature = "brep")]
        if let Some(model) = self.model {
            let [x, y, z] = model.solid.size_mm();
            return write!(
                f,
                "{title} ({}) · {x} × {y} × {z} mm · {:.4} mm³ · solids: {}",
                model.dialect,
                model.solid.volume_mm3(),
                model.solid.solids()
            );
        }
        write!(
            f,
            "{title} ({}) · board checks passed",
            self.source.module().name
        )
    }
}
