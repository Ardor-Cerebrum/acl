#![cfg(feature = "brep")]

use ardor_cad::{
    Model, Overrides, WarningCode, compile, compile_file,
    mechanics::{AssemblySession, Preview},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{f64::consts::PI, fs};

fn source(s: &str) -> String {
    format!("partdown 3 part \"Trial\" {{ {s} }}")
}
fn part(s: &str) -> Model {
    compile(&source(s), &Overrides::new()).unwrap()
}
fn invalid(s: &str) {
    assert!(compile(&source(s), &Overrides::new()).is_err(), "{s}")
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-5, "{a} vs {b}")
}

#[test]
fn shell_preserves_outer_shape_and_removes_cavity() {
    let blank = "sketch p on xy { cell=rect(14 mm,8 mm) } b=extrude(p,6 mm)";
    for (open, height) in [("", 4.), ("open:b.top,", 5.)] {
        let m = part(&format!("{blank} pocket=shell({open}wall:1 mm)"));
        close(m.solid.volume_mm3(), 14. * 8. * 6. - 12. * 6. * height);
        assert_eq!(m.solid.size_mm(), [14., 8., 6.]);
    }
    let grown = part(&format!(
        "{blank} wall=shell(open:b.top,wall:1,side:outside,except:[[b.left,2]])"
    ));
    close(grown.solid.volume_mm3(), 17. * 10. * 7. - 14. * 8. * 6.);
    invalid(&format!("{blank} x=shell(wall:-1 mm)"));
    invalid(&format!("{blank} x=shell(wall:1,side:both)"));
}

#[test]
fn area_of_a_semi_circle_and_true_ellipse() {
    let half = part(
        "sketch p on xy { curve=path([-4,0],line([4,0]),arc([-4,0],through:[0,4])) } b=extrude(p,5)",
    );
    close(half.solid.volume_mm3(), PI * 40.);
    let oval = part("sketch p on xy { curve=ellipse(10 mm,16 mm) } b=extrude(p,3 mm)");
    close(oval.solid.volume_mm3(), PI * 120.);
    let clipped =
        part("sketch p on xy { curve=ellipse(10,16)-rect(7,20,center:[3.5,0]) } b=extrude(p,3)");
    close(clipped.solid.volume_mm3(), PI * 60.);
    assert!(clipped.details.warnings.is_empty());
    assert!(clipped.step().unwrap().contains("ELLIPSE("));
    let arch = part(
        "sketch p on xy { curve=path([-4,0],line([4,0]),spline([[0,4],[-4,0]]))-rect(2,2) } b=extrude(p,1)",
    );
    assert!((arch.solid.volume_mm3() - (64. / 3. - 2.)).abs() < 8. * 0.002);
    assert!(arch.details.warnings.iter().any(|w| w.contains("0.002 mm")));
    let half = part(
        "sketch p on xy { curve=spline([[4,0],[0,4],[-4,0],[0,-4]]) & rect(4,10,center:[2,0]) } b=extrude(p,1)",
    );
    assert!((half.solid.volume_mm3() - 24.4).abs() < 0.03);
    assert!(half.details.warnings.iter().any(|w| w.contains("0.002 mm")));
    invalid("sketch p on xy { a=spline([[0,0],[4,0]]) } b=extrude(p,1)");
    invalid("sketch p on xy { line=path([0,0],arc([5,0],through:[3,0])) } b=extrude(p,2)");
}

#[test]
fn rounded_arc_starts_keep_the_closing_line_connected() {
    let ring = |outer: f64, inner: f64, explicit: bool| {
        let end = if explicit {
            format!(",line([{outer},0])")
        } else {
            String::new()
        };
        format!(
            "sketch p on xy {{
            curve=path([{outer},0],arc([-4,0],center:[0,0]),
                       line([-{inner},0]),arc([2,0],center:[0,0],way:cw){end})
        }} b=extrude(p,5)"
        )
    };
    for (outer, inner, explicit) in [
        (4.000006, 2., true),
        (4.000007, 2., false),
        (3.999953, 2., true),
        (3.999954, 2., false),
        (4., 2.00005, true),
        (4.00002, 1.99998, true),
    ] {
        let model = part(&ring(outer, inner, explicit));
        let warnings = &model.details.diagnostics;
        let corrections = [(1, outer - 4.), (3, inner - 2.)];
        let expected = corrections.into_iter().filter(|(_, d)| *d != 0.);
        assert_eq!(warnings.len(), expected.clone().count());
        for (w, (segment, delta)) in warnings.iter().zip(expected) {
            assert_eq!(w.code, WarningCode::ArcProjection);
            assert!(
                w.message
                    .contains(&format!("segment {segment} by {:.9} mm", delta.abs()))
            );
        }
        let solid = springrep::step::read_part(model.step().unwrap().as_bytes(), "ring").unwrap();
        assert!(springrep::check::check(&solid).is_empty());
        assert_eq!(solid.vertex_ids().count(), 8);
        close(springrep::measure::volume(&solid), PI * 30.);
    }
    invalid(&ring(4.000051, 2., false));
    invalid(
        "sketch p on xy { s=path([4,0],arc([0,4],center:[0,0]),arc([-4.00002,0],center:[0,0])) } b=extrude(p,1)",
    );
}

