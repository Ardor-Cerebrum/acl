use serde_json::Value;
use std::process::Command;

fn schema(module: &str, operation: Option<&str>) -> Value {
    let mut command = Command::new(env!("CARGO_BIN_EXE_acl"));
    command.args(["schema", module, "--json"]);
    if let Some(name) = operation {
        command.args(["--operation", name]);
    }
    let result = command.output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(result.stderr.is_empty());
    serde_json::from_slice(&result.stdout).unwrap()
}

fn named_args(signature: &Value) -> Vec<&str> {
    signature["named"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg["name"].as_str().unwrap())
        .collect()
}

#[test]
fn operation_schema_is_versioned_and_matches_linked_modules() {
    let modules = Command::new(env!("CARGO_BIN_EXE_acl"))
        .args(["modules", "--json"])
        .output()
        .unwrap();
    let data: Value = serde_json::from_slice(&modules.stdout).unwrap();
    assert_eq!(data["modules"], serde_json::json!(ardor_cad::MODULES));
    for info in ardor_cad::MODULES {
        let report = schema(info.name, None);
        assert_eq!(report["ok"], true);
        assert_eq!(report["schema_version"], 1);
        assert_eq!(report["dialect"], "acl 1");
        assert_eq!(report["module"], info.name);
        assert_eq!(report["capabilities"], serde_json::json!(info.operations));
        assert_eq!(report["checks"], serde_json::json!(info.checks));
        let api = serde_json::to_value(info.operation_schema(None).unwrap()).unwrap();
        assert_eq!(report["operations"], api["operations"]);
        let signatures = report["operations"].as_array().unwrap();
        assert!(!signatures.is_empty());
        let mut variants = std::collections::BTreeSet::new();
        for sig in signatures {
            let name = sig["operation"].as_str().unwrap();
            assert!(variants.insert((name, sig["variant"].as_str().unwrap())));
            assert!(sig["min_positional"].as_u64() <= sig["max_positional"].as_u64());
            assert!(!sig["context"].as_str().unwrap().is_empty());
            assert!(!sig["example"].as_str().unwrap().is_empty());
            let mut args = std::collections::BTreeSet::new();
            for arg in sig["named"].as_array().unwrap() {
                assert!(args.insert(arg["name"].as_str().unwrap()));
                assert!(arg["type"].is_string());
                if arg["required"] == true {
                    assert!(arg["default"].is_null());
                }
            }
        }
        let (typo, expected) = if info.name == "mechanics" {
            ("slto", "slot")
        } else {
            ("conect", "connect")
        };
        let output = Command::new(env!("CARGO_BIN_EXE_acl"))
            .args(["schema", info.name, "--operation", typo, "--json"])
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["error"]["code"], "invalid_selection");
        assert_eq!(error["error"]["choices"][0], expected);
    }
    for (name, enabled) in [
        ("mechanics", cfg!(feature = "brep")),
        ("electronics", cfg!(feature = "electronics")),
    ] {
        if !enabled {
            let result = Command::new(env!("CARGO_BIN_EXE_acl"))
                .args(["schema", name, "--json"])
                .output()
                .unwrap();
            assert!(!result.status.success());
            let data: Value = serde_json::from_slice(&result.stderr).unwrap();
            assert_eq!(data["error"]["code"], "unavailable_capability");
        }
    }
}

