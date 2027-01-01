# Compatibility and file evidence

ACL accepts a subset of Partdown. The scope below comes from public designs and independent checks. No complete official Partdown 3 conformance suite was used. Matching dimensions and volume cannot prove identical surfaces, motion, force behaviour, manufacturing fit or language semantics.

**500 of 500** distinct public inputs exported STEP and STL at defaults, including **480 parts** and **20 assemblies**. Open Cascade reopened all 500 complete STEP files, including the [58-solid robot](#imported-meshes). Independent signed volume checks covered every STL. Of 41 comparisons with published STEP, 40 passed the aggregate checks. All 302 individual solids from seven published assemblies passed the same size and volume checks. See the [warning audit and remaining gaps](mechanics-audit.md).

## Original files

The [input manifest](../tools/partdown3.json) pins 111 distinct, unmodified source files across eight repositories. The [reference manifest](../tools/reference.json) pins 21 published STEP files, including 18 with ShapeKit headers. The corpus is a convenience sample. Dependency files are tested both as standalone designs and through their parents.

| Group | Files | STEP verified | STL verified |
| --- | ---: | ---: | ---: |
| Initial selection | 37 | 37 | 37 |
| Additional sibling dependencies | 23 | 23 | 23 |
| Spring and external thread | 2 | 2 | 2 |
| Additional parts | 49 | 49 | 49 |
| **Default positions** | **111** | **111** | **111** |

All 106 individual parts and five assemblies exported at their defaults. The [gauge](https://github.com/gopro2027/ArduinoAirSuspensionController/blob/972173189e9e8031753e022e46e52a4cd18cc7eb/3d%20Prints/Waveshare%201.75%20Gauge%20Housing%2052mm/source/main.asm.txt) also passed in the apart pose. At rest it declares a threaded fit. Three 2 mm shanks occupy 1.6 mm pilots. ACL reports these three interferences and checks for residual collisions beyond the declared [thread envelopes](language.md#mechanical-projects). The exported solids retain the overlap.

Independent STEP readback uses Open Cascade, exact solid count, valid topology, axis extents within 0.05 mm and summed volume within 0.1% or 0.001 mm³. STL checks include paired oriented edges, finite nondegenerate triangles, binary length and integrated signed volume within 1%. These test exported shapes against the compiler's own measurements.

**20 of 21 comparisons with published STEP files** also passed the STEP criteria. In PulsePhone, the [standalone camera file](https://github.com/pulseopen/PulsePhone/blob/c88dd12d846da42dc12cd1197eee0749bd4c8446/case/modules/camera_module.step) is 2.5 mm high with volume 598.24 mm³. The [source](https://github.com/pulseopen/PulsePhone/blob/c88dd12d846da42dc12cd1197eee0749bd4c8446/case/source/camera_module.part.txt) produces 3.5 mm and 575.0012 mm³, matching a solid in the [published assembly](https://github.com/pulseopen/PulsePhone/blob/c88dd12d846da42dc12cd1197eee0749bd4c8446/case/pulsephone_case.step). The standalone comparison remains a mismatch. The tool reports aggregate assembly comparisons and records each body's measurements separately. Centroid distance is reported as an additional diagnostic. Among the 21 comparisons, it exceeds 0.01 mm for p3/cover (0.07 mm) and four PulsePhone modules (1.03 mm for audio, display and mod, 2.22 mm for camera). Matching volume and size alone cannot establish placement.

## Project checks

The [project manifest](../tools/partdown3-projects.json) adds 389 sources. Groups 0–7 originally added 294. All 500 files across both manifests declare Partdown 3 and have distinct source hashes. A dependency and its parent count separately. Each file is evaluated unedited in its original sibling context, at default parameters and pose. The comparison column uses [ACL before this extension](https://github.com/Ardor-Cerebrum/acl/commit/2c84eb84a7096dc19e8f9b998c34ec3d1f6f09c6).

| Group | Repository | Sources | Previous info | Current info | Both exports |
| --- | --- | ---: | ---: | ---: | ---: |
| 0 | zephyr-m/okey-dokey | 47 | 19 | 47 | 47 |
| 1 | HermiTech-L3C/RAVEN-AMPS | 17 | 12 | 17 | 17 |
| 2 | pzfreo/partdown-conformance | 94 | 0 | 94 | 94 |
| 3 | shlayb/Mini-dog-robot | 22 | 12 | 22 | 22 |
| 4 | SaieshwarTech/eeg-speech-headband | 33 | 26 | 33 | 33 |
| 5 | ivanhawkes/maker | 19 | 3 | 19 | 19 |
| 6 | iva-a-an/3d_print | 7 | 4 | 7 | 7 |
| 7 | qiaob/3d-resources | 55 | 38 | 55 | 55 |
| | **Additional inputs** | **294** | **114** | **294** | **294** |

`info` constructs and measures the model. The export column requires both STEP and STL output and an independent integration of the STL triangle volume. STEP readback is a separate test. None of these figures gives a percentage of the language supported.

### Additional projects

These four groups use [a3be83e](https://github.com/Ardor-Cerebrum/acl/commit/a3be83e51bdab5c91f07cfd27bc1bb0318e51d4d) as their baseline. The new builds are the adhesive hose, internal gear and their two parents.

| Group | Repository | Sources | Previous info | Current info | Both exports |
| --- | --- | ---: | ---: | ---: | ---: |
| 8 | Youngermaster/corner-stack-shelf | 11 | 11 | 11 | 11 |
| 9 | sergiudanstan/pneumatic-02-destacking | 34 | 34 | 34 | 34 |
| 10 | sergiudanstan/pneumatic-38-glueing | 26 | 24 | 26 | 26 |
| 11 | sergiudanstan/robotic-gripper | 24 | 22 | 24 | 24 |
| | **New inputs** | **95** | **91** | **95** | **95** |

The six new STEP references cover the short leg, tall leg and four assemblies. They pass all aggregate checks. Across the 500 sources, 54 builds carry warnings. These include eight from the gripper and 13 that now build with repaired meshes. Of the 39 previously flagged files in the original 405, 33 still carry warnings. The [audit](mechanics-audit.md) separates these counts from the number of individual messages.

### SpringRep update at `a3be83e` (original 405)

With [SpringRep at cc3d43a](../vendor/springrep/UPSTREAM.md), 377 of 389 parts and 15 of 16 assemblies exported at their default positions. All 392 passed STEP readback and STL volume checks. Of these, 39 emitted warnings. The same 13 inputs failed as in [ACL at f8c232c](https://github.com/Ardor-Cerebrum/acl/commit/f8c232c15fc7e516ebc25a0314d653ac508591e2).

On macOS arm64, 390 models produced byte-identical STEP and STL files across the two builds. Only `3/ekor.part` and `3/main.asm` changed. Both retained their solid counts and extents, with absolute volume changes below 0.0000001 mm³. Building those two models with the new kernel and the previous ACL code reproduced the new files byte for byte.

The gauge's alternate pose and all four robot poses passed both export checks. In that revision both poses of `0/main.asm` failed on the same invalid meshes as its default. See the [current results](#imported-meshes). Separately, all 16 files under `examples/` and both named assembly poses passed both checks.

### Published models and numeric checks

- The [94 community pilot cases](https://github.com/pzfreo/partdown-conformance/tree/519df1871859f841778da10e022df07e566f4578/pilots/v3) passed Open Cascade STEP readback and STL checks. All 67 cases with numerical controls passed volume checks at 0.00001 relative or 0.00001 mm³ absolute tolerance. For 30 cases with centroid targets the distance was below 0.001 mm. The other 27 cases test construction and export consistency only.
- All 17 [RAVEN-AMPS sources](https://github.com/HermiTech-L3C/RAVEN-AMPS/tree/55382f33c08f02253f73a452b16b0f205963dd6b/cad) passed readback. All 13 available comparisons passed, including the 30-solid assembly. Summed volume differs by about 0.00046%. The front panel, rear panel and power key have measurable differences inside tolerance. No per-face identity is claimed.
- The 49-solid [Mini-dog assembly](https://github.com/shlayb/Mini-dog-robot) also matches its published STEP under the stated criteria. Total volume differs by about 0.00062% and the centroid by 0.00037 mm. Across the original 405 sources, 34 of 35 publisher comparisons pass the aggregate checks.

### Nine parts and their parent assemblies

With the previous ACL code and unmodified upstream SpringRep at `701a817`, only abdomen built among these nine parts. The remaining work involved both ACL and the [blend fixes](../vendor/springrep/UPSTREAM.md) submitted in [SpringRep #1103](https://github.com/springcraft-ai/springrep/pull/1103). No input edits, hidden parts or substitutions of published STEP data are used.

| Group | Parts that build | Assembly at default | Checks and limitations |
| --- | --- | ---: | --- |
| 3 | ekor, kaki, kepala, tutup | 49 solids | 23 declared thread contacts. The tail chamfers reach the trimmed cylinder setback and have square ends. Tail volume is 4,141.28 mm³ vs 4,143.21 mm³ in the published assembly. The transition surfaces differ. |
| 4 | front_band, rear_band | 126 solids | 10 declared thread contacts. The extended side round is intersected with stock rounded along the top rim, then with the end rounds. Check the junctions of the rounds. |
| 6 | mount | 15 solids | The dependent cap also builds. The R15 inside round ends at the limits of the selected straight edge. The assembly reports 3.947 mm clearance against a 1 mm requirement. |
| 7 | abdomen, cap | 240 solids | All four named poses keep 240 solids and total volume within 0.00002 mm³. The file declares no collision check. The cap approximates the inner offset from an 11 × 11 surface grid. 36 sampled normal distances were within 0.000002 mm of 2 mm. This does not bound thickness elsewhere. |

### Parameter endpoints and curved skins

Of 594 non-default endpoints for 322 parameters on 178 files, 582 build with a single override. The previous [ACL build](https://github.com/Ardor-Cerebrum/acl/commit/11ced63) built 579. Eight failures have inconsistent or degenerate input geometry and four hit local size limits on a round or chamfer. These are construction tests with every other parameter at its default.

The four local failures reproduce in both exports. Each alternative below passed independent STEP readback and the signed STL volume check. The last column comes from `acl sweep FILE --json`, followed by a separate export of each reported `verified_value`. These are individual examples. ACL leaves the requested sizes unchanged and reports an error at the failing values.

| Source | Setting (mm) | Why it fails | Checked example (mm) | Sweep sample (mm) |
| --- | --- | --- | ---: | ---: |
| `4/dock.part` | `spine_w=60` | The R14 round only has 8 mm of stock. | 46 | 47.625 |
| `p5/cover.part.txt` | `roof_t=1.2` | The 3.2 mm chamfer consumes the full 2 + 1.2 mm step. | 1.3 | 1.21875 |
| `p6/cover.part.txt` | `usb_h=25` | The opening reaches 36.5 mm, past the 30.4 mm top. | 16.5 | 19.375 |
| `p6/cover.part.txt` | `usb_tall=14` | The 0.6 mm chamfer has only 0.4 mm of material. | 10 | 13.375 |

The [variant check](../tools/src/cases.rs) reads STEP with Open Cascade and checks signed STL volume for the nine cases below. It runs separately from the 500 defaults. Build the [independent reader](#reproduce-the-comparisons) first.

```sh
cargo xtask verify variants ../variants --fetch --reader tools/occt/target/release/acl-read-step --report ../variants.json
```

- The tail with `wide=8` and `wide=14` bounds each inside round by the supporting planes and adjusts the chamfer setback. The rear band with `inner_r=94` continues a cubic past the stock, clips the long round and stops two vertical rounds 0.001 mm before the upper transition. Each builds one solid. These three cases have no matching author export. Square terminations remain visible and warn.
- The front band builds at its default radius and at `inner_r=90`. At the default, 15 height samples in the centre section follow the R1.2 top round. In a separate experiment comparing the front band against an independently constructed Open Cascade solid, the maximum vertical difference at 2,715 fixed XY locations fell from 0.23338 mm to 0.00017 mm. This sample cannot establish continuity at every junction.
- Four variants of the [bract and leaf](https://github.com/az9713/claude-3d-build-poinsettias-stand/tree/0b8697801060ab3a18c6990d4eea458bb8b873db/project) are checked against local solids #19923, #20882, #22949 and #23990 in the [published STEP](https://github.com/az9713/claude-3d-build-poinsettias-stand/blob/0b8697801060ab3a18c6990d4eea458bb8b873db/exports/poinsettia-stand.step). Compare the unplaced solids so placement cannot mask surface differences. All four match size, volume and centroid checks. This covers two source files, excluding the full stand.

### Imported meshes

The [Okey-Dokey project](https://github.com/zephyr-m/okey-dokey/tree/b8c94ac04f16179ad76c71ece99dbbd254e9a480) supplies both source assets and printable STL. The [witness checker](../tools/src/mesh.rs) confirms a crossing in each of 12 unmodified input meshes using integer arithmetic on binary32 coordinates. The [witness list](../tools/mesh-crossings.json) pins the hashes and triangle indices. No reference meshes enter compilation.

All 12 parts and their parent now export with a [bounded local repair](language.md). Each repair emits a warning inherited by the assembly. The visor also uses a closed periodic spline for an offset and a Boolean clip. The largest difference between an exported part and its published STL was under 0.003% in signed volume and 0.001 mm in axis lengths. The author's right eye and sole still have crossings in the published STL. Matching global measurements does not establish surface identity.

The default pose, `drawing` and `travelling` each export 58 solids. Both default files match `drawing` byte for byte. The STEP files are about 531 MB each. Alongside full-file readback, a separate check read each product with its shared entities and parent placement. At 15.6° the marker and carriage move 2.994333 mm (69.1 mm per turn). The 58 measured centroids agree with the expected rotation, translation or fixed position. The design declares no collision check.

Compared with the [published assembly STL](https://github.com/zephyr-m/okey-dokey/blob/b8c94ac04f16179ad76c71ece99dbbd254e9a480/cad/_korovka_v_sbore.stl), the default export differs by less than 0.000004 mm in overall axis lengths and +0.04931% in signed volume. Pairing all 58 closed triangle groups by centroid attributes 123.456 of the 135.656 mm³ net difference to the marker and battery. The 12 repaired parts together account for +0.587 mm³. The marker barrel at z = 21 mm has 27 vertices around the published circle and 79 in ACL. Integrating the source profiles independently gives 9,508.232857 mm³ for the marker and 18,482.903785 mm³ for the battery. Both agree with the respective STEP solids. The triangle meshes approximate these curves differently.

## Independent compiler and comparisons

The ACL compiler reads the original source. Its release graph contains no PartUp or partup-ir. The only general solid library is the [in-tree SpringRep fork](../vendor/springrep/UPSTREAM.md). Both engines use related geometry code, so agreement between compilers is weaker evidence than a published model.

The [comparison tool](../tools/src/compare.rs) ran the same 111 sources through the standalone [PartUp 0.2.23](https://github.com/pzfreo/partup/tree/0d8466183a38f47b843cf4bdbf0cc2756500c130) executable. It stages identical bytes for both programs with the trailing `.txt` removed from filenames. The tool checks reported solid counts, extents and volumes with the STEP tolerances above.

| Outcome at default settings | Files |
| --- | ---: |
| Matching measurements | 101 |
| Built only by ACL | 9 |
| Different measurements | 1 |
| Both rejected a collision | 0 |
| Built only by PartUp | 0 |

The nine ACL-only builds were the gauge assembly, phone cover and assembly, variable-pitch spring, stud, keyed lock, pinion, plinth and scale plate. A successful build alone cannot establish which interpretation is right.

For [lock_cam](https://github.com/quibueno/med_pill/blob/d96f7637a48ade7ea26ff7316f2f92efa2ce33ac/hardware/fonte-partdown/lock_cam.part.txt), ACL's flat-ended stroke gives 1,554.44 mm³ and PartUp gives 1,712.50 mm³. The [publisher's STEP](https://github.com/quibueno/med_pill/blob/d96f7637a48ade7ea26ff7316f2f92efa2ce33ac/hardware/step/13-came-da-trava.step) measures 1,554.44 mm³.


## Drilled plates

For [#12](https://github.com/Ardor-Cerebrum/acl/issues/12), the former standalone compiler at [e28fb51](https://github.com/Ardor-Cerebrum/acl/commit/e28fb51c3d3be1a39369d7498e016a64ec1f79fe) accepted six of 748 candidate source files. The default builds before and after the change agreed on all six.

| Input | Size (mm) | Volume (mm³) | Holes |
| --- | --- | ---: | ---: |
| [Jig](../examples/jig.acl) in ACL, V2 and V3 | 44 × 18 × 6 | 4495.778775 | 2 |
| [Pad](../examples/pad.acl) | 24 × 12 × 4 | 1152 | 0 |
| [Washer](../examples/washer.part) | 20 × 20 × 2 | 571.769863 | 1 |
| Block with 6 mm corner radius | 80 × 50 × 20 | 79381.946711 | 0 |

The 51 cases include those defaults, 35 single-parameter range endpoints, two more settings for each jig, two rows of bores, mixed diameters, 64 bores and zero corner radius. All sizes and hole counts matched. Relative volume differences stayed below 10⁻¹². Open Cascade read back one valid solid per STEP with the expected dimensions and volume. Both sets of STL meshes passed the oriented edge and triangle checks. Maximum relative STL volume error fell from 0.0714% to 0.0283%.

The [single sweep](language.md#plates-and-through-holes) costs more for small parts. On macOS arm64 with Rust 1.97.1 at [0fbed43](https://github.com/Ardor-Cerebrum/acl/commit/0fbed4304b58511c87ae689006a26d7940c5a911), median in-memory compile time for the ACL jig rose from 0.003 to 0.243 ms across nine batches of 30 calls. Median CLI times in ms include startup and file I/O over 31 alternating release runs per version after warmup.

| Jig command with `--strict --json` | e28fb51 | SpringRep |
| --- | ---: | ---: |
| `info` | 1.68 | 2.31 |
| `build` to STEP | 5.79 | 6.20 |
| `build` to STL | 5.84 | 7.88 |

The default CLI shrank from 15,002,752 to 14,956,400 bytes. With only `electronics` enabled it shrank from 1,203,520 to 1,008,448 bytes and supports boards only. Mechanical clients now require [`brep`](modules.md). These local timings do not predict assembly or browser performance.

## Supported paths and limits

[Sampled sculpt](language.md#sampled-sculpt) is checked separately. Its scene meshes and STL previews do not count towards the STEP results above.

| Area | Evidence and limitations |
| --- | --- |
| ACL, V2 and V3 | The [three jig programs](../examples/) produce identical STEP and STL files for the same dimensions. V2 parameters need explicit types. Use explicit units for V3 dimensional literals. |
| General parts | Multiple sketches, placed planes, cuts, profile booleans, extrusions, revolutions, blind and stepped holes, blends, patterns, sweeps and imports are evaluated by ACL using the pinned SpringRep fork. Feature combinations remain partial. |
| Assemblies | Repeated and mirrored parts and assemblies, frames, followers, named poses and relationships. Poses can drive nested prismatic, revolute and ball joints. Clearance and collision checks can use [sampled bodies](sampled-checks.md) and return `unsupported` near the mesh resolution. A default sweep checks 21 samples per independent prismatic or revolute drive. The ACL extension `continuous: true` bounds travel over synchronized intervals and fails on unresolved contact. |
| Metadata | Named materials and properties, colours, purchased components, mass declarations, designations and process routes appear in JSON when supplied by the evaluator. Mechanical board models have no circuit semantics. |
| Threads and springs | Tapped holes default to pilots. [Helical cuts](language.md#thread-geometry) support either hand on circular extrusions and on selected metric holes with the ACL option `modeled: true`. A variable-pitch coil takes positive turn intervals and one more pitch value than spans. The sampled spline assumes linearly changing pitch. The 6g and 6H options cover six coarse sizes. Thread runout tapers against a cone. Check end treatment and tolerances against the intended tooling. |
| Gears and strokes | Spur and internal gear cutters default to a 20° involute with four chords per flank. Pressure angle, profile shift, segment count and arc fitting are configurable. Multi-segment polylines use flat caps and miter joins. These choices reproduce the tested med_pill solids. No meshing analysis is implied. |
| Precision | Nearest-edge selection is limited to the requested faces. Trimmed miter joins, projection of rounded line endpoints onto arcs within 0.00005 mm, and intersecting recesses with separate pilots issue warnings. Review the results or use `--strict` to reject warnings. |
| Additional solids | Inward and outward shells, neutral-plane draft, two-distance and angle chamfers, G2 and variable rounds, straight-edge runouts, drilled-axis arrays and planar splits. A complete revolved blank can also be hollowed by revolving its inward-offset meridian. Topology and kernel restrictions still apply. |
| Surfaces and bends | Rectangular sample grids use tensor-product B-splines, reducing exact quadratics where possible. Flush flanges on a rectangular XY blank support angles between 0° and 180°, subsequent bends on the rim and [flat development](language.md#sheet-development). Defaults are one thickness for the inside radius and 0.45 for K. Non-quadratic or sparse surface grids, assumed bend data and automatic reliefs emit warnings. Skins support inward and outward normal offsets. Local face separation and crossing checks do not establish a global minimum thickness. |
| Mesh stock | ASCII, binary and base64-wrapped binary STL inputs must yield a valid solid. Small self-intersections may trigger [local repair](#imported-meshes). Unresolved defects block export. An edge with identical binary32 endpoints may contract only when the local links preserve the closed surface. ACL checks all oriented edges and triangles after contraction and can retry with a finer tessellation. |
| Other open issues | SVG imports, general sheet metal, arbitrary shell thickness fields, arbitrary thread forms, comprehensive font support, general cross-file expressions and continuous collision detection remain outside the verified subset. |

## Reproduce the comparisons

Run Rust and Cargo at the repository root. The CLI and local checks run without a CAD installation. The first `--fetch` needs curl and a network connection. It downloads missing inputs only. The tools verify pinned hashes before evaluation. Omit `--fetch` to rerun offline and choose a new filename for each report.

```sh
cargo build --release --locked
cargo xtask verify examples
cargo xtask verify original ../cases --fetch --report ../original-exports.json
cargo xtask verify projects ../projects --fetch --report ../project-exports.json
cargo xtask witnesses ../projects
```

Each run checks both STEP and STL by default. Use `--info` for metadata only, `--case 3/ekor.part` to limit the projects run to one source, or `--acl path/to/acl` to check a different compiler. The project numbers in the table work as repeatable `--group` arguments.

### Independent STEP measurements

The optional [reader](../tools/occt) uses Open Cascade 8.0.1 through a small C++ binding. It requires a C++17 compiler and an Open Cascade installation with headers in `include/opencascade` and shared libraries in `lib`. Set `OCCT_PREFIX` to that installation and make the libraries available to the system loader. With Cargo's default target directories, run the following commands.

```sh
cargo build --locked --release --manifest-path tools/occt/Cargo.toml
reader=tools/occt/target/release/acl-read-step
cargo xtask verify original ../cases --fetch --reader "$reader" --references ../references --report ../original-step.json
cargo xtask verify projects ../projects --reader "$reader" --report ../project-step.json
cargo xtask verify variants ../variants --fetch --reader "$reader" --report ../variants.json
```

The original suite writes its report and exits with a failure for the standalone camera discrepancy described above. The project suite also checks the published STEP and numerical controls. Group 0 includes a large robot assembly. Allow extra memory and disk space for that run.

The reader uses Gauss–Kronrod integration with knot subdivision for the original suite and project groups 1, 2 and 8. Other project groups and the nine variants use adaptive Gauss integration. Both request a relative error of 1e-7. The short shelf leg in group 8 needs knot subdivision for accurate volume.

### Optional compiler comparison

Use a separately built [PartUp 0.2.23](https://github.com/pzfreo/partup/tree/0d8466183a38f47b843cf4bdbf0cc2756500c130) executable. The compiler comparison reports differences, rejected inputs and tool failures separately. Any discrepancy gives a nonzero exit status.

```sh
cargo xtask compare ../cases --partup ../reference-partup/target/release/partup --report ../partup.json
```
