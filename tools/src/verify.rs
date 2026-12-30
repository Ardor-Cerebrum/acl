use crate::{
    Command, Path, PathBuf, Result, Value,
    cases::{self, Case},
    digest, ensure, execute, fs, json_output, save,
};
use anyhow::Context;
use clap::{Args, ValueEnum};
use serde::Deserialize;
use serde_json::json;

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Suite {
    Examples,
    Original,
    Projects,
    Variants,
}

#[derive(Args)]
pub struct Options {
    #[arg(value_enum)]
    suite: Suite,
    /// Input directory. The examples suite defaults to ./examples.
    root: Option<PathBuf>,
    /// Fetch missing public inputs at pinned revisions.
    #[arg(long)]
    fetch: bool,
    /// Optional independent acl-read-step executable.
    #[arg(long)]
    reader: Option<PathBuf>,
    /// Published STEP directory for the original 111 sources.
    #[arg(long, requires = "reader")]
    references: Option<PathBuf>,
    /// Select a project group, repeatable.
    #[arg(long)]
    group: Vec<usize>,
    /// Restrict evaluation to a relative source path, repeatable.
    #[arg(long)]
    case: Vec<String>,
    /// Inspect metadata only, skipping exports.
    #[arg(long, conflicts_with = "reader")]
    info: bool,
    #[arg(long)]
    report: Option<PathBuf>,
}

#[derive(Deserialize)]
pub struct Metrics {
    pub solids: usize,
    #[serde(alias = "dimensions_mm")]
    pub size_mm: [f64; 3],
    pub volume_mm3: f64,
}

impl Metrics {
    pub fn parse(data: &Value) -> Result<Self> {
        let m = Self::deserialize(data)?;
        ensure!(
            m.solids > 0
                && m.size_mm
                    .iter()
                    .chain([&m.volume_mm3])
                    .all(|n| n.is_finite() && *n > 0.),
            "invalid measurements"
        );
        Ok(m)
    }
    pub fn agrees(&self, other: &Self) -> bool {
        self.solids == other.solids
            && close(self.volume_mm3, other.volume_mm3, 1e-3)
            && self
                .size_mm
                .iter()
                .zip(other.size_mm)
                .all(|(x, y)| (x - y).abs() <= 0.05)
    }
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * a.abs().max(b.abs()).max(1.)
}

fn distance(a: &Value, b: &Value) -> Result<f64> {
    let point = |v: &Value| serde_json::from_value::<[f64; 3]>(v["center_mm"].clone());
    Ok(point(a)?
        .into_iter()
        .zip(point(b)?)
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f64>()
        .sqrt())
}

fn pair(actual: &Value, expected: &Value) -> Result<Value> {
    let bodies = actual["bodies"].as_array().context("missing bodies")?;
    let refs = expected["bodies"]
        .as_array()
        .context("missing references")?;
    ensure!(
        bodies.len() == refs.len() && !refs.is_empty(),
        "unequal or empty assemblies"
    );
    let mut used = std::collections::BTreeSet::new();
    let mut pairs = vec![];
    for (i, body) in bodies.iter().enumerate() {
        let distances = refs
            .iter()
            .map(|r| distance(body, r))
            .collect::<Result<Vec<_>>>()?;
        let (j, nearest) = distances
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        ensure!(
            used.insert(j) && distances.iter().filter(|&d| d == nearest).count() == 1,
            "ambiguous centroid pairing"
        );
        let agrees = Metrics::parse(body)?.agrees(&Metrics::parse(&refs[j])?);
        pairs.push(json!({"model":i,"reference":j,"center_error_mm":nearest,"agrees":agrees}));
    }
    Ok(json!({"agrees":pairs.iter().all(|v|v["agrees"]==true),"pairs":pairs}))
}

fn read_step(reader: &Path, path: &Path, gauss: bool, probe: &str) -> Result<Value> {
    let method = if gauss { "gauss" } else { "kronrod" };
    let (ok, output) = execute(Command::new(reader).arg(path).args([method, probe]))?;
    ensure!(ok, "STEP readback: {output}");
    let model: Value = serde_json::from_str(output.lines().last().context("empty STEP report")?)?;
    ensure!(model["valid"] == true, "invalid STEP");
    Ok(model)
}

fn inspect(
    case: &Case,
    reader: &Path,
    output: &Path,
    model: &Metrics,
    report: &mut Value,
) -> Result<bool> {
    let section = case.probe == "section";
    let check = read_step(
        reader,
        output,
        case.gauss,
        if section { "section" } else { "" },
    )?;
    let got = Metrics::parse(&check)?;
    let mut ok = got.agrees(model);
    report["matched"] = json!(ok);
    if let Some(control) = &case.control {
        let mut pass = close(
            got.volume_mm3,
            control["volume_mm3"]
                .as_f64()
                .context("missing control volume")?,
            1e-5,
        );
        if !control["center_mm"].is_null() {
            pass &= distance(&check, control)? < 0.001;
        }
        report["control"] = control.clone();
        report["control"]["agrees"] = json!(pass);
        ok &= pass;
    }
    if let Some(reference) = &case.reference {
        let original = read_step(reader, reference, case.gauss, case.probe)?;
        let mut agrees = got.agrees(&Metrics::parse(&original)?);
        let offset = distance(&check, &original)?;
        if !case.probe.is_empty() {
            agrees &= offset < 0.001;
        }
        report["agrees"] = json!(agrees);
        report["reference_center_error_mm"] = json!(offset);
        ok &= agrees;
        if model.solids > 1 {
            let components = pair(&check, &original)?;
            ok &= components["agrees"] == true;
            report["components"] = components;
        }
        report["reference"] = original;
    }
    if section {
        let heights: [f64; 15] = serde_json::from_value(check["heights_mm"].clone())?;
        let error = heights
            .iter()
            .enumerate()
            .map(|(i, z)| {
                let r = 84.1 + i as f64 * 0.2;
                let delta = (85.2 - r).max(r - 85.8).max(0.);
                (z - (32.8 + (1.44 - delta * delta).sqrt())).abs()
            })
            .fold(0., f64::max);
        report["max_height_error_mm"] = json!(error);
        ok &= error < 1e-5;
    }
    report["occt"] = check;
    Ok(ok)
}

