# ACL 1 reference

The header selects the parser. A file contains one named part and a sequence of declarations evaluated in source order. A part needs exactly one sketch and one extrusion. Declarations can refer to earlier names. Names are unique within a part. Use `//` for comments.

## Grammar

```ebnf
file      = "acl" "1" "part" string "{" { statement } "}" ;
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

## Parameters and arithmetic

- Lengths normalize to mm. A bare numeric literal in a geometric argument or an explicit length parameter uses mm.
- An inferred parameter with a length value has type `length`. An inferred unitless parameter has type `ratio`. Counts must be integers. Counts and ratios act as dimensionless factors.
- Use `param width = 2 cm in 1..4 cm` for a range from 10 to 40 mm. Prefer explicit units on both bounds of computed expressions. Range endpoints are inclusive. Overrides must reference a declared parameter. Both the default and override must satisfy the range.
- Multiplying two lengths, adding a ratio to a length, dividing by zero or producing a non-finite value fails. Length divided by length gives a ratio.

## Geometry

All profiles are centred at the origin. `rect(width, height, corner: r)` uses a circular radius at each corner. A nonzero radius must be less than half the shorter side. `circle(d: diameter)` takes a diameter.

An extrusion grows from z = 0 towards positive Z. With `both: true` it spans from −height/2 to +height/2. Each hole uses the extrusion's top face and passes through the entire thickness. Positions are XY offsets from the origin. Holes cannot touch each other or the outer contour. The compiler uses a clearance tolerance of 0.000001 mm. A successful compile makes no manufacturing or load-bearing guarantees.

The current limits are 1 MiB of source, 100,000 tokens, 64 levels of expression nesting and 64 holes. Profile dimensions, height, diameters and positive corner radii must be within 0.001 to 1,000,000 mm.

## Output

- Volume comes from analytic profile area minus hole areas, multiplied by height.
- STEP uses AP214 advanced B-rep with planar and cylindrical surfaces, shared edges and a closed shell. The header uses a fixed timestamp for reproducible builds.
- STL uses mm coordinates, 32-bit floats and 96 chords per full circle. Very thin walls may be unrepresentable. The exporter rejects degenerate facets, invalid cap winding and unpaired edges. Use STEP to retain curves.
- Keep the source file for parametric edits. Exports capture a resolved shape.
