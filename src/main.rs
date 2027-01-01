#![forbid(unsafe_code)]
mod agent;
use ardor_cad::{Diagnostic, ModuleInfo, Overrides, compile_design, compile_design_file};
use serde_json::{Value, json};
use std::env;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

const HELP: &str = "ACL • Agent CAD Language
  acl modules [--json]
  acl guide [MODULE] [--json]
  acl sweep FILE [--json]
  acl check FILE [--set NAME=VALUE] [--pose NAME] [--strict] [--json]
  acl info  FILE [--set NAME=VALUE] [--pose NAME] [--strict] [--json]
  acl preview FILE -o VIEW.png [--view NAME] [--set NAME=VALUE] [--pose NAME] [--strict] [--force] [--json]
  acl build FILE -o OUTPUT [--set NAME=VALUE] [--pose NAME] [--strict] [--force] [--json]

Use acl modules --json for available modules and output formats.
Use --strict to treat warnings as errors.
Repeat --set for more parameters. Length overrides are in mm.
Use - to read source from stdin.\nExisting outputs are never replaced unless build or preview uses --force.";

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
            let name = args.next().unwrap_or(ardor_cad::DEFAULT_MODULE.name);
            let content = ModuleInfo::find(name).map_err(|e| json!(e))?.guide;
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
        "info" | "check" | "build" | "preview" => (),
        _ => {
            return Err(error("unknown command. See acl --help"));
        }
    }
    let input = args.next().ok_or_else(|| error("missing input file"))?;
    let mut overrides = Overrides::new();
    let mut output = None;
    let mut pose = None;
    let mut camera = None;
    let mut strict = false;
    let mut force = false;
    while let Some(flag) = args.next() {
        match flag {
            "--strict" if !strict => strict = true,
            "--force" if matches!(command, "build" | "preview") && !force => force = true,
            "--pose" if pose.is_none() => {
                pose = Some(args.next().ok_or_else(|| error("expected pose name"))?);
            }
            "--view" if command == "preview" && camera.is_none() => {
                camera = Some(args.next().ok_or_else(|| error("expected view name"))?);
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
            "-o" | "--output" if matches!(command, "build" | "preview") && output.is_none() => {
                output = Some(args.next().ok_or_else(|| error("missing output path"))?);
            }
            _ => return Err(error(format!("unexpected option '{flag}'"))),
        }
    }
    if command == "build" && output.is_none() {
        return Err(error("build requires -o FILE"));
    }
    let preview = command == "preview";
    let extension = output
        .and_then(|path| Path::new(path).extension()?.to_str())
        .unwrap_or("");
    if preview && (input == "-" || !extension.eq_ignore_ascii_case("png")) {
        return Err(error("preview requires a project file and -o VIEW.png"));
    }
    let located = |mut error: Diagnostic| {
        error.file.get_or_insert_with(|| input.into());
        json!(error)
    };
    #[cfg(feature = "brep")]
    let camera = camera
        .map(ardor_cad::mechanics::View::find)
        .transpose()
        .map_err(|e| json!(e))?
        .unwrap_or_default();
    #[cfg(feature = "brep")]
    let mut image = None;
    #[cfg(feature = "brep")]
    let frame;
    let design;
    let export;
    let view = if preview {
        #[cfg(not(feature = "brep"))]
        return Err(
            json!({"code":"unavailable_capability","message":"preview requires the brep feature"}),
        );
        #[cfg(feature = "brep")]
        {
            frame = ardor_cad::mechanics::Preview::pose(Path::new(input), &overrides, pose)
                .map_err(located)?;
            image = Some(&frame.image);
            export = None;
            frame.inspect()
        }
    } else {
        design = if input == "-" {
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
        export = (command == "build")
            .then(|| design.prepare_export(design.module().format(extension)?))
            .transpose()
            .map_err(located)?;
        match &export {
            Some(export) => export.inspect(),
            None => design.inspect(),
        }
    };
    if strict
        && let Some(details) = view.details()
        && let Some(first) = details.diagnostics.iter().max_by_key(|w| w.severity)
    {
        return Err(
            json!({"code":"strict_warnings","file":first.file.as_deref().unwrap_or_else(||Path::new(input)),
            "line":first.line,"column":first.column, "message":first.message,
            "warnings":details.warnings, "diagnostics":details.diagnostics, "verification":view.verification()}),
        );
    }
    if let (Some(path), Some(export)) = (output, &export) {
        write_output(path, &export.encode().map_err(located)?, force)?;
    }
    #[cfg(feature = "brep")]
    if let (Some(path), Some(image)) = (output, image) {
        write_output(path, &image.png(camera).map_err(located)?, force)?;
    }
    if as_json {
        let mut report = view.report();
        report["ok"] = json!(true);
        report["output"] = json!(output);
        #[cfg(feature = "brep")]
        if preview {
            report["preview"] = ardor_cad::mechanics::Preview::metadata(camera, pose);
        }
        println!("{report}");
        return Ok(());
    }
    println!("{view}");
    if let Some(details) = view.details() {
        for warning in &details.diagnostics {
            print_warning(&json!(warning));
        }
        if command == "info" && !details.poses.is_empty() {
            println!("  poses: {}", details.poses.join(", "));
        }
        for c in &details.checks {
            if (command == "info" || c["status"] == "not_run")
                && let Some(text) = c["detail"].as_str()
            {
                match c["instance"].as_str() {
                    Some(path) => println!("  [{path}] {text}"),
                    None => println!("  {text}"),
                }
            }
        }
        if command == "info" {
            for p in view.parameters() {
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
    }
    if let Some(path) = output {
        println!("Wrote {path}");
    }
    Ok(())
}

fn write_output(path: &str, data: &[u8], force: bool) -> Result<(), Value> {
    if force {
        return replace_output(Path::new(path), data).map_err(|e| error(format!("{path}: {e}")));
    }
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

#[cfg(not(target_arch = "wasm32"))]
fn replace_output(path: &Path, data: &[u8]) -> std::io::Result<()> {
    fn check_target(path: &Path) -> std::io::Result<()> {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_file() => Ok(()),
            Ok(_) => Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "cannot replace a non-regular file (including symbolic links)",
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }

    check_target(path)?;
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    // Stage in the destination directory so persistence uses a same-filesystem
    // rename. A failed write, sync or rename drops the temporary file.
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(data)?;
    staged.as_file().sync_all()?;
    check_target(path)?;
    // Persist replaces the directory entry, rather than following a symlink.
    staged.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn replace_output(_: &Path, _: &[u8]) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "output replacement requires the native CLI",
    ))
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
