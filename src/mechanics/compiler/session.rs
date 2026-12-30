//! Reuse a resolved assembly while an editor or local client changes its pose.
use super::{
    Args, Details, Expr, Geometry, Overrides, Parameter, Result, Unit,
    assembly::Mechanism,
    scene::{Assets, Scene},
};
use crate::{Diagnostic, document};
use serde::Serialize;
use std::{
    cell::OnceCell,
    path::{Path, PathBuf},
    sync::Arc,
};

/// The last successfully placed and checked pose. Dimensions are in millimetres.
#[derive(Debug, Serialize)]
pub struct AssemblyState {
    pub size_mm: [f64; 3],
    pub volume_mm3: f64,
    pub solids: usize,
    pub details: Details,
    #[serde(skip)]
    geometry: Geometry,
}

impl AssemblyState {
    fn new(geometry: Geometry, details: Details) -> Result<Self> {
        let (size_mm, volume_mm3, solids) = geometry.measure()?;
        Ok(Self {
            size_mm,
            volume_mm3,
            solids,
            details,
            geometry,
        })
    }
}

/// An in-memory snapshot of one multi-file assembly and its component definitions.
/// Open a new session to load changed sources or change dimensional overrides.
pub struct AssemblySession {
    path: PathBuf,
    title: String,
    parameters: Vec<Parameter>,
    mechanism: Mechanism,
    active: Args,
    state: AssemblyState,
    assets: OnceCell<Arc<Assets>>,
}

impl AssemblySession {
    /// Open at rest (`None`) or at a declared pose, without exporting a solid.
    pub fn open(path: &Path, overrides: &Overrides, pose: Option<&str>) -> Result<Self> {
        document::read(path)
            .and_then(|source| {
                let (tokens, header) = document::parse(&source, overrides)?;
                if !header.assembly {
                    return Err(Diagnostic::new("expected a mechanical assembly"));
                }
                let design = super::load(&source, &tokens, Some(path), &header, overrides, pose)?;
                let mechanism = design.mechanism.expect("assembly has a mechanism");
                let active = mechanism.pose_args(pose)?;
                Ok(Self {
                    path: path.to_owned(),
                    title: design.title,
                    parameters: design.params,
                    mechanism,
                    active,
                    state: AssemblyState::new(design.geometry, design.details)?,
                    assets: OnceCell::new(),
                })
            })
            .map_err(|e| e.in_file(path))
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn parameters(&self) -> &[Parameter] {
        &self.parameters
    }

    pub fn state(&self) -> &AssemblyState {
        &self.state
    }

    /// Tessellate local parts on first use. Hold the returned snapshot across edits
    /// and use `Scene::changes_since` to send only the changed placements and checks.
    pub fn scene(&self) -> Result<Scene> {
        let assets = match self.assets.get() {
            Some(assets) => Arc::clone(assets),
            None => {
                let assets =
                    Arc::new(Assets::build(&self.mechanism).map_err(|e| e.in_file(&self.path))?);
                self.assets.set(Arc::clone(&assets)).unwrap();
                assets
            }
        };
        Ok(Scene {
            assets,
            transforms: self.state.geometry.transforms(),
            checks: self.state.details.checks.clone(),
            diagnostics: self.state.details.diagnostics.clone(),
        })
    }

    /// Replace all manual drives with a named pose, or restore rest with `None`.
    pub fn set_pose(&mut self, pose: Option<&str>) -> Result<&AssemblyState> {
        let active = self
            .mechanism
            .pose_args(pose)
            .map_err(|e| e.in_file(&self.path))?;
        self.apply(active, pose)
    }

    /// Update independent drives together, retaining other values. Use dotted
    /// paths for nested joints, millimetres for travel and degrees for rotation.
    /// Failed limits, placements or checks leave the previous state intact.
    pub fn set_joints(&mut self, changes: &Overrides) -> Result<&AssemblyState> {
        if changes.is_empty() {
            return Ok(self.state());
        }
        let mut active = self.active.clone();
        for (name, value) in changes {
            active
                .named
                .insert(name.clone(), Expr::Num(*value, Unit::Scalar));
        }
        self.apply(active, None)
    }

    fn apply(&mut self, active: Args, pose: Option<&str>) -> Result<&AssemblyState> {
        let next = self
            .mechanism
            .solve(&active, pose, Some(&self.state.geometry))
            .and_then(|(geometry, mut details)| {
                details
                    .dependencies
                    .clone_from(&self.state.details.dependencies);
                super::finish_diagnostics(&mut details);
                AssemblyState::new(geometry, details)
            })
            .map_err(|e| e.in_file(&self.path))?;
        self.state = next;
        self.active = active;
        Ok(self.state())
    }

    /// Generate STEP for the last accepted pose on demand.
    pub fn step(&self) -> Result<String> {
        self.state
            .geometry
            .step(&self.title)
            .map_err(|e| e.in_file(&self.path))
    }

    /// Tessellate the last accepted pose on demand.
    pub fn stl(&self) -> Result<Vec<u8>> {
        self.state
            .geometry
            .stl(self.state.size_mm)
            .map_err(|e| Diagnostic::export(e).in_file(&self.path))
    }
}
