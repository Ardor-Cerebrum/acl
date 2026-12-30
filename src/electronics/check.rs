use super::*;

fn electrical(board: &Board) -> Result<BTreeMap<&str, &str>> {
    let mut assigned = BTreeMap::new();
    for (name, net) in &board.nets {
        let mut driver = None;
        let mut voltage: Option<(f64, &str)> = None;
        let (mut power_in, mut power_out, mut input, mut bidirectional) =
            (false, false, false, false);
        for pin in &net.pins {
            let (part, key) = pin.split_once('.').unwrap();
            let pad = &board.components[part].pins[key];
            if let Some(old) = assigned.insert(pin.as_str(), name.as_str()) {
                return Err(at(
                    net.location,
                    format!("pin {pin} already belongs to {old}"),
                ));
            }
            match pad.role {
                Role::Nc => return Err(at(net.location, format!("pin {pin} is marked nc"))),
                Role::PowerOut | Role::Output => {
                    if let Some(old) = driver.replace(pin) {
                        return Err(at(
                            net.location,
                            format!("conflicting drivers {old} and {pin} on {name}"),
                        ));
                    }
                    power_out = pad.role == Role::PowerOut;
                }
                Role::PowerIn => power_in = true,
                Role::Input => input = true,
                Role::Io => bidirectional = true,
                Role::Passive => {}
            }
            if let Some(v) = pad.voltage_v {
                if let Some((expected, other)) = voltage
                    && (v - expected).abs() > 1e-9
                {
                    return Err(at(
                        net.location,
                        format!(
                            "voltage conflict on {name}, {other} is {expected} V and {pin} is {v} V"
                        ),
                    ));
                }
                voltage = Some((v, pin));
            }
        }
        if power_in && !power_out {
            return Err(at(
                net.location,
                format!("net {name} requires a power_out pad"),
            ));
        }
        if input && driver.is_none() && !bidirectional {
            return Err(at(net.location, format!("net {name} has no driver")));
        }
    }
    Ok(assigned)
}

// A trace is a segment swept by a disc. A pad or drill is a zero-length trace.
struct Stroke {
    from: Point,
    to: Point,
    r: f64,
    layer: Option<Layer>,
    net: Option<String>,
    label: String,
    location: Location,
}