fn check(
    acl: &Path,
    opts: &Options,
    root: &Path,
    case: &Case,
    pose: Option<&str>,
) -> Result<Value> {
    let path = root.join(&case.path);
    let args = |cmd: &mut Command| {
        cmd.arg(&path).arg("--json");
        if let Some(p) = pose {
            cmd.args(["--pose", p]);
        }
        for (key, value) in &case.settings {
            cmd.arg("--set").arg(format!("{key}={value}"));
        }
    };
    if opts.info {
        let mut cmd = Command::new(acl);
        args(cmd.arg("info"));
        let data = json_output(&mut cmd)?;
        return Ok(
            json!({"ok":true,"solids":data["solids"],"size_mm":data["size_mm"],"volume_mm3":data["volume_mm3"],"warnings":data["details"]["warnings"]}),
        );
    }
    let temp = tempfile::tempdir()?;
    let mut row = json!({"ok":true});
    for format in ["step", "stl"] {
        let dest = temp.path().join(format!("out.{format}"));
        let mut cmd = Command::new(acl);
        args(cmd.arg("build"));
        let (ok, text) = execute(cmd.arg("-o").arg(&dest))?;
        if !ok {
            ensure!(!dest.exists(), "failed export left a file");
            return Ok(json!({"ok":false,"error":serde_json::from_str::<Value>(&text)?["error"]}));
        }
        let data: Value = serde_json::from_str(&text)?;
        let model = Metrics::parse(&data)?;
        let bytes = dest.metadata()?.len();
        ensure!(data["ok"] == true && bytes > 0, "empty export");
        let mut result = json!({"bytes":bytes,"solids":model.solids,"size_mm":model.size_mm,"volume_mm3":model.volume_mm3,
            "title":data["title"],"warnings":data["details"]["warnings"],"diagnostics":data["details"]["diagnostics"]});
        let valid = if format == "stl" {
            let volume = crate::mesh::volume(&dest)?;
            let pass =
                (volume - model.volume_mm3).abs() <= 0.01 * volume.abs().max(model.volume_mm3);
            result["stl_volume_mm3"] = json!(volume);
            result["matched"] = json!(pass);
            pass
        } else if let Some(reader) = &opts.reader {
            inspect(case, reader, &dest, &model, &mut result)?
        } else {
            true
        };
        if !valid || (opts.suite == Suite::Variants && model.solids != 1) {
            row["ok"] = json!(false);
        }
        row[format] = result;
        fs::remove_file(dest)?;
    }
    Ok(row)
}

pub fn run(acl: &Path, opts: Options) -> Result<()> {
    let root = match opts.root.as_deref() {
        Some(path) => path,
        None if opts.suite == Suite::Examples => Path::new("examples"),
        None => anyhow::bail!("specify the input directory"),
    };
    ensure!(
        opts.suite == Suite::Projects || opts.group.is_empty(),
        "--group requires projects"
    );
    ensure!(
        opts.suite == Suite::Original || opts.references.is_none(),
        "--references requires original"
    );
    ensure!(
        opts.suite != Suite::Examples || !opts.fetch,
        "examples use local inputs"
    );
    if opts.fetch {
        fs::create_dir_all(root)?;
        if let Some(dir) = &opts.references {
            fs::create_dir_all(dir)?;
        }
    }
    let mut cases = match opts.suite {
        Suite::Examples => cases::examples(root)?,
        Suite::Original => cases::baseline(root, opts.fetch, opts.references.as_deref())?,
        Suite::Projects => cases::projects(root, opts.fetch, &opts.group, false)?,
        Suite::Variants => {
            ensure!(opts.reader.is_some(), "variants require --reader");
            cases::variants(root, opts.fetch)?
        }
    };
    for path in &opts.case {
        ensure!(cases.iter().any(|c| &c.path == path), "unknown case {path}");
    }
    if !opts.case.is_empty() {
        cases.retain(|c| opts.case.contains(&c.path));
    }
    ensure!(!cases.is_empty(), "no cases");
    let mut rows = vec![];
    for case in &cases {
        for pose in std::iter::once(None).chain(case.pose.as_deref().map(Some)) {
            let mut row = check(acl, &opts, root, case, pose)
                .unwrap_or_else(|e| json!({"ok":false,"error":{"message":format!("{e:#}")}}));
            row["path"] = json!(case.path);
            row["pose"] = json!(pose);
            row["overrides_mm"] = json!(
                case.settings
                    .iter()
                    .copied()
                    .collect::<std::collections::BTreeMap<_, _>>()
            );
            if !case.probe.is_empty() {
                row["probe"] = json!(case.probe);
            }
            if row["ok"] != true {
                eprintln!(
                    "{}: {}",
                    case.path,
                    row["error"]["message"]
                        .as_str()
                        .unwrap_or("measurement mismatch")
                );
            }
            rows.push(row);
        }
    }
    let passed = rows.iter().filter(|r| r["ok"] == true).count();
    println!(
        "{passed}/{} checks passed on {} cases",
        rows.len(),
        cases.len()
    );
    if let Some(path) = opts.report {
        save(
            &path,
            &json!({"acl_sha256":digest(&fs::read(acl)?),"cases":rows}),
        )?;
    }
    ensure!(passed == rows.len(), "failed checks");
    Ok(())
}
