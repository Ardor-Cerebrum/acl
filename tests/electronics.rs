#![cfg(feature = "electronics")]

use ardor_cad::{Design, Diagnostic, Domain, Overrides, SourceHeader, compile_design};
use std::process::Command;

const PCB: &str = include_str!("../examples/xiao/carrier.acl");

fn invalid(source: &str) -> Diagnostic {
    compile_design(source, &Overrides::new()).unwrap_err()
}

#[test]
fn board_is_independent_and_has_a_typed_netlist() {
    let h = SourceHeader::parse(PCB).unwrap();
    assert_eq!(h.domain, Domain::Electronics);
    assert!(!h.assembly);
    let design = compile_design(PCB, &Overrides::new()).unwrap();
    let Design::Board(b) = &design else {
        panic!("expected a board")
    };
    let report = design.inspect().report();
    assert!(design.inspect().details().is_none());
    assert_eq!(report["board"], serde_json::to_value(b).unwrap());
    let j = &report["board"];
    assert_eq!(
        design.module().outputs.contains(&ardor_cad::Format::Step),
        cfg!(feature = "brep")
    );
    #[cfg(not(feature = "brep"))]
    {
        let err = design.export(ardor_cad::Format::Step).unwrap_err();
        assert_eq!(err.code, ardor_cad::ErrorCode::UnavailableCapability);
        assert_eq!(err.choices, ["kicad_pcb", "json"]);
    }
    assert_eq!(
        j["nets"]["SCL"]["pins"],
        serde_json::json!(["U1.SCL", "J1.SCL"])
    );
    let voltage = j["components"]["J1"]["pins"]["SDA"]["voltage_v"]
        .as_f64()
        .unwrap();
    assert!((voltage - 3.3).abs() < 1e-12);
    let pcb = b.kicad();
    assert_eq!(pcb.matches("(segment ").count(), 16);
    assert_eq!(pcb.matches(" np_thru_hole ").count(), 4);
    assert_eq!(pcb.matches(" thru_hole circle ").count(), 18);
    assert!(pcb.contains("(net 1 \"GND\")"));
    assert!(pcb.contains("(layer \"Edge.Cuts\")"));
    assert!(ardor_cad::compile(PCB, &Overrides::new()).is_err());
}

#[test]
fn wiring_and_rules_fail_at_the_broken_statement() {
    let cases = [
        (
            "role: power_in, voltage: 3.3 V",
            "role: power_in, voltage: 5 V",
            "voltage conflict",
        ),
        ("role: power_in", "role: power_out", "conflicting drivers"),
        ("role: power_out", "role: input", "requires a power_out"),
        ("3300 mV", "3.3 mm", "incompatible units"),
        ("J1.SDA, width", "J1.SCL, width", "already belongs"),
        ("U1.SDA, [", "U1.D0, [", "marked nc"),
        ("width: 0.25 mm", "width: 0.01 mm", "minimum"),
        ("let bore = 1 mm", "let bore = 2 mm", "annular ring"),
        ("SCL = pad(6", "SCL = pad(5", "duplicate pad"),
        ("[-21, -14]", "[-24, -14]", "edge clearance"),
        ("[-21, -14]", "[0, -13]", "mounting hole"),
        ("at: [0, -12.7]", "at: [0, 0]", "overlaps"),
        ("at: [shift, 7 mm]", "at: [shift, 9 mm]", "beyond the board"),
        ("layer: bottom", "layer: inner", "unknown copper layer"),
        (
            "[shift - 10.4 mm, -6]",
            "[7.62, 12.08]",
            "clearance between",
        ),
    ];
    for (from, to, message) in cases {
        let d = invalid(&PCB.replacen(from, to, 1));
        assert!(d.message.contains(message), "{from} -> {d}");
        assert!(d.line > 1, "missing location for {d}");
    }
    let loose = invalid(&PCB.replacen("role: nc", "role: input", 1));
    assert_eq!(loose.code, ardor_cad::ErrorCode::Electrical);
    assert_eq!(loose.line, 12);
    assert!(loose.message.contains("unconnected pin U1.D0"));
    let err = invalid(&PCB.replace("U1.SDA, [", "U1.SAD, ["));
    assert!(err.choices.contains(&"U1.SDA".to_owned()));
}

