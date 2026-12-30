use super::*;
use crate::document::body_start;
use crate::language::{Args, Expr, Parser, Unit, eval};

struct Reader<'a> {
    p: Parser<'a>,
    scope: eval::Scope,
    budget: usize,
}
impl Reader<'_> {
    fn value(&mut self) -> Result<Expr> {
        eval::resolve(&self.p.expr()?, &self.scope, &mut self.budget)
    }
    fn call(
        &mut self,
        kind: &str,
        count: std::ops::RangeInclusive<usize>,
        keys: &[&str],
    ) -> Result<Args> {
        self.p.need("=")?;
        self.p.need(kind)?;
        let args = self.p.options()?.expand(&self.scope, &mut self.budget, 0)?;
        args.validate(count, keys)?;
        Ok(args)
    }
    fn component(&mut self, line: usize) -> Result<Component> {
        let a = self.call("package", 1..=1, &["at", "size"])?;
        let value = a.pos[0].text()?;
        if value.is_empty() || value.len() > 128 || value.chars().any(char::is_control) {
            return Err(at(
                line,
                "expected a printable package value of 1 to 128 bytes",
            ));
        }
        let mut component = Component {
            value: value.to_owned(),
            center_mm: coords(a.get("at")?)?,
            size_mm: size(a.get("size")?)?,
            pins: BTreeMap::new(),
            ports: BTreeMap::new(),
            line,
        };
        self.p.need("{")?;
        let mut numbers = std::collections::BTreeSet::new();
        while !self.p.eat("}") {
            let start = self.p.current();
            let port = self.p.eat("port");
            let name = self.p.ident()?;
            if name.len() > 80 {
                return Err(start.error("package member name exceeds 80 characters"));
            }
            if component.pins.contains_key(&name) || component.ports.contains_key(&name) {
                return Err(start.error(format!("duplicate package member '{name}'")));
            }
            if port {
                let a = self.call("opening", 0..=0, &["at", "size"])?;
                component.ports.insert(
                    name,
                    Port {
                        line: start.line,
                        offset_mm: coords(a.get("at")?)?,
                        size_mm: size(a.get("size")?)?,
                    },
                );
            } else {
                let pad = self.pad(start.line).map_err(|mut e| {
                    if e.line == 1 {
                        e.line = start.line;
                        e.column = start.column;
                    }
                    e
                })?;
                if !numbers.insert(pad.number) {
                    return Err(start.error(format!("duplicate pad number {}", pad.number)));
                }
                component.pins.insert(name, pad);
            }
        }
        if component.pins.is_empty() {
            return Err(at(line, "a package needs at least one pad"));
        }
        Ok(component)
    }
    fn pad(&mut self, line: usize) -> Result<Pad> {
        let a = self.call("pad", 1..=1, &["at", "d", "drill", "role", "voltage"])?;
        let role = match a.get("role")?.name()? {
            "power_out" => Role::PowerOut,
            "power_in" => Role::PowerIn,
            "input" => Role::Input,
            "output" => Role::Output,
            "io" => Role::Io,
            "passive" => Role::Passive,
            "nc" => Role::Nc,
            name => {
                return Err(at(line, format!("unknown pad role '{name}'")).choices([
                    "power_out",
                    "power_in",
                    "input",
                    "output",
                    "io",
                    "passive",
                    "nc",
                ]));
            }
        };
        let voltage_v = a
            .opt("voltage")
            .map(|e| e.value(Unit::Voltage))
            .transpose()?;
        if matches!(role, Role::PowerIn | Role::PowerOut) && voltage_v.is_none() {
            return Err(at(
                line,
                "power pads require an explicit voltage in V or mV",
            ));
        }
        Ok(Pad {
            line,
            number: a.pos[0].count()?,
            offset_mm: coords(a.get("at")?)?,
            diameter_mm: a.get("d")?.positive()?,
            drill_mm: a.opt("drill").map(Expr::positive).transpose()?,
            role,
            voltage_v,
        })
    }
}
fn coords<const N: usize>(e: &Expr) -> Result<[f64; N]> {
    let values = e.list()?;
    if values.len() != N {
        return Err(Diagnostic::new(format!("expected {N} coordinates")));
    }
    let mut result = [0.; N];
    for (r, v) in result.iter_mut().zip(values) {
        *r = v.mm()?;
    }
    Ok(result)
}
fn size<const N: usize>(e: &Expr) -> Result<[f64; N]> {
    let values = coords(e)?;
    if values.iter().any(|&v| v < 1e-6) {
        return Err(Diagnostic::new("expected positive dimensions"));
    }
    Ok(values)
}

