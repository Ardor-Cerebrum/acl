#![cfg(feature = "brep")]
use ardor_cad::{
    Domain, Overrides, SourceHeader, WarningCode, compile, compile_file, mechanics::AssemblySession,
};
use std::{f64::consts::PI, fs, path::Path};

const SLIDER: &str = "examples/slider/main.asm";
const BASE: &str = include_str!("../examples/slider/body.acl");

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-5, "{a} != {b}");
}

#[test]
fn modules_are_explicit_and_checked() {
    let hdr = SourceHeader::parse(BASE).unwrap();
    assert_eq!(hdr.domain, Domain::Mechanics);
    assert!(!hdr.assembly);
    for input in [
        "",
        "acl",
        "acl 1 module",
        "acl 1 module mechanics",
        "acl 1 module electronics part \"T\" {}",
        "partdown 3 module mechanics part \"T\" {}",
    ] {
        assert!(SourceHeader::parse(input).is_err(), "{input}");
    }
}

#[test]
fn hollow_tube_and_revolved_sleeve_have_equal_volume() {
    let s = r#"partdown 3 part "Sleeve" {
        sketch section on xz { wall = rect(2 mm, 12 mm, center: [5 mm, 6 mm]) }
        shell1 = revolve(section, axis: y)
    }"#;
    let m = compile(s, &Overrides::new()).unwrap();
    assert_eq!(m.solid.solids(), 1);
    close(m.solid.volume_mm3(), PI * (36. - 16.) * 12.);
    assert!(m.step().unwrap().contains("CYLINDRICAL_SURFACE"));
    assert!(m.stl().unwrap().len() > 84);
    let tube = r#"partdown 3 part "Tube" {
        t=tube(spline([[0,0,0],[0,0,4],[0,0,12]]), d:12,wall:2)
    }"#;
    let build = |s: &str| compile(s, &Overrides::new());
    close(
        build(tube).unwrap().solid.volume_mm3(),
        m.solid.volume_mm3(),
    );
    for arg in ["wall:0", "wall:6", "along:[[0,0,0],[0,0,4]]"] {
        assert!(build(&tube.replace("wall:2", arg)).is_err());
    }
    let bent = r#"partdown 3 part "Hose" {
        t=tube(along:spline([[0,0,0],[10,5,0],[20,0,0]]),d:2)
    }"#;
    close(build(bent).unwrap().solid.size_mm()[0], 21.2);
    assert!(build(&bent.replace("10,5", "0,0")).is_err());
}

#[test]
fn metadata_and_parameters_survive_general_features() {
    let m = compile(BASE, &Overrides::from([("width".into(), 70.)])).unwrap();
    assert_eq!(m.material.as_deref(), Some("Aluminium"));
    close(m.solid.size_mm()[0], 70.);
    assert_eq!(m.details.frames["origin"].origin_mm, [0.; 3]);
    let meta = &m.details.metadata;
    close(meta["material"]["density_g_mm3"].as_f64().unwrap(), 0.0027);
    assert_eq!(meta["routes"][0]["steps"].as_array().unwrap().len(), 2);
    for key in ["absent", "width"] {
        assert!(compile(BASE, &Overrides::from([(key.into(), 110.)])).is_err());
    }
}

#[test]
fn assembly_uses_dimensions_and_rechecks_named_poses() {
    let at = |pose| compile_file(Path::new(SLIDER), &Overrides::new(), pose);
    let rest = at(None).unwrap();
    assert!(rest.details.assembly);
    assert_eq!(rest.solid.solids(), 2);
    assert_eq!(rest.details.dependencies, ["body.acl", "shuttle.part"]);
    assert_eq!(rest.details.checks.len(), 2);
    assert!(rest.details.checks.iter().all(|c| c["passed"] == true));
    close(rest.solid.size_mm()[2], 12.);
    let raised = at(Some("raised")).unwrap();
    assert_eq!(raised.details.poses, ["raised"]);
    assert_eq!(raised.details.metadata["components"][0]["file"], "body.acl");
    assert_eq!(raised.details.metadata["joints"][1]["travel_mm"], 20.);
    close(raised.details.frames["slider.origin"].origin_mm[2], 27.);
    close(raised.solid.size_mm()[2], 32.);
    close(raised.solid.volume_mm3(), rest.solid.volume_mm3());
    assert_ne!(rest.step().unwrap(), raised.step().unwrap());
    assert_eq!(at(Some("nowhere")).unwrap_err().choices, ["raised"]);
    let files = [
        ("main.asm.txt".into(), fs::read_to_string(SLIDER).unwrap()),
        ("body.acl".into(), BASE.into()),
        (
            "shuttle.part.txt".into(),
            include_str!("../examples/slider/shuttle.part").into(),
        ),
    ];
    let mut session =
        AssemblySession::from_sources("main.asm.txt", files.into(), &Overrides::new(), None)
            .unwrap();
    let state = session.set_pose(Some("raised")).unwrap();
    assert_eq!(state.size_mm, raised.solid.size_mm());
    assert_eq!(state.solids, 2);
    assert_eq!(state.details.pose.as_deref(), Some("raised"));
    let mut expected = raised.details.checks.clone();
    for check in &mut expected {
        assert_eq!(check["file"], "main.asm");
        check["file"] = "main.asm.txt".into();
    }
    assert_eq!(state.details.checks, expected);
    assert_eq!(state.details.dependencies, raised.details.dependencies);
    assert_eq!(session.step().unwrap(), raised.step().unwrap());
    assert_eq!(session.stl().unwrap(), raised.stl().unwrap());

    let lift = |v| Overrides::from([("lift".into(), v)]);
    let state = session.set_joints(&lift(4.5)).unwrap();
    assert_eq!(state.details.pose, None);
    close(state.details.frames["slider.origin"].origin_mm[2], 11.5);
    close(state.details.checks[0]["measured"].as_f64().unwrap(), 5.5);
    close(state.volume_mm3, rest.solid.volume_mm3());
    let accepted = session.scene().unwrap();
    for bad in [-1., 31., f64::NAN, f64::INFINITY] {
        let err = session.set_joints(&lift(bad)).unwrap_err();
        assert_eq!((err.line, err.column), (9, 3), "{err}");
    }
    assert_eq!(
        session.set_pose(Some("nowhere")).unwrap_err().choices,
        ["raised"]
    );
    close(session.state().size_mm[2], 16.5);
    let current = session.scene().unwrap();
    assert_eq!(
        serde_json::to_value(current.changes_since(&accepted).unwrap()).unwrap(),
        serde_json::json!({})
    );
    session.set_pose(None).unwrap();
    assert_eq!(session.step().unwrap(), rest.step().unwrap());
    assert!(
        compile_file(
            Path::new("examples/slider/body.acl"),
            &Overrides::new(),
            Some("raised")
        )
        .is_err()
    );
}

#[test]
fn scene_reuses_local_meshes_and_sends_only_pose_changes() {
    let path = Path::new(SLIDER);
    let mut session = AssemblySession::open(path, &Overrides::new(), None).unwrap();
    let rest = session.scene().unwrap();
    let base = rest.mesh("base").unwrap();
    assert_eq!(base.file, "body.acl");
    assert_eq!(base.color.as_deref(), Some("#456782"));
    assert_eq!(base.features["mounts"].line, 14);
    assert!(
        base.faces
            .iter()
            .any(|f| f.features.iter().any(|n| n == "mounts"))
    );
    assert!(base.faces.iter().all(|f| {
        f.positions_mm.len() == f.normals.len()
            && f.triangles
                .iter()
                .flatten()
                .all(|&i| (i as usize) < f.positions_mm.len())
    }));
    assert!(
        base.edges
            .iter()
            .any(|e| e.points_mm.len() >= 2 && e.faces.len() == 2)
    );
    let lift = &rest.assets.joints["lift"];
    assert_eq!(lift.limit, Some([0., 30.]));
    assert_eq!(lift.source.line, 9);
    session.set_pose(Some("raised")).unwrap();
    let raised = session.scene().unwrap();
    let clean = AssemblySession::open(path, &Overrides::new(), Some("raised")).unwrap();
    let fresh = clean.scene().unwrap();
    assert_eq!(fresh.transforms, raised.transforms);
    assert_eq!(
        fresh.assets.instances["slider"].geometry,
        rest.assets.instances["slider"].geometry
    );
    assert!(fresh.changes_since(&rest).is_err());

    let delta = raised.changes_since(&rest).unwrap();
    assert!(std::sync::Arc::ptr_eq(&rest.assets, &raised.assets));
    assert_eq!(
        serde_json::to_value(&delta).unwrap(),
        serde_json::json!({"transforms": {"slider": fresh.transforms["slider"]}, "checks": fresh.checks})
    );
    let top = raised
        .mesh("slider")
        .unwrap()
        .faces
        .iter()
        .flat_map(|f| &f.positions_mm)
        .map(|p| f64::from(p[2]))
        .fold(f64::NEG_INFINITY, f64::max);
    let z = delta.transforms["slider"][2][3];
    assert_eq!(
        z,
        clean.state().details.frames["slider.origin"].origin_mm[2]
    );
    close(top + z, clean.state().size_mm[2]);
}