#[test]
fn directed_chamfers_and_drafts_change_volume() {
    let m = part(
        "sketch p on xy { a=rect(16,10) } b=extrude(p,9)
        bevel=chamfer(edges(near:[8,0,9]),[1,3],along:b.top)",
    );
    close(m.solid.volume_mm3(), 16. * 10. * 9. - 10. * 1.5);
    let m = part(
        "sketch p on xy { a=rect(12,8) } b=extrude(p,3)
        slope=draft(b.near([6,0,1]),angle:45 deg,from:xy(0))",
    );
    close(m.solid.volume_mm3(), (12. - 1.5) * 8. * 3.);
    let stock = "sketch p on xy { a=rect(16,10) } b=extrude(p,9)";
    let beveled = |op: &str| part(&format!("{stock} new_edge={op}")).solid.volume_mm3();
    close(
        beveled("chamfer(edges(near:[8,0,9]),1,angle:45 deg,along:b.top)"),
        1435.,
    );
    let smooth = beveled("fillet(edges(near:[8,0,9]),[1,2],from:[8,-5,9])");
    close(smooth, 1440. - (1. - PI / 4.) * 10. * (2. + 13. / 35.));
    let g2 = beveled("fillet(edges(near:[8,0,9]),2,continuity:g2,center:1.5)");
    assert!((1431. ..1440.).contains(&g2));
    for op in ["fillet", "chamfer"] {
        let fade = beveled(&format!("{op}(edges(near:[8,0,9]),1,runout:2)"));
        let plain = beveled(&format!("{op}(edges(near:[8,0,9]),1)"));
        assert!(fade > plain && fade < 1440.);
        invalid(&format!("{stock} e={op}(edges(near:[8,0,9]),1,runout:5)"));
    }
    for op in [
        "chamfer(edges(b.end),[1,2])",
        "chamfer(edges(b.end),1,along:b.top)",
        "fillet(edges(b.end),1,along:b.top)",
        "fillet(edges(b.end))",
    ] {
        invalid(&format!(
            "sketch p on xy {{ a=rect(8,8) }} b=extrude(p,5) bevel={op}"
        ));
    }
}

#[test]
fn reversed_vertical_cap_keeps_world_up_and_checks_witness() {
    let p = "sketch s on xz { blank=rect(32,15,center:[0,12]) } body=extrude(s,4,down:true)
        bores=hole(body.end.near([0,4,11]),at:[[4,7],[-6,14]],d:2)
        frame seats=axis(bores,at:body.end)";
    let m = part(p);
    close(m.solid.volume_mm3(), 32. * 15. * 4. - 8. * PI);
    let seats = &m.details.frame_sets["seats"];
    assert_eq!(seats[0].origin_mm, [-4., 4., 7.]);
    assert_eq!(seats[1].origin_mm, [6., 4., 14.]);
    invalid(&p.replace("[0,4,11]", "[0,4,33]"));
    invalid(&p.replace("[-6,14]", "[-18,14]"));
}

#[test]
fn spun_pockets_and_frames_share_the_same_axis_and_count() {
    let src = "sketch s on xy { plate=rect(24,24) } body=extrude(s,4)
        sketch p on xy(4) { pocket=circle(r:1,center:[7,0]) } first=cut(p,depth:2)
        group=spin(first,count:4,about:z)
        frame seats=spin(place(origin:[7,0,4],z:[0,0,1]),count:4,about:z)";
    let m = part(src);
    close(m.solid.volume_mm3(), 24. * 24. * 4. - 8. * PI);
    let seats = &m.details.frame_sets["seats"];
    assert_eq!(seats.len(), 4);
    close(seats[1].origin_mm[1], 7.);
    close(seats[3].origin_mm[1], -7.);
    invalid(&src.replace("spin(first", "spin(plate"));
    let missed = part(&src.replace("on xy(4) { pocket", "on xy(9) { pocket"));
    close(missed.solid.volume_mm3(), 24. * 24. * 4.);
    assert_eq!(
        missed.details.diagnostics[0].code,
        WarningCode::NoMaterialRemoved
    );
    let pattern = "stray=hole(body.top,at:[[0,0],[40,0]],d:2,depth:1)";
    let bores = part(&format!("{src} {pattern}"));
    let expected = m.solid.volume_mm3() - PI;
    close(bores.solid.volume_mm3(), expected);
    assert_eq!(
        bores.details.diagnostics[0].code,
        WarningCode::NoMaterialRemoved
    );
    assert!(bores.details.diagnostics[0].message.contains("stray[1]"));

    let plug = "sketch tip on xy(3) { pin=circle(d:1,center:[40,0]) } plug=extrude(tip,1)";
    let both = part(&format!("{src} {plug} {pattern}"));
    close(both.solid.volume_mm3(), expected);
    assert!(both.details.diagnostics.is_empty());
}

#[test]
fn countersink_angle_controls_removed_material() {
    let m = part(
        "sketch p on xy { box=rect(16,12) } b=extrude(p,8)
        screw=hole(b.top,at:[0,0],d:2,countersink_d:6,countersink_angle:60 deg)",
    );
    let h = 2. * 3_f64.sqrt();
    close(
        m.solid.volume_mm3(),
        16. * 12. * 8. - PI * (8. - h + 13. * h / 3.),
    );
}

#[test]
fn bent_return_includes_the_base_and_an_annular_quarter() {
    let s = "sketch p on xy { blank=rect(32,15) } b=extrude(p,2)
        wall=flange(b.front,12,flush:true)";
    let m = part(s);
    close(
        m.solid.volume_mm3(),
        32. * ((15. - 4.) * 2. + (12. - 4.) * 2. + 3. * PI),
    );
    close(m.solid.size_mm()[2], 12.);
    assert!(!m.details.warnings.is_empty());
    invalid(&s.replace("12,flush", "3,flush"));
    invalid(&s.replace("flush:true", "flush:true,inset:17"));
    let stock =
        "sketch p on xy { blank=rect(32,25) } b=extrude(p,2) drill=hole(b.top,at:[0,3],d:3)";
    for degrees in [30_f64, 60., 90., 120., 150.] {
        let angle = degrees.to_radians();
        let allowance = angle * 2.2;
        let developed = 25. + 14. - 6.4 * (angle / 2.).tan() + allowance;
        let folded =
            format!("{stock} a=flange(b.front,14,flush:true,radius:1.2,k:0.5,angle:{degrees} deg)");
        let body = part(&folded);
        let flat = part(&format!("{folded} f=unfold()"));
        close(
            body.details.metadata["bends"]["a"]["allowance_mm"]
                .as_f64()
                .unwrap(),
            allowance,
        );
        close(flat.solid.size_mm()[1], developed);
        close(flat.solid.volume_mm3(), 2. * (32. * developed - PI * 2.25));
        close(flat.solid.volume_mm3(), body.solid.volume_mm3());
    }
    let pair = format!(
        "{stock} a=flange(b.front,14,flush:true,radius:1.2,k:0.5,angle:60 deg)
                c=flange(a.rim,10,flush:true,radius:2,k:0.5,angle:30 deg)"
    );
    close(
        part(&pair).solid.volume_mm3(),
        part(&format!("{pair} f=unfold()")).solid.volume_mm3(),
    );
    invalid(&pair.replace("0,3", "0,-11"));
    invalid(&pair.replace("angle:30", "angle:180"));
    invalid(&format!("{pair} more=hole(b.top,at:[5,0],d:2) f=unfold()"));
    invalid(&format!("{pair} extra=flange(a.rim,10,flush:true)"));
}

