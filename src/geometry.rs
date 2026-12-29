use serde::Serialize;
use std::f64::consts::PI;

pub(crate) type Point = [f64; 2];

#[derive(Debug, Serialize)]
#[serde(tag = "shape", rename_all = "lowercase")]
pub(crate) enum Profile {
    Rect {
        width: f64,
        height: f64,
        corner: f64,
    },
    Circle {
        radius: f64,
    },
}

#[derive(Debug, Serialize)]
pub(crate) struct Hole {
    pub center: Point,
    pub radius: f64,
}

/// The solid is a prism with disjoint cylindrical through holes. All lengths are in mm.
#[derive(Debug, Serialize)]
pub struct Solid {
    profile: Profile,
    pub(crate) z: [f64; 2],
    holes: Vec<Hole>,
}

const EPS: f64 = 1e-6;

impl Profile {
    pub fn validate(&self) -> Result<(), &'static str> {
        let [w, h] = self.size();
        if !valid_length(w) || !valid_length(h) {
            return Err("profile dimensions must be between 0.001 and 1000000 mm");
        }
        if let Self::Rect { corner, .. } = *self
            && corner != 0.0
            && (!valid_length(corner) || 2.0 * corner >= w.min(h) - EPS)
        {
            return Err("corner must be zero or a positive radius less than half the shorter side");
        }
        Ok(())
    }

    fn size(&self) -> Point {
        match *self {
            Self::Rect { width, height, .. } => [width, height],
            Self::Circle { radius } => [2. * radius; 2],
        }
    }

    fn area(&self) -> f64 {
        match *self {
            Self::Rect {
                width,
                height,
                corner,
            } => width * height - (4. - PI) * corner * corner,
            Self::Circle { radius } => PI * radius * radius,
        }
    }

    // Positive inside. Include the corner arcs when testing bore clearance.
    fn clearance(&self, [x, y]: Point) -> f64 {
        match *self {
            Self::Circle { radius } => radius - x.hypot(y),
            Self::Rect {
                width,
                height,
                corner,
            } => {
                let a = x.abs() - width / 2. + corner;
                let b = y.abs() - height / 2. + corner;
                corner - a.max(0.).hypot(b.max(0.)) - a.max(b).min(0.)
            }
        }
    }
}

fn valid_length(n: f64) -> bool {
    (0.001..=1_000_000.).contains(&n)
}

impl Solid {
    pub(crate) fn extrude(profile: Profile, height: f64, both: bool) -> Result<Self, &'static str> {
        if !valid_length(height) {
            return Err("extrusion must be between 0.001 and 1000000 mm");
        }
        let base = if both { -height / 2. } else { 0. };
        Ok(Self {
            profile,
            z: [base, base + height],
            holes: Vec::new(),
        })
    }

    pub(crate) fn drill(&mut self, center: Point, diameter: f64) -> Result<(), &'static str> {
        if !valid_length(diameter) {
            return Err("invalid hole diameter");
        }
        if self.holes.len() >= 64 {
            return Err("at most 64 holes per part");
        }
        let radius = diameter / 2.;
        if self.profile.clearance(center) <= radius + EPS {
            return Err("hole crosses or touches the outside boundary");
        }
        for hole in &self.holes {
            if (center[0] - hole.center[0]).hypot(center[1] - hole.center[1])
                <= hole.radius + radius + EPS
            {
                return Err("holes overlap or touch");
            }
        }
        self.holes.push(Hole { center, radius });
        Ok(())
    }

    pub fn size_mm(&self) -> [f64; 3] {
        let [w, h] = self.profile.size();
        [w, h, self.z[1] - self.z[0]]
    }

    pub fn volume_mm3(&self) -> f64 {
        let cuts = self
            .holes
            .iter()
            .map(|h| PI * h.radius * h.radius)
            .sum::<f64>();
        (self.profile.area() - cuts) * (self.z[1] - self.z[0])
    }

    pub fn hole_count(&self) -> usize {
        self.holes.len()
    }

    // All contours run counter-clockwise. Exporters reverse inner walls.
    pub(crate) fn contours(&self) -> Vec<Vec<Edge>> {
        let outer = match self.profile {
            Profile::Circle { radius } => circle([0., 0.], radius),
            Profile::Rect {
                width,
                height,
                corner,
            } => rectangle(width / 2., height / 2., corner),
        };
        let mut result = vec![outer];
        result.extend(self.holes.iter().map(|h| circle(h.center, h.radius)));
        result
    }
}

/// A line or CCW arc from start to the next edge's start.
pub(crate) struct Edge {
    pub start: Point,
    pub center: Option<Point>,
}

fn circle([x, y]: Point, r: f64) -> Vec<Edge> {
    [[x + r, y], [x - r, y]]
        .map(|start| Edge {
            start,
            center: Some([x, y]),
        })
        .into()
}

fn rectangle(x: f64, y: f64, r: f64) -> Vec<Edge> {
    if r == 0. {
        return [[-x, -y], [x, -y], [x, y], [-x, y]]
            .map(|start| Edge {
                start,
                center: None,
            })
            .into();
    }
    vec![
        Edge {
            start: [-x + r, -y],
            center: None,
        },
        Edge {
            start: [x - r, -y],
            center: Some([x - r, -y + r]),
        },
        Edge {
            start: [x, -y + r],
            center: None,
        },
        Edge {
            start: [x, y - r],
            center: Some([x - r, y - r]),
        },
        Edge {
            start: [x - r, y],
            center: None,
        },
        Edge {
            start: [-x + r, y],
            center: Some([-x + r, y - r]),
        },
        Edge {
            start: [-x, y - r],
            center: None,
        },
        Edge {
            start: [-x, -y + r],
            center: Some([-x + r, -y + r]),
        },
    ]
}
