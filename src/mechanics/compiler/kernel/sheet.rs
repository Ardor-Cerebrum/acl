//! Constant-thickness bends. Work in the local section of the edge, keeping
//! the developed position separately from the folded one.
use super::{
    Args, Brep, Details, Diagnostic, Feature, Part, Plane, Result, Vec2, Vec3, axes, extremum,
    measure,
};
use crate::schema::mechanics as schema;
use crate::{Warning, WarningCode};
use springrep::{
    boolean,
    profile::{NamedSegment as S, Profile, Segment},
    sweep,
};
use std::f64::consts::{FRAC_PI_2, PI};

#[derive(Clone, Copy)]
struct Edge {
    section: Plane,
    flat: Plane,
    width: f64,
    thickness: f64,
    available: f64,
}

pub(super) struct Bend {
    edge: Edge,
    next: Edge,
    allowance: f64,
    setback: f64,
    notch: f64,
    source: String,
    id: String,
}

fn strip(section: Plane, width: f64, t: f64, length: f64, id: &str) -> Result<Brep> {
    let profile = Profile::rect(Vec2::new(length / 2., t / 2.), length.abs(), t);
    Ok(sweep::extrude(&profile, &section, width, id)?)
}

fn relief(
    mut body: Brep,
    section: Plane,
    width: f64,
    t: f64,
    depth: f64,
    id: &str,
) -> Result<Brep> {
    if depth > 0. {
        let span = 1.1 * t;
        for shift in [-span, width] {
            let tool = strip(section.translated(section.z * shift), span, t, -depth, id)?;
            body = boolean::difference(&body, &tool)?;
        }
    }
    Ok(body)
}

impl Part {
    fn edge(&self, target: &str, inset: f64) -> Result<Edge> {
        let err = || Diagnostic::new("expected an unused rectangular sheet edge or flange rim");
        let (owner, side) = target.split_once('.').ok_or_else(err)?;
        if self.bends.iter().any(|b| b.source == target) {
            return Err(err());
        }
        if side == "rim" {
            if inset != 0. {
                return Err(Diagnostic::new("a continuation uses the full flange rim"));
            }
            return self
                .bends
                .iter()
                .find(|b| b.id == owner)
                .map(|b| b.next)
                .ok_or_else(err);
        }
        let base = self.features.get(owner).ok_or_else(err)?;
        let Some((sheet, t, false)) = &base.tool else {
            return Err(err());
        };
        let [profile] = sheet.profiles.as_slice() else {
            return Err(err());
        };
        let straight = |s: &S| matches!(s.segment,Segment::Line{a,b} if (a.x-b.x).abs().min((a.y-b.y).abs())<1e-8);
        if sheet.plane.z != Vec3::Z
            || sheet.plane.x != Vec3::X
            || *t <= 0.
            || profile.loops.len() != 1
            || profile.loops[0].segments.len() != 4
            || !profile.loops[0].segments.iter().all(straight)
            || !matches!(side, "front" | "back" | "left" | "right")
        {
            return Err(err());
        }
        let n = axes(side, 0.)?.z;
        let along = n.cross(Vec3::Z);
        let lo = -extremum(&base.bounds, -along) + inset;
        let hi = extremum(&base.bounds, along) - inset;
        let outer = extremum(&base.bounds, n);
        let origin = n * outer + along * lo + Vec3::Z * base.bounds.min.z;
        let section = Plane::new(origin, along, n)?;
        Ok(Edge {
            section,
            flat: section,
            width: hi - lo,
            thickness: *t,
            available: outer + extremum(&base.bounds, -n),
        })
    }