#[test]
fn indexed_formulas_and_manufacturing_options() {
    let s = r#"param variant: count = 1 in 0..2
    let d = [2 mm,6 mm,9 mm][variant]
    let pitch=atan(1)
    let max_speed=90 deg/s
    let torque=0.5 Nm
    check pitch >= 44 deg
    made by laser then "polish edges"
    or made by print(multicolor:true,piece:"clip"), material "PLA", warning "Protect from heat"
    or bought
    com [1 mm,2 mm,0]
    sketch p on xy { disc=circle(d:d) } b=extrude(p,2 mm)"#;
    let m = part(s);
    close(m.solid.volume_mm3(), PI * 18.);
    assert_eq!(
        m.details.metadata["routes"][1]["warning"],
        "Protect from heat"
    );
    assert_eq!(m.details.metadata["routes"][2]["bought"], true);
    assert_eq!(m.details.metadata["center_of_mass_mm"][1], 2.);
    invalid(&s.replace("[variant]", "[7]"));
}

#[test]
fn stl_stock_loads_in_three_encodings_and_rejects_broken_meshes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.part");
    let file = dir.path().join("stock.stl");
    fs::write(
        &path,
        source(r#"b=import("stock.stl",scale:[2,1,3],origin:[2,0,0])"#),
    )
    .unwrap();
    let solid = part("sketch p on xy { box=rect(8,4) } b=extrude(p,3)");
    let bytes = solid.stl().unwrap();
    let mut ascii = String::from("solid block\n");
    for f in bytes[84..].as_chunks::<50>().0 {
        ascii.push_str("facet normal 0 0 0\nouter loop\n");
        for p in f[12..48].as_chunks::<12>().0 {
            ascii.push_str("vertex");
            for x in p.as_chunks::<4>().0 {
                ascii.push_str(&format!(" {}", f32::from_le_bytes(*x)));
            }
            ascii.push('\n');
        }
        ascii.push_str("endloop\nendfacet\n")
    }
    ascii.push_str("endsolid block\n");
    let read = || compile_file(&path, &Overrides::new(), None);
    for data in [
        bytes.clone(),
        ascii.into_bytes(),
        STANDARD.encode(&bytes).into_bytes(),
    ] {
        fs::write(&file, data).unwrap();
        close(read().unwrap().solid.volume_mm3(), 576.);
    }
    let asm = dir.path().join("main.asm");
    fs::write(
        &asm,
        r#"partdown 3 assembly "Stock" { use item = part("sample.part") }"#,
    )
    .unwrap();
    let files = [
        ("main.asm".into(), fs::read_to_string(&asm).unwrap()),
        ("sample.part".into(), fs::read_to_string(&path).unwrap()),
        ("stock.stl".into(), fs::read_to_string(&file).unwrap()),
    ];
    let session =
        AssemblySession::from_sources("main.asm", files.into(), &Overrides::new(), None).unwrap();
    close(session.state().volume_mm3, 576.);
    let scene = session.scene().unwrap();
    let faces = &scene.mesh("item").unwrap().faces;
    assert!(!faces.is_empty());
    assert!(faces.iter().all(|face| face.features == ["b"]));
    let mut broken = bytes.clone();
    broken.truncate(bytes.len() - 50);
    let count = (broken.len() - 84) / 50;
    broken[80..84].copy_from_slice(&(count as u32).to_le_bytes());
    for data in [
        broken,
        bytes[..bytes.len() - 1].to_owned(),
        b"solid x\nendsolid x".to_vec(),
    ] {
        fs::write(&file, data).unwrap();
        assert!(read().is_err());
    }
}

