use super::{OperationSignature, opt, req, sig};

sig!(
    RECT,
    "rect",
    "profile",
    "sketch",
    "profile",
    2,
    2,
    [
        req!("width", "positive_length", "mm"),
        req!("height", "positive_length", "mm")
    ],
    [
        opt!("center", "point2", "mm", Some("[0,0]")),
        opt!("corner", "length_or_lengths", "mm", Some("0 mm")),
        opt!("turn", "angle", "deg", Some("0 deg"))
    ],
    "Positive dimensions. Corner must fit; specialized plate path accepts only unrotated, centered outlines.",
    "outline = rect(40 mm, 18 mm, corner: 2 mm)"
);
sig!(
    ELLIPSE,
    "ellipse",
    "profile",
    "sketch",
    "profile",
    2,
    2,
    [
        req!("width", "positive_length", "mm"),
        req!("height", "positive_length", "mm")
    ],
    [opt!("center", "point2", "mm", Some("[0,0]"))],
    "Dimensions are full axis lengths; some Boolean combinations use chords.",
    "outline = ellipse(20 mm, 12 mm)"
);
sig!(
    CIRCLE,
    "circle",
    "profile",
    "sketch",
    "profile",
    0,
    0,
    [],
    [
        opt!("center", "point2", "mm", Some("[0,0]")),
        opt!("d", "positive_length", "mm", None),
        opt!("r", "positive_length", "mm", None)
    ],
    "Exactly one of d or r.",
    "outline = circle(d: 12 mm)"
);
sig!(
    POLYGON,
    "polygon",
    "profile",
    "sketch",
    "profile",
    1,
    1,
    [req!("points", "point2_list", "mm")],
    [opt!("corner", "length_or_lengths", "mm", Some("0 mm"))],
    "Points form a simple polygon.",
    "outline = polygon([[0,0],[10,0],[0,10]])"
);
sig!(
    NGON,
    "ngon",
    "profile",
    "sketch",
    "profile",
    1,
    1,
    [req!("sides", "positive_integer")],
    [
        opt!("center", "point2", "mm", Some("[0,0]")),
        opt!("across", "positive_length", "mm", None),
        opt!("r", "positive_length", "mm", None),
        opt!("d", "positive_length", "mm", None),
        opt!("start", "angle", "deg", Some("0 deg"))
    ],
    "At least three sides; choose across-flats, radius or diameter.",
    "outline = ngon(6, across: 10 mm)"
);
sig!(
    TEXT,
    "text",
    "profile",
    "sketch",
    "profile",
    1,
    1,
    [req!("content", "string")],
    [
        opt!("font", "enum", Some("bold")).choices(&["bold", "sans"]),
        req!("height", "positive_length", "mm"),
        opt!("at", "point2", "mm", Some("[0,0]")),
        opt!("align", "enum", Some("left")).choices(&["left", "center", "right"])
    ],
    "ASCII outlines; nonblank text at most 256 bytes; at is the baseline origin.",
    "label = text(\"ACL\", height: 6 mm, at: [0,-3 mm], align: center)"
);
sig!(
    GEAR,
    "gear",
    "profile",
    "sketch",
    "profile",
    1,
    1,
    [req!("teeth", "positive_integer")],
    [
        req!("module", "positive_length", "mm"),
        opt!("shift", "ratio", Some("0")),
        opt!("backlash", "length", "mm", Some("0 mm")),
        opt!("turn", "angle", "deg", Some("0 deg")),
        opt!("inside", "boolean", Some("false")),
        opt!("pressure_angle", "angle", "deg", Some("20 deg")),
        opt!("arcs", "boolean", Some("false")),
        opt!("segments", "positive_integer", Some("4"))
    ],
    "3–128 teeth, segments <= 32, shift in [-1,1], backlash >= 0; interference and generated-profile warnings still apply.",
    "tooth = gear(18, module: 1 mm, backlash: 0.1 mm)"
);
sig!(
    SLOT,
    "slot",
    "profile",
    "sketch",
    "profile",
    0,
    0,
    [],
    [
        req!("from", "point2", "mm"),
        req!("to", "point2", "mm"),
        req!("width", "positive_length", "mm"),
        opt!("end_width", "positive_length", "mm", Some("width"))
    ],
    "End circles must admit distinct tangents.",
    "outline = slot(from: [-5 mm,0], to: [5 mm,0], width: 4 mm)"
);
sig!(
    ROUND,
    "round",
    "profile",
    "sketch",
    "profile",
    2,
    2,
    [req!("profile", "profile"), req!("radius", "length", "mm")],
    [],
    "Radii must fit the given profile.",
    "rounded = round(outline, 1 mm)"
);
sig!(
    OFFSET,
    "offset",
    "profile",
    "sketch",
    "profile",
    2,
    2,
    [req!("profile", "profile"), req!("distance", "length", "mm")],
    [],
    "Offset must leave valid geometry.",
    "expanded = offset(outline, 1 mm)"
);
sig!(
    REPEAT,
    "repeat",
    "profile",
    "sketch",
    "profile",
    1,
    1,
    [req!("profile", "profile")],
    [req!("at", "point2_or_point_list", "mm")],
    "Pattern segment budget applies.",
    "pattern = repeat(circle(d: 2 mm), at: [[-5,0],[5,0]])"
);
sig!(
    SPIN_PROFILE,
    "spin",
    "profile",
    "sketch",
    "profile",
    1,
    1,
    [req!("profile", "profile")],
    [
        req!("count", "positive_integer"),
        opt!("center", "point2", "mm", Some("[0,0]"))
    ],
    "Pattern segment budget applies.",
    "pattern = spin(circle(d: 2 mm, center: [4,0]), count: 4)"
);
sig!(
    MOVE,
    "move",
    "profile",
    "sketch",
    "profile",
    1,
    1,
    [req!("profile", "profile")],
    [req!("by", "point2", "mm")],
    "Translate in sketch coordinates.",
    "translated = move(outline, by: [2 mm,0])"
);
sig!(
    TURN,
    "turn",
    "profile",
    "sketch",
    "profile",
    1,
    2,
    [
        req!("profile", "profile"),
        opt!("angle", "angle", "deg", None)
    ],
    [
        opt!("angle", "angle", "deg", None),
        opt!("center", "point2", "mm", Some("[0,0]"))
    ],
    "Give angle once: second positional or named.",
    "rotated = turn(outline, 30 deg)"
);
sig!(
    MIRROR_PROFILE,
    "mirror",
    "profile",
    "sketch",
    "profile",
    1,
    1,
    [req!("profile", "profile")],
    [req!("across", "enum").choices(&["x", "y"])],
    "Reflection axis in sketch coordinates.",
    "other = mirror(outline, across: y)"
);
sig!(
    SPLINE_PROFILE,
    "spline",
    "closed",
    "sketch",
    "profile",
    1,
    1,
    [req!("stations", "point2_list", "mm")],
    [],
    "3–512 stations; spline_chords warnings may block strict mode.",
    "outline = spline([[4,0],[0,4],[-4,0],[0,-4]])"
);
sig!(
    SPLINE_SEGMENT,
    "spline",
    "open",
    "path or stroke",
    "path segment",
    1,
    1,
    [req!("stations", "point2_list", "mm")],
    [opt!("smooth", "enum", None).choices(&["start"])],
    "1–512 stations; smooth: start requires a preceding line.",
    "spline([[4,2],[9,1],[14,3]])"
);
sig!(
    LINE,
    "line",
    "segment",
    "path",
    "path segment",
    1,
    1,
    [req!("end", "point2", "mm")],
    [],
    "Start inherited from previous segment.",
    "line([10,0])"
);
sig!(
    ARC,
    "arc",
    "segment",
    "path or stroke",
    "path segment",
    1,
    1,
    [req!("end", "point2", "mm")],
    [
        opt!("center", "point2", "mm", None),
        opt!("radius", "positive_length", "mm", None),
        opt!("way", "enum", Some("ccw")).choices(&["ccw", "cw"]),
        opt!("through", "point2", "mm", None)
    ],
    "Use center or radius; alternatively through alone fixes orientation.",
    "arc([10,0], through: [5,5])"
);
sig!(
    PATH,
    "path",
    "profile",
    "sketch",
    "profile",
    2,
    4096,
    [
        req!("start", "point2", "mm"),
        req!("segments", "path_segment")
    ],
    [],
    "Ends close implicitly; include a start and one or more line, arc, or spline segments.",
    "outline = path([0,0], line([10,0]), line([10,10]), line([0,10]))"
);
sig!(
    STROKE_POINTS,
    "stroke",
    "polyline",
    "sketch",
    "profile",
    1,
    1,
    [req!("points", "point2_list", "mm")],
    [req!("width", "positive_length", "mm")],
    "Open polyline; mitered strip.",
    "outline = stroke([[0,0],[10,0],[10,5]], width: 2 mm)"
);
sig!(
    STROKE_PATH,
    "stroke",
    "path",
    "sketch",
    "profile",
    2,
    128,
    [
        req!("start", "point2", "mm"),
        req!("segments", "arc_or_spline")
    ],
    [req!("width", "positive_length", "mm")],
    "One open spline or arc segments; round caps.",
    "outline = stroke([0,0], spline([[4,2],[9,1],[14,3]]), width: 2 mm)"
);
sig!(
    GRID,
    "grid",
    "points",
    "point generator",
    "point2_list",
    0,
    0,
    [],
    [
        req!("count", "positive_integer2"),
        req!("step", "point2", "mm"),
        opt!("center", "point2", "mm", Some("[0,0]"))
    ],
    "At most 1024 points.",
    "grid(count: [2,2], step: [10 mm,10 mm])"
);
sig!(
    ROW,
    "row",
    "points",
    "point generator",
    "point2_list",
    0,
    0,
    [],
    [
        req!("count", "positive_integer"),
        req!("from", "point2", "mm"),
        req!("to", "point2", "mm")
    ],
    "At most 1024 points.",
    "row(count: 3, from: [-10,0], to: [10,0])"
);
sig!(
    RING,
    "ring",
    "points",
    "point generator",
    "point2_list",
    0,
    0,
    [],
    [
        opt!("center", "point2", "mm", Some("[0,0]")),
        req!("count", "positive_integer"),
        opt!("d", "positive_length", "mm", None),
        opt!("r", "positive_length", "mm", None),
        opt!("start", "angle", "deg", Some("0 deg")),
        opt!("step", "angle", "deg", Some("360 deg / count"))
    ],
    "Choose d or r; at most 1024 points.",
    "ring(count: 6, d: 24 mm)"
);
sig!(
    MIRRORED,
    "mirrored",
    "points",
    "point generator",
    "point2_list",
    1,
    1,
    [req!("points", "point2_or_point_list", "mm")],
    [req!("across", "enum").choices(&["x", "y", "both"])],
    "Retains original points; at most 1024 outputs.",
    "mirrored([[5,8]], across: both)"
);
sig!(
    SPREAD,
    "spread",
    "points",
    "point generator",
    "point2_list",
    1,
    1,
    [req!("boundary", "rect_or_circle")],
    [
        req!("step", "positive_length", "mm"),
        opt!("margin", "length", "mm", Some("0 mm")),
        opt!("stagger", "boolean", Some("false"))
    ],
    "Margin nonnegative; at most 1024 points; boundary restrictions apply.",
    "spread(rect(20 mm,20 mm), step: 5 mm, margin: 2 mm)"
);

