//! Resolve coordinates and place each component exactly once. A fit
//! declaration never exempts a pair from a requested interference check.
use super::{Args, Component, Details, Diagnostic, Expr, Frame, Geometry, Result, Unit, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Plan {
    pub order: Vec<String>,
    pub joints: Vec<(String, Expr)>,
    pub poses: BTreeMap<String, Args>,
    pub fits: Vec<(String, Expr)>,
    pub checks: Vec<(usize, usize, Expr)>,
}

struct Coordinate {
    motion: Option<Unit>,
    angle: f64,
    travel: f64,
}

fn coordinates(joints: &[(String, Expr)], pose: &Args) -> Result<BTreeMap<String, Coordinate>> {
    if !pose.pos.is_empty() {
        return Err(Diagnostic::new("expected joint: value in pose"));
    }
    let mut values = BTreeMap::<String, Coordinate>::new();
    let mut driven = pose.named.clone();
    while values.len() < joints.len() {
        let before = values.len();
        for (id, e) in joints {
            if values.contains_key(id) {
                continue;
            }
            let (kind, a) = e.call()?;
            a.validate(
                2..=2,
                &[
                    "same_way", "limit", "at", "follows", "ratio", "offset", "angle", "gap",
                ],
            )?;
            let u = match kind {
                "fixed" => None,
                "prismatic" => Some(Unit::Length),
                "revolute" => Some(Unit::Angle),
                _ => return Err(Diagnostic::new(format!("unsupported joint '{kind}'"))),
            };
            let mut c = Coordinate {
                motion: u,
                angle: a
                    .opt("angle")
                    .map(|v| v.value(Unit::Angle))
                    .transpose()?
                    .unwrap_or(0.),
                travel: a.length("gap", 0.)?,
            };
            if let Some(u) = u {
                let position = if let Some(f) = a.opt("follows") {
                    if a.opt("at").is_some() || driven.contains_key(id) {
                        return Err(Diagnostic::new("a pose can only drive independent joints"));
                    }
                    let Some(other) = values.get(f.name()?) else {
                        continue;
                    };
                    if other.motion != Some(u) {
                        return Err(Diagnostic::new(
                            "follower requires the same motion as its leader",
                        ));
                    }
                    let base = if u == Unit::Angle {
                        other.angle
                    } else {
                        other.travel
                    };
                    base * a.opt("ratio").map(Expr::scalar).transpose()?.unwrap_or(1.)
                        + a.opt("offset")
                            .map(|v| v.value(u))
                            .transpose()?
                            .unwrap_or(0.)
                } else {
                    if a.opt("ratio").is_some() || a.opt("offset").is_some() {
                        return Err(Diagnostic::new("ratio and offset require follows"));
                    }
                    driven
                        .remove(id)
                        .as_ref()
                        .or_else(|| a.opt("at"))
                        .map(|v| v.value(u))
                        .transpose()?
                        .unwrap_or(0.)
                };
                if let Some(limits) = a.opt("limit") {
                    let [lo, hi] = limits.range(u)?;
                    if position < lo || position > hi {
                        return Err(Diagnostic::new(format!("joint '{id}' outside limit")));
                    }
                }
                if u == Unit::Angle {
                    c.angle += position
                } else {
                    c.travel += position
                }
            } else if ["limit", "at", "follows", "ratio", "offset"]
                .iter()
                .any(|k| a.opt(k).is_some())
            {
                return Err(Diagnostic::new("fixed joint cannot move"));
            }
            if !c.angle.is_finite() || !c.travel.is_finite() {
                return Err(Diagnostic::new("non-finite joint coordinate"));
            }
            values.insert(id.clone(), c);
        }
        if values.len() == before {
            return Err(Diagnostic::new("unknown leader or cyclic joint followers"));
        }
    }
    if !driven.is_empty() {
        return Err(Diagnostic::new("pose references unknown or fixed joint"));
    }
    Ok(values)
}

impl Plan {
    pub fn build(
        self,
        components: &BTreeMap<String, Component>,
        pose: Option<&str>,
        details: &mut Details,
    ) -> Result<Geometry> {
        let defaults = Args::default();
        let active = match pose {
            Some(n) => self
                .poses
                .get(n)
                .ok_or_else(|| Diagnostic::new(format!("unknown pose '{n}'")))?,
            None => &defaults,
        };
        for values in self.poses.values() {
            coordinates(&self.joints, values)?;
        }
        let values = coordinates(&self.joints, active)?;
        if details
            .frames
            .insert("world".into(), Frame::world())
            .is_some()
        {
            return Err(Diagnostic::new("world is reserved"));
        }
        let mut instances = BTreeMap::new();
        let mut parts = Vec::new();
        for id in &self.order {
            let c = &components[id];
            let d = &c.design;
            parts.push(json!({"id":id,"file":c.file,"copies":c.copies,"nested":d.details.assembly,"frames":d.details.frames.keys().collect::<Vec<_>>() }));
            if instances.len() + c.copies > 1024 {
                return Err(Diagnostic::new("too many assembly instances"));
            }
            for ix in 0..c.copies {
                let name = if c.copies == 1 {
                    id.clone()
                } else {
                    format!("{id}[{ix}]")
                };
                instances.insert(name, d.as_ref());
            }
        }
        let mut joints = Vec::new();
        let mut children = BTreeSet::new();
        for (id, e) in &self.joints {
            let (kind, a) = e.call()?;
            let (parent, child) = (a.pos[0].name()?, a.pos[1].name()?);
            let (owner, _) = child
                .split_once('.')
                .ok_or_else(|| Diagnostic::new("expected child.frame"))?;
            if !instances.contains_key(owner) || !children.insert(owner) {
                return Err(Diagnostic::new(format!(
                    "unknown or multiply placed child '{owner}'"
                )));
            }
            let v = &values[id];
            joints.push(json!({"name":id,"kind":kind,"parent":parent,"child":child,"angle_deg":v.angle,"travel_mm":v.travel}));
        }
        let mut placed = BTreeMap::<String, Geometry>::new();
        for (id, d) in &instances {
            if children.contains(id.as_str()) {
                continue;
            }
            for (name, f) in &d.details.frames {
                details.frames.insert(format!("{id}.{name}"), f.clone());
            }
            placed.insert(id.clone(), d.geometry.clone());
        }
        while placed.len() < instances.len() {
            let before = placed.len();
            for (id, e) in &self.joints {
                let (_, a) = e.call()?;
                let (owner, name) = a.pos[1].name()?.split_once('.').unwrap();
                if placed.contains_key(owner) {
                    continue;
                }
                let Some(parent) = details.frames.get(a.pos[0].name()?) else {
                    continue;
                };
                let d = instances[owner];
                let from =
                    d.details.frames.get(name).ok_or_else(|| {
                        Diagnostic::new(format!("unknown frame '{owner}.{name}'"))
                    })?;
                let v = &values[id];
                let transform = from.mate(parent, a.flag("same_way")?, v.travel, v.angle)?;
                for (name, f) in &d.details.frames {
                    details
                        .frames
                        .insert(format!("{owner}.{name}"), f.placed(&transform)?);
                }
                placed.insert(owner.into(), d.geometry.placed(&transform));
            }
            if before == placed.len() {
                return Err(Diagnostic::new(
                    "unknown joint parent frame or cyclic assembly",
                ));
            }
        }
        let mut relationships = BTreeMap::new();
        for (name, e) in &self.fits {
            let (kind, a) = e.call()?;
            a.validate(
                2..=2,
                if kind == "pin_slot" {
                    &["same_way"]
                } else {
                    &[]
                },
            )?;
            let (l, r) = (a.pos[0].name()?, a.pos[1].name()?);
            for k in [l, r] {
                if !components.contains_key(k) && !placed.contains_key(k) {
                    return Err(Diagnostic::new(format!("unknown fit component '{k}'")));
                }
            }
            let data = match kind {
                "threaded" => json!({"kind":kind,"fastener":l,"recipient":r}),
                "pin_slot" => json!({"kind":kind,"slot":l,"pin":r,"same_way":a.flag("same_way")?}),
                "motor" => json!({"kind":kind,"drive":l,"driven":r}),
                _ => return Err(Diagnostic::new("unsupported fit")),
            };
            relationships.insert(name, data);
        }
        details.metadata =
            json!({"components":parts,"joints":joints,"relationships":relationships});
        for (line, column, e) in &self.checks {
            let mut check = || -> Result<()> {
                if let Expr::Binary(op, test, limit) = e
                    && op == ">="
                {
                    let (k, a) = test.call()?;
                    a.validate(2..=2, &[])?;
                    if k != "clearance" {
                        return Err(Diagnostic::new("expected a clearance check"));
                    }
                    let (left, right) = (a.pos[0].name()?, a.pos[1].name()?);
                    let get = |id: &str| {
                        placed
                            .get(id)
                            .ok_or_else(|| Diagnostic::new(format!("unknown component '{id}'")))
                    };
                    let gap = get(left)?.clearance(get(right)?)?;
                    let limit = limit.mm()?;
                    let detail =
                        format!("clearance({left}, {right}) is {gap:.4} mm (>= {limit} mm)");
                    if gap + 1e-8 < limit || limit < 0. {
                        return Err(Diagnostic::new(detail));
                    }
                    details.checks.push(json!({"kind":k,"name":format!("clearance({left}, {right}) >= {limit} mm"),"passed":true,"measured":gap,"limit":limit,"unit":"mm","detail":detail}));
                } else {
                    let (k, a) = e.call()?;
                    if k != "no_collisions" {
                        return Err(Diagnostic::new("unknown assembly check"));
                    }
                    a.validate(0..=0, &["sweep"])?;
                    if let Some(s) = a.opt("sweep")
                        && !s.list()?.is_empty()
                    {
                        return Err(Diagnostic::new("continuous sweeps are unsupported"));
                    }
                    let mut pairs = Vec::new();
                    for (i, (name, g)) in placed.iter().enumerate() {
                        for (other, h) in placed.iter().skip(i + 1) {
                            if g.collides(h)? {
                                pairs.push(format!("({name}, {other})"))
                            }
                        }
                    }
                    if !pairs.is_empty() {
                        let mut msg = format!(
                            "no_collisions failed: {} colliding pairs: {}",
                            pairs.len(),
                            pairs.join(", ")
                        );
                        for (name, r) in &relationships {
                            if r["kind"] == "threaded" {
                                msg.push_str(&format!(
                                    ". Declared fit {name} does not waive collisions"
                                ))
                            }
                        }
                        return Err(Diagnostic::new(msg));
                    }
                    details.checks.push(json!({"kind":k,"name":"no_collisions()","passed":true,"measured":null,"limit":null,"unit":null,"detail":"no component collisions detected"}));
                }
                Ok(())
            };
            check().map_err(|mut err| {
                err.line = *line;
                err.column = *column;
                err
            })?;
        }
        Geometry::assembly(placed)
    }
}