#[test]
fn stl_fold_repair_is_bounded_and_visible_in_strict_mode() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("part.acl");
    let input = dir.path().join("cap.stl");
    let output = dir.path().join("strict.stl");
    fs::write(&path, source(r#"b=import("cap.stl")"#)).unwrap();

    let prism = |offset: f64| {
        use std::fmt::Write;
        let mut stl = String::from("solid cap\n");
        let mut face = |a: [f64; 3], b, c| {
            stl.push_str("facet normal 0 0 0\nouter loop\n");
            for [x, y, z] in [a, b, c] {
                writeln!(stl, "vertex {x} {y} {z}").unwrap();
            }
            stl.push_str("endloop\nendfacet\n");
        };
        let ring = |i: usize, z: f64| {
            let angle = (i % 96) as f64 * PI / 48.;
            [10. * angle.cos(), 10. * angle.sin(), z]
        };
        let top = [0., 0., 2.];
        for i in 0..96 {
            let (a, b) = (ring(i, 0.), ring(i + 1, 0.));
            let (c, d) = (ring(i, 2.), ring(i + 1, 2.));
            face([0.; 3], b, a);
            face(a, b, d);
            face(a, d, c);
            if i == 0 {
                let p = [5., offset, 2.];
                face(top, c, p);
                face(c, d, p);
                face(d, top, p);
            } else {
                face(top, c, d);
            }
        }
        stl.push_str("endsolid cap");
        stl.into_bytes()
    };
    let read = || compile_file(&path, &Overrides::new(), None);
    fs::write(&input, prism(0.1)).unwrap();
    let original = read().unwrap();
    assert!(original.details.warnings.is_empty());
    let folded = prism(-0.0001);
    fs::write(&input, &folded).unwrap();
    let repaired = read().unwrap();
    assert_eq!(repaired.details.warnings.len(), 1);
    assert!(repaired.details.warnings[0].contains("cap.stl"));
    assert!((repaired.solid.volume_mm3() / original.solid.volume_mm3() - 1.).abs() < 0.001);
    assert_eq!(original.stl().unwrap().len(), repaired.stl().unwrap().len());
    let strict = std::process::Command::new(env!("CARGO_BIN_EXE_acl"))
        .arg("build")
        .arg(&path)
        .args(["--strict", "-o"])
        .arg(&output)
        .output()
        .unwrap();
    assert!(!strict.status.success() && !output.exists());
    assert!(String::from_utf8_lossy(&strict.stderr).contains("Repaired STL"));
    assert_eq!(fs::read(&input).unwrap(), folded);
    fs::write(&input, prism(-8.)).unwrap();
    assert!(read().is_err());
}

#[test]
fn collision_inside_travel_is_reported_even_when_both_endpoints_clear() {
    let dir = tempfile::tempdir().unwrap();
    let unit =
        source("sketch p on xy { square=rect(4,4) } b=extrude(p,1) frame seat=place(xy,at:[0,0])");
    fs::write(dir.path().join("unit.part"), unit).unwrap();
    let path = dir.path().join("travel.asm");
    let asm = r#"partdown 3 assembly "Travel" {
        use base=part("unit.part")
        use plate=part("unit.part")
        frame start=place(xy(-5 mm),at:[0,0])
        joint motion=prismatic(start,plate.seat,same_way:true,limit:0..10 mm)
        pose high=[motion:10 mm]
        check no_collisions(sweep:[motion])
    }"#;
    let previewed = |file: &str| {
        Preview::pose(&dir.path().join(file), &Overrides::new(), None)
            .map(|frame| frame.inspect().report())
    };
    for pose in [None, Some("high")] {
        fs::write(&path, asm.replace("sweep:[motion]", "sweep:[]")).unwrap();
        compile_file(&path, &Overrides::new(), pose).unwrap();
        fs::write(&path, asm).unwrap();
        let err = compile_file(&path, &Overrides::new(), pose).unwrap_err();
        assert!(err.message.contains("motion="), "{err}");
    }
    let outer = r#"partdown 3 assembly "Outer" { use inner=assembly("travel.asm") }"#;
    fs::write(dir.path().join("outer.asm"), outer).unwrap();
    for file in ["travel.asm", "outer.asm"] {
        let report = previewed(file).unwrap();
        assert_eq!(report["details"]["checks"][0]["status"], "not_run");
        assert_eq!(report["verification"]["no_collisions"], "not_run");
        assert!(Preview::open(&dir.path().join(file), &Overrides::new(), None).is_err());
    }
    fs::write(&path, asm.replace("xy(-5 mm)", "xy(0 mm)")).unwrap();
    assert_eq!(
        previewed("travel.asm").unwrap_err().check.unwrap()["status"],
        "failed"
    );
    fs::write(&path, asm.replace("xy(-5 mm)", "xy(3 mm)")).unwrap();
    let clear = compile_file(&path, &Overrides::new(), None).unwrap();
    assert_eq!(clear.details.checks[0]["samples"]["motion"], 21);
    assert!(!clear.details.warnings.is_empty());
    let run = |src: &str| {
        fs::write(&path, src).unwrap();
        compile_file(&path, &Overrides::new(), None)
    };
    let short = asm
        .replace("xy(-5 mm)", "xy(-2 mm)")
        .replace("0..10 mm", "0..100 mm");
    run(&short).unwrap();
    let continuous = short.replace("sweep:[motion]", "sweep:[motion],continuous:true");
    let err = run(&continuous).unwrap_err();
    assert!(err.message.contains("path t="), "{err}");
    let mixed = continuous.replace(
        "check no_collisions(",
        "check no_collisions() check no_collisions(",
    );
    fs::write(&path, mixed).unwrap();
    let report = previewed("travel.asm").unwrap();
    assert_eq!(report["details"]["checks"][0]["status"], "passed");
    assert_eq!(report["details"]["checks"][1]["status"], "not_run");
    assert_eq!(report["verification"]["no_collisions"], "not_run");
    assert!(Preview::open(&path, &Overrides::new(), None).is_err());
    let clear = run(&continuous.replace("xy(-2 mm)", "xy(3 mm)")).unwrap();
    assert!(clear.details.checks[0]["intervals"].as_u64().unwrap() > 0);
    assert!(run(&continuous.replace("[motion]", "[]")).is_err());
    let both = asm
        .replace(
            "pose high=[motion:10 mm]",
            "frame left=place(origin:[-5,0,0],z:[1,0,0])
        joint cross=prismatic(left,base.seat,same_way:true,limit:0..10 mm)",
        )
        .replace("[motion]", "[motion,cross]");
    run(&both).unwrap();
    let err = run(&both.replace("sweep:", "continuous:true,sweep:")).unwrap_err();
    assert!(err.message.contains("path t=0.500"), "{err}");
}

#[test]
fn fixed_joint_maps_each_copy_to_its_hole() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("plate.part"),
        source(
            "sketch s on xy { p=rect(24,14) } b=extrude(s,3)
        h=hole(b.top,at:[[4,3],[-8,0]],d:3) frame seats=axis(h,at:b.top)",
        ),
    )
    .unwrap();
    fs::write(
        dir.path().join("pin.part"),
        source(
            "sketch s on xy { p=circle(d:2) } b=extrude(s,4)
        frame base=place(xy,at:[0,0])",
        ),
    )
    .unwrap();
    let path = dir.path().join("project.asm");
    let asm = r#"partdown 3 assembly "Two pins" {
        use plate=part("plate.part")
        use pins=part("pin.part",copies:2)
        joint set=fixed(plate.seats,pins.base,same_way:true,offset_a:[[1,place(xy(2),at:[0,0])]])
    }"#;
    fs::write(&path, asm).unwrap();
    let session = AssemblySession::open(&path, &Overrides::new(), None).unwrap();
    let frames = &session.state().details.frames;
    assert_eq!(frames["pins[0].base"].origin_mm, [4., 3., 3.]);
    assert_eq!(frames["pins[1].base"].origin_mm, [-8., 0., 5.]);
    let scene = session.scene().unwrap();
    assert_eq!(scene.transforms["pins[1]"][2][3], 5.);
    let seats = &scene.assets.joints["set"].connections;
    assert_eq!(seats.len(), 2);
    assert_eq!(seats[1].parent, "plate.seats[1]");
    assert_eq!(seats[1].child, "pins[1].base");
    for invalid in [
        asm.replace("copies:2", "copies:3"),
        asm.replace("[[1,", "[[2,"),
    ] {
        fs::write(&path, invalid).unwrap();
        assert!(compile_file(&path, &Overrides::new(), None).is_err());
    }
}

