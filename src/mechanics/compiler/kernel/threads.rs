//! Metric V profiles and their placement. Distances are in millimetres.
use super::{
    Args, Brep, Details, Diagnostic, Part, Plane, Result, Vec2, axes,
    paths::{hand, helix, turns},
};
use crate::{Warning, WarningCode};
use springrep::{
    boolean, primitive,
    profile::{Profile, Segment},
    sweep,
};

#[derive(Clone, Copy, Debug)]
pub(super) struct Thread {
    pub axis: Plane,
    pub hand: f64,
    pub inside: bool,
    pub major: f64,
    pub pitch: f64,
    pub allowance: f64,
    pub start: f64,
    pub end: f64,
}

// Fundamental deviations from the basic profile. At maximum material
// 6H starts at the basic size, and 6g lowers the screw diameters.
pub(super) fn tolerance(major: f64, pitch: f64, class: Option<&str>, inside: bool) -> Result<f64> {
    let Some(class) = class else { return Ok(0.) };
    if class != if inside { "6H" } else { "6g" } {
        return Err(Diagnostic::new("expected internal 6H or external 6g"));
    }
    let deviation = match (major, pitch) {
        (4., 0.7) => 0.022,
        (5., 0.8) => 0.024,
        (6., 1.) => 0.026,
        (8., 1.25) => 0.028,
        (10., 1.5) => 0.032,
        (12., 1.75) => 0.034,
        _ => {
            return Err(Diagnostic::new(
                "class requires coarse M4, M5, M6, M8, M10 or M12",
            ));
        }
    };
    Ok(if inside { 0. } else { deviation })
}

struct ThreadStock {
    axis: Plane,
    height: f64,
    radius: f64,
    inside: bool,
}

impl Part {
    pub(super) fn thread(&mut self, id: &str, a: &Args, details: &mut Details) -> Result<()> {
        let custom = a.opt("depth").is_some();
        a.validate(
            1..=1,
            if custom {
                &["from", "pitch", "length", "hand", "depth"]
            } else {
                &["from", "pitch", "length", "hand", "class", "runout"]
            },
        )?;
        let (stock, face) = a.pos[0]
            .name()?
            .split_once('.')
            .ok_or_else(|| Diagnostic::new("expected a cylindrical side or bore"))?;
        let invalid = || Diagnostic::new("expected an end of the extruded cylinder");
        let (sketch, height, cut) = self
            .features
            .get(stock)
            .and_then(|f| f.tool.as_ref())
            .ok_or_else(invalid)?;
        match (face, *cut) {
            ("sides", false) => (),
            ("walls", true) if custom => (),
            _ => {
                return Err(Diagnostic::new(
                    "expected cylinder.sides or bore.walls with explicit depth",
                ));
            }
        }
        let [profile] = sketch.profiles.as_slice() else {
            return Err(invalid());
        };
        let [lp] = profile.loops.as_slice() else {
            return Err(invalid());
        };
        let [seg] = lp.segments.as_slice() else {
            return Err(invalid());
        };
        let Segment::Circle { center, radius, .. } = seg.segment else {
            return Err(invalid());
        };
        let cap = match a.opt("from") {
            None if custom => "start",
            _ => {
                a.get("from")?
                    .name()?
                    .split_once('.')
                    .filter(|(name, _)| *name == stock)
                    .ok_or_else(invalid)?
                    .1
            }
        };
        let plane = sketch.plane;
        let start = plane.at(center.x, center.y);
        let forward = plane.z * height.signum();
        let end = match cap {
            "start" => false,
            "end" => true,
            "top" | "bottom" | "front" | "back" | "left" | "right" => {
                let dot = axes(cap, 0.)?.z.dot(forward);
                if dot.abs() < 1. - 1e-9 {
                    return Err(invalid());
                }
                dot > 0.
            }
            _ => return Err(invalid()),
        };
        let axis = if end {
            Plane::new(start, forward, plane.x)?
        } else {
            Plane::new(start + plane.z * *height, -forward, plane.x)?
        };
        let height = height.abs();
        if custom {
            let blank = ThreadStock {
                axis,
                height,
                radius,
                inside: *cut,
            };
            let tool = self.custom_thread(id, a, details, blank)?;
            return self.apply(id, tool, true, None);
        }
        let pitch = a.get("pitch")?.positive()?;
        let length = a.get("length")?.positive()?;
        let depth = 17. * 3_f64.sqrt() * pitch / 48.;
        if length > height || length < pitch / 2. || depth >= radius {
            return Err(Diagnostic::new("invalid thread dimensions"));
        }
        let class = a.opt("class").map(super::Expr::text).transpose()?;
        let runout = a
            .opt("runout")
            .map(super::Expr::positive)
            .transpose()?
            .unwrap_or(0.);
        let start = height - length;
        let hand = hand(a)?;
        let major = 2. * radius;
        let allowance = tolerance(major, pitch, class, false)?;
        let crest = radius - allowance / 2.;
        let axis = axis.translated(axis.z * start);
        if (runout > 0. && length - runout < pitch) || depth >= crest {
            return Err(Diagnostic::new("invalid thread runout or root"));
        }
        if allowance > 0. {
            // Turn the blank down to the upper major limit before cutting flanks.
            let sleeve = primitive::cylinder(&axis, radius + 0.05 * pitch, length, id)?;
            let core = primitive::cylinder(&axis, crest, length, id)?;
            self.apply(id, boolean::difference(&sleeve, &core)?, true, None)?;
        }
        let z = pitch * 7. / 16.;
        let (outer, inner) = (crest + 0.05 * pitch, crest - depth);
        let half_width = pitch * (7. / 16. + 0.05 / 3_f64.sqrt());
        let cutter = flanks(z, (outer, half_width), (inner, pitch / 12.));
        let mut tool = groove(id, &axis, &cutter, pitch, length, hand)?;
        if runout > 0. {
            // A conical core progressively shallows the groove towards the shoulder.
            let extra = 0.06 * pitch;
            let begin = axis.translated(-axis.z * extra);
            let core = primitive::cone(
                &begin,
                crest + depth * extra / runout,
                inner,
                runout + extra,
                id,
            )?;
            tool = boolean::difference(&tool, &core)?;
        }
        details.metadata["thread_geometry"][id] = serde_json::json!({"major_mm":major-allowance,"minor_mm":2.*inner,"pitch_mm":pitch,"class":class,"runout_mm":runout,"hand":if hand>0.{"right"}else{"left"}});
        if class.is_none() || runout == 0. {
            details.diagnostics.push(Warning::new(WarningCode::ThreadProfile, "External thread uses a flat-root 60 degree profile with unspecified class or abrupt runout."));
        }
        self.apply(id, tool, true, None)?;
        self.threads.push(Thread {
            axis,
            major,
            pitch,
            hand,
            allowance,
            inside: false,
            start: runout.max(pitch),
            end: length,
        });
        Ok(())
    }

