use super::{Args, Diagnostic, Result, Warning, WarningCode};

pub(super) enum SplineContext {
    Stroke,
    Path(Option<[f64; 2]>),
}

pub(super) enum Interpolation {
    UniformCatmullRom,
    NotAKnot { start_direction: Option<[f64; 2]> },
}

pub(super) struct OpenSpline {
    pub points_mm: Vec<[f64; 2]>,
    pub parameters: Vec<f64>,
    pub interpolation: Interpolation,
}

impl OpenSpline {
    pub(super) fn resolve(
        start: [f64; 2],
        context: SplineContext,
        args: &Args,
        warnings: &mut Vec<Warning>,
    ) -> Result<Self> {
        args.validate(1..=1, &["smooth"])?;
        let stations = args.pos[0].list()?;
        if !(1..=512).contains(&stations.len()) {
            return Err(Diagnostic::new("expected 1 to 512 spline stations"));
        }
        let uniform = args.partdown2 && matches!(context, SplineContext::Stroke);
        let mut points_mm = Vec::with_capacity(stations.len() + 1);
        let mut parameters = Vec::with_capacity(stations.len() + 1);
        points_mm.push(start);
        parameters.push(0.);
        let mut previous = start;
        let mut parameter = 0.;
        for station in stations {
            let point = station.point_mm()?;
            let gap = distance(point, previous);
            if gap < 1e-8 {
                return Err(Diagnostic::new("repeated spline station"));
            }
            parameter += if uniform { 1. } else { gap.sqrt() };
            points_mm.push(point);
            parameters.push(parameter);
            previous = point;
        }
        let interpolation = if let Some(smooth) = args.opt("smooth") {
            if smooth.name()? != "start" {
                return Err(Diagnostic::new("expected smooth: start"));
            }
            let SplineContext::Path(Some(from)) = context else {
                return Err(Diagnostic::new("smooth start needs a preceding line"));
            };
            let length = distance(start, from);
            if length <= 1e-300 || !length.is_finite() {
                return Err(Diagnostic::new("zero tangent"));
            }
            let direction = [(start[0] - from[0]) / length, (start[1] - from[1]) / length];
            warnings.push(Warning::new(
                WarningCode::SplineTangent,
                "Spline start matches the preceding line with an estimated tangent magnitude.",
            ));
            Interpolation::NotAKnot {
                start_direction: Some(direction),
            }
        } else if uniform {
            Interpolation::UniformCatmullRom
        } else {
            Interpolation::NotAKnot {
                start_direction: None,
            }
        };
        Ok(Self {
            points_mm,
            parameters,
            interpolation,
        })
    }
}

fn distance([ax, ay]: [f64; 2], [bx, by]: [f64; 2]) -> f64 {
    let dx = ax - bx;
    let dy = ay - by;
    (dx * dx + dy * dy).sqrt()
}