#[test]
fn dimension_edits_reuse_siblings_and_preserve_the_last_checked_pose() {
    let dir = tempfile::tempdir().unwrap();
    for file in ["body.acl", "shuttle.part"] {
        fs::copy(
            Path::new("examples/slider").join(file),
            dir.path().join(file),
        )
        .unwrap();
    }
    let path = dir.path().join("adjustable.asm");
    let source = include_str!("../examples/slider/main.asm")
        .replace(
            r#"use base = part("body.acl")"#,
            r#"param width = 60 mm in 40..90 mm
               param gap = 1 mm in 0..3 mm
               use base = part("body.acl", width: width)"#,
        )
        .replace("base.seat_z", "base.thickness + gap")
        .replace("lift: 20 mm", "lift: width / 3");
    fs::write(&path, &source).unwrap();
    let mut session = AssemblySession::open(&path, &Overrides::new(), Some("raised")).unwrap();
    let before = session.dependencies().clone();
    let original = session.scene().unwrap();
    let width = Overrides::from([("width".into(), 72.)]);
    let clean = compile_file(&path, &width, Some("raised")).unwrap();
    fs::write(dir.path().join("body.acl"), "broken on disk").unwrap();
    session.set_parameters(&width).unwrap();
    assert_eq!(session.step().unwrap(), clean.step().unwrap());
    let resized = session.scene().unwrap();
    assert_eq!(resized.transforms["slider"][2][3], 31.);
    assert!(resized.changes_since(&original).is_err());
    assert!(std::ptr::eq(
        original.mesh("slider").unwrap(),
        resized.mesh("slider").unwrap()
    ));
    assert!(!before["base"].same_definition(&session.dependencies()["base"]));
    assert!(before["slider"].same_definition(&session.dependencies()["slider"]));
    assert_eq!(
        session.dependencies()["slider"].dependencies()["stock"].parameters()[0].value,
        60.
    );
    session
        .set_joints(&Overrides::from([("lift".into(), 0.25)]))
        .unwrap();
    let accepted = session.scene().unwrap();
    let bytes = session.step().unwrap();
    let bad = Overrides::from([("width".into(), 45.), ("gap".into(), 0.)]);
    let err = session.set_parameters(&bad).unwrap_err();
    assert_eq!(err.code, ardor_cad::ErrorCode::CheckFailed);
    assert_eq!(session.step().unwrap(), bytes);
    assert!(std::sync::Arc::ptr_eq(
        &session.scene().unwrap().assets,
        &accepted.assets
    ));
    let recovered = session
        .set_parameters(&Overrides::from([("gap".into(), 2.)]))
        .unwrap();
    assert_eq!(recovered.size_mm, [72., 30., 13.25]);
    assert_eq!(recovered.details.checks[0]["measured"], 2.25);
    assert_eq!(session.scene().unwrap().transforms["slider"][2][3], 8.25);
}

#[test]
fn an_explicit_default_can_split_and_rejoin_a_shared_mesh() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("body.acl"), BASE).unwrap();
    let path = dir.path().join("pair.asm");
    fs::write(
        &path,
        r#"acl 1 assembly "Pair" {
        param width = 60 mm
        use base = part("body.acl", width: width)
        use spare = part("body.acl")
        joint first = fixed(world, base.origin)
        joint second = fixed(world, spare.origin, gap: 20 mm)
    }"#,
    )
    .unwrap();
    let mut session = AssemblySession::open(&path, &Overrides::new(), None).unwrap();
    let original = session.scene().unwrap();
    let spare = original.mesh("spare").unwrap();
    for width in [72., 60., 45.] {
        session
            .set_parameters(&Overrides::from([("width".into(), width)]))
            .unwrap();
        let scene = session.scene().unwrap();
        assert!(std::ptr::eq(spare, scene.mesh("spare").unwrap()));
        assert_eq!(
            std::ptr::eq(spare, scene.mesh("base").unwrap()),
            width == 60.
        );
        let deps = session.dependencies();
        assert_eq!(deps["base"].same_definition(&deps["spare"]), width == 60.);
    }
}

#[test]
fn copies_accept_their_reported_joint_paths_independently() {
    let dir = tempfile::tempdir().unwrap();
    for file in ["body.acl", "shuttle.part", "main.asm"] {
        fs::copy(
            Path::new("examples/slider").join(file),
            dir.path().join(file),
        )
        .unwrap();
    }
    let path = dir.path().join("pair.asm");
    fs::write(
        &path,
        r#"acl 1 assembly "Pair" {
        use pair = assembly("main.asm", copies: 2)
        frame end = place(origin: [10,0,18], z: [0,0,1], x: [1,0,0])
        joint mount = fixed(end, pair[1].world, same_way: true)
        pose raised = [pair[1].lift: 4.5 mm]
        check no_collisions()
    }"#,
    )
    .unwrap();
    let mut session = AssemblySession::open(&path, &Overrides::new(), Some("raised")).unwrap();
    let initial = session.scene().unwrap();
    assert_eq!(initial.assets.instances.len(), 4);
    assert_eq!(initial.assets.geometries.len(), 2);
    assert_eq!(initial.transforms["pair[1].slider"][0][3], 10.);
    assert_eq!(initial.transforms["pair[1].slider"][2][3], 29.5);
    assert_eq!(
        initial.assets.joints["pair[1].lift"].connections[0].child,
        "pair[1].slider.origin"
    );
    let drives: Vec<_> = session.state().details.metadata["joints"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|j| j["kind"] == "prismatic")
        .map(|j| j["name"].as_str().unwrap())
        .collect();
    assert_eq!(drives, ["pair[0].lift", "pair[1].lift"]);
    let volume = session.state().volume_mm3;
    let raised = session.step().unwrap();
    let edit = Overrides::from([(drives[0].into(), 2.)]);
    let state = session.set_joints(&edit).unwrap();
    assert_eq!(
        state.details.frames["pair[0].slider.origin"].origin_mm,
        [0., 0., 9.]
    );
    assert_eq!(
        state.details.frames["pair[1].slider.origin"].origin_mm,
        [10., 0., 29.5]
    );
    assert_eq!(state.volume_mm3, volume);
    assert_eq!(state.details.checks.len(), 5);
    assert_eq!(state.details.checks[1]["instance"], "pair[0]");
    assert_eq!(state.details.checks[3]["instance"], "pair[1]");
    assert_eq!(state.details.checks[1]["measured"], 3.);
    assert_eq!(state.details.checks[3]["measured"], 5.5);
    let moved = session.scene().unwrap();
    let delta = moved.changes_since(&initial).unwrap();
    assert_eq!(delta.transforms.len(), 1);
    assert_eq!(delta.transforms["pair[0].slider"][2][3], 9.);
    let accepted = session.step().unwrap();
    assert!(accepted != raised);
    let collision = session
        .set_joints(&Overrides::from([("pair[0].lift".into(), 8.)]))
        .unwrap_err();
    assert_eq!(collision.code, ardor_cad::ErrorCode::CheckFailed);
    assert!(collision.message.contains("no_collisions"));
    assert_eq!(session.step().unwrap(), accepted);
    session
        .set_joints(&Overrides::from([("pair[1].lift".into(), 1.)]))
        .unwrap();
    let next = session.scene().unwrap();
    let delta = next.changes_since(&moved).unwrap();
    assert_eq!(delta.transforms.len(), 1);
    assert_eq!(delta.transforms["pair[1].slider"][2][3], 26.);
    for invalid in ["pair.lift", "pair[2].lift", "pair[01].lift"] {
        let edit = Overrides::from([("pair[0].lift".into(), 6.), (invalid.into(), 1.)]);
        assert!(session.set_joints(&edit).is_err());
        assert_eq!(session.state().details.checks[1]["measured"], 3.);
    }
    session.set_pose(Some("raised")).unwrap();
    let clean = compile_file(&path, &Overrides::new(), Some("raised")).unwrap();
    assert_eq!(session.step().unwrap(), clean.step().unwrap());
    assert_eq!(session.stl().unwrap(), clean.stl().unwrap());
    assert_eq!(session.state().details.checks, clean.details.checks);
    let rest = session.set_pose(None).unwrap();
    assert_eq!(rest.details.checks[3]["measured"], 1.);

    let slider = fs::read_to_string(SLIDER)
        .unwrap()
        .replace("0.75 mm", "1.5 mm");
    fs::write(dir.path().join("main.asm"), slider).unwrap();
    let source = fs::read_to_string(&path).unwrap().replace(
        "check no_collisions()",
        "pose both = [pair[0].lift: 2 mm, pair[1].lift: 4.5 mm] check no_collisions()",
    );
    fs::write(&path, source).unwrap();
    let mut lifted = AssemblySession::open(&path, &Overrides::new(), Some("both")).unwrap();
    let err = lifted.set_pose(Some("raised")).unwrap_err();
    assert_eq!(err.check.unwrap()["instance"], "pair[0]");
    assert_eq!(lifted.state().details.pose.as_deref(), Some("both"));
}

