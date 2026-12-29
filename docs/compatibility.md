# Compatibility and file evidence

ACL accepts a subset of Partdown. The scope below comes from public designs and independent checks. No complete official Partdown 3 conformance suite was used. Matching dimensions and volume cannot prove identical surfaces, motion, force behaviour, manufacturing fit or language semantics.

## File results

The [input manifest](../tools/partdown3.json) pins 111 distinct, unmodified source files across eight repositories. The [reference manifest](../tools/reference.json) pins 21 published STEP files, including 18 with ShapeKit headers. The corpus is a convenience sample. Dependency files are tested both as standalone designs and through their parents.

| Group | Files | STEP verified | STL verified |
| --- | ---: | ---: | ---: |
| Initial selection | 37 | 36 | 36 |
| Additional sibling dependencies | 23 | 23 | 23 |
| Spring and external thread | 2 | 2 | 2 |
| Additional parts | 49 | 49 | 49 |
| **Default positions** | **111** | **110** | **110** |

All 106 individual parts and four of five assemblies exported at their defaults. In a separate run the remaining [gauge assembly](https://github.com/gopro2027/ArduinoAirSuspensionController/blob/972173189e9e8031753e022e46e52a4cd18cc7eb/3d%20Prints/Waveshare%201.75%20Gauge%20Housing%2052mm/source/main.asm.txt) exported and verified with `--pose apart`. At rest, the board intersects all three screw shanks. A threaded fit is declared, and the screw shanks are modelled at 2 mm inside 1.6 mm pilot holes. ACL keeps the explicit collision check active. It does not infer that all material interference is a correct thread engagement.

Independent STEP readback uses Open Cascade, exact solid count, valid topology, axis extents within 0.05 mm and summed volume within 0.1% or 0.001 mm³. STL checks include paired oriented edges, finite nondegenerate triangles, binary length and integrated signed volume within 1%. These test exported shapes against the compiler's own measurements.

**20 of 21 comparisons with published STEP files** also passed the STEP criteria. In PulsePhone, the [standalone camera file](https://github.com/pulseopen/PulsePhone/blob/c88dd12d846da42dc12cd1197eee0749bd4c8446/case/modules/camera_module.step) is 2.5 mm high with volume 598.24 mm³. The [source](https://github.com/pulseopen/PulsePhone/blob/c88dd12d846da42dc12cd1197eee0749bd4c8446/case/source/camera_module.part.txt) produces 3.5 mm and 575.0012 mm³, matching a solid in the [published assembly](https://github.com/pulseopen/PulsePhone/blob/c88dd12d846da42dc12cd1197eee0749bd4c8446/case/pulsephone_case.step). The standalone comparison remains a mismatch. The tool reports aggregate assembly comparisons and records each body's measurements separately.

## Supported paths and limits

| Area | Evidence and limitations |
| --- | --- |
| ACL, V2 and V3 | The [three jig programs](../examples/) have identical stock output. V2 parameters need explicit types. Use explicit units for V3 dimensional literals. |
| General parts | Multiple sketches, placed planes, cuts, profile booleans, extrusions, revolutions, blind and stepped holes, blends, patterns, sweeps and imports use the [pinned PartUp backend](https://github.com/pzfreo/partup/blob/0d8466183a38f47b843cf4bdbf0cc2756500c130/docs/guide/partdown-3/index.md). Feature combinations remain partial. |
| Assemblies | Sibling parts and assemblies, frames, repeated instances, joints, followers, named poses, relationships, static clearance and collision checks. Nonempty collision sweeps and continuous dynamics are outside the verified scope. |
| Metadata | Named materials and properties, colours, purchased components, mass declarations, designations and process routes appear in JSON when supplied by the evaluator. Mechanical board models have no circuit semantics. |
| Threads and springs | Tapped holes use pilots. A literal exterior thread on a centred upright cylinder can produce a simplified right-handed helical cut. A variable-pitch coil takes literal spans and one more pitch value than spans. The sampled spline assumes linearly changing pitch. End treatment, profile class and tolerances need independent references. |
| Gears and strokes | Literal shifted spur gears use a 20° involute with four chords per flank. Literal open polylines of at least three points use flat caps and miter joins. These choices reproduce the tested med_pill solids. No meshing analysis is implied. |
| Compatibility translations | Rim selectors, global nearest-edge fallback, bold sans font substitution, projection of rounded line endpoints onto arcs within 0.00005 mm, and sequential recess cuts for separate pilots issue warnings. Review the results or use `--strict` to reject warnings. |
| Open issues | General sheet-metal flanges, arbitrary thread features, complete font parity, all cross-file expressions, dynamic sweeps and exhaustive imported formats have no parity guarantee. |

## Reproduce the comparisons

Build the Rust CLI, then use Python 3.12 and the optional Open Cascade binding in an isolated environment. Downloaded models stay in the chosen directories outside the checkout. The test tool verifies SHA-256 before evaluation. Omit `--fetch` to rerun offline.

```sh
cargo build --release --locked
python3 -m venv ../acl-check
../acl-check/bin/python -m pip install cadquery-ocp-novtk==8.0.1.2
../acl-check/bin/python tools/verify.py ../cases --fetch --references ../references --report ../step.json
../acl-check/bin/python tools/verify.py ../cases --format stl --report ../stl.json
target/release/acl info ../cases/p0/main.asm.txt --pose apart --json
```

The complete comparison returns a nonzero status while any default build or comparison fails. Inspect the JSON even on failure. The two discrepancies above are retained. Use `--group extended` for a focused spring and stud run. The Rust suite runs without fetching any external design files.
