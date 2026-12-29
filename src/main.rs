#![forbid(unsafe_code)]
use ardor_cad::{Overrides, compile, compile_file};
use serde_json::{Value, json};
use std::env;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

const HELP: &str = "ACL • Ardor CAD Language
  acl modules [--json]
  acl check FILE [--set NAME=VALUE] [--pose NAME] [--strict] [--json]
  acl info  FILE [--set NAME=VALUE] [--pose NAME] [--strict] [--json]
  acl build FILE -o OUTPUT.step|OUTPUT.stl [--set NAME=VALUE] [--pose NAME] [--strict] [--json]

Use --strict to treat warnings as errors.
Repeat --set for more parameters. Length overrides are in mm.
Use - to read source from stdin. Existing files are never replaced.";

fn error(message: impl ToString) -> Value {
    json!({"message":message.to_string()})
}

fn run(args: &[String], as_json: bool) -> Result<(), Value> {
    let mut args = args.iter().map(String::as_str).filter(|a| *a != "--json");
    let command = args.next().unwrap_or("--help");
    match command {
        "-h" | "--help" => {
            println!("{HELP}");
            return Ok(());
        }
        "-V" | "--version" => {
            println!("acl {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        "modules" if args.next().is_none() => {
            if as_json {
                println!("{}", json!({"ok":true,"modules":ardor_cad::MODULES}));
            } else {
                for module in ardor_cad::MODULES {
                    println!("{}  {}", module.name, module.kinds.join(", "));
                }
            }
            return Ok(());
        }
        "info" | "check" | "build" => (),
        _ => {
            return Err(error(
                "expected modules, check, info or build. See acl --help",
            ));
        }
    }
    let input = args.next().ok_or_else(|| error("missing input file"))?;
    let mut overrides = Overrides::new();
    let mut output = None;
    let mut pose = None;
    let mut strict = false;
    while let Some(flag) = args.next() {
        match flag {
            "--strict" if !strict => strict = true,
            "--pose" if pose.is_none() => {
                pose = Some(args.next().ok_or_else(|| error("expected pose name"))?);
            }
            "--set" => {
                let (name, value) = args
                    .next()
                    .and_then(|s| s.split_once('='))
                    .ok_or_else(|| error("expected --set NAME=VALUE"))?;
                let n = value
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| error("expected a finite numeric value"))?;
                if overrides.insert(name.to_owned(), n).is_some() {
                    return Err(error(format!("duplicate override '{name}'")));
                }
            }
            "-o" | "--output" if command == "build" && output.is_none() => {
                output = Some(args.next().ok_or_else(|| error("missing output path"))?);
            }
            _ => return Err(error(format!("unexpected option '{flag}'"))),
        }
    }
    if command == "build" && output.is_none() {
        return Err(error("build requires -o FILE.step or -o FILE.stl"));
    }
    let model = if input == "-" {
        if pose.is_some() {
            return Err(error("pose requires a project file"));
        }
        let mut source = String::new();
        std::io::stdin()
            .take(1024 * 1024 + 1)
            .read_to_string(&mut source)
            .map_err(error)?;
        compile(&source, &overrides)
    } else {
        compile_file(Path::new(input), &overrides, pose)
    }
    .map_err(|e| json!({"file":input,"line":e.line,"column":e.column,"message":e.message}))?;
    if strict && !model.details.warnings.is_empty() {
        return Err(
            json!({"file":input, "message":model.details.warnings.join(" "), "warnings":model.details.warnings}),
        );
    }
    if let Some(path) = output {
        let ext = Path::new(path)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let data = match ext.as_str() {
            "step" | "stp" => model.step().into_bytes(),
            "stl" => model.stl().map_err(error)?,
            _ => return Err(error("output must end in .stl, .stp or .step")),
        };
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .map_err(|e| error(format!("{path}: {e}")))?;
        file.write_all(&data).map_err(error)?;
    }
    let [x, y, z] = model.solid.size_mm();
    let volume = model.solid.volume_mm3();
    if as_json {
        println!(
            "{}",
            json!({
                "ok":true, "title":model.title, "dialect":model.dialect, "material":model.material,
                "size_mm":[x,y,z], "volume_mm3":volume, "holes":model.solid.drilled_holes(),
                "module":model.domain,"solids":model.solid.solids(),"details":model.details,
                "parameters":model.parameters, "output":output
            })
        );
    } else {
        println!(
            "{} ({}) · {x} × {y} × {z} mm · {volume:.4} mm³ · solids: {}",
            model.title,
            model.dialect,
            model.solid.solids()
        );
        for warning in &model.details.warnings {
            eprintln!("warning: {warning}");
        }
        if command == "info" {
            if !model.details.poses.is_empty() {
                println!("  poses: {}", model.details.poses.join(", "));
            }
            for c in &model.details.checks {
                if let Some(text) = c["detail"].as_str() {
                    println!("  {text}");
                }
            }
            for p in &model.parameters {
                let unit = match p.kind.as_str() {
                    "length" => " mm",
                    "mass" => " g",
                    "angle" => " deg",
                    _ => "",
                };
                print!("  {} = {}{unit}", p.name, p.value);
                if let Some([min, max]) = p.range {
                    print!("  [{min}..{max}]");
                }
                println!();
            }
        }
        if let Some(path) = output {
            println!("Wrote {path}");
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let as_json = args.iter().any(|a| a == "--json");
    if let Err(e) = run(&args, as_json) {
        if as_json {
            eprintln!("{}", json!({"ok":false,"error":e}));
        } else {
            if let (Some(path), Some(line), Some(column)) =
                (e["file"].as_str(), e["line"].as_u64(), e["column"].as_u64())
            {
                eprint!("{path}:{line}:{column}: ");
            }
            eprintln!("{}", e["message"].as_str().unwrap_or("compilation failed"));
        }
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
