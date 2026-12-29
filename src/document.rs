//! The document envelope is the extension point. A domain owns its grammar,
//! lowering rules and solvers. No source file can load executable plugins.
use crate::{
    Diagnostic, Model, Overrides,
    lexer::{Token, lex},
    parser,
};
use serde::Serialize;
use std::{fs::File, io::Read, path::Path};

#[derive(Debug, Copy, Clone, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Domain {
    Mechanics,
}

#[derive(Debug, PartialEq)]
pub struct SourceHeader {
    pub dialect: String,
    pub domain: Domain,
    pub assembly: bool,
}

impl SourceHeader {
    pub fn parse(source: &str) -> Result<Self, Diagnostic> {
        Self::read(&lex(source)?)
    }

    pub(crate) fn read(tokens: &[Token]) -> Result<Self, Diagnostic> {
        let word = |i: usize| tokens.get(i).map_or("", |t| t.text);
        match (word(0), word(1)) {
            ("acl", "1") | ("partdown", "2" | "3") => {}
            _ => return Err(tokens[0].error("expected acl 1, partdown 2 or partdown 3")),
        }
        let mut i = 2;
        if word(0) == "acl" && word(i) == "module" {
            if word(i + 1) != "mechanics" {
                return Err(
                    tokens[i + 1].error(format!("unsupported ACL module '{}'", word(i + 1)))
                );
            }
            i += 2;
        }
        let assembly = match word(i) {
            "assembly" => true,
            "part" => false,
            _ => return Err(tokens[i].error("expected 'part' or 'assembly'")),
        };
        Ok(Self {
            domain: Domain::Mechanics,
            dialect: format!("{} {}", word(0), word(1)),
            assembly,
        })
    }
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

pub(crate) fn compile(
    source: &str,
    path: Option<&Path>,
    overrides: &Overrides,
    pose: Option<&str>,
) -> Result<Model, Diagnostic> {
    let tokens = lex(source)?;
    let header = SourceHeader::read(&tokens)?;
    if pose.is_some() && !header.assembly {
        return Err(Diagnostic::new("pose requires an assembly"));
    }
    if overrides.values().any(|n| !n.is_finite()) {
        return Err(Diagnostic::new("expected finite overrides"));
    }
    #[cfg(not(feature = "brep"))]
    {
        let _ = path;
        parser::compile(&tokens, overrides)
    }
    #[cfg(feature = "brep")]
    match header.domain {
        Domain::Mechanics => {
            if !header.assembly {
                // Keep the original exact prism writer and diagnostics for its grammar.
                match parser::compile(&tokens, overrides) {
                    Ok(m) => return Ok(m),
                    Err(e) if parser::prism_syntax(&tokens) => return Err(e),
                    Err(native) if native.message.starts_with("unsupported operation") => {
                        return crate::mechanics::build(
                            source, &tokens, path, header, overrides, pose,
                        )
                        .map_err(|e| {
                            if e.message.starts_with("unsupported solid operation") {
                                native
                            } else {
                                e
                            }
                        });
                    }
                    _ => {}
                }
            }
            crate::mechanics::build(source, &tokens, path, header, overrides, pose)
        }
    }
}
