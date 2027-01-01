use serde_json::Value;
#[cfg(feature = "brep")]
use std::fs;
use std::process::Command;

fn acl() -> Command {
    Command::new(env!("CARGO_BIN_EXE_acl"))
}

fn json(command: &mut Command) -> Result<Value, Value> {
    let out = command.arg("--json").output().unwrap();
    let ok = out.status.success();
    let report = if ok {
        assert!(out.stderr.is_empty(), "{out:?}");
        &out.stdout
    } else {
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stdout.is_empty(), "{out:?}");
        &out.stderr
    };
    let mut data: Value = serde_json::from_slice(report).unwrap();
    assert_eq!(data["ok"], ok);
    if ok {
        Ok(data)
    } else {
        Err(data["error"].take())
    }
}

fn guide_example(module: &str) -> String {
    let report = json(acl().args(["guide", module])).unwrap();
    assert_eq!(report["module"], module);
    report["guide"]
        .as_str()
        .unwrap()
        .split_once("```text\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0
        .to_owned()
}

#[test]
fn info_is_machine_readable() {
    let version = json(acl().arg("--version")).unwrap();
    let version = version["version"].as_str().unwrap();
    assert_eq!(
        version,
        option_env!("ACL_BUILD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(
        acl().arg("--version").output().unwrap().stdout,
        format!("acl {version}\n").as_bytes()
    );
    #[cfg(feature = "brep")]
    {
        let report = json(acl().args(["info", "examples/jig.acl", "--set", "pitch=24"])).unwrap();
        assert_eq!(report["size_mm"][0], 38.);
        assert_eq!(report["holes"], 2);
        let status = &report["verification"];
        assert_eq!(status["geometry"], "passed");
        assert_eq!(status["no_collisions"], "not_run");
        assert_eq!(status["strength"], "unsupported");
        assert_eq!(status["thermal"], "unsupported");
    }
}

#[test]
fn every_subcommand_has_text_and_json_help_without_a_model() {
    let top = json(acl().arg("--help")).unwrap();
    assert_eq!(top["help"]["schema_version"], 1);
    assert_eq!(json(&mut acl()).unwrap(), top);
    let commands = top["help"]["commands"].as_array().unwrap();
    assert_eq!(
        commands
            .iter()
            .map(|c| c["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "modules", "guide", "schema", "sweep", "check", "info", "preview", "build"
        ]
    );
    for command in commands {
        let name = command["name"].as_str().unwrap();
        let help = json(acl().args([name, "--help"])).unwrap();
        assert_eq!(help["help"]["schema_version"], 1);
        assert_eq!(&help["help"]["command"], command);
        assert_eq!(json(acl().args([name, "-h"])).unwrap(), help);
        assert_eq!(
            json(acl().args([name, "does-not-exist.acl", "--help"])).unwrap(),
            help
        );
        assert!(!command["examples"].as_array().unwrap().is_empty());
        let text = acl().args([name, "-h"]).output().unwrap();
        assert!(text.status.success());
        assert!(text.stderr.is_empty());
        let text = String::from_utf8(text.stdout).unwrap();
        assert!(text.contains(&format!("Usage: acl {name}")));
        assert!(text.contains("--help"));
        assert!(text.contains("--json"));
        assert!(text.contains("Examples:"));
    }
    let guide = &json(acl().args(["guide", "--help"])).unwrap()["help"]["command"];
    let module = &guide["arguments"][0];
    assert_eq!(module["name"], "MODULE");
    assert_eq!(module["default"], ardor_cad::DEFAULT_MODULE.name);
    assert_eq!(
        module["choices"],
        serde_json::json!(
            ardor_cad::MODULES
                .iter()
                .map(|m| m.name)
                .collect::<Vec<_>>()
        )
    );
    let preview = &json(acl().args(["preview", "--help"])).unwrap()["help"]["command"];
    assert_eq!(preview["available"], cfg!(feature = "brep"));
    let flag = |name: &str| {
        preview["options"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| {
                f["names"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|value| value.as_str() == Some(name))
            })
            .unwrap()
    };
    assert_eq!(flag("--output")["required"], true);
    assert_eq!(flag("--set")["repeatable"], true);
    let camera = flag("--view");
    assert_eq!(camera["default"], "isometric");
    #[cfg(feature = "brep")]
    assert_eq!(
        camera["choices"],
        serde_json::json!(ardor_cad::mechanics::View::names().collect::<Vec<_>>())
    );

    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("should-not-be-written.png");
    assert!(
        json(
            acl()
                .args(["preview", "missing.acl", "-o"])
                .arg(&output)
                .arg("--help")
        )
        .is_ok()
    );
    assert!(!output.exists());
    let text = acl().arg("--help").output().unwrap();
    assert!(text.status.success());
    assert!(text.stderr.is_empty());
    assert!(
        String::from_utf8(text.stdout)
            .unwrap()
            .contains("Commands:")
    );
}

#[test]
fn help_does_not_mask_invalid_input_or_an_option_value() {
    let err = json(acl().args(["check"])).unwrap_err();
    assert_eq!(err["code"], "command_failed");
    assert_eq!(err["message"], "missing input file");
    let err = json(acl().args(["check", "missing.acl"])).unwrap_err();
    assert_eq!(err["code"], "invalid_design");
    assert_eq!(err["file"], "missing.acl");
    let err = json(acl().args(["check", "missing.acl", "--set", "--help"])).unwrap_err();
    assert_eq!(err["message"], "expected --set NAME=VALUE");
    let err = json(acl().args(["unknown-command", "--help"])).unwrap_err();
    assert_eq!(err["message"], "unknown command. See acl --help");
}

#[test]
fn linked_modules_export_their_guide_examples() {
    let report = json(acl().arg("modules")).unwrap();
    assert_eq!(report["modules"], serde_json::json!(ardor_cad::MODULES));
    let modules = report["modules"].as_array().unwrap();
    assert_eq!(
        modules.len(),
        usize::from(cfg!(feature = "brep")) + usize::from(cfg!(feature = "electronics"))
    );
    assert_eq!(
        json(acl().arg("guide")).unwrap()["module"],
        modules[0]["name"]
    );
    if cfg!(feature = "brep") {
        let mechanics = &ardor_cad::MODULES[0];
        assert_eq!(mechanics.name, "mechanics");
        assert_eq!(mechanics.kinds, ["part", "assembly"]);
        assert!(mechanics.operations.contains(&"joint"));
        assert!(mechanics.checks.contains(&"no_collisions"));
        assert_eq!(
            mechanics.operations.contains(&"board_import"),
            cfg!(feature = "electronics")
        );
        assert_eq!(mechanics.format("STP").unwrap(), ardor_cad::Format::Step);
    }
    if cfg!(feature = "electronics") {
        let board = modules.last().unwrap();
        assert_eq!(board["name"], "electronics");
        assert_eq!(board["kinds"], serde_json::json!(["board"]));
    }
    for m in modules {
        let name = m["name"].as_str().unwrap();
        let example = guide_example(name);
        let header = ardor_cad::SourceHeader::parse(&example).unwrap();
        assert_eq!(serde_json::to_value(header.domain).unwrap(), name);
        let design = ardor_cad::compile_design(&example, &Default::default()).unwrap();
        let module = design.module();
        assert_eq!(module.name, name);
        assert!(module.inputs.contains(&header.dialect.as_str()));
        for extension in m["outputs"].as_array().unwrap() {
            let format = module.format(extension.as_str().unwrap()).unwrap();
            assert!(!design.export(format).unwrap().is_empty());
        }
    }
}

#[test]
fn check_reports_errors_on_stderr() {
    if cfg!(feature = "brep") {
        let err =
            json(acl().args(["check", "examples/washer.part", "--set", "bore=0"])).unwrap_err();
        assert_eq!(err["code"], "invalid_parameter");
        assert_eq!(err["line"], 4);
        assert_eq!(err["file"], "examples/washer.part");
    } else {
        let err = json(acl().args(["preview", "examples/jig.acl", "-o", "jig.png"])).unwrap_err();
        assert_eq!(err["code"], "unavailable_capability");
        let err = json(acl().args(["preview", "-", "-o", "jig.png"])).unwrap_err();
        assert_eq!(err["code"], "unavailable_capability");
        let err = json(acl().args(["check", "examples/slider/main.asm"])).unwrap_err();
        assert_eq!(err["code"], "unavailable_capability");
        assert_eq!(err["choices"], serde_json::json!(["electronics"]));
    }
    if !cfg!(feature = "electronics") {
        let err = json(acl().args(["check", "examples/xiao/carrier.acl"])).unwrap_err();
        assert_eq!(err["code"], "unavailable_capability");
        assert_eq!(err["choices"], serde_json::json!(["mechanics"]));
        if cfg!(feature = "brep") {
            let err = json(acl().args(["check", "examples/xiao/main.asm"])).unwrap_err();
            assert_eq!(err["code"], "unavailable_capability");
            assert_eq!(err["line"], 3);
        }
    }
}

#[cfg(feature = "brep")]
#[test]
fn builds_do_not_clobber_existing_files_or_write_invalid_parts() {
    let dir = tempfile::tempdir().unwrap();
    let unsupported = dir.path().join("pad.json");
    let err = json(
        acl()
            .args(["build", "examples/pad.acl", "-o"])
            .arg(&unsupported),
    )
    .unwrap_err();
    assert_eq!(err["code"], "unavailable_capability");
    assert_eq!(err["choices"], serde_json::json!(["step", "stl"]));
    assert!(!unsupported.exists());
    for ext in ["stl", "step"] {
        let path = dir.path().join(format!("example.{ext}"));
        let build = |value: &str| {
            acl()
                .args(["build", "examples/pad.acl", "--set", value, "-o"])
                .arg(&path)
                .output()
                .unwrap()
        };
        assert!(!build("width=2").status.success());
        assert!(!path.exists());
        assert!(build("width=30").status.success());
        let bytes = fs::read(&path).unwrap();
        assert!(bytes.len() > 84);
        assert!(!build("width=42").status.success());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[cfg(feature = "brep")]
#[test]
fn force_replaces_only_successful_exports_and_previews() {
    let dir = tempfile::tempdir().unwrap();
    for (command, extension) in [("build", "stl"), ("build", "step"), ("preview", "png")] {
        let path = dir.path().join(format!("jig.{extension}"));
        let export = |value: &str, force: bool| {
            let mut call = acl();
            call.args([
                command,
                "examples/jig.acl",
                "--set",
                value,
                "--strict",
                "-o",
            ])
            .arg(&path);
            if force {
                call.arg("--force");
            }
            json(&mut call)
        };

        // Explicit replacement is also allowed when there is no output yet.
        let first = export("pitch=30", true).unwrap();
        assert_eq!(first["size_mm"][0], 44.0);
        let original = fs::read(&path).unwrap();
        assert!(!original.is_empty());
        assert_eq!(
            export("pitch=24", false).unwrap_err()["code"],
            "command_failed"
        );
        assert_eq!(fs::read(&path).unwrap(), original);

        let second = export("pitch=24", true).unwrap();
        assert_eq!(second["size_mm"][0], 38.0);
        let replaced = fs::read(&path).unwrap();
        assert_ne!(replaced, original);
        assert_eq!(
            export("pitch=0", true).unwrap_err()["code"],
            "invalid_parameter"
        );
        assert_eq!(fs::read(&path).unwrap(), replaced);

        let strict_err = json(
            acl()
                .args([command, "examples/pinion.acl", "--strict", "--force", "-o"])
                .arg(&path),
        )
        .unwrap_err();
        assert_eq!(strict_err["code"], "strict_warnings");
        assert_eq!(fs::read(&path).unwrap(), replaced);

        // Invalid source must leave the previous successful output untouched.
        let invalid = dir.path().join("invalid.acl");
        fs::write(&invalid, "not a design").unwrap();
        assert!(
            json(
                acl()
                    .arg(command)
                    .arg(&invalid)
                    .args(["--strict", "--force", "-o"])
                    .arg(&path)
            )
            .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), replaced);
        fs::remove_file(invalid).unwrap();
    }
    // No temporary outputs or partial files have leaked.
    assert_eq!(dir.path().read_dir().unwrap().count(), 3);
}

#[cfg(feature = "brep")]
#[test]
fn force_accepts_relative_output_paths() {
    let dir = tempfile::tempdir().unwrap();
    let input = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/jig.acl");
    let out = dir.path().join("jig.stl");
    fs::write(&out, b"previous output").unwrap();
    let report = json(
        acl()
            .current_dir(dir.path())
            .arg("build")
            .arg(input)
            .args(["--set", "pitch=24", "--strict", "--force", "-o", "jig.stl"]),
    )
    .unwrap();
    assert_eq!(report["size_mm"][0], 38.0);
    assert!(fs::read(out).unwrap().len() > 84);
}

#[cfg(feature = "brep")]
#[test]
fn force_refuses_non_regular_targets() {
    let dir = tempfile::tempdir().unwrap();
    for (command, extension) in [("build", "stl"), ("preview", "png")] {
        let folder = dir.path().join(format!("folder.{extension}"));
        fs::create_dir(&folder).unwrap();
        let err = json(
            acl()
                .args([command, "examples/jig.acl", "--force", "-o"])
                .arg(&folder),
        )
        .unwrap_err();
        assert_eq!(err["code"], "command_failed");
        assert!(err["message"].as_str().unwrap().contains("non-regular"));
        assert!(folder.is_dir());

        #[cfg(unix)]
        {
            let target = dir.path().join(format!("target.{extension}"));
            let link = dir.path().join(format!("link.{extension}"));
            fs::write(&target, b"unrelated contents").unwrap();
            std::os::unix::fs::symlink(&target, &link).unwrap();
            let err = json(
                acl()
                    .args([command, "examples/jig.acl", "--force", "-o"])
                    .arg(&link),
            )
            .unwrap_err();
            assert_eq!(err["code"], "command_failed");
            assert!(err["message"].as_str().unwrap().contains("symbolic links"));
            assert_eq!(fs::read(&target).unwrap(), b"unrelated contents");
            assert_eq!(fs::read_link(&link).unwrap(), target);

            fs::remove_file(&target).unwrap();
            let err = json(
                acl()
                    .args([command, "examples/jig.acl", "--force", "-o"])
                    .arg(&link),
            )
            .unwrap_err();
            assert_eq!(err["code"], "command_failed");
            assert!(!target.exists());
            assert!(link.is_symlink());
        }
    }
}

#[cfg(feature = "electronics")]
#[test]
fn force_replaces_board_outputs() {
    let dir = tempfile::tempdir().unwrap();
    for extension in ["kicad_pcb", "json"] {
        let path = dir.path().join(format!("board.{extension}"));
        let build = |shift: &str, force: bool| {
            let mut call = acl();
            call.args([
                "build",
                "examples/xiao/carrier.acl",
                "--set",
                shift,
                "--strict",
                "-o",
            ])
            .arg(&path);
            if force {
                call.arg("--force");
            }
            json(&mut call)
        };
        build("shift=0", false).unwrap();
        let original = std::fs::read(&path).unwrap();
        assert_eq!(
            build("shift=4", false).unwrap_err()["code"],
            "command_failed"
        );
        assert_eq!(std::fs::read(&path).unwrap(), original);
        build("shift=4", true).unwrap();
        let replacement = std::fs::read(&path).unwrap();
        assert_ne!(replacement, original);
        assert!(build("shift=100", true).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), replacement);
    }
    assert_eq!(dir.path().read_dir().unwrap().count(), 2);
}

#[test]
fn force_requires_an_output_command_and_path() {
    for command in ["check", "info", "build", "preview"] {
        let err = json(acl().args([command, "examples/jig.acl", "--force"])).unwrap_err();
        assert_eq!(err["code"], "command_failed");
    }
}

#[cfg(feature = "brep")]
#[test]
fn stl_precision_failure_keeps_the_model_inspectable() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("plate.acl");
    // Adjacent vertices of a 1 µm corner coincide at STL precision on this plate.
    let source = include_str!("../examples/pad.acl").replace(
        "rect(width, 12 mm)",
        "rect(5000 mm, 5000 mm, corner: 0.001 mm)",
    );
    fs::write(&input, source).unwrap();
    let info = json(acl().arg("info").arg(&input)).unwrap();
    assert_eq!(info["size_mm"][0], 5000.);
    let out = input.with_extension("stl");
    let err = json(acl().arg("build").arg(&input).arg("-o").arg(&out)).unwrap_err();
    assert_eq!(err["code"], "export_failed");
    assert!(!out.exists());

    let source = "acl 1 part \"Tangent\" {
        sketch plan on xy { shape=rect(30,30)-rect(26,26) } wall=extrude(plan,10)
        sketch pad on xy { post=circle(d:8,center:[9,0]) } post=extrude(pad,4)
    }";
    fs::write(&input, source).unwrap();
    let err = json(acl().arg("check").arg(&input).arg("--strict")).unwrap_err();
    assert_eq!(err["diagnostics"][0]["code"], "line_contact");
    assert_eq!(err["line"], 3);
    let err = json(acl().arg("build").arg(&input).arg("-o").arg(&out)).unwrap_err();
    let message = err["message"].as_str().unwrap();
    assert!(
        message.contains("near [13.000, 0.000, 2.000] mm"),
        "{message}"
    );
    fs::write(&out, b"previous export").unwrap();
    let err = json(
        acl()
            .arg("build")
            .arg(&input)
            .args(["--force", "-o"])
            .arg(&out),
    )
    .unwrap_err();
    assert_eq!(err["code"], "export_failed");
    assert_eq!(fs::read(&out).unwrap(), b"previous export");
}

#[cfg(feature = "brep")]
#[test]
fn strict_mode_stops_before_writing_a_design_with_warnings() {
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("gear.step");
    let err = json(
        acl()
            .args(["build", "examples/pinion.acl", "--strict", "-o"])
            .arg(&out),
    )
    .unwrap_err();
    assert_eq!(err["code"], "strict_warnings");
    let warning = &err["diagnostics"][0];
    assert_eq!(warning["code"], "gear_profile");
    assert_eq!(warning["severity"], "review");
    assert_eq!(warning["file"], "examples/pinion.acl");
    assert_eq!(err["warnings"][0], warning["message"].as_str().unwrap());
    assert!(!out.exists());

    let input = d.path().join("trim.part");
    fs::write(
        &input,
        r#"partdown 2 part "Trim" {
        param height: length = 4 in 3..6
        sketch p on xy { outline = rect(20,10) }
        body = extrude(p,height)
        sketch cap on yz { profile = rect(12,4,center:[0,6]) }
        trim = cut(cap,both:true,depth:40)
    }"#,
    )
    .unwrap();
    let report = json(acl().arg("check").arg(&input)).unwrap();
    assert_eq!(
        report["details"]["diagnostics"][0]["code"],
        "no_material_removed"
    );
    let err = json(
        acl()
            .arg("build")
            .arg(&input)
            .args(["--strict", "-o"])
            .arg(&out),
    )
    .unwrap_err();
    assert_eq!(err["code"], "strict_warnings");
    assert_eq!(err["line"], 6);
    assert!(!out.exists());
    let active = json(
        acl()
            .arg("check")
            .arg(&input)
            .args(["--strict", "--set", "height=5"]),
    )
    .unwrap();
    assert_eq!(active["size_mm"][2], 4.);
}

