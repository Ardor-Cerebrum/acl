use super::{Brep, Diagnostic, Geometry, Plane, Result, Transform, mesh, sculpt};
use springrep::{
    boolean, check,
    geom::{Curve, Surface},
    measure, overlap, primitive,
    topo::FaceId,
};

pub(in crate::mechanics::compiler) struct ContactBody(overlap::Body);

impl Geometry {
    pub fn contact_body(&self) -> Result<Option<ContactBody>> {
        if self.sampled() {
            return Ok(None);
        }
        Ok(Some(ContactBody(overlap::Body::new(self.brep().clone())?)))
    }
}
impl ContactBody {
    pub fn shared(&self, other: &Self) -> Result<f64> {
        Ok(overlap::overlap(&self.0, &other.0, &Transform::IDENTITY)?.volume())
    }
}

pub(in crate::mechanics::compiler) struct Gap {
    pub mm: f64,
    pub guard: f64,
    pub shared: bool,
}

const CHORD: f64 = 0.01;

fn unresolved(reason: impl std::fmt::Display) -> Diagnostic {
    Diagnostic::new(format!("sampled contact unresolved: {reason}"))
        .code(crate::ErrorCode::UnavailableCapability)
}

impl Geometry {
    fn guard(&self) -> f64 {
        self.samples
            .iter()
            .map(|s| 0.5 * s.surface.pitch)
            .fold(CHORD, f64::max)
    }

    fn box_separation(&self, other: &Self) -> f64 {
        let (a, b) = (self.bounds(), other.bounds());
        [a.min - b.max, b.min - a.max]
            .into_iter()
            .flat_map(|v| v.to_array())
            .fold(f64::NEG_INFINITY, f64::max)
    }

    fn facets(&self) -> Result<mesh::Mesh> {
        if !self.sampled() {
            return mesh::tessellate(self.brep(), &mesh::MeshOptions::new(CHORD, 0.08))
                .map_err(unresolved);
        }
        let [sample] = self.samples.as_slice() else {
            return Err(unresolved("expected one surface per leaf"));
        };
        let mut m = mesh::Mesh::default();
        m.positions = sample.positions().collect();
        m.triangles = sample.faces().map(|ids| ids.map(|v| v as u32)).collect();
        Ok(m)
    }

    pub fn clearance(&self, other: &Self) -> Result<Gap> {
        if !self.sampled() && !other.sampled() {
            let m = overlap::between(self.brep(), other.brep())?;
            return Ok(Gap {
                mm: match m {
                    overlap::Meeting::Apart(d) => d,
                    _ => 0.,
                },
                guard: 0.,
                shared: matches!(m, overlap::Meeting::Shared(_)),
            });
        }
        if !self.groups.is_empty() {
            let mut best = Gap {
                mm: f64::INFINITY,
                guard: 0.,
                shared: false,
            };
            for child in self.groups.values() {
                let gap = child.clearance(other)?;
                if gap.shared {
                    return Ok(gap);
                }
                best.mm = best.mm.min(gap.mm);
                best.guard = best.guard.max(gap.guard);
            }
            return Ok(best);
        }
        if !other.groups.is_empty() {
            return other.clearance(self);
        }
        let (a, b) = (self.facets()?, other.facets()?);
        let guard = self.guard() + other.guard();
        let separation = self.box_separation(other);
        if separation <= 0.
            && let Some(volume) = sculpt::intersection_volume(&a, &b).map_err(unresolved)?
        {
            if volume <= overlap::TOUCHING_MM3.max(guard.powi(3)) || separation > -guard {
                return Err(unresolved(format!(
                    "intersection too small for a {guard:.6} mm resolution guard"
                )));
            }
            return Ok(Gap {
                mm: 0.,
                guard,
                shared: true,
            });
        }
        let mm = mesh::surface_gap(&a, &b);
        if !mm.is_finite() || mm <= guard {
            return Err(unresolved(format!(
                "surface gap {mm:.6} mm is within the {guard:.6} mm resolution guard"
            )));
        }
        Ok(Gap {
            mm,
            guard,
            shared: false,
        })
    }

