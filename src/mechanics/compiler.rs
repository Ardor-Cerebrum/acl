//! ACL owns the grammar, evaluation and assembly constraints. Only the
//! kernel module depends on the solid modelling library.
mod assembly;
mod eval;
mod kernel;
mod project;
mod syntax;

use super::{Body, Details, Frame};
use crate::{Diagnostic, Model, Overrides, Parameter, SourceHeader};
use eval::{Scope, resolve};
use kernel::Geometry;
use project::Project;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    rc::Rc,
};
use syntax::{Args, Expr, Kind, Program, Unit};
type Result<T> = std::result::Result<T, Diagnostic>;

#[derive(Debug, Serialize)]
pub struct Brep {
    pub(super) size: [f64; 3],
    pub(super) volume: f64,
    pub solids: usize,
    #[serde(skip)]
    pub(crate) step: String,
    #[serde(skip)]
    geometry: Geometry,
}

impl Brep {
    pub(crate) fn stl(&self) -> std::result::Result<Vec<u8>, String> {
        self.geometry.stl(self.size)
    }
}

#[derive(Default)]
struct Design {
    title: String,
    scope: Scope,
    geometry: Geometry,
    params: Vec<Parameter>,
    material: Option<String>,
    details: Details,
}
struct Component {
    file: String,
    design: Rc<Design>,
    copies: usize,
}

pub(crate) fn build(
    input: &str,
    tokens: &[crate::lexer::Token],
    path: Option<&Path>,
    header: SourceHeader,
    vars: &Overrides,
    pose: Option<&str>,
) -> Result<Model> {
    let mut project = Project::new(input, path, header.assembly)?;
    let vars = vars
        .iter()
        .map(|(k, v)| (k.clone(), Expr::Num(*v, Unit::Scalar)))
        .collect();
    let mut d = evaluate(
        &mut project,
        syntax::parse(tokens, &header)?,
        &header,
        &vars,
        pose,
    )?;
    d.details.dependencies = project.names();
    d.details.warnings.sort();
    d.details.warnings.dedup();
    let (size, volume, solids) = d.geometry.measure()?;
    let step = d.geometry.step(&d.title)?;
    let solid = Body::Brep(Box::new(Brep {
        size,
        volume,
        solids,
        step,
        geometry: d.geometry,
    }));
    Ok(Model {
        domain: header.domain,
        dialect: header.dialect,
        title: d.title,
        parameters: d.params,
        material: d.material,
        solid,
        details: d.details,
    })
}