#[test]
fn surface_cut_partitions_the_block_at_the_sampled_paraboloid() {
    let s = include_str!("../examples/crown.acl");
    let pad = |s: &str| compile(s, &Overrides::new()).unwrap();
    let m = pad(s);
    close(m.solid.volume_mm3(), 261.76);
    assert!(!m.stl().unwrap().is_empty());
    assert!(m.details.warnings.is_empty());
    let curved = pad(&s.replace("drop * u * u", "drop * u * u * u * u"));
    assert!(
        curved
            .details
            .warnings
            .iter()
            .any(|w| w.contains("interpolant"))
    );
    let other = pad(&s.replace("[0, 0, 1]", "[0, 0, -1]"));
    close(m.solid.volume_mm3() + other.solid.volume_mm3(), 480.);
    let dense = pad(&s.replace("count: 5", "count: 6"));
    close(dense.solid.volume_mm3(), 261.76);
    for wrong in [
        s.replace("count: 5", "count: 1"),
        s.replace("count: 7", "count: 7000"),
        s.replace("5 mm * u", "1 mm * u"),
        s.replace("[0, 0, 1]", "[0, 0, 0]"),
    ] {
        assert!(compile(&wrong, &Overrides::new()).is_err());
    }
}

#[test]
fn skin_uses_grid_order_and_normal_thickness() {
    let grid = "let g=[[[0,0,0],[0,3,0]],[[3,0,4],[3,3,4]],[[9,0,12],[9,3,12]]]";
    let s = format!("{grid} face=skin(g,thick:5,side:inside)");
    let m = part(&s);
    close(m.solid.volume_mm3(), 15. * 3. * 5.);
    for (actual, wanted) in m.solid.size_mm().into_iter().zip([13., 3., 15.]) {
        close(actual, wanted);
    }
    let block = "sketch p on xy { a=rect(10,10) } b=extrude(p,4)";
    let cut = part(&format!(
        "{block} c=cut(skin:[[[0,0,4],[0,2,4]],[[3,0,4],[3,2,4]]],thick:1)"
    ));
    close(cut.solid.volume_mm3(), 394.);
    let outer = part(&s.replace("inside", "outside"));
    close(outer.solid.volume_mm3(), m.solid.volume_mm3());
    invalid(&s.replace("inside", "both"));
    let warped = part(&s.replace("[3,3,4]", "[3,3,5]"));
    assert!(
        warped
            .details
            .warnings
            .iter()
            .any(|w| w.contains("normal offset"))
    );
    assert!(!warped.stl().unwrap().is_empty());
    invalid(&s.replace("[3,0,4]", "[12,0,16]"));

    let parabola = "skin([[[-5,0,0],[-5,3,0]],[[0,0,1],[0,3,1]],[[5,0,0],[5,3,0]]],thick:1)";
    let sheet = part(&format!("face={parabola}"));
    let slope: f64 = 0.4;
    let arc = 5. * (slope.hypot(1.) + slope.asinh() / slope);
    assert!((sheet.solid.volume_mm3() - 3. * (arc - slope.atan())).abs() < 0.003);
    let outside = parabola.replace("thick:1", "thick:1,side:outside");
    let checked = format!("face={outside} check thickness(face.surface,face.inner)>=0.99 mm");
    let m = part(&checked);
    assert!((m.solid.volume_mm3() - 3. * (arc + slope.atan())).abs() < 0.003);
    assert_eq!(m.details.checks[0]["kind"], "thickness");
    assert_eq!(m.details.checks[0]["symbol"], "mm");
    invalid(&checked.replace("0.99", "1.01"));
    invalid(&format!("face={}", parabola.replace("thick:1", "thick:15")));
}

#[test]
fn regular_and_bold_lettering_have_distinct_outlines() {
    let s = r#"sketch p on xy { mark=text("u",font:sans,height:5) } raised=extrude(p,1)"#;
    let regular = part(s);
    let bold = part(&s.replace("sans", "bold"));
    assert!(regular.solid.volume_mm3() < bold.solid.volume_mm3());
    assert!(regular.details.warnings.is_empty());
    invalid(&s.replace("sans", "missing"));
}

#[test]
fn split_preserves_both_volumes_and_the_selected_side() {
    let src = "sketch p on xy { b=rect(6,4) } slab=extrude(p,10)
        split_at=split(by:xy(3),half:0)
        color slab.near([0,0,2]) \"#ffaa44\"";
    let a = part(src);
    let b = part(&src.replace("half:0", "half:1"));
    close(a.solid.volume_mm3(), 72.);
    close(a.solid.volume_mm3() + b.solid.volume_mm3(), 240.);
    for (side, expected) in [("above", 72.), ("below", 168.)] {
        let trimmed = part(&src.replace("split(by:xy(3),half:0)", &format!("cut({side}:xy(3))")));
        close(trimmed.solid.volume_mm3(), expected);
    }
    invalid(&src.replace("split(by:xy(3),half:0)", "cut(above:xy(3),below:xy(6))"));
    let trim = part(&src.replace("split(by:xy(3),half:0)", "cut(above:xy(10))"));
    close(trim.solid.volume_mm3(), 240.);
    assert_eq!(
        trim.details.diagnostics[0].code,
        WarningCode::NoMaterialRemoved
    );
    assert_eq!(a.details.metadata["color_points"][0]["near_mm"][2], 2.);
    invalid(&src.replace("half:0", "half:2"));
    invalid(&src.replace("xy(3)", "xy(-1)"));
}

#[test]
fn mirrored_loft_removes_material_even_when_faces_keep_the_source_name() {
    let src = "sketch s on xy { p=rect(30,20) } blank=extrude(s,5)
        sketch low on xy(-1) { a=circle(d:4,center:[6,0]) }
        sketch high on xy(6) { b=circle(d:2,center:[6,0]) }
        bore=cut(loft:[low,high])";
    let removed = 3000. - part(src).solid.volume_mm3();
    let pair = part(&format!("{src} other=mirror(bore,across:yz)"));
    assert!(removed > 0.);
    close(pair.solid.volume_mm3(), 3000. - 2. * removed);
    assert!(pair.details.diagnostics.is_empty());
}

