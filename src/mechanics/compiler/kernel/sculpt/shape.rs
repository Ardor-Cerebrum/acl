//! Positive inside. A group blends its children in source order, in local space.
use super::{Aabb, Args, Diagnostic, Expr, Part, Result, Transform, Vec3, vector};

struct Item {
    local: Transform,
    blend: f64,
    cut: bool,
    shape: Shape,
}

enum Shape {
    Group(Vec<Item>),
    Limb(Vec<(Vec3, Vec3)>),
    Slab {
        boundary: Vec<Vec3>,
        half: f64,
        round: f64,
    },
}

pub(super) struct Source {
    pub bounds: Aabb,
    shape: Shape,
}

fn radius(e: &Expr) -> Result<Vec3> {
    let d = if let Expr::List(_) = e {
        vector(e, false)?
    } else {
        let n = e.positive()?;
        Vec3::new(n, n, n)
    };
    if d.x.min(d.y).min(d.z) <= 0. {
        return Err(Diagnostic::new("expected positive diameters"));
    }
    Ok(d * 0.5)
}

// Centripetal Catmull–Rom, expressed as cubic Hermite spans. Extend the
// end tangents linearly for open limbs. Coincident radii are common.
fn curve(points: &[Vec3], steps: usize, closed: bool) -> Vec<Vec3> {
    let n = points.len();
    let mut result = Vec::new();
    for i in 0..if closed { n } else { n - 1 } {
        let a = points[i];
        let b = points[(i + 1) % n];
        let prev = if i == 0 && !closed {
            a * 2. - b
        } else {
            points[(i + n - 1) % n]
        };
        let next = if i + 2 == n && !closed {
            b * 2. - a
        } else {
            points[(i + 2) % n]
        };
        let chord = |x: Vec3, y: Vec3, fallback| {
            let d = x.dist(y).sqrt();
            if d < 1e-4 { fallback } else { d }
        };
        let h = chord(a, b, 1.);
        let tangent = |u: Vec3, v: Vec3, w: Vec3| {
            let g = chord(u, v, h);
            ((v - u) / g - (w - u) / (g + h) + (w - v) / h) * h
        };
        let s = tangent(prev, a, b);
        let t = -tangent(next, b, a);
        for j in 0..steps {
            let u = j as f64 / steps as f64;
            result.push(a.lerp(b, u * u * (3. - 2. * u)) + (s * (1. - u) - t * u) * (u * (1. - u)));
        }
    }
    if !closed {
        result.push(points[n - 1]);
    }
    result
}

fn limb(name: &str, a: &Args) -> Result<Source> {
    a.validate(1..=1, &["d", "at", "turn", "blend"])?;
    let diam = a.get("d")?;
    let (mut path, mut sizes) = if name == "ball" {
        (vec![vector(&a.pos[0], false)?], vec![radius(diam)?])
    } else {
        let nodes = a.pos[0].list()?;
        if !(2..=128).contains(&nodes.len()) {
            return Err(Diagnostic::new("expected 2..128 limb stations"));
        }
        let path = nodes
            .iter()
            .map(|e| vector(e, false))
            .collect::<Result<Vec<_>>>()?;
        let sizes = match diam {
            Expr::List(list) if list.len() == path.len() => {
                list.iter().map(radius).collect::<Result<Vec<_>>>()?
            }
            Expr::List(list) if list.len() == 1 => vec![radius(&list[0])?; path.len()],
            Expr::List(_) => return Err(Diagnostic::new("expected a diameter per limb station")),
            _ => vec![radius(diam)?; path.len()],
        };
        (path, sizes)
    };
    if path.len() > 2 {
        path = curve(&path, 3, false);
        sizes = curve(&sizes, 3, false);
    }
    let mut bounds = Aabb::EMPTY;
    let mut stations = Vec::new();
    for (p, r) in path.into_iter().zip(sizes) {
        if r.x.min(r.y).min(r.z) <= 0. {
            return Err(Diagnostic::new("interpolated diameter must be positive"));
        }
        bounds.add(p - r);
        bounds.add(p + r);
        stations.push((p, r));
    }
    if stations.len() == 1 {
        stations.push(stations[0]);
    }
    Ok(Source {
        bounds,
        shape: Shape::Limb(stations),
    })
}

fn slab(a: &Args) -> Result<Source> {
    a.validate(2..=2, &["on", "round", "blend", "turn", "at"])?;
    let half = a.pos[1].positive()? / 2.;
    let round = a.length("round", 0.)?;
    let (kind, path) = a.pos[0].call()?;
    path.validate(1..=1, &[])?;
    let points = path.pos[0].list()?;
    if round < 0. || !(3..=128).contains(&points.len()) || !matches!(kind, "spline" | "polygon") {
        return Err(Diagnostic::new(
            "expected a slab with a closed spline or polygon and non-negative rounding",
        ));
    }
    let mut boundary = points
        .iter()
        .map(|p| {
            let [x, y] = p.list()? else {
                return Err(Diagnostic::new("expected a 2D point"));
            };
            Ok(Vec3::new(x.mm()?, y.mm()?, 0.))
        })
        .collect::<Result<Vec<_>>>()?;
    if kind == "spline" {
        boundary = curve(&boundary, 6, true);
    }
    boundary.push(boundary[0]);
    let mut bounds = Aabb::EMPTY;
    for &p in &boundary {
        bounds.add(p - Vec3::Z * half);
        bounds.add(p + Vec3::Z * half);
    }
    Ok(Source {
        bounds,
        shape: Shape::Slab {
            boundary,
            half,
            round,
        },
    })
}