fn material(name: &str, a: &Args) -> Result<Value> {
    a.validate(0..=0, &["density", "modulus", "yield", "ultimate"])?;
    let prop = |k, u| a.opt(k).map(|v| v.value(u)).transpose();
    Ok(
        json!({"name":name,"density_g_mm3":prop("density",Unit::Density)?,
        "modulus_mpa":prop("modulus",Unit::Pressure)?,"yield_mpa":prop("yield",Unit::Pressure)?,"ultimate_mpa":prop("ultimate",Unit::Pressure)?}),
    )
}
fn step_info((name, a): &(String, Args)) -> Result<Value> {
    a.validate(
        0..=0,
        &["walls", "infill", "layer", "supports", "process", "stock"],
    )?;
    Ok(
        json!({"operation":name,"process":a.opt("process").map(Expr::text).transpose()?,
        "walls":a.opt("walls").map(Expr::count).transpose()?,
        "infill_percent":a.opt("infill").map(Expr::scalar).transpose()?,
        "layer_mm":a.opt("layer").map(Expr::positive).transpose()?,
        "supports":a.opt("supports").map(Expr::boolean).transpose()?,
        "stock":a.opt("stock").map(Expr::text).transpose()?}),
    )
}
fn evaluate(
    project: &mut Project,
    program: Program,
    header: &SourceHeader,
    vars: &Scope,
    pose: Option<&str>,
) -> Result<Design> {
    let mut d = Design {
        title: program.title,
        ..Design::default()
    };
    let asm = header.assembly;
    d.details.assembly = asm;
    d.details.pose = pose.map(str::to_owned);
    d.details.metadata = json!({"bought":false,"color":null,"designation":null,"center_of_mass_mm":null,"material":null,"mass_g":null,"routes":[],"threads":{}});
    let mut components = BTreeMap::new();
    let mut used = BTreeSet::new();
    let mut part = kernel::Part::default();
    let mut budget = 500_000;
    let mut plan = assembly::Plan::default();
    for stmt in program.body {
        let id = stmt.name;
        let process = || -> Result<()> {
            if !id.is_empty() && !used.insert(id.clone()) {
                return Err(Diagnostic::new(format!("duplicate name '{id}'")));
            }
            let mut val = |e: &Expr| resolve(e, &d.scope, &mut budget);
            let meta = &mut d.details.metadata;
            match stmt.kind {
                Kind::Param(ty, value, range, label) => {
                    let (p, v) = eval::parameter(
                        &id,
                        ty.as_deref(),
                        &val(&value)?,
                        range.as_ref().map(val).transpose()?.as_ref(),
                        label.as_deref(),
                        vars.get(&id),
                    )?;
                    d.params.push(p);
                    d.scope.insert(id.clone(), v);
                }
                Kind::Let(e) => {
                    let binding = if let Expr::Call(n, a) = &e
                        && n == "formula"
                    {
                        a.validate(0..=32, &["is"])?;
                        a.get("is")?;
                        let mut formals = BTreeSet::new();
                        for param in &a.pos {
                            if !formals.insert(param.name()?) {
                                return Err(Diagnostic::new("duplicate formula argument"));
                            }
                        }
                        e
                    } else {
                        let result = val(&e)?;
                        if let Expr::Name(name) = &result
                            && !matches!(name.as_str(), "true" | "false")
                        {
                            return Err(Diagnostic::new(format!("unknown dimension '{name}'")));
                        }
                        result
                    };
                    d.scope.insert(id.clone(), binding);
                }
                Kind::Use(e) => {
                    let v = val(&e)?;
                    let (kind, a) = v.call()?;
                    if !matches!(kind, "part" | "assembly") || a.pos.len() != 1 {
                        return Err(Diagnostic::new(
                            "expected part or assembly with one file name",
                        ));
                    }
                    let file = a.pos[0].text()?;
                    let mut settings = a.named.clone();
                    let copies = if asm {
                        settings
                            .remove("copies")
                            .as_ref()
                            .map(Expr::count)
                            .transpose()?
                            .unwrap_or(1)
                    } else {
                        1
                    };
                    let child = project.load(file, kind == "assembly", &settings)?;
                    for (k, v) in &child.scope {
                        if !k.contains('.') && matches!(v, Expr::Num(..) | Expr::List(_)) {
                            d.scope
                                .insert(format!("{id}.{k}"), eval::copy_value(v, &mut budget)?);
                        }
                    }
                    d.details
                        .warnings
                        .extend(child.details.warnings.iter().cloned());
                    plan.order.push(id.clone());
                    components.insert(
                        id.clone(),
                        Component {
                            design: child,
                            file: file.into(),
                            copies,
                        },
                    );
                }
                Kind::Frame(e) => {
                    let frame = part.frame(&val(&e)?)?;
                    d.details.frames.insert(id.clone(), frame.clone());
                    part.frames.insert(id.clone(), frame);
                }
                Kind::Sketch(p, items) if !asm => {
                    let items = items
                        .iter()
                        .map(|(k, e)| Ok((k.clone(), val(e)?)))
                        .collect::<Result<Vec<_>>>()?;
                    part.sketch(&id, &val(&p)?, items, &mut d.details.warnings)?;
                }
                Kind::Feature(e) if !asm => {
                    let v = val(&e)?;
                    let (op, a) = v.call()?;
                    if op == "import" {
                        a.validate(1..=1, &[])?;
                        let g = match &a.pos[0] {
                            Expr::Text(f) => Geometry::read(&project.step(f)?, &id)?,
                            other => components
                                .get(other.name()?)
                                .ok_or_else(|| Diagnostic::new("unknown component"))?
                                .design
                                .geometry
                                .clone(),
                        };
                        part.import(&id, g)?;
                    } else {
                        part.feature(&id, op, a, &mut d.details)?;
                    }
                }
                Kind::Joint(e) if asm => plan.joints.push((id.clone(), val(&e)?)),
                Kind::Pose(a) if asm => {
                    d.details.poses.push(id.clone());
                    plan.poses
                        .insert(id.clone(), a.expand(&d.scope, &mut budget, 0)?);
                }
                Kind::Fit(e) if asm => plan.fits.push((id.clone(), val(&e)?)),
                Kind::Check(e) if asm => plan.checks.push((stmt.line, stmt.column, val(&e)?)),
                Kind::Check(e) => part.check(&val(&e)?, &mut d.details)?,
                Kind::Material(s, a) if !asm => {
                    meta["material"] = material(&s, &a)?;
                    d.material = Some(s)
                }
                Kind::Mass(e) if !asm => meta["mass_g"] = json!(val(&e)?.value(Unit::Mass)?),
                Kind::Color(targets, s) if !asm => {
                    if !s.starts_with('#')
                        || s.len() != 7
                        || !s[1..].bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        return Err(Diagnostic::new("expected #rrggbb colour"));
                    }
                    if targets.is_empty() {
                        meta["color"] = json!(s)
                    } else {
                        for k in targets {
                            meta["colors"][k] = json!(s)
                        }
                    }
                }
                Kind::Bought if !asm => meta["bought"] = json!(true),
                Kind::Designation(s) if !asm => meta["designation"] = json!(s),
                Kind::Route(steps, m) if !asm => {
                    let steps = steps.iter().map(step_info).collect::<Result<Vec<_>>>()?;
                    if let Some((name, a)) = &m {
                        material(name, a)?;
                    }
                    meta["routes"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"steps":steps,"material":m.map(|p|p.0),"warning":null}));
                }
                _ => {
                    return Err(Diagnostic::new(
                        "statement is not valid for this design type",
                    ));
                }
            }
            Ok(())
        };
        process().map_err(|mut e| {
            if (e.line, e.column) == (1, 1) {
                e.line = stmt.line;
                e.column = stmt.column;
            }
            e
        })?;
    }
    if let Some(k) = vars
        .keys()
        .find(|k| !d.params.iter().any(|p| p.name == **k))
    {
        return Err(Diagnostic::new(format!("unknown parameter '{k}'")));
    }
    d.geometry = if asm {
        plan.build(&components, pose, &mut d.details)?
    } else {
        part.finish()?
    };
    Ok(d)
}
