mod assembly;
use crate::language::{Args, Expr, Unit, eval};
use crate::schema::mechanics as schema;
use crate::{Warning, WarningCode};
mod kernel;
mod preview;
pub use preview::{Preview, PreviewFraming, RenderedPreview, View};
mod project;
mod session;
mod spline;
mod syntax;
pub use assembly::scene;
pub use session::{AssemblySession, AssemblyState};

use super::{Details, Frame};
use crate::{Diagnostic, Model, Parameter, SourceHeader, document::Input};
use eval::{Scope, resolve};
use kernel::Geometry;
pub(crate) use project::Project;
pub use project::{Dependencies, Dependency};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    rc::Rc,
};
use syntax::{Kind, Program};
type Result<T> = std::result::Result<T, Diagnostic>;

#[derive(Debug, Serialize)]
pub struct Brep {
    size: [f64; 3],
    volume: f64,
    pub solids: usize,
    #[serde(skip)]
    geometry: Geometry,
    #[serde(skip)]
    face_colors: kernel::FaceColors,
}

impl Brep {
    pub fn size_mm(&self) -> [f64; 3] {
        self.size
    }
    pub fn volume_mm3(&self) -> f64 {
        self.volume
    }
    pub fn solids(&self) -> usize {
        self.solids
    }
    /// Only a profile with checked, disjoint through holes has an exact count.
    pub fn drilled_holes(&self) -> Option<usize> {
        self.geometry.drilled_holes()
    }

    pub fn is_sampled(&self) -> bool {
        self.geometry.sampled()
    }

    pub(crate) fn step(&self, name: &str) -> Result<String> {
        self.geometry.step(name)
    }

    pub(crate) fn stl(&self) -> std::result::Result<Vec<u8>, String> {
        self.geometry.stl(self.size)
    }
}

#[derive(Default)]
struct Design {
    title: String,
    file: String,
    preserves_thread_hand: bool,
    features: BTreeMap<String, (usize, usize)>,
    face_colors: kernel::FaceColors,
    scope: Scope,
    geometry: Geometry,
    params: Vec<Parameter>,
    imports: Dependencies,
    #[cfg(feature = "electronics")]
    board: Option<Box<crate::electronics::Board>>,
    mesh: std::cell::OnceCell<std::sync::Arc<scene::Mesh>>,
    material: Option<String>,
    details: Details,
    mechanism: Option<assembly::Mechanism>,
}
impl Design {
    fn parameters(&self) -> &[Parameter] {
        #[cfg(feature = "electronics")]
        if let Some(board) = &self.board {
            return &board.parameters;
        }
        &self.params
    }
}
struct Component {
    line: usize,
    column: usize,
    design: Rc<Design>,
    copies: usize,
    mirror: Option<String>,
}

pub(super) fn build(mut input: Input<'_>) -> Result<Model> {
    let d = load(&mut input, None)?;
    model(d, input.header)
}

