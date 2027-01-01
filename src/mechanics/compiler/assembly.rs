//! Resolve coordinates and place each component exactly once. A fit
//! declaration never exempts a pair from a requested interference check.
mod motion;
pub mod scene;
use super::{Args, Component, Details, Diagnostic, Expr, Frame, Geometry, Result, Unit, json};
use crate::schema::mechanics as schema;
use crate::{Warning, WarningCode};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Motion<'a> {
    pub pose: Option<&'a str>,
    pub drives: Option<&'a Args>,
}

/// Retain the last accepted placement in each active child's own coordinates.
/// A world placement cannot be compared directly to a local or reflected one.
#[derive(Debug)]
pub(super) struct Pose {
    pub geometry: Geometry,
    reflected: Option<Geometry>,
    children: BTreeMap<String, Self>,
}

impl Pose {
    pub fn new(geometry: Geometry) -> Self {
        Self {
            geometry,
            reflected: None,
            children: BTreeMap::new(),
        }
    }
}

#[derive(Default)]
pub(super) struct Plan {
    pub source: Option<std::path::PathBuf>,
    pub joints: Vec<Joint>,
    pub poses: BTreeMap<String, (usize, usize, Args)>,
    pub fits: Vec<(String, Expr)>,
    pub checks: Vec<(usize, usize, Expr)>,
    pub pose_only: bool,
}

struct Coordinate {
    motion: Option<Unit>,
    tilt: [f64; 2],
    angle: f64,
    travel: f64,
    position: f64,
    rest: f64,
}

impl Coordinate {
    fn follower(&self, unit: Unit, args: &Args) -> Result<(f64, f64)> {
        let rate = match (self.motion, unit) {
            (Some(Unit::Angle), Unit::Length) => Unit::LengthPerAngle,
            (Some(Unit::Length), Unit::Angle) => Unit::AnglePerLength,
            (Some(from), to) if from == to => Unit::Scalar,
            _ => return Err(Diagnostic::new("cannot follow a fixed joint")),
        };
        let ratio = match (args.opt("ratio"), args.opt("per_turn")) {
            // Partdown 2 expresses mixed rates as numbers in degrees and mm.
            (Some(r), None) if args.partdown2 && r.number()?.1 == Unit::Scalar => r.scalar()?,
            (Some(r), None) => r.value(rate)?,
            (None, Some(p)) if rate == Unit::LengthPerAngle => p.mm()? / 360.,
            (None, None) if rate == Unit::Scalar => 1.,
            _ => return Err(Diagnostic::new("expected a compatible ratio or per_turn")),
        };
        // An explicit follower coordinate anchors the pair at the declared
        // rest pose. A fixed mounting angle or gap is independent of motion.
        let rest = match (args.opt("at"), args.opt("offset")) {
            (Some(at), None) => at.value(unit)?,
            (None, offset) => {
                self.rest * ratio + offset.map(|v| v.value(unit)).transpose()?.unwrap_or(0.)
            }
            _ => return Err(Diagnostic::new("choose either at or offset for a follower")),
        };
        Ok((rest + (self.position - self.rest) * ratio, rest))
    }
}

pub(super) struct Joint {
    name: String,
    kind: String,
    motion: Option<Unit>,
    limit: Option<[f64; 2]>,
    tilt_limit: Option<f64>,
    same_way: bool,
    args: Args,
    line: usize,
    column: usize,
    bindings: Vec<Binding>,
}

// A grouped joint shares one drive. Each copy has its own frame pair and offset.
struct Binding {
    parent: String,
    owner: String,
    frame: String,
    offset: Option<Frame>,
}

impl Binding {
    fn child(&self) -> String {
        format!("{}.{}", self.owner, self.frame)
    }

    fn pivot(&self, parent: &Frame) -> Result<Frame> {
        match &self.offset {
            Some(offset) => parent.local_offset(offset),
            None => Ok(parent.clone()),
        }
    }
}

impl Plan {
    fn bindings(&self) -> impl Iterator<Item = (&Joint, &Binding)> {
        self.joints
            .iter()
            .flat_map(|joint| joint.bindings.iter().map(move |binding| (joint, binding)))
    }
}

fn instance_path(name: &str, copies: usize, index: usize) -> String {
    if copies == 1 {
        name.to_owned()
    } else {
        format!("{name}[{index}]")
    }
}