#[test]
fn mirrored_ball_joints_keep_their_pivot_and_share_one_tilt_limit() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("body.acl"), BASE).unwrap();
    fs::write(
        tmp.path().join("side.asm"),
        r#"acl 1 assembly "Side" {
        use rotor = part("body.acl")
        use pad = part("body.acl", mirror: yz)
        frame seat = place(xy, at: [80,10])
        joint roll = ball(seat, rotor.origin, same_way: true, limit: 90 deg)
        joint lock = ball(world, pad.origin, twist: false)
    }"#,
    )
    .unwrap();
    let path = tmp.path().join("main.asm");
    fs::write(
        &path,
        r#"acl 1 assembly "Pair" {
        use right = assembly("side.asm")
        use left = assembly("side.asm", mirror: yz)
        pose tilted = [left.roll.x: 90 deg, left.roll: 90 deg]
    }"#,
    )
    .unwrap();
    let mut session = AssemblySession::open(&path, &Overrides::new(), None).unwrap();
    let rest = session.scene().unwrap();
    assert_eq!(rest.assets.geometries.len(), 1);
    assert_eq!(
        rest.assets.instances["left.rotor"].mirror.as_deref(),
        Some("yz")
    );
    assert_eq!(rest.assets.instances["left.pad"].mirror, None);
    assert_eq!(rest.assets.joints["left.roll"].tilt_limit_deg, Some(90.));
    assert_eq!(rest.assets.joints["left.lock"].twist, Some(false));
    let state = session.set_pose(Some("tilted")).unwrap();
    let pivot = &state.details.frames["left.rotor.origin"];
    assert_eq!(pivot.origin_mm, [-80., 10., 0.]);
    close(pivot.z[1], -1.);
    close(pivot.x[2], 1.);
    let tilted = session.scene().unwrap();
    let delta = tilted.changes_since(&rest).unwrap();
    assert_eq!(delta.transforms.len(), 1);
    let matrix = delta.transforms["left.rotor"];
    close(matrix[0][3], -80.);
    close(matrix[0][1], 1.);
    let (sin, cos) = 8_f64.to_radians().sin_cos();
    session
        .set_joints(&Overrides::from([
            ("left.roll.x".into(), 90. * cos),
            ("left.roll.y".into(), 90. * sin),
        ]))
        .unwrap();
    let accepted = session.scene().unwrap();
    for path in ["left.roll.y", "left.roll.z", "left.lock"] {
        assert!(
            session
                .set_joints(&Overrides::from([(path.into(), 90. * sin + 1e-8)]))
                .is_err()
        );
        assert_eq!(session.scene().unwrap().transforms, accepted.transforms);
    }
    session.set_pose(None).unwrap();
    assert_eq!(session.scene().unwrap().transforms, rest.transforms);
}

#[test]
fn reported_drive_positions_exclude_fixed_mounting_offsets() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("body.acl"), BASE).unwrap();
    let path = tmp.path().join("offset.asm");
    fs::write(
        &path,
        r#"acl 1 assembly "Offsets" {
        use bodies = part("body.acl", copies: 2)
        joint turn = revolute(world, bodies[0].origin, at: 10 deg, angle: 40 deg, limit: 0..20 deg)
        joint slide = prismatic(world, bodies[1].origin, at: 2 mm, gap: 8 mm, limit: 0..5 mm)
    }"#,
    )
    .unwrap();
    let mut session = AssemblySession::open(&path, &Overrides::new(), None).unwrap();
    let original = session.scene().unwrap();
    let joints = &session.state().details.metadata["joints"];
    assert_eq!(joints[0]["angle_deg"], 50.);
    assert_eq!(joints[1]["travel_mm"], 10.);
    let read = |i: usize| joints[i]["position"].as_f64().unwrap();
    assert_eq!((read(0), read(1)), (10., 2.));
    let values = Overrides::from([("turn".into(), read(0)), ("slide".into(), read(1))]);
    session.set_joints(&values).unwrap();
    assert_eq!(original.transforms, session.scene().unwrap().transforms);
    let moved = session
        .set_joints(&Overrides::from([("turn".into(), 15.)]))
        .unwrap();
    assert_eq!(moved.details.metadata["joints"][0]["position"], 15.);
    assert_eq!(moved.details.metadata["joints"][0]["rest"], 10.);
}