#[cfg(feature = "brep")]
#[test]
fn strict_mode_exports_a_checked_assembly_pose() {
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("carriage.step");
    let report = json(
        acl()
            .args([
                "build",
                "examples/slider/main.asm",
                "--strict",
                "--pose",
                "raised",
                "-o",
            ])
            .arg(&out),
    )
    .unwrap();
    assert_eq!(report["module"], "mechanics");
    assert_eq!(report["details"]["pose"], "raised");
    assert_eq!(report["verification"]["no_collisions"], "passed");
    let gap = &report["details"]["checks"][0];
    assert_eq!(gap["status"], "passed");
    assert_eq!(gap["file"], "main.asm");
    assert_eq!(gap["line"], 11);
    assert_eq!(gap["measured"], 21.);
    assert_eq!(report["solids"], 2);
    assert_eq!(report["size_mm"][2], 32.);
    assert!(out.exists());
}

#[cfg(feature = "brep")]
#[test]
fn offline_preview_renders_the_checked_pose_and_rejects_a_failed_edit() {
    let dir = tempfile::tempdir().unwrap();
    let render = |file: &str, args: &[&str]| {
        let out = dir.path().join("view.png");
        let report = json(
            acl()
                .args(["preview", file, "--strict"])
                .args(args)
                .arg("-o")
                .arg(&out),
        )
        .unwrap();
        let bytes = fs::read(&out).unwrap();
        fs::remove_file(&out).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(&bytes))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut pixels).unwrap();
        assert_eq!((frame.width, frame.height), (1024, 768));
        let (rgb, _) = pixels.as_chunks::<3>();
        assert!(rgb.iter().any(|pixel| *pixel != rgb[0]));
        (report, bytes)
    };
    let slider = "examples/slider/main.asm";
    let (raised, image) = render(slider, &["--pose", "raised"]);
    assert_eq!(raised["preview"]["pose"], "raised");
    assert_eq!(raised["details"]["checks"][0]["measured"], 21.);
    assert!(image == render(slider, &["--pose", "raised"]).1);
    assert!(image != render(slider, &[]).1);
    assert_eq!(
        render("examples/jig.acl", &["--set", "pitch=24"]).0["size_mm"][0],
        38.
    );
    #[cfg(feature = "electronics")]
    assert_eq!(
        render("examples/xiao/main.asm", &[]).0["verification"]["clearance"],
        "passed"
    );
    let plate = dir.path().join("plate.acl");
    let source = r#"acl 1 part "Plate" {
        param slot = 20 mm in 10..20 mm
        sketch plan on xy { outline = rect(60 mm, 30 mm) }
        body = extrude(plan, 4 mm)
        sketch mark on body.bottom { mark_slot = rect(slot, 5 mm) }
        pocket = cut(mark, depth: 0.5 mm)
    }"#;
    fs::write(&plate, source).unwrap();
    let plate = plate.to_str().unwrap();
    assert!(render(plate, &[]).1 == render(plate, &["--set", "slot=10"]).1);
    let (below, image) = render(plate, &["--view", "bottom"]);
    assert_eq!(below["preview"]["camera"], "bottom");
    assert!(image != render(plate, &["--view", "bottom", "--set", "slot=10"]).1);
    let out = dir.path().join("blocked.png");
    let err = json(
        acl()
            .args(["preview", plate, "--view", "rear", "-o"])
            .arg(&out),
    )
    .unwrap_err();
    assert_eq!(err["choices"][2], "back");
    let err = json(
        acl()
            .args([
                "preview",
                "examples/pcb-fit/main.acl",
                "--set",
                "lid_height=3.2",
                "-o",
            ])
            .arg(&out),
    )
    .unwrap_err();
    assert_eq!(err["check"]["status"], "failed");
    assert_eq!(err["check"]["limit"], 0.5);
    assert!(!out.exists());
}

