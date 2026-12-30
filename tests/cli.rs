use serde_json::Value;
use std::fs;
use std::process::Command;

fn acl() -> Command {
    Command::new(env!("CARGO_BIN_EXE_acl"))
}

fn guide_example(module: &str) -> String {
    let r = acl().args(["guide", module, "--json"]).output().unwrap();
    assert!(r.status.success());
    let json: Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(json["module"], module);
    json["guide"]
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
    let list = acl().args(["modules", "--json"]).output().unwrap();
    assert!(list.status.success());
    let modules: Value = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(modules["modules"][0]["name"], "mechanics");
    assert_eq!(modules["modules"][0]["kinds"][0], "part");
    assert_eq!(
        modules["modules"][0]["kinds"].as_array().unwrap().len(),
        if cfg!(feature = "brep") { 2 } else { 1 }
    );
    for m in modules["modules"].as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        let example = guide_example(name);
        let header = ardor_cad::SourceHeader::parse(&example).unwrap();
        assert_eq!(serde_json::to_value(header.domain).unwrap(), name);
        ardor_cad::compile_design(&example, &Default::default()).unwrap();
    }
    let r = acl()
        .args(["info", "examples/jig.acl", "--set", "pitch=24", "--json"])
        .output()
        .unwrap();
    assert!(r.status.success());
    let report: Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(report["size_mm"][0], 38.);
    assert_eq!(report["holes"], 2);
}

#[test]
fn check_reports_errors_on_stderr() {
    let r = acl()
        .args(["check", "examples/washer.part", "--json", "--set", "bore=0"])
        .output()
        .unwrap();
    assert!(!r.status.success());
    assert!(r.stdout.is_empty());
    let report: Value = serde_json::from_slice(&r.stderr).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["error"]["line"], 4);
    assert_eq!(report["error"]["file"], "examples/washer.part");
}

#[test]
fn builds_do_not_clobber_existing_files_or_write_invalid_parts() {
    let dir = std::env::temp_dir().join(format!("acl-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    for ext in ["stl", "step"] {
        let path = dir.join(format!("example.{ext}"));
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
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[cfg(feature = "brep")]
#[test]
fn strict_mode_stops_before_writing_an_approximation() {
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("gear.step");
    let r = acl()
        .args(["build", "examples/pinion.acl", "--strict", "--json", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(!r.status.success());
    let err: Value = serde_json::from_slice(&r.stderr).unwrap();
    assert!(
        err["error"]["warnings"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
    );
    assert!(!out.exists());
}

#[cfg(feature = "brep")]
#[test]
fn strict_mode_exports_a_checked_assembly_pose() {
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("carriage.step");
    let r = acl()
        .args([
            "build",
            "examples/slider/main.asm",
            "--strict",
            "--json",
            "--pose",
            "raised",
            "-o",
        ])
        .arg(&out)
        .output()
        .unwrap();
    assert!(r.status.success(), "{:?}", r.stderr);
    let report: Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(report["module"], "mechanics");
    assert_eq!(report["details"]["pose"], "raised");
    assert_eq!(report["solids"], 2);
    assert_eq!(report["size_mm"][2], 32.);
    assert!(out.exists());
}

#[cfg(feature = "brep")]
#[test]
fn failed_face_selection_reports_live_choices_and_blocks_export() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("plate.acl");
    let output = dir.path().join("plate.step");
    let plate = guide_example("mechanics");
    fs::write(&input, plate.replace("body.top", "body.roof")).unwrap();
    let r = acl()
        .arg("build")
        .arg(&input)
        .args(["--json", "-o"])
        .arg(&output)
        .output()
        .unwrap();
    assert!(!r.status.success() && !output.exists());
    let response: Value = serde_json::from_slice(&r.stderr).unwrap();
    let choices = response["error"]["choices"].as_array().unwrap();
    assert!(choices.iter().any(|x| x == "body.top"));
    assert!(!choices.iter().any(|x| x == "body.roof"));
    assert_eq!(response["error"]["line"], 5);
}