#[test]
fn failed_design_checks_block_export() {
    let tmp = tempfile::tempdir().unwrap();
    for f in ["body.acl", "shuttle.part"] {
        fs::copy(Path::new("examples/slider").join(f), tmp.path().join(f)).unwrap();
    }
    let entry = tmp.path().join("test.asm");
    fs::write(
        &entry,
        include_str!("../examples/slider/main.asm").replace("0.75 mm", "2 mm"),
    )
    .unwrap();
    let diagnostic = compile_file(&entry, &Overrides::new(), None).unwrap_err();
    assert!(diagnostic.message.contains("clearance"), "{diagnostic}");
    assert_eq!(diagnostic.code, ardor_cad::ErrorCode::CheckFailed);
    let check = diagnostic.check.as_ref().unwrap();
    assert_eq!(check["status"], "failed");
    assert_eq!(check["measured"], 1.);
    assert_eq!(check["limit"], 2.);
    assert_eq!(check["unit"], "mm");
    compile_file(&entry, &Overrides::new(), Some("raised")).unwrap();
    let mut session = AssemblySession::open(&entry, &Overrides::new(), Some("raised")).unwrap();
    let err = session.set_pose(None).unwrap_err();
    assert_eq!(err, diagnostic);
    assert_eq!(session.state().details.pose.as_deref(), Some("raised"));
    close(session.state().size_mm[2], 32.);

    let source = include_str!("../examples/slider/main.asm");
    let run = |check: &str| {
        fs::write(&entry, source.replace("no_collisions()", check)).unwrap();
        compile_file(&entry, &Overrides::new(), None)
    };
    let model = run("base.width - 10 mm >= 5 cm").unwrap();
    assert_eq!(model.details.checks[1]["measured"], 50.);
    let violation = run("base.width < z0").unwrap_err();
    assert_eq!(violation.code, ardor_cad::ErrorCode::CheckFailed);
    let check = violation.check.unwrap();
    assert_eq!(check["status"], "failed");
    assert_eq!(check["limit"], 7.);
    let reverse = run("0.75 mm <= clearance(base, slider)").unwrap();
    assert_eq!(reverse.details.checks[1]["measured"], 1.);
    let failed = run("2 mm <= clearance(base, slider)").unwrap_err();
    assert_eq!(failed.check, diagnostic.check);
    for invalid in [
        "base.width >= 5 deg",
        "missing < 3 mm",
        "-1 mm <= clearance(base, slider)",
    ] {
        let err = run(invalid).unwrap_err();
        assert_eq!(err.code, ardor_cad::ErrorCode::InvalidDesign, "{invalid}");
        assert_eq!(err.check.unwrap()["status"], "not_run");
    }
    for unsupported in [
        "clearance(base, slider) < 5 mm",
        "base",
        "touching()",
        "5 mm <= touching()",
    ] {
        let err = run(unsupported).unwrap_err();
        assert_eq!(err.code, ardor_cad::ErrorCode::UnavailableCapability);
        assert_eq!(err.check.unwrap()["status"], "unsupported", "{unsupported}");
    }
    fs::write(&entry, source.replace("lift: 20 mm", "lift: 50 mm")).unwrap();
    let limit = compile_file(&entry, &Overrides::new(), Some("raised")).unwrap_err();
    assert_eq!((limit.line, limit.column), (10, 3));
    assert!(limit.message.contains("0..30, got 50"));
    fs::write(&entry, source.replace("lift: 20 mm", "left: 20 mm")).unwrap();
    let joint = compile_file(&entry, &Overrides::new(), None).unwrap_err();
    assert_eq!(joint.line, 10);
    assert_eq!(joint.choices, ["lift"]);
    let state = session
        .set_joints(&Overrides::from([("lift".into(), 5.)]))
        .unwrap();
    close(state.size_mm[2], 17.);
}

#[test]
fn successive_field_cuts_measure_depth_from_the_imported_surface() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(
        dir.join("blank.part.txt"),
        r#"partdown 2 part "Blank" {
        stock = sculpt([ball([0,0,0], d: 12)], detail: 0.3)
    }"#,
    )
    .unwrap();
    let file = dir.join("skin.part.txt");
    let skin = r#"partdown 2 part "Skin" {
        param wall: length = 2 in 1..3
        blank = import("blank.part")
        peel = cut(where: [inside < 1])
        core = cut(where: [inside > 1 + wall], detail: 0.25)
    }"#;
    fs::write(&file, skin).unwrap();
    let model = compile_file(&file, &Overrides::new(), None).unwrap();
    assert!(model.solid.is_sampled());
    assert_eq!(model.solid.solids(), 1);
    let expected = 4. * PI / 3. * (125. - 27.);
    assert!((model.solid.volume_mm3() / expected - 1.).abs() < 0.01);
    assert_eq!(
        model.details.diagnostics[0].code,
        WarningCode::SampledSurface
    );
    assert!(
        model
            .solid
            .size_mm()
            .iter()
            .all(|v| (v - 10.).abs() < 0.001)
    );
    assert!(model.stl().unwrap().starts_with(b"ACL sampled surface"));
    assert_eq!(
        model.step().unwrap_err().code,
        ardor_cad::ErrorCode::ExportFailed
    );
    let dome = skin.replace("0.25)", "1.5)\n        rim = cut(where: [z < 0.37])");
    fs::write(&file, &dome).unwrap();
    let cap = compile_file(&file, &Overrides::new(), None).unwrap();
    let bytes = cap.stl().unwrap();
    let faces = bytes[84..].as_chunks::<50>().0;
    let vertices: std::collections::HashSet<_> = faces
        .iter()
        .flat_map(|t| t[12..48].as_chunks::<12>().0)
        .collect();
    assert_eq!(vertices.len(), faces.len() / 2 + 2);

    fs::write(&file, dome.replace("1 + wall", "1.03")).unwrap();
    let unresolved = compile_file(&file, &Overrides::new(), None).unwrap_err();
    assert_eq!(unresolved.code, ardor_cad::ErrorCode::UnavailableCapability);

    fs::write(&file, skin.replace("1 + wall", "1 / (x - x)")).unwrap();
    let err = compile_file(&file, &Overrides::new(), None).unwrap_err();
    assert!(err.message.contains("non-finite"), "{err}");
}

#[test]
fn reflected_mesh_is_shared_and_checked_in_its_placed_pose() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(
        tmp.path().join("grip.acl"),
        r#"acl 1 module mechanics part "Grip" {
        stock = sculpt([group([limb([[0,0,0],[0,0,5]],d:[6,8])],at:[8,0,0])],detail:0.5)
        flat = cut(below: xy(0))
        sketch notch on xy(10) { slot = round(rect(3,1,center:[8,0],turn:30 deg),0.3) }
        recess = cut(notch, depth:4)
        frame pivot = place(origin:[0,0,0],z:[0,0,1],x:[0,1,0])
    }"#,
    )
    .unwrap();
    let entry = tmp.path().join("test.asm");
    let pair = r#"acl 1 module mechanics assembly "Grips" {
        use a=part("grip.acl")
        use b=part("grip.acl",mirror:yz)
        joint pivot=revolute(a.pivot,b.pivot,same_way:true,limit:-20..20 deg)
        pose tilted=[pivot:10 deg]
    }"#;
    fs::write(&entry, pair).unwrap();
    let mut session = AssemblySession::open(&entry, &Overrides::new(), None).unwrap();
    assert_eq!(session.state().solids, 2);
    let scene = session.scene().unwrap();
    let mesh = scene.mesh("b").unwrap();
    assert!(mesh.sampled && !mesh.faces[0].triangles.is_empty());
    assert!(std::ptr::eq(mesh, scene.mesh("a").unwrap()));
    assert_eq!(scene.transforms["b"][0][0], -1.);
    assert!(session.stl().is_ok());
    assert!(session.step().is_err());
    let moved = session.set_pose(Some("tilted")).unwrap();
    assert_eq!(moved.details.metadata["representation"], "sampled");
    fs::write(
        &entry,
        pair.replace('}', "check clearance(a,b) >= 5 mm check no_collisions() }"),
    )
    .unwrap();
    let model = compile_file(&entry, &Overrides::new(), Some("tilted")).unwrap();
    for check in model.details.checks {
        assert_eq!(check["representation"], "sampled");
        assert_eq!(check["status"], "passed");
    }
}

#[test]
fn sampled_gaps_require_resolved_separation_and_exclude_containment() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(
        dir.join("ball.acl"),
        r#"acl 1 part "Ball" {
        param size = 12 mm in 2..16 mm
        stock = sculpt([ball([0,0,0],d:size)], detail:0.5)
        frame mount = place(origin:[0,0,0],z:[0,0,1],x:[1,0,0])
    }"#,
    )
    .unwrap();
    fs::write(
        dir.join("post.acl"),
        r#"acl 1 part "Post" {
        param size = 12 mm in 2..16 mm
        sketch section on xy(-size/2) { disc = circle(d:size) }
        body = extrude(section,size)
        frame mount = place(origin:[0,0,0],z:[0,0,1],x:[1,0,0])
    }"#,
    )
    .unwrap();
    let file = dir.join("pair.asm");
    for part in ["post", "ball"] {
        let run = |x: &str, size: i32, check: &str| {
            fs::write(
                &file,
                format!(
                    r#"acl 1 assembly "Test" {{
                use a = part("ball.acl")
                use b = part("{part}.acl",size:{size} mm)
                frame start = place(origin:[{x},0],z:[1,0,0],x:[0,1,0])
                joint slide=prismatic(start,b.mount,same_way:true,limit:0..30 mm)
                check {check}
            }}"#
                ),
            )
            .unwrap();
            compile_file(&file, &Overrides::new(), None)
        };
        let m = run("13,0", 12, "clearance(a,b) >= 0.25 mm").unwrap();
        let gap = &m.details.checks[0];
        assert!((gap["measured"].as_f64().unwrap() - 1.).abs() < 0.02);
        assert!(gap["resolution_guard_mm"].as_f64().unwrap() >= 0.25);
        for (x, size, expected) in [
            ("12,0", 12, "unsupported"),
            ("11.99,0", 12, "unsupported"),
            ("11,0", 12, "failed"),
            ("0,0", 4, "failed"),
            ("0,0", 16, "failed"),
        ] {
            let e = run(x, size, "no_collisions()").unwrap_err();
            assert_eq!(e.check.as_ref().unwrap()["status"], expected, "{e}");
        }
        if part == "ball" {
            let diagonal = run("9,9", 12, "clearance(a,b) >= 0.1 mm").unwrap();
            let measured = diagonal.details.checks[0]["measured"].as_f64().unwrap();
            assert!((measured - (9.0_f64.hypot(9.) - 12.)).abs() < 0.03);
        }
        let err = run("13,0", 12, "clearance(a,b) >= 1 mm").unwrap_err();
        assert_eq!(err.code, ardor_cad::ErrorCode::UnavailableCapability);
        let err = run("-15,0", 12, "no_collisions(sweep:[slide],continuous:true)").unwrap_err();
        assert_eq!(err.check.as_ref().unwrap()["path_fraction"], 0.5, "{err}");
    }
}