impl Joint {
    pub fn new(name: String, expr: Expr, line: usize, column: usize) -> Result<Self> {
        let Expr::Call(kind, args) = expr else {
            return Err(Diagnostic::new("expected a function call"));
        };
        let (motion, limit, tilt_limit) = if kind == "ball" {
            args.validate_signature(&schema::BALL)?;
            let limit = args
                .opt("limit")
                .map(|v| v.value(Unit::Angle))
                .transpose()?
                .unwrap_or(180.);
            if limit <= 0. || limit > 180. {
                return Err(Diagnostic::new(
                    "ball tilt limit must be above 0 and at most 180 degrees",
                ));
            }
            let twist = args
                .opt("twist")
                .map(Expr::boolean)
                .transpose()?
                .unwrap_or(true);
            (twist.then_some(Unit::Angle), None, Some(limit))
        } else {
            let (motion, signature) = match kind.as_str() {
                "fixed" => (None, &schema::FIXED),
                "prismatic" => (Some(Unit::Length), &schema::PRISMATIC),
                "revolute" => (Some(Unit::Angle), &schema::REVOLUTE),
                _ => return Err(Diagnostic::new(format!("unsupported joint '{kind}'"))),
            };
            args.validate_signature(signature)?;
            let limit = match (motion, args.opt("limit")) {
                (Some(unit), Some(range)) => Some(range.range(unit)?),
                _ => None,
            };
            (motion, limit, None)
        };
        Ok(Self {
            name,
            kind,
            motion,
            limit,
            tilt_limit,
            same_way: args.flag("same_way")?,
            args,
            line,
            column,
            bindings: Vec::new(),
        })
    }

    fn bind(
        &mut self,
        components: &BTreeMap<String, Component>,
        instances: &BTreeMap<String, String>,
        children: &mut BTreeSet<String>,
    ) -> Result<()> {
        let parent = self.args.pos[0].name()?;
        let (child, frame) = self.args.pos[1]
            .name()?
            .split_once('.')
            .ok_or_else(|| Diagnostic::new("expected child.frame"))?;
        let copies = components.get(child).map_or(1, |c| c.copies);
        let count = parent
            .split_once('.')
            .and_then(|(owner, key)| {
                components[instances.get(owner)?]
                    .design
                    .details
                    .frame_sets
                    .get(key)
            })
            .map_or(1, Vec::len);
        if count != copies {
            return Err(Diagnostic::new(
                "frame count does not match component copies",
            ));
        }
        let motor = self.args.opt("motor").map(Expr::name).transpose()?;
        for i in 0..copies {
            let owner = instance_path(child, copies, i);
            if !instances.contains_key(&owner) || !children.insert(owner.clone()) {
                return Err(Diagnostic::new(format!(
                    "unknown or multiply placed child '{owner}'"
                )));
            }
            if let Some(m) = motor
                && (!instances.contains_key(m) || m == owner)
            {
                return Err(Diagnostic::new(
                    "expected a separate motor component for a revolute joint",
                ));
            }
            self.bindings.push(Binding {
                parent: instance_path(parent, copies, i),
                owner,
                frame: frame.into(),
                offset: None,
            });
        }
        if let Some(value) = self.args.opt("offset_a") {
            Self::bind_offsets(&mut self.bindings, value)?;
        }
        Ok(())
    }

    // An offset can cover the whole group or only the listed copy indices.
    fn bind_offsets(bindings: &mut [Binding], value: &Expr) -> Result<()> {
        let part = super::kernel::Part::default();
        if let Expr::List(entries) = value {
            for x in entries {
                let [idx, v] = x.list()? else {
                    return Err(Diagnostic::new("expected copy index and placement"));
                };
                let index = idx.scalar()?;
                if index.fract() != 0.
                    || index < 0.
                    || index >= bindings.len() as f64
                    || bindings[index as usize].offset.is_some()
                {
                    return Err(Diagnostic::new("invalid or duplicate offset index"));
                }
                bindings[index as usize].offset = Some(part.frame(v)?);
            }
        } else {
            let offset = part.frame(value)?;
            for binding in bindings {
                binding.offset = Some(offset.clone());
            }
        }
        Ok(())
    }

