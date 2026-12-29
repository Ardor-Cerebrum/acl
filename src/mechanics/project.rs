//! Stage only reachable sibling documents. No current-directory fallback on
//! stdin and no edits to originals, even for mixed ACL and Partdown projects.
use super::{Details, Diagnostic, Result, source};
use crate::{document, lexer::lex};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

pub(super) struct Project {
    pub source: String,
    pub path: Option<PathBuf>,
    _stage: Option<TempDir>,
    pub original_names: BTreeMap<String, String>,
}

struct Loader<'a> {
    root: &'a Path,
    stage: &'a Path,
    files: BTreeMap<String, String>,
    aliases: BTreeMap<String, String>,
    pending: BTreeSet<String>,
    total: usize,
    details: &'a mut Details,
}

fn sibling(root: &Path, name: &str) -> Result<PathBuf> {
    if name.contains(['/', '\\', ':']) || name.starts_with('.') || name.len() > 240 {
        return Err(Diagnostic::new("expected a sibling file name"));
    }
    let path = root.join(name);
    let path = if !path.exists() && (name.ends_with(".part") || name.ends_with(".asm")) {
        root.join(format!("{name}.txt"))
    } else {
        path
    };
    let meta = fs::symlink_metadata(&path).map_err(|e| Diagnostic::new(format!("{name}: {e}")))?;
    if !meta.is_file() {
        return Err(Diagnostic::new(format!(
            "{name}: expected a regular sibling file"
        )));
    }
    Ok(path)
}

fn dependencies(src: &str) -> Result<BTreeSet<String>> {
    let tokens = lex(src)?;
    let mut names = BTreeSet::new();
    for w in tokens.windows(3) {
        if matches!(w[0].text, "part" | "assembly" | "import" | "svg")
            && w[1].text == "("
            && w[2].text.starts_with('"')
        {
            let name: String =
                serde_json::from_str(w[2].text).map_err(|_| w[2].error("invalid import name"))?;
            names.insert(name);
        }
    }
    Ok(names)
}

impl Loader<'_> {
    fn load(&mut self, name: &str) -> Result<()> {
        if self.files.contains_key(name) || self.aliases.contains_key(name) {
            return Ok(());
        }
        if self.pending.len() >= 16 || !self.pending.insert(name.into()) {
            return Err(Diagnostic::new(format!(
                "cyclic or too deep import: {name}"
            )));
        }
        if self.files.len() + self.pending.len() > 256 {
            return Err(Diagnostic::new("too many project files"));
        }
        let path = sibling(self.root, name)?;
        let size = path.metadata().map_err(Diagnostic::new)?.len();
        if size > 16 * 1024 * 1024 || self.total + size as usize > 32 * 1024 * 1024 {
            return Err(Diagnostic::new("project size limit exceeded"));
        }
        self.total += size as usize;
        if name.ends_with(".part") || name.ends_with(".asm") || name.ends_with(".acl") {
            let source = document::read(&path)?;
            for child in dependencies(&source)? {
                self.load(&child)?;
            }
            let file = if name.ends_with(".acl") {
                let suffix = if crate::SourceHeader::parse(&source)?.assembly {
                    "asm"
                } else {
                    "part"
                };
                let id = format!(".module{}.{}", self.aliases.len(), suffix);
                self.aliases.insert(name.to_string(), id.clone());
                id
            } else {
                name.to_owned()
            };
            let source = source::translate_paths(&source, &self.aliases)?;
            let source = source::lower(&source, &self.files, None, &mut self.details.warnings)
                .map_err(|mut e| {
                    e.message = format!("{name}: {}", e.message);
                    e
                })?;
            fs::write(self.stage.join(&file), &source).map_err(Diagnostic::new)?;
            self.files.insert(file, source);
        } else {
            if !matches!(
                name.rsplit('.').next(),
                Some("step" | "stp" | "stl" | "svg")
            ) {
                return Err(Diagnostic::new(format!("unsupported import {name}")));
            }
            fs::copy(path, self.stage.join(name)).map_err(Diagnostic::new)?;
            self.files.insert(name.into(), String::new());
        }
        self.pending.remove(name);
        Ok(())
    }
}

pub(super) fn prepare(
    src: &str,
    path: Option<&Path>,
    pose: Option<&str>,
    details: &mut Details,
) -> Result<Project> {
    let names = dependencies(src)?;
    if names.is_empty() && !details.assembly {
        return Ok(Project {
            source: source::lower(src, &BTreeMap::new(), pose, &mut details.warnings)?,
            path: None,
            _stage: None,
            original_names: BTreeMap::new(),
        });
    }
    let original = path.ok_or_else(|| {
        Diagnostic::new("expected 'part' without imports on stdin. Use a file for a project")
    })?;
    let original = original.canonicalize().map_err(Diagnostic::new)?;
    let root = original
        .parent()
        .ok_or_else(|| Diagnostic::new("invalid file path"))?;
    let stage = tempfile::tempdir().map_err(Diagnostic::new)?;
    let mut loader = Loader {
        root,
        stage: stage.path(),
        files: BTreeMap::new(),
        aliases: BTreeMap::new(),
        pending: BTreeSet::new(),
        total: src.len(),
        details,
    };
    for name in names {
        loader.load(&name)?;
    }
    let original_names: BTreeMap<_, _> = loader
        .aliases
        .iter()
        .map(|(name, id)| (id.clone(), name.clone()))
        .collect();
    loader.details.dependencies = loader
        .files
        .keys()
        .map(|f| original_names.get(f).unwrap_or(f).clone())
        .collect();
    loader.details.dependencies.sort();
    let src = source::translate_paths(src, &loader.aliases)?;
    let source = source::lower(&src, &loader.files, pose, &mut loader.details.warnings)?;
    let path = stage.path().join(if loader.details.assembly {
        ".entry.asm"
    } else {
        ".entry.part"
    });
    fs::write(&path, &source).map_err(Diagnostic::new)?;
    Ok(Project {
        source,
        path: Some(path),
        _stage: Some(stage),
        original_names,
    })
}
