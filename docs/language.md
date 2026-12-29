# ACL 1 reference

Each file declares a dialect and one design. The optional module selector defaults to `mechanics`. A standalone `part` can include imported shapes, ordered features, metadata and geometric checks. An `assembly` joins instances using named frames.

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

## Mechanical projects

- A local `use base = part("body.acl")` binds one sibling. Use `use tile = part("tile.acl", edge: 3 cm)` to override a parameter or `use pair = part("pin.acl", copies: 2)` to place multiple instances in an assembly. The referenced file owns its header. An imported child may also be a `.part` or `.asm`. If the named part or assembly is missing, a matching `.part.txt` or `.asm.txt` is tried. A project can mix ACL and Partdown files. See [slider](../examples/slider/).
- Import paths must name regular files in the same directory. No absolute paths, subdirectories, hidden names, symlinks or cycling dependencies. The loader caps depth at 16, sibling count at 256, text at 1 MiB per file, binary assets at 16 MiB each and project inputs at 32 MiB. Components are evaluated in memory. A sibling STEP solid can be introduced with `blank = import("stock.step")`. Partial STEP imports fail. Binary STL, ASCII STL and binary STL encoded as one base64 string can supply closed mesh stock. The importer accepts at most 100,000 triangles. Use `import("stock.stl", scale: [2,1,1], origin: [4,0,0])` for positive per-axis scale factors about a fixed point. Use mm for mesh coordinates.
- `let z0 = base.seat_z` uses the evaluated scalar of a sibling, including its parameter overrides. Component parameters are evaluated in their own scope. Lengths normalize to mm, angles to degrees and mass to grams.
- Frames specify a location, a Z direction and optionally an X direction. Joint examples include fixed, revolute and prismatic. A named `pose raised = [lift: 20 mm]` supplies coordinates to independent joints. `--pose raised` rebuilds the assembly, including followers and checks. A parent pose can set a nested coordinate such as `pose raised = [arm.lift: 20 mm]`. The parent re-evaluates the selected subassembly's placement and checks. The child must be independently valid at its default and identify a single instance.
- Output units are mm and mm³. Assembly volume sums individual solids. Overlap and fit checks depend on the statements in the model. A successful export alone cannot establish manufacturability.

## General mechanical features

The compiler reads ACL and the supported Partdown dialects into the same syntax tree. Identifiers are scoped to the design. An expression such as `sqrt(width * width + rise * rise)` produces a length. Calls accept positional arguments followed by named arguments. Unknown feature operations and duplicate arguments are errors.

