#![cfg(feature = "brep")]
use ardor_cad::{Model, Overrides, compile, compile_file};
use serde_json::json;
use std::fs;

fn part(body: &str) -> Model {
    compile(
        &format!("acl 1 module mechanics part \"Test\" {{ {body} }}"),
        &Overrides::new(),
    )
    .unwrap()
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}")
}

#[test]
fn through_cut_crosses_both_sides_of_internal_plane() {
    let m = part(
        "sketch s on xy { p=rect(20 mm,10 mm) } body=extrude(s,8 mm)
        sketch window on xy(3 mm) { opening=rect(2 mm,4 mm) } cutout=cut(window)",
    );
    close(m.solid.volume_mm3(), (200. - 8.) * 8.);
}

#[test]
fn blind_cut_can_begin_above_its_sketch() {
    let m = part(
        "sketch s on xy { p=rect(20 mm,10 mm) } body=extrude(s,8 mm)
        sketch window on xy { opening=rect(2 mm,4 mm) } cutout=cut(window,from:-2 mm,depth:2 mm)",
    );
    close(m.solid.volume_mm3(), 200. * 8. - 8. * 2.);
}

#[test]
fn partial_revolution_uses_the_sketch_normal() {
    // A quarter-turn from positive sketch X about sketch Y occupies -Y
    // in world coordinates when the sketch lies on XZ.
    let m = part(
        "sketch s on xz { p=rect(2 mm,4 mm,center:[5 mm,2 mm]) }
        rim=revolve(s,axis:y,angle:90 deg)
        frame front=place(rim.front,at:[0,0])",
    );
    close(m.details.frames["front"].origin_mm[1], -6.);
    close(m.solid.volume_mm3(), 20. * std::f64::consts::PI);
}

#[test]
fn spring_rebuilds_from_parameters_and_rechecks_constraints() {
    let s = include_str!("../examples/spring.acl");
    let model = |n| compile(s, &Overrides::from([("mid_pitch".into(), n)])).unwrap();
    let (a, b) = (model(4.), model(6.));
    assert!((b.solid.size_mm()[2] - a.solid.size_mm()[2] - 3.).abs() < 0.001);
    assert_eq!(a.details.checks[0]["passed"], true);
    assert!(compile(&s.replace("wire + 0.4", "wire + 1.1"), &Overrides::new()).is_err());
}

#[test]
fn variable_dimensions_and_units_propagate_across_files() {
    let d = tempfile::tempdir().unwrap();
    let src = r#"acl 1 part "Square" {
        param edge = 2 cm in 1..4 cm
        let diagonal = sqrt(edge*edge + edge*edge)
        sketch s on xy { q = rect(edge,edge) }
        pad=extrude(s,1 mm)
    }"#;
    fs::write(d.path().join("tile.acl"), src).unwrap();
    let path = d.path().join("test.acl");
    let main = r#"acl 1 part "Holder" {
        use stock=part("tile.acl")
        use tile=part("tile.acl",edge:3 cm)
        let border=formula(x,is:rect(x,x))
        sketch plan on xy { square=border(tile.diagonal) }
        body=extrude(plan,3 mm)
    }"#;
    fs::write(&path, main).unwrap();
    let m = compile_file(&path, &Overrides::new(), None).unwrap();
    close(m.solid.volume_mm3(), 5400.);
    fs::write(
        &path,
        main.replace("part(\"tile.acl\",edge:3 cm)", "assembly(\"tile.acl\")"),
    )
    .unwrap();
    let err = compile_file(&path, &Overrides::new(), None).unwrap_err();
    assert_eq!(err.code, ardor_cad::ErrorCode::ImportFailed);
    for invalid in ["3 mm", "3 deg", "5 cm"] {
        fs::write(&path, main.replace("3 cm", invalid)).unwrap();
        assert!(compile_file(&path, &Overrides::new(), None).is_err());
    }
}

