# ACL 1 reference

Each file declares a dialect and one design. The optional module selector defaults to `mechanics`. A standalone `part` can include imported shapes, ordered features, metadata and geometric checks. An `assembly` joins instances using named frames. For `acl 1 module electronics board`, voltage units and the `use pcb = board("carrier.acl")` interface, see the [electronics guide](electronics.md).

```text
acl 1
module mechanics
part "Sleeve" {
  material "Aluminium" (density: 2700 kg/m3)
  param thickness = 2 mm in 1..3 mm
  sketch section on xz {
    wall = rect(thickness, 12 mm, center: [5 mm, 6 mm])
  }
  sleeve = revolve(section, axis: y)
  frame shaft = place(origin: [0,0,0], z: [0,0,1])
}
```

## Syntax and dimensions

The [ACL 1 token grammar](acl.ebnf) covers mechanical parts, assemblies and electronic boards. Start at `document`. Each line defines one rule. Quoted tokens match exactly, juxtaposition means sequence, `|` separates alternatives, `?` marks an optional item and `*` allows zero or more repetitions. Read alternatives from left to right. Binary operators at the same precedence associate to the left.

- `id` starts with an ASCII letter or underscore and continues with ASCII letters, digits or underscores. Statement keywords take precedence over feature names.
- `integer` is a nonnegative decimal index. A `number` starts with one or more digits and may end with a decimal point and fractional digits. The two dots in `12..50` form a single range token. A leading minus is a separate operator.
- `string` is a double-quoted JSON string on one line. Whitespace and `//` comments to the end of a line separate tokens.
- The compiler checks names, argument lists, dimensions and the operations available for each design kind. A syntactically valid call can still fail these checks.

In `param width = 24 mm in 12..50 mm`, the default width is 24 mm. The default and any override must lie within the inclusive bounds. A trailing unit on a pair of literal bounds applies to both, so the [washer](../examples/washer.part) allows 10 to 40 mm with `2 cm in 1..4 cm`. Give each computed bound its own unit. Overrides use the parameter's normalized unit.

A number without a unit can supply millimetres in a length argument or an offset. For the width above, `width + 2` and `width + 2 mm` both give 26 mm, even after adding a colour or frame. A parameter inferred from a unitless value is a ratio. A ratio such as `width / 2 mm` can scale a length, but cannot serve as a length. A dimensionless zero is valid as an additive identity, including in expressions such as `width + 0 * cos(angle)`. Write `param width: length = 24` or `param width = 24 mm` for a dimension.

## Mechanical projects

- A local `use base = part("body.acl")` binds one sibling. Use `use tile = part("tile.acl", edge: 3 cm)` to override a parameter or `use pair = part("pin.acl", copies: 2)` to place multiple instances in an assembly. The referenced file owns its header. An imported child may also be a `.part` or `.asm`. If the named part or assembly is missing, a matching `.part.txt` or `.asm.txt` is tried. A project can mix ACL and Partdown files. See [slider](../examples/slider/).
- Use `pocket = cut(import: tool, origin: [0,0,2])` to subtract a sibling part bound with `use tool = part("tool.part", width: 14 mm)`. ACL aligns the given point or frame on the tool with the workpiece origin. Other instances keep their own placement and parameter values.
- Import paths must name regular files in the same directory. No absolute paths, subdirectories, hidden names, symlinks or cycling dependencies. The loader caps depth at 16, sibling count at 256, text at 1 MiB per file, binary assets at 16 MiB each and project inputs at 32 MiB. Components are evaluated in memory. A sibling STEP solid can be introduced with `blank = import("stock.step")`. Partial STEP imports fail. Binary STL, ASCII STL and binary STL encoded as one base64 string can supply closed mesh stock. The importer accepts at most 100,000 triangles. Use `import("stock.stl", scale: [2,1,1], origin: [4,0,0])` for positive per-axis scale factors about a fixed point. Use mm for mesh coordinates.
- ACL first tries the supplied STL without changing it. If the kernel rejects a closed mesh, ACL can relax small local folds in memory. Only vertices of crossing triangles can move. ACL keeps all original triangles and their connectivity. A warning names the asset and reports the number of affected vertices, maximum displacement and signed volume change. These measurements refer to the imported stock before scaling or later operations. Use `--strict` to prevent export of repaired stock. Open edges, inconsistent winding and unresolved intersections still block import.
- Repair starts with a 0.001 mm step towards the average of adjacent vertices. Each step can double up to 0.04 mm. At most 12 passes may affect up to 5% of the vertices. Total movement per vertex is limited to the smaller of 0.08 mm and 0.5% of the original bounding box diagonal. Each bounding corner and the size vector may change by at most 0.05 mm. The absolute change in signed volume must stay within 0.1%. SpringRep checks the solid again after repair. These bounds do not guarantee a particular local clearance or wall thickness.
- `let z0 = base.seat_z` uses the evaluated scalar of a sibling, including its parameter overrides. Component parameters are evaluated in their own scope. Lengths normalize to mm, angles to degrees and mass to grams.
- Frames specify a location, a Z direction and optionally an X direction. Joints can be fixed, revolute, prismatic or ball joints. A named `pose raised = [lift: 20 mm]` supplies coordinates to independent joints. `--pose raised` rebuilds the assembly, including followers and checks. A parent pose can set a nested coordinate such as `pose raised = [arm.lift: 20 mm]`. Checks run at the selected position of each instance. An instance without an override must pass at rest. For multiple copies, target one path such as `arm[0].lift`.
- Output units are mm and mm³. Assembly volume sums individual solids. Overlap and fit checks depend on the statements in the model. A successful export alone cannot establish manufacturability.

