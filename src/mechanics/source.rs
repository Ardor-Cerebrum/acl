//! Token-aware translation at the mechanics boundary. Strings and comments are
//! data. Never remove unknown features to obtain a successful compilation.
use super::{Diagnostic, Result};
use crate::{
    SourceHeader,
    lexer::{Token, lex},
};
use partup::ast::{Expr, ExprKind, Op, Unit};
use std::{collections::BTreeMap, ops::Range};

mod helical;
mod profiles;
type Tokens<'a> = &'a [Token<'a>];

fn number(input: Tokens<'_>, length: bool) -> Option<f64> {
    let value: f64 = input.first()?.text.parse().ok()?;
    let factor = match input {
        [_] => 1.,
        [_, unit] if length => match unit.text {
            "mm" => 1.,
            "cm" => 10.,
            "inch" => 25.4,
            "m" => 1000.,
            _ => return None,
        },
        _ => return None,
    };
    let n = value * factor;
    (n.is_finite() && n > 0. && n <= 1_000_000.).then_some(n)
}

fn field<'a>(args: &[Tokens<'a>], key: &str) -> Option<Tokens<'a>> {
    let mut matches = args
        .iter()
        .filter(|a| a.len() >= 3 && a[0].text == key && a[1].text == ":");
    let value = &matches.next()?[2..];
    matches.next().is_none().then_some(value)
}

type Files = BTreeMap<String, String>;
type Edits = Vec<(Range<usize>, String)>;

fn span(tokens: &[Token]) -> Range<usize> {
    let last = tokens.last().unwrap();
    tokens[0].start..last.start + last.text.len()
}

fn rewrite(src: &str, mut edits: Edits) -> Result<String> {
    edits.sort_by_key(|e| e.0.start);
    let mut pos = 0;
    let mut out = String::new();
    for (range, value) in edits {
        if range.start < pos {
            return Err(Diagnostic::new("overlapping source edits"));
        }
        out.push_str(&src[pos..range.start]);
        out.push_str(&value);
        pos = range.end;
        if out.len() > 2 * 1024 * 1024 {
            return Err(Diagnostic::new("expanded document too large"));
        }
    }
    out.push_str(&src[pos..]);
    Ok(out)
}

// The engine expects its own file extensions. Only references to already
// staged ACL inputs receive temporary names, never strings in annotations.
pub(super) fn translate_paths(src: &str, aliases: &BTreeMap<String, String>) -> Result<String> {
    let mut edits = Edits::new();
    if !aliases.is_empty() {
        for w in lex(src)?.windows(3) {
            if matches!(w[0].text, "part" | "assembly")
                && w[1].text == "("
                && w[2].text.starts_with('"')
            {
                let name: String = serde_json::from_str(w[2].text)
                    .map_err(|_| w[2].error("invalid sibling path"))?;
                if let Some(mapped) = aliases.get(&name) {
                    edits.push((span(&w[2..3]), format!("\"{mapped}\"")));
                }
            }
        }
    }
    rewrite(src, edits)
}

pub(super) fn lower(
    src: &str,
    files: &Files,
    pose: Option<&str>,
    warnings: &mut Vec<String>,
) -> Result<String> {
    let tokens = lex(src)?;
    let header = SourceHeader::read(&tokens)?;
    let mut edits = Edits::new();
    if header.dialect == "acl 1" {
        edits.push((span(&tokens[..1]), "partdown".into()));
        edits.push((span(&tokens[1..2]), "3".into()));
        if tokens[2].text == "module" {
            for token in &tokens[2..4] {
                edits.push((span(&[*token]), " ".repeat(token.text.len())));
            }
        }
    }
    if header.assembly {
        link_dimensions(&tokens, files, &mut edits)?;
        if let Some(name) = pose {
            select_pose(src, &tokens, name, &mut edits)?;
        }
    } else {
        if header.dialect != "partdown 2" {
            helical::expand(&tokens, &mut edits, warnings)?;
            profiles::expand(src, &tokens, &mut edits, warnings)?;
        }
        for w in tokens.windows(10) {
            if w[0].text == "edges"
                && w[1].text == "("
                && w[3].text == "."
                && w[4].text == "start"
                && w[5].text == ","
                && w[6].text == w[2].text
                && w[7].text == "."
                && w[8].text == "walls"
                && w[9].text == ")"
            {
                edits.push((span(&w[8..9]), "sides".into()));
                warnings.push(format!(
                    "{}: mapped start/walls rim selector to start/sides",
                    w[2].text
                ));
            }
        }
        for w in tokens.windows(3) {
            if w[0].text == "font" && w[1].text == ":" && w[2].text == "sans" {
                edits.push((span(&w[2..3]), "bold".into()));
                warnings.push("Text uses the bundled bold sans face. Glyph geometry can differ from the source renderer.".into());
            }
        }
    }
    rewrite(src, edits)
}

