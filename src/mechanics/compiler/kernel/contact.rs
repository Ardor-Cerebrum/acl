//! Interference checks on placed shapes. Keep one meshed body per component
//! during a check. An explicitly declared threaded fit can account for the
//! annulus between a coaxial smooth shank and a modelled pilot bore.
use super::{Brep, Geometry, Plane, Result, Transform};
use springrep::{
    boolean,
    geom::{Curve, Surface},
    overlap, primitive,
    topo::FaceId,
};

pub(in crate::mechanics::compiler) struct ContactBody(overlap::Body);

impl Geometry {
    pub fn contact_body(&self) -> Result<ContactBody> {
        self.require_analytic()?;
        Ok(ContactBody(overlap::Body::new((*self.body).clone())?))
    }
}
impl ContactBody {
    pub fn shared(&self, other: &Self) -> Result<f64> {
        Ok(overlap::overlap(&self.0, &other.0, &Transform::IDENTITY)?.volume())
    }
}

struct Sleeve {
    base: Plane,
    length: f64,
    radius: f64,
}
const EPS: f64 = 1e-6;

// Require a complete cylindrical wall bounded by two circular ends. An
// interrupted bore, pocket, partial arc or arbitrary declared pair fails
// closed. Derive limits from the final solid, including any later cuts.
fn sleeve(body: &Brep, id: FaceId, inside: bool) -> Option<Sleeve> {
    let f = body.face(id);
    let Surface::Cylinder(c) = &f.surface else {
        return None;
    };
    if f.reversed != inside {
        return None;
    }
    let mut rings: Vec<(f64, f64)> = Vec::new();
    for &lp in &f.loops {
        for &co in &body.lp(lp).coedges {
            let edge = body.coedge(co).edge;
            if body
                .edge_uses(edge)
                .iter()
                .all(|&s| body.coedge_face(s) == id)
            {
                continue;
            }
            let e = body.edge(edge);
            let Curve::Circle(circle) = e.curve.as_ref()? else {
                return None;
            };
            let p = c.frame.to_local(circle.frame.origin);
            if (circle.radius - c.radius).abs() > EPS
                || p.x.hypot(p.y) > EPS
                || circle.frame.z.cross(c.frame.z).norm() > EPS
            {
                return None;
            }
            let angle = (e.range.1 - e.range.0).abs();
            if let Some(r) = rings.iter_mut().find(|(z, _)| (*z - p.z).abs() <= EPS) {
                r.1 += angle
            } else {
                rings.push((p.z, angle));
            }
        }
    }
    if rings.len() != 2
        || rings
            .iter()
            .any(|(_, angle)| (angle - std::f64::consts::TAU).abs() > EPS)
    {
        return None;
    }
    let (lo, hi) = (rings[0].0.min(rings[1].0), rings[0].0.max(rings[1].0));
    Some(Sleeve {
        base: c.frame.translated(c.frame.z * lo),
        length: hi - lo,
        radius: c.radius,
    })
}

impl ContactBody {
    /// This is solely a check on the idealised thread envelopes. Never
    /// change either design or its exports. Recheck all residual material.
    pub fn thread_contact(&self, receiver: &Self) -> Result<bool> {
        let fastener = self.0.brep();
        let target = receiver.0.brep();
        for f in fastener.face_ids() {
            let Some(shank) = sleeve(fastener, f, false) else {
                continue;
            };
            for g in target.face_ids() {
                let Some(bore) = sleeve(target, g, true) else {
                    continue;
                };
                let ratio = bore.radius / shank.radius;
                if !(0.75..1.).contains(&ratio) || shank.base.z.cross(bore.base.z).norm() > 1e-8 {
                    continue;
                }
                let a = bore.base.to_local(shank.base.origin);
                let b = a.z + shank.length * shank.base.z.dot(bore.base.z);
                let start = a.z.min(b).max(0.);
                let end = a.z.max(b).min(bore.length);
                if a.x.hypot(a.y) > EPS || end - start < EPS {
                    continue;
                }
                // Retain the core and anything larger than the shank,
                // including a head, boss or shoulder at either end.
                let axis = bore.base.translated(bore.base.z * (-EPS));
                let major = primitive::cylinder(
                    &axis,
                    shank.radius + EPS,
                    bore.length + 2. * EPS,
                    "major",
                )?;
                let minor =
                    primitive::cylinder(&axis, bore.radius - EPS, bore.length + 2. * EPS, "minor")?;
                let allowance = boolean::difference(&major, &minor)?;
                let rest = boolean::difference(fastener, &allowance)?;
                if rest.solid_ids().next().is_some()
                    && ContactBody(overlap::Body::new(rest)?).shared(receiver)? == 0.
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}
