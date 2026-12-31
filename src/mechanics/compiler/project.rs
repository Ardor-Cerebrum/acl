//! Only referenced sibling files are read. Resolving a project does not
//! create, modify or execute files. Each child retains its own dialect.
use super::{Design, Diagnostic, Expr, Parameter, Result, Unit, eval::Scope, syntax};
use crate::{SourceHeader, document};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
};

/// Direct design imports keyed by the local declaration name.
pub type Dependencies = BTreeMap<String, Dependency>;

/// A checked definition shared by all uses with identical inputs.
#[derive(Clone)]
pub struct Dependency(pub(super) Rc<Design>);

impl Dependency {
    pub fn file(&self) -> &str {
        &self.0.file
    }
    pub fn parameters(&self) -> &[Parameter] {
        self.0.parameters()
    }
    pub fn dependencies(&self) -> &Dependencies {
        &self.0.imports
    }
    pub fn same_definition(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    /// The electrical design that supplied this exact mechanical envelope.
    #[cfg(feature = "electronics")]
    pub fn board(&self) -> Option<&crate::electronics::Board> {
        self.0.board.as_deref()
    }
}

// Keep units on incoming arguments. Only after validation can an explicit
// argument and an omitted default share a definition by parameter value.
#[derive(Eq, PartialEq, Ord, PartialOrd)]
enum Binding {
    Arguments {
        file: String,
        kind: String,
        settings: Vec<(String, Unit, u64)>,
    },
    Parameters {
        file: String,
        values: Vec<u64>,
    },
}

impl Binding {
    fn arguments(file: &str, kind: &str, vars: &Scope) -> Option<Self> {
        let settings = vars
            .iter()
            .map(|(key, value)| {
                let Expr::Num(n, unit) = value else {
                    return None;
                };
                Some((key.clone(), *unit, n.to_bits()))
            })
            .collect::<Option<_>>()?;
        Some(Self::Arguments {
            file: file.to_owned(),
            kind: kind.to_owned(),
            settings,
        })
    }
}

const MAX_IMPORTS: usize = 256;
const MAX_ASSET_BYTES: usize = 16 * 1024 * 1024;
const MAX_PROJECT_BYTES: usize = 32 * 1024 * 1024;

fn is_asset(name: &str) -> bool {
    name.ends_with(".step") || name.ends_with(".stp") || name.ends_with(".stl")
}

enum Root {
    Directory(PathBuf),
    Sources(BTreeMap<String, String>),
}

fn sibling(name: &str) -> Result<()> {
    if name.contains(['/', '\\', ':', '\0'])
        || name.starts_with('.')
        || name.is_empty()
        || name.len() > 240
    {
        return Err(Diagnostic::new("expected a sibling file name"));
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Project {
    root: Option<Root>,
    files: BTreeMap<String, Source>,
    pending: BTreeSet<String>,
    pub roots: Dependencies,
    definitions: BTreeMap<Rc<Binding>, Weak<Design>>,
    total: usize,
    builds: usize,
    pub pose_only: bool,
}

#[derive(Clone)]
struct Source {
    path: PathBuf,
    bytes: Rc<[u8]>,
}

impl Project {
    pub fn new(src: &str, path: Option<&Path>) -> Result<Self> {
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
            root: root.map(Root::Directory),
            total: src.len(),
            ..Self::default()
        })
    }
    pub fn from_sources(entry: &str, sources: BTreeMap<String, String>) -> Result<(String, Self)> {
        sibling(entry)?;
        if sources.len() > MAX_IMPORTS + 1 {
            return Err(Diagnostic::new("too many project files"));
        }
        let mut total = 0;
        for (name, text) in &sources {
            sibling(name)?;
            if name != entry && is_asset(name) {
                if text.len() > MAX_ASSET_BYTES {
                    return Err(Diagnostic::new("asset exceeds 16 MiB").in_file(Path::new(name)));
                }
            } else if text.len() > document::MAX_SOURCE_BYTES {
                return Err(Diagnostic::new("source exceeds 1 MiB").in_file(Path::new(name)));
            }
            total += text.len();
            if total > MAX_PROJECT_BYTES {
                return Err(Diagnostic::new("project size limit exceeded"));
            }
        }
        let source = sources
            .get(entry)
            .ok_or_else(|| Diagnostic::new(format!("{entry}: missing entry file")))?;
        Ok((
            source.clone(),
            Self {
                root: Some(Root::Sources(sources)),
                ..Self::default()
            },
        ))
    }
    // Files stay frozen until reopen. Only live definitions can be reused.
    pub fn next(&self) -> Self {
        Self {
            files: self.files.clone(),
            definitions: self
                .definitions
                .iter()
                .filter(|(_, weak)| weak.strong_count() > 0)
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
            ..Self::default()
        }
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
            .as_mut()
            .ok_or_else(|| Diagnostic::new("a sibling import requires a file"))?;
        sibling(name)?;
        if self.files.len() >= MAX_IMPORTS {
            return Err(Diagnostic::new("too many project files"));
        }
        let fallback = name.ends_with(".part") || name.ends_with(".asm");
        if !fallback && !name.ends_with(".acl") && !is_asset(name) {
            return Err(Diagnostic::new(format!("unsupported import '{name}'")));
        }
        let data = match root {
            Root::Sources(files) => {
                let resolved = if fallback && !files.contains_key(name) {
                    format!("{name}.txt")
                } else {
                    name.to_owned()
                };
                let source = files
                    .remove(&resolved)
                    .ok_or_else(|| Diagnostic::new(format!("{name}: missing sibling file")))?;
                Source {
                    path: resolved.into(),
                    bytes: source.into_bytes().into(),
                }
            }
            Root::Directory(root) => Self::read_file(root, name, fallback)?,
        };
        self.total += data.bytes.len();
        if data.bytes.len() > MAX_ASSET_BYTES || self.total > MAX_PROJECT_BYTES {
            return Err(Diagnostic::new("project size limit exceeded"));
        }
        self.files.insert(name.into(), data.clone());
        Ok(data)
    }
    fn read_file(root: &Path, name: &str, fallback: bool) -> Result<Source> {
        let mut path = root.join(name);
        if fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            && fallback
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
        let bytes = if is_asset(name) {
            let mut b = Vec::new();
            fs::File::open(&path)
                .map_err(Diagnostic::new)?
                .take(MAX_ASSET_BYTES as u64 + 1)
                .read_to_end(&mut b)
                .map_err(Diagnostic::new)?;
            b
        } else {
            document::read(&path)?.into_bytes()
        };
        Ok(Source {
            path,
            bytes: bytes.into(),
        })
    }
    pub fn asset(&mut self, name: &str) -> Result<Rc<[u8]>> {
        if !is_asset(name) {
            return Err(Diagnostic::new("expected a STEP or STL file"));
        }
        self.file(name)
            .map(|s| s.bytes)
            .map_err(|e| e.code(crate::ErrorCode::ImportFailed))
    }
    pub(super) fn load(&mut self, name: &str, kind: &str, vars: &Scope) -> Result<Rc<Design>> {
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
        let binding = Binding::arguments(name, kind, vars);
        if let Some(key) = &binding
            && let Some(design) = self.definitions.get(key).and_then(Weak::upgrade)
        {
            return Ok(design);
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
        if header.kind() != kind {
            return Err(wrong_kind());
        }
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
        let (tokens, header, vars, board) = if kind == "board" {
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
                project: None,
            })
            .map_err(here)?;
            envelope = board.envelope();
            let body = crate::lexer::lex(&envelope).map_err(here)?;
            let h = SourceHeader::read(&body).map_err(here)?;
            (body, h, &empty, Some(Box::new(board)))
        } else {
            (tokens, header, vars, None)
        };
        let child = syntax::parse(&tokens, &header)
            .and_then(|program| {
                super::evaluate(
                    self,
                    program,
                    &header,
                    vars,
                    Default::default(),
                    Some(&path),
                )
            })
            .map_err(here)?;
        #[cfg(feature = "electronics")]
        let child = if board.is_some() {
            // The generated envelope has no parameters or feature lines of its own in the board file.
            Design {
                board,
                features: BTreeMap::new(),
                ..child
            }
        } else {
            child
        };
        let child = self.share(name, child);
        if let Some(key) = binding {
            self.definitions.insert(Rc::new(key), Rc::downgrade(&child));
        }
        Ok(child)
    }

    fn share(&mut self, name: &str, child: Design) -> Rc<Design> {
        let params = child.parameters();
        if params.is_empty() {
            return Rc::new(child);
        }
        // The frozen file fixes parameter order, kinds and default expressions.
        let key = Binding::Parameters {
            file: name.into(),
            values: params.iter().map(|p| p.value.to_bits()).collect(),
        };
        let entry = self.definitions.entry(Rc::new(key)).or_default();
        entry.upgrade().unwrap_or_else(|| {
            let design = Rc::new(child);
            *entry = Rc::downgrade(&design);
            design
        })
    }
}