#[cfg(feature = "brep")]
fn stdin_json(command: &mut Command, source: &[u8]) -> Result<Value, Value> {
    use std::io::{Seek, Write};
    use std::process::Stdio;
    let mut input = tempfile::tempfile().unwrap();
    input.write_all(source).unwrap();
    input.rewind().unwrap();
    json(command.stdin(Stdio::from(input)))
}

#[cfg(feature = "brep")]
#[test]
fn stdin_preview_matches_file_preview_for_self_contained_designs() {
    let dir = tempfile::tempdir().unwrap();
    let from_file = dir.path().join("file.png");
    let from_stdin = dir.path().join("stdin.png");
    let compare = |file: &str, setting: &str| {
        let mut file_report = json(
            acl()
                .args([
                    "preview", file, "--view", "top", "--set", setting, "--strict", "-o",
                ])
                .arg(&from_file),
        )
        .unwrap();
        let mut stdin_report = stdin_json(
            acl()
                .args([
                    "preview", "-", "--view", "top", "--set", setting, "--strict", "-o",
                ])
                .arg(&from_stdin),
            &fs::read(file).unwrap(),
        )
        .unwrap();
        file_report.as_object_mut().unwrap().remove("output");
        stdin_report.as_object_mut().unwrap().remove("output");
        assert_eq!(stdin_report, file_report);
        assert_eq!(
            fs::read(&from_stdin).unwrap(),
            fs::read(&from_file).unwrap()
        );
        fs::remove_file(&from_file).unwrap();
        fs::remove_file(&from_stdin).unwrap();
        stdin_report
    };
    let jig = compare("examples/jig.acl", "pitch=24");
    assert_eq!(jig["size_mm"][0], 38.);
    assert_eq!(jig["preview"]["camera"], "top");
    assert_eq!(jig["verification"]["geometry"], "passed");
    #[cfg(feature = "electronics")]
    {
        let board = compare("examples/xiao/carrier.acl", "shift=4");
        assert_eq!(board["verification"]["layout"], "passed");
        assert_eq!(board["verification"]["electrical"], "passed");
    }
}

