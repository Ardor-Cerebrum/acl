//! Offline, orthographic views of a checked design. Retain the scene only on request.
use super::{
    Result,
    scene::{Assets, Mesh, Scene, Transform},
};
use crate::{Design, Diagnostic, Overrides, document, session::Snapshot};
use springrep::math::Vec3;
use std::{path::Path, sync::Arc};

const WIDTH: usize = 1024;
const HEIGHT: usize = 768;
const W: usize = WIDTH * 2;
const H: usize = HEIGHT * 2;
type Point = [f64; 3];
type Color = [u8; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct View {
    name: &'static str,
    from: [i8; 3],
    up: [i8; 3],
}

const VIEWS: [View; 7] = [
    View::new("isometric", [1, -1, 1], [0, 0, 1]),
    View::new("front", [0, -1, 0], [0, 0, 1]),
    View::new("back", [0, 1, 0], [0, 0, 1]),
    View::new("left", [-1, 0, 0], [0, 0, 1]),
    View::new("right", [1, 0, 0], [0, 0, 1]),
    View::new("top", [0, 0, 1], [0, 1, 0]),
    View::new("bottom", [0, 0, -1], [0, -1, 0]),
];

impl Default for View {
    fn default() -> Self {
        VIEWS[0]
    }
}

impl View {
    const fn new(name: &'static str, from: [i8; 3], up: [i8; 3]) -> Self {
        Self { name, from, up }
    }

    /// Names accepted by the built-in orthographic cameras.
    pub fn names() -> impl Iterator<Item = &'static str> {
        VIEWS.into_iter().map(|view| view.name)
    }

    pub fn find(name: &str) -> Result<Self> {
        VIEWS
            .into_iter()
            .find(|v| v.name == name)
            .ok_or_else(|| Diagnostic::new(format!("unknown view '{name}'")).choices(Self::names()))
    }

    fn axes(self) -> [Vec3; 3] {
        let [up, from] = [self.up, self.from].map(|v| Vec3::from_array(v.map(f64::from)));
        let right = up.cross(from);
        let down = right.cross(from);
        [right, down, from].map(Vec3::unit_or_zero)
    }
}

/// Orthographic framing in physical units. Unset values preserve the
/// default auto-fit and mesh-centred camera. The centre coordinates are
/// measured in the image plane (positive right, positive down), in mm.
#[derive(Debug, Default, Clone, Copy)]
pub struct PreviewFraming {
    pub mm_per_pixel: Option<f64>,
    pub center_mm: Option<[f64; 2]>,
}

/// A rendered PNG and the exact framing used to draw it.
pub struct RenderedPreview {
    pub png: Vec<u8>,
    view: View,
    projection: Projection,
}

impl RenderedPreview {
    pub fn metadata(&self, pose: Option<&str>) -> serde_json::Value {
        let mut result = Preview::metadata(self.view, pose);
        result["mm_per_pixel"] = serde_json::json!(2. / self.projection.scale);
        result["center_mm"] = serde_json::json!(&self.projection.center[..2]);
        result["viewport_bounds_mm"] = serde_json::json!(self.projection.bounds);
        result["clipped"] = serde_json::json!(self.projection.clipped);
        result
    }
}

pub enum Preview {
    Assembly(Scene),
    Part(Mesh),
}

impl Preview {
    /// Run all declared checks, including motion sweeps, before returning a design.
    pub fn open(path: &Path, settings: &Overrides, pose: Option<&str>) -> Result<(Design, Self)> {
        Self::evaluate(Snapshot::open(path, settings)?, pose)
    }

    /// Check the drawn pose only. Motion sweeps are reported as `not_run`.
    pub fn pose(
        path: &Path,
        settings: &Overrides,
        pose: Option<&str>,
    ) -> Result<crate::mechanics::PosePreview> {
        let mut snapshot = Snapshot::open(path, settings)?;
        snapshot.project.pose_only = true;
        let (design, image) = Self::evaluate(snapshot, pose)?;
        Ok(crate::mechanics::PosePreview { design, image })
    }