#[test]
fn ruled_cutter_needs_matching_rails_and_a_closed_loop() {
    let src = "sketch p on xy { outline=rect(6,4) } slab=extrude(p,10)
        let a=[[-1,-1,-1],[-1,-1,11]]
        let b=[[1,-1,-1],[1,-1,11]]
        let c=[[1,1,-1],[1,1,11]]
        let d=[[-1,1,-1],[-1,1,11]]
        pocket=cut(sew:[[a,b],[b,c],[c,d],[d,a]])";
    close(part(src).solid.volume_mm3(), 200.);
    invalid(&src.replace(",[d,a]", ""));
    invalid(&src.replace("[1,-1,-1],", ""));
}

#[test]
fn named_pose_drives_a_nested_joint_and_leaves_other_instances_alone() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("unit.part"),
        source(
            "sketch s on xy { b=rect(8,4) } blank=extrude(s,2)
        frame base=place(xy,at:[0,0])",
        ),
    )
    .unwrap();
    let child = r#"partdown 3 assembly "Lift" {
        use unit=part("unit.part")
        joint rise=prismatic(world,unit.base,same_way:true,limit:-1..8 mm)
        use stop=part("unit.part")
        frame seat=place(origin:[0,0,-3],z:[0,0,1])
        joint anchor=fixed(seat,stop.base,same_way:true)
        check clearance(stop,unit) >= 1 mm
    }"#;
    fs::write(dir.path().join("lift.asm"), child).unwrap();
    let parent = r#"partdown 3 assembly "Bench" {
        use left=assembly("lift.asm")
        use right=assembly("lift.asm")
        frame end=place(xy,at:[20,0])
        joint mount=fixed(end,right.world,same_way:true)
        pose high=[right.rise:6 mm]
    }"#;
    let path = dir.path().join("main.asm");
    fs::write(&path, parent).unwrap();
    let m = compile_file(&path, &Overrides::new(), Some("high")).unwrap();
    assert_eq!(m.details.frames["left.unit.base"].origin_mm, [0., 0., 0.]);
    assert_eq!(m.details.frames["right.unit.base"].origin_mm, [20., 0., 6.]);
    close(m.solid.size_mm()[2], 11.);
    assert_eq!(m.details.checks.len(), 2);
    assert_eq!(m.details.checks[0]["instance"], "left");
    assert_eq!(m.details.checks[1]["instance"], "right");
    assert_eq!(m.details.checks[0]["measured"], 1.);
    assert_eq!(m.details.checks[1]["measured"], 7.);
    assert_eq!(m.details.metadata["joints"][0]["name"], "mount");
    assert_eq!(m.details.checks[1]["file"], "lift.asm");
    let mut session = AssemblySession::open(&path, &Overrides::new(), Some("high")).unwrap();
    let rejected = Overrides::from([("right.rise".into(), 3.), ("left.rise".into(), 9.)]);
    let err = session.set_joints(&rejected).unwrap_err();
    assert_eq!(err.file, Some(dir.path().join("lift.asm")));
    assert_eq!((err.line, err.column), (3, 9));
    assert_eq!(err.import_chain, std::slice::from_ref(&path));
    let state = session
        .set_joints(&Overrides::from([("left.rise".into(), 4.)]))
        .unwrap();
    assert_eq!(
        state.details.frames["left.unit.base"].origin_mm,
        [0., 0., 4.]
    );
    assert_eq!(
        state.details.frames["right.unit.base"].origin_mm,
        [20., 0., 6.]
    );
    let joints = &state.details.metadata["joints"];
    assert_eq!(joints[1]["name"], "left.rise");
    assert_eq!(joints[1]["parent"], "left.world");
    assert_eq!(joints[1]["child"], "left.unit.base");
    assert_eq!(joints[1]["travel_mm"], 4.);
    assert_eq!(joints[3]["name"], "right.rise");
    assert_eq!(joints[3]["travel_mm"], 6.);
    assert_eq!(state.details.checks[0]["measured"], 5.);
    assert_eq!(state.details.checks[1]["measured"], 7.);
    session.set_pose(Some("high")).unwrap();
    assert_eq!(session.state().details.checks, m.details.checks);
    let design = ardor_cad::Design::Mechanics(Box::new(m));
    assert_eq!(design.inspect().verification()["clearance"], "not_run");
    for side in ["left", "right"] {
        let drive = Overrides::from([(format!("{side}.rise"), -0.5)]);
        let err = session.set_joints(&drive).unwrap_err();
        assert_eq!(err.check.as_ref().unwrap()["instance"], side);
        assert_eq!(err.file, Some(dir.path().join("lift.asm")));
    }
    close(session.state().size_mm[2], 11.);
    for id in ["right.missing", "lost.rise", "mount"] {
        assert!(
            session
                .set_joints(&Overrides::from([(id.into(), 2.)]))
                .is_err()
        );
    }
    for bad in [
        "right.rise:10 mm",
        "left.missing:3 mm",
        "lost.rise:2 mm",
        "right.rise:2 deg",
    ] {
        fs::write(&path, parent.replace("right.rise:6 mm", bad)).unwrap();
        assert!(compile_file(&path, &Overrides::new(), None).is_err());
    }
    dir.close().unwrap();
    session.set_pose(None).unwrap();
    close(session.state().size_mm[2], 5.);
    assert_eq!(session.state().details.checks[1]["measured"], 1.);
}

#[test]
fn polygon_side_is_numbered_before_rounding_and_winding_changes() {
    for outline in ["[[0,0],[12,0],[12,6],[0,6]]", "[[12,0],[0,0],[0,6],[12,6]]"] {
        let p = format!(
            "sketch s on xy {{ shape=polygon({outline}) }} b=extrude(s,4)
            slope=chamfer(edges(b.top,b.side(edge[0])),1)"
        );
        close(part(&p).solid.volume_mm3(), 282.);
        invalid(&p.replace("edge[0]", "edge[4]"));
    }
}