#[cfg(feature = "brep")]
#[test]
fn stdin_preview_rejects_failed_checks_and_invalid_source_before_output() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("blocked.png");
    let err = stdin_json(
        acl().args(["preview", "-", "--strict", "-o"]).arg(&out),
        include_bytes!("../examples/pinion.acl"),
    )
    .unwrap_err();
    assert_eq!(err["code"], "strict_warnings");
    assert_eq!(err["file"], "<stdin>");
    assert_eq!(err["diagnostics"][0]["file"], "<stdin>");
    assert_eq!(err["diagnostics"][0]["code"], "gear_profile");
    assert!(!out.exists());

    let checked = include_str!("../examples/jig.acl").replace("\n}", "\n  check pitch >= 30 mm\n}");
    let err = stdin_json(
        acl()
            .args(["preview", "-", "--strict", "--set", "pitch=24", "-o"])
            .arg(&out),
        checked.as_bytes(),
    )
    .unwrap_err();
    assert_eq!(err["code"], "check_failed");
    assert_eq!(err["file"], "<stdin>");
    assert_eq!(err["check"]["status"], "failed");
    assert!(!out.exists());

    let err = stdin_json(
        acl().args(["preview", "-", "-o"]).arg(&out),
        b"acl 1 part \"Bad\" { @ }",
    )
    .unwrap_err();
    assert_eq!(err["code"], "invalid_design");
    assert_eq!(err["file"], "<stdin>");
    assert_eq!(err["line"], 1);
    assert!(err["column"].as_u64().unwrap() > 1);
    assert!(!out.exists());

    let oversized = vec![b' '; 1024 * 1024 + 1];
    let err = stdin_json(acl().args(["preview", "-", "-o"]).arg(&out), &oversized).unwrap_err();
    assert_eq!(err["file"], "<stdin>");
    assert_eq!(err["message"], "source exceeds 1 MiB");
    assert!(!out.exists());
    let err = stdin_json(acl().args(["preview", "-", "-o"]).arg(&out), &[0xff]).unwrap_err();
    assert_eq!(err["file"], "<stdin>");
    assert_eq!(err["code"], "command_failed");
    assert!(err["message"].as_str().unwrap().contains("UTF-8"));
    assert!(!out.exists());
}