#[test]
fn cross_version_imports_load_original_text_and_check_units() {
    let tmp = tempfile::tempdir().unwrap();
    let src = include_str!("../examples/pad.acl").replace("acl 1", "partdown 3");
    let pad = tmp.path().join("pad.part.txt");
    fs::write(&pad, &src).unwrap();
    let entry = tmp.path().join("base.part");
    let main = r#"partdown 2 part "Base" { use slab = part("pad.part", width: 3 cm) body = import(slab) }"#;
    fs::write(&entry, main).unwrap();
    let m = compile_file(&entry, &Overrides::new(), None).unwrap();
    close(m.solid.volume_mm3(), 30. * 12. * 4.);
    assert_eq!(m.dialect, "partdown 2");
    assert_eq!(fs::read_to_string(&pad).unwrap(), src);
    assert!(compile(main, &Overrides::new()).is_err());

    let pocket = r#"partdown 2 part "Pocket" {
        use blank = part("pad.part", width: 3 cm)
        use tool = part("pad.part", width: 14 mm)
        stock = import(blank)
        slot = cut(import: tool, origin: place(origin: [0,0,-2], z: [0,0,1]))
    }"#;
    fs::write(&entry, pocket).unwrap();
    let model = compile_file(&entry, &Overrides::new(), None).unwrap();
    close(model.solid.volume_mm3(), 30. * 12. * 4. - 14. * 12. * 2.);
    assert_eq!(fs::read_to_string(&pad).unwrap(), src);

    fs::write(
        &entry,
        r#"acl 1 part "Base" {
        stock = import("pad.part")
        sketch p on xy(4 mm) { top = rect(8 mm, 8 mm) }
        body = extrude(p, 2 mm)
    }"#,
    )
    .unwrap();
    let asm = tmp.path().join("main.asm");
    fs::write(
        &asm,
        r#"acl 1 assembly "Pick" { use plate = part("base.part") }"#,
    )
    .unwrap();
    let scene = AssemblySession::open(&asm, &Overrides::new(), None)
        .unwrap()
        .scene()
        .unwrap();
    let mesh = scene.mesh("plate").unwrap();
    for (z, feature) in [(0., "stock"), (6., "body")] {
        let face = mesh
            .faces
            .iter()
            .find(|face| {
                !face.positions_mm.is_empty() && face.positions_mm.iter().all(|p| p[2] == z)
            })
            .unwrap();
        assert_eq!(face.features, [feature]);
    }
    let mixed = main.replace(
        "body =",
        r#"use bad = part("pad.part", width: 30 deg) body ="#,
    );
    fs::write(&entry, mixed).unwrap();
    let err = compile_file(&entry, &Overrides::new(), None).unwrap_err();
    assert!(err.message.contains("incompatible units"), "{err}");

    let ratio = main.replace("3 cm", "30").replace(
        "body =",
        r#"use bad = part("pad.part", width: 30 mm / 1 mm) body ="#,
    );
    fs::write(&entry, ratio).unwrap();
    let err = compile_file(&entry, &Overrides::new(), None).unwrap_err();
    assert!(err.message.contains("ratio"), "{err}");

    let legacy = src
        .replace("partdown 3", "partdown 2")
        .replace("param width =", "param width: length =")
        .replace("sketch plan", "let offsets = [2.5] sketch plan");
    fs::write(pad, legacy).unwrap();
    let parent = main.replace("body =", "let edge = slab.width + slab.offsets[0] body =");
    for dialect in ["acl 1", "partdown 3"] {
        fs::write(&entry, parent.replace("partdown 2", dialect)).unwrap();
        let err = compile_file(&entry, &Overrides::new(), None).unwrap_err();
        assert!(err.message.contains("incompatible units"), "{err}");
    }
}

#[test]
fn partdown_2_length_offsets_preserve_typed_units_and_route_labels() {
    let source = r#"partdown 2 part "Bracket" {
        made by machine
        or made by forge then machine as "Hot forging"
        param h: length = 2 cm
        let tail = h - 6.1
        sketch s on xy { p = rect(40 - h, tail) }
        b = extrude(s, 2)
        frame seat = place(origin: [0, 0, h + 1.524 / tan(60 deg)], z: [0, 0, 1])
    }"#;
    let m = compile(source, &Overrides::new()).unwrap();
    close(m.solid.volume_mm3(), 20. * 13.9 * 2.);
    close(
        m.details.frames["seat"].origin_mm[2],
        20. + 1.524 / 3_f64.sqrt(),
    );
    let route = &m.details.metadata["routes"][1];
    assert_eq!(route["label"], "Hot forging");
    assert_eq!(route["steps"][1]["operation"], "machine");
    let bounded = source.replace("h - 6.1", "max(12, h - abs(-6.1))");
    close(
        compile(&bounded, &Overrides::new())
            .unwrap()
            .solid
            .volume_mm3(),
        m.solid.volume_mm3(),
    );
    let plain = source.replace(r#" as "Hot forging""#, "");
    for dialect in ["acl 1", "partdown 3"] {
        let src = format!(
            r#"{dialect} part "Bounds" {{
            param h: length = 2 cm
            sketch s on xy {{ p = rect(min(h, 12), 4 mm) }}
            b = extrude(s, 2 mm)
        }}"#
        );
        close(
            compile(&src, &Overrides::new()).unwrap().solid.volume_mm3(),
            96.,
        );
        assert!(compile(&src.replace("min(h, 12)", "min(12, h)"), &Overrides::new()).is_err());
    }
    for invalid in [
        plain.replace("partdown 2", "acl 1"),
        plain.replace("partdown 2", "partdown 3"),
        plain.replace("6.1", "6.1 deg"),
        plain.replace("6.1", "h / h"),
        plain.replace("6.1", "max(1, h / h)"),
        plain.replace("6.1", "max(2 deg, h)"),
        plain.replace("6.1", "min(h, h / h)"),
        plain.replace("6.1", "max(h / h, h)"),
    ] {
        let err = compile(&invalid, &Overrides::new()).unwrap_err();
        assert!(err.message.contains("incompatible units"), "{err}");
    }
}