    /// Render a self-contained part or board without a project or filesystem imports.
    pub fn source(source: &str, settings: &Overrides) -> Result<crate::mechanics::PosePreview> {
        let path = Path::new("<stdin>");
        let located = |e: Diagnostic| e.in_file(path);
        let mut design = crate::compile_design(source, settings).map_err(located)?;
        // Attach a display label after checking, never a path for imports to resolve.
        match &mut design {
            Design::Mechanics(model) => {
                for warning in &mut model.details.diagnostics {
                    warning.file.get_or_insert_with(|| path.to_owned());
                }
                for check in &mut model.details.checks {
                    if check["file"].is_null() {
                        check["file"] = "<stdin>".into();
                    }
                }
            }
            #[cfg(feature = "electronics")]
            Design::Board(_) => (),
        }
        let (design, image) = Self::part(design).map_err(located)?;
        Ok(crate::mechanics::PosePreview { design, image })
    }

    fn evaluate(mut snapshot: Snapshot, pose: Option<&str>) -> Result<(Design, Self)> {
        snapshot.evaluate(pose, |mut input| {
            if input.header.assembly {
                let d = super::load(&mut input, None)?;
                let assets =
                    Assets::build(d.mechanism.as_ref().expect("assembly has a mechanism"))?;
                let scene = Scene::placed(Arc::new(assets), &d.geometry, &d.details);
                let model = super::model(d, input.header)?;
                return Ok((Design::Mechanics(Box::new(model)), Self::Assembly(scene)));
            }
            Self::part(document::evaluate(input)?)
        })
    }

    fn part(design: Design) -> Result<(Design, Self)> {
        let mesh = match &design {
            Design::Mechanics(model) => part_mesh(model)?,
            #[cfg(feature = "electronics")]
            Design::Board(board) => part_mesh(&board.mechanical_model()?)?,
        };
        Ok((design, Self::Part(mesh)))
    }

    pub fn metadata(view: View, pose: Option<&str>) -> serde_json::Value {
        serde_json::json!({"camera":view.name,"from":view.from,"up":view.up,
            "units":"mm", "pose":pose,"width_px":WIDTH,"height_px":HEIGHT})
    }

    pub fn png(&self, view: View) -> Result<Vec<u8>> {
        Ok(self.render_png(view, PreviewFraming::default())?.png)
    }

    /// Render using optional physical scale and viewport centre, with metadata
    /// describing the actual projection used.
    pub fn render_png(&self, view: View, framing: PreviewFraming) -> Result<RenderedPreview> {
        match self {
            Self::Assembly(scene) => scene.render_preview(view, framing),
            Self::Part(mesh) => render(&[(mesh, IDENTITY)], view, framing),
        }
    }
}

const IDENTITY: Transform = [
    [1., 0., 0., 0.],
    [0., 1., 0., 0.],
    [0., 0., 1., 0.],
    [0., 0., 0., 1.],
];

impl Scene {
    /// Draw what's in this snapshot, including nested and reflected placements.
    pub fn preview_png(&self, view: View) -> Result<Vec<u8>> {
        Ok(self.render_preview(view, PreviewFraming::default())?.png)
    }

    /// Draw a snapshot with repeatable physical framing.
    pub fn render_preview(&self, view: View, framing: PreviewFraming) -> Result<RenderedPreview> {
        let mut parts = Vec::with_capacity(self.assets.instances.len());
        for path in self.assets.instances.keys() {
            let (Some(mesh), Some(&matrix)) = (self.mesh(path), self.transforms.get(path)) else {
                return Err(Diagnostic::export(format!("missing scene data for {path}")));
            };
            parts.push((mesh, matrix));
        }
        render(&parts, view, framing)
    }
}

fn part_mesh(model: &crate::Model) -> Result<Mesh> {
    let mut mesh = Mesh {
        color: model.details.metadata["color"].as_str().map(str::to_owned),
        sampled: model.solid.is_sampled(),
        ..Mesh::default()
    };
    let body = &model.solid;
    body.geometry
        .populate(&mut mesh, &body.face_colors, &Default::default())?;
    Ok(mesh)
}