#[cfg(feature = "brep")]
#[test]
fn stdin_preview_never_uses_the_working_directory_as_a_project() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("body.acl"),
        include_bytes!("../examples/jig.acl"),
    )
    .unwrap();
    let out = dir.path().join("blocked.png");
    let source = r#"acl 1 part "Imported" { use item = part("body.acl") body = import(item) }"#;
    let err = stdin_json(
        acl()
            .current_dir(dir.path())
            .args(["preview", "-", "-o"])
            .arg(&out),
        source.as_bytes(),
    )
    .unwrap_err();
    assert_eq!(err["code"], "import_failed");
    assert_eq!(err["file"], "<stdin>");
    assert_eq!(err["message"], "a sibling import requires a file");
    assert!(!out.exists());

    // Existing stock files are forbidden too, rather than read from the working directory.
    fs::write(dir.path().join("stock.step"), "not a solid").unwrap();
    let stock = r#"acl 1 part "Stock" { body = import("stock.step") }"#;
    let err = stdin_json(
        acl()
            .current_dir(dir.path())
            .args(["preview", "-", "-o"])
            .arg(&out),
        stock.as_bytes(),
    )
    .unwrap_err();
    assert_eq!(err["code"], "import_failed");
    assert_eq!(err["file"], "<stdin>");
    assert_eq!(err["message"], "a sibling import requires a file");
    assert!(!out.exists());

    let err = stdin_json(
        acl()
            .current_dir(dir.path())
            .args(["preview", "-", "-o"])
            .arg(&out),
        include_bytes!("../examples/slider/main.asm"),
    )
    .unwrap_err();
    assert_eq!(err["file"], "<stdin>");
    assert!(
        err["message"]
            .as_str()
            .unwrap()
            .contains("Use a file for a project")
    );
    assert!(!out.exists());

    let err = stdin_json(
        acl()
            .args(["preview", "-", "--pose", "raised", "-o"])
            .arg(&out),
        include_bytes!("../examples/slider/main.asm"),
    )
    .unwrap_err();
    assert_eq!(err["message"], "pose requires a project file");
    assert!(!out.exists());

    let err = stdin_json(acl().args(["preview", "-"]), b"").unwrap_err();
    assert_eq!(err["message"], "preview requires -o VIEW.png");
}