fn distance(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let square = dx * dx + dy * dy;
    let t = if square == 0. {
        0.
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / square).clamp(0., 1.)
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

fn gap(a: &Stroke, b: &Stroke) -> f64 {
    fn cross(a: Point, b: Point, p: Point) -> f64 {
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    }
    let (p, q, u, v) = (a.from, a.to, b.from, b.to);
    let d = if cross(p, q, u) * cross(p, q, v) < 0. && cross(u, v, p) * cross(u, v, q) < 0. {
        0.
    } else {
        distance(p, u, v)
            .min(distance(q, u, v))
            .min(distance(u, p, q))
            .min(distance(v, p, q))
    };
    d - a.r - b.r
}

pub(super) fn validate(b: &Board) -> Result<()> {
    let pads = b.components.values().map(|p| p.pins.len()).sum::<usize>();
    let segments = b
        .nets
        .values()
        .map(|n| n.points_mm.len() - 1)
        .sum::<usize>();
    if pads + segments + b.holes.len() > 2048 {
        return Err(Diagnostic::new(
            "board exceeds 2048 pads, holes and track segments",
        ));
    }
    let assigned = electrical(b).map_err(|e| e.code(crate::ErrorCode::Electrical))?;
    let outline = &b.outline;
    let mut strokes = Vec::new();
    for (id, part) in &b.components {
        if (0..2).any(|i| {
            part.center_mm[i].abs() + part.size_mm[i] / 2. > outline.size_mm[i] / 2. + 1e-9
        }) {
            return Err(at(
                part.location,
                format!("package {id} extends beyond the board"),
            ));
        }
        for (port, opening) in &part.ports {
            let [x, y, z] = opening.offset_mm;
            let [width, depth, height] = part.size_mm;
            if x.abs() > width / 2. || y.abs() > depth / 2. || !(0.0..=height).contains(&z) {
                return Err(at(
                    opening.location,
                    format!("port {id}.{port} has its center outside the package"),
                ));
            }
        }
        for (other, x) in b.components.range(..id.clone()) {
            if (0..2).all(|i| {
                (part.center_mm[i] - x.center_mm[i]).abs() < (part.size_mm[i] + x.size_mm[i]) / 2.
            }) {
                return Err(at(part.location, format!("package {id} overlaps {other}")));
            }
        }
        for (key, pin) in &part.pins {
            let label = format!("{id}.{key}");
            let net = assigned.get(label.as_str()).map(|n| n.to_string());
            if pin.role != Role::Nc && net.is_none() {
                return Err(at(
                    pin.location,
                    format!("unconnected pin {label}, connect it or explicitly mark it nc"),
                )
                .code(crate::ErrorCode::Electrical));
            }
            if pin.drill_mm.is_some_and(|d| d >= pin.diameter_mm) {
                return Err(at(
                    pin.location,
                    format!("drill removes the annular ring of {label}"),
                ));
            }
            let p = pin.center(part);
            strokes.push(Stroke {
                from: p,
                to: p,
                r: pin.diameter_mm / 2.,
                layer: pin.drill_mm.is_none().then_some(Layer::Top),
                net,
                label,
                location: pin.location,
            });
        }
    }
    for (i, h) in b.holes.iter().enumerate() {
        for (id, part) in &b.components {
            let delta = |j: usize| {
                ((h.center_mm[j] - part.center_mm[j]).abs() - part.size_mm[j] / 2.).max(0.)
            };
            if delta(0).hypot(delta(1)) < h.drill_mm / 2. {
                return Err(at(
                    h.location,
                    format!("mounting hole {} intersects {id}", i + 1),
                ));
            }
        }
        strokes.push(Stroke {
            from: h.center_mm,
            to: h.center_mm,
            r: h.drill_mm / 2.,
            layer: None,
            net: None,
            label: format!("mount {}", i + 1),
            location: h.location,
        });
    }
    for (name, n) in &b.nets {
        if n.width_mm < outline.min_track_mm {
            return Err(at(
                n.location,
                format!(
                    "{name} is {} mm wide, minimum is {} mm",
                    n.width_mm, outline.min_track_mm
                ),
            ));
        }
        for pair in n.points_mm.windows(2) {
            if pair[0] == pair[1] {
                return Err(at(n.location, format!("zero-length track on {name}")));
            }
            strokes.push(Stroke {
                from: pair[0],
                to: pair[1],
                r: n.width_mm / 2.,
                layer: Some(n.layer),
                net: Some(name.clone()),
                label: name.clone(),
                location: n.location,
            });
        }
    }
    check_clearance(outline, &strokes)
}

fn check_clearance(outline: &Outline, strokes: &[Stroke]) -> Result<()> {
    let clearance = outline.clearance_mm;
    for (i, a) in strokes.iter().enumerate() {
        for axis in 0..2 {
            let margin =
                outline.size_mm[axis] / 2. - a.from[axis].abs().max(a.to[axis].abs()) - a.r;
            if margin < clearance - 1e-9 {
                return Err(at(
                    a.location,
                    format!(
                        "{} edge clearance {margin:.6} mm is below {clearance} mm",
                        a.label
                    ),
                ));
            }
        }
        for other in &strokes[..i] {
            if matches!((a.layer,other.layer),(Some(x),Some(y)) if x!=y) {
                continue;
            }
            // A track can terminate on its own pad. Two pads still need a gap.
            if a.net.is_some() && a.net == other.net && (a.from != a.to || other.from != other.to) {
                continue;
            }
            let margin = gap(a, other);
            if margin < clearance - 1e-9 {
                return Err(at(
                    a.location,
                    format!(
                        "clearance between {} and {} is {margin:.6} mm, minimum is {clearance} mm",
                        a.label, other.label
                    ),
                ));
            }
        }
    }
    Ok(())
}