#[cfg(feature = "brep")]
fn mechanical_example(operation: &str, variant: &str) -> String {
    schema("mechanics", Some(operation))["operations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|sig| sig["variant"] == variant)
        .unwrap()["example"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[cfg(feature = "brep")]
#[test]
fn schema_examples_compose_checked_mechanical_models() {
    let rect = mechanical_example("rect", "profile");
    let extrude = mechanical_example("extrude", "solid");
    let text = mechanical_example("text", "profile");
    let cut = mechanical_example("cut", "linear");
    let hole = mechanical_example("hole", "drill");
    let design = format!(
        "acl 1 module mechanics part \"Label plate\" {{ sketch plan on xy {{ {rect} }} {extrude} sketch label on body.top {{ {text} }} {cut} }}"
    );
    let result = ardor_cad::compile_design(&design, &Default::default()).unwrap();
    let report = result.inspect().report();
    assert_eq!(report["size_mm"][0], 40.);
    assert_eq!(report["size_mm"][2], 4.);
    let perforated =
        format!("acl 1 part \"Jig\" {{ sketch plan on xy {{ {rect} }} {extrude} {hole} }}");
    let report = ardor_cad::compile_design(&perforated, &Default::default())
        .unwrap()
        .inspect()
        .report();
    assert_eq!(report["holes"], 2);
    // The metadata is executable documentation: use the actual examples from
    // the published schema, and compare unknown-argument choices against it.
    let invalid = design.replace("align: center", "color: blue");
    let error = ardor_cad::compile_design(&invalid, &Default::default()).unwrap_err();
    let metadata = schema("mechanics", Some("text"));
    let text_sig = &metadata["operations"][0];
    assert_eq!(error.choices, named_args(text_sig));
    assert_eq!(text_sig["named"][0]["default"], "bold");
    assert_eq!(text_sig["named"][1]["required"], true);
    assert_eq!(
        text_sig["named"][3]["choices"],
        serde_json::json!(["left", "center", "right"])
    );
    let cut_sigs = schema("mechanics", Some("cut"));
    assert!(cut_sigs["operations"].as_array().unwrap().len() > 1);
}

#[cfg(feature = "brep")]
#[test]
fn assembly_schema_matches_clearance_and_joint_diagnostics() {
    let dir = tempfile::tempdir().unwrap();
    let original = std::fs::read_to_string("examples/slider/main.asm").unwrap();
    let check = mechanical_example("clearance", "check");
    let source = original
        .lines()
        .map(|line| {
            if line.trim_start().starts_with("check clearance") {
                check.as_str()
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(dir.path().join("main.asm"), source).unwrap();
    for name in ["body.acl", "shuttle.part"] {
        std::fs::copy(format!("examples/slider/{name}"), dir.path().join(name)).unwrap();
    }
    let result = Command::new(env!("CARGO_BIN_EXE_acl"))
        .arg("check")
        .arg(dir.path().join("main.asm"))
        .args(["--strict", "--pose", "raised", "--json"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let file = dir.path().join("joint.asm");
    let metadata = schema("mechanics", None);
    for sig in metadata["operations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["variant"] == "joint")
    {
        let name = sig["operation"].as_str().unwrap();
        let args = named_args(sig);
        assert_eq!(args.contains(&"motor"), name == "revolute", "{name}");
        let source = format!(
            r#"acl 1 assembly "Joint" {{ use base = part("body.acl") joint test = {name}(world, base.origin, motro: base) }}"#
        );
        std::fs::write(&file, source).unwrap();
        let err = ardor_cad::compile_file(&file, &Default::default(), None).unwrap_err();
        assert_eq!(err.choices, args, "{name}");
    }
}

#[cfg(feature = "electronics")]
#[test]
fn schema_electronics_examples_and_argument_choices() {
    let example = |op: &str| {
        schema("electronics", Some(op))["operations"][0]["example"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let outline = example("rect");
    let mounts = example("holes");
    let package = example("package");
    let source =
        format!("acl 1 module electronics board \"Example\" {{ {outline} {mounts} {package} }}");
    let board = ardor_cad::compile_design(&source, &Default::default()).unwrap();
    assert_eq!(board.module().name, "electronics");
    let u1 = package.replace("role: nc", "role: passive");
    let u2 = u1
        .replace("component U1", "component U2")
        .replace("at: [0,0], size:", "at: [10 mm,0], size:");
    let connect = example("connect");
    let routed =
        format!("acl 1 module electronics board \"Routed\" {{ {outline} {u1} {u2} {connect} }}");
    let board = ardor_cad::compile_design(&routed, &Default::default()).unwrap();
    assert!(
        !board
            .export(ardor_cad::Format::KicadPcb)
            .unwrap()
            .is_empty()
    );
    let invalid = source.replace("min_track: 0.3 mm", "unsupported: 0.3 mm");
    let err = ardor_cad::compile_design(&invalid, &Default::default()).unwrap_err();
    let metadata = schema("electronics", Some("rect"));
    assert_eq!(err.choices, named_args(&metadata["operations"][0]));
    let pad = schema("electronics", Some("pad"));
    assert_eq!(pad["operations"][0]["named"][4]["unit"], "V");
    assert_eq!(
        schema("electronics", Some("connect"))["operations"][0]["max_positional"],
        1024
    );
}