#[cfg(feature = "brep")]
#[test]
fn preview_uses_repeatable_physical_framing() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("jig.png");
    let render = |pitch: &str, args: &[&str]| {
        let report = json(
            acl()
                .args([
                    "preview",
                    "examples/jig.acl",
                    "--view",
                    "top",
                    "--set",
                    pitch,
                ])
                .args(args)
                .arg("-o")
                .arg(&output),
        )
        .unwrap();
        let mut reader =
            png::Decoder::new(std::io::BufReader::new(fs::File::open(&output).unwrap()))
                .read_info()
                .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut pixels).unwrap();
        assert_eq!((frame.width, frame.height), (1024, 768));
        let (rgb, _) = pixels.as_chunks::<3>();
        let background = [246u8, 248, 251];
        let mut left = 1024;
        let mut right = 0;
        for (i, pixel) in rgb.iter().enumerate() {
            if pixel
                .iter()
                .zip(background)
                .any(|(&v, b)| v.abs_diff(b) > 20)
            {
                left = left.min(i % 1024);
                right = right.max(i % 1024);
            }
        }
        assert!(left <= right);
        fs::remove_file(&output).unwrap();
        (report, (left, right))
    };

    let width = |(left, right): (usize, usize)| right - left + 1;
    let (auto_report30, auto30) = render("pitch=30", &[]);
    let (auto_report24, auto24) = render("pitch=24", &[]);
    assert!(width(auto30).abs_diff(width(auto24)) <= 2);
    for (report, span) in [(auto_report30, auto30), (auto_report24, auto24)] {
        let px = report["preview"]["mm_per_pixel"].as_f64().unwrap();
        assert!((report["size_mm"][0].as_f64().unwrap() / px - width(span) as f64).abs() < 2.);
        assert_eq!(report["preview"]["clipped"], false);
    }

    let args = ["--mm-per-pixel", "0.06", "--center-mm", "0,0"];
    let (jig30, fixed30) = render("pitch=30", &args);
    let (jig24, fixed24) = render("pitch=24", &args);
    assert_eq!(jig30["size_mm"][0], 44.);
    assert_eq!(jig24["size_mm"][0], 38.);
    assert!(width(fixed30).abs_diff(733) <= 2);
    assert!(width(fixed24).abs_diff(633) <= 2);
    let projection = &jig30["preview"];
    assert_eq!(projection, &jig24["preview"]);
    assert_eq!(projection["camera"], "top");
    assert_eq!(projection["center_mm"], serde_json::json!([0., 0.]));
    assert!((projection["mm_per_pixel"].as_f64().unwrap() - 0.06).abs() < 1e-12);
    assert!((projection["viewport_bounds_mm"][0][0].as_f64().unwrap() + 30.72).abs() < 1e-9);
    assert!((projection["viewport_bounds_mm"][1][1].as_f64().unwrap() - 23.04).abs() < 1e-9);
    assert_eq!(projection["clipped"], false);

    let (shifted, shifted_span) = render(
        "pitch=30",
        &["--mm-per-pixel", "0.06", "--center-mm", "6,0"],
    );
    assert!((fixed30.0 - shifted_span.0).abs_diff(100) <= 1);
    assert_eq!(shifted["preview"]["clipped"], false);
    let (partial, _) = render(
        "pitch=30",
        &["--mm-per-pixel", "0.06", "--center-mm", "20,0"],
    );
    assert_eq!(partial["preview"]["clipped"], true);
    let (zoomed, _) = render(
        "pitch=30",
        &["--mm-per-pixel", "0.0001", "--center-mm", "0,0"],
    );
    assert_eq!(zoomed["preview"]["clipped"], true);

    let outside = json(
        acl()
            .args([
                "preview",
                "examples/jig.acl",
                "--view",
                "top",
                "--mm-per-pixel",
                "0.06",
                "--center-mm",
                "100,0",
            ])
            .arg("-o")
            .arg(&output),
    )
    .unwrap_err();
    assert!(
        outside["message"]
            .as_str()
            .unwrap()
            .contains("outside the requested viewport")
    );
    assert!(!output.exists());

    for args in [
        &["--mm-per-pixel", "0"][..],
        &["--mm-per-pixel", "-1"],
        &["--mm-per-pixel", "NaN"],
        &["--mm-per-pixel", "inf"],
        &["--mm-per-pixel", "1e-320"],
        &["--mm-per-pixel", "1e308"],
        &["--center-mm", "1"],
        &["--center-mm", "NaN,0"],
        &["--center-mm", "1e300,0"],
    ] {
        let err = json(
            acl()
                .args(["preview", "examples/jig.acl", "--view", "top"])
                .args(args)
                .arg("-o")
                .arg(&output),
        )
        .unwrap_err();
        assert!(
            err["message"].as_str().unwrap().contains("preview")
                || err["message"].as_str().unwrap().contains("--"),
            "{err}"
        );
        assert!(!output.exists());
    }
}

