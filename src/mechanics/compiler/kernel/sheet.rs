//! Constant-thickness, right-angle returns along a rectangular sheet edge.
use super::{Args, Diagnostic, Feature, Part, Plane, Result, Vec2, Vec3, axes, extremum, measure};
use springrep::{
    boolean,
    profile::{NamedSegment as S, Profile, Segment},
    sweep,
};
use std::f64::consts::FRAC_PI_2;

impl Part {
    pub(super) fn flange(&mut self, id: &str, a: &Args) -> Result<()> {
        a.validate(2..=2, &["flush", "inset"])?;
        let (owner, side) = a.pos[0]
            .name()?
            .split_once('.')
            .ok_or_else(|| Diagnostic::new("expected sheet edge"))?;
        let base = self
            .features
            .get(owner)
            .ok_or_else(|| Diagnostic::new("unknown sheet"))?;
        let err = || Diagnostic::new("expected a flush flange on a rectangular XY sheet");
        let Some((sheet, t, false)) = &base.tool else {
            return Err(err());
        };
        let [profile] = sheet.profiles.as_slice() else {
            return Err(err());
        };
        let straight = |s: &S| matches!(s.segment,Segment::Line{a,b} if (a.x-b.x).abs().min((a.y-b.y).abs())<1e-8);
        if !a.flag("flush")?
            || sheet.plane.z != Vec3::Z
            || *t <= 0.
            || profile.loops.len() != 1
            || profile.loops[0].segments.len() != 4
            || !profile.loops[0].segments.iter().all(straight)
        {
            return Err(err());
        }
        let t = *t;
        let height = a.pos[1].positive()?;
        let inset = a.length("inset", 0.)?;
        let n = axes(side, 0.)?.z;
        if n.z != 0. {
            return Err(err());
        }
        let along = n.cross(Vec3::Z);
        let lo = -extremum(&base.bounds, -along) + inset;
        let hi = extremum(&base.bounds, along) - inset;
        let outer = extremum(&base.bounds, n);
        let radius = 2. * t;
        if hi <= lo
            || inset < 0.
            || height <= radius
            || outer + extremum(&base.bounds, -n) <= radius
        {
            return Err(Diagnostic::new("flange does not fit sheet"));
        }
        let origin = n * outer + along * lo + Vec3::Z * base.bounds.min.z;
        let section = Plane::new(origin, along, n)?;
        // Remove the old strip, then join the quarter bend and upright leg.
        let strip = Profile::rect(Vec2::new(-t, t / 2.), radius, t);
        let tool = sweep::extrude(&strip, &section, hi - lo, id)?;
        let mut flat = boolean::difference(self.body()?, &tool)?;
        if inset > 0. {
            // Relief leaves the material on either end free to bend. This K factor
            // is inferred from one published design, not a fabrication standard.
            let relief = 1.1 * t;
            let allowance = FRAC_PI_2 * (t + 0.45 * t);
            let depth = 2. * radius - allowance / 2.;
            if inset < relief || outer + extremum(&base.bounds, -n) <= depth {
                return Err(Diagnostic::new("insufficient space for bend relief"));
            }
            let cut = Profile::rect(Vec2::new(-depth * 0.5, t / 2.), depth, t);
            for shift in [-relief, hi - lo] {
                let notch = sweep::extrude(&cut, &section.translated(along * shift), relief, id)?;
                flat = boolean::difference(&flat, &notch)?;
            }
        }
        let bend = Vec2::new(-radius, radius);
        let v = Vec2::new;
        let wall = Profile::outline(vec![
            S::arc(bend, radius, -FRAC_PI_2, FRAC_PI_2, "outer_bend"),
            S::line(v(0., radius), v(0., height), "start"),
            S::line(v(0., height), v(-t, height), "rim"),
            S::line(v(-t, height), v(-t, radius), "end"),
            S::arc(bend, t, 0., -FRAC_PI_2, "inner_bend"),
            S::line(v(-radius, t), v(-radius, 0.), "foot"),
        ]);
        let leg = sweep::extrude(&wall, &section, hi - lo, id)?;
        let face = axes(side, outer)?;
        let back = Plane::new(face.origin - n * t, -n, face.x)?;
        self.solid = Some(boolean::union(&flat, &leg)?);
        self.features.insert(
            id.into(),
            Feature {
                bounds: measure::bbox(&leg),
                caps: Some((face, back)),
                tool: None,
            },
        );
        Ok(())
    }
}
