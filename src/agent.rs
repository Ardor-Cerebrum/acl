//! Bounded, side-effect-free checks for callers editing a design.
use ardor_cad::{Design, Diagnostic, Overrides, compile_design_file};
use serde_json::{Value, json};
use std::path::Path;

pub fn located(file: &str, mut e: Diagnostic) -> Value {
    e.file.get_or_insert_with(|| file.into());
    json!(e)
}

fn evaluate(file: &str, settings: &Overrides) -> Result<Design, Value> {
    compile_design_file(Path::new(file), settings, None).map_err(|e| located(file, e))
}

/// Try one dimension at a time. A successful candidate is evidence only
/// for that point. Shape validity need not be monotone over the interval.
pub fn sweep(file: &str, as_json: bool) -> Result<(), Value> {
    let model = evaluate(file, &Overrides::new())?;
    let mut trials = Vec::new();
    let mut failures = 0;
    if model
        .parameters()
        .iter()
        .filter(|p| p.range.is_some())
        .count()
        > 512
    {
        return Err(
            json!({"file":file, "code":"sweep_limit", "message":"sweep supports up to 512 ranged parameters"}),
        );
    }
    for p in model.parameters() {
        let Some([min, max]) = p.range else { continue };
        for bound in std::iter::once(min).chain((min != max).then_some(max)) {
            if bound == p.value {
                continue;
            }
            let build = |v| evaluate(file, &Overrides::from([(p.name.clone(), v)]));
            let mut test =
                json!({"parameter":p.name,"default":p.value,"value":bound,"kind":p.kind,"ok":true});
            if let Err(problem) = build(bound) {
                failures += 1;
                let mut good = p.value;
                let mut bad = bound;
                for _ in 0..4 {
                    let middle = good * 0.5 + bad * 0.5;
                    let value = if p.kind == "count" {
                        middle.round()
                    } else {
                        middle
                    };
                    if value == good || value == bad {
                        break;
                    }
                    if build(value).is_ok() {
                        good = value
                    } else {
                        bad = value
                    }
                }
                if !as_json {
                    eprintln!(
                        "{}:{}:{}: {}={bound} failed. Verified {}={good}. {}",
                        problem["file"].as_str().unwrap_or(file),
                        problem["line"],
                        problem["column"],
                        p.name,
                        p.name,
                        problem["message"].as_str().unwrap_or_default()
                    );
                }
                test["ok"] = json!(false);
                test["error"] = problem;
                test["verified_value"] = json!(good);
            }
            trials.push(test);
        }
    }
    let total = trials.len();
    let mut report = json!({"file":file,"trials":trials,"tested":total,"failed":failures});
    if failures > 0 {
        report["code"] = json!("sweep_failed");
        report["message"] = json!(format!("{failures} of {total} parameter endpoints failed"));
        return Err(report);
    }
    if as_json {
        report["ok"] = json!(true);
        println!("{report}");
    } else {
        println!("{total} parameter endpoints passed");
    }
    Ok(())
}