    // A supplied radial depth describes a custom profile. Do not infer an
    // ISO fit or tolerance class for it.
    fn custom_thread(
        &self,
        id: &str,
        a: &Args,
        details: &mut Details,
        blank: ThreadStock,
    ) -> Result<Brep> {
        let ThreadStock {
            axis,
            height,
            radius,
            inside,
        } = blank;
        let pitch = a.get("pitch")?.positive()?;
        let depth = a.get("depth")?.positive()?;
        let bounds = super::measure::bbox(self.body()?);
        let body_lo = -super::extremum(&bounds, -axis.z) - axis.origin.dot(axis.z);
        let body_hi = super::extremum(&bounds, axis.z) - axis.origin.dot(axis.z);
        let hi = height.min(body_hi);
        let available = hi - body_lo.max(0.);
        let length = a
            .opt("length")
            .map(super::Expr::positive)
            .transpose()?
            .unwrap_or(available);
        let lo = hi - length;
        let flat = pitch / if inside { 8. } else { 12. };
        let margin = (pitch / 2. - flat) * 3_f64.sqrt() - depth;
        if length > available + 1e-8
            || length <= 0.
            || margin <= 1e-6
            || (!inside && depth >= radius)
        {
            return Err(Diagnostic::new("invalid thread depth, pitch or length"));
        }
        let overlap = (pitch * 0.04).min(margin / 2.).min(radius / 4.);
        let half = flat + (depth + overlap) / 3_f64.sqrt();
        let (outer, inner) = if inside {
            ((radius + depth, flat), (radius - overlap, half))
        } else {
            ((radius + overlap, half), (radius - depth, flat))
        };
        let cutter = flanks(0., outer, inner);
        let start = axis.translated(axis.z * (lo - pitch));
        // Extend by one turn at both ends so a helix end face cannot
        // truncate a flank. Trim the tool at any blind end.
        let hand = hand(a)?;
        let mut tool = groove(id, &start, &cutter, pitch, length + 2. * pitch, hand)?;
        if lo > body_lo + 1e-8 {
            tool = boolean::split(&tool, axis.origin + axis.z * lo, axis.z)?.0;
        }
        if hi < body_hi - 1e-8 {
            tool = boolean::split(&tool, axis.origin + axis.z * hi, axis.z)?.1;
        }
        let (major, minor) = if inside {
            (radius + depth, radius)
        } else {
            (radius, radius - depth)
        };
        details.metadata["thread_geometry"][id] = serde_json::json!({
            "major_mm":2.*major, "minor_mm":2.*minor, "pitch_mm":pitch,
            "depth_mm":depth, "length_mm":length, "internal":inside,
            "hand": if hand>0. {"right"} else {"left"}
        });
        details.diagnostics.push(Warning::new(
            WarningCode::ThreadProfile,
            "Custom thread uses a flat-root 60 degree profile without a tolerance class.",
        ));
        Ok(tool)
    }
}

