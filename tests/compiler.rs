#![cfg(feature = "brep")]
use ardor_cad::{Model, Overrides, compile};
use std::f64::consts::PI;

const PAD: &str = include_str!("../examples/pad.acl");
const WASHER: &str = include_str!("../examples/washer.part");
const JIG: &str = include_str!("../examples/jig.acl");
const V2: &str = include_str!("../examples/jig-v2.part");
const V3: &str = include_str!("../examples/jig-v3.part");

fn model(s: &str) -> Model {
    compile(s, &Overrides::new()).unwrap()
}
fn reject(s: &str, reason: &str) {
    let e = compile(s, &Overrides::new()).unwrap_err();
    assert!(e.message.contains(reason), "{e} should mention {reason}");
}
fn near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-8, "{actual} != {expected}");
}

#[test]
fn three_headers_produce_the_same_solid() {
    let acl = model(JIG);
    assert_eq!(acl.solid.size_mm(), [44., 18., 6.]);
    assert_eq!(acl.solid.drilled_holes(), Some(2));
    near(
        acl.solid.volume_mm3(),
        6. * (44. * 18. - 4. * (4. - PI) - 2. * PI * 2.5 * 2.5),
    );
    for (source, dialect) in [(V2, "partdown 2"), (V3, "partdown 3")] {
        let part = model(source);
        assert_eq!(part.dialect, dialect);
        assert_eq!(acl.step().unwrap(), part.step().unwrap());
        assert_eq!(acl.stl().unwrap(), part.stl().unwrap());
    }
}

#[test]
fn dimensional_overrides_recompute_dependent_geometry() {
    let overrides = Overrides::from([("pitch".into(), 20.), ("height".into(), 9.)]);
    for src in [JIG, V2, V3] {
        let part = compile(src, &overrides).unwrap();
        assert_eq!(part.solid.size_mm(), [34., 18., 9.]);
        assert_eq!(part.parameters[0].value, 20.);
        assert_eq!(part.parameters[0].label.as_deref(), Some("Hole spacing"));
        assert!(part.stl().is_ok());
    }
    let mut session =
        ardor_cad::DesignSession::open(std::path::Path::new("examples/jig.acl"), &overrides, None)
            .unwrap();
    let sizes = |name: &str, n| Overrides::from([(name.into(), n)]);
    let edit = session.set_parameters(&sizes("pitch", 24.)).unwrap();
    assert_eq!(
        edit.inspect().report()["size_mm"],
        serde_json::json!([38., 18., 9.])
    );
    let last = edit.export(ardor_cad::Format::Step).unwrap();
    for invalid in [
        sizes("pitch", 0.),
        sizes("pitch", f64::NAN),
        sizes("typo", 2.),
    ] {
        assert!(session.set_parameters(&invalid).is_err());
        assert_eq!(
            session.design().export(ardor_cad::Format::Step).unwrap(),
            last
        );
    }
}

#[test]
fn lengths_and_ranges_use_millimetres() {
    let m = model(WASHER);
    near(m.solid.volume_mm3(), (100. - 9.) * PI * 2.);
    assert_eq!(m.parameters[0].range, Some([10., 40.]));
    assert_eq!(m.solid.size_mm(), [20., 20., 2.]);
    let changed = compile(WASHER, &Overrides::from([("outer".into(), 15.)])).unwrap();
    assert_eq!(changed.solid.size_mm(), [15., 15., 2.]);
    let expr = PAD.replace("24 mm", "(1 inch + 2 * 1 cm) / 2");
    near(model(&expr).solid.size_mm()[0], 22.7);
    // An explicit sketch centre takes the general feature path.
    for source in [
        PAD.to_owned(),
        PAD.replace("sketch plan", "color \"#456782\" sketch plan"),
        PAD.replace("12 mm)", "12 mm, center: [0,0])"),
    ] {
        let rect = |width: &str| source.replace("rect(width", &format!("rect({width}"));
        for width in ["width + 2", "2 + width", "width + 2 mm"] {
            near(model(&rect(width)).solid.size_mm()[0], 26.);
        }
        near(
            model(&rect("width + 0 * cos(30 deg)")).solid.size_mm()[0],
            24.,
        );
        reject(&rect("width / 2 mm"), "ratio");
        reject(&rect("width + width / 2 mm"), "incompatible units");
        reject(
            &source.replace("width = 24 mm", "width: length = 24 mm / 1 mm"),
            "ratio",
        );
        reject(&source.replace("12..50", "(12 mm / 1 mm)..50"), "ratio");
    }
}

#[test]
fn invalid_values_do_not_silently_change_the_design() {
    for (key, value) in [
        ("typo", 12.),
        ("width", 11.),
        ("width", 51.),
        ("width", f64::NAN),
    ] {
        assert!(compile(PAD, &Overrides::from([(key.into(), value)])).is_err());
    }
    reject(&PAD.replace("24 mm", "24 mm / 0"), "division by zero");
    reject(
        &PAD.replace(
            "param width = 24 mm in 12..50 mm",
            "param width: ratio = 24",
        ),
        "ratio",
    );
    reject(&PAD.replace("24 mm", "24 mm * 1 mm"), "area");
    reject(
        &PAD.replace("param width", "param width: ratio"),
        "incompatible units",
    );
    reject(&PAD.replace("24 mm", "2 mm"), "outside range");
    reject(&PAD.replace("12..50", "50..12"), "invalid parameter range");
    reject(
        &PAD.replace(
            "param width = 24 mm in 12..50 mm",
            "param width: count = 3.5",
        ),
        "invalid count",
    );
    reject(
        &PAD.replace("rect(width", "rect(unknown"),
        "unknown dimension",
    );
    reject(&PAD.replace("body =", "width ="), "duplicate name");
}