## General mechanical features

The compiler reads ACL and the supported Partdown dialects into the same syntax tree. Identifiers are scoped to the design. An expression such as `sqrt(width * width + rise * rise)` produces a length. Calls accept positional arguments followed by named arguments. Unknown feature operations and duplicate arguments are errors.

In `partdown 2` files, an unmarked offset added to or subtracted from a length uses millimetres. For example, `height - abs(-6.1)`, `max(12, height - 5)` and `height + 1.524 / tan(60 deg)` all return lengths. `min` and `max` can take the length unit from either argument. In ACL 1 and Partdown 3 the first argument still sets the expected unit, so use `max(12 mm, height - 5 mm)`. A declared ratio, an angle or a length divided by a length cannot replace the offset. ACL 1 and Partdown 3 retain their own unit rules when importing these files. A Partdown 2 manufacturing alternative such as `or made by forge then machine as "Hot forging"` exposes its label in `details.metadata.routes`.

- Declare dimensions with `param` and `let`. Use `let box = formula(w, is: rect(w, w))` for a reusable profile. A comparison like `check pitch >= wire + 0.4 mm` blocks a part that violates a design constraint. An assembly can compare its components with `check base.width >= lid.width + 2 mm`. A violated comparison returns `check_failed`. Incompatible units yield `invalid_design` with check status `not_run`.
- `stroke([0,0], spline([[5,2],[11,2],[16,0]]), width: 2 mm)` follows one [open spline](#open-spline-strokes) with round caps. Changing the file header can change the curve between stations.
- Declare sketches on `xy`, `xz`, `yz`, a named frame or a feature face. An offset follows the plane normal. For example, `xz(4 mm)` lies at Y = −4 mm. Profile names used by other profiles are construction geometry. The remaining profiles are combined.
- Combine profiles with `+`, `-` and `&`. Place shapes with `turn`, `mirror`, `spin` and `repeat`. Point lists can come from `grid`, `row`, `ring`, `mirrored` and rectangular or circular `spread`. Use `plot(u, from: -1, to: 1, count: 5, at: [u * 5 mm, 0])` to sample an expression at equal intervals including the endpoints. The local variable is scoped to `at`. Counts range from 2 to 1024. Lists use zero-based indices.
- An extrusion adds material. `cut(plan)` crosses the entire part on both sides of the sketch. A depth limits the cut to the negative normal. A negative `from` offset starts it above the plane. `cut(plan, axis: y)` makes a revolved cut. `hole` supports depths, counterbores, 90° countersinks and selected metric pilot sizes.
- A cut may miss the stock at some parameter values. For analytic solids, `no_material_removed` flags a cut or bore that removes no material. A pattern can identify the first missed bore by its zero-based index. Check the position, direction and depth. Ordinary builds keep the result and `--strict` rejects the warning. Invalid plate holes and operations that remove the entire part still fail.
- A three-point `arc(end, through: point)` passes through a supplied point. In a `path`, `arc(end, center: c)` takes its radius from `end`. If rounding puts the start off the circle by more than 0.000000001 mm and at most 0.00005 mm, ACL moves it radially and reconnects the adjacent line, including a line back to the original start. The `arc_projection` warning gives the one-based segment number, displacement and corrected point. Larger discrepancies or corrections that would move a neighbouring curve fail. This preserves a connected outline without promising tangency.
- A single ellipse, its union, intersection or difference with an axis-aligned sharp rectangle on the right, and a standalone path containing a spline can retain native curves. A standalone `spline([[4,0],[0,4],[-4,0],[0,-4]])` defines a closed periodic cubic through 3 to 512 stations. Chord lengths set the knot spacing. The last station can repeat the first. The closed profile and Boolean operations on splines bound the deviation of chords to 0.002 mm before clipping. Other ellipse combinations can require discretisation.
- Use `text("ACL", height: 3 mm, font: sans)` for regular lettering or `font: bold` for the default weight. Place the baseline with `at: [0, -4 mm]` (default: the sketch origin) and `align: left` (default), `center` or `right`. Both bundled fonts use polygonal ASCII outlines.
- Subtract `gear(48, module: 1 mm, inside: true, backlash: 0.08 mm)` from a disk for an internal ring. Positive backlash widens a space and narrows an external tooth. The dimensionless profile `shift` ranges from −1 to 1. An internal cutter must start at or above the base circle. Use `pressure_angle: 20 deg` (default), `segments: 4` per flank or `arcs: true` for three-point arc fits with circular tips and roots. The default chordal cutter compensates for lost clearance. See the [ring measurements](mechanics-audit.md#independent-checks-and-remaining-gaps). Check mating and undercut separately.
- In `info --json`, `details.metadata.pilot_diameters_mm` records the drilled diameter for each pilot. For cut flanks, `thread_geometry` reports major and minor diameters, pitch, hand, class and runout. `details.metadata.recess_overlap_mm` records the largest projected overlap of adjacent head recesses in a hole pattern. Check actual fastener envelopes separately.
- Use `b.top.near([x,y,z])` to identify one surviving face by a point on it or `b.side(edge[0])` to select the first straight polygon side in an edge query. A hole can use planar or coplanar world coordinates. A countersink accepts `countersink_angle` as an included angle.
- `spin(pocket, count: 4, about: z)` repeats a linear cut or extrusion at equal angles, counting the original as the first instance. Use the same arguments with a frame to create a matching frame set. A spin or helical cut can rotate about `x`, `y`, `z` or a named frame's Z axis. For a partial arc of sketch positions, set `step` on `ring`.
- Use `shell(wall: 1 mm)` to hollow a solid or add `open: b.top` to leave an opening. Set local thickness with `shell(open: b.bottom, wall: 2 mm, except: [[b.top, 3 mm]])`. Each exception needs a retained face and a positive thickness. A blind linear cut exposes its end face as `pocket.floor`. Use `draft(b.near([6,0,1]), angle: 5 deg, from: xy(0))` for a selected face. Two-distance chamfers require a reference face, as in `chamfer(edges(near: [8,0,9]), [1,3], along: b.top)`.
- `split(by: xy(3 mm), half: 0)` keeps the negative side of a plane. Use 1 to keep the side towards the normal. Both sides must contain material. `cut(surface: grid, toward: [0,0,1])` removes material towards the given vector. Rows and columns of the grid must each contain 2 to 64 samples, evenly spaced on projection onto a rectangle covering the body. See [crowned pad](../examples/crown.acl).
- `cut(above: xy(3 mm))` removes the side towards the plane normal. `cut(below: xy(3 mm))` removes the other side. To subtract a closed ring of ruled strips use `cut(sew: [[a,b],[b,c],[c,a]])`. Each rail is a list of 2–512 sampled 3D points. Rails must have matching counts and form planar loops at both ends. ACL reports the spline interpolation as a warning.
- `flange(sheet.front, 12 mm, flush: true)` bends a rectangular XY sheet through 90°. The default inside radius equals the thickness. The default K factor is 0.45. Supplying both values avoids those assumptions. An optional `inset` adds end relief and a warning.
- `flange(wall.rim, 10 mm, flush: true, angle: 60 deg, radius: 2 mm, k: 0.4)` continues a previous flange along its free edge. The bend angle is greater than 0° and less than 180°. The straight span must accommodate the outside setback. See [sheet development](#sheet-development).
- `skin(grid, thick: 1 mm, side: inside)` adds a plate along the negative grid normal. `cut(skin: grid, thick: 1 mm)` removes the same volume. Use 2–64 rows and columns. Row direction crossed with column direction determines the normal. Planar parallelograms with increasing stations use an exact extrusion. Curved grids use a spline surface with a sampled normal offset. Set `side: outside` to offset a skin or shell outwards. ACL rejects detected folds or self-crossings. Test a selected pair of surviving faces with `check thickness(panel.surface, panel.inner) >= 0.99 mm` on a curved skin. The two names denote the original and offset patches in either direction. Use `start` and `end` on a flat extrusion. The nearest distance between the selected faces does not bound every other wall in the part.
- `tube(spline([[0,0,0],[10,5,0],[20,0,0]]), d: 4 mm, wall: 1 mm)` sweeps an annulus. Supply the path once, positionally or with `along:`. Wall thickness must be positive and smaller than the radius. Omitting it gives a solid section. Spatial spline paths use a natural cubic with chord-length parameters. A uniform list of pitch values produces a constant-pitch helix.
- `chamfer(edges(near: [8,0,9]), 1 mm, along: b.top, angle: 45 deg)` locates the first setback on a selected face. `fillet(edges(near: [8,0,9]), 2 mm, continuity: g2, center: 1.5 mm)` requests a curvature-continuous section with the given setback and middle radius.
- `fillet(edges(near: [8,0,9]), [1,2], from: [8,-5,9])` blends endpoint radii with zero slope at each end. Use `law: linear` for a uniform rate. On a straight edge between perpendicular planes, add `runout: 2 mm` to a constant fillet or chamfer to taper both ends to the original vertices. The runouts must fit without overlapping. Interrupted cylindrical rims can still have square ends.
- Other operations include revolutions, lofts, external threads, fillets and chamfers. See [limits and approximations](compatibility.md) before using their output.
- Materials, colours, bought components, mass, designations and process routes are reported in JSON. Colour metadata does not guarantee per-face styling in STEP.
- In assemblies, `same_way: true` aligns frame normals. A prismatic coordinate translates along the parent Z axis and a revolute coordinate turns about it. Every copy can have one placement joint. Unattached components stay at the world origin. A pose drives independent joints. Collision and clearance checks run on the selected placement.
- `check clearance(base, slider) >= 0.75 mm` and `check 0.75 mm <= clearance(base, slider)` enforce the same minimum gap. The limit must be non-negative. Both forms report the measured gap in millimetres.
- `joint roll = ball(cup.center, rotor.center, limit: 80 deg, same_way: true)` lets the rotor tilt around the common centre and twist around its own Z axis. In `pose angled = [roll.x: 24 deg, roll.y: 32 deg, roll: 10 deg]`, the two components define one 40° rotation about the axis (24, 32, 0) in the parent frame. The twist is 10°. The magnitude of the tilt must stay within `limit`, which defaults to 180° and must be positive and at most 180°. Use `twist: false` to disable the `roll` drive. Collision sweeps support prismatic and revolute drives only.
- A follower uses a dimensionless ratio for like motions. Use `ratio: 20 deg/mm` or `ratio: 0.5 mm/deg` for mixed motions. Partdown 2 also accepts a bare ratio in degrees per millimetre or millimetres per degree. A translating follower can instead specify `per_turn: 12 mm` per revolution of the leader. An explicit `at` anchors the follower at the leader’s rest position. Otherwise the follower uses the scaled leader coordinate plus any `offset`. Mounting angles and gaps stay fixed.
- Use `frame seats = axis(bores, at: b.top)` to expose hole axes in drilling order. A joint from `plate.seats` to `pins.base` can place a matching number of copies. Use `check no_collisions(sweep: [lift])` to additionally check 21 equally spaced positions over each listed driver's finite limits. Followers move at each sample, with the remaining independent coordinates held fixed. This check can miss collisions between samples or during combined motion. The warning blocks strict export.
- `check no_collisions(sweep: [lift, slide], continuous: true)` moves all listed drivers together from their lower to upper limits. Affine followers participate. ACL subdivides time until the midpoint gap exceeds a conservative translation and rotation bound for each moving pair. A collision fails the check. If contact or the search budget prevents a decision the check fails as unresolved. This checks one synchronized path, excluding other timings and independent combinations of positions.
- `acl preview` checks the pose it draws and reports `not_run` for a check with a motion sweep. Run `acl check` or `acl build` to verify the travel.

- A part or assembly instance can specify `mirror: yz`, `xz` or `xy`. ACL solves nested drives in the local frame, then reflects the geometry, frame origins and X and Z axes. Mating uses a right-handed frame. For example, `use left = assembly("arm.asm", mirror: yz)` can move independently of another instance of the same file. A revolute joint can record a declared component with `motor: drive`. This association does not simulate torque or dynamics.
- `fit seat = pressed(pin, sleeve, by: 0.1 mm)` declares a nominal diametral interference. A 5.1 mm shaft in a 5 mm bore gives 0.1 mm. The declaration alone records intent in `details.metadata.relationships`. Add `check no_collisions()` to verify overlaps in the evaluated pose.
- ACL looks for one coaxial pair of full cylindrical walls on the named parts. Over their common axial span the entire intersection must form a single annulus bounded by those walls. The measured diameter difference must match `by` within 0.0000001 mm for numerical comparison. This comparison does not model manufacturing tolerances, deformation or insertion forces. A second contact, a conflicting declaration, or an overlap that ACL cannot resolve fails the check. Use the full path to each nested part, for example `pressed(group.unit.pin, group.unit.sleeve, by: 0.1 mm)`. Spring deflection and sampled surfaces require separate evidence.
- For overlapping pairs, inspect `press_fits` in `details.checks[]` or `error.check`. A `verified` entry identifies the fit, held part, holder, `declared_mm`, `measured_mm`, contact region count and shared volume. A null measurement means ACL could not establish a unique diameter difference. Separated parts produce no fit evidence. Sampled sweeps recheck each position and report the first verified contact per pair or the failing sample. A continuous sweep that encounters a press fit moving relative to its seat cannot certify the path and reports `unsupported`.
- With `fit threads = threaded(screw, receiver)`, `check no_collisions()` can recognize interference confined to a coaxial shank and pilot. The pilot radius must be at least 75% of the shank radius and smaller than it. ACL tests the remaining geometry on a temporary copy and reports the original overlap in `thread_engagements` with a warning. Misalignment, a head fouling the part or contact beyond the bore can still fail. The ratio is a modelling heuristic. Use thread tables and material-specific constraints for design.

### Open spline strokes

The starting point and the list of stations define the centreline. Coordinates and width are in millimetres after unit conversion. Both caps have radius `width / 2`.

- **Partdown 2** uses uniform Catmull–Rom interpolation. Each span takes one parameter step. The tangent at station `i` is `(P[i+1] - P[i-1]) / 2`. Repeat the nearest endpoint for a missing neighbour, giving half the adjacent chord at each end.
- **ACL 1 and Partdown 3** use parameter steps equal to the square root of each chord length. Two points give a line and three give a quadratic. Four or more give a cubic with not-a-knot end conditions. The interpolant determines both endpoint tangents.

For the [arch in the section test](../tests/mechanics.rs), the middle span reaches Y = 2.25 mm at X = 8 mm in Partdown 2 and about 2.27102 mm in ACL 1 and Partdown 3. The Partdown 2 centreline has length 16.82859 mm by integration of the three cubic spans. At width 2 mm and depth 3 mm, the ideal volume including both caps is about 110.3963 mm³.

ACL bounds the centreline error before clipping to 0.002 mm. Partdown 2 uses half this allowance to approximate the curve with chords and half to merge nearly straight runs before joining the strips. The bound applies only to the chosen centreline. The `spline_chords` warning blocks strict export.

### Sampled sculpt

Use `sculpt` as the first stock for a soft shape. This example leaves a 2 mm wall around the centre of a grip.

```text
acl 1 part "Grip" {
  grip = sculpt([
    limb([[0,0,0],[0,0,25]], d: [14,18]),
    ball([0,0,24], d: [22,20,16])
  ], blend: 3, detail: 0.5)
  hollow = cut(where: [inside > 2, z > 0, z < 25])
}
```

- A ball takes a diameter or three axis diameters. A limb takes one diameter or a list of diameters per station. Three or more stations follow a sampled Catmull–Rom curve. A `slab(polygon(points), height, on: xy, round: 1)` extends equally above and below its plane. A closed `spline(points)` also works.
- Elements blend in order. Use `group([...], turn: [0 deg, 0 deg, 30 deg], at: [5,0,0])` to rotate about X, Y and Z in sequence, then translate. A nested `cut(element)` removes material.
- `cut(where: [...])` removes points meeting every inequality. It accepts `x`, `y`, `z`, `inside`, parameters, arithmetic, `min` and `max`. Positive `inside` approximates depth in the original field. Successive cuts share that field, including after an untransformed part import. Apply them before plane trims, extrusions and drilling. These operations convert the field to triangles.
- `detail` requests a grid spacing in mm (default 1). The grid targets at most 950,000 cells and 320 intervals along its longest axis before padding. Check the actual spacing in diagnostics. Changing the cut spacing only resamples the original field. For a constant-depth shell, ACL reduces a coarse pitch so the cell diagonal fits inside the nominal wall. It reports the adjusted pitch or refuses the cut if the grid budget cannot resolve it. Small features can disappear. On sampled stock, `round(profile, radius)` uses polygon offsets. A rectangle's `turn` rotates around its centre.

Inspect with `acl info grip.acl --json` and preview with `acl build grip.acl -o grip.stl`. A `sampled_surface` diagnostic blocks strict mode. The binary STL header identifies sampled output. STEP export remains unavailable.

`clearance` and `no_collisions` test the placed mesh, including mirrored copies and motion. A measured clearance reports `representation: "sampled"` and `resolution_guard_mm`. If the gap or the margin to the limit is too small to resolve, the check returns `unsupported`. Review sections and thin features before relying on a result. See [mesh checks and measurements](sampled-checks.md).

### Sheet development

```acl
acl 1 module mechanics part "Return" {
  sketch plan on xy { outline = rect(32,25) }
  base = extrude(plan,2)
  hole1 = hole(base.top, at:[0,3], d:3)
  wall = flange(base.front,14,flush:true,angle:60 deg,radius:1.2,k:0.5)
  lip = flange(wall.rim,10,flush:true,angle:30 deg,radius:2,k:0.5)
  flat = unfold()
}
```

Omit the last feature to build the folded part. Height is measured from the outside virtual corner along the flange. For a bend through θ radians, thickness t, inside radius r and [neutral axis factor K](https://help.solidworks.com/2024/english/SolidWorks/sldworks/c_K_Factor.htm), allowance is θ(r + Kt), outside setback is (r + t)tan(θ/2) and deduction is twice the setback less the allowance. JSON reports the three values under `details.metadata.bends`.

`unfold()` starts from the pre-bend blank and preserves holes already present. Cuts through the bend strip, interrupted bend sequences, double use of a rim and overlapping flat extensions fail. Use the resulting flat body as the new feature. The operation does not project later holes through curved walls.

### Thread geometry

```text
acl 1
module mechanics
part "Threaded plate" {
  sketch plan on xy { face = rect(32 mm, 20 mm) }
  base = extrude(plan, 8 mm)
  tap = hole(base.top, at: [0,0], thread: "M6", modeled: true, hand: left)
}
```

- `hole(..., thread: "M6")` cuts a 5 mm pilot by default. Coarse designations are M1.6, M2, M2.5, M3, M4, M5, M6, M8, M10, M12, M14, M16, M18, M20, M22 and M24. Explicit pitches may use `x` or `×`. Fine options are M6x0.75, M8x1, M10x1.25 and M12x1.5.
- With the ACL option `modeled: true`, the hole cuts a 60° helix into the basic minor bore. The minor diameter is D − 5√3 P/8 for major diameter D and pitch P, following the [ISO 724 basic dimensions](https://standards.iteh.ai/catalog/standards/sist/e95db92c-4080-4105-9dd65d42b9923765/iso-724-2023). The selected [pilot drill sizes](https://www.boltsupply.com/sites/default/files/2020-09/Technical%20Information.pdf#page=25) are a separate convention. Blind depth includes a partial last turn and must be at least one pitch. Holes in one pattern require spacing greater than D. Model recesses separately.
- `thread(shaft.sides, from: shaft.top, pitch: 1.25 mm, length: 5 mm)` cuts the outside of a circular extrusion. Use `shaft.start` or `shaft.end` on arbitrary axes, or a matching cardinal cap. The sketch circle can be offset. See [the stud](../examples/stud.acl).
- Both helical cuts default to `hand: right` and accept `hand: left`. The cutter is limited to 100 turns including overtravel. External roots are flat. Set `runout: 1.5 mm` to taper the helical depth at the shoulder or the bottom of an explicitly deep blind hole. Leave at least one pitch of full depth.
- Use `thread(bore.walls, pitch: 1.5 mm, depth: 0.5 mm)` on a circular cut or `thread(shaft.sides, pitch: 1.5 mm, depth: 0.5 mm)` on a cylinder to specify radial depth. The default spans the available height. Supply `from` and `length` for a shorter segment.
- A custom thread uses a 60° included angle. For pitch `P` and depth `D`, the axial root flat is `P/4` inside a bore and `P/6` on a shaft. The remaining crest flat is `P − root_flat − 2D/√3`. Read `included_angle_deg`, `root_flat_mm`, `crest_flat_mm` and `class: null` under `details.metadata.thread_geometry`. These are nominal values before later operations such as cutting flats. Custom threads do not support a tolerance class, runout or automatic engagement verification.
- With `mirror:` on a part or assembly, Partdown 2 keeps the specified thread hand through nested reflections. The starting angle can still change. Even with matching pitch and hand, the crests can overlap if the axial positions and angles put the grooves in phase. Check the assembled pose with `check no_collisions()`. Both `thread_profile` and `arc_projection` block strict export.
- Use `class: "6g"` on an external thread and `class: "6H"` on a modelled bore. ACL supports the coarse M4, M5, M6, M8, M10 and M12 [metric limits](https://www.elesa-ganter.com/siteassets/technical/DIN13_ISO_Metric_Threads_EN.pdf#page=1). At maximum material the external diameters are reduced by 22, 24, 26, 28, 32 and 34 µm respectively. The bore uses the basic profile. ACL models one limit, without process variation, coatings or gauge certification.
- With two directly named helical parts, `fit threads = threaded(bolt, nut, min_engagement: 3 mm)` checks coaxiality, diameter, pitch, hand, axial overlap and relative phase in the evaluated pose. The minimum defaults to one full pitch. The axial phase tolerance for the 60° flanks is the diametral allowance divided by 2√3. ACL also samples both flanks of each finished solid at four stations per turn. Read `details.metadata.relationships.threads.engagement`. Use `check no_collisions()` separately to test the full shapes. Explicit `min_engagement` requires two modelled threads. Smooth shanks and pilot drills use the envelope test described above.

## Plates and through holes

The [ACL](../examples/jig.acl), [Partdown 2](../examples/jig-v2.part) and [Partdown 3](../examples/jig-v3.part) jigs use one centred XY sketch, one extrusion and two through holes. For this form the compiler builds the solid in one sweep. Use a rectangle with an optional uniform corner radius or a circle specified by diameter. A positive corner radius must be less than half the shorter side.

- `extrude(plan, height)` grows from Z = 0 towards positive Z. With `both: true` it spans from −height/2 to +height/2.
- `hole(plate.top, at: points, d: diameter)` accepts a point or list of XY points. On `plate.bottom` the local Y axis is reversed. Every bore must clear the outer contour, including rounded corners, and all earlier bores from either face by more than 0.000001 mm. A simple plate supports up to 64 holes and dimensions from 0.001 to 1,000,000 mm.
- A frame on either cap, such as `frame seat = place(plate.top)`, preserves the through-hole checks and count. The general feature path handles selections that need intermediate geometry. When the final bore count is unknown, `info --json` reports `holes: null`.
- STEP keeps planar faces and cylindrical walls. Binary STL uses 32-bit coordinates. The plate mesh limits chord error using the smallest radius and the narrowest wall. If rounding would use up the available precision, request STEP instead. Keep the source for parametric edits.