#[cfg(feature = "brep")]
#[test]
fn failed_face_selection_reports_live_choices_and_blocks_export() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("plate.acl");
    let output = dir.path().join("plate.step");
    let plate = guide_example("mechanics");
    fs::write(&input, plate.replace("body.top", "body.roof")).unwrap();
    let err = json(acl().arg("build").arg(&input).arg("-o").arg(&output)).unwrap_err();
    assert!(!output.exists());
    assert_eq!(err["code"], "invalid_selection");
    let choices = err["choices"].as_array().unwrap();
    assert!(choices.iter().any(|x| x == "body.top"));
    assert!(!choices.iter().any(|x| x == "body.roof"));
    assert_eq!(err["line"], 5);
}

#[cfg(feature = "brep")]
#[test]
fn diagnostic_uses_the_actual_import_filename_including_line_one() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["main.asm", "body.acl"] {
        fs::copy(format!("examples/slider/{name}"), dir.path().join(name)).unwrap();
    }
    let check = || json(acl().current_dir(dir.path()).args(["check", "main.asm"])).unwrap_err();
    let missing = check();
    assert_eq!(missing["code"], "import_failed");
    assert_eq!(missing["file"], "main.asm");
    assert_eq!(missing["line"], 5);
    let file = dir.path().join("shuttle.part.txt");
    let part = include_str!("../examples/slider/shuttle.part");
    fs::write(&file, part.replace("on body.top", "on body.roof")).unwrap();
    let face = check();
    assert_eq!(face["code"], "invalid_selection");
    assert_eq!(face["file"], "shuttle.part.txt");
    assert_eq!(face["line"], 10);
    assert_eq!(face["import_chain"], serde_json::json!(["main.asm"]));
    fs::write(&file, format!("@{part}")).unwrap();
    let first = check();
    assert_eq!(first["file"], "shuttle.part.txt");
    assert_eq!(first["line"], 1);
    assert_eq!(first["column"], 1);
}