sig!(
    EXTRUDE,
    "extrude",
    "solid",
    "part feature",
    "solid",
    2,
    2,
    [
        req!("sketch", "sketch_reference"),
        req!("height", "positive_length", "mm")
    ],
    [
        opt!("down", "boolean", Some("false")),
        opt!("both", "boolean", Some("false"))
    ],
    "down and both conflict; adds material.",
    "body = extrude(plan, 4 mm)"
);
sig!(
    CUT,
    "cut",
    "linear",
    "part feature",
    "solid",
    1,
    1,
    [req!("sketch", "sketch_reference")],
    [
        opt!("depth", "positive_length", "mm", None),
        opt!("both", "boolean", Some("false")),
        opt!("along", "helix", None),
        opt!("from", "length", "mm", Some("0 mm")),
        opt!("outside", "boolean", Some("false"))
    ],
    "No depth means through cut; from requires depth; outside and along have separate restrictions; depth follows negative sketch normal.",
    "mark = cut(label, depth: 1 mm)"
);
sig!(
    REVOLVE,
    "revolve",
    "solid",
    "part feature",
    "solid",
    1,
    1,
    [req!("sketch", "sketch_reference")],
    [
        req!("axis", "enum").choices(&["x", "y"]),
        opt!("at", "length", "mm", Some("0 mm")),
        opt!("angle", "angle", "deg", Some("360 deg"))
    ],
    "Axis in sketch plane.",
    "sleeve = revolve(section, axis: y)"
);
sig!(
    CUT_REVOLVE,
    "cut",
    "revolved",
    "part feature",
    "solid",
    1,
    1,
    [req!("sketch", "sketch_reference")],
    [
        req!("axis", "enum").choices(&["x", "y"]),
        opt!("at", "length", "mm", Some("0 mm")),
        opt!("angle", "angle", "deg", Some("360 deg"))
    ],
    "Subtract revolved sketch.",
    "pocket = cut(section, axis: y)"
);
sig!(
    HOLE,
    "hole",
    "drill",
    "part feature",
    "solid",
    1,
    1,
    [req!("surface", "plane_or_face_reference")],
    [
        req!("at", "point2_or_point_list_or_point3", "mm"),
        opt!("d", "positive_length", "mm", None),
        opt!("depth", "positive_length", "mm", None),
        opt!("thread", "string", None),
        opt!("modeled", "boolean", Some("false")),
        opt!("class", "string", None),
        opt!("runout", "positive_length", "mm", None),
        opt!("hand", "enum", Some("right")).choices(&["left", "right"]),
        opt!("counterbore_d", "positive_length", "mm", None),
        opt!("counterbore_depth", "positive_length", "mm", None),
        opt!("countersink_d", "positive_length", "mm", None),
        opt!("countersink_angle", "angle", "deg", Some("90 deg"))
    ],
    "Exactly one diameter or thread; depth omitted means through; paired counterbore fields, and thread-specific options, require compatible geometry.",
    "bores = hole(body.top, at: [[-8 mm,0],[8 mm,0]], d: 3 mm)"
);
sig!(
    SPLIT,
    "split",
    "plane",
    "part feature",
    "solid",
    0,
    0,
    [],
    [
        req!("by", "plane_reference"),
        req!("half", "integer").choices(&["0", "1"])
    ],
    "Both halves contain material. 0 keeps negative side; 1 positive.",
    "half = split(by: xy(2 mm), half: 0)"
);
sig!(
    CUT_ABOVE,
    "cut",
    "above",
    "part feature",
    "solid",
    0,
    0,
    [],
    [req!("above", "plane_reference")],
    "Removes positive side.",
    "trim = cut(above: xy(3 mm))"
);
sig!(
    CUT_BELOW,
    "cut",
    "below",
    "part feature",
    "solid",
    0,
    0,
    [],
    [req!("below", "plane_reference")],
    "Removes negative side.",
    "trim = cut(below: xy(1 mm))"
);
sig!(
    LOFT,
    "loft",
    "solid",
    "part feature",
    "solid",
    1,
    1,
    [req!("sketches", "sketch_reference_list")],
    [opt!("ruled", "boolean", Some("false"))],
    "Section profiles must be compatible.",
    "body = loft([base, cap])"
);
sig!(
    CUT_LOFT,
    "cut",
    "loft",
    "part feature",
    "solid",
    0,
    0,
    [],
    [
        req!("loft", "sketch_reference_list"),
        opt!("ruled", "boolean", Some("false"))
    ],
    "Section profiles must be compatible.",
    "pocket = cut(loft: [base,cap])"
);
sig!(
    SKIN,
    "skin",
    "surface",
    "part feature",
    "solid",
    1,
    1,
    [req!("grid", "point3_grid", "mm")],
    [
        opt!("side", "enum", Some("inside")).choices(&["inside", "outside"]),
        req!("thick", "positive_length", "mm")
    ],
    "2–64 rows and columns; folds and self-crossings rejected; curved offsets may warn.",
    "panel = skin([[[0,0,0],[0,10,0]],[[10,0,0],[10,10,0]]], thick: 1 mm)"
);
sig!(
    CUT_SKIN,
    "cut",
    "skin",
    "part feature",
    "solid",
    0,
    0,
    [],
    [
        req!("skin", "point3_grid", "mm"),
        opt!("side", "enum", Some("inside")).choices(&["inside", "outside"]),
        req!("thick", "positive_length", "mm")
    ],
    "Subtracts same volume as skin; curved offsets may warn.",
    "pocket = cut(skin: grid, thick: 1 mm)"
);
sig!(
    CUT_SURFACE,
    "cut",
    "surface",
    "part feature",
    "solid",
    0,
    0,
    [],
    [
        req!("surface", "point3_grid", "mm"),
        req!("toward", "vector3")
    ],
    "Grid spans workpiece; 2–64 rows/columns of samples.",
    "pocket = cut(surface: grid, toward: [0,0,1])"
);
sig!(
    CUT_SEW,
    "cut",
    "sew",
    "part feature",
    "solid",
    0,
    0,
    [],
    [req!("sew", "rail_pairs", "mm")],
    "Matching rail counts, planar loops at both ends; interpolation warns.",
    "pocket = cut(sew: [[a,b],[b,c],[c,a]])"
);
sig!(
    SCULPT,
    "sculpt",
    "stock",
    "part feature",
    "sampled_solid",
    1,
    1,
    [req!("shapes", "sculpt_shape_list")],
    [
        opt!("detail", "positive_length", "mm", Some("1 mm")),
        opt!("blend", "length", "mm", Some("0 mm"))
    ],
    "Initial stock only; sampled representation cannot export STEP.",
    "grip = sculpt([ball([0,0,0], d: 12 mm)], detail: 0.5 mm)"
);
sig!(
    CUT_WHERE,
    "cut",
    "field",
    "sculpt feature",
    "sampled_solid",
    0,
    0,
    [],
    [
        req!("where", "predicate_list"),
        opt!("detail", "positive_length", "mm", None)
    ],
    "Requires existing sculpt field; nonempty predicates.",
    "hollow = cut(where: [inside > 2, z > 0, z < 25])"
);
sig!(
    MIRROR_SOLID,
    "mirror",
    "solid",
    "part feature",
    "solid",
    1,
    1,
    [req!("features", "feature_reference_or_sum")],
    [req!("across", "enum").choices(&["xy", "xz", "yz"])],
    "Selected addition or complete compatible feature history.",
    "other = mirror(body, across: yz)"
);
sig!(
    SPIN_SOLID,
    "spin",
    "solid",
    "part feature",
    "solid",
    1,
    1,
    [req!("feature", "feature_reference")],
    [
        req!("about", "axis_or_frame"),
        req!("count", "positive_integer")
    ],
    "Supported linear feature; at least two instances; original counts as first instance.",
    "pattern = spin(pocket, about: z, count: 4)"
);
sig!(
    FLANGE,
    "flange",
    "sheet",
    "part feature",
    "solid",
    2,
    2,
    [
        req!("edge", "edge_reference"),
        req!("height", "positive_length", "mm")
    ],
    [
        req!("flush", "boolean").choices(&["true"]),
        opt!("inset", "length", "mm", Some("0 mm")),
        opt!("angle", "angle", "deg", Some("90 deg")),
        opt!("radius", "positive_length", "mm", Some("sheet thickness")),
        opt!("k", "ratio", Some("0.45"))
    ],
    "Angle in (0,180), K factor in [0,1]; bend fits sheet and relief.",
    "wall = flange(sheet.front, 12 mm, flush: true, radius: 1 mm, k: 0.4)"
);
sig!(
    UNFOLD,
    "unfold",
    "sheet",
    "part feature",
    "solid",
    0,
    0,
    [],
    [],
    "Uninterrupted flanges after flat blank.",
    "flat = unfold()"
);
sig!(
    FILLET,
    "fillet",
    "constant",
    "part feature",
    "solid",
    2,
    2,
    [
        req!("edges", "edge_selection"),
        req!("radius", "positive_length", "mm")
    ],
    [],
    "Radii must fit geometry.",
    "rounded = fillet(edges(near: [8,0,9]), 1 mm)"
);
sig!(
    FILLET_RUNOUT,
    "fillet",
    "runout",
    "part feature",
    "solid",
    2,
    2,
    [
        req!("edges", "edge_selection"),
        req!("radius", "positive_length", "mm")
    ],
    [req!("runout", "positive_length", "mm")],
    "One straight edge with perpendicular supports; ends must fit.",
    "rounded = fillet(edges(near: [8,0,9]), 1 mm, runout: 2 mm)"
);
sig!(
    FILLET_VARIABLE,
    "fillet",
    "variable",
    "part feature",
    "solid",
    2,
    2,
    [
        req!("edges", "edge_selection"),
        req!("radii", "positive_length2", "mm")
    ],
    [
        req!("from", "point3", "mm"),
        opt!("law", "enum", Some("smooth")).choices(&["smooth", "linear"])
    ],
    "Two endpoint radii.",
    "rounded = fillet(edges(near: [8,0,9]), [1,2], from: [8,-5,9])"
);
sig!(
    FILLET_G2,
    "fillet",
    "g2",
    "part feature",
    "solid",
    2,
    2,
    [
        req!("edges", "edge_selection"),
        req!("setback", "positive_length", "mm")
    ],
    [
        req!("continuity", "enum").choices(&["g2"]),
        req!("center", "positive_length", "mm")
    ],
    "Curvature-continuous section.",
    "rounded = fillet(edges(near: [8,0,9]), 2 mm, continuity: g2, center: 1.5 mm)"
);
sig!(
    CHAMFER,
    "chamfer",
    "constant",
    "part feature",
    "solid",
    2,
    2,
    [
        req!("edges", "edge_selection"),
        req!("distance", "positive_length", "mm")
    ],
    [],
    "Distance must fit geometry.",
    "bevel = chamfer(edges(near: [8,0,9]), 1 mm)"
);
sig!(
    CHAMFER_RUNOUT,
    "chamfer",
    "runout",
    "part feature",
    "solid",
    2,
    2,
    [
        req!("edges", "edge_selection"),
        req!("distance", "positive_length", "mm")
    ],
    [req!("runout", "positive_length", "mm")],
    "One straight edge with perpendicular supports.",
    "bevel = chamfer(edges(near: [8,0,9]), 1 mm, runout: 2 mm)"
);
sig!(
    CHAMFER_ALONG,
    "chamfer",
    "oriented",
    "part feature",
    "solid",
    2,
    2,
    [
        req!("edges", "edge_selection"),
        req!("size", "positive_length_or_length2", "mm")
    ],
    [
        req!("along", "face_reference"),
        opt!("angle", "angle", "deg", None)
    ],
    "Two distances or first distance and angle, on reference face.",
    "bevel = chamfer(edges(near: [8,0,9]), [1,3], along: body.top)"
);
sig!(
    SHELL,
    "shell",
    "hollow",
    "part feature",
    "solid",
    0,
    0,
    [],
    [
        opt!("open", "face_selection", None),
        req!("wall", "positive_length", "mm"),
        opt!("except", "face_thickness_pairs", None),
        opt!("side", "enum", Some("inside")).choices(&["inside", "outside"])
    ],
    "Exceptions use distinct retained faces and positive lengths.",
    "hollow = shell(open: body.top, wall: 1 mm)"
);
sig!(
    DRAFT,
    "draft",
    "face",
    "part feature",
    "solid",
    1,
    1,
    [req!("faces", "face_selection")],
    [
        req!("angle", "angle", "deg"),
        req!("from", "plane_reference")
    ],
    "Nonzero angle below 90 degrees in magnitude.",
    "taper = draft(body.front, angle: 5 deg, from: xy(0))"
);
sig!(
    TUBE,
    "tube",
    "sweep",
    "part feature",
    "solid",
    0,
    1,
    [opt!("path", "path3", None)],
    [
        opt!("along", "path3", None),
        opt!("bend", "length", "mm", Some("0 mm")),
        opt!("d", "positive_length", "mm", None),
        opt!("r", "positive_length", "mm", None),
        opt!("wall", "positive_length", "mm", None)
    ],
    "Exactly one path and one diameter or radius; wall omitted means solid; wall smaller than radius.",
    "body = tube([[0,0,0],[10,0,0]], d: 4 mm, wall: 1 mm)"
);
sig!(
    THREAD,
    "thread",
    "metric",
    "part feature",
    "solid",
    1,
    1,
    [req!("side", "cylindrical_side_reference")],
    [
        req!("from", "face_reference"),
        req!("pitch", "positive_length", "mm"),
        req!("length", "positive_length", "mm"),
        opt!("hand", "enum", Some("right")).choices(&["left", "right"]),
        opt!("class", "string", None),
        opt!("runout", "positive_length", "mm", None)
    ],
    "Cylindrical extruded stock; thread dimensions must fit; omitted class or abrupt runout may warn.",
    "threaded = thread(body.sides, from: body.top, pitch: 1 mm, length: 4 mm)"
);
sig!(
    THREAD_CUSTOM,
    "thread",
    "custom",
    "part feature",
    "solid",
    1,
    1,
    [req!("side", "cylindrical_side_or_bore_reference")],
    [
        opt!("from", "face_reference", Some("start")),
        req!("pitch", "positive_length", "mm"),
        opt!(
            "length",
            "positive_length",
            "mm",
            Some("available stock length")
        ),
        opt!("hand", "enum", Some("right")).choices(&["left", "right"]),
        req!("depth", "positive_length", "mm")
    ],
    "Explicit radial depth on a cylinder or bore. Flat-root 60° profile without a tolerance class. Verify mating geometry and phase.",
    "threaded = thread(body.sides, pitch: 1 mm, length: 4 mm, depth: 0.4 mm)"
);
sig!(
    IMPORT,
    "import",
    "stock",
    "part feature",
    "solid",
    1,
    1,
    [req!("source", "sibling_filename_or_part_reference")],
    [
        opt!("scale", "positive_ratio3", Some("[1,1,1]")),
        opt!("origin", "point3", "mm", Some("[0,0,0]"))
    ],
    "Regular sibling file only; see asset limits and supported formats.",
    "blank = import(\"stock.step\")"
);
sig!(
    CUT_IMPORT,
    "cut",
    "import",
    "part feature",
    "solid",
    0,
    0,
    [],
    [
        req!("import", "sibling_filename_or_part_reference"),
        opt!("origin", "point3_or_frame", "mm", Some("[0,0,0]"))
    ],
    "The origin is a point or frame on the cutter in its local coordinates. ACL aligns it with the workpiece origin. [0,0,2] moves the cutter by -2 mm along Z.",
    "pocket = cut(import: tool, origin: [0,0,2])"
);