    // A follower must wait for its leader, which may be declared later.
    fn coordinate(
        &self,
        values: &BTreeMap<String, Coordinate>,
        pose: &Args,
    ) -> Result<Option<Coordinate>> {
        let a = &self.args;
        let drive = pose.opt(&self.name);
        let mut c = Coordinate {
            motion: self.motion,
            tilt: [0.; 2],
            angle: a
                .opt("angle")
                .map(|v| v.value(Unit::Angle))
                .transpose()?
                .unwrap_or(0.),
            travel: a.length("gap", 0.)?,
            position: 0.,
            rest: 0.,
        };
        if let Some(limit) = self.tilt_limit {
            let axis = |suffix| {
                pose.opt(&format!("{}.{suffix}", self.name))
                    .map_or(Ok(0.), |v| v.value(Unit::Angle))
            };
            c.tilt = [axis("x")?, axis("y")?];
            // Resolving a point on the cone into two components can round its norm up by one ULP.
            if c.tilt[0].hypot(c.tilt[1]) > limit.next_up() {
                return Err(Diagnostic::new(format!(
                    "joint '{}' outside tilt limit {limit}",
                    self.name
                )));
            }
        }
        if let Some(u) = self.motion {
            let (position, rest) = if let Some(f) = a.opt("follows") {
                if drive.is_some() {
                    return Err(Diagnostic::new("a pose can only drive independent joints"));
                }
                let Some(other) = values.get(f.name()?) else {
                    return Ok(None);
                };
                other.follower(u, a)?
            } else {
                if a.opt("ratio").is_some()
                    || a.opt("offset").is_some()
                    || a.opt("per_turn").is_some()
                {
                    return Err(Diagnostic::new(
                        "ratio, per_turn and offset require follows",
                    ));
                }
                let rest = a.opt("at").map(|v| v.value(u)).transpose()?.unwrap_or(0.);
                let position = drive.map(|v| v.value(u)).transpose()?.unwrap_or(rest);
                (position, rest)
            };
            c.position = position;
            c.rest = rest;
            if let Some([lo, hi]) = self.limit
                && (position < lo || position > hi)
            {
                return Err(Diagnostic::new(format!(
                    "joint '{}' outside limit {lo}..{hi}, got {position}",
                    self.name
                )));
            }
            if u == Unit::Angle {
                c.angle += position
            } else {
                c.travel += position
            }
        } else if self.tilt_limit.is_some() && (drive.is_some() || a.opt("at").is_some()) {
            return Err(Diagnostic::new("ball twist is disabled"));
        }
        if !c.angle.is_finite() || !c.travel.is_finite() {
            return Err(Diagnostic::new("non-finite joint coordinate"));
        }
        Ok(Some(c))
    }
}

// Only trace dependencies when a full pass has stalled. Every unresolved joint
// then follows another unresolved joint or names a leader that does not exist.
fn follower_error<'a>(plan: &'a Plan, mut joint: &'a Joint) -> Diagnostic {
    let by_name: BTreeMap<_, _> = plan.joints.iter().map(|j| (j.name.as_str(), j)).collect();
    let mut seen = BTreeMap::new();
    let mut path = Vec::new();
    let cycle = loop {
        let index = path.len();
        path.push(joint);
        if let Some(start) = seen.insert(&joint.name, index) {
            // The prefix depends on the cycle but does not participate in it.
            break &path[start..];
        }
        let leader = match joint.args.get("follows").and_then(Expr::name) {
            Ok(name) => name,
            Err(err) => return err.at_statement(joint.line, joint.column),
        };
        let Some(&next) = by_name.get(leader) else {
            return Diagnostic::new(format!(
                "joint '{}' follows unknown leader '{leader}'",
                joint.name
            ))
            .at_statement(joint.line, joint.column)
            .with_check(json!({
                "kind":"follows", "status":"failed", "reason":"missing_leader",
                "joint":joint.name, "leader":leader
            }));
        };
        joint = next;
    };
    let names = cycle
        .iter()
        .map(|j| j.name.as_str())
        .collect::<Vec<_>>()
        .join(" → ");
    let chain: Vec<_> = cycle
        .iter()
        .map(|j| {
            json!({
                "name":j.name, "file":plan.source, "line":j.line, "column":j.column
            })
        })
        .collect();
    Diagnostic::new(format!(
        "cyclic joint dependency: {names}. Remove or redirect one 'follows' in this cycle."
    ))
    .at_statement(joint.line, joint.column)
    .with_check(json!({
        "kind":"follows", "status":"failed", "reason":"cycle", "chain":chain
    }))
}

fn coordinates(plan: &Plan, pose: &Args) -> Result<BTreeMap<String, Coordinate>> {
    let joints = &plan.joints;
    if !pose.pos.is_empty() {
        return Err(Diagnostic::new("expected joint: value in pose"));
    }
    let mut values = BTreeMap::new();
    while values.len() < joints.len() {
        let before = values.len();
        for joint in joints {
            if values.contains_key(&joint.name) {
                continue;
            }
            let coordinate = joint
                .coordinate(&values, pose)
                .map_err(|e| e.at_statement(joint.line, joint.column))?;
            if let Some(c) = coordinate {
                values.insert(joint.name.clone(), c);
            }
        }
        if values.len() == before
            && let Some(joint) = joints.iter().find(|j| !values.contains_key(&j.name))
        {
            return Err(follower_error(plan, joint));
        }
    }
    for id in pose.named.keys() {
        if values.get(id).is_some_and(|c| c.motion.is_some())
            || id.split_once('.').is_some_and(|(name, axis)| {
                matches!(axis, "x" | "y")
                    && joints
                        .iter()
                        .any(|j| j.name == name && j.tilt_limit.is_some())
            })
        {
            continue;
        }
        let mut drivers = Vec::new();
        for joint in joints {
            if joint.motion.is_some() && joint.args.opt("follows").is_none() {
                drivers.push(joint.name.clone());
            }
            if joint.tilt_limit.is_some() {
                drivers.extend(["x", "y"].map(|axis| format!("{}.{axis}", joint.name)));
            }
        }
        let mut error = Diagnostic::new(format!("pose references unknown or fixed joint '{id}'"))
            .choices(drivers);
        if let Some(joint) = joints.iter().find(|joint| &joint.name == id) {
            error = error.at_statement(joint.line, joint.column);
        }
        return Err(error);
    }
    Ok(values)
}