#[test]
fn rejects_partial_and_unsupported_programs_with_source_locations() {
    reject(&PAD.replace("acl 1", "partdown 4"), "expected acl");
    let unlinked = PAD.replace("acl 1", "acl 1 module custom");
    let err = compile(&unlinked, &Overrides::new()).unwrap_err();
    assert_eq!(err.code, ardor_cad::ErrorCode::InvalidSelection);
    assert_eq!((err.line, err.column), (1, 14));
    assert!(err.choices.contains(&"mechanics".to_owned()));
    reject(
        &PAD.replace("acl 1", "partdown 2"),
        "explicit parameter type",
    );
    reject(&PAD.replace("part ", "assembly "), "expected 'part'");
    reject(&format!("{PAD} trailing"), "unexpected input");
    reject(&PAD.replace("Pad\"", "Pad"), "unterminated string");
    let text = PAD.replace("extrude", "invalid_feature");
    let err = compile(&text, &Overrides::new()).unwrap_err();
    assert_eq!((err.line, err.column), (5, 10));
    assert!(err.message.contains("invalid_feature"));
    for (i, _) in PAD.char_indices() {
        if i <= PAD.rfind('}').unwrap() {
            assert!(compile(&PAD[..i], &Overrides::new()).is_err());
        }
    }
}

#[test]
fn rejects_unbounded_sources_and_nested_expressions() {
    reject(&" ".repeat(1024 * 1024 + 1), "1 MiB");
    reject(&"+ ".repeat(100_001), "too many tokens");
    reject(
        &PAD.replace("24 mm", &format!("{}24 mm", "-".repeat(1000))),
        "nesting",
    );
}

#[test]
fn cuts_respect_edges_and_rounded_corners() {
    reject(&JIG.replace("corner: 2", "corner: 9"), "corner");
    reject(&JIG.replace("at: holes", "at: [20,0]"), "boundary");
    reject(
        &JIG.replace("at: holes, d: dia", "at: [21.4,8.4], d: 1"),
        "boundary",
    );
    reject(&JIG.replace("at: holes", "at: [[-1,0],[1,0]]"), "overlap");
    reject(&JIG.replace("plate.top", "unknown.top"), "expected 'plate'");
    reject(&WASHER.replace("[0, 0]", "[7,0]"), "boundary");
    reject(&PAD.replace("plan, 4", "plan, -4"), "extrusion");
}

#[test]
fn step_preserves_analytic_surfaces_and_encodes_user_text() {
    let step = model(&WASHER.replace("Washer", "Шайба ');"))
        .step()
        .unwrap();
    assert!(step.starts_with("ISO-10303-21;"));
    assert_eq!(step.matches("=MANIFOLD_SOLID_BREP(").count(), 1);
    assert_eq!(step.matches("=CYLINDRICAL_SURFACE(").count(), 4);
    assert_eq!(step.matches("=PLANE(").count(), 2);
    assert!(step.is_ascii());
    assert!(step.ends_with("END-ISO-10303-21;\n"));
}

// Integrate the signed tetrahedra of the actual binary export, independent
// of the analytic volume implementation.
fn stl_volume(bytes: &[u8]) -> f64 {
    let count = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
    assert_eq!(bytes.len(), 84 + 50 * count);
    let mut v = 0.;
    for face in bytes[84..].as_chunks::<50>().0 {
        let n =
            |i: usize| f32::from_le_bytes(face[12 + 4 * i..16 + 4 * i].try_into().unwrap()) as f64;
        v += n(0) * (n(4) * n(8) - n(5) * n(7))
            + n(1) * (n(5) * n(6) - n(3) * n(8))
            + n(2) * (n(3) * n(7) - n(4) * n(6));
    }
    v / 6.
}

#[test]
fn stl_is_oriented_and_close_to_analytic_volume() {
    for source in [PAD, JIG, WASHER] {
        let m = model(source);
        let vol = stl_volume(&m.stl().unwrap());
        assert!((vol / m.solid.volume_mm3() - 1.).abs() < 0.001);
    }
}

#[test]
fn multiple_rows_of_bores_produce_a_closed_mesh() {
    let part = JIG.replace(
        "at: holes, d: dia)",
        "at: [[-10,-4], [0,-4], [10,-4]], d: dia)
         second = hole(plate.top, at: [[-10,4], [0,4], [10,4]], d: 4 mm)",
    );
    reject(&part.replace("[0,4]", "[0,0]"), "overlap");
    let reverse = part.replace("second = hole(plate.top", "second = hole(plate.bottom");
    reject(&reverse, "overlap");
    reject(&reverse.replace(",4]", ",-0.5]"), "touch");
    let framed = reverse.replace("second =", "frame seat = place(plate.top) second =");
    reject(&framed.replace(",4]", ",-0.5]"), "touch");
    let other_side = framed.replace(",4]", ",-4]");
    let centred = model(&other_side.replace("plan, height)", "plan, height, both: true)"));
    assert_eq!(centred.solid.drilled_holes(), Some(6));
    assert_eq!(centred.details.frames["seat"].origin_mm, [0., 0., 3.]);
    let from_below = model(&other_side);
    let model = model(&part);
    assert_eq!(from_below.step().unwrap(), model.step().unwrap());
    assert_eq!(model.solid.drilled_holes(), Some(6));
    let expected = 6. * (44. * 18. - 4. * (4. - PI) - 3. * PI * (2.5 * 2.5 + 2. * 2.));
    near(model.solid.volume_mm3(), expected);
    assert!((stl_volume(&model.stl().unwrap()) / expected - 1.).abs() < 0.001);
}