sig!(
    PLACE_WORLD,
    "place",
    "world",
    "frame statement or plane",
    "frame",
    0,
    0,
    [],
    [
        req!("origin", "point3", "mm"),
        req!("z", "vector3"),
        opt!("x", "vector3", Some("derived from z"))
    ],
    "Directions form nonparallel axes.",
    "frame base = place(origin: [0,0,0], z: [0,0,1])"
);
sig!(
    PLACE_FACE,
    "place",
    "surface",
    "frame statement or plane",
    "frame",
    1,
    1,
    [req!("surface", "plane_or_face_reference")],
    [
        opt!("at", "point2", "mm", Some("[0,0]")),
        opt!("x", "vector3", Some("surface x axis"))
    ],
    "Coordinates in reference plane.",
    "frame seat = place(body.top, at: [0,0])"
);
sig!(
    AXIS,
    "axis",
    "holes",
    "frame statement",
    "frame_set",
    1,
    1,
    [req!("bores", "drilling_feature_reference")],
    [
        req!("at", "plane_or_face_reference"),
        opt!("x", "vector3", Some("surface x axis"))
    ],
    "Hole axis normal to selected surface.",
    "frame seats = axis(bores, at: body.top)"
);
sig!(
    FIXED,
    "fixed",
    "joint",
    "assembly joint",
    "joint",
    2,
    2,
    [
        req!("parent", "frame_reference"),
        req!("child", "frame_reference")
    ],
    [
        opt!("same_way", "boolean", Some("false")),
        opt!("angle", "angle", "deg", Some("0 deg")),
        opt!("gap", "length", "mm", Some("0 mm")),
        opt!("offset_a", "frame_offset", None),
    ],
    "Fixed joint has no independent motion; use mounting settings.",
    "joint base = fixed(world, slider.origin, same_way: true)"
);
sig!(
    PRISMATIC,
    "prismatic",
    "joint",
    "assembly joint",
    "joint",
    2,
    2,
    [
        req!("parent", "frame_reference"),
        req!("child", "frame_reference")
    ],
    [
        opt!("same_way", "boolean", Some("false")),
        opt!("limit", "length_range", "mm", None),
        opt!("at", "length", "mm", None),
        opt!("follows", "joint_reference", None),
        opt!("ratio", "ratio_or_rate", None),
        opt!("offset", "length", "mm", None),
        opt!("angle", "angle", "deg", Some("0 deg")),
        opt!("gap", "length", "mm", Some("0 mm")),
        opt!("offset_a", "frame_offset", None),
        opt!("per_turn", "length", "mm", None)
    ],
    "Limited travel along parent Z; a follower cannot be driven independently.",
    "joint lift = prismatic(base.origin, slider.origin, limit: 0..30 mm, at: 0 mm, same_way: true)"
);
sig!(
    REVOLUTE,
    "revolute",
    "joint",
    "assembly joint",
    "joint",
    2,
    2,
    [
        req!("parent", "frame_reference"),
        req!("child", "frame_reference")
    ],
    [
        opt!("same_way", "boolean", Some("false")),
        opt!("limit", "angle_range", "deg", None),
        opt!("at", "angle", "deg", None),
        opt!("follows", "joint_reference", None),
        opt!("ratio", "ratio_or_rate", None),
        opt!("offset", "angle", "deg", None),
        opt!("angle", "angle", "deg", Some("0 deg")),
        opt!("gap", "length", "mm", Some("0 mm")),
        opt!("offset_a", "frame_offset", None),
        opt!("motor", "component_reference", None)
    ],
    "Rotation about parent Z. A follower cannot be driven independently. The optional motor must reference a separate component.",
    "joint turn = revolute(base.origin, rotor.origin, limit: 0..90 deg, at: 0 deg, same_way: true)"
);
sig!(
    BALL,
    "ball",
    "joint",
    "assembly joint",
    "joint",
    2,
    2,
    [
        req!("parent", "frame_reference"),
        req!("child", "frame_reference")
    ],
    [
        opt!("same_way", "boolean", Some("false")),
        opt!("limit", "angle", "deg", Some("180 deg")),
        opt!("twist", "boolean", Some("true")),
        opt!("at", "angle", "deg", None),
        opt!("offset_a", "frame_offset", None),
        opt!("angle", "angle", "deg", Some("0 deg")),
        opt!("gap", "length", "mm", Some("0 mm"))
    ],
    "Tilt magnitude within (0,180]; .x/.y coordinate tilt; twist can be disabled; no collision sweep of ball drives.",
    "joint roll = ball(cup.center, rotor.center, limit: 80 deg, same_way: true)"
);
sig!(
    PRESSED,
    "pressed",
    "fit",
    "assembly fit",
    "fit",
    2,
    2,
    [
        req!("held", "component_reference"),
        req!("holder", "component_reference")
    ],
    [req!("by", "positive_length", "mm")],
    "by is shaft diameter minus bore diameter. no_collisions checks a single coaxial seat and reports press_fits. Unresolved or additional overlap fails.",
    "fit seat = pressed(pin, sleeve, by: 0.1 mm)"
);
sig!(
    PINCHED,
    "pinched",
    "fit",
    "assembly fit",
    "fit",
    2,
    2,
    [
        req!("held", "component_reference"),
        req!("holder", "component_reference")
    ],
    [req!("by", "positive_length", "mm")],
    "Interference metadata does not waive collision checks.",
    "fit seat = pinched(pin, sleeve, by: 0.1 mm)"
);
sig!(
    PIN_SLOT,
    "pin_slot",
    "fit",
    "assembly fit",
    "fit",
    2,
    2,
    [
        req!("slot", "component_reference"),
        req!("pin", "component_reference")
    ],
    [opt!("same_way", "boolean", Some("false"))],
    "References existing components.",
    "fit guide = pin_slot(slot, pin)"
);
sig!(
    THREADED,
    "threaded",
    "fit",
    "assembly fit",
    "fit",
    2,
    2,
    [
        req!("fastener", "component_reference"),
        req!("recipient", "component_reference")
    ],
    [
        opt!("pitch", "positive_length", "mm", None),
        opt!("min_engagement", "positive_length", "mm", None)
    ],
    "Minimum engagement requires modeled threads on both components.",
    "fit pair = threaded(screw, receiver)"
);
sig!(
    MOTOR,
    "motor",
    "fit",
    "assembly fit",
    "fit",
    2,
    2,
    [
        req!("drive", "component_reference"),
        req!("driven", "component_reference")
    ],
    [],
    "Association metadata only; not simulated torque.",
    "fit drive = motor(engine, shaft)"
);
sig!(
    CLEARANCE,
    "clearance",
    "check",
    "assembly check comparison",
    "length",
    2,
    2,
    [
        req!("left", "component_reference"),
        req!("right", "component_reference")
    ],
    [],
    "Must compare >= nonnegative length (or reversed <=).",
    "check clearance(base, slider) >= 0.75 mm"
);
sig!(
    NO_COLLISIONS,
    "no_collisions",
    "check",
    "assembly check",
    "verification",
    0,
    0,
    [],
    [
        opt!("sweep", "joint_reference_list", None),
        opt!("continuous", "boolean", Some("false"))
    ],
    "Sweep finite prismatic/revolute drives; sampled sweep checks 21 positions and warns. Preview skips motion sweeps.",
    "check no_collisions()"
);
sig!(
    THICKNESS,
    "thickness",
    "check",
    "part check comparison",
    "length",
    2,
    2,
    [
        req!("first", "face_reference"),
        req!("second", "face_reference")
    ],
    [],
    "Compare nearest distance between selected faces against a length; not a bound on other walls.",
    "check thickness(panel.surface, panel.inner) >= 0.99 mm"
);
sig!(
    EDGES,
    "edges",
    "selection",
    "part feature argument",
    "edge_selection",
    0,
    3,
    [opt!("selectors", "edge_selector", None)],
    [opt!("near", "point3", "mm", None)],
    "Selection refers to existing edges; geometric selectors are resolved on the current solid.",
    "edges(near: [8,0,9])"
);
sig!(
    HELIX_CUT,
    "helix",
    "cutter",
    "cut along",
    "helix_path",
    0,
    0,
    [],
    [
        req!("pitch", "positive_length", "mm"),
        req!("turns", "positive_ratio"),
        opt!("about", "axis_or_frame", Some("z")),
        opt!("hand", "enum", Some("right")).choices(&["left", "right"])
    ],
    "At most 100 turns; one cutter profile.",
    "helix(pitch: 1 mm, turns: 3, about: z)"
);
sig!(
    HELIX_TUBE,
    "helix",
    "tube",
    "tube path",
    "helix_path",
    0,
    0,
    [],
    [
        opt!("d", "positive_length", "mm", None),
        opt!("r", "positive_length", "mm", None),
        req!("pitch", "length_or_length_list", "mm"),
        req!("turns", "ratio_or_ratio_list"),
        opt!("hand", "enum", Some("right")).choices(&["left", "right"]),
        opt!("about", "plane_reference", None)
    ],
    "Exactly one radius or diameter. Variable pitch uses positive values and valid turn intervals.",
    "helix(d: 10 mm, pitch: 2 mm, turns: 3)"
);
sig!(
    USE_PART,
    "part",
    "import",
    "mechanical use binding",
    "component",
    1,
    1,
    [req!("file", "sibling_filename")],
    [
        opt!("copies", "positive_integer", Some("1")),
        opt!("mirror", "enum", Some("none")).choices(&["none", "xy", "xz", "yz"])
    ],
    "In assemblies, copies and mirror control placement; other named arguments are declared child parameter overrides. Sibling source only.",
    "use base = part(\"body.acl\")"
);
sig!(
    USE_ASSEMBLY,
    "assembly",
    "import",
    "mechanical use binding",
    "component",
    1,
    1,
    [req!("file", "sibling_filename")],
    [
        opt!("copies", "positive_integer", Some("1")),
        opt!("mirror", "enum", Some("none")).choices(&["none", "xy", "xz", "yz"])
    ],
    "In assemblies, copies and mirror control placement; other named arguments are declared child parameter overrides. Sibling source only.",
    "use pair = assembly(\"carriage.asm\", copies: 2)"
);
#[cfg(feature = "electronics")]
sig!(
    USE_BOARD,
    "board",
    "import",
    "mechanical use binding",
    "component",
    1,
    1,
    [req!("file", "sibling_filename")],
    [opt!("copies", "positive_integer", Some("1"))],
    "Requires electronics; other named arguments are declared board parameter overrides.",
    "use pcb = board(\"carrier.acl\")"
);
sig!(
    SCULPT_BALL,
    "ball",
    "sculpt",
    "sculpt element",
    "sculpt_shape",
    1,
    1,
    [req!("center", "point3", "mm")],
    [
        req!("d", "positive_length_or_length3", "mm"),
        opt!("at", "point3", "mm", Some("[0,0,0]")),
        opt!("turn", "angle3", "deg", Some("[0,0,0]")),
        opt!("blend", "length", "mm", Some("inherited"))
    ],
    "One diameter or three axis diameters.",
    "ball([0,0,24], d: [22,20,16])"
);
sig!(
    LIMB,
    "limb",
    "sculpt",
    "sculpt element",
    "sculpt_shape",
    1,
    1,
    [req!("stations", "point3_list", "mm")],
    [
        req!("d", "positive_length_or_diameter_list", "mm"),
        opt!("at", "point3", "mm", Some("[0,0,0]")),
        opt!("turn", "angle3", "deg", Some("[0,0,0]")),
        opt!("blend", "length", "mm", Some("inherited"))
    ],
    "2–128 stations; one diameter or diameter per station.",
    "limb([[0,0,0],[0,0,25]], d: [14,18])"
);
sig!(
    SLAB,
    "slab",
    "sculpt",
    "sculpt element",
    "sculpt_shape",
    2,
    2,
    [
        req!("profile", "closed_spline_or_polygon"),
        req!("thickness", "positive_length", "mm")
    ],
    [
        opt!("on", "plane_reference", Some("xy")),
        opt!("round", "length", "mm", Some("0 mm")),
        opt!("blend", "length", "mm", Some("inherited")),
        opt!("turn", "angle3", "deg", Some("[0,0,0]")),
        opt!("at", "point3", "mm", Some("[0,0,0]"))
    ],
    "Closed 3–128 points; nonnegative rounding.",
    "slab(polygon([[0,0],[10,0],[0,10]]), 4 mm)"
);
sig!(
    SCULPT_GROUP,
    "group",
    "sculpt",
    "sculpt element",
    "sculpt_shape",
    1,
    1,
    [req!("shapes", "sculpt_shape_list")],
    [
        opt!("blend", "length", "mm", Some("inherited")),
        opt!("turn", "angle3", "deg", Some("[0,0,0]")),
        opt!("at", "point3", "mm", Some("[0,0,0]"))
    ],
    "Nested shapes share blend unless overridden.",
    "group([ball([0,0,0], d: 4 mm)], at: [0,0,2 mm])"
);
sig!(
    SCULPT_CUT,
    "cut",
    "sculpt",
    "sculpt element",
    "sculpt_shape",
    1,
    1,
    [req!("shape", "sculpt_shape")],
    [opt!("blend", "length", "mm", Some("inherited"))],
    "Requires prior material in the enclosing sculpt.",
    "cut(ball([0,0,0], d: 4 mm))"
);
sig!(
    SPIN_FRAME,
    "spin",
    "frame",
    "frame statement",
    "frame_set",
    1,
    1,
    [req!("frame", "frame_reference")],
    [
        req!("about", "axis_or_frame"),
        req!("count", "positive_integer")
    ],
    "Original frame counts as first instance.",
    "frame seats = spin(seat, about: z, count: 4)"
);
sig!(
    SPLINE_TUBE,
    "spline",
    "spatial",
    "tube path",
    "path3",
    1,
    1,
    [req!("stations", "point3_list", "mm")],
    [],
    "2–5120 stations, no repeated points.",
    "spline([[0,0,0],[10,5,0],[20,0,0]])"
);
sig!(
    CUT_TUBE,
    "cut",
    "tube",
    "part feature",
    "solid",
    0,
    0,
    [],
    [
        req!("along", "path3"),
        opt!("bend", "length", "mm", Some("0 mm")),
        opt!("d", "positive_length", "mm", None),
        opt!("r", "positive_length", "mm", None),
        opt!("wall", "positive_length", "mm", None)
    ],
    "Choose diameter or radius; wall smaller than radius.",
    "channel = cut(along: [[0,0,0],[10,0,0]], d: 2 mm)"
);
sig!(
    PLOT,
    "plot",
    "samples",
    "expression",
    "list",
    1,
    1,
    [req!("variable", "identifier")],
    [
        req!("from", "quantity"),
        req!("to", "quantity"),
        req!("at", "expression"),
        req!("count", "positive_integer")
    ],
    "2–1024 samples; equal dimensions for from/to; variable scoped to at; endpoints included.",
    "plot(u, from: -1, to: 1, count: 5, at: [u * 5 mm,0])"
);
pub(crate) const OPERATIONS: &[&OperationSignature] = &[
    &RECT,
    &ELLIPSE,
    &CIRCLE,
    &POLYGON,
    &NGON,
    &TEXT,
    &GEAR,
    &SLOT,
    &ROUND,
    &OFFSET,
    &REPEAT,
    &SPIN_PROFILE,
    &MOVE,
    &TURN,
    &MIRROR_PROFILE,
    &SPLINE_PROFILE,
    &SPLINE_SEGMENT,
    &LINE,
    &ARC,
    &PATH,
    &STROKE_POINTS,
    &STROKE_PATH,
    &GRID,
    &ROW,
    &RING,
    &MIRRORED,
    &SPREAD,
    &EXTRUDE,
    &CUT,
    &REVOLVE,
    &CUT_REVOLVE,
    &HOLE,
    &SPLIT,
    &CUT_ABOVE,
    &CUT_BELOW,
    &LOFT,
    &CUT_LOFT,
    &SKIN,
    &CUT_SKIN,
    &CUT_SURFACE,
    &CUT_SEW,
    &SCULPT,
    &CUT_WHERE,
    &MIRROR_SOLID,
    &SPIN_SOLID,
    &FLANGE,
    &UNFOLD,
    &FILLET,
    &FILLET_RUNOUT,
    &FILLET_VARIABLE,
    &FILLET_G2,
    &CHAMFER,
    &CHAMFER_RUNOUT,
    &CHAMFER_ALONG,
    &SHELL,
    &DRAFT,
    &TUBE,
    &THREAD,
    &THREAD_CUSTOM,
    &IMPORT,
    &CUT_IMPORT,
    &PLACE_WORLD,
    &PLACE_FACE,
    &AXIS,
    &FIXED,
    &PRISMATIC,
    &REVOLUTE,
    &BALL,
    &PRESSED,
    &PINCHED,
    &PIN_SLOT,
    &THREADED,
    &MOTOR,
    &CLEARANCE,
    &NO_COLLISIONS,
    &THICKNESS,
    &EDGES,
    &HELIX_CUT,
    &HELIX_TUBE,
    &USE_PART,
    &USE_ASSEMBLY,
    #[cfg(feature = "electronics")]
    &USE_BOARD,
    &SCULPT_BALL,
    &LIMB,
    &SLAB,
    &SCULPT_GROUP,
    &SCULPT_CUT,
    &SPIN_FRAME,
    &SPLINE_TUBE,
    &CUT_TUBE,
    &PLOT,
];