fn place(
    mechanism: &Mechanism,
    instances: &BTreeMap<String, &super::Design>,
    values: &BTreeMap<String, Coordinate>,
    frames: &mut BTreeMap<String, Frame>,
    previous: Option<&Geometry>,
) -> Result<BTreeMap<String, Geometry>> {
    let cached = |id: &str| previous.and_then(|g| g.group(id));
    let mut placed = BTreeMap::<String, Geometry>::new();
    for (id, d) in instances {
        if mechanism.children.contains(id) {
            continue;
        }
        for (name, f) in &d.details.frames {
            frames.insert(format!("{id}.{name}"), f.clone());
        }
        placed.insert(id.clone(), d.geometry.placed(None, cached(id))?);
    }
    while placed.len() < instances.len() {
        let before = placed.len();
        for (joint, binding) in mechanism.plan.bindings() {
            let owner = &binding.owner;
            if placed.contains_key(owner) {
                continue;
            }
            let Some(parent) = frames.get(&binding.parent) else {
                continue;
            };
            let d = instances[owner];
            let from =
                d.details.frames.get(&binding.frame).ok_or_else(|| {
                    Diagnostic::new(format!("unknown frame '{}'", binding.child()))
                })?;
            let v = &values[&joint.name];
            let transform = from.mate(
                &binding.pivot(parent)?,
                joint.same_way,
                v.travel,
                v.angle,
                v.tilt,
            )?;
            for (name, f) in &d.details.frames {
                frames.insert(format!("{owner}.{name}"), f.placed(&transform)?);
            }
            placed.insert(
                owner.clone(),
                d.geometry.placed(Some(&transform), cached(owner))?,
            );
        }
        if before == placed.len() {
            return Err(Diagnostic::new(
                "unknown joint parent frame or cyclic assembly",
            ));
        }
    }
    Ok(placed)
}
type Threads = BTreeSet<(String, String)>;
#[derive(Default)]
struct Interferences {
    pairs: Vec<String>,
    engagements: Vec<serde_json::Value>,
}
fn contact_error(err: Diagnostic, kind: &str, left: &str, right: &str) -> Diagnostic {
    if err.code != crate::ErrorCode::UnavailableCapability {
        return err;
    }
    err.with_check(json!({
        "kind":kind, "status":"unsupported", "representation":"sampled",
        "pairs":[format!("({left}, {right})")]
    }))
}