#[test]
fn plot_has_a_local_variable_and_circular_spread_honours_margin() {
    let p = part(
        "let v=6 mm
        let pts=plot(v,from:-2 mm,to:2 mm,count:3,at:[v,0])
        sketch p on xy { b=rect(12,v) } block=extrude(p,4)
        screws=hole(block.top,at:pts,d:1)",
    );
    close(p.solid.volume_mm3(), 288. - 3. * PI);
    let c = part(
        "sketch p on xy { b=rect(12,12) } block=extrude(p,4)
        screws=hole(block.top,at:spread(circle(d:10),margin:1,step:4),d:1)",
    );
    close(c.solid.volume_mm3(), 576. - 5. * PI);
}

#[test]
fn drill_positions_use_outward_cap_axes() {
    for (plane, centre, point, expected) in [
        ("yz", "-12,7", "12,7", [0., -12., 7.]),
        ("xz", "-12,7", "12,7", [-12., 0., 7.]),
        ("xy", "12,-7", "12,7", [12., -7., 0.]),
    ] {
        let m = part(&format!(
            "sketch s on {plane} {{ a=rect(8,8,center:[{centre}]) }}
         b=extrude(s,4) hole_a=hole(b.start,at:[{point}],d:2)
         frame axis_a=axis(hole_a,at:b.start)
         frame surface=place(b.start,at:[{point}])"
        ));
        close(m.solid.volume_mm3(), 256. - 4. * PI);
        for id in ["axis_a", "surface"] {
            assert_eq!(m.details.frames[id].origin_mm, expected);
        }
    }
    let m = part(
        "sketch p on xy { b=rect(8,8,center:[2,10]) } base=extrude(p,4,down:true)
          sketch s on base.end { bore=circle(d:2,center:[2,-10]) } drill=cut(s)",
    );
    close(m.solid.volume_mm3(), 256. - 4. * PI);
}

#[test]
fn variable_shell_offsets_override_positive_surviving_walls_only() {
    let base = "sketch p on xy { blank=rect(30,20) } b=extrude(p,10)";
    let shell = |v: &str| format!("{base} h=shell(open:b.bottom,wall:2,except:[{v}])");
    let s = part(&shell("[b.top,3]"));
    close(s.solid.volume_mm3(), 6000. - 26. * 16. * 7.);
    for v in [
        "[b.top,-1]",
        "[b.bottom,3]",
        "[b.top,2],[b.top,3]",
        "[b.top]",
        "[b.missing,2]",
        "[b.top,90 deg]",
    ] {
        invalid(&shell(v))
    }
}

#[test]
fn mirror_component_keeps_both_copies_and_revolute_drive_independent() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(
        tmp.path().join("piece.part"),
        source(
            "sketch p on xy { a=rect(4,6,center:[6,0]) }
     b=extrude(p,4) h=hole(b.top,at:[[5,1],[7,-1]],d:1)
     color b.top \"#12ab34\"
     frame seats=axis(h,at:b.top)
     frame origin=place(origin:[0,0,0],z:[0,0,1],x:[0,1,0])
     frame pin=place(origin:[6,0,1],z:[1,0,0],x:[0,1,0])",
        ),
    )
    .unwrap();
    let entry = tmp.path().join("test.asm");
    let base = r#"partdown 3 assembly "Sides" {
        use drive=part("piece.part")
        use limb=part("piece.part",mirror:yz)
        joint turn=revolute(drive.origin,limb.origin,same_way:true,motor:drive,limit:-90..90 deg,at:0 deg)
        pose raised=[turn:90 deg]
        check no_collisions()
    }"#;
    let build = |s: &str, pose: Option<&str>| {
        fs::write(&entry, s).unwrap();
        compile_file(&entry, &Overrides::new(), pose)
    };
    fs::write(&entry, base).unwrap();
    let mut session = AssemblySession::open(&entry, &Overrides::new(), None).unwrap();
    let m = session.state();
    let volume = m.volume_mm3;
    close(m.size_mm[0], 16.);
    assert_eq!(m.details.frames["drive.pin"].origin_mm, [6., 0., 1.]);
    assert_eq!(m.details.frames["limb.pin"].origin_mm, [-6., 0., 1.]);
    assert_eq!(m.details.frames["limb.pin"].z, [-1., 0., 0.]);
    assert_eq!(m.details.frames["limb.seats[1]"].origin_mm, [-7., -1., 4.]);
    assert_eq!(m.details.metadata["joints"][0]["motor"], "drive");
    let rest = session.scene().unwrap();
    assert_eq!(rest.assets.geometries.len(), 1);
    assert_eq!(rest.assets.instances["limb"].mirror.as_deref(), Some("yz"));
    let faces = &rest.mesh("limb").unwrap().faces;
    assert!(
        faces
            .iter()
            .any(|face| face.color.as_deref() == Some("#12ab34"))
    );
    assert!(faces.iter().any(|face| face.color.is_none()));
    assert_eq!(rest.transforms["drive"][0][0], 1.);
    assert_eq!(rest.transforms["limb"][0][0], -1.);
    session.set_pose(Some("raised")).unwrap();
    let moved = session.scene().unwrap();
    let delta = moved.changes_since(&rest).unwrap();
    assert_eq!(delta.transforms.len(), 1);
    close(delta.transforms["limb"][1][0], -1.);
    let raised = build(base, Some("raised")).unwrap();
    close(raised.solid.volume_mm3(), volume);
    close(raised.details.frames["limb.pin"].origin_mm[1], -6.);
    assert!(build(&base.replace("motor:drive", "motor:missing"), None).is_err());
    assert!(build(&base.replace("mirror:yz", "mirror:nope"), None).is_err());
}