#[test]
fn imports_cannot_escape_or_loop() {
    let tmp = tempfile::tempdir().unwrap();
    let entry = tmp.path().join("a.part");
    for (name, error) in [
        ("../pad.part", "sibling"),
        ("a.part", "cyclic"),
        ("/tmp/b.part", "sibling"),
    ] {
        let src = format!(r#"acl 1 part "Demo" {{ use b=part("{name}") body=import(b) }}"#);
        fs::write(&entry, src).unwrap();
        let err = compile_file(&entry, &Overrides::new(), None).unwrap_err();
        assert!(err.message.contains(error), "{err}");
        let assembly = format!(r#"acl 1 assembly "Demo" {{ use b=assembly("{name}") }}"#);
        let files = [("a.part".into(), assembly)];
        let err = AssemblySession::from_sources("a.part", files.into(), &Overrides::new(), None)
            .err()
            .unwrap();
        assert!(err.message.contains(error), "{err}");
    }
    #[cfg(unix)]
    {
        let link = tmp.path().join("link.part");
        std::os::unix::fs::symlink(&entry, link).unwrap();
        fs::write(
            &entry,
            r#"acl 1 part "Demo" { use b=part("link.part") body=import(b) }"#,
        )
        .unwrap();
        let err = compile_file(&entry, &Overrides::new(), None).unwrap_err();
        assert!(err.message.contains("regular sibling"), "{err}");
    }
}

#[test]
fn variable_pitch_and_profile_shift_produce_solids_and_disclose_approximations() {
    let spring = include_str!("../examples/spring.acl");
    let m = compile(spring, &Overrides::new()).unwrap();
    close(m.solid.size_mm()[0], 15.);
    assert!((m.solid.size_mm()[2] - 8.).abs() < 0.01);
    assert!(m.details.warnings.iter().any(|w| w.contains("spline")));
    let constant = spring.replace("[end_pitch, mid_pitch, mid_pitch, end_pitch]", "[2,2,2]");
    let exact = compile(&constant, &Overrides::new()).unwrap();
    assert!(exact.details.warnings.is_empty());
    let scalar = constant
        .replace("[0.5, 1, 0.5]", "2")
        .replace("[2,2,2]", "2");
    close(
        exact.solid.volume_mm3(),
        compile(&scalar, &Overrides::new())
            .unwrap()
            .solid
            .volume_mm3(),
    );
    let gear = include_str!("../examples/pinion.acl");
    let m = compile(gear, &Overrides::new()).unwrap();
    let bored = compile(gear, &Overrides::from([("bore".to_owned(), 6.)])).unwrap();
    close(
        m.solid.volume_mm3() - bored.solid.volume_mm3(),
        6. * PI * (36. - 25.) / 4.,
    );
    assert!(m.details.warnings.iter().any(|w| w.contains("gear")));
    let ring = r#"partdown 3 part "Ring" {
        sketch p on xy { rim=circle(d:50)-gear(40,module:1,inside:true,backlash:0.05) }
        gear_body=extrude(p,3)
    }"#;
    let volume = |s: &str| compile(s, &Overrides::new()).unwrap().solid.volume_mm3();
    assert!(volume(ring) < volume(&ring.replace("0.05", "0")));
    assert!(volume(&ring.replace("inside:true", "inside:true,shift:0.25")) < volume(ring));
    let arc = ring.replace(
        "inside:true",
        "inside:true,pressure_angle:22 deg,arcs:true,segments:3",
    );
    let curved = compile(&arc, &Overrides::new()).unwrap();
    assert!(
        curved
            .step()
            .unwrap()
            .matches("CYLINDRICAL_SURFACE")
            .count()
            > 80
    );
    let reference = ring
        .replace("d:50", "d:57.8")
        .replace("40,module", "48,module")
        .replace("0.05", "0.08,turn:3.75 deg")
        .replace("p,3", "p,11");
    close(volume(&reference), 8784.002534768);
    for src in [
        ring.replace("inside:true", "inside:true,shift:-1"),
        ring.replace("inside:true", "inside:true,segments:0"),
        ring.replace("inside:true", "inside:true,pressure_angle:90 deg"),
        spring.replace("0.5, 1, 0.5", "0.5, 0, 0.5"),
        gear.replace("shift: 0.25", "shift: 0.25, extra: 12"),
        gear.replace("shift: 0.25", "shift: 0.25, shift: 0.2"),
    ] {
        assert!(compile(&src, &Overrides::new()).is_err());
    }
}

fn check_custom_thread(
    model: &ardor_cad::Model,
    id: &str,
    start: f64,
    pitch: f64,
    root: f64,
    crest: f64,
) {
    use springrep::{math::Vec3, rays::Rays, step};
    let profile = &model.details.metadata["thread_geometry"][id];
    let flat = pitch / if root > crest { 4. } else { 6. };
    let flank = (root - crest).abs() / 3_f64.sqrt();
    assert_eq!(profile["included_angle_deg"], 60);
    assert_eq!(profile.get("class"), Some(&serde_json::Value::Null));
    close(profile["root_flat_mm"].as_f64().unwrap(), flat);
    close(
        profile["crest_flat_mm"].as_f64().unwrap(),
        pitch - flat - 2. * flank,
    );
    assert_eq!(
        model.details.diagnostics[0].code,
        WarningCode::ThreadProfile
    );
    let solid = step::read_part(model.step().unwrap().as_bytes(), id).unwrap();
    let rays = Rays::new(&solid).unwrap();
    let mid = (flat + flank) / 2.;
    for (z, r) in [
        (0., root),
        (mid, (root + crest) / 2.),
        (pitch / 2., crest),
        (pitch - mid, (root + crest) / 2.),
        (pitch, root),
    ] {
        let origin = Vec3::new(0., 0., start + pitch / 4. + z);
        let hits = rays
            .cast(origin, Vec3::Y, (0., root.max(crest) + 0.1))
            .unwrap();
        assert_eq!(hits.len(), 1);
        close(hits[0].t, r);
    }
}

#[test]
fn partdown2_mirrored_assemblies_preserve_thread_hand() {
    use springrep::{math::Vec3, rays::Rays, step};

    let pair = r#"partdown 2 assembly "Pair" {
        use first=assembly("unit.asm",mirror:yz)
        use second=assembly("unit.asm")
    }"#;
    let unit = r#"partdown 2 assembly "Unit" { use pin=part("pin.part",mirror:yz) }"#;
    for (hand, sign) in [("right", 1.), ("left", -1.)] {
        let pin = format!(
            r#"partdown 2 part "Pin" {{
            param r: length = 3
            sketch s on xy {{ a=circle(r:r,center:[7,0]) }}
            b=extrude(s,4)
            t=thread(b.sides,from:b.end,pitch:1,depth:0.3,hand:{hand})
        }}"#
        );
        let files = [
            ("pair.asm".into(), pair.into()),
            ("unit.asm".into(), unit.into()),
            ("pin.part".into(), pin),
        ];
        let session =
            AssemblySession::from_sources("pair.asm", files.into(), &Overrides::new(), None)
                .unwrap();
        let scene = session.scene().unwrap();
        assert_eq!(scene.assets.geometries.len(), 2);
        let solid = step::read_part(session.step().unwrap().as_bytes(), "pair").unwrap();
        let rays = Rays::new(&solid).unwrap();
        for side in [1., -1.] {
            let origin = Vec3::new(side * 7., 0., 2. + sign * side / 4.);
            let hits = rays.cast(origin, Vec3::Y, (-4., 4.)).unwrap();
            assert_eq!(hits.len(), 2);
            close(hits[0].t, -3.);
            close(hits[1].t, 2.7);
        }
    }
}

