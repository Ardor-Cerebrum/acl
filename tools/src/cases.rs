use crate::{Command, Path, PathBuf, Result, Value, digest, ensure, fs};
use anyhow::Context;
use serde::Deserialize;
use serde_json::json;
use std::{collections::BTreeMap, io::Write, path::Component};

#[derive(Deserialize)]
pub struct Input {
    pub path: String,
    pub sha256: String,
    url: String,
    pose: Option<String>,
}

impl Input {
    pub fn check(&self, root: &Path, fetch: bool) -> Result<PathBuf> {
        let local = Path::new(&self.path);
        ensure!(
            local
                .components()
                .all(|c| matches!(c, Component::Normal(_))),
            "invalid path: {}",
            self.path
        );
        let path = root.join(local);
        let mut parent = path.as_path();
        while !parent.exists() {
            parent = parent.parent().context("missing root directory")?;
        }
        ensure!(
            parent.canonicalize()?.starts_with(root.canonicalize()?),
            "path escapes the corpus: {}",
            self.path
        );
        let download = fetch && !path.exists();
        let data = if download {
            let url = self
                .url
                .strip_prefix("https://github.com/")
                .context("expected a pinned GitHub file")?
                .replacen("/blob/", "/", 1);
            let url = format!(
                "https://raw.githubusercontent.com/{}",
                url.replace(' ', "%20")
            );
            let output = Command::new("curl")
                .args([
                    "-q",
                    "-fsS",
                    "--globoff",
                    "--max-time",
                    "60",
                    "--max-filesize",
                    "16777216",
                    &url,
                ])
                .output()?;
            ensure!(
                output.status.success(),
                "{url}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            output.stdout
        } else {
            fs::read(&path).with_context(|| path.display().to_string())?
        };
        ensure!(
            digest(&data) == self.sha256,
            "unexpected contents: {}",
            self.path
        );
        if download {
            fs::create_dir_all(path.parent().unwrap())?;
            fs::File::create_new(&path)?.write_all(&data)?;
        }
        Ok(path)
    }
}

pub fn original() -> Result<Vec<Input>> {
    Ok(serde_json::from_str(include_str!("../partdown3.json"))?)
}

#[derive(Default)]
pub struct Case {
    pub path: String,
    pub pose: Option<String>,
    pub reference: Option<PathBuf>,
    pub control: Option<Value>,
    pub settings: Vec<(&'static str, f64)>,
    pub probe: &'static str,
    pub gauss: bool,
}

pub fn examples(root: &Path) -> Result<Vec<Case>> {
    fn visit(root: &Path, dir: &Path, list: &mut Vec<Case>) -> Result<()> {
        for item in fs::read_dir(dir)? {
            let item = item?;
            let path = item.path();
            if item.file_type()?.is_dir() {
                visit(root, &path, list)?;
            } else if item.file_type()?.is_file()
                && matches!(
                    path.extension().and_then(|e| e.to_str()),
                    Some("acl" | "part" | "asm")
                )
            {
                let name = path
                    .strip_prefix(root)?
                    .to_str()
                    .context("invalid example path")?;
                let pose = match name {
                    "slider/main.asm" => Some("raised"),
                    "pcb-fit/main.acl" => Some("open"),
                    _ => None,
                };
                list.push(Case {
                    path: name.into(),
                    pose: pose.map(String::from),
                    ..Case::default()
                });
            }
        }
        Ok(())
    }
    let mut list = Vec::new();
    visit(root, root, &mut list)?;
    list.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(list)
}

pub fn baseline(root: &Path, fetch: bool, refs: Option<&Path>) -> Result<Vec<Case>> {
    let mut references: BTreeMap<String, Input> =
        serde_json::from_str(include_str!("../reference.json"))?;
    let mut list = Vec::new();
    for file in original()? {
        file.check(root, fetch)?;
        let reference = match (refs, references.remove(&file.path)) {
            (Some(dir), Some(file)) => Some(file.check(dir, fetch)?),
            _ => None,
        };
        list.push(Case {
            path: file.path,
            pose: file.pose,
            reference,
            ..Case::default()
        });
    }
    Ok(list)
}

#[derive(Deserialize)]
struct Project {
    repository: String,
    revision: String,
    files: BTreeMap<String, (String, String)>,
    #[serde(default)]
    reference_sources: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Control {
    source_sha256: Option<String>,
    id: Option<String>,
    volume: Option<f64>,
    expected_volume: Option<f64>,
    x: Option<f64>,
    y: Option<f64>,
    z: Option<f64>,
}

fn controls(path: &Path, table: &mut BTreeMap<String, Value>) -> Result<()> {
    for row in csv::Reader::from_path(path)?.deserialize::<Control>() {
        let c = row?;
        let Some(volume) = c.expected_volume.or(c.volume) else {
            continue;
        };
        let key = c.source_sha256.or(c.id).context("missing case ID")?;
        let mut metric = json!({"volume_mm3":volume});
        if let (Some(x), Some(y), Some(z)) = (c.x, c.y, c.z) {
            metric["center_mm"] = json!([x, y, z]);
        }
        table.insert(key, metric);
    }
    Ok(())
}

pub fn projects(root: &Path, fetch: bool, groups: &[usize], variants: bool) -> Result<Vec<Case>> {
    let projects: Vec<Project> = serde_json::from_str(include_str!("../partdown3-projects.json"))?;
    ensure!(
        groups.iter().all(|g| *g < projects.len()),
        "unknown project group"
    );
    let mut cases = vec![];
    let mut seen = std::collections::BTreeSet::new();
    for (id, p) in projects.into_iter().enumerate() {
        if !groups.is_empty() && !groups.contains(&id) {
            continue;
        }
        let mut table = BTreeMap::new();
        let mut refs = BTreeMap::new();
        let mut sources = Vec::new();
        for (local, (remote, hash)) in p.files {
            let name = format!("{id}/{local}");
            if variants
                && !matches!(
                    name.as_str(),
                    "3/ekor.part" | "4/rear_band.part" | "4/front_band.part"
                )
            {
                continue;
            }
            let input = Input {
                path: name,
                sha256: hash,
                url: format!(
                    "https://github.com/{}/blob/{}/{remote}",
                    p.repository, p.revision
                ),
                pose: None,
            };
            let path = input.check(root, fetch)?;
            if let Some(stem) = local.strip_suffix(".step") {
                let source = p
                    .reference_sources
                    .get(&local)
                    .cloned()
                    .unwrap_or_else(|| format!("{stem}.part"));
                refs.insert(format!("{id}/{source}"), path);
            } else if local.ends_with(".csv") {
                controls(&path, &mut table)?;
            } else if [".part", ".asm"]
                .iter()
                .any(|ext| local.trim_end_matches(".txt").ends_with(ext))
            {
                ensure!(
                    seen.insert(input.sha256.clone()),
                    "duplicate source: {}",
                    input.path
                );
                sources.push(input);
            }
        }
        for file in sources {
            let key = Path::new(&file.path).file_stem().unwrap().to_str().unwrap();
            let control = table.get(&file.sha256).or_else(|| table.get(key)).cloned();
            let reference = refs.remove(&file.path);
            cases.push(Case {
                path: file.path,
                gauss: !matches!(id, 1 | 2 | 8),
                reference,
                control,
                ..Case::default()
            });
        }
        ensure!(refs.is_empty(), "reference without a source: {refs:?}");
    }
    Ok(cases)
}

pub fn variants(root: &Path, fetch: bool) -> Result<Vec<Case>> {
    projects(root, fetch, &[3, 4], true)?;
    let files: Vec<Input> = serde_json::from_str(include_str!("../variants.json"))?;
    for file in files {
        file.check(root, fetch)?;
    }
    let mut rows = vec![];
    for (path, key, value) in [
        ("3/ekor.part", "wide", 8.),
        ("3/ekor.part", "wide", 14.),
        ("4/rear_band.part", "inner_r", 94.),
        ("4/front_band.part", "inner_r", 90.),
    ] {
        rows.push(Case {
            path: path.into(),
            settings: vec![(key, value)],
            gauss: true,
            ..Case::default()
        });
    }
    rows.push(Case {
        path: "4/front_band.part".into(),
        probe: "section",
        gauss: true,
        ..Case::default()
    });
    for (name, probe, dims) in [
        ("bract", "#19923", None),
        ("bract", "#20882", Some([2.3, 1.2, 0.3])),
        ("leaf", "#22949", None),
        ("bract", "#23990", Some([3., 1.8, 0.4])),
    ] {
        let settings = ["long", "wide", "droop"]
            .into_iter()
            .zip(dims.into_iter().flatten().map(|x| x * 25.4))
            .collect();
        rows.push(Case {
            path: format!("{name}.part.txt"),
            probe,
            reference: Some(root.join("poinsettia-stand.step")),
            settings,
            ..Case::default()
        });
    }
    Ok(rows)
}
