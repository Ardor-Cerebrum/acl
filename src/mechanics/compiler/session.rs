//! Reuse a resolved assembly while an editor or local client changes its pose.
use super::{
    Args, Dependencies, Details, Expr, Geometry, Parameter, Result, Unit,
    assembly::{Mechanism, Pose},
    scene::{Assets, Scene},
};
use crate::{Diagnostic, Overrides, session::Snapshot};
use serde::Serialize;
use std::{cell::OnceCell, path::Path, sync::Arc};

/// The last successfully placed and checked pose. Dimensions are in millimetres.
#[derive(Debug, Serialize)]
pub struct AssemblyState {
    pub size_mm: [f64; 3],
    pub volume_mm3: f64,
    pub solids: usize,
    pub details: Details,
    #[serde(skip)]
    placement: Pose,
}

impl AssemblyState {
    fn new(geometry: Geometry, details: Details) -> Result<Self> {
        let (size_mm, volume_mm3, solids) = geometry.measure()?;
        Ok(Self {
            size_mm,
            volume_mm3,
            solids,
            details,
            placement: Pose::new(geometry),
        })
    }
}

/// An in-memory snapshot of one multi-file assembly and its component definitions.
/// Reopen to read source edits. Use `set_parameters` for dimensional changes.
pub struct AssemblySession {
    snapshot: Snapshot,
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
        Self::from_snapshot(Snapshot::open(path, overrides)?, pose, None)
    }

    /// Resolve a text assembly exclusively from the supplied sibling files.
    /// The entry name must match a key. Imports also accept .part.txt and .asm.txt.
    /// Supply STEP or ASCII STL as text and binary STL as base64.
    pub fn from_sources(
        entry: &str,
        sources: std::collections::BTreeMap<String, String>,
        overrides: &Overrides,
        pose: Option<&str>,
    ) -> Result<Self> {
        Self::from_snapshot(
            Snapshot::from_sources(entry, sources, overrides)?,
            pose,
            None,
        )
    }

    fn from_snapshot(
        mut snapshot: Snapshot,
        pose: Option<&str>,
        drives: Option<&Args>,
    ) -> Result<Self> {
        let design = snapshot.evaluate(pose, |mut input| {
            if !input.header.assembly {
                return Err(Diagnostic::new("expected a mechanical assembly"));
            }
            super::load(&mut input, drives)
        })?;
        let mechanism = design.mechanism.expect("assembly has a mechanism");
        let active = match drives {
            Some(values) => values.clone(),
            None => mechanism.pose_args(pose)?,
        };
        let state = AssemblyState::new(design.geometry, design.details)
            .map_err(|e| e.in_file(&snapshot.path))?;
        Ok(Self {
            snapshot,
            title: design.title,
            parameters: design.params,
            mechanism,
            active,
            state,
            assets: OnceCell::new(),
        })
    }

    pub fn dependencies(&self) -> &Dependencies {
        &self.snapshot.project.roots
    }

    /// Edit root dimensions together. Re-evaluate the named pose or keep manual
    /// drives, and commit only after the new geometry and all checks succeed.
    pub fn set_parameters(&mut self, changes: &Overrides) -> Result<&AssemblyState> {
        if let Some(next) = self.snapshot.edited(changes) {
            let pose = self.state.details.pose.as_deref();
            let manual = (pose.is_none() && !self.active.named.is_empty()).then_some(&self.active);
            *self = Self::from_snapshot(next, pose, manual)?;
        }
        Ok(&self.state)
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
                let assets = Arc::new(
                    Assets::build(&self.mechanism).map_err(|e| e.in_file(&self.snapshot.path))?,
                );
                self.assets.set(Arc::clone(&assets)).unwrap();
                assets
            }
        };
        Ok(Scene {
            assets,
            transforms: self.state.placement.geometry.transforms(),
            checks: self.state.details.checks.clone(),
            diagnostics: self.state.details.diagnostics.clone(),
        })
    }

    /// Replace all manual drives with a named pose, or restore rest with `None`.
    pub fn set_pose(&mut self, pose: Option<&str>) -> Result<&AssemblyState> {
        let active = self
            .mechanism
            .pose_args(pose)
            .map_err(|e| e.in_file(&self.snapshot.path))?;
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
            .solve(&active, pose, Some(&self.state.placement))
            .and_then(|(placement, mut details)| {
                details
                    .dependencies
                    .clone_from(&self.state.details.dependencies);
                super::finish_diagnostics(&mut details);
                // Rigid joint edits change bounds, but preserve volume and solid count.
                // Dimension edits rebuild the state in from_snapshot.
                Ok(AssemblyState {
                    size_mm: placement.geometry.size()?,
                    placement,
                    details,
                    ..self.state
                })
            })
            .map_err(|e| e.in_file(&self.snapshot.path))?;
        self.state = next;
        self.active = active;
        Ok(self.state())
    }

    /// Generate STEP for the last accepted pose on demand.
    pub fn step(&self) -> Result<String> {
        self.state
            .placement
            .geometry
            .step(&self.title)
            .map_err(|e| e.in_file(&self.snapshot.path))
    }

    /// Tessellate the last accepted pose on demand.
    pub fn stl(&self) -> Result<Vec<u8>> {
        self.state
            .placement
            .geometry
            .stl(self.state.size_mm)
            .map_err(|e| Diagnostic::export(e).in_file(&self.snapshot.path))
    }
}
