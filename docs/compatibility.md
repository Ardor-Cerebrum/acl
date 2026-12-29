# Compatibility and file evidence

ACL accepts a subset of Partdown. The scope below comes from public designs and independent checks. No complete official Partdown 3 conformance suite was used. Matching dimensions and volume cannot prove identical surfaces, motion, force behaviour, manufacturing fit or language semantics.

## Original files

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

## Project checks

The [project manifest](../tools/partdown3-projects.json) adds 294 sources from eight more repositories. Across the two manifests all 405 files declare Partdown 3 and have distinct source hashes. A dependency and its parent count separately. Each file is evaluated unedited in its original sibling context, at default parameters and pose. The comparison column uses [ACL before this extension](https://github.com/Ardor-Cerebrum/acl/commit/2c84eb84a7096dc19e8f9b998c34ec3d1f6f09c6).

| Group | Repository | Sources | Previous info | Current info | Both exports |
| --- | --- | ---: | ---: | ---: | ---: |
| 0 | zephyr-m/okey-dokey | 47 | 19 | 34 | 34 |
| 1 | HermiTech-L3C/RAVEN-AMPS | 17 | 12 | 17 | 17 |
| 2 | pzfreo/partdown-conformance | 94 | 0 | 94 | 94 |
| 3 | shlayb/Mini-dog-robot | 22 | 12 | 17 | 17 |
| 4 | SaieshwarTech/eeg-speech-headband | 33 | 26 | 30 | 30 |
| 5 | ivanhawkes/maker | 19 | 3 | 19 | 19 |
| 6 | iva-a-an/3d_print | 7 | 4 | 4 | 4 |
| 7 | qiaob/3d-resources | 55 | 38 | 52 | 52 |
| | **Additional inputs** | **294** | **114** | **267** | **267** |

`info` constructs and measures the model. The export column requires both STEP and STL output and an independent integration of the STL triangle volume. STEP readback is a separate test. None of these figures gives a percentage of the language supported.

- The [94 community pilot cases](https://github.com/pzfreo/partdown-conformance/tree/519df1871859f841778da10e022df07e566f4578/pilots/v3) passed Open Cascade STEP readback and STL checks. All 67 cases with numerical controls passed volume checks at 0.00001 relative or 0.00001 mm³ absolute tolerance. For 30 cases with centroid targets the distance was below 0.001 mm. The other 27 cases test construction and export consistency only.
- All 17 [RAVEN-AMPS sources](https://github.com/HermiTech-L3C/RAVEN-AMPS/tree/55382f33c08f02253f73a452b16b0f205963dd6b/cad) passed readback. All 13 available comparisons passed, including the 30-solid assembly. Summed volume differs by about 0.003%. The front panel, rear panel and power key have measurable differences inside tolerance. No per-face identity is claimed.
- The 23-solid robot arm, its upper link, the speaker body and the charging dock have separate readback checks. A successful arm assembly does not imply the whole robot builds.
- Combining both manifests gives 33 matches among 34 completed publisher STEP comparisons. The Mini-dog assembly fails while building components. Its published STEP remains untested and is excluded from that ratio.

### Remaining failures

The following are the first observed blockers. A dependent file may reveal further issues once its inputs build.

| Group | Failing sources | First blocker |
| --- | ---: | --- |
| 0 | 13 | SpringRep reports surface intersections in 12 imported triangle meshes. The main assembly needs those parts. The cause of each intersection has not been established. |
| 3 | 5 | Blends or mitres on ekor, kaki, kepala and tutup fail. The main assembly loads tutup. The lid also uses a variable shell thickness. |
| 4 | 3 | Front and rear band fillets plus the dependent headband assembly. |
| 6 | 3 | A concave brace fillet on mount, also required by cap and main. |
| 7 | 3 | The curved back fails during shelling and prevents the parent assembly. The abdomen fails during a split of scaled and trimmed geometry. |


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

As a separate regression check, all 110 successful default builds and the alternate gauge pose matched the [previous ACL executable](https://github.com/Ardor-Cerebrum/acl/commit/2c84eb84a7096dc19e8f9b998c34ec3d1f6f09c6) on geometry and published frames. The frame comparison uses a Euclidean tolerance of 0.00001 on origins in mm and on unit X and Z vectors. Both versions refused to build the gauge at rest. This previous build already used the native ACL compiler.

## Supported paths and limits

| Area | Evidence and limitations |
| --- | --- |
| ACL, V2 and V3 | The [three jig programs](../examples/) have identical stock output. V2 parameters need explicit types. Use explicit units for V3 dimensional literals. |
| General parts | Multiple sketches, placed planes, cuts, profile booleans, extrusions, revolutions, blind and stepped holes, blends, patterns, sweeps and imports are evaluated by ACL using the official SpringRep crate. Feature combinations remain partial. |
| Assemblies | Sibling parts and assemblies, frames, repeated instances, joints, followers, named poses, relationships, static clearance and collision checks. A finite sweep checks 21 samples per independent joint. Poses can address nested joints. Single-driver sampling cannot verify continuous or simultaneous motion. |
| Metadata | Named materials and properties, colours, purchased components, mass declarations, designations and process routes appear in JSON when supplied by the evaluator. Mechanical board models have no circuit semantics. |
| Threads and springs | Tapped holes use pilots. An exterior thread on a centred upright cylinder can produce a simplified right-handed helical cut. A variable-pitch coil takes positive turn intervals and one more pitch value than spans. The sampled spline assumes linearly changing pitch. End treatment, profile class and tolerances need independent references. |
| Gears and strokes | Shifted spur gears use a 20° involute with four chords per flank. Open strokes have flat caps. Polylines use miter joins. These choices reproduce the tested med_pill solids. No meshing analysis is implied. |
| Precision | Nearest-edge selection is limited to the requested faces. Bold sans substitution, miter joins, projection of rounded line endpoints onto arcs within 0.00005 mm, and intersecting recesses with separate pilots issue warnings. Review the results or use `--strict` to reject warnings. |
| Additional solids | Open and closed inward shells, neutral-plane draft, two-distance chamfers, drilled-axis arrays and planar splits. A complete revolved blank can also be hollowed by revolving its inward-offset meridian. Topology and kernel restrictions still apply. |
| Surfaces and bends | Rectangular sample grids use tensor-product B-splines, reducing exact quadratics where possible. Only flush 90° flanges on a rectangular XY base are supported. The observed relief dimensions assume inner radius equal to stock thickness and K = 0.45. Both operations emit warnings. |
| Mesh stock | ASCII, binary and base64-wrapped binary STL inputs must yield a valid solid. Invalid mesh results block export. An STL output triangle collapsing to zero area triggers one finer tessellation with the same integrity checks. |
| Other open issues | SVG imports, general sheet metal, variable-wall shells, arbitrary thread forms, comprehensive font support, general cross-file expressions and continuous collision detection remain outside the verified subset. |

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


### Additional project checks

```sh
python3 tools/projects.py ../projects --fetch --report ../info.json
python3 tools/projects.py ../projects --mode exports --report ../exports.json
../acl-check/bin/python tools/projects.py ../projects --mode readback --group 1 --group 2 --report ../controls.json
../acl-check/bin/python tools/projects.py ../projects --mode readback --group 5 --report ../dispenser.json
../acl-check/bin/python tools/projects.py ../projects --mode readback --group 4 --group 7 --case 7/arm.asm.txt --case 7/upper_arm.part.txt --case 7/egg.part.txt --case 4/dock.part --case 4/speaker_body.part --report ../focused.json
```

The group numbers match the table. A case filter narrows evaluation while retaining sibling assets. All required files are hash-checked before evaluation. The tool exits nonzero if any selected case fails and saves the full diagnostics in the report. Use `--acl path/to/acl` to evaluate the same files with an earlier build.

### Optional compiler comparisons

Build the external tools separately in fresh directories. The reference executables and models stay outside the ACL tree.

```sh
git clone https://github.com/pzfreo/partup.git ../reference-partup
git -C ../reference-partup checkout --detach 0d8466183a38f47b843cf4bdbf0cc2756500c130
cargo build --release --locked --no-default-features --bin partup --manifest-path ../reference-partup/Cargo.toml
python3 tools/compare.py ../cases --partup ../reference-partup/target/release/partup --report ../partup.json

git worktree add --detach ../reference-acl 2c84eb84a7096dc19e8f9b998c34ec3d1f6f09c6
cargo build --release --locked --manifest-path ../reference-acl/Cargo.toml
python3 tools/compare.py ../cases --legacy ../reference-acl/target/release/acl --report ../legacy.json
```

The legacy command needs a checkout with that commit in its history. Both comparisons exit with a nonzero status for any difference, tool error or rejection, including the documented collision. A shared rejection is recorded separately from a geometric match.