// Split a bracketed argument list only at its own nesting level.
fn args<'a, 's>(tokens: &'a [Token<'s>]) -> Result<(Vec<&'a [Token<'s>]>, usize)> {
    let mut start = 1;
    let mut depth = 0;
    let mut result = Vec::new();
    for (i, t) in tokens.iter().enumerate().skip(1) {
        match t.text {
            ")" | "]" if depth == 0 => {
                if start < i {
                    result.push(&tokens[start..i]);
                }
                return Ok((result, i));
            }
            "(" | "[" => depth += 1,
            ")" | "]" => depth -= 1,
            "," if depth == 0 => {
                if start == i {
                    return Err(t.error("empty argument"));
                }
                result.push(&tokens[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    Err(tokens[0].error("unterminated argument list"))
}

// A selected named pose replaces only independent joint coordinates. The
// backend still evaluates original limits, followers and design checks.
fn select_pose(src: &str, tokens: &[Token], name: &str, edits: &mut Edits) -> Result<()> {
    let mut values = BTreeMap::new();
    let mut found = false;
    for (i, w) in tokens.windows(4).enumerate() {
        if w[0].text == "pose" && w[1].text == name && w[2].text == "=" && w[3].text == "[" {
            if found {
                return Err(w[0].error("duplicate pose"));
            }
            found = true;
            for arg in args(&tokens[i + 3..])?.0 {
                if arg.len() < 3 || arg[1].text != ":" {
                    return Err(arg[0].error("expected joint: value"));
                }
                if values.insert(arg[0].text, &src[span(&arg[2..])]).is_some() {
                    return Err(arg[0].error("duplicate joint coordinate in pose"));
                }
            }
        }
    }
    if !found {
        return Err(Diagnostic::new(format!("unknown pose '{name}'")));
    }
    for (i, w) in tokens.windows(5).enumerate() {
        if w[0].text != "joint" || w[2].text != "=" || w[4].text != "(" {
            continue;
        }
        let Some(value) = values.remove(w[1].text) else {
            continue;
        };
        let (fields, end) = args(&tokens[i + 4..])?;
        if fields.iter().any(|f| f[0].text == "follows") {
            return Err(w[1].error("pose must drive independent joints"));
        }
        if let Some(at) = fields
            .iter()
            .find(|f| f[0].text == "at" && f.len() > 2 && f[1].text == ":")
        {
            edits.push((span(&at[2..]), value.into()));
        } else {
            let pos = tokens[i + 4 + end].start;
            edits.push((pos..pos, format!(", at: {value}")));
        }
    }
    if !values.is_empty() {
        return Err(Diagnostic::new("pose references unknown joint"));
    }
    Ok(())
}

// Assembly lets can reference scalar dimensions declared by a sibling. Expand
// only scalar syntax from the parsed AST, never splice raw source fragments.
fn link_dimensions(tokens: &[Token], files: &Files, edits: &mut Edits) -> Result<()> {
    let mut imports = BTreeMap::new();
    let mut in_let = false;
    let mut budget = 8192;
    for (i, t) in tokens.iter().enumerate() {
        if matches!(
            t.text,
            "use" | "param" | "joint" | "pose" | "fit" | "frame" | "check" | "let"
        ) {
            in_let = t.text == "let";
        }
        if t.text == "use"
            && i + 6 < tokens.len()
            && tokens[i + 3].text == "part"
            && tokens[i + 6].text == ")"
        {
            let file: String = serde_json::from_str(tokens[i + 5].text)
                .map_err(|_| t.error("invalid part path"))?;
            imports.insert(tokens[i + 1].text, file);
        }
        if in_let
            && i + 2 < tokens.len()
            && tokens[i + 1].text == "."
            && let Some(file) = imports.get(t.text)
        {
            let value = resolve(files, file, tokens[i + 2].text, 0, &mut budget)
                .map_err(|e| t.error(format!("{}.{}: {e}", t.text, tokens[i + 2].text)))?;
            edits.push((span(&tokens[i..i + 3]), value));
        }
    }
    Ok(())
}

fn resolve(
    files: &Files,
    file: &str,
    name: &str,
    depth: usize,
    budget: &mut usize,
) -> Result<String> {
    if depth > 48 || *budget == 0 {
        return Err(Diagnostic::new("dimension expansion limit exceeded"));
    }
    let src = files
        .get(file)
        .ok_or_else(|| Diagnostic::new(format!("missing part {file}")))?;
    let part = partup::parse(src).map_err(Diagnostic::new)?;
    let binding = part
        .bindings
        .iter()
        .find(|b| b.name == name)
        .ok_or_else(|| Diagnostic::new(format!("unknown dimension {name}")))?;
    scalar(files, file, &part, &binding.value, depth + 1, budget)
}

fn scalar(
    files: &Files,
    file: &str,
    part: &partup::ast::Part,
    e: &Expr,
    depth: usize,
    budget: &mut usize,
) -> Result<String> {
    if depth > 48 || *budget == 0 {
        return Err(Diagnostic::new("dimension expansion limit exceeded"));
    }
    *budget -= 1;
    let child = |expr: &Expr, b: &mut usize| scalar(files, file, part, expr, depth + 1, b);
    match &e.kind {
        ExprKind::Number(n) => Ok(n.to_string()),
        ExprKind::Quantity(n, u) => {
            let unit = match u {
                Unit::Mm => "mm",
                Unit::Cm => "cm",
                Unit::Metre => "m",
                Unit::Inch => "inch",
                Unit::Degree => "deg",
                Unit::Radian => "rad",
                Unit::Gram => "g",
                Unit::Kilogram => "kg",
            };
            Ok(format!("{n} {unit}"))
        }
        ExprKind::Reference(id) => {
            if let Some((alias, field)) = id.split_once('.') {
                let link = part
                    .imports
                    .iter()
                    .find(|x| x.alias == alias && x.arguments.is_empty())
                    .ok_or_else(|| Diagnostic::new("expected a plain sibling reference"))?;
                resolve(files, &link.file, field, depth + 1, budget)
            } else {
                resolve(files, file, id, depth + 1, budget)
            }
        }
        ExprKind::Binary(a, op, b) => {
            let op = match op {
                Op::Add => "+",
                Op::Subtract => "-",
                Op::Multiply => "*",
                Op::Divide => "/",
            };
            Ok(format!(
                "({} {op} {})",
                child(a, budget)?,
                child(b, budget)?
            ))
        }
        ExprKind::Negate(a) => Ok(format!("(-{})", child(a, budget)?)),
        _ => Err(Diagnostic::new(
            "unsupported component expression in assembly",
        )),
    }
}
