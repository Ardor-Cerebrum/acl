//! Conservative subdivision of one coordinated path. For every interval
//! compare the separation at its midpoint with an upper bound on relative
//! movement. An inconclusive interval can never produce a successful check.
use super::super::{Design, Geometry};
use super::{
    Args, BTreeMap, BTreeSet, Coordinate, Diagnostic, Expr, Frame, Plan, Result, Unit, coordinates,
    place,
};

pub(super) struct Path<'a> {
    pub plan: &'a Plan,
    pub instances: &'a BTreeMap<String, &'a Design>,
    pub children: &'a BTreeSet<&'a str>,
    pub bindings: &'a [(String, Expr)],
    pub world: &'a BTreeMap<String, Frame>,
}

impl Path<'_> {
    pub fn verify(
        &self,
        active: &Args,
        drives: &BTreeMap<String, (Unit, [f64; 2])>,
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
            coordinates(&self.plan.joints, &args)
        };
        // A follower is affine in its leader. Endpoint differences therefore
        // bound its travel too, even if no independent driver names it.
        let start = at(0.)?;
        let end = at(1.)?;
        let mut parents = BTreeMap::new();
        for (joint, expr) in self.bindings {
            let (_, a) = expr.call()?;
            let (owner, _) = a.pos[1].name()?.split_once('.').unwrap();
            parents.insert(owner, (joint, a));
        }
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
            let placed = place(
                self.instances,
                self.children,
                self.bindings,
                &at(mid)?,
                &mut frames,
                None,
            )?;
            let mut paths = Vec::new();
            for (name, body) in &placed {
                let mut chain = Vec::new();
                let mut owner = name.as_str();
                while let Some(&(joint, args)) = parents.get(owner) {
                    if chain.len() >= parents.len() {
                        return Err(Diagnostic::new("cyclic motion path"));
                    }
                    let parent = args.pos[0].name()?;
                    let mut pivot = frames[parent].clone();
                    if let Some(offset) = args.opt("offset_a") {
                        pivot = pivot.local_offset(offset)?;
                    }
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
                    // Rigid motion shared by both bodies cannot change their gap.
                    let common = u.iter().zip(v).take_while(|(x, y)| x.0 == y.0).count();
                    let reach: f64 = u[common..].iter().chain(&v[common..]).map(|p| p.1).sum();
                    if reach == 0. {
                        continue;
                    } // static pairs were checked at the selected pose
                    let gap = first.clearance(second)?;
                    if gap <= reach + 1e-7 {
                        if gap == 0. && first.contact_body()?.shared(&second.contact_body()?)? > 0.
                        {
                            return Err(Diagnostic::new(format!(
                                "no_collisions failed at path t={mid:.9}: ({a}, {b})"
                            )));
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

// Apply ancestor transforms first. Each joint sees the original distances
// to its axis because the preceding transforms move pivot and body together.
fn travel(body: &Geometry, axis: &Frame, from: &Coordinate, to: &Coordinate, span: f64) -> f64 {
    let distance = (to.travel - from.travel).abs() * span;
    let angle = (to.angle - from.angle).abs().to_radians() * span;
    if angle == 0. {
        return distance;
    }
    distance + 2. * body.reach(axis) * (angle.min(std::f64::consts::PI) / 2.).sin()
}