#[test]
fn a_failed_check_never_writes_a_board_and_sweep_suggests_a_replayable_point() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("carrier.acl");
    let output = temp.path().join("carrier.kicad_pcb");
    let source = PCB.replace("-4..4 mm", "-4..20 mm");
    std::fs::write(&input, &source).unwrap();
    let run = |cmd: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_acl"));
        c.arg(cmd).arg(&input).arg("--json");
        c
    };
    let result = run("sweep").output().unwrap();
    assert!(!result.status.success());
    let report: serde_json::Value = serde_json::from_slice(&result.stderr).unwrap();
    let error = &report["error"];
    assert_eq!(error["code"], "sweep_failed");
    assert_eq!(error["failed"], 1);
    let trial = error["trials"]
        .as_array()
        .unwrap()
        .iter()
        .find(|trial| trial["ok"] == false)
        .unwrap();
    assert_eq!(trial["error"]["code"], "layout");
    assert_eq!(trial["error"]["file"], input.to_str().unwrap());
    assert_eq!(trial["parameter"], "shift");
    assert_eq!(trial["value"], 20.0);
    let value = trial["verified_value"].as_f64().unwrap();
    assert!(value > 0. && value < 20.);
    let mut board = ardor_cad::DesignSession::open(&input, &Overrides::new(), None).unwrap();
    let shift = |x| Overrides::from([("shift".into(), x)]);
    let last = board.design().export(ardor_cad::Format::KicadPcb).unwrap();
    let err = board.set_parameters(&shift(20.)).unwrap_err();
    assert_eq!(err.code, ardor_cad::ErrorCode::Layout);
    assert_eq!(
        board.design().export(ardor_cad::Format::KicadPcb).unwrap(),
        last
    );
    board.set_parameters(&shift(value)).unwrap();
    assert_ne!(
        board.design().export(ardor_cad::Format::KicadPcb).unwrap(),
        last
    );
    assert!(
        run("check")
            .arg("--set")
            .arg(format!("shift={value}"))
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        !run("build")
            .args(["--set", "shift=20", "-o"])
            .arg(&output)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(!output.exists());
    assert_eq!(std::fs::read_to_string(&input).unwrap(), source);
}

#[cfg(feature = "brep")]
#[test]
fn enclosure_uses_the_board_port_and_exported_dimensions() {
    use ardor_cad::{Format, compile_file, mechanics::AssemblySession};
    use std::path::Path;
    let tray = Path::new("examples/xiao/tray.acl");
    let main = Path::new("examples/xiao/main.asm");
    let access = Path::new("examples/xiao/access.asm");
    let mut product = AssemblySession::open(main, &Overrides::new(), None).unwrap();
    let mut gauge = AssemblySession::open(access, &Overrides::new(), None).unwrap();
    let base = 56. * 42. * 14. - 52. * 38. * 12.5;
    let aperture = 11. * 5.5 - (4. - std::f64::consts::PI) * 0.8_f64.powi(2);
    for shift in [-4., 0., 4., -4.] {
        let vars = Overrides::from([("shift".into(), shift)]);
        let board = compile_design(PCB, &vars).unwrap();
        let output = board.prepare_export(ardor_cad::Format::Step).unwrap();
        let view = output.inspect().report();
        assert_eq!(view["module"], "electronics");
        assert_eq!(view["parameters"][0]["value"], shift);
        assert_eq!(view["size_mm"][0], 50.);
        assert!(output.encode().unwrap().starts_with(b"ISO-10303-21;"));
        let wall = compile_file(tray, &vars, None).unwrap();
        assert!((wall.solid.volume_mm3() - (base - 2. * aperture)).abs() < 1e-5);
        let m = compile_file(main, &vars, None).unwrap();
        assert_eq!(m.solid.solids(), 2);
        assert_eq!(m.details.checks[0]["measured"], 0.5);
        assert!(m.details.checks.iter().all(|c| c["passed"] == true));

        let fit = compile_file(access, &vars, None).unwrap();
        for (session, clean) in [(&mut product, &m), (&mut gauge, &fit)] {
            let state = session.set_parameters(&vars).unwrap();
            assert_eq!(state.details.checks, clean.details.checks);
            assert_eq!(state.size_mm, clean.solid.size_mm());
            assert_eq!(state.volume_mm3, clean.solid.volume_mm3());
            assert_eq!(session.step().unwrap(), clean.step().unwrap());
        }
        let pcb = &product.dependencies()["pcb"];
        assert!(pcb.same_definition(&product.dependencies()["tray"].dependencies()["pcb"]));
        assert!(
            gauge.dependencies()["plug"].dependencies()["pcb"]
                .same_definition(&gauge.dependencies()["tray"].dependencies()["pcb"])
        );
        let live = pcb.board().unwrap();
        assert_eq!(
            live.kicad().as_bytes(),
            board.export(Format::KicadPcb).unwrap()
        );
        assert_eq!(
            serde_json::to_value(live).unwrap(),
            board.inspect().report()["board"]
        );
        // The square gauge corner is 0.3 mm from both coordinates of the R0.8 arc centre.
        let expected = 0.8 - 0.3 * std::f64::consts::SQRT_2;
        let gap = fit.details.checks[0]["measured"].as_f64().unwrap();
        assert!((gap - expected).abs() < 1e-6);
    }
}