#[cfg(all(feature = "brep", feature = "electronics"))]
#[test]
fn nested_board_errors_identify_the_statement_and_its_importers() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["access.asm", "plug.acl", "tray.acl"] {
        fs::copy(format!("examples/xiao/{name}"), dir.path().join(name)).unwrap();
    }
    let board = include_str!("../examples/xiao/carrier.acl");
    for (source, code, line, column) in [
        (
            board.replace(
                "role: power_in, voltage: 3.3 V",
                "role: power_in, voltage: 5 V",
            ),
            "electrical",
            38,
            3,
        ),
        (
            board.replace("size: [10, 4.5]", "size: [10, -4.5]"),
            "invalid_design",
            26,
            5,
        ),
    ] {
        fs::write(dir.path().join("carrier.acl"), source).unwrap();
        let err =
            json(
                acl()
                    .current_dir(dir.path())
                    .args(["build", "access.asm", "-o", "blocked.step"]),
            )
            .unwrap_err();
        assert!(!dir.path().join("blocked.step").exists());
        assert_eq!(err["code"], code);
        if code == "electrical" {
            assert_eq!(err["check"]["kind"], "electrical");
            assert_eq!(err["check"]["status"], "failed");
            assert_eq!(err["check"]["instance"], "plug.pcb");
        }
        assert_eq!(err["file"], "carrier.acl");
        assert_eq!(err["line"], line);
        assert_eq!(err["column"], column);
        assert_eq!(
            err["import_chain"],
            serde_json::json!(["access.asm", "plug.acl"])
        );
    }
}
