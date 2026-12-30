//! The document envelope is the extension point. A domain owns its grammar,
//! lowering rules and solvers. No source file can load executable plugins.
use crate::Design;
#[cfg(feature = "electronics")]
use crate::electronics::Electronics;
use crate::{
    Diagnostic, Overrides,
    lexer::{Token, lex},
    mechanics::Mechanics,
};
use serde::Serialize;
use std::{fs::File, io::Read, path::Path};

#[derive(Debug, Copy, Clone, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Domain {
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
            Domain::Mechanics if self.assembly => "assembly",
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
        match (word(0), word(1)) {
            ("acl", "1") => {}
            ("partdown", "2" | "3") if word(2) != "module" => {}
            _ => return Err(tokens[0].error("expected acl 1, partdown 2 or partdown 3")),
        }
        let explicit = word(2) == "module";
        let name = if explicit {
            word(3)
        } else {
            Mechanics::INFO.name
        };
        let (domain, info) = match name {
            n if n == Mechanics::INFO.name => (Domain::Mechanics, Mechanics::INFO),
            #[cfg(feature = "electronics")]
            n if n == Electronics::INFO.name => (Domain::Electronics, Electronics::INFO),
            _ => {
                return Err(tokens[if explicit { 3 } else { 2 }]
                    .error(format!("unsupported ACL module '{name}'"))
                    .choices(MODULES.iter().map(|m| m.name)));
            }
        };
        let index = body_start(tokens) - 1;
        let kind = word(index);
        if !info.kinds.contains(&kind) {
            return Err(tokens[index]
                .error(format!("expected '{}'", info.kinds.join("' or '")))
                .choices(info.kinds));
        }
        Ok(Self {
            domain,
            dialect: format!("{} {}", word(0), word(1)),
            assembly: kind == "assembly",
        })
    }
}

/// Metadata and the compiler come from the same statically linked module.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct ModuleInfo {
    pub name: &'static str,
    pub kinds: &'static [&'static str],
}
pub const MODULES: &[ModuleInfo] = &[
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
    pub source: &'a str,
    pub tokens: &'a [Token<'a>],
    pub header: SourceHeader,
    pub path: Option<&'a Path>,
    pub overrides: &'a Overrides,
    pub pose: Option<&'a str>,
}

pub(crate) fn body_start(tokens: &[Token]) -> usize {
    if tokens[2].text == "module" { 5 } else { 3 }
}

pub(crate) fn read(path: &Path) -> Result<String, Diagnostic> {
    let mut text = String::new();
    if !path.metadata().map_err(Diagnostic::new)?.is_file() {
        return Err(Diagnostic::new("expected a regular file"));
    }
    File::open(path)
        .map_err(Diagnostic::new)?
        .take(1024 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(Diagnostic::new)?;
    if text.len() > 1024 * 1024 {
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
    path: Option<&Path>,
    overrides: &Overrides,
    pose: Option<&str>,
) -> Result<Design, Diagnostic> {
    let (tokens, header) = parse(source, overrides)?;
    let input = Input {
        source,
        tokens: &tokens,
        header,
        path,
        overrides,
        pose,
    };
    match input.header.domain {
        Domain::Mechanics => Mechanics::compile(input)
            .map(Box::new)
            .map(Design::Mechanics),
        #[cfg(feature = "electronics")]
        Domain::Electronics => Electronics::compile(input).map(Design::Board),
    }
}