#[test]
fn external_thread_removes_material_and_rejects_unsupported_options() {
    let src = include_str!("../examples/stud.acl");
    let m = compile(src, &Overrides::new()).unwrap();
    close(m.solid.size_mm()[2], 16.);
    assert!((PI * 4. * 4. * 11. ..PI * 4. * 4. * 16.).contains(&m.solid.volume_mm3()));
    assert!(m.details.warnings.iter().any(|w| w.contains("thread")));
    let placed = src
        .replace("on xy", "on yz")
        .replace("r: 4 mm", "r: 4 mm, center: [3,5]")
        .replace("shaft.top", "shaft.left, hand: left");
    let other = compile(&placed, &Overrides::new()).unwrap();
    close(other.solid.volume_mm3(), m.solid.volume_mm3());
    assert!(compile(&src.replace("shaft.top", "shaft.right"), &Overrides::new()).is_err());
    let sized = src.replace("length: 5 mm", r#"length:5,class:"6g""#);
    let tight = compile(&sized, &Overrides::new()).unwrap();
    close(
        tight.details.metadata["thread_geometry"]["teeth"]["major_mm"]
            .as_f64()
            .unwrap(),
        7.972,
    );
    let tapered = compile(
        &sized.replace("length:5", "length:5,runout:2"),
        &Overrides::new(),
    )
    .unwrap();
    assert!(tight.solid.volume_mm3() < m.solid.volume_mm3());
    assert!(tapered.solid.volume_mm3() > tight.solid.volume_mm3());
    let shallow = compile(
        &src.replace("length: 5 mm", "length: 5 mm, depth: 0.25 mm"),
        &Overrides::new(),
    )
    .unwrap();
    assert!(shallow.solid.volume_mm3() > m.solid.volume_mm3());
    check_custom_thread(&shallow, "teeth", 12.25, 1.25, 3.75, 4.);
    for replacement in [
        r#"length:5,class:"6H""#,
        "length:5,runout:4",
        "length: 20 mm",
        "length: 5 mm, unknown: 2",
        "length: 0 mm",
        "length: 5 mm, hand: both",
        "length: 5 mm, depth: 1.25 mm",
    ] {
        assert!(compile(&src.replace("length: 5 mm", replacement), &Overrides::new()).is_err());
    }
}

#[test]
fn metric_holes_distinguish_drills_from_helical_flanks() {
    let block = r#"acl 1 module mechanics part "Tap" {
        sketch s on xy { section=rect(20,20) }
        base=extrude(s,5)
        bore=hole(base.top,at:[0,0],depth:3,thread:"M12")
    }"#;
    let drill = compile(block, &Overrides::new()).unwrap();
    close(drill.solid.volume_mm3(), 2000. - 3. * PI * 5.1_f64.powi(2));
    let custom = block.replace(
        r#"bore=hole(base.top,at:[0,0],depth:3,thread:"M12")"#,
        "sketch p on xy(5) { cutout=circle(r:3) } bore=cut(p,depth:8)
         groove=thread(bore.walls,pitch:1.5,depth:0.5)",
    );
    let cut = compile(&custom, &Overrides::new()).unwrap();
    let groove = &cut.details.metadata["thread_geometry"]["groove"];
    assert_eq!(groove["length_mm"], 5.);
    assert_eq!(groove["major_mm"], 7.);
    check_custom_thread(&cut, "groove", 1.5, 1.5, 3.5, 3.);
    let area = (2000. - cut.solid.volume_mm3()) / 5.;
    assert!((PI * 9. ..PI * 12.25).contains(&area));
    let tapped = block.replace("\"M12\"", "\"M8×1\",modeled:true,hand:left");
    let model = compile(&tapped, &Overrides::new()).unwrap();
    let metadata = &model.details.metadata["thread_geometry"]["bore"];
    assert_eq!(metadata["hand"], "left");
    assert_eq!(metadata["pitch_mm"], 1.);
    let minor = 8. - 5. * 3_f64.sqrt() / 8.;
    close(metadata["minor_mm"].as_f64().unwrap(), minor);
    let area = (2000. - model.solid.volume_mm3()) / 3.;
    assert!(area > PI * (minor / 2.).powi(2) && area < PI * 16.);
    assert!(
        model
            .details
            .warnings
            .iter()
            .any(|w| w.contains("Internal thread"))
    );
    let blind = block.replace(r#""M12""#, r#""M6",modeled:true,class:"6H",runout:1.5"#);
    let cut = compile(&blind, &Overrides::new()).unwrap();
    assert!(
        cut.solid.volume_mm3()
            > compile(&blind.replace("1.5", "1"), &Overrides::new())
                .unwrap()
                .solid
                .volume_mm3()
    );
    for bad in [
        blind.replace("6H", "6g"),
        blind.replace("depth:3,", ""),
        blind.replace("1.5", "2.5"),
        tapped.replace("M8×1", "M8x0"),
        tapped.replace("depth:3", "depth:0.2"),
        tapped.replace("modeled:true", "modeled:false"),
        tapped.replace("at:[0,0]", "at:[[0,0],[7,0]]"),
    ] {
        assert!(compile(&bad, &Overrides::new()).is_err(), "{bad}");
    }
}

#[test]
fn overlapping_fastener_seats_do_not_relax_pilot_checks() {
    let src = r#"partdown 3 part "Seats" {
        sketch s on xy { p=rect(30 mm,18 mm) }
        pad=extrude(s,6 mm)
        seats=hole(pad.top, at:[[-3 mm,0],[3 mm,0]],d:3 mm,counterbore_d:7 mm,counterbore_depth:2 mm)
    }"#;
    let m = compile(src, &Overrides::new()).unwrap();
    let lens = 2. * 3.5_f64.powi(2) * (3. / 3.5_f64).acos() - 3. * 13_f64.sqrt();
    close(
        m.solid.volume_mm3(),
        30. * 18. * 6. - 4. * 2. * PI * 1.5 * 1.5 - 2. * (2. * PI * 3.5 * 3.5 - lens),
    );
    assert!(m.details.warnings.iter().any(|w| w.contains("recesses")));
    assert_eq!(m.details.metadata["recess_overlap_mm"]["seats"], 1.);
    let overlapping = src.replace("d:3 mm", "d:6.5 mm");
    assert!(compile(&overlapping, &Overrides::new()).is_err());
}

#[test]
fn strokes_use_flat_miters_for_polylines_and_round_caps_for_splines() {
    let src = r#"partdown 3 part "Bend" {
        let line1 = [[0,0],[10 mm,0],[10 mm,6 mm]]
        sketch s on xy { outline = stroke(line1, width: 2 mm) }
        bar = extrude(s,3 mm)
    }"#;
    let m = compile(src, &Overrides::new()).unwrap();
    close(m.solid.volume_mm3(), 16. * 2. * 3.);
    assert_eq!(m.solid.size_mm(), [11., 7., 3.]);
    assert!(m.details.warnings.is_empty());

    let spline = src.replace(
        "stroke(line1,",
        "stroke([0,0], spline([[3,0],[7,0],[10,0]]),",
    );
    let m = compile(&spline, &Overrides::new()).unwrap();
    close(m.solid.volume_mm3(), (20. + PI) * 3.);
    assert_eq!(m.details.diagnostics[0].code, WarningCode::SplineChords);
    let repeated = spline.replace("[7,0]", "[3,0]");
    let err = compile(&repeated, &Overrides::new()).unwrap_err();
    assert_eq!(err.message.as_ref(), "repeated spline station");
    assert_eq!(err.line, 3);
}

#[test]
fn smooth_path_takes_its_start_direction_from_the_preceding_line() {
    let part = r#"part "Web" {
        sketch s on xy {
            outline = path([0,0], line([0.4 cm,0]), spline([[8,3]], smooth: start),
                           line([8,8]), line([0,8]))
        }
        web = extrude(s,2 mm)
    }"#;
    for header in ["acl 1", "partdown 2", "partdown 3"] {
        let model = compile(&format!("{header} {part}"), &Overrides::new()).unwrap();
        close(model.solid.volume_mm3(), 118.5);
        assert_eq!(
            model.details.diagnostics[0].code,
            WarningCode::SplineTangent
        );
    }
    let missing = part.replace("line([0.4 cm,0]), ", "");
    let err = compile(&format!("acl 1 {missing}"), &Overrides::new()).unwrap_err();
    assert_eq!(err.message.as_ref(), "smooth start needs a preceding line");
    assert_eq!(err.line, 2);
}

