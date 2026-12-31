//! A checked document and its source snapshot. An edit either replaces both or neither.
use crate::{
    Design, Diagnostic, Overrides,
    document::{self, Input},
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) struct Snapshot {
    pub path: PathBuf,
    source: Arc<str>,
    overrides: Overrides,
    #[cfg(feature = "brep")]
    pub project: crate::mechanics::Project,
}

impl Snapshot {
    #[cfg(feature = "brep")]
    pub fn from_sources(
        entry: &str,
        sources: std::collections::BTreeMap<String, String>,
        overrides: &Overrides,
    ) -> Result<Self, Diagnostic> {
        let (source, project) = crate::mechanics::Project::from_sources(entry, sources)?;
        Ok(Self {
            path: entry.into(),
            source: source.into(),
            overrides: overrides.clone(),
            project,
        })
    }

    pub fn open(path: &Path, overrides: &Overrides) -> Result<Self, Diagnostic> {
        let source = document::read(path).map_err(|e| e.in_file(path))?;
        Ok(Self {
            path: path.to_owned(),
            #[cfg(feature = "brep")]
            project: crate::mechanics::Project::new(&source, Some(path))
                .map_err(|e| e.in_file(path))?,
            source: source.into(),
            overrides: overrides.clone(),
        })
    }

    // Only pin explicit overrides. A default expression may depend on another parameter.
    pub fn edited(&self, changes: &Overrides) -> Option<Self> {
        if changes
            .iter()
            .all(|(key, v)| self.overrides.get(key) == Some(v))
        {
            return None;
        }
        let mut overrides = self.overrides.clone();
        overrides.extend(changes.iter().map(|(name, value)| (name.clone(), *value)));
        Some(Self {
            path: self.path.clone(),
            source: self.source.clone(),
            overrides,
            #[cfg(feature = "brep")]
            project: self.project.next(),
        })
    }

    pub fn evaluate<T>(
        &mut self,
        pose: Option<&str>,
        compile: impl FnOnce(Input<'_>) -> Result<T, Diagnostic>,
    ) -> Result<T, Diagnostic> {
        document::parse(&self.source, &self.overrides)
            .and_then(|(tokens, header)| {
                compile(Input {
                    #[cfg(feature = "brep")]
                    source: &self.source,
                    tokens: &tokens,
                    header,
                    #[cfg(feature = "brep")]
                    path: Some(&self.path),
                    overrides: &self.overrides,
                    pose,
                    #[cfg(feature = "brep")]
                    project: Some(&mut self.project),
                })
            })
            .map_err(|e| e.in_file(&self.path))
    }
}

/// Edit root parameters in a part, board or assembly without rereading its sources.
/// For a movable mechanism use `mechanics::AssemblySession` with the brep feature.
pub struct DesignSession {
    snapshot: Snapshot,
    pose: Option<String>,
    design: Design,
}

impl DesignSession {
    pub fn open(
        path: &Path,
        overrides: &Overrides,
        pose: Option<&str>,
    ) -> Result<Self, Diagnostic> {
        let mut snapshot = Snapshot::open(path, overrides)?;
        let design = snapshot.evaluate(pose, document::evaluate)?;
        Ok(Self {
            snapshot,
            pose: pose.map(str::to_owned),
            design,
        })
    }

    pub fn design(&self) -> &Design {
        &self.design
    }

    /// Direct imports by declaration name. Follow each dependency for nested imports.
    #[cfg(feature = "brep")]
    pub fn dependencies(&self) -> &crate::mechanics::Dependencies {
        &self.snapshot.project.roots
    }

    fn candidate(&self, changes: &Overrides) -> Result<Option<(Snapshot, Design)>, Diagnostic> {
        let Some(mut next) = self.snapshot.edited(changes) else {
            return Ok(None);
        };
        let design = next.evaluate(self.pose.as_deref(), document::evaluate)?;
        Ok(Some((next, design)))
    }

    /// Try an edit without committing it. Each trial starts from the accepted design.
    pub fn check_parameters(&self, changes: &Overrides) -> Result<(), Diagnostic> {
        self.candidate(changes).map(|_| ())
    }

    /// Apply one batch, preserving other explicit overrides and the last valid design on error.
    pub fn set_parameters(&mut self, changes: &Overrides) -> Result<&Design, Diagnostic> {
        if let Some((snapshot, design)) = self.candidate(changes)? {
            self.snapshot = snapshot;
            self.design = design;
        }
        Ok(&self.design)
    }
}
