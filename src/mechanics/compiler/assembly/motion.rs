use super::super::{Design, Geometry};
use super::{
    Args, BTreeMap, Coordinate, Diagnostic, Expr, Frame, Mechanism, Result, Unit, coordinates,
    place,
};

pub(super) struct Path<'a> {
    pub mechanism: &'a Mechanism,
    pub instances: &'a BTreeMap<String, &'a Design>,
    pub world: &'a BTreeMap<String, Frame>,
}

impl Path<'_> {
    pub fn verify(
        &self,
        active: &Args,
        drives: &BTreeMap<String, (Unit, [f64; 2])>,
        fits: &super::Fits<'_>,
    ) -> Result<usize> {
        if drives.is_empty() {
            return Err(Diagnostic::new("continuous motion requires sweep drivers"));
        }
        let at = |t: f64| {
            let mut args = active.clone();
            for (name, &(unit, [lo, hi])) in drives {
                let q = if t == 1. { hi } else { lo + (hi - lo) * t };
                args.named.insert(name.clone(), Expr::Num(q, unit));
            }
            coordinates(&self.mechanism.plan, &args)
        };
        let start = at(0.)?;
        let end = at(1.)?;
        let parents: BTreeMap<_, _> = self
            .mechanism
            .plan
            .bindings()
            .map(|(joint, binding)| (binding.owner.as_str(), (&joint.name, binding)))
            .collect();
        let mut stack = vec![(0., 1., 0u32)];
        let mut count = 0;
        while let Some((lo, hi, depth)) = stack.pop() {
            count += 1;
            if count > 4096 || count * self.instances.len().pow(2) > 500_000 {
                return Err(Diagnostic::new(
                    "continuous motion unresolved within sweep budget",
                ));
            }
            let mid = (lo + hi) * 0.5;
            let mut frames = self.world.clone();
            let placed = place(self.mechanism, self.instances, &at(mid)?, &mut frames, None)?;
            let mut paths = Vec::new();
            for (name, body) in &placed {
                let mut chain = Vec::new();
                let mut owner = name.as_str();
                while let Some(&(joint, binding)) = parents.get(owner) {
                    if chain.len() >= parents.len() {
                        return Err(Diagnostic::new("cyclic motion path"));
                    }
                    let parent = &binding.parent;
                    let pivot = binding.pivot(&frames[parent])?;
                    let bound = travel(body, &pivot, &start[joint], &end[joint], (hi - lo) * 0.5);
                    chain.push((owner, bound));
                    let Some((upstream, _)) = parent.split_once('.') else {
                        break;
                    };
                    owner = upstream;
                }
                chain.reverse();
                paths.push((name, body, chain));
            }
            let mut uncertain = None;
            for (i, (a, first, u)) in paths.iter().enumerate() {
                for (b, second, v) in &paths[i + 1..] {
                    let common = u.iter().zip(v).take_while(|(x, y)| x.0 == y.0).count();
                    let reach: f64 = u[common..].iter().chain(&v[common..]).map(|p| p.1).sum();
                    if reach == 0. {
                        continue;
                    }
                    let gap = first.clearance(second).map_err(|err| {
                        let mut err = super::contact_error(err, "no_collisions", a, b);
                        if let Some(check) = err.check.as_deref_mut() {
                            check["path_fraction"] = mid.into();
                        }
                        err
                    })?;
                    if gap.mm <= reach + gap.guard + 1e-7 {
                        if gap.shared {
                            return Err(moving_contact(fits, (*a, *first), (*b, *second), mid));
                        }
                        uncertain = Some((a, b));
                    }
                }
            }
            if let Some((a, b)) = uncertain {
                if depth >= 32 {
                    return Err(Diagnostic::new(format!(
                        "continuous motion unresolved near t={mid:.9}: ({a}, {b})"
                    )));
                }
                stack.push((mid, hi, depth + 1));
                stack.push((lo, mid, depth + 1));
            }
        }
        Ok(count)
    }
}

fn moving_contact(
    fits: &super::Fits<'_>,
    first: (&String, &Geometry),
    second: (&String, &Geometry),
    mid: f64,
) -> Diagnostic {
    let pair = format!("({}, {})", first.0, second.0);
    let mut evidence = serde_json::json!({
        "kind":"no_collisions","status":"failed","path_fraction":mid,"pairs":[pair]
    });
    if !fits.presses.is_empty() {
        let hits = match fits.collisions([first, second]) {
            Ok(hits) => hits,
            Err(err) => return err,
        };
        if !hits.presses.is_empty() {
            evidence["press_fits"] = hits.presses.into();
            if hits.pairs.is_empty() {
                evidence["status"] = "unsupported".into();
                return Diagnostic::new(format!(
                    "cannot verify a moving press fit continuously at path t={mid:.9}: {pair}"
                ))
                .code(crate::ErrorCode::UnavailableCapability)
                .with_check(evidence);
            }
            evidence["pairs"] = hits.pairs.into();
        }
    }
    Diagnostic::new(format!("no_collisions failed at path t={mid:.9}: {pair}")).with_check(evidence)
}

fn travel(body: &Geometry, axis: &Frame, from: &Coordinate, to: &Coordinate, span: f64) -> f64 {
    let distance = (to.travel - from.travel).abs() * span;
    let angle = (to.angle - from.angle).abs().to_radians() * span;
    if angle == 0. {
        return distance;
    }
    distance + 2. * body.reach(axis) * (angle.min(std::f64::consts::PI) / 2.).sin()
}