    pub fn sampled_overlap(&self, other: &Self) -> Result<bool> {
        if self.box_separation(other) > self.guard() + other.guard() {
            return Ok(false);
        }
        if !self.groups.is_empty() {
            for part in self.groups.values() {
                if part.sampled_overlap(other)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        if !other.groups.is_empty() {
            return other.sampled_overlap(self);
        }
        Ok(self.clearance(other)?.shared)
    }
}

struct Sleeve {
    base: Plane,
    length: f64,
    radius: f64,
}
const EPS: f64 = 1e-6;

impl Sleeve {
    fn span_on(&self, bore: &Self) -> Option<(f64, f64)> {
        let start = bore.base.to_local(self.base.origin);
        let end = bore
            .base
            .to_local(self.base.origin + self.base.z * self.length);
        if self.base.z.cross(bore.base.z).norm() > 1e-8
            || start.x.hypot(start.y) > EPS
            || end.x.hypot(end.y) > EPS
        {
            return None;
        }
        let lo = start.z.min(end.z).max(0.);
        let hi = start.z.max(end.z).min(bore.length);
        (hi - lo >= EPS).then_some((lo, hi))
    }
}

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

pub(in crate::mechanics::compiler) struct PressContact {
    pub measured_mm: Option<f64>,
    pub shared_mm3: f64,
    pub regions: usize,
    pub confined: bool,
}

impl ContactBody {
    pub fn press_contact(&self, holder: &Self) -> Result<Option<PressContact>> {
        let shared = boolean::intersection(self.0.brep(), holder.0.brep())?;
        let shared_mm3 = measure::volume(&shared);
        if shared_mm3 <= overlap::TOUCHING_MM3 {
            return Ok(None);
        }
        let pin = &boolean::unify(self.0.brep())?;
        let socket = &boolean::unify(holder.0.brep())?;
        let mut contact = PressContact {
            measured_mm: None,
            shared_mm3,
            regions: shared.solid_ids().count(),
            confined: false,
        };
        let mut seats = pin
            .face_ids()
            .filter_map(|f| sleeve(pin, f, false))
            .flat_map(|shaft| {
                socket.face_ids().filter_map(move |f| {
                    let bore = sleeve(socket, f, true)?;
                    let (lo, hi) = shaft.span_on(&bore)?;
                    (shaft.radius > bore.radius).then_some((shaft.radius, bore, lo, hi))
                })
            });
        let Some((radius, bore, lo, hi)) = seats.next() else {
            return Ok(Some(contact));
        };
        if seats.next().is_some() {
            return Ok(Some(contact));
        }
        contact.measured_mm = Some(2. * (radius - bore.radius));
        if contact.regions != 1 || shared.face_count() != 4 || !check::check(&shared).is_empty() {
            return Ok(Some(contact));
        }
        let wall = |inside, r: f64| {
            shared
                .face_ids()
                .filter_map(|f| sleeve(&shared, f, inside))
                .any(|s| {
                    (s.radius - r).abs() <= EPS
                        && (s.length - (hi - lo)).abs() <= EPS
                        && s.span_on(&bore)
                            .is_some_and(|(a, b)| (lo - a).abs() <= EPS && (hi - b).abs() <= EPS)
                })
        };
        let volume =
            std::f64::consts::PI * (radius * radius - bore.radius * bore.radius) * (hi - lo);
        let caps = shared.face_ids().filter(|&f| {
            matches!(&shared.face(f).surface, Surface::Plane(p) if p.frame.z.cross(bore.base.z).norm() <= 1e-8)
        });
        contact.confined = caps.count() == 2
            && wall(false, radius)
            && wall(true, bore.radius)
            && (shared_mm3 - volume).abs() <= volume * 1e-6;
        Ok(Some(contact))
    }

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
                if !(0.75..1.).contains(&ratio) || shank.span_on(&bore).is_none() {
                    continue;
                }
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
