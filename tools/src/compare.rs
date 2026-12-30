use crate::{
    Command, Path, Result, Value, cases, digest, ensure, execute, fs, save, verify::Metrics,
};
use serde_json::json;
use std::collections::BTreeMap;

fn info(binary: &Path, dir: &Path, path: &str, partup: bool) -> Result<Value> {
    let (ok, text) = execute(
        Command::new(binary)
            .current_dir(dir)
            .args(["info", path, "--json"]),
    )?;
    if partup && !ok && text.starts_with("error:") {
        return Ok(json!({"error":text.lines().next()}));
    }
    let data: Value = serde_json::from_str(&text)?;
    if !ok {
        ensure!(data["ok"] == false, "invalid rejection");
        return Ok(json!({"error":data["error"]["message"]}));
    }
    let metrics = Metrics::parse(&data)?;
    Ok(json!({"solids":metrics.solids,"size_mm":metrics.size_mm,"volume_mm3":metrics.volume_mm3}))
}

fn compare(acl: &Path, other: &Path, dir: &Path, name: &str) -> Result<Value> {
    let a = info(acl, dir, name, false)?;
    let b = info(other, dir, name, true)?;
    let outcome = match (a.get("error"), b.get("error")) {
        (Some(_), Some(_)) => "both_rejected",
        (Some(_), None) => "reference_only",
        (None, Some(_)) => "acl_only",
        (None, None) if Metrics::parse(&a)?.agrees(&Metrics::parse(&b)?) => "match",
        _ => "geometry_difference",
    };
    Ok(json!({"acl":a,"reference":b,"outcome":outcome}))
}

pub fn run(acl: &Path, root: &Path, other: &Path, report: &Path) -> Result<()> {
    let (left, right) = (digest(&fs::read(acl)?), digest(&fs::read(other)?));
    ensure!(left != right, "the executables must be different");
    let cases = cases::original()?;
    let stage = tempfile::tempdir()?;
    for case in &cases {
        let source = case.check(root, false)?;
        let target = stage.path().join(case.path.trim_end_matches(".txt"));
        fs::create_dir_all(target.parent().unwrap())?;
        fs::copy(source, target)?;
    }
    let mut counts = BTreeMap::<String, usize>::new();
    let mut rows = Vec::new();
    for case in &cases {
        let mut row = compare(acl, other, stage.path(), case.path.trim_end_matches(".txt"))
            .unwrap_or_else(|e| json!({"outcome":"tool_error","error":e.to_string()}));
        row["path"] = json!(case.path);
        row["sha256"] = json!(case.sha256);
        *counts
            .entry(row["outcome"].as_str().unwrap().into())
            .or_default() += 1;
        rows.push(row);
    }
    println!("{counts:?}");
    save(
        report,
        &json!({"acl_sha256":left,"reference_sha256":right,"reference":"partup","counts":counts,"cases":rows}),
    )?;
    ensure!(
        counts.get("match") == Some(&cases.len()),
        "reference discrepancies, see {}",
        report.display()
    );
    Ok(())
}
