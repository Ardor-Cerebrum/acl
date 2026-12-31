//! Mechanical statements. Keep the original source location on each operation.
use super::{Args, Expr, Result};
use crate::{language::Parser, lexer::Token};
#[derive(Debug)]
pub(super) struct Statement {
    pub line: usize,
    pub column: usize,
    pub name: String,
    pub kind: Kind,
}
#[derive(Debug)]
pub(super) enum Kind {
    Param(Option<String>, Expr, Option<Expr>, Option<String>),
    Let(Expr),
    Use(Expr),
    Sketch(Expr, Vec<(String, Expr)>),
    Feature(Expr, (usize, usize)),
    Frame(Expr),
    Joint(Expr),
    Fit(Expr),
    Pose(Args),
    Check(Expr),
    Material(String, Args),
    Color(Vec<Expr>, String),
    Bought,
    Designation(String),
    Mass(Expr),
    Com(Expr),
    BuyOption,
    Route {
        steps: Vec<(String, Args)>,
        material: Option<(String, Args)>,
        warning: Option<String>,
        label: Option<String>,
    },
}
pub(super) struct Program {
    pub title: String,
    pub body: Vec<Statement>,
}

pub(super) fn parse(tokens: &[Token], header: &crate::SourceHeader) -> Result<Program> {
    let mut p = Parser::new(tokens, header);
    let title = p.string()?;
    p.need("{")?;
    let mut body = Vec::new();
    while !p.eat("}") {
        let start = p.current();
        let mut name = String::new();
        let kw = p.ident()?;
        let kind = match kw.as_str() {
            "param" => {
                name = p.ident()?;
                let ty = if p.eat(":") { Some(p.ident()?) } else { None };
                if header.dialect == "partdown 2" && ty.is_none() {
                    return Err(start.error("expected explicit parameter type"));
                }
                p.need("=")?;
                let value = p.expr()?;
                let bounds = if p.eat("in") { Some(p.expr()?) } else { None };
                let label = if p.quoted() { Some(p.string()?) } else { None };
                Kind::Param(ty, value, bounds, label)
            }
            "sketch" => {
                name = p.ident()?;
                p.need("on")?;
                let plane = p.expr()?;
                p.need("{")?;
                let mut items = Vec::new();
                while !p.eat("}") {
                    let id = p.ident()?;
                    p.need("=")?;
                    items.push((id, p.expr()?));
                }
                Kind::Sketch(plane, items)
            }
            "let" | "use" | "frame" | "joint" | "fit" | "pose" => {
                name = p.ident()?;
                p.need("=")?;
                match kw.as_str() {
                    "let" => Kind::Let(p.expr()?),
                    "use" => Kind::Use(p.expr()?),
                    "frame" => Kind::Frame(p.expr()?),
                    "joint" => Kind::Joint(p.expr()?),
                    "fit" => Kind::Fit(p.expr()?),
                    _ => {
                        p.need("[")?;
                        Kind::Pose(p.pose()?)
                    }
                }
            }
            "check" => Kind::Check(p.expr()?),
            "material" => {
                let (s, a) = p.material()?;
                Kind::Material(s, a)
            }
            "bought" => Kind::Bought,
            "or" if p.eat("bought") => Kind::BuyOption,
            "com" => Kind::Com(p.expr()?),
            "designation" => Kind::Designation(p.string()?),
            "mass" => Kind::Mass(p.expr()?),
            "color" => {
                let mut subjects = Vec::new();
                if !p.quoted() {
                    loop {
                        let name = p.reference()?;
                        subjects.push(if p.at("(") {
                            Expr::Call(name, p.options()?)
                        } else {
                            Expr::Name(name)
                        });
                        if !p.eat("+") {
                            break;
                        }
                    }
                }
                Kind::Color(subjects, p.string()?)
            }
            "or" | "made" => {
                if kw == "or" {
                    p.need("made")?
                }
                p.need("by")?;
                let mut steps = Vec::new();
                loop {
                    let op = if p.quoted() { p.string()? } else { p.ident()? };
                    steps.push((op, p.options()?));
                    if !p.eat("then") {
                        break;
                    }
                }
                let label = if header.dialect == "partdown 2" && p.eat("as") {
                    Some(p.string()?)
                } else {
                    None
                };
                let mut material = None;
                let mut warning = None;
                while p.eat(",") {
                    match p.ident()?.as_str() {
                        "material" if material.is_none() => material = Some(p.material()?),
                        "warning" if warning.is_none() => warning = Some(p.string()?),
                        _ => return Err(p.current().error("expected one material or warning")),
                    }
                }
                Kind::Route {
                    steps,
                    material,
                    warning,
                    label,
                }
            }
            _ => {
                name = kw;
                p.need("=")?;
                let op = p.current();
                Kind::Feature(p.expr()?, (op.line, op.column))
            }
        };
        body.push(Statement {
            line: start.line,
            column: start.column,
            name,
            kind,
        });
    }
    if !p.at("") {
        return Err(p.current().error("unexpected input"));
    }
    Ok(Program { title, body })
}
impl Parser<'_> {
    fn material(&mut self) -> Result<(String, Args)> {
        Ok((self.string()?, self.options()?))
    }
    fn pose(&mut self) -> Result<Args> {
        let mut values = Args::default();
        while !self.eat("]") {
            let t = self.current();
            let key = self.reference()?;
            self.need(":")?;
            if values.named.insert(key.clone(), self.expr()?).is_some() {
                return Err(t.error(format!("duplicate pose coordinate '{key}'")));
            }
            if !self.eat(",") {
                self.need("]")?;
                break;
            }
        }
        Ok(values)
    }
}