fn flanks(z: f64, (outer, a): (f64, f64), (inner, b): (f64, f64)) -> Profile {
    Profile::polygon(
        &[
            Vec2::new(outer, z - a),
            Vec2::new(inner, z - b),
            Vec2::new(inner, z + b),
            Vec2::new(outer, z + a),
        ],
        &["flank"; 4],
    )
}

fn groove(
    id: &str,
    axis: &Plane,
    cutter: &Profile,
    pitch: f64,
    length: f64,
    sign: f64,
) -> Result<Brep> {
    let mut tool = sweep::helix(
        cutter,
        &axes("xz", 0.)?,
        &helix(pitch, sign),
        turns(length / pitch)?,
        id,
    )?;
    tool.transform(&axis.to_transform());
    Ok(tool)
}

#[derive(Clone, Copy)]
pub(super) struct Metric {
    pub major: f64,
    pub pitch: f64,
    pub drill: f64,
}

impl Metric {
    pub fn parse(spec: &str) -> Result<Self> {
        let (size, step) = spec
            .split_once(['x', '×'])
            .map_or((spec, None), |(size, step)| (size, Some(step)));
        let invalid = || Diagnostic::new("unsupported metric thread designation");
        let (major, coarse, drill) = match size {
            "M1.6" => (1.6, 0.35, 1.25),
            "M2" => (2., 0.4, 1.6),
            "M2.5" => (2.5, 0.45, 2.05),
            "M3" => (3., 0.5, 2.5),
            "M4" => (4., 0.7, 3.3),
            "M5" => (5., 0.8, 4.2),
            "M6" => (6., 1., 5.),
            "M8" => (8., 1.25, 6.8),
            "M10" => (10., 1.5, 8.5),
            "M12" => (12., 1.75, 10.2),
            "M14" => (14., 2., 12.),
            "M16" => (16., 2., 14.),
            "M18" => (18., 2.5, 15.5),
            "M20" => (20., 2.5, 17.5),
            "M22" => (22., 2.5, 19.5),
            "M24" => (24., 3., 21.),
            _ => return Err(invalid()),
        };
        let pitch = match step {
            None => coarse,
            Some(s) => s.parse::<f64>().map_err(|_| invalid())?,
        };
        let drill = match (size, pitch) {
            (_, p) if p == coarse => drill,
            ("M6", 0.75) => 5.25,
            ("M8", 1.) => 7.,
            ("M10", 1.25) => 8.75,
            ("M12", 1.5) => 10.5,
            _ => return Err(invalid()),
        };
        Ok(Self {
            major,
            pitch,
            drill,
        })
    }
    pub fn minor(self) -> f64 {
        self.major - 5. * 3_f64.sqrt() * self.pitch / 8.
    }
    pub fn tap(self, id: &str, axis: &Plane, depth: f64, sign: f64, runout: f64) -> Result<Brep> {
        let p = self.pitch;
        if depth - runout < p {
            return Err(Diagnostic::new("thread needs at least one pitch of depth"));
        }
        // The 60° flanks cross the basic minor diameter at ±3P/8.
        // Extend slightly into the bore to give the boolean a clean overlap.
        let (outer, inner) = (self.major / 2., self.minor() / 2. - 0.04 * p);
        let (a, b) = (p / 16., p * (3. / 8. + 0.04 / 3_f64.sqrt()));
        let cutter = flanks(-0.5 * p, (outer, a), (inner, b));
        if runout == 0. {
            return groove(id, axis, &cutter, p, depth, sign);
        }
        // Taper the blind thread into the pilot. Extend the tool through
        // both limits so no helical end cap truncates the full turns.
        let tool = groove(id, axis, &cutter, p, depth + p, sign)?;
        let minor = self.minor() / 2.;
        let extra = 0.05 * runout;
        let r = outer + 0.05 * (outer - minor);
        let z = depth - runout - extra;
        let collar = primitive::cylinder(&axis.translated(-axis.z * p), r, z + p, id)?;
        let end = primitive::cone(&axis.translated(axis.z * z), r, minor, runout + extra, id)?;
        Ok(boolean::intersection(
            &tool,
            &boolean::union(&collar, &end)?,
        )?)
    }
}

