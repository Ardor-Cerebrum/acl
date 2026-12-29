#![forbid(unsafe_code)]
use ardor_cad::{Overrides, compile};
use serde_json::{Value, json};
use std::env;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

const HELP: &str = "ACL • Ardor CAD Language
  acl check FILE [--set NAME=VALUE] [--json]
  acl info  FILE [--set NAME=VALUE] [--json]
  acl build FILE -o OUTPUT.step|OUTPUT.stl [--set NAME=VALUE] [--json]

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
        "info" | "check" | "build" => (),
        _ => return Err(error("expected check, info or build. See acl --help")),
    }
    let input = args.next().ok_or_else(|| error("missing input file"))?;
    let mut overrides = Overrides::new();
    let mut output = None;
    while let Some(flag) = args.next() {
        match flag {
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
    let mut source = String::new();
    let reader: Box<dyn Read> = if input == "-" {
        Box::new(std::io::stdin())
    } else {
        Box::new(File::open(input).map_err(|e| error(format!("{input}: {e}")))?)
    };
    reader
        .take(1024 * 1024 + 1)
        .read_to_string(&mut source)
        .map_err(error)?;
    let model = compile(&source, &overrides)
        .map_err(|e| json!({"file":input,"line":e.line,"column":e.column,"message":e.message}))?;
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
                "size_mm":[x,y,z], "volume_mm3":volume, "holes":model.solid.hole_count(),
                "parameters":model.parameters, "output":output
            })
        );
    } else {
        println!(
            "{} ({}) · {x} × {y} × {z} mm · {volume:.4} mm³ · holes: {}",
            model.title,
            model.dialect,
            model.solid.hole_count()
        );
        if command == "info" {
            for p in &model.parameters {
                let unit = if p.kind == "length" { " mm" } else { "" };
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