- Declare dimensions with `param` and `let`. Use `let box = formula(w, is: rect(w, w))` for a reusable profile. A comparison like `check pitch >= wire + 0.4 mm` blocks a part that violates a design constraint.
- Declare sketches on `xy`, `xz`, `yz`, a named frame or a feature face. An offset follows the plane normal. For example, `xz(4 mm)` lies at Y = −4 mm. Profile names used by other profiles are construction geometry. The remaining profiles are combined.
- Combine profiles with `+`, `-` and `&`. Place shapes with `turn`, `mirror`, `spin` and `repeat`. Point lists can come from `grid`, `row`, `ring`, `mirrored` and rectangular or circular `spread`. Use `plot(u, from: -1, to: 1, count: 5, at: [u * 5 mm, 0])` to sample an expression at equal intervals including the endpoints. The local variable is scoped to `at`. Counts range from 2 to 1024. Lists use zero-based indices.
- An extrusion adds material. `cut(plan)` crosses the entire part on both sides of the sketch. A depth limits the cut to the negative normal. A negative `from` offset starts it above the plane. `cut(plan, axis: y)` makes a revolved cut. `hole` supports depths, counterbores, 90° countersinks and selected metric pilot sizes.
- A three-point `arc(end, through: point)` passes through a supplied point. A single ellipse, its union, intersection or difference with an axis-aligned sharp rectangle on the right, and a standalone path containing a spline can retain native curves. Boolean operations on splines bound the deviation of chords to 0.002 mm before clipping. Other ellipse combinations can require discretisation.
- Use `text("ACL", height: 3 mm, font: sans)` for regular lettering or `font: bold` for the default weight. Both bundled fonts use polygonal ASCII outlines.
- Subtract `gear(48, module: 1 mm, inside: true, backlash: 0.08 mm)` from a disk for a ring. The internal profile is a cutter. Its tooth space widens with backlash. Internal profile shift is unsupported. Review the [measured flank difference](mechanics-audit.md).
- In `info --json`, `details.metadata.pilot_diameters_mm` records the drilled diameter for each pilot. For cut flanks, `thread_geometry` reports the basic major and minor diameters, pitch in mm and hand instead. `details.metadata.recess_overlap_mm` records the largest projected overlap of adjacent head recesses in a hole pattern. Check actual fastener envelopes separately.
- Use `b.top.near([x,y,z])` to identify one surviving face by a point on it or `b.side(edge[0])` to select the first straight polygon side in an edge query. A hole can use planar or coplanar world coordinates. A countersink accepts `countersink_angle` as an included angle.
- Use `shell(wall: 1 mm)` to hollow a solid or add `open: b.top` to leave an opening. Set local thickness with `shell(open: b.bottom, wall: 2 mm, except: [[b.top, 3 mm]])`. Each exception needs a retained face and a positive thickness. A blind linear cut exposes its end face as `pocket.floor`. Use `draft(b.near([6,0,1]), angle: 5 deg, from: xy(0))` for a selected face. Two-distance chamfers require a reference face, as in `chamfer(edges(near: [8,0,9]), [1,3], along: b.top)`.
- `split(by: xy(3 mm), half: 0)` keeps the negative side of a plane. Use 1 to keep the side towards the normal. Both sides must contain material. `cut(surface: grid, toward: [0,0,1])` removes material towards the given vector. Rows and columns of the grid must each contain 2 to 64 samples, evenly spaced on projection onto a rectangle covering the body. See [crowned pad](../examples/crown.acl).
- `flange(sheet.front, 12 mm, flush: true)` bends a rectangular XY sheet through 90°. The inner radius equals the thickness. Optional `inset` adds relief. This operation issues a warning because the relief and neutral axis assumptions need validation for the actual process.
- `skin(grid, thick: 1 mm, side: inside)` adds a plate along the negative grid normal. `cut(skin: grid, thick: 1 mm)` removes the same volume. Use 2–64 rows and columns. Row direction crossed with column direction determines the normal. Planar parallelograms with increasing stations use an exact extrusion. Curved grids use a spline surface with a sampled normal offset. Repeated stations, reversed normals and detected folds fail. The sampled thickness check cannot exclude local self-intersections between probes.
- `tube(spline([[0,0,0],[10,5,0],[20,0,0]]), d: 4 mm, wall: 1 mm)` sweeps an annulus. Supply the path once, positionally or with `along:`. Wall thickness must be positive and smaller than the radius. Omitting it gives a solid section. Spatial spline paths use a natural cubic with chord-length parameters. A uniform list of pitch values produces a constant-pitch helix.
- Other operations include revolutions, lofts, external threads, fillets and chamfers. See [limits and approximations](compatibility.md) before using their output.
- Materials, colours, bought components, mass, designations and process routes are reported in JSON. Colour metadata does not guarantee per-face styling in STEP.
- In assemblies, `same_way: true` aligns frame normals. A prismatic coordinate translates along the parent Z axis and a revolute coordinate turns about it. Every copy can have one placement joint. Unattached components stay at the world origin. A pose drives independent joints. Collision and clearance checks run on the selected placement.
- A follower uses a dimensionless ratio for like motions. Use `ratio: 20 deg/mm` or `ratio: 0.5 mm/deg` for mixed motions. A translating follower can instead specify `per_turn: 12 mm` per revolution of the leader. An explicit `at` anchors the follower at the leader’s rest position. Otherwise the follower uses the scaled leader coordinate plus any `offset`. Mounting angles and gaps stay fixed.
- Use `frame seats = axis(bores, at: b.top)` to expose hole axes in drilling order. A joint from `plate.seats` to `pins.base` can place a matching number of copies. Use `check no_collisions(sweep: [lift])` to additionally check 21 equally spaced positions over each listed driver's finite limits. Followers move at each sample, with the remaining independent coordinates held fixed. This check can miss collisions between samples or during combined motion. The warning blocks strict export.

