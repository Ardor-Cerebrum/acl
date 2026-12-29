//! The document envelope is the extension point. A domain owns its grammar,
//! lowering rules and solvers. No source file can load executable plugins.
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
        let (dialect, kind) = header::<Mechanics>(tokens)?;
        Ok(Self {
            domain: Domain::Mechanics,
            dialect,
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
pub const MODULES: &[ModuleInfo] = &[Mechanics::INFO];

pub(crate) trait Module {
    type Output;
    const INFO: ModuleInfo;
    fn compile(input: Input<'_>) -> Result<Self::Output, Diagnostic>;
}

pub(crate) struct Input<'a> {
    pub source: &'a str,
    pub tokens: &'a [Token<'a>],
    pub dialect: String,
    pub kind: &'a str,
    pub path: Option<&'a Path>,
    pub overrides: &'a Overrides,
    pub pose: Option<&'a str>,
}

pub(crate) fn body_start(tokens: &[Token]) -> usize {
    if tokens[2].text == "module" { 5 } else { 3 }
}

fn header<'a, M: Module>(tokens: &'a [Token<'a>]) -> Result<(String, &'a str), Diagnostic> {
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
    if name != M::INFO.name {
        return Err(
            tokens[if explicit { 3 } else { 2 }].error(format!("unsupported ACL module '{name}'"))
        );
    }
    let index = body_start(tokens) - 1;
    let kind = word(index);
    if !M::INFO.kinds.contains(&kind) {
        return Err(tokens[index].error(format!("expected '{}'", M::INFO.kinds.join("' or '"))));
    }
    Ok((format!("{} {}", word(0), word(1)), kind))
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

pub(crate) fn compile<M: Module>(
    source: &str,
    path: Option<&Path>,
    overrides: &Overrides,
    pose: Option<&str>,
) -> Result<M::Output, Diagnostic> {
    let tokens = lex(source)?;
    let (dialect, kind) = header::<M>(&tokens)?;
    if overrides.values().any(|n| !n.is_finite()) {
        return Err(Diagnostic::new("expected finite overrides"));
    }
    M::compile(Input {
        source,
        tokens: &tokens,
        dialect,
        kind,
        path,
        overrides,
        pose,
    })
}

#[cfg(all(test, feature = "brep"))]
mod tests {
    use super::*;
    use crate::language::{Parser, eval};

    #[test]
    fn a_module_can_return_a_dimension_without_a_solid() {
        struct Measure;
        impl Module for Measure {
            type Output = f64;
            const INFO: ModuleInfo = ModuleInfo {
                name: "measure",
                kinds: &["length"],
            };
            fn compile(input: Input<'_>) -> Result<f64, Diagnostic> {
                let mut parser = Parser::new(input.tokens, body_start(input.tokens));
                parser.need("{")?;
                let value = parser.expr()?;
                parser.need("}")?;
                parser.need("")?;
                eval::resolve(&value, &eval::Scope::new(), &mut 100)?.mm()
            }
        }
        let run = |source: &str| compile::<Measure>(source, None, &Overrides::new(), None);
        let source = "acl 1 module measure length { 2 cm + 5 mm }";
        assert_eq!(run(source).unwrap(), 25.);
        assert!(run(&source.replace("5 mm", "5 deg")).is_err());
        assert!(run(&source.replace("measure", "mechanics")).is_err());
        assert!(run(&source.replace("length", "part")).is_err());
        assert!(crate::compile(source, &Overrides::new()).is_err());
    }
}
