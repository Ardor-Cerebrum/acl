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

- A local `use base = part("body.acl")` binds one sibling. The referenced file owns its header. An imported child may also be a `.part` or `.asm`. If the named part or assembly is missing, a matching `.part.txt` or `.asm.txt` is tried. A project can mix ACL and Partdown files. See [slider](../examples/slider/).
- Import paths must name regular files in the same directory. No absolute paths, subdirectories, hidden names, symlinks or cycling dependencies. The loader caps depth at 16, sibling count at 256, text at 1 MiB per file, binary assets at 16 MiB each and project inputs at 32 MiB. The temporary stage contains only referenced inputs.
- `let z0 = base.seat_z` in an assembly can use simple scalar expressions from an unmodified sibling. Supported expressions include numbers with units, references, negation and arithmetic. Complex bindings and cross-file parameter overrides have narrower support.
- Frames specify a location, a Z direction and optionally an X direction. Joint examples include fixed, revolute and prismatic. A named `pose raised = [lift: 20 mm]` supplies coordinates to independent joints. `--pose raised` rebuilds the assembly, including followers and checks. There is no continuous collision guarantee between poses.
- Mechanical features and metadata use PartUp's [shared grammar](https://github.com/pzfreo/partup/tree/0d8466183a38f47b843cf4bdbf0cc2756500c130/docs/guide/partdown-2/reference). This link describes the dependency. ACL's [evidence and limits](compatibility.md) take precedence for this implementation.
- Output units are mm and mm³. Assembly volume sums individual solids. Overlap and fit checks depend on the statements in the model. A successful export alone cannot establish manufacturability.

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