fn project(axes: &[Vec3; 3], m: &Transform, p: [f32; 3]) -> Point {
    let p = Vec3::from_array(std::array::from_fn(|i| {
        let [a, b, c, d] = m[i];
        a * p[0] as f64 + b * p[1] as f64 + c * p[2] as f64 + d
    }));
    axes.map(|a| a.dot(p))
}

fn color(hex: &str) -> Option<Color> {
    let rgb = hex.strip_prefix('#')?;
    if rgb.len() != 6 {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(rgb, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

/// The scale is in supersampled pixels/mm, since the raster is twice the
/// dimensions of the encoded PNG.
struct Projection {
    scale: f64,
    center: Point,
    bounds: [[f64; 2]; 2],
    clipped: bool,
}

impl Projection {
    fn fit(lo: Point, hi: Point, framing: PreviewFraming) -> Result<Self> {
        if (0..3).any(|i| !lo[i].is_finite() || !hi[i].is_finite() || lo[i] > hi[i]) {
            return Err(Diagnostic::export("empty preview bounds"));
        }
        let scale = match framing.mm_per_pixel {
            Some(value) => {
                if !value.is_finite() || value <= 0. {
                    return Err(Diagnostic::export(
                        "preview mm per pixel must be finite and positive",
                    ));
                }
                2. / value
            }
            None => 0.88 * (W as f64 / (hi[0] - lo[0])).min(H as f64 / (hi[1] - lo[1])),
        };
        if !scale.is_finite() || scale <= 0. {
            return Err(Diagnostic::export("invalid preview scale or empty bounds"));
        }
        let mut center = std::array::from_fn(|i| (lo[i] + hi[i]) * 0.5);
        if let Some(value) = framing.center_mm {
            center[..2].copy_from_slice(&value);
        }
        if !center.iter().all(|v| v.is_finite()) {
            return Err(Diagnostic::export("preview centre must be finite"));
        }
        let bounds = std::array::from_fn(|i| {
            let half = [WIDTH, HEIGHT][i] as f64 / scale;
            [center[i] - half, center[i] + half]
        });
        if bounds
            .iter()
            .any(|[min, max]| !min.is_finite() || !max.is_finite() || min >= max)
        {
            return Err(Diagnostic::export(
                "preview viewport cannot be represented at this scale and centre",
            ));
        }
        let clipped = (0..2).any(|i| lo[i] < bounds[i][0] || hi[i] > bounds[i][1]);
        if (0..2).any(|i| hi[i] < bounds[i][0] || lo[i] > bounds[i][1]) {
            return Err(Diagnostic::export(
                "preview model is outside the requested viewport",
            ));
        }
        Ok(Self {
            scale,
            center,
            bounds,
            clipped,
        })
    }

    fn pixel(&self, q: Point) -> Result<Point> {
        let point = std::array::from_fn(|i| {
            (q[i] - self.center[i]) * self.scale + [WIDTH, HEIGHT, 0][i] as f64
        });
        if !point
            .iter()
            .all(|v| v.is_finite() && v.abs() <= f32::MAX as f64)
        {
            return Err(Diagnostic::export(
                "preview vertices exceed the representable range at this scale and centre",
            ));
        }
        Ok(point)
    }
}

fn render(
    parts: &[(&Mesh, Transform)],
    view: View,
    framing: PreviewFraming,
) -> Result<RenderedPreview> {
    let axes = view.axes();
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for (mesh, matrix) in parts {
        for &p in mesh.faces.iter().flat_map(|f| &f.positions_mm) {
            let q = project(&axes, matrix, p);
            if !q.iter().all(|v| v.is_finite()) {
                return Err(Diagnostic::export("non-finite preview vertex"));
            }
            for i in 0..3 {
                lo[i] = lo[i].min(q[i]);
                hi[i] = hi[i].max(q[i]);
            }
        }
    }
    let projection = Projection::fit(lo, hi, framing)?;
    let mut image = Raster {
        depth: vec![f32::NEG_INFINITY; W * H],
        pixels: vec![[246, 248, 251]; W * H],
    };
    let palette = [
        [119, 169, 202],
        [178, 190, 207],
        [80, 170, 151],
        [219, 169, 93],
    ];
    for (index, (mesh, matrix)) in parts.iter().enumerate() {
        let base = mesh
            .color
            .as_deref()
            .and_then(color)
            .unwrap_or(palette[index % palette.len()]);
        for face in &mesh.faces {
            let tint = face.color.as_deref().and_then(color).unwrap_or(base);
            let vertices = face
                .positions_mm
                .iter()
                .map(|&p| projection.pixel(project(&axes, matrix, p)))
                .collect::<Result<Vec<_>>>()?;
            for tri in &face.triangles {
                let [Some(&a), Some(&b), Some(&c)] = tri.map(|i| vertices.get(i as usize)) else {
                    return Err(Diagnostic::export("invalid preview triangle"));
                };
                image.triangle(a, b, c, tint);
            }
        }
    }
    if view != View::default() {
        image.outline();
    }
    Ok(RenderedPreview {
        png: image.encode()?,
        view,
        projection,
    })
}

struct Raster {
    pixels: Vec<Color>,
    depth: Vec<f32>,
}

impl Raster {
    fn triangle(&mut self, a: Point, b: Point, c: Point, base: Color) {
        let [u, v] = [b, c].map(|p| [p[0] - a[0], p[1] - a[1], p[2] - a[2]]);
        let det = u[0] * v[1] - u[1] * v[0];
        if det.abs() < 1e-10 {
            return;
        }
        // The depth plane gives the same lighting for either winding.
        let dx = (u[2] * v[1] - u[1] * v[2]) / det;
        let dy = (u[0] * v[2] - u[2] * v[0]) / det;
        let light = (0.35 * dx + 0.75 * dy + 0.55) / (dx * dx + dy * dy + 1.).sqrt();
        let shade = 0.68 + 0.48 * light;
        let rgb = base.map(|channel| (channel as f64 * shade) as u8);
        let bounds = |i: usize, max: usize| {
            let start = a[i].min(b[i]).min(c[i]) as usize;
            let end = a[i].max(b[i]).max(c[i]).ceil() as usize;
            start.min(max)..end.min(max)
        };
        for y in bounds(1, H) {
            let py = y as f64 + 0.5 - a[1];
            for x in bounds(0, W) {
                let px = x as f64 + 0.5 - a[0];
                let s = (px * v[1] - py * v[0]) / det;
                let t = (py * u[0] - px * u[1]) / det;
                if s < -1e-9 || t < -1e-9 || s + t > 1.000000001 {
                    continue;
                }
                let z = (a[2] + dx * px + dy * py) as f32;
                let i = y * W + x;
                if z > self.depth[i] {
                    self.depth[i] = z;
                    self.pixels[i] = rgb;
                }
            }
        }
    }

    // A slope changes depth evenly. Only a step or a sharp crease bends the profile.
    fn outline(&mut self) {
        const BEND_PX: f32 = 1.5;
        for y in 1..H - 1 {
            for x in 1..W - 1 {
                let i = y * W + x;
                let z = self.depth[i];
                let bends = |step: usize| {
                    (self.depth[i - step] - z + self.depth[i + step] - z).abs() > BEND_PX
                };
                if z.is_finite() && (bends(1) || bends(W)) {
                    self.pixels[i] = self.pixels[i].map(|channel| channel / 2);
                }
            }
        }
    }

    fn encode(self) -> Result<Vec<u8>> {
        if !self.depth.iter().any(|d| d.is_finite()) {
            return Err(Diagnostic::export("no visible preview triangles"));
        }
        let mut data = Vec::with_capacity(WIDTH * HEIGHT * 3);
        for y in (0..H).step_by(2) {
            for x in (0..W).step_by(2) {
                let i = y * W + x;
                let mut sum = [0u16; 3];
                for j in [i, i + 1, i + W, i + W + 1] {
                    for (total, value) in sum.iter_mut().zip(self.pixels[j]) {
                        *total += u16::from(value);
                    }
                }
                data.extend(sum.map(|value| (value / 4) as u8));
            }
        }
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, WIDTH as u32, HEIGHT as u32);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().map_err(Diagnostic::export)?;
        writer.write_image_data(&data).map_err(Diagnostic::export)?;
        writer.finish().map_err(Diagnostic::export)?;
        Ok(out)
    }
}
