use super::{OperationSignature, opt, req, sig};

sig!(
    OUTLINE,
    "rect",
    "board",
    "board outline statement",
    "board outline",
    2,
    2,
    [
        req!("width", "positive_length", "mm"),
        req!("height", "positive_length", "mm")
    ],
    [
        req!("thickness", "positive_length", "mm"),
        req!("clearance", "positive_length", "mm"),
        req!("min_track", "positive_length", "mm")
    ],
    "One outline per board; all dimensions positive.",
    "outline = rect(40 mm, 30 mm, thickness: 1.6 mm, clearance: 0.25 mm, min_track: 0.3 mm)"
);
sig!(
    MOUNTS,
    "holes",
    "mounts",
    "board mounts statement",
    "mounting holes",
    0,
    0,
    [],
    [
        req!("at", "point2_list", "mm"),
        req!("drill", "positive_length", "mm")
    ],
    "Holes must fit the board and respect clearance.",
    "mounts = holes(at: [[-15 mm, 10 mm],[15 mm,10 mm]], drill: 3 mm)"
);
sig!(
    PACKAGE,
    "package",
    "component",
    "board component statement",
    "component",
    1,
    1,
    [req!("value", "string")],
    [
        req!("at", "point2", "mm"),
        req!("size", "positive_length3", "mm")
    ],
    "Value 1–128 printable bytes; at least one pad; members have unique names and pad numbers.",
    "component U1 = package(\"Header\", at: [0,0], size: [4,4,3]) { A = pad(1, at: [0,0], d: 1 mm, role: nc) }"
);
sig!(
    OPENING,
    "opening",
    "port",
    "component port statement",
    "mechanical port",
    0,
    0,
    [],
    [
        req!("at", "point3", "mm"),
        req!("size", "positive_length2", "mm")
    ],
    "Origin relative to package; opening size positive.",
    "port USB = opening(at: [0,0,2 mm], size: [3 mm, 2 mm])"
);
sig!(
    PAD,
    "pad",
    "component",
    "component pad statement",
    "pad",
    1,
    1,
    [req!("number", "positive_integer")],
    [
        req!("at", "point2", "mm"),
        req!("d", "positive_length", "mm"),
        opt!("drill", "positive_length", "mm", None),
        req!("role", "enum").choices(&[
            "power_out",
            "power_in",
            "input",
            "output",
            "io",
            "passive",
            "nc"
        ]),
        opt!("voltage", "voltage", "V", None)
    ],
    "Power-in and power-out require explicit voltage; drill omitted for SMD.",
    "A = pad(1, at: [0,0], d: 1.5 mm, drill: 0.8 mm, role: power_in, voltage: 3.3 V)"
);
sig!(
    CONNECT,
    "connect",
    "net",
    "board net statement",
    "routed net",
    2,
    1024,
    [req!("pin_or_waypoint", "pin_reference_or_point2")],
    [
        req!("width", "positive_length", "mm"),
        opt!("layer", "enum", Some("top")).choices(&["top", "bottom"])
    ],
    "Positional entries are variadic; first and last must be pin references; intermediate waypoints use mm. Bottom tracks require drilled pads.",
    "net signal = connect(U1.A, [5 mm,0], U2.A, width: 0.4 mm, layer: top)"
);

pub(crate) const OPERATIONS: &[&OperationSignature] =
    &[&OUTLINE, &MOUNTS, &PACKAGE, &OPENING, &PAD, &CONNECT];