// A helical groove is periodic in axial distance. Resolve both phases
// along the screw X ray, even if the tap was cut from the opposite face.
impl Thread {
    fn groove_at(&self, direction: super::Vec3) -> f64 {
        let angle = direction.dot(self.axis.y).atan2(direction.dot(self.axis.x));
        let initial = if self.inside { -0.5 } else { 7. / 16. };
        self.pitch * (initial + self.hand * angle / std::f64::consts::TAU)
    }

    // A later pocket may have removed the nominal contact. Check both
    // flanks on the final solid at four points along every engaged turn.
    fn verify_flanks(&self, body: &Brep, lo: f64, hi: f64) -> Result<()> {
        let distance = springrep::distance::Nearest::boundary(body)?;
        let pitch_radius = (self.major - self.allowance - 3. * 3f64.sqrt() * self.pitch / 8.) / 2.;
        let count = ((hi - lo) * 4. / self.pitch).ceil() as usize;
        for i in 0..count {
            let z = lo + (hi - lo) * (i as f64 + 0.5) / count as f64;
            for side in [-0.25, 0.25] {
                let theta = self.hand
                    * std::f64::consts::TAU
                    * ((z - self.groove_at(self.axis.x)) / self.pitch - side);
                let (y, x) = theta.sin_cos();
                let point = self.axis.at(x * pitch_radius, y * pitch_radius) + self.axis.z * z;
                if distance.to(point)?.distance > 1e-4 {
                    return Err(Diagnostic::new(
                        "thread flank missing in engagement interval",
                    ));
                }
            }
        }
        Ok(())
    }
}

impl super::Geometry {
    pub fn has_threads(&self) -> bool {
        !self.threads.is_empty()
    }

    pub fn engagement(
        &self,
        nut: &Self,
        pitch: Option<f64>,
        required: Option<f64>,
    ) -> Result<serde_json::Value> {
        let mut found = None;
        for screw in self.threads.iter().filter(|t| !t.inside) {
            for hole in nut.threads.iter().filter(|t| t.inside) {
                let axis = screw.axis;
                let offset = axis.to_local(hole.axis.origin);
                if offset.x.hypot(offset.y) > 1e-6 || axis.z.cross(hole.axis.z).norm() > 1e-8 {
                    continue;
                }
                let sign = axis.z.dot(hole.axis.z).signum();
                let a = offset.z + sign * hole.start;
                let b = offset.z + sign * hole.end;
                let lo = screw.start.max(a.min(b));
                let hi = screw.end.min(a.max(b));
                if hi <= lo {
                    continue;
                }
                let p = screw.pitch;
                if (screw.major - hole.major).abs() > 1e-7
                    || (p - hole.pitch).abs() > 1e-7
                    || pitch.is_some_and(|v| (p - v).abs() > 1e-7)
                    || screw.hand != hole.hand
                {
                    return Err(Diagnostic::new(
                        "incompatible thread diameter, pitch or hand",
                    ));
                }
                if hi - lo + 1e-7 < required.unwrap_or(p).max(p) {
                    return Err(Diagnostic::new("insufficient full thread engagement"));
                }
                let bore = offset.z + sign * hole.groove_at(axis.x);
                let phase = (screw.groove_at(axis.x) - bore).rem_euclid(p) - p / 2.;
                if phase.abs() > screw.allowance / (2. * 3f64.sqrt()) + 1e-7 {
                    return Err(Diagnostic::new("thread flanks out of phase"));
                }
                screw.verify_flanks(self.brep(), lo, hi)?;
                let (u, v) = ((lo - offset.z) * sign, (hi - offset.z) * sign);
                hole.verify_flanks(nut.brep(), u.min(v), u.max(v))?;
                if found.is_some() {
                    return Err(Diagnostic::new("ambiguous threaded engagement"));
                }
                found = Some(
                    serde_json::json!({"length_mm":hi-lo,"turns":(hi-lo)/p,"pitch_mm":p,"phase_error_mm":phase,"diametral_clearance_mm":screw.allowance}),
                );
            }
        }
        found.ok_or_else(|| Diagnostic::new("no coaxial thread engagement"))
    }
}