#[test]
fn thread_engagement_leaves_the_head_axis_and_bore_depth_checked() {
    let tmp = tempfile::tempdir().unwrap();
    let body = "sketch a on xy { p=rect(20,20) } base=extrude(a,12)
              tap=hole(base.top,at:[0,0],d:2.5,depth:8)
              frame start=place(base.top,at:[0,0])";
    let bolt = "sketch a on xy { p=circle(d:5) } head=extrude(a,2)
              sketch b on xy { rod=circle(d:3) } shaft=extrude(b,6,down:true)
              frame seat=place(origin:[0,0,0],z:[0,0,1])";
    let asm = r#"partdown 3 assembly "Contact" {
        use work=part("work.part")
        use screw=part("bolt.part")
        joint put=fixed(work.start,screw.seat,same_way:true)
        fit threads=threaded(screw,work)
        check no_collisions()
    }"#;
    let entry = tmp.path().join("check.asm");
    let run = |p: &str, a: &str| {
        fs::write(tmp.path().join("work.part"), source(p)).unwrap();
        fs::write(tmp.path().join("bolt.part"), source(bolt)).unwrap();
        fs::write(&entry, a).unwrap();
        compile_file(&entry, &Overrides::new(), None)
    };
    for name in ["screw", "z_screw"] {
        let ok = run(body, &asm.replace("screw", name)).unwrap();
        let hit = &ok.details.checks[0]["thread_engagements"][0];
        assert_eq!(hit["fastener"], name);
        assert_eq!(hit["recipient"], "work");
        close(
            hit["shared_mm3"].as_f64().unwrap(),
            PI * 6. * (1.5_f64.powi(2) - 1.25_f64.powi(2)),
        );
        close(
            ok.solid.volume_mm3(),
            4800. + PI * (2. * 2.5_f64.powi(2) + 6. * 1.5_f64.powi(2) - 8. * 1.25_f64.powi(2)),
        );
    }
    let pressed = asm.replace("threaded(screw,work)", "pressed(screw,work,by:0.5 mm)");
    let ok = run(body, &pressed).unwrap();
    let seat = &ok.details.checks[0]["press_fits"][0];
    assert_eq!(seat["status"], "verified");
    assert_eq!(seat["held"], "screw");
    assert_eq!(seat["holder"], "work");
    close(seat["measured_mm"].as_f64().unwrap(), 0.5);
    let err = run(body, &pressed.replace("0.5 mm", "0.4 mm")).unwrap_err();
    let check = err.check.unwrap();
    assert_eq!(check["press_fits"][0]["status"], "excess");
    assert_eq!(check["press_fits"][0]["declared_mm"], 0.4);
    assert_eq!(check["pairs"][0], "(screw, work)");
    for (p, a) in [
        (
            body.to_owned(),
            asm.replace("fit threads=threaded(screw,work)", ""),
        ),
        (
            body.replace("base.top,at:[0,0],d", "base.top,at:[0.2,0],d"),
            asm.to_owned(),
        ),
        (body.replace("depth:8", "depth:4"), asm.to_owned()),
        (body.replace("d:2.5", "d:1"), asm.to_owned()),
        (
            body.to_owned(),
            asm.replace("same_way:true", "same_way:true,gap:-1"),
        ),
    ] {
        let err = run(&p, &a).unwrap_err();
        assert!(err.message.contains("no_collisions failed"), "{err}");
    }
}

#[test]
fn rounded_grid_shell_keeps_the_opening_and_scales_its_inner_fillet() {
    let m=part("sketch s on xy { a=rect(34,28,corner:6) } stock=extrude(s,20)
        let grid=plot(v,from:-1,to:1,count:3,at:plot(u,from:-1,to:1,count:3,at:[22 mm*u,21 mm*v,15 mm]))
        surface=cut(surface:grid,toward:[0,0,1])
        rim=fillet(edges(surface),3)
        shell_a=shell(open:stock.bottom,wall:1)");
    let solid = |w, h, r, z, d| {
        part(&format!(
            "sketch s on xy {{ a=rect({w},{h},corner:{r}) }}
        a=extrude(s,{z}) rim=fillet(edges(a.top),{d})"
        ))
        .solid
        .volume_mm3()
    };
    close(
        m.solid.volume_mm3(),
        solid(34, 28, 6, 15, 3) - solid(32, 26, 5, 14, 2),
    );
    assert_eq!(m.solid.solids(), 1);
}

#[test]
fn helical_fits_check_both_profiles_after_placement() {
    let dir = tempfile::tempdir().unwrap();
    let male = r#"sketch s on xy { face=circle(r:3) } b=extrude(s,8)
         t=thread(b.sides,from:b.top,pitch:1,length:6,class:"6g",runout:1.5)
         frame seat=place(xy(4),at:[0,0])"#;
    let female = r#"sketch s on xy { face=rect(12,12) } b=extrude(s,4)
         h=hole(b.top,at:[0,0],thread:"M6",modeled:true,class:"6H")
         frame seat=place(xy,at:[0,0])"#;
    let pair = r#"acl 1 assembly "Threaded fit" {
         use bolt=part("bolt.acl")
         use nut=part("nut.acl")
         joint j=fixed(nut.seat,bolt.seat,same_way:true,angle:157.5 deg)
         fit contact=threaded(bolt,nut,min_engagement:3 mm)
         check no_collisions()
    }"#;
    let path = dir.path().join("pair.acl");
    fs::write(dir.path().join("nut.acl"), source(female)).unwrap();
    let run = |s: &str, asm: &str| {
        fs::write(dir.path().join("bolt.acl"), source(s)).unwrap();
        fs::write(&path, asm).unwrap();
        compile_file(&path, &Overrides::new(), None)
    };
    let assembled = run(male, pair).unwrap();
    let fit = &assembled.details.metadata["relationships"]["contact"]["engagement"];
    close(fit["turns"].as_f64().unwrap(), 4.);
    close(fit["diametral_clearance_mm"].as_f64().unwrap(), 0.026);
    for (s, asm, reason) in [
        (male.to_owned(), pair.replace("157.5", "154.5"), "phase"),
        (
            male.to_owned(),
            pair.replace("3 mm", "5 mm"),
            "insufficient",
        ),
        (
            male.to_owned(),
            pair.replace("min_engagement", "pitch:1.25,min_engagement"),
            "pitch",
        ),
        (
            male.replace("runout:", "hand:left,runout:"),
            pair.to_owned(),
            "hand",
        ),
        (
            male.replace("at:[0,0]", "at:[0.2,0]"),
            pair.to_owned(),
            "coaxial",
        ),
    ] {
        let Err(err) = run(&s, &asm) else {
            panic!("unverified {reason}")
        };
        assert!(err.message.contains(reason), "{err}");
    }
}