#[test]
fn open_stroke_sections_follow_the_source_dialect() {
    use springrep::{math::Vec3, rays::Rays, step};

    let part = r#"part "Arch" {
        sketch s on xy {
            arch = stroke([0,0], spline([[5,2],[11,2],[16,0]]), width: 2 mm)
        }
        rib = extrude(s,3 mm)
    }"#;
    for header in ["partdown 2", "acl 1", "partdown 3"] {
        let model = compile(&format!("{header} {part}"), &Overrides::new()).unwrap();
        assert_eq!(model.details.diagnostics[0].code, WarningCode::SplineChords);
        let solid = step::read_part(model.step().unwrap().as_bytes(), "arch").unwrap();
        let rays = Rays::new(&solid).unwrap();
        let section = |x, y, normal| {
            let hits = rays.cast(Vec3::new(x, y, 1.5), normal, (-2., 2.)).unwrap();
            assert_eq!(hits.len(), 2, "{header} at {x}");
            for (hit, expected) in hits.iter().zip([-1., 1.]) {
                assert!((hit.t - expected).abs() < 0.002, "{header} at {x}: {hit:?}");
            }
        };
        if header == "partdown 2" {
            section(2.125, 1., Vec3::new(-5., 11., 0.));
            section(8., 2.25, Vec3::Y);
            section(13.875, 1., Vec3::new(5., 11., 0.));
            let centreline_mm = 16.828587175;
            let expected_mm3 = (2. * centreline_mm + PI) * 3.;
            assert!((model.solid.volume_mm3() - expected_mm3).abs() < 0.01);
        } else {
            section(8., 2.271016411, Vec3::Y);
        }
    }
}

#[test]
fn press_fit_checks_the_rest_of_the_pair_at_each_pose() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    fs::write(
        path.join("pin.acl"),
        r#"acl 1 part "Pin" {
        sketch s on xy { p=circle(d:5.1 mm) }
        shaft=extrude(s,10 mm)
        sketch plate on xy(10 mm) { outline=rect(11 mm,9 mm) }
        head=extrude(plate,2 mm)
        sketch boss on xy(10 mm) { q=rect(1 mm,1 mm,center:[4 mm,0]) }
        tab=extrude(boss,1 mm,down:true)
        frame seat=place(origin:[0,0,0],z:[0,0,1])
    }"#,
    )
    .unwrap();
    fs::write(
        path.join("sleeve.acl"),
        r#"acl 1 part "Sleeve" {
        sketch s on xy { q=circle(d:10 mm) }
        stock=extrude(s,6 mm)
        bore=hole(stock.top,at:[0,0],d:5 mm)
        frame axis=place(origin:[0,0,0],z:[0,0,1])
    }"#,
    )
    .unwrap();
    let pair = r#"acl 1 assembly "Pair" {
        use sleeve=part("sleeve.acl")
        use pin=part("pin.acl")
        joint slide=prismatic(sleeve.axis,pin.seat,same_way:true,limit:-3.5..5 mm)
    }"#;
    let checked_pair = pair.replace(
        '}',
        "fit seat=pressed(pin,sleeve,by:0.1 mm) check no_collisions() }",
    );
    let asm = path.join("pair.asm");
    fs::write(&asm, &checked_pair).unwrap();
    let root = path.join("main.asm");
    fs::write(
        &root,
        r#"acl 1 assembly "Outer" {
        use unit=assembly("pair.asm",mirror:yz)
        pose hit=[unit.slide:-3.5 mm]
    }"#,
    )
    .unwrap();
    let mut session = AssemblySession::open(&root, &Overrides::new(), None).unwrap();
    let rest = &session.state().details.checks[0];
    assert_eq!(rest["instance"], "unit");
    assert_eq!(rest["press_fits"][0]["status"], "verified");
    let err = session.set_pose(Some("hit")).unwrap_err();
    let hit = err.check.unwrap();
    assert_eq!(hit["instance"], "unit");
    assert_eq!(hit["press_fits"][0]["status"], "outside_seat");
    assert_eq!(hit["press_fits"][0]["regions"], 2);
    assert_eq!(session.state().details.checks[0]["passed"], true);
    let run = |options: &str| {
        fs::write(
            &asm,
            checked_pair.replace("no_collisions()", &format!("no_collisions({options})")),
        )
        .unwrap();
        compile_file(&asm, &Overrides::new(), None)
            .unwrap_err()
            .check
            .unwrap()
    };
    let sweep = run("sweep:[slide]");
    assert_eq!(sweep["position"], -3.5);
    assert_eq!(sweep["press_fits"][0]["status"], "outside_seat");
    let continuous = run("sweep:[slide],continuous:true");
    assert_eq!(continuous["status"], "unsupported");
    assert_eq!(continuous["path_fraction"], 0.5);
    fs::write(&asm, pair).unwrap();
    let parent = path.join("parent.asm");
    let source = r#"acl 1 assembly "Parent" {
        use group=assembly("main.asm")
        fit seat=pressed(group.unit.pin,group.unit.sleeve,by:0.1 mm)
        check no_collisions()
    }"#;
    fs::write(&parent, source).unwrap();
    let checked = compile_file(&parent, &Overrides::new(), None).unwrap();
    let contact = &checked.details.checks[0]["press_fits"][0];
    assert_eq!(contact["held"], "group.unit.pin");
    assert_eq!(contact["status"], "verified");
    fs::write(&parent, source.replace("unit.pin", "unit.absent")).unwrap();
    let err = compile_file(&parent, &Overrides::new(), None).unwrap_err();
    assert_eq!((err.line, err.column), (3, 9));
    assert!(err.message.contains("group.unit.absent"));
}

#[test]
fn assembly_failure_cannot_be_hidden_by_a_fit_name() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("body.acl"), BASE).unwrap();
    let entry = tmp.path().join("test.asm");
    let program = r#"acl 1 module mechanics assembly "Clash" {
        use base = part("body.acl")
        use fastener = part("body.acl")
        joint a=fixed(world,base.origin,same_way:true)
        joint b=fixed(world,fastener.origin,same_way:true)
        fit pair=threaded(fastener,base)
        check no_collisions(sweep: [])
    }"#;
    for fit in [
        "threaded(fastener,base)",
        "pressed(fastener,base,by:0.4 mm)",
    ] {
        fs::write(&entry, program.replace("threaded(fastener,base)", fit)).unwrap();
        let result = compile_file(&entry, &Overrides::new(), None).unwrap_err();
        assert!(result.message.contains("no_collisions"), "{result}");
        let failed = result.check.unwrap();
        assert_eq!(failed["pairs"][0], "(base, fastener)");
        if fit.starts_with("pressed") {
            let report = &failed["press_fits"][0];
            assert_eq!(report["status"], "unsupported");
            assert!(report["measured_mm"].is_null());
        }
    }
}

#[test]
fn board_and_chip_envelope_enforce_lid_clearance() {
    let path = Path::new("examples/pcb-fit/main.acl");
    let at = |h, pose| compile_file(path, &Overrides::from([("lid_height".into(), h)]), pose);
    let assembly = at(4., None).unwrap();
    assert_eq!(assembly.solid.solids(), 3);
    assert_eq!(
        assembly.details.frames["chip.base"].origin_mm,
        [7., 1., 1.6]
    );
    close(assembly.details.checks[0]["measured"].as_f64().unwrap(), 1.);
    let blocked = at(3.2, None).unwrap_err();
    assert_eq!((blocked.line, blocked.column), (13, 3));
    assert_eq!(blocked.file.as_deref(), Some(path));
    assert!(blocked.message.contains("clearance"));
    assert!(blocked.message.contains("0.2000 mm"));
    let open = at(3.2, Some("open")).unwrap();
    close(open.details.checks[0]["measured"].as_f64().unwrap(), 15.2);
    let mut session = AssemblySession::open(path, &Overrides::new(), None).unwrap();
    let original = session.scene().unwrap();
    let height = |h| Overrides::from([("lid_height".into(), h)]);
    assert_eq!(session.set_parameters(&height(3.2)).unwrap_err(), blocked);
    session.set_parameters(&height(4.5)).unwrap();
    let raised = session.scene().unwrap();
    let delta = raised.changes_since(&original).unwrap();
    assert_eq!(delta.transforms.len(), 1);
    assert_eq!(delta.transforms["lid"][2][3], 4.5);
    assert_eq!(delta.checks.unwrap()[0]["measured"], 1.5);
    session.set_pose(Some("open")).unwrap();
    session.set_parameters(&height(3.2)).unwrap();
    assert_eq!(session.step().unwrap(), open.step().unwrap());
}
