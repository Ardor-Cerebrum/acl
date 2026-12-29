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

## Independent compiler and comparisons

The ACL compiler reads the original source. Its release graph contains no PartUp, partup-ir or Git forks. The only general solid library is [SpringRep 2.6.1](https://crates.io/crates/springrep/2.6.1) from Springcraft. Both engines use related geometry code, so agreement between compilers is weaker evidence than a published model.

The [comparison tool](../tools/compare.py) ran the same 111 sources through the standalone [PartUp 0.2.23](https://github.com/pzfreo/partup/tree/0d8466183a38f47b843cf4bdbf0cc2756500c130) executable. It stages identical bytes for both programs with the trailing `.txt` removed from filenames. The tool checks reported solid counts, extents and volumes with the STEP tolerances above.

| Outcome at default settings | Files |
| --- | ---: |
| Matching measurements | 101 |
| Built only by ACL | 8 |
| Different measurements | 1 |
| Both rejected a collision | 1 |
| Built only by PartUp | 0 |

The eight ACL-only builds were the phone cover and assembly, variable-pitch spring, stud, keyed lock, pinion, plinth and scale plate. A successful build alone cannot establish which interpretation is right.

For [lock_cam](https://github.com/quibueno/med_pill/blob/d96f7637a48ade7ea26ff7316f2f92efa2ce33ac/hardware/fonte-partdown/lock_cam.part.txt), ACL's flat-ended stroke gives 1,554.44 mm³ and PartUp gives 1,712.50 mm³. The [publisher's STEP](https://github.com/quibueno/med_pill/blob/d96f7637a48ade7ea26ff7316f2f92efa2ce33ac/hardware/step/13-came-da-trava.step) measures 1,554.44 mm³.

As a separate regression check, all 110 successful default builds and the alternate gauge pose matched the [previous ACL executable](https://github.com/Ardor-Cerebrum/acl/commit/869403adc6a640cbb04fcf3595fa0b30297c6add) on geometry and published frames. The frame comparison uses a Euclidean tolerance of 0.00001 on origins in mm and on unit X and Z vectors. Both versions refused to build the gauge at rest. This earlier executable included ACL translations before PartUp evaluation.

## Supported paths and limits

| Area | Evidence and limitations |
| --- | --- |
| ACL, V2 and V3 | The [three jig programs](../examples/) have identical stock output. V2 parameters need explicit types. Use explicit units for V3 dimensional literals. |
| General parts | Multiple sketches, placed planes, cuts, profile booleans, extrusions, revolutions, blind and stepped holes, blends, patterns, sweeps and imports are evaluated by ACL using the official SpringRep crate. Feature combinations remain partial. |
| Assemblies | Sibling parts and assemblies, frames, repeated instances, joints, followers, named poses, relationships, static clearance and collision checks. Nonempty collision sweeps and continuous dynamics are outside the verified scope. |
| Metadata | Named materials and properties, colours, purchased components, mass declarations, designations and process routes appear in JSON when supplied by the evaluator. Mechanical board models have no circuit semantics. |
| Threads and springs | Tapped holes use pilots. An exterior thread on a centred upright cylinder can produce a simplified right-handed helical cut. A variable-pitch coil takes positive turn intervals and one more pitch value than spans. The sampled spline assumes linearly changing pitch. End treatment, profile class and tolerances need independent references. |
| Gears and strokes | Shifted spur gears use a 20° involute with four chords per flank. Open strokes have flat caps. Polylines use miter joins. These choices reproduce the tested med_pill solids. No meshing analysis is implied. |
| Precision | Nearest-edge selection is limited to the requested faces. Bold sans substitution, miter joins, projection of rounded line endpoints onto arcs within 0.00005 mm, and intersecting recesses with separate pilots issue warnings. Review the results or use `--strict` to reject warnings. |
| Open issues | SVG and STL imports, general sheet-metal flanges, arbitrary thread features, frame arrays, full font coverage, general cross-file expressions and dynamic collision sweeps are outside the implemented subset. Unsupported operations fail. Historical behaviour outside the corpus may differ. |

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


### Optional compiler comparisons

Build the external tools separately in fresh directories. The reference executables and models stay outside the ACL tree.

```sh
git clone https://github.com/pzfreo/partup.git ../reference-partup
git -C ../reference-partup checkout --detach 0d8466183a38f47b843cf4bdbf0cc2756500c130
cargo build --release --locked --no-default-features --bin partup --manifest-path ../reference-partup/Cargo.toml
python3 tools/compare.py ../cases --partup ../reference-partup/target/release/partup --report ../partup.json

git worktree add --detach ../reference-acl 869403adc6a640cbb04fcf3595fa0b30297c6add
cargo build --release --locked --manifest-path ../reference-acl/Cargo.toml
python3 tools/compare.py ../cases --legacy ../reference-acl/target/release/acl --report ../legacy.json
```

The legacy command needs a checkout with that commit in its history. Both comparisons exit with a nonzero status for any difference, tool error or rejection, including the documented collision. A shared rejection is recorded separately from a geometric match.
