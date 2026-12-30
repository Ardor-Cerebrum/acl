//! Only referenced sibling files are read. Resolving a project does not
//! create, modify or execute files. Each child retains its own dialect.
use super::{Design, Diagnostic, Result, eval::Scope, syntax};
use crate::{SourceHeader, document};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    rc::Rc,
};

#[derive(Default)]
pub(super) struct Project {
    root: Option<PathBuf>,
    files: BTreeMap<String, Source>,
    pending: BTreeSet<String>,
    defaults: BTreeMap<String, (&'static str, Rc<Design>)>,
    total: usize,
    builds: usize,
}

#[derive(Clone)]
struct Source {
    path: PathBuf,
    bytes: Rc<[u8]>,
}

impl Project {
    pub fn new(src: &str, path: Option<&Path>, assembly: bool) -> Result<Self> {
        if assembly && path.is_none() {
            return Err(Diagnostic::new(
                "expected 'part' without imports on stdin. Use a file for a project",
            ));
        }
        let root = path
            .map(|p| {
                if p.is_symlink() {
                    p.canonicalize()
                } else {
                    Ok(p.to_owned())
                }
            })
            .transpose()
            .map_err(Diagnostic::new)?
            .and_then(|p| p.parent().map(Path::to_owned));
        Ok(Self {
            root,
            total: src.len(),
            ..Self::default()
        })
    }
    pub fn names(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }
    fn file(&mut self, name: &str) -> Result<Source> {
        if let Some(v) = self.files.get(name) {
            return Ok(v.clone());
        }
        let root = self
            .root
            .as_ref()
            .ok_or_else(|| Diagnostic::new("a sibling import requires a file"))?;
        if name.contains(['/', '\\', ':'])
            || name.starts_with('.')
            || name.is_empty()
            || name.len() > 240
        {
            return Err(Diagnostic::new("expected a sibling file name"));
        }
        if self.files.len() >= 256 {
            return Err(Diagnostic::new("too many project files"));
        }
        let mut path = root.join(name);
        if fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            && (name.ends_with(".part") || name.ends_with(".asm"))
        {
            path = root.join(format!("{name}.txt"));
        }
        let meta =
            fs::symlink_metadata(&path).map_err(|e| Diagnostic::new(format!("{name}: {e}")))?;
        if !meta.is_file() {
            return Err(Diagnostic::new(format!(
                "{name}: expected a regular sibling file"
            )));
        }
        let bytes = match name.rsplit('.').next() {
            Some("part" | "asm" | "acl") => document::read(&path)?.into_bytes(),
            Some("step" | "stp" | "stl") => {
                let mut b = Vec::new();
                fs::File::open(&path)
                    .map_err(Diagnostic::new)?
                    .take(16 * 1024 * 1024 + 1)
                    .read_to_end(&mut b)
                    .map_err(Diagnostic::new)?;
                b
            }
            _ => return Err(Diagnostic::new(format!("unsupported import '{name}'"))),
        };
        self.total += bytes.len();
        if bytes.len() > 16 * 1024 * 1024 || self.total > 32 * 1024 * 1024 {
            return Err(Diagnostic::new("project size limit exceeded"));
        }
        let data = Source {
            path,
            bytes: bytes.into(),
        };
        self.files.insert(name.into(), data.clone());
        Ok(data)
    }
    pub fn asset(&mut self, name: &str) -> Result<Rc<[u8]>> {
        if !name.ends_with(".step") && !name.ends_with(".stp") && !name.ends_with(".stl") {
            return Err(Diagnostic::new("expected a STEP or STL file"));
        }
        self.file(name)
            .map(|s| s.bytes)
            .map_err(|e| e.code(crate::ErrorCode::ImportFailed))
    }
    pub fn load(&mut self, name: &str, kind: &str, vars: &Scope) -> Result<Rc<Design>> {
        if self.pending.len() >= 16 || !self.pending.insert(name.into()) {
            return Err(
                Diagnostic::new(format!("cyclic or too deep import: {name}"))
                    .code(crate::ErrorCode::ImportFailed),
            );
        }
        let result = self.load_source(name, kind, vars);
        self.pending.remove(name);
        result
    }

    fn load_source(&mut self, name: &str, kind: &str, vars: &Scope) -> Result<Rc<Design>> {
        let wrong_kind = || {
            Diagnostic::new(format!("wrong design type for '{name}'"))
                .code(crate::ErrorCode::ImportFailed)
        };
        if vars.is_empty()
            && let Some((cached_kind, design)) = self.defaults.get(name)
        {
            if *cached_kind != kind {
                return Err(wrong_kind());
            }
            return Ok(design.clone());
        }
        let Source { path, bytes } = self
            .file(name)
            .map_err(|e| e.code(crate::ErrorCode::ImportFailed))?;
        let here = |e: Diagnostic| e.in_file(&path);
        let source = std::str::from_utf8(&bytes)
            .map_err(Diagnostic::new)
            .map_err(here)?;
        let tokens = crate::lexer::lex(source).map_err(here)?;
        let header = SourceHeader::read(&tokens).map_err(here)?;
        let source_kind = header.kind();
        if source_kind != kind {
            return Err(wrong_kind());
        }
        let default_instance = vars.is_empty();
        self.builds += 1;
        if self.builds > 512 {
            return Err(Diagnostic::new("too many component evaluations"));
        }
        // Board overrides apply before the fit envelope is generated. Its
        // coordinates are ordinary mechanical dimensions for the parent.
        #[cfg(feature = "electronics")]
        let empty = Scope::new();
        #[cfg(feature = "electronics")]
        let envelope;
        #[cfg(feature = "electronics")]
        let mut board_parameters = None;
        #[cfg(feature = "electronics")]
        let (tokens, header, vars) = if kind == "board" {
            use crate::{document::Module, electronics::Electronics};
            let settings = vars
                .iter()
                .map(|(k, v)| Ok((k.clone(), v.mm()?)))
                .collect::<Result<crate::Overrides>>()?;
            let board = Electronics::compile(document::Input {
                source,
                tokens: &tokens,
                header,
                path: Some(&path),
                overrides: &settings,
                pose: None,
            })
            .map_err(here)?;
            envelope = board.envelope();
            board_parameters = Some(board.parameters);
            let body = crate::lexer::lex(&envelope).map_err(here)?;
            let h = SourceHeader::read(&body).map_err(here)?;
            (body, h, &empty)
        } else {
            (tokens, header, vars)
        };
        let child = syntax::parse(&tokens, &header)
            .and_then(|program| super::evaluate(self, program, &header, vars, None, Some(&path)))
            .map_err(here)?;
        #[cfg(feature = "electronics")]
        let child = if let Some(params) = board_parameters {
            // The generated envelope has no parameters or feature lines of its own in the board file.
            Design {
                params,
                features: BTreeMap::new(),
                ..child
            }
        } else {
            child
        };
        let child = Rc::new(child);
        if default_instance {
            self.defaults
                .insert(name.into(), (source_kind, child.clone()));
        }
        Ok(child)
    }
}