    pub(super) fn flange(&mut self, id: &str, a: &Args, d: &mut Details) -> Result<()> {
        a.validate_signature(&schema::FLANGE)?;
        if !a.flag("flush")? {
            return Err(Diagnostic::new("flange requires flush:true"));
        }
        let source = a.pos[0].name()?;
        let height = a.pos[1].positive()?;
        let inset = a.length("inset", 0.)?;
        let edge = self.edge(source, inset)?;
        let Edge {
            section,
            flat,
            width,
            thickness: t,
            available,
        } = edge;
        let angle = a
            .opt("angle")
            .map(super::Expr::angle)
            .transpose()?
            .unwrap_or(FRAC_PI_2);
        let inner = a.length("radius", t)?;
        let k = a
            .opt("k")
            .map(super::Expr::scalar)
            .transpose()?
            .unwrap_or(0.45);
        if !(0. < angle && angle < PI) || inner <= 0. || !(0. ..=1.).contains(&k) {
            return Err(Diagnostic::new("invalid bend angle, radius or K factor"));
        }
        let outer = inner + t;
        let setback = if angle == FRAC_PI_2 {
            outer
        } else {
            outer * (angle / 2.).tan()
        };
        let length = height - setback;
        let allowance = angle * (inner + k * t);
        let notch = if inset > 0. {
            2. * setback - allowance / 2.
        } else {
            0.
        };
        if width <= 0.
            || inset < 0.
            || length <= 0.
            || available <= setback.max(notch)
            || (inset > 0. && inset < 1.1 * t)
        {
            return Err(Diagnostic::new("flange does not fit sheet or bend relief"));
        }
        let tool = strip(section, width, t, -setback, id)?;
        let before = self.body()?;
        let trimmed = boolean::difference(before, &tool)?;
        let removed = measure::volume(before) - measure::volume(&trimmed);
        if (removed - width * t * setback).abs() > 1e-6 * removed.max(1.) {
            return Err(Diagnostic::new("bend crosses a cut or an earlier bend"));
        }
        let trimmed = relief(trimmed, section, width, t, notch, id)?;
        let (sin, cos) = if angle == FRAC_PI_2 {
            (1., 0.)
        } else {
            angle.sin_cos()
        };
        let axis = Vec2::new(cos, sin);
        let normal = axis.perp();
        let bend = Vec2::new(-setback, outer);
        let p = axis * setback;
        let end = axis * height;
        let wall = Profile::outline(vec![
            S::arc(bend, outer, -FRAC_PI_2, angle, "outer_bend"),
            S::line(p, end, "start"),
            S::line(end, end + normal * t, "rim"),
            S::line(end + normal * t, p + normal * t, "end"),
            S::arc(bend, inner, angle - FRAC_PI_2, -angle, "inner_bend"),
            S::line(Vec2::new(-setback, t), Vec2::new(-setback, 0.), "foot"),
        ]);
        let leg = sweep::extrude(&wall, &section, width, id)?;
        let joined = boolean::union(&trimmed, &leg)?;
        let expected = measure::volume(&trimmed) + measure::volume(&leg);
        if joined.solid_ids().count() != before.solid_ids().count()
            || (measure::volume(&joined) - expected).abs() > 1e-7 * expected
        {
            return Err(Diagnostic::new("flange crosses another wall"));
        }
        let tangent = section.x * cos + section.y * sin;
        let outward = section.x * sin - section.y * cos;
        let corner = section.origin - section.z * section.origin.dot(section.z);
        let face = Plane::new(
            if angle == FRAC_PI_2 {
                corner - section.y * corner.dot(section.y)
            } else {
                corner
            },
            outward,
            -section.z,
        )?;
        let back = Plane::new(face.origin - outward * t, -outward, face.x)?;
        let next = Edge {
            section: Plane::new(section.origin + tangent * height, section.z, tangent)?,
            flat: flat.translated(flat.x * (length + allowance - setback)),
            available: length,
            ..edge
        };
        if self.bends.is_empty() {
            self.blank = Some(before.clone());
        }
        self.bends.push(Bend {
            id: id.into(),
            edge,
            next,
            allowance,
            setback,
            notch,
            source: source.into(),
        });
        self.solid = Some(joined);
        self.features.insert(
            id.into(),
            Feature {
                bounds: measure::bbox(&leg),
                caps: Some((face, back)),
                tool: None,
            },
        );
        d.metadata["bends"][id] = serde_json::json!({"angle_deg":angle.to_degrees(),"radius_mm":inner,"k":k,
            "allowance_mm":allowance,"setback_mm":setback,"deduction_mm":2.*setback-allowance});
        if a.opt("k").is_none() || a.opt("radius").is_none() || inset > 0. {
            d.diagnostics.push(Warning::new(WarningCode::BendDefaults, "Flush bend uses default radius, K factor or end relief. Check bend data against tooling."));
        }
        Ok(())
    }

    pub(super) fn unfold(&mut self, id: &str, a: &Args) -> Result<()> {
        a.validate_signature(&schema::UNFOLD)?;
        // Keep all cuts already present in the flat stock. A cut in a wall
        // would need a separate projection into developed coordinates.
        let err = || Diagnostic::new("unfold requires uninterrupted flanges after the blank");
        let mut blank = self.blank.take().ok_or_else(err)?;
        if blank.solid_ids().count() != 1 {
            return Err(err());
        }
        if !self
            .bends
            .iter()
            .rev()
            .zip(self.history.iter().rev())
            .all(|(b, id)| b.id == *id)
        {
            return Err(err());
        }
        for b in &self.bends {
            let Edge {
                flat,
                width,
                thickness,
                ..
            } = b.edge;
            blank = relief(blank, flat, width, thickness, b.notch, id)?;
            let delta = b.next.available + b.allowance - b.setback;
            if delta.abs() < 1e-8 {
                continue;
            }
            let tool = strip(flat, width, thickness, delta, id)?;
            let expected = measure::volume(&blank) + width * thickness * delta;
            blank = if delta > 0. {
                boolean::union(&blank, &tool)?
            } else {
                boolean::difference(&blank, &tool)?
            };
            if blank.solid_ids().count() != 1
                || (measure::volume(&blank) - expected).abs() > 1e-7 * expected
            {
                return Err(Diagnostic::new("overlapping flat flanges"));
            }
        }
        self.solid = Some(blank);
        self.features.clear();
        self.additions.clear();
        self.cuts.clear();
        self.drills.clear();
        self.pilot_sizes.clear();
        self.bends.clear();
        self.features.insert(
            id.into(),
            Feature {
                bounds: measure::bbox(self.body()?),
                caps: None,
                tool: None,
            },
        );
        Ok(())
    }
}