fn model(mut d: Design, header: SourceHeader) -> Result<Model> {
    d.mechanism = None;
    let (size, volume, solids) = d.geometry.measure()?;
    let solid = Box::new(Brep {
        size,
        volume,
        solids,
        geometry: d.geometry,
        face_colors: d.face_colors,
    });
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

fn load(input: &mut Input<'_>, drives: Option<&Args>) -> Result<Design> {
    if input.header.assembly && input.path.is_none() {
        return Err(Diagnostic::new(
            "expected 'part' without imports on stdin. Use a file for a project",
        ));
    }
    let mut local;
    let project = match input.project.as_deref_mut() {
        Some(project) => project,
        None => {
            local = Project::new(input.source, input.path)?;
            &mut local
        }
    };
    let vars = input
        .overrides
        .iter()
        .map(|(k, v)| (k.clone(), Expr::Num(*v, Unit::Bare)))
        .collect();
    let mut d = evaluate(
        project,
        syntax::parse(input.tokens, &input.header)?,
        &input.header,
        &vars,
        Some(assembly::Motion {
            pose: input.pose,
            drives,
        }),
        input.path,
        false,
    )?;
    d.details.dependencies = project.names();
    project.roots = std::mem::take(&mut d.imports);
    finish_diagnostics(&mut d.details);
    Ok(d)
}

fn finish_diagnostics(details: &mut Details) {
    details.diagnostics.sort();
    details.diagnostics.dedup();
    details.warnings = details
        .diagnostics
        .iter()
        .map(|w| w.message.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
}

fn record_check(
    details: &mut Details,
    mut check: Value,
    file: Option<&Path>,
    line: usize,
    column: usize,
) {
    check["file"] = json!(file.and_then(Path::file_name).map(|s| s.to_string_lossy()));
    check["line"] = line.into();
    check["column"] = column.into();
    if check["status"].is_null() {
        check["status"] = "passed".into();
    }
    check["passed"] = (check["status"] == "passed").into();
    details.checks.push(check);
}

fn check_error(expr: &Expr, err: Diagnostic) -> Diagnostic {
    if err.check.is_some() {
        return err.code(crate::ErrorCode::CheckFailed);
    }
    let kind = match expr {
        Expr::Call(name, _) => Some(name.as_str()),
        Expr::Binary(_, l, r) => Some(match (l.as_ref(), r.as_ref()) {
            (Expr::Call(name, _), _) | (_, Expr::Call(name, _)) => name.as_str(),
            _ => "comparison",
        }),
        _ => None,
    };
    let status = if err.code == crate::ErrorCode::UnavailableCapability {
        "unsupported"
    } else {
        "not_run"
    };
    err.with_check(json!({"kind":kind, "status":status}))
}

fn compare(kind: &str, op: &str, (a, unit): (f64, Unit), limit: &Expr) -> Result<Value> {
    let b = limit.value(unit)?;
    let passed = match op {
        "<" => a < b,
        "<=" => a <= b,
        ">" => a > b,
        ">=" => a >= b,
        _ => return Err(Diagnostic::new("unknown comparison")),
    };
    let mut check = json!({"kind":kind,"measured":a,"limit":b,
        "unit":format!("{unit:?}"),"name":op,"symbol":unit.symbol()});
    if !passed {
        check["status"] = "failed".into();
        return Err(
            Diagnostic::new(format!("design check failed: {a} {op} {b}")).with_check(check),
        );
    }
    Ok(check)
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
        &[
            "walls",
            "infill",
            "layer",
            "supports",
            "process",
            "stock",
            "piece",
            "multicolor",
        ],
    )?;
    Ok(
        json!({"operation":name,"process":a.opt("process").map(Expr::text).transpose()?,
        "walls":a.opt("walls").map(Expr::count).transpose()?,
        "infill_percent":a.opt("infill").map(Expr::scalar).transpose()?,
        "layer_mm":a.opt("layer").map(Expr::positive).transpose()?,
        "supports":a.opt("supports").map(Expr::boolean).transpose()?,
        "multicolor":a.opt("multicolor").map(Expr::boolean).transpose()?,
        "piece":a.opt("piece").map(Expr::text).transpose()?,
        "stock":a.opt("stock").map(Expr::text).transpose()?}),
    )
}

fn evaluate(
    project: &mut Project,
    program: Program,
    header: &SourceHeader,
    vars: &Scope,
    motion: Option<assembly::Motion<'_>>,
    path: Option<&Path>,
    mirrored: bool,
) -> Result<Design> {
    let drill_profile = kernel::can_sweep_plate(&program);
    let mut d = Design {
        title: program.title,
        file: path
            .and_then(Path::file_name)
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        ..Design::default()
    };
    let asm = header.assembly;
    d.details.assembly = asm;
    d.details.metadata = json!({"bought":false,"color":null,"designation":null,"center_of_mass_mm":null,"material":null,"mass_g":null,"routes":[],"threads":{}});
    let mut components = BTreeMap::new();
    let mut parts = Vec::new();
    let mut used = BTreeSet::new();
    let mut part = kernel::Part::default();
    let mut budget = 500_000;
    let mut plan = assembly::Plan {
        source: path.map(Path::to_owned),
        pose_only: project.pose_only,
        ..Default::default()
    };
    for stmt in program.body {
        let start = d.details.diagnostics.len();
        let id = stmt.name;
        let process = || -> Result<()> {
            if !id.is_empty() && !used.insert(id.clone()) {
                return Err(Diagnostic::new(format!("duplicate name '{id}'")));
            }
            let mut val = |e: &Expr| resolve(e, &d.scope, &mut budget);
            let meta = &mut d.details.metadata;
            match stmt.kind {
                Kind::Param(ty, value, range, label) => {
                    let value = val(&value)?;
                    let range = range.as_ref().map(val).transpose()?;
                    let (p, v) = eval::parameter(
                        &id,
                        ty.as_deref(),
                        &value,
                        range.as_ref(),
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
                    if kind == "board" && !cfg!(feature = "electronics") {
                        return Err(Diagnostic::new(
                            "board imports require the electronics feature",
                        )
                        .code(crate::ErrorCode::UnavailableCapability)
                        .choices(["part", "assembly"]));
                    }
                    if !matches!(kind, "part" | "assembly" | "board") || a.pos.len() != 1 {
                        return Err(Diagnostic::new(
                            "expected a supported design kind with one file name",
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
                    let mirror = if asm && matches!(kind, "part" | "assembly") {
                        settings
                            .remove("mirror")
                            .as_ref()
                            .map(Expr::name)
                            .transpose()?
                            .filter(|plane| *plane != "none")
                            .map(str::to_owned)
                    } else {
                        None
                    };
                    let child = project
                        .load(file, kind, &settings, mirrored ^ mirror.is_some())
                        .map_err(|e| assembly::instance_error(&id, e))?;
                    d.imports.insert(id.clone(), Dependency(child.clone()));
                    for (k, v) in &child.scope {
                        if !k.contains('.') && matches!(v, Expr::Num(..) | Expr::List(_)) {
                            let mut value = eval::copy_value(v, &mut budget)?;
                            if header.dialect != "partdown 2" {
                                value.resolve_bare_literals();
                            }
                            d.scope.insert(format!("{id}.{k}"), value);
                        }
                    }
                    let mut inherited = &child.details;
                    if !asm
                        && let Some(m) = &child.mechanism
                        && let Some(rest) = m.rest_details(&id)?
                    {
                        inherited = rest;
                    }
                    d.details
                        .diagnostics
                        .extend(inherited.diagnostics.iter().cloned());
                    if asm {
                        parts.push(json!({
                            "id":id, "file":file, "copies":copies, "mirror":mirror,
                            "nested":child.details.assembly, "frames":child.details.frames.keys().collect::<Vec<_>>(),
                        }));
                    }
                    components.insert(
                        id.clone(),
                        Component {
                            design: child,
                            line: stmt.line,
                            column: stmt.column,
                            copies,
                            mirror,
                        },
                    );
                }
                Kind::Frame(e) => {
                    let value = val(&e)?;
                    if let Expr::Call(k, a) = &value
                        && matches!(k.as_str(), "axis" | "spin")
                    {
                        let frames = if k == "axis" {
                            part.axes_for(a)?
                        } else {
                            part.spin_frames(a)?
                        };
                        for (index, f) in frames.iter().enumerate() {
                            let key = format!("{id}[{index}]");
                            d.details.frames.insert(key.clone(), f.clone());
                            part.frames.insert(key, f.clone());
                        }
                        if frames.len() == 1 {
                            d.details.frames.insert(id.clone(), frames[0].clone());
                            part.frames.insert(id.clone(), frames[0].clone());
                        }
                        d.details.frame_sets.insert(id.clone(), frames);
                        return Ok(());
                    }
                    let frame = part.frame(&value)?;
                    d.details.frames.insert(id.clone(), frame.clone());
                    part.frames.insert(id.clone(), frame);
                }
                Kind::Sketch(p, items) if !asm => {
                    let items = items
                        .iter()
                        .map(|(k, e)| Ok((k.clone(), val(e)?)))
                        .collect::<Result<Vec<_>>>()?;
                    part.sketch(
                        &id,
                        &val(&p)?,
                        items,
                        drill_profile,
                        &mut d.details.diagnostics,
                    )?;
                }
                Kind::Feature(e, operation) if !asm => {
                    d.features.insert(id.clone(), (stmt.line, stmt.column));
                    if let Expr::Call(op, a) = &e
                        && op == "cut"
                        && a.opt("where").is_some()
                    {
                        return part.field_cut(a, &d.scope, &mut budget, &mut d.details);
                    }
                    let v = val(&e)?;
                    let (op, a) = v.call()?;
                    if op == "import" || (op == "cut" && a.opt("import").is_some()) {
                        let source = if op == "cut" {
                            a.validate_signature(&schema::CUT_IMPORT)?;
                            a.get("import")?
                        } else {
                            a.validate_signature(&schema::IMPORT)?;
                            &a.pos[0]
                        };
                        let g = match source {
                            Expr::Text(f) if f.ends_with(".part") || f.ends_with(".acl") => {
                                let stock = project.load(f, "part", &Scope::new(), mirrored)?;
                                d.imports.insert(id.clone(), Dependency(stock.clone()));
                                d.details
                                    .diagnostics
                                    .extend(stock.details.diagnostics.iter().cloned());
                                stock.geometry.clone()
                            }
                            Expr::Text(f) if f.ends_with(".stl") => Geometry::stl_stock(
                                &project.asset(f)?,
                                f,
                                &mut d.details.diagnostics,
                            )?,
                            Expr::Text(f) => Geometry::read(&project.asset(f)?, &id)?,
                            other => components
                                .get(other.name()?)
                                .ok_or_else(|| Diagnostic::new("unknown component"))?
                                .design
                                .geometry
                                .clone(),
                        };
                        part.import_stock(&id, g, a)?;
                    } else {
                        if a.partdown2 && (op == "thread" || (op == "hole" && a.flag("modeled")?)) {
                            d.preserves_thread_hand = true;
                            part.reverse_threads = mirrored;
                        }
                        part.feature(&id, op, a, &mut d.details, operation)?;
                    }
                    d.details.diagnostics.extend(part.cut_warning.take());
                }
                Kind::Joint(e) if asm => plan.joints.push(assembly::Joint::new(
                    id.clone(),
                    val(&e)?,
                    stmt.line,
                    stmt.column,
                )?),
                Kind::Pose(a) if asm => {
                    d.details.poses.push(id.clone());
                    let values = a.expand(&d.scope, &mut budget, 0)?;
                    plan.poses
                        .insert(id.clone(), (stmt.line, stmt.column, values));
                }
                Kind::Fit(e) if asm => {
                    plan.fits
                        .push((stmt.line, stmt.column, id.clone(), val(&e)?))
                }
                Kind::Check(e) if asm => plan.checks.push((stmt.line, stmt.column, val(&e)?)),
                Kind::Check(e) => {
                    let expr = val(&e)?;
                    let check = part.check(&expr).map_err(|err| check_error(&expr, err))?;
                    record_check(&mut d.details, check, path, stmt.line, stmt.column);
                }
                Kind::Material(s, a) if !asm => {
                    if d.material.is_some() {
                        return Err(Diagnostic::new("duplicate material"));
                    }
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
                            match k {
                                Expr::Name(name) => meta["colors"][name] = json!(s),
                                Expr::Call(name, a) if name.ends_with(".near") => {
                                    a.validate(1..=1, &[])?;
                                    let at = val(&a.pos[0])?;
                                    let [x, y, z] = at.list()? else {
                                        return Err(Diagnostic::new(
                                            "expected a 3D colour witness",
                                        ));
                                    };
                                    let feature = name.trim_end_matches(".near");
                                    if !used.contains(feature) {
                                        return Err(Diagnostic::new("unknown colour target"));
                                    }
                                    if meta["color_points"].is_null() {
                                        meta["color_points"] = json!([]);
                                    }
                                    meta["color_points"].as_array_mut().unwrap().push(json!({
                                        "feature": feature, "near_mm": [x.mm()?,y.mm()?,z.mm()?], "color": s,
                                    }));
                                    d.details.diagnostics.push(Warning::new(
                                        WarningCode::PointColor,
                                        "Point colours are metadata only.",
                                    ));
                                }
                                _ => return Err(Diagnostic::new("unsupported colour target")),
                            }
                        }
                    }
                }
                Kind::Bought if !asm => meta["bought"] = json!(true),
                Kind::Designation(s) if !asm => meta["designation"] = json!(s),
                Kind::Com(e) if !asm => {
                    let at = val(&e)?;
                    let [x, y, z] = at.list()? else {
                        return Err(Diagnostic::new("expected a centre of mass [x,y,z]"));
                    };
                    meta["center_of_mass_mm"] = json!([x.mm()?, y.mm()?, z.mm()?]);
                }
                Kind::BuyOption if !asm => {
                    meta["routes"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"bought":true}));
                }
                Kind::Route {
                    steps,
                    material: m,
                    warning,
                    label,
                } if !asm => {
                    let steps = steps.iter().map(step_info).collect::<Result<Vec<_>>>()?;
                    if let Some((name, a)) = &m {
                        material(name, a)?;
                    }
                    let mut route =
                        json!({"steps":steps,"material":m.map(|p|p.0),"warning":warning});
                    if let Some(label) = label {
                        route["label"] = json!(label);
                    }
                    meta["routes"].as_array_mut().unwrap().push(route);
                }
                _ => {
                    return Err(Diagnostic::new(
                        "statement is not valid for this design type",
                    ));
                }
            }
            Ok(())
        };
        process().map_err(|e| e.at_statement(stmt.line, stmt.column))?;
        for w in &mut d.details.diagnostics[start..] {
            w.locate(path, stmt.line, stmt.column);
        }
    }
    if let Some(k) = vars
        .keys()
        .find(|k| !d.params.iter().any(|p| p.name == **k))
    {
        return Err(Diagnostic::new(format!("unknown parameter '{k}'"))
            .code(crate::ErrorCode::InvalidParameter)
            .choices(d.params.iter().map(|p| &p.name)));
    }
    d.preserves_thread_hand |= d
        .imports
        .values()
        .any(|child| child.0.preserves_thread_hand);
    d.geometry = if asm {
        d.details.metadata = json!({"components":parts});
        if components.values().any(|c| c.design.geometry.sampled()) {
            d.details.metadata["representation"] = json!("sampled");
        }
        let mechanism = assembly::Mechanism::new(plan, components, d.details)?;
        let (geometry, details) = mechanism.build(motion)?;
        d.details = details;
        d.mechanism = Some(mechanism);
        geometry
    } else {
        d.face_colors = part.face_colors(&d.details);
        if let Some((features, [x, y, z])) = part.line_contact() {
            let mut warning = Warning::new(
                WarningCode::LineContact,
                format!(
                    "{}: surfaces meet only along a line near [{x:.3}, {y:.3}, {z:.3}] mm. STL export needs an overlap or a gap.",
                    features.join(", ")
                ),
            );
            let latest = features.iter().filter_map(|f| d.features.get(*f)).max();
            let &(line, column) = latest.unwrap_or(&(1, 1));
            warning.locate(path, line, column);
            d.details.diagnostics.push(warning);
        }
        let geometry = part.finish()?;
        if geometry.sampled() {
            d.details.metadata["representation"] = json!("sampled");
        }
        geometry
    };
    Ok(d)
}
