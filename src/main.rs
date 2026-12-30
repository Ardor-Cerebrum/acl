#![forbid(unsafe_code)]
mod agent;
use ardor_cad::{Design, Diagnostic, Overrides, compile_design, compile_design_file};
use serde_json::{Value, json};
use std::env;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

const HELP: &str = "ACL • Ardor CAD Language
  acl modules [--json]
  acl guide [mechanics|electronics] [--json]
  acl sweep FILE [--json]
  acl check FILE [--set NAME=VALUE] [--pose NAME] [--strict] [--json]
  acl info  FILE [--set NAME=VALUE] [--pose NAME] [--strict] [--json]
  acl build FILE -o OUTPUT.step|OUTPUT.stl|BOARD.kicad_pcb|BOARD.json [--set NAME=VALUE] [--pose NAME] [--strict] [--json]

Use --strict to treat warnings as errors.
Repeat --set for more parameters. Length overrides are in mm.
Use - to read source from stdin. Existing files are never replaced.";

fn error(message: impl ToString) -> Value {
    json!({"code":"command_failed","message":message.to_string()})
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
            let version = option_env!("ACL_BUILD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
            if as_json {
                println!("{}", json!({"ok":true,"version":version}));
            } else {
                println!("acl {version}");
            }
            return Ok(());
        }
        "guide" => {
            let name = args.next().unwrap_or("mechanics");
            let content = match name {
                #[cfg(feature = "brep")]
                "mechanics" => include_str!("../docs/guide.md"),
                #[cfg(not(feature = "brep"))]
                "mechanics" => concat!(
                    "# Stock parts\n\nUse a centred rectangle, an extrusion and through holes.\n\n```text\n",
                    include_str!("../examples/jig.acl"),
                    "```\n\nRun `acl check FILE --json` and `acl sweep FILE --json`.\n"
                ),
                #[cfg(feature = "electronics")]
                "electronics" => include_str!("../docs/electronics.md"),
                _ => return Err(error("unknown guide. Run acl modules")),
            };
            if args.next().is_some() {
                return Err(error("guide takes at most one module name"));
            }
            if as_json {
                println!("{}", json!({"ok":true,"module":name,"guide":content}));
            } else {
                print!("{content}");
            }
            return Ok(());
        }
        "sweep" => {
            let file = args
                .next()
                .ok_or_else(|| error("sweep requires a project file"))?;
            if file == "-" || args.next().is_some() {
                return Err(error("usage: acl sweep FILE [--json]"));
            }
            return agent::sweep(file, as_json);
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
            return Err(error("unknown command. See acl --help"));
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
        return Err(error("build requires -o FILE"));
    }
    let located = |mut error: Diagnostic| {
        error.file.get_or_insert_with(|| input.into());
        json!(error)
    };
    let design = if input == "-" {
        if pose.is_some() {
            return Err(error("pose requires a project file"));
        }
        let mut source = String::new();
        std::io::stdin()
            .take(1024 * 1024 + 1)
            .read_to_string(&mut source)
            .map_err(error)?;
        compile_design(&source, &overrides)
    } else {
        compile_design_file(Path::new(input), &overrides, pose)
    }
    .map_err(located)?;
    let ext = output
        .as_ref()
        .and_then(|p| Path::new(p).extension())
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let model = match design {
        Design::Mechanics(m) => m,
        #[cfg(all(feature = "electronics", feature = "brep"))]
        Design::Board(board) if matches!(ext.as_str(), "step" | "stp" | "stl") => {
            let mut model = board.mechanical_model().map_err(located)?;
            model.domain = ardor_cad::Domain::Electronics;
            model.title = board.title;
            model.parameters = board.parameters;
            Box::new(model)
        }
        #[cfg(feature = "electronics")]
        Design::Board(board) => return board_output(board, output, &ext, as_json),
    };
    if strict && let Some(first) = model.details.diagnostics.iter().max_by_key(|w| w.severity) {
        return Err(
            json!({"code":"strict_warnings","file":first.file.as_deref().unwrap_or_else(||Path::new(input)),
            "line":first.line,"column":first.column, "message":first.message,
            "warnings":model.details.warnings, "diagnostics":model.details.diagnostics}),
        );
    }
    if let Some(path) = output {
        let data = match ext.as_str() {
            "step" | "stp" => model.step().into_bytes(),
            "stl" => model.stl().map_err(error)?,
            _ => return Err(error("output must end in .stl, .stp or .step")),
        };
        write_output(path, &data)?;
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
        for warning in &model.details.diagnostics {
            print_warning(&json!(warning));
        }
        if command == "info" {
            if !model.details.poses.is_empty() {
                println!("  poses: {}", model.details.poses.join(", "));
            }
            for c in &model.details.checks {
                if let Some(text) = c["detail"].as_str() {
                    match c["instance"].as_str() {
                        Some(path) => println!("  [{path}] {text}"),
                        None => println!("  {text}"),
                    }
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

fn write_output(path: &str, data: &[u8]) -> Result<(), Value> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|e| error(format!("{path}: {e}")))?;
    if let Err(cause) = file.write_all(data).and_then(|()| file.sync_all()) {
        drop(file);
        // create_new succeeded, so this output was created by this invocation.
        if let Err(cleanup) = std::fs::remove_file(path) {
            return Err(error(format!(
                "{path}: {cause}. Could not remove incomplete output: {cleanup}"
            )));
        }
        return Err(error(format!("{path}: {cause}")));
    }
    Ok(())
}

#[cfg(feature = "electronics")]
fn board_output(
    board: ardor_cad::electronics::Board,
    output: Option<&str>,
    ext: &str,
    as_json: bool,
) -> Result<(), Value> {
    if let Some(path) = output {
        let data = match ext {
            "kicad_pcb" => board.kicad().into_bytes(),
            "json" => serde_json::to_vec_pretty(&board).map_err(error)?,
            _ => {
                return Err(error(
                    "expected .kicad_pcb or .json, or a 3D format with brep enabled",
                ));
            }
        };
        write_output(path, &data)?;
    }
    if as_json {
        println!(
            "{}",
            json!({"ok":true,"module":"electronics","dialect":"acl 1","title":board.title,
            "parameters":board.parameters,"board":board,"output":output})
        );
    } else {
        println!("{} (electronics) · board checks passed", board.title);
        if let Some(path) = output {
            println!("Wrote {path}");
        }
    }
    Ok(())
}

fn print_warning(w: &Value) {
    eprintln!(
        "{}:{}:{}: {} [{}] {}",
        w["file"].as_str().unwrap_or("-"),
        w["line"],
        w["column"],
        w["severity"].as_str().unwrap_or_default(),
        w["code"].as_str().unwrap_or_default(),
        w["message"].as_str().unwrap_or_default()
    );
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let as_json = args.iter().any(|a| a == "--json");
    if let Err(e) = run(&args, as_json) {
        if as_json {
            eprintln!("{}", json!({"ok":false,"error":e}));
        } else if let Some(warnings) = e["diagnostics"].as_array() {
            for w in warnings {
                print_warning(w);
            }
            eprintln!("Strict mode blocked the design.");
        } else {
            if let (Some(path), Some(line), Some(column)) =
                (e["file"].as_str(), e["line"].as_u64(), e["column"].as_u64())
            {
                eprint!("{path}:{line}:{column}: ");
            }
            eprintln!("{}", e["message"].as_str().unwrap_or("compilation failed"));
            if let Some(chain) = e["import_chain"].as_array() {
                for parent in chain.iter().rev().filter_map(Value::as_str) {
                    eprintln!("  imported by {parent}");
                }
            }
            if let Some(names) = e["choices"].as_array() {
                eprintln!(
                    "Available options are {}",
                    names
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
        }
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