fn collisions(placed: &BTreeMap<String, Geometry>, threads: &Threads) -> Result<Interferences> {
    let mut result = Interferences::default();
    let bodies = placed
        .iter()
        .map(|(id, g)| Ok((id.as_str(), g, g.contact_body()?)))
        .collect::<Result<Vec<_>>>()?;
    let owns = |key: &str, name: &str| {
        key == name || name.split_once('[').is_some_and(|(base, _)| base == key)
    };
    for (i, (name, a, g)) in bodies.iter().enumerate() {
        'pair: for (other, b, h) in &bodies[i + 1..] {
            let (Some(g), Some(h)) = (g, h) else {
                if a.sampled_overlap(b)
                    .map_err(|err| contact_error(err, "no_collisions", name, other))?
                {
                    result.pairs.push(format!("({name}, {other})"));
                }
                continue;
            };
            let shared = g.shared(h)?;
            if shared == 0. {
                continue;
            }
            for (bolt, pilot, fastener, recipient) in [(name, other, g, h), (other, name, h, g)] {
                if threads.iter().any(|(a, b)| owns(a, bolt) && owns(b, pilot))
                    && fastener.thread_contact(recipient)?
                {
                    result
                        .engagements
                        .push(json!({"fastener":bolt,"recipient":pilot,"shared_mm3":shared}));
                    continue 'pair;
                }
            }
            result.pairs.push(format!("({name}, {other})"))
        }
    }
    Ok(result)
}
// Retain the joint graph of each subassembly. A parent pose can drive
// independent child joints without mutating cached or sibling instances.
pub(super) struct Mechanism {
    plan: Plan,
    components: BTreeMap<String, Component>,
    // Use the same instance paths for placement, reported joints and pose edits.
    instance_owners: BTreeMap<String, String>,
    children: BTreeSet<String>,
    mirrored: BTreeMap<String, super::Design>,
    // Only declarations and inherited notices belong here. Each placement
    // produces its own world frames, check results and pose-specific notices.
    base: Details,
    // An imported assembly first supplies frames and geometry. Check its
    // rest pose only if an instance actually uses it, once per definition.
    checked_rest: Option<std::cell::OnceCell<Details>>,
}
impl Mechanism {
    pub fn new(
        mut plan: Plan,
        components: BTreeMap<String, Component>,
        base: Details,
    ) -> Result<Self> {
        let mut instance_owners = BTreeMap::new();
        let mut mirrored = BTreeMap::new();
        for (id, c) in &components {
            if instance_owners.len() + c.copies > 1024 {
                return Err(Diagnostic::new("too many assembly instances"));
            }
            for ix in 0..c.copies {
                instance_owners.insert(instance_path(id, c.copies, ix), id.clone());
            }
            if let Some(plane) = &c.mirror {
                let mut child = super::Design {
                    geometry: c.design.geometry.clone(),
                    details: c.design.details.clone(),
                    ..super::Design::default()
                };
                child.geometry.reflect(plane, &mut child.details, None)?;
                mirrored.insert(id.clone(), child);
            }
        }
        let mut children = BTreeSet::new();
        for joint in &mut plan.joints {
            joint
                .bind(&components, &instance_owners, &mut children)
                .map_err(|e| e.at_statement(joint.line, joint.column))?;
        }
        let needs_checks = !plan.checks.is_empty()
            || components.values().any(|c| {
                c.design
                    .mechanism
                    .as_ref()
                    .is_some_and(|m| m.checked_rest.is_some())
            });
        Ok(Self {
            checked_rest: needs_checks.then(std::cell::OnceCell::new),
            mirrored,
            children,
            plan,
            components,
            instance_owners,
            base,
        })
    }
    pub fn pose_args(&self, pose: Option<&str>) -> Result<Args> {
        let Some(name) = pose else {
            return Ok(Args::default());
        };
        self.plan
            .poses
            .get(name)
            .map(|(_, _, args)| args.clone())
            .ok_or_else(|| {
                Diagnostic::new(format!("unknown pose '{name}'")).choices(self.plan.poses.keys())
            })
    }
    pub fn build(&self, motion: Option<Motion<'_>>) -> Result<(Geometry, Details)> {
        let active = self.pose_args(motion.as_ref().and_then(|m| m.pose))?;
        for (line, column, values) in self.plan.poses.values() {
            if let Err(mut err) = self.validate(values) {
                // A broken default joint is independent of any named pose.
                self.validate(&Args::default())?;
                err.line = *line;
                err.column = *column;
                return Err(err);
            }
        }
        let Some(motion) = motion else {
            let mut details = self.base.clone();
            let rest = self.place_pose(None, &mut details, None)?;
            return Ok((rest.geometry, details));
        };
        let (pose, details) = self.solve(motion.drives.unwrap_or(&active), motion.pose, None)?;
        Ok((pose.geometry, details))
    }
    pub fn solve(
        &self,
        active: &Args,
        pose: Option<&str>,
        previous: Option<&Pose>,
    ) -> Result<(Pose, Details)> {
        let mut details = self.base.clone();
        details.pose = pose.map(str::to_owned);
        let placement = self.place_pose(Some(active), &mut details, previous)?;
        Ok((placement, details))
    }
    pub fn rest_details(&self, path: &str) -> Result<Option<&Details>> {
        let Some(cache) = &self.checked_rest else {
            return Ok(None);
        };
        if let Some(checked) = cache.get() {
            return Ok(Some(checked));
        }
        let (_, checked) = self
            .solve(&Args::default(), None, None)
            .map_err(|err| self.child_error(path, err))?;
        Ok(Some(cache.get_or_init(|| checked)))
    }

    fn child_error(&self, id: &str, err: Diagnostic) -> Diagnostic {
        let err = instance_error(id, err);
        match &self.plan.source {
            Some(file) => err.in_file(file),
            None => err,
        }
    }

    fn child(&self, path: &str) -> Result<&Self> {
        self.instance_owners
            .get(path)
            .and_then(|id| self.components[id].design.mechanism.as_ref())
            .ok_or_else(|| Diagnostic::new(format!("expected one subassembly '{path}'")))
    }
    fn validate(&self, args: &Args) -> Result<()> {
        let (own, children) = self.split_pose(args);
        coordinates(&self.plan, &own)?;
        for (id, args) in children {
            self.child(&id)?.validate(&args)?;
        }
        Ok(())
    }
    fn split_pose(&self, args: &Args) -> (Args, BTreeMap<String, Args>) {
        let mut own = Args::default();
        let mut children = BTreeMap::<String, Args>::new();
        for (key, value) in &args.named {
            if let Some((id, sub)) = key.split_once('.')
                && self.instance_owners.contains_key(id)
            {
                children
                    .entry(id.into())
                    .or_default()
                    .named
                    .insert(sub.into(), value.clone());
            } else {
                own.named.insert(key.clone(), value.clone());
            }
        }
        (own, children)
    }
}

// Qualify each instance separately. Several instances can share a cached design.
fn qualify_check(path: &str, check: &mut Value) {
    let instance = match check["instance"].as_str() {
        Some(inner) => format!("{path}.{inner}"),
        None => path.to_owned(),
    };
    check["instance"] = instance.into();
}

