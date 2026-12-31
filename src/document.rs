//! The document envelope is the extension point. A domain owns its grammar,
//! lowering rules and solvers. No source file can load executable plugins.
#[cfg(feature = "electronics")]
use crate::electronics::Electronics;
#[cfg(feature = "brep")]
use crate::mechanics::Mechanics;
use crate::{
    Design, Diagnostic, ErrorCode, Format, Overrides,
    lexer::{Token, lex},
};
use serde::Serialize;
use std::{fs::File, io::Read, path::Path};

#[derive(Debug, Copy, Clone, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Domain {
    #[cfg(feature = "brep")]
    Mechanics,
    #[cfg(feature = "electronics")]
    Electronics,
}

#[derive(Debug, PartialEq)]
pub struct SourceHeader {
    pub dialect: String,
    pub domain: Domain,
    pub assembly: bool,
}

impl SourceHeader {
    pub fn kind(&self) -> &'static str {
        match self.domain {
            #[cfg(feature = "brep")]
            Domain::Mechanics if self.assembly => "assembly",
            #[cfg(feature = "brep")]
            Domain::Mechanics => "part",
            #[cfg(feature = "electronics")]
            Domain::Electronics => "board",
        }
    }

    pub fn parse(source: &str) -> Result<Self, Diagnostic> {
        Self::read(&lex(source)?)
    }

    pub(crate) fn read(tokens: &[Token]) -> Result<Self, Diagnostic> {
        let word = |i: usize| tokens.get(i).map_or("", |t| t.text);
        let dialect = format!("{} {}", word(0), word(1));
        let info = if word(2) == "module" {
            if dialect != "acl 1" {
                return Err(tokens[0].error("a module selector requires acl 1"));
            }
            ModuleInfo::find(word(3))
                .map_err(|e| e.at_statement(tokens[3].line, tokens[3].column))?
        } else {
            ModuleInfo::find("mechanics")?
        };
        if !info.inputs.contains(&dialect.as_str()) {
            return Err(tokens[0].error(format!("expected {}", info.inputs.join(" or "))));
        }
        let index = body_start(tokens) - 1;
        let kind = word(index);
        if !info.kinds.contains(&kind) {
            return Err(tokens[index]
                .error(format!("expected '{}'", info.kinds.join("' or '")))
                .choices(info.kinds));
        }
        Ok(Self {
            domain: info.domain,
            dialect,
            assembly: kind == "assembly",
        })
    }
}

/// Metadata and the compiler come from the same statically linked module.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct ModuleInfo {
    #[serde(skip)]
    pub domain: Domain,
    pub name: &'static str,
    pub kinds: &'static [&'static str],
    /// Source dialects accepted by this module. A header alone does not guarantee
    /// support for every operation in a given dialect.
    pub inputs: &'static [&'static str],
    pub operations: &'static [&'static str],
    pub checks: &'static [&'static str],
    pub outputs: &'static [Format],
    #[serde(skip)]
    pub guide: &'static str,
}

impl ModuleInfo {
    pub fn find(name: &str) -> Result<&'static Self, Diagnostic> {
        MODULES.iter().find(|m| m.name == name).ok_or_else(|| {
            let err = if name == "mechanics" && !cfg!(feature = "brep") {
                Diagnostic::new("mechanics requires the brep feature")
                    .code(ErrorCode::UnavailableCapability)
            } else if name == "electronics" && !cfg!(feature = "electronics") {
                Diagnostic::new("boards require the electronics feature")
                    .code(ErrorCode::UnavailableCapability)
            } else {
                Diagnostic::new(format!("unsupported ACL module '{name}'"))
            };
            err.choices(MODULES.iter().map(|m| m.name))
        })
    }
}

#[cfg(any(feature = "brep", feature = "electronics"))]
pub const DEFAULT_MODULE: &ModuleInfo = &MODULES[0];
pub const MODULES: &[ModuleInfo] = &[
    #[cfg(feature = "brep")]
    Mechanics::INFO,
    #[cfg(feature = "electronics")]
    Electronics::INFO,
];

pub(crate) trait Module {
    type Output;
    const INFO: ModuleInfo;
    fn compile(input: Input<'_>) -> Result<Self::Output, Diagnostic>;
}

pub(crate) struct Input<'a> {
    #[cfg(feature = "brep")]
    pub source: &'a str,
    pub tokens: &'a [Token<'a>],
    pub header: SourceHeader,
    #[cfg(feature = "brep")]
    pub path: Option<&'a Path>,
    pub overrides: &'a Overrides,
    pub pose: Option<&'a str>,
    #[cfg(feature = "brep")]
    pub project: Option<&'a mut crate::mechanics::Project>,
}

pub(crate) fn body_start(tokens: &[Token]) -> usize {
    if tokens[2].text == "module" { 5 } else { 3 }
}

pub(crate) const MAX_SOURCE_BYTES: usize = 1024 * 1024;

pub(crate) fn read(path: &Path) -> Result<String, Diagnostic> {
    let mut text = String::new();
    if !path.metadata().map_err(Diagnostic::new)?.is_file() {
        return Err(Diagnostic::new("expected a regular file"));
    }
    File::open(path)
        .map_err(Diagnostic::new)?
        .take(MAX_SOURCE_BYTES as u64 + 1)
        .read_to_string(&mut text)
        .map_err(Diagnostic::new)?;
    if text.len() > MAX_SOURCE_BYTES {
        return Err(Diagnostic::new("source exceeds 1 MiB"));
    }
    Ok(text)
}

pub(crate) fn parse<'a>(
    source: &'a str,
    overrides: &Overrides,
) -> Result<(Vec<Token<'a>>, SourceHeader), Diagnostic> {
    let tokens = lex(source)?;
    let header = SourceHeader::read(&tokens)?;
    if overrides.values().any(|n| !n.is_finite()) {
        return Err(Diagnostic::new("expected finite overrides"));
    }
    Ok((tokens, header))
}

pub(crate) fn compile(
    source: &str,
    _path: Option<&Path>,
    overrides: &Overrides,
    pose: Option<&str>,
) -> Result<Design, Diagnostic> {
    let (tokens, header) = parse(source, overrides)?;
    evaluate(Input {
        #[cfg(feature = "brep")]
        source,
        tokens: &tokens,
        header,
        #[cfg(feature = "brep")]
        path: _path,
        overrides,
        pose,
        #[cfg(feature = "brep")]
        project: None,
    })
}

pub(crate) fn evaluate(input: Input<'_>) -> Result<Design, Diagnostic> {
    match input.header.domain {
        #[cfg(feature = "brep")]
        Domain::Mechanics => Mechanics::compile(input)
            .map(Box::new)
            .map(Design::Mechanics),
        #[cfg(feature = "electronics")]
        Domain::Electronics => Electronics::compile(input).map(Design::Board),
    }
}