impl Source {
    pub fn parse(part: &Part, items: &[Expr], blend: f64, budget: &mut usize) -> Result<Self> {
        if blend < 0. || items.is_empty() {
            return Err(Diagnostic::new(
                "expected sculpt elements and a non-negative blend",
            ));
        }
        let mut children = Vec::new();
        let mut bounds = Aabb::EMPTY;
        let mut margin = blend;
        for item in items {
            let (name, a) = item.call()?;
            let cut = name == "cut";
            let width = a.length("blend", blend)?;
            if width < 0. {
                return Err(Diagnostic::new("negative blend"));
            }
            margin = margin.max(width);
            let mut matrix = Transform::IDENTITY;
            let child = match name {
                "cut" => {
                    a.validate(1..=1, &["blend"])?;
                    if children.is_empty() {
                        return Err(Diagnostic::new("sculpt cut requires prior material"));
                    }
                    Self::parse(part, &a.pos, width, budget)?
                }
                "group" => {
                    a.validate(1..=1, &["blend", "turn", "at"])?;
                    Self::parse(part, a.pos[0].list()?, width, budget)?
                }
                "slab" => {
                    if let Some(on) = a.opt("on") {
                        matrix = part.plane(on)?.to_transform();
                    }
                    slab(a)?
                }
                "limb" | "ball" => limb(name, a)?,
                _ => {
                    return Err(Diagnostic::new(format!(
                        "unsupported sculpt element '{name}'"
                    )));
                }
            };
            let cost = match &child.shape {
                Shape::Slab { boundary, .. } => boundary.len(),
                Shape::Limb(v) => v.len(),
                Shape::Group(_) => 1,
            };
            *budget = budget
                .checked_sub(cost)
                .ok_or_else(|| Diagnostic::new("too many sculpt sections"))?;
            if let Some(turn) = a.opt("turn") {
                let [x, y, z] = turn.list()? else {
                    return Err(Diagnostic::new("expected three rotation angles"));
                };
                for (v, u) in [(Vec3::X, x), (Vec3::Y, y), (Vec3::Z, z)] {
                    matrix = matrix.then(&Transform::rotation(Vec3::ZERO, v, u.angle()?));
                }
            }
            if let Some(at) = a.opt("at") {
                matrix = matrix.then(&Transform::translation(vector(at, false)?));
            }
            if !cut {
                let (lo, hi) = (child.bounds.min, child.bounds.max);
                for x in [lo.x, hi.x] {
                    for y in [lo.y, hi.y] {
                        for z in [lo.z, hi.z] {
                            bounds.add(matrix.point(Vec3::new(x, y, z)));
                        }
                    }
                }
            }
            children.push(Item {
                local: matrix.inverse(),
                blend: width,
                cut,
                shape: child.shape,
            });
        }
        let pad = Vec3::new(margin, margin, margin) * 0.3;
        bounds.min -= pad;
        bounds.max += pad;
        Ok(Self {
            bounds,
            shape: Shape::Group(children),
        })
    }
    pub fn sample(&self, p: Vec3) -> f64 {
        self.shape.sample(p)
    }
}

impl Shape {
    fn sample(&self, p: Vec3) -> f64 {
        match self {
            Self::Group(items) => items.iter().fold(f64::NEG_INFINITY, |v, c| {
                let q = c.shape.sample(c.local.point(p));
                let r = if c.cut { -v } else { v };
                let h = (c.blend - (r - q).abs()).max(0.);
                let value = r.max(q) + if h > 0. { h * h / (4. * c.blend) } else { 0. };
                if c.cut { -value } else { value }
            }),
            Self::Limb(stations) => stations
                .windows(2)
                .map(|w| {
                    let (a, r) = w[0];
                    let (b, s) = w[1];
                    let v = b - a;
                    let t = ((p - a).dot(v) / v.dot(v).max(1e-24)).clamp(0., 1.);
                    let u = r.lerp(s, t);
                    let d = p - a.lerp(b, t);
                    (1. - Vec3::new(d.x / u.x, d.y / u.y, d.z / u.z).norm()) * u.x.min(u.y).min(u.z)
                })
                .fold(f64::NEG_INFINITY, f64::max),
            Self::Slab {
                boundary,
                half,
                round,
            } => {
                let q = Vec3::new(p.x, p.y, 0.);
                let mut inside = false;
                let mut dist = f64::INFINITY;
                for e in boundary.windows(2) {
                    let a = e[0];
                    let b = e[1];
                    let d = b - a;
                    let v = q - a;
                    if (a.y > p.y) != (b.y > p.y) && v.x < d.x * v.y / d.y {
                        inside = !inside;
                    }
                    let h = v - d * (v.dot(d) / d.dot(d).max(1e-24)).clamp(0., 1.);
                    dist = dist.min(h.dot(h));
                }
                let x = round + if inside { -dist.sqrt() } else { dist.sqrt() };
                let y = round + (p.z.abs() - half) * (round / half).max(1.);
                round - x.max(y).min(0.) - x.max(0.).hypot(y.max(0.))
            }
        }
    }
}