#[test]
fn native_step_import_is_local_and_checked() {
    let d = tempfile::tempdir().unwrap();
    let pad = compile(include_str!("../examples/pad.acl"), &Overrides::new()).unwrap();
    let path = d.path().join("main.acl");
    let step = d.path().join("blank.step");
    fs::write(&step, pad.step().unwrap()).unwrap();
    fs::write(
        &path,
        r#"acl 1 part "Rework" { base=import("blank.step")
        drill=hole(base.top,at:[0,0],d:4 mm) }"#,
    )
    .unwrap();
    let m = compile_file(&path, &Overrides::new(), None).unwrap();
    close(
        m.solid.volume_mm3(),
        pad.solid.volume_mm3() - 16. * std::f64::consts::PI,
    );
    let files = [
        (
            "stock.asm".into(),
            r#"acl 1 assembly "Stock" { use item = part("main.acl") }"#.into(),
        ),
        ("main.acl".into(), fs::read_to_string(&path).unwrap()),
        ("blank.step".into(), fs::read_to_string(&step).unwrap()),
    ];
    let stock = ardor_cad::mechanics::AssemblySession::from_sources(
        "stock.asm",
        files.into(),
        &Overrides::new(),
        None,
    )
    .unwrap();
    close(stock.state().volume_mm3, m.solid.volume_mm3());
    fs::write(step, "not a solid").unwrap();
    assert!(compile_file(&path, &Overrides::new(), None).is_err());
}

#[test]
fn reversed_joint_declaration_order_does_not_change_the_pose() {
    let d = tempfile::tempdir().unwrap();
    fs::write(
        d.path().join("link.acl"),
        r#"acl 1 part "Link" {
        sketch s on xy { p=rect(8 mm,4 mm) }
        link=extrude(s,2 mm)
        frame pin=place(origin:[0,0,0],z:[0,0,1])
        frame tip=place(origin:[3 mm,0,0],z:[0,0,1])
    }"#,
    )
    .unwrap();
    let path = d.path().join("mechanism.acl");
    let src = r#"acl 1 assembly "Mechanism" {
        use link=part("link.acl", copies:2)
        joint second=revolute(link[0].tip,link[1].pin,same_way:true,follows:first,ratio:-1)
        joint first=revolute(world,link[0].pin,same_way:true,limit:-90..90 deg)
        pose folded=[first:90 deg]
    }"#;
    fs::write(&path, src).unwrap();
    let folded = || compile_file(&path, &Overrides::new(), Some("folded"));
    let m = folded().unwrap();
    let tip = m.details.frames["link[1].tip"].origin_mm;
    close(tip[0], 3.);
    close(tip[1], 3.);
    for invalid in [
        "first:91 deg",
        "first:4 mm",
        "second:1 deg",
        "first:10 deg,first:2 deg",
        "nonexistent:0 deg",
    ] {
        fs::write(&path, src.replace("first:90 deg", invalid)).unwrap();
        assert!(folded().is_err(), "{invalid}");
    }
    let lift = src
        .replace("second=revolute", "second=prismatic")
        .replace("ratio:-1", "per_turn:12 mm");
    fs::write(&path, &lift).unwrap();
    close(
        folded().unwrap().details.frames["link[1].pin"].origin_mm[2],
        3.,
    );
    let turn = src
        .replace("first=revolute", "first=prismatic")
        .replace("limit:-90..90 deg", "at:2 mm")
        .replace("first:90 deg", "first:6 mm")
        .replace("ratio:-1", "at:10 deg,ratio:20 deg/mm");
    fs::write(&path, &turn).unwrap();
    let tip = folded().unwrap().details.frames["link[1].tip"].origin_mm;
    close(tip[0], 3.);
    close(tip[1], 3.);
    close(tip[2], 6.);
    let implicit = turn.replace("20 deg/mm", "20");
    fs::write(&path, implicit.replace("acl 1", "partdown 2")).unwrap();
    assert_eq!(
        folded().unwrap().details.frames["link[1].tip"].origin_mm,
        tip
    );
    for invalid in [
        turn.replace("deg/mm", "mm/deg"),
        implicit.replace("acl 1", "partdown 3"),
        implicit,
        lift.replace("per_turn:12 mm", "per_turn:12 mm,ratio:1"),
    ] {
        fs::write(&path, invalid).unwrap();
        assert!(folded().is_err());
    }

    let bad_leader = |leader: &str, line| {
        let source = src.replace("limit:-90..90 deg", &format!("follows:{leader}"));
        fs::write(&path, source).unwrap();
        let err = folded().unwrap_err();
        assert_eq!(err.code, ardor_cad::ErrorCode::InvalidDesign);
        assert_eq!(err.file.as_ref(), Some(&path));
        assert_eq!((err.line, err.column), (line, 9));
        let check = err.check.unwrap();
        assert_eq!(check["kind"], "follows");
        assert_eq!(check["status"], "failed");
        *check
    };
    let missing = bad_leader("frist", 4);
    assert_eq!(missing["reason"], "missing_leader");
    assert_eq!(missing["joint"], "first");
    assert_eq!(missing["leader"], "frist");

    let joint =
        |name: &str, line: usize| json!({"name":name, "file":path, "line":line, "column":9});
    let first = joint("first", 4);
    let second = joint("second", 3);
    let direct = bad_leader("first", 4);
    assert_eq!(direct["reason"], "cycle");
    assert_eq!(direct["chain"], json!([first, first]));
    assert_eq!(
        bad_leader("second", 3)["chain"],
        json!([second, first, second])
    );

    // second depends on this cycle, but only first, third and fourth form it.
    let nested = src.replace("copies:2", "copies:4").replace(
        "limit:-90..90 deg)",
        "follows:third)
        joint third=revolute(world,link[2].pin,follows:fourth)
        joint fourth=revolute(world,link[3].pin,follows:first)",
    );
    fs::write(&path, nested).unwrap();
    let root = d.path().join("root.asm");
    fs::write(
        &root,
        r#"acl 1 assembly "Root" { use inner=assembly("mechanism.acl") }"#,
    )
    .unwrap();
    let err = compile_file(&root, &Overrides::new(), None).unwrap_err();
    assert_eq!(err.import_chain, [root]);
    assert_eq!(err.file.as_ref(), Some(&path));
    assert_eq!((err.line, err.column), (4, 9));
    assert!(err.message.contains("first → third → fourth → first"));
    assert_eq!(
        err.check.unwrap()["chain"],
        json!([first, joint("third", 5), joint("fourth", 6), first])
    );
}

