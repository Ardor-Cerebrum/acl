#![forbid(unsafe_code)]
mod agent;
mod cli_help;
use ardor_cad::{Diagnostic, ModuleInfo, Overrides, compile_design, compile_design_file};
use serde_json::{Value, json};
use std::env;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

fn error(message: impl ToString) -> Value {
    json!({"code":"command_failed","message":message.to_string()})
}

fn run(args: &[String], as_json: bool) -> Result<(), Value> {
    let mut args = args.iter().map(String::as_str).filter(|a| *a != "--json");
    let command = args.next().unwrap_or("--help");
    if args.clone().any(|a| matches!(a, "-h" | "--help"))
        && cli_help::requested(command, args.clone())
    {
        cli_help::show(Some(command), as_json);
        return Ok(());
    }
    match command {
        "-h" | "--help" => {
            cli_help::show(None, as_json);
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
        "schema" => {
            let name = args
                .next()
                .ok_or_else(|| error("schema requires a module"))?;
            let module = ModuleInfo::find(name).map_err(|e| json!(e))?;
            let operation = match args.next() {
                None => None,
                Some("--operation") => Some(
                    args.next()
                        .ok_or_else(|| error("expected operation name"))?,
                ),
                Some(_) => {
                    return Err(error(
                        "usage: acl schema MODULE [--operation NAME] [--json]",
                    ));
                }
            };
            if args.next().is_some() {
                return Err(error(
                    "usage: acl schema MODULE [--operation NAME] [--json]",
                ));
            }
            let mut report = json!(module.operation_schema(operation).map_err(|e| json!(e))?);
            report["ok"] = json!(true);
            if as_json {
                println!("{report}");
            } else {
                println!("{}", serde_json::to_string_pretty(&report).map_err(error)?);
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
    let mut mm_per_pixel = None;
    let mut center_mm = None;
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
            "--mm-per-pixel" if command == "preview" && mm_per_pixel.is_none() => {
                mm_per_pixel = Some(
                    args.next()
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| v.is_finite() && *v > 0.)
                        .ok_or_else(|| error("--mm-per-pixel requires a finite positive length"))?,
                );
            }
            "--center-mm" if command == "preview" && center_mm.is_none() => {
                center_mm = Some(
                    args.next()
                        .and_then(|v| v.split_once(','))
                        .and_then(|(x, y)| Some([x.parse::<f64>().ok()?, y.parse::<f64>().ok()?]))
                        .filter(|v| v.iter().all(|n| n.is_finite()))
                        .ok_or_else(|| error("--center-mm requires two finite numbers X,Y"))?,
                );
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
    if preview && !extension.eq_ignore_ascii_case("png") {
        return Err(error("preview requires -o VIEW.png"));
    }
    if input == "-" && pose.is_some() {
        return Err(error("pose requires a project file"));
    }
    let source_name = if preview && input == "-" {
        "<stdin>"
    } else {
        input
    };
    let located = |mut error: Diagnostic| {
        error.file.get_or_insert_with(|| source_name.into());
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
            frame = if input == "-" {
                let source = read_stdin().map_err(|e| {
                    json!({"code":"command_failed","file":source_name,"message":format!("{source_name}: {e}")})
                })?;
                ardor_cad::mechanics::Preview::source(&source, &overrides)
            } else {
                ardor_cad::mechanics::Preview::pose(Path::new(input), &overrides, pose)
            }
            .map_err(located)?;
            image = Some(&frame.image);
            export = None;
            frame.inspect()
        }
    } else {
        design = if input == "-" {
            compile_design(&read_stdin().map_err(error)?, &overrides)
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
            json!({"code":"strict_warnings","file":first.file.as_deref().unwrap_or_else(||Path::new(source_name)),
            "line":first.line,"column":first.column, "message":first.message,
            "warnings":details.warnings, "diagnostics":details.diagnostics, "verification":view.verification()}),
        );
    }
    if let (Some(path), Some(export)) = (output, &export) {
        write_output(path, &export.encode().map_err(located)?, force)?;
    }
    #[cfg(feature = "brep")]
    let preview_metadata = if let (Some(path), Some(image)) = (output, image) {
        let framing = ardor_cad::mechanics::PreviewFraming {
            mm_per_pixel,
            center_mm,
        };
        let rendered = image.render_png(camera, framing).map_err(located)?;
        write_output(path, &rendered.png, force)?;
        Some(rendered.metadata(pose))
    } else {
        None
    };
    if as_json {
        let mut report = view.report();
        report["ok"] = json!(true);
        report["output"] = json!(output);
        #[cfg(feature = "brep")]
        if let Some(metadata) = preview_metadata {
            report["preview"] = metadata;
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
            print_press_fits(c, false);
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

fn read_stdin() -> std::io::Result<String> {
    let mut source = String::new();
    std::io::stdin()
        .take(1024 * 1024 + 1)
        .read_to_string(&mut source)?;
    Ok(source)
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
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(data)?;
    staged.as_file().sync_all()?;
    check_target(path)?;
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

fn print_press_fits(check: &Value, failed: bool) {
    let Some(fits) = check["press_fits"].as_array() else {
        return;
    };
    let prefix = check["instance"]
        .as_str()
        .map_or_else(String::new, |p| format!("[{p}] "));
    for fit in fits {
        let measured = fit["measured_mm"]
            .as_f64()
            .map_or_else(|| "unknown".into(), |v| format!("{v:.7} mm"));
        let line = format!(
            "{prefix}press fit {} ({}, {}): {}, declared {} mm, measured {measured}. {}",
            fit["name"].as_str().unwrap_or_default(),
            fit["held"].as_str().unwrap_or_default(),
            fit["holder"].as_str().unwrap_or_default(),
            fit["status"].as_str().unwrap_or_default(),
            fit["declared_mm"],
            fit["reason"].as_str().unwrap_or_default()
        );
        if failed {
            eprintln!("{line}")
        } else {
            println!("{line}")
        }
    }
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
            print_press_fits(&e["check"], true);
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