pub(super) fn instance_error(path: &str, mut err: Diagnostic) -> Diagnostic {
    if let Some(check) = &mut err.check {
        qualify_check(path, check);
    }
    err
}

fn include_instance(path: &str, child: &Details, checks: &mut Vec<Value>, joints: &mut Vec<Value>) {
    for mut check in child.checks.iter().cloned() {
        qualify_check(path, &mut check);
        checks.push(check);
    }
    if let Some(inner) = child.metadata["joints"].as_array() {
        for mut joint in inner.iter().cloned() {
            for key in ["name", "parent", "child", "motor", "follows"] {
                if let Some(local) = joint[key].as_str() {
                    joint[key] = format!("{path}.{local}").into();
                }
            }
            joints.push(joint);
        }
    }
}

impl Mechanism {
    fn place_pose(
        &self,
        pose: Option<&Args>,
        details: &mut Details,
        previous: Option<&Pose>,
    ) -> Result<Pose> {
        let Self {
            plan, components, ..
        } = self;
        let (active, children) = pose.map(|args| self.split_pose(args)).unwrap_or_default();
        let values = coordinates(plan, &active)?;
        let mut posed = BTreeMap::new();
        let mut local_poses = BTreeMap::new();
        for (id, args) in children {
            let m = self.child(&id)?;
            let owner = &self.instance_owners[&id];
            let component = &components[owner];
            let rest;
            let last = match previous.and_then(|p| p.children.get(&id)) {
                Some(child) => child,
                None => {
                    rest = Pose::new(component.design.geometry.clone());
                    &rest
                }
            };
            let (mut child, mut child_details) = m
                .solve(&args, None, Some(last))
                .map_err(|e| m.child_error(&id, e))?;
            let mut geometry = child.geometry.clone();
            if let Some(plane) = &component.mirror {
                let reflected = last
                    .reflected
                    .as_ref()
                    .unwrap_or(&self.mirrored[owner].geometry);
                geometry.reflect(plane, &mut child_details, Some(reflected))?;
                child.reflected = Some(geometry.clone());
            }
            local_poses.insert(id.clone(), child);
            details
                .diagnostics
                .extend(child_details.diagnostics.iter().cloned());
            posed.insert(
                id,
                super::Design {
                    geometry,
                    details: child_details,
                    ..Default::default()
                },
            );
        }
        if details
            .frames
            .insert("world".into(), Frame::world())
            .is_some()
        {
            return Err(Diagnostic::new("world is reserved"));
        }
        let mut instances = BTreeMap::new();
        for (path, id) in &self.instance_owners {
            // A pose belongs to one copy. A mirror applies to the entire group.
            let design = posed
                .get(path)
                .or_else(|| self.mirrored.get(id))
                .unwrap_or(&components[id].design);
            instances.insert(path.clone(), design);
        }
        let mut joints = Vec::new();
        for (joint, binding) in plan.bindings() {
            let v = &values[&joint.name];
            let mut record = json!({
                "name":joint.name, "kind":joint.kind, "parent":binding.parent, "child":binding.child(),
                "motor":joint.args.opt("motor").map(Expr::name).transpose()?,
                "angle_deg":v.angle, "travel_mm":v.travel,
                "position":v.motion.map(|_| v.position), "rest":v.motion.map(|_| v.rest),
                "follows":joint.args.opt("follows").map(Expr::name).transpose()?,
            });
            if let Some(limit) = joint.tilt_limit {
                record["tilt_deg"] = json!(v.tilt);
                record["tilt_limit_deg"] = limit.into();
                record["twist"] = v.motion.is_some().into();
            }
            joints.push(record);
        }
        let world = details.frames.clone();
        let placed = place(
            self,
            &instances,
            &values,
            &mut details.frames,
            previous.map(|p| &p.geometry),
        )?;
        let mut relationships = BTreeMap::new();
        let mut threads = Threads::new();
        for (name, e) in &plan.fits {
            let (kind, a) = e.call()?;
            a.validate(
                2..=2,
                match kind {
                    "pin_slot" => &["same_way"],
                    "pinched" | "pressed" => &["by"],
                    "threaded" => &["pitch", "min_engagement"],
                    _ => &[],
                },
            )?;
            let (l, r) = (a.pos[0].name()?, a.pos[1].name()?);
            for k in [l, r] {
                let nested = k.split_once('.').is_some_and(|(owner, item)| {
                    instances.get(owner).is_some_and(|v| {
                        v.details.metadata["components"]
                            .as_array()
                            .is_some_and(|cs| cs.iter().any(|c| c["id"] == item))
                    })
                });
                if !components.contains_key(k) && !placed.contains_key(k) && !nested {
                    return Err(Diagnostic::new(format!("unknown fit component '{k}'")));
                }
            }
            let data = match kind {
                "pinched" | "pressed" => {
                    json!({"kind":kind,"held":l,"holder":r,"interference_mm":a.get("by")?.positive()?})
                }
                "threaded" => {
                    let mut spec = json!({"kind":kind,"fastener":l,"recipient":r});
                    let pitch = a.opt("pitch").map(Expr::positive).transpose()?;
                    if let Some(p) = pitch {
                        spec["pitch_mm"] = json!(p);
                    }
                    let required = a.opt("min_engagement").map(Expr::positive).transpose()?;
                    match (placed.get(l), placed.get(r)) {
                        (Some(bolt), Some(nut)) if bolt.has_threads() && nut.has_threads() => {
                            spec["engagement"] = bolt.engagement(nut, pitch, required)?;
                        }
                        _ if required.is_some() => {
                            return Err(Diagnostic::new(
                                "min_engagement requires two modeled components",
                            ));
                        }
                        _ => {
                            threads.insert((l.to_owned(), r.to_owned()));
                        }
                    }
                    spec
                }
                "pin_slot" => json!({"kind":kind,"slot":l,"pin":r,"same_way":a.flag("same_way")?}),
                "motor" => json!({"kind":kind,"drive":l,"driven":r}),
                _ => return Err(Diagnostic::new("unsupported fit")),
            };
            relationships.insert(name, data);
        }
        let checks = if pose.is_some() {
            plan.checks.as_slice()
        } else {
            &[]
        };
        for (line, column, e) in checks {
            let start = details.diagnostics.len();
            let unsupported = || {
                Diagnostic::new("an assembly check supports clearance(a, b) >= limit, no_collisions() or a comparison of dimensions")
                .code(crate::ErrorCode::UnavailableCapability)
            };
            let mut check = || -> Result<Value> {
                if let Expr::Binary(op, l, r) = e {
                    let (a, limit) = match (op.as_str(), l.as_ref(), r.as_ref()) {
                        (">=", Expr::Call(k, a), limit) | ("<=", limit, Expr::Call(k, a))
                            if k == "clearance" =>
                        {
                            (a, limit)
                        }
                        (_, Expr::Call(..), _) | (_, _, Expr::Call(..)) => {
                            return Err(unsupported());
                        }
                        _ => return super::compare("comparison", op, l.number()?, r),
                    };
                    a.validate_signature(&schema::CLEARANCE)?;
                    let (left, right) = (a.pos[0].name()?, a.pos[1].name()?);
                    let limit = limit.mm()?;
                    if limit < 0. {
                        return Err(Diagnostic::new("clearance requires a non-negative limit"));
                    }
                    let get = |id: &str| {
                        placed
                            .get(id)
                            .ok_or_else(|| Diagnostic::new(format!("unknown component '{id}'")))
                    };
                    let contact = get(left)?
                        .clearance(get(right)?)
                        .map_err(|err| contact_error(err, "clearance", left, right))?;
                    let gap = contact.mm;
                    let detail =
                        format!("clearance({left}, {right}) is {gap:.4} mm (>= {limit} mm)");
                    let mut result = json!({"kind":"clearance","name":format!("clearance({left}, {right}) >= {limit} mm"),
                        "measured":gap,"limit":limit,"unit":"mm","detail":detail});
                    if contact.guard > 0. {
                        result["representation"] = "sampled".into();
                        result["resolution_guard_mm"] = contact.guard.into();
                        if !contact.shared && (gap - limit).abs() <= contact.guard {
                            let msg = format!(
                                "clearance({left}, {right}) of {gap:.6} mm is within {:.6} mm of the {limit} mm limit",
                                contact.guard
                            );
                            result["status"] = "unsupported".into();
                            result["detail"] = msg.clone().into();
                            return Err(Diagnostic::new(msg)
                                .code(crate::ErrorCode::UnavailableCapability)
                                .with_check(result));
                        }
                    }
                    if gap + 1e-8 < limit {
                        result["status"] = "failed".into();
                        return Err(Diagnostic::new(detail).with_check(result));
                    }
                    Ok(result)
                } else if let Expr::Call(k, a) = e
                    && k == "no_collisions"
                {
                    a.validate_signature(&schema::NO_COLLISIONS)?;
                    let continuous = a.flag("continuous")?;
                    let Interferences { pairs, engagements } = collisions(&placed, &threads)?;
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
                        return Err(Diagnostic::new(msg)
                            .with_check(json!({"kind":k,"status":"failed","pairs":pairs})));
                    }
                    let mut samples = BTreeMap::new();
                    let mut drives = BTreeMap::new();
                    if let Some(seq) = a.opt("sweep") {
                        let drivers = seq.list()?;
                        if drivers.len() > 16
                            || (!plan.pose_only
                                && drivers.len() * 21 * instances.len().pow(2) > 500_000)
                        {
                            return Err(Diagnostic::new("collision sweep budget exceeded"));
                        }
                        for driver in drivers {
                            let name = driver.name()?;
                            let joint = plan
                                .joints
                                .iter()
                                .find(|joint| joint.name == name)
                                .ok_or_else(|| {
                                    Diagnostic::new(format!("unknown sweep joint '{name}'"))
                                })?;
                            if joint.tilt_limit.is_some() {
                                return Err(Diagnostic::new(
                                    "collision sweeps require a prismatic or revolute joint",
                                )
                                .code(crate::ErrorCode::UnavailableCapability));
                            }
                            let u = joint
                                .motion
                                .ok_or_else(|| Diagnostic::new("cannot sweep a fixed joint"))?;
                            if joint.args.opt("follows").is_some() || drives.contains_key(name) {
                                return Err(Diagnostic::new(
                                    "expected distinct independent sweep joints",
                                ));
                            }
                            let [low, high] = joint
                                .limit
                                .ok_or_else(|| Diagnostic::new("expected 'limit'"))?;
                            drives.insert(name.to_owned(), (u, [low, high]));
                            if continuous || plan.pose_only {
                                continue;
                            }
                            let mut at = active.clone();
                            for i in 0..=20 {
                                let q = if i == 20 {
                                    high
                                } else {
                                    low + (high - low) * (i as f64 / 20.)
                                };
                                at.named.insert(name.to_owned(), Expr::Num(q, u));
                                let sampled = coordinates(plan, &at)?;
                                let sample =
                                    place(self, &instances, &sampled, &mut world.clone(), None)?;
                                let hits = collisions(&sample, &threads)?.pairs;
                                if !hits.is_empty() {
                                    return Err(Diagnostic::new(format!(
                                        "no_collisions failed at {name}={q} {}: {}",
                                        if u == Unit::Length { "mm" } else { "deg" },
                                        hits.join(", ")
                                    ))
                                    .with_check(json!({"kind":k,"status":"failed","pairs":hits,
                                        "driver":name,"position":q,"unit":u.symbol()})));
                                }
                            }
                            samples.insert(name, 21);
                        }
                    }
                    if !engagements.is_empty() {
                        details.diagnostics.push(Warning::new(WarningCode::ThreadFit, "Threaded fits account for interference confined to coaxial shank and pilot envelopes. Verify the thread form and material before manufacture."));
                    }
                    if plan.pose_only && !drives.is_empty() {
                        return Ok(json!({"kind":k,"name":"no_collisions()","status":"not_run",
                            "continuous":continuous,"drivers":drives.keys().collect::<Vec<_>>(),
                            "detail":"no component collisions at the selected pose. The motion sweep was not run",
                            "thread_engagements":engagements}));
                    }
                    if continuous {
                        let path = motion::Path {
                            mechanism: self,
                            instances: &instances,
                            world: &world,
                        };
                        let intervals = path.verify(&active, &drives)?;
                        return Ok(json!({"kind":k,"name":"no_collisions()","continuous":true,
                            "intervals":intervals,"drivers":drives.keys().collect::<Vec<_>>(),
                            "detail":"positive separation over synchronized linear travel from lower to upper limits",
                            "thread_engagements":engagements}));
                    }
                    let detail = if samples.is_empty() {
                        if engagements.is_empty() {
                            "no component collisions detected"
                        } else {
                            "no collisions outside declared thread envelopes"
                        }
                    } else {
                        details.diagnostics.push(Warning::new(WarningCode::SampledMotion, "Collision sweep samples each joint independently. Collisions between samples or during combined motion can be missed."));
                        "no component collisions at the selected pose and 21 samples per driver"
                    };
                    Ok(
                        json!({"kind":k,"name":"no_collisions()","measured":null,"limit":null,
                        "unit":null,"detail":detail,"samples":samples,"thread_engagements":engagements}),
                    )
                } else {
                    Err(unsupported())
                }
            };
            let mut outcome =
                check().map_err(|err| super::check_error(e, err).at_statement(*line, *column));
            let evidence = match &mut outcome {
                Ok(result) => Some(result),
                Err(err) => err.check.as_deref_mut(),
            };
            if let Some(result) = evidence
                && result["kind"] == "no_collisions"
                && placed.values().any(Geometry::sampled)
            {
                result["representation"] = "sampled".into();
            }
            let result = outcome?;
            super::record_check(details, result, plan.source.as_deref(), *line, *column);
            for w in &mut details.diagnostics[start..] {
                w.locate(plan.source.as_deref(), *line, *column);
            }
        }
        // Keep the local records first and use the child state from this pose.
        for (path, design) in &instances {
            let mut child = &design.details;
            if pose.is_some()
                && !posed.contains_key(path)
                && let Some(m) = &components[&self.instance_owners[path]].design.mechanism
                && let Some(checked) = m.rest_details(path)?
            {
                child = checked;
                details
                    .diagnostics
                    .extend(child.diagnostics.iter().cloned());
            }
            include_instance(path, child, &mut details.checks, &mut joints);
        }
        details.metadata["joints"] = joints.into();
        details.metadata["relationships"] = json!(relationships);
        Ok(Pose {
            geometry: Geometry::assembly(placed)?,
            reflected: None,
            children: local_poses,
        })
    }
}