#[test]
fn diagnostic_refers_to_the_original_source() {
    let src = "acl 1\nmodule mechanics\npart \"Escaped partdown 3\" {\n// a comment\n sketch s on xy { x=rect(3 mm,3 mm) }\n pad=extrude(s,4 deg)\n}";
    let e = compile(src, &Overrides::new()).unwrap_err();
    assert_eq!((e.line, e.column), (6, 2));
    assert!(e.message.contains("incompatible units"));
}
#[test]
fn advanced_profiles_reject_unknown_options_and_unbounded_expansions() {
    let s = r#"acl 1 part "Errors" {
        let f=formula(x,is:rect(x,x))
        sketch s on xy { p=f(2 mm) }
        body=extrude(s,4 mm)
        frame seat=place(origin:[0,0,0],z:[0,0,1])
    }"#;
    for bad in [
        "f(1 mm,2 mm)",
        "rect(1 mm,1 mm,corner:-1 mm)",
        "circle(d:2 mm,r:1 mm)",
        "repeat(rect(1,1),at:grid(count:[1024,1024],step:[2,2]))",
    ] {
        assert!(
            compile(&s.replace("f(2 mm)", bad), &Overrides::new()).is_err(),
            "{bad}"
        );
    }
    assert!(compile(&s.replace("rect(x,x)", "f(x)"), &Overrides::new()).is_err());
    let unknown = s.replace("f(2 mm)", "circle(r:3 mm,debug:true)");
    let err = compile(&unknown, &Overrides::new()).unwrap_err();
    assert_eq!(err.choices, ["center", "d", "r"]);
}

#[test]
fn scalar_errors_cannot_turn_into_geometry() {
    for expr in ["missing", "2 mm + 1 deg", "sqrt(-1)", "4 mm / 0"] {
        let src = format!(
            r#"acl 1 part "Broken" {{ let wrong={expr}
            sketch s on xz {{ p=rect(10 mm,8 mm) }} body=extrude(s,2 mm) }}"#
        );
        assert!(compile(&src, &Overrides::new()).is_err(), "{expr}");
    }
}