fn net(line: usize, a: Args, components: &BTreeMap<String, Component>) -> Result<Net> {
    let layer = match a.word("layer", "top")? {
        "top" => Layer::Top,
        "bottom" => Layer::Bottom,
        _ => return Err(at(line, "unknown copper layer").choices(["top", "bottom"])),
    };
    let mut pins = Vec::new();
    let mut points = Vec::new();
    for (i, expr) in a.pos.iter().enumerate() {
        if matches!(expr, Expr::List(_)) && i > 0 && i + 1 < a.pos.len() {
            points.push(coords(expr)?);
            continue;
        }
        let pin = expr.name()?;
        let (id, key) = pin
            .split_once('.')
            .ok_or_else(|| at(line, "expected a pin such as U1.SDA"))?;
        let part = components.get(id).ok_or_else(|| {
            at(line, format!("unknown component '{id}'")).choices(components.keys())
        })?;
        let pad = part.pins.get(key).ok_or_else(|| {
            at(line, format!("unknown pin '{pin}'"))
                .choices(part.pins.keys().map(|k| format!("{id}.{k}")))
        })?;
        if layer == Layer::Bottom && pad.drill_mm.is_none() {
            return Err(
                at(line, format!("bottom track cannot reach top SMD pad {pin}"))
                    .code(crate::ErrorCode::Layout),
            );
        }
        points.push(pad.center(part));
        pins.push(pin.to_string());
    }
    Ok(Net {
        line,
        pins,
        points_mm: points,
        width_mm: a.get("width")?.positive()?,
        layer,
    })
}

pub(super) fn parse(input: Input<'_>) -> Result<Board> {
    let mut reader = Reader {
        p: Parser::new(input.tokens, body_start(input.tokens)),
        scope: eval::Scope::new(),
        budget: 500_000,
    };
    let title = reader.p.string()?;
    reader.p.need("{")?;
    let mut outline = None;
    let mut parameters = Vec::new();
    let mut holes = Vec::new();
    let mut components = BTreeMap::new();
    let mut nets = BTreeMap::new();
    let mut names = std::collections::BTreeSet::new();
    let mut pending = Vec::new();
    while !reader.p.eat("}") {
        let start = reader.p.current();
        let kw = reader.p.ident()?;
        let id = if matches!(kw.as_str(), "outline" | "mounts") {
            kw.clone()
        } else {
            reader.p.ident()?
        };
        if id.len() > 80 || !names.insert(id.clone()) {
            return Err(start.error(format!("duplicate or long name '{id}'")));
        }
        let mut read = || -> Result<()> {
            match kw.as_str() {
                "param" | "let" => {
                    reader.p.need("=")?;
                    let mut value = reader.value()?;
                    if kw == "param" {
                        if value.number()?.1 != Unit::Length {
                            return Err(start.error("board parameters require a length unit"));
                        }
                        let range = if reader.p.eat("in") {
                            Some(reader.value()?)
                        } else {
                            None
                        };
                        let setting = input
                            .overrides
                            .get(&id)
                            .map(|v| Expr::Num(*v, Unit::Scalar));
                        let (p, v) = eval::parameter(
                            &id,
                            None,
                            &value,
                            range.as_ref(),
                            None,
                            setting.as_ref(),
                        )?;
                        value = v;
                        parameters.push(p);
                    }
                    reader.scope.insert(id.clone(), value);
                }
                "outline" => {
                    let a = reader.call("rect", 2..=2, &["thickness", "clearance", "min_track"])?;
                    outline = Some(Outline {
                        size_mm: [a.pos[0].positive()?, a.pos[1].positive()?],
                        thickness_mm: a.get("thickness")?.positive()?,
                        clearance_mm: a.get("clearance")?.positive()?,
                        min_track_mm: a.get("min_track")?.positive()?,
                    });
                }
                "mounts" => {
                    let a = reader.call("holes", 0..=0, &["at", "drill"])?;
                    let drill_mm = a.get("drill")?.positive()?;
                    for p in a.get("at")?.list()? {
                        holes.push(Hole {
                            line: start.line,
                            center_mm: coords(p)?,
                            drill_mm,
                        })
                    }
                }
                "component" => {
                    components.insert(id.clone(), reader.component(start.line)?);
                }
                "net" => {
                    let a = reader.call("connect", 2..=1024, &["width", "layer"])?;
                    pending.push((id.clone(), start.line, a));
                }
                _ => {
                    return Err(start
                        .error(format!("unknown board statement '{kw}'"))
                        .choices(["param", "let", "outline", "component", "mounts", "net"]));
                }
            }
            Ok(())
        };
        read().map_err(|mut e| {
            if e.line == 1 && e.column == 1 {
                e.line = start.line;
                e.column = start.column;
            }
            e
        })?;
    }
    reader.p.need("")?;
    for key in input.overrides.keys() {
        if !parameters.iter().any(|p| p.name == *key) {
            return Err(Diagnostic::new(format!("unknown parameter '{key}'"))
                .code(crate::ErrorCode::InvalidParameter)
                .choices(parameters.iter().map(|p| &p.name)));
        }
    }
    for (id, line, a) in pending {
        let route = net(line, a, &components).map_err(|mut e| {
            if e.line == 1 {
                e.line = line;
            }
            e
        })?;
        nets.insert(id, route);
    }
    let outline = outline.ok_or_else(|| Diagnostic::new("missing board outline"))?;
    Ok(Board {
        title,
        outline,
        parameters,
        holes,
        components,
        nets,
    })
}