- A part instance can specify `mirror: yz`, `xz` or `xy`. ACL reflects its geometry and frame origins, X and Z axes and reconstructs a right-handed frame. Other copies retain their own placement. A revolute joint can record a declared component with `motor: drive`. This association does not simulate torque or dynamics.
- With `fit threads = threaded(screw, receiver)`, `check no_collisions()` can recognize interference confined to a coaxial shank and pilot. The pilot radius must be at least 75% of the shank radius and smaller than it. ACL tests the remaining geometry on a temporary copy and reports the original overlap in `thread_engagements` with a warning. Misalignment, a head fouling the part or contact beyond the bore can still fail. The ratio is a modelling heuristic. Use thread tables and material-specific constraints for design.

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
- Both helical cuts default to `hand: right` and accept `hand: left`. The cutter is limited to 100 turns including overtravel. Both emit a warning. Fit class, root rounding and runout require independent design checks. A declared assembly fit still uses the coaxial envelope check.

## Original stock grammar

Simple centred profiles retain ACL's original analytic exporter. The grammar below describes only this fast path. General parts use the feature compiler. Both paths accept the optional module selector.

```ebnf
file      = "acl" "1" [ "module" "mechanics" ] "part" string "{" { statement } "}" ;
statement = material | param | binding | sketch | extrusion | drilling ;
material  = "material" string ;
param     = "param" id [ ":" ("length" | "count" | "ratio") ] "=" expr
            [ "in" expr ".." expr ] [ string ] ;
binding   = "let" id "=" ( expr | point | points ) ;
sketch    = "sketch" id "on" "xy" "{" id "=" profile "}" ;
profile   = "rect" "(" expr "," expr [ "," "corner" ":" expr ] ")"
          | "circle" "(" "d" ":" expr ")" ;
extrusion = id "=" "extrude" "(" id "," expr [ "," "both" ":" ("true" | "false") ] ")" ;
drilling  = id "=" "hole" "(" id "." "top" "," "at" ":" ( id | point | points )
            "," "d" ":" expr ")" ;
points    = "[" point { "," point } "]" ;
point     = "[" expr "," expr "]" ;
expr      = product { ("+" | "-") product } ;
product   = atom { ("*" | "/") atom } ;
atom      = number [ "mm" | "cm" | "m" | "inch" ] | id | "-" atom | "(" expr ")" ;
```

Identifiers begin with an ASCII letter or underscore and continue with letters, digits or underscores. Numeric literals are decimal with a leading digit. Strings use JSON quoting. The profile name inside the sketch is local. Material is optional descriptive text only.

### Stock parameters and arithmetic

- Lengths normalize to mm. A bare numeric literal in a geometric argument or an explicit length parameter uses mm.
- An inferred parameter with a length value has type `length`. An inferred unitless parameter has type `ratio`. Counts must be integers. Counts and ratios act as dimensionless factors.
- Use `param width = 2 cm in 1..4 cm` for a range from 10 to 40 mm. Prefer explicit units on both bounds of computed expressions. Range endpoints are inclusive. Overrides must reference a declared parameter. Both the default and override must satisfy the range.
- Multiplying two lengths, adding a ratio to a length, dividing by zero or producing a non-finite value fails. Length divided by length gives a ratio.

### Stock geometry

All profiles are centred at the origin. `rect(width, height, corner: r)` uses a circular radius at each corner. A nonzero radius must be less than half the shorter side. `circle(d: diameter)` takes a diameter.

An extrusion grows from z = 0 towards positive Z. With `both: true` it spans from −height/2 to +height/2. Each hole uses the extrusion's top face and passes through the entire thickness. Positions are XY offsets from the origin. Holes cannot touch each other or the outer contour. The compiler uses a clearance tolerance of 0.000001 mm. A successful compile makes no manufacturing or load-bearing guarantees.

The current limits are 1 MiB of source, 100,000 tokens, 64 levels of expression nesting and 64 holes. Profile dimensions, height, diameters and positive corner radii must be within 0.001 to 1,000,000 mm.

### Stock output

- Volume comes from analytic profile area minus hole areas, multiplied by height.
- STEP uses AP214 advanced B-rep with planar and cylindrical surfaces, shared edges and a closed shell. The header uses a fixed timestamp for reproducible builds.
- STL uses mm coordinates, 32-bit floats and 96 chords per full circle. Very thin walls may be unrepresentable. The exporter rejects degenerate facets, invalid cap winding and unpaired edges. Use STEP to retain curves.
- Keep the source file for parametric edits. Exports capture a resolved shape.
