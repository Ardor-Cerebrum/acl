# Mechanics audit

The baseline is [a3be83e](https://github.com/Ardor-Cerebrum/acl/commit/a3be83e51bdab5c91f07cfd27bc1bb0318e51d4d). On the original 405 sources, **39 files** produced **63 distinct file/message pairs** in 20 categories. After the changes 33 files produce 48 pairs. A parent can inherit a child's warning. Each row counts affected default files once, including parents.

Six files now pass strict export. They are `4/screen_words`, `7/eyes`, `7/upper_arm`, `p0/cable`, `p5/cover` and `p5/main`. No previously unflagged file in that set gained a warning. Of the 95 additional sources, eight have warnings. A separate `build --strict` check on these 47 files wrote six STEP files and refused all 41 remaining cases without leaving output.

## Warning review on the original 405

| Cause | Before → after | Finding and current behaviour |
| --- | ---: | --- |
| Bold fallback for regular text | 7 → 0 | Separate DejaVu Sans and Bold ASCII outlines. RAVEN front and rear panel absolute volume errors fell from 14.49 and 16.80 to 0.68 and 4.52 mm³. Letter outlines can still differ from the author's font. |
| Surface grid interpolation | 4 → 0 | In these files, every row and column passes a third-difference check for a quadratic. Sparse or non-quadratic samples still warn. This check says nothing about a subsequent offset. |
| Ellipse clipping | 2 → 0 | Clip a circle in scaled coordinates and restore analytic conics for ellipse/rectangle operations. General combinations still warn on polygonisation. |
| Mitered strokes | 3 → 1 | Flat-cap stroke area is checked against width times length. The tight turn in `p4/lock_cam` trims a join. Its volume agrees with the published STEP at 1,554.44 mm³. |
| Tapped holes | 9 → 9 | Report each pilot diameter in JSON. The source files use the default pilot. An explicitly modelled helical cut has a separate warning for class and runout. |
| Thread engagement in assemblies | 3 → 3 | Mini-dog, headband and gauge have 23, 10 and 3 declared contacts. Check remaining material after excluding the coaxial fit envelope. Full contact geometry is unverified. |
| Recesses above pilots | 3 → 3 | `7/femur` and its parents report 0.2 mm of projected recess overlap. Verify actual head diameters. |
| Other head recesses | 2 → 2 | `p4/plinth` and `p4/scale_plate` report 0.6 and 0.8 mm. The recess overlap alone cannot establish fastener interference. |
| External spur gears | 7 → 7 | Four straight chords per involute flank reproduce the tested pinion. Check undercut, backlash and meshing independently. |
| Sheet end relief | 2 → 2 | The RAVEN tray passes its reference check. The flush 90° bend assumes an inside radius equal to sheet thickness and K = 0.45. |
| Tail chamfer ends | 2 → 2 | `3/ekor` has square setback ends. Its 4,141.28 mm³ compares with 4,143.21 mm³ in the assembly. The transition differs. |
| Headband rounds | 3 → 3 | `4/front_band` and `4/rear_band` round an extended side profile before trimming. Check junctions with the end rounds. |
| Starting tangent | 3 → 3 | The same headband paths prescribe the tangent direction. Its magnitude is estimated. |
| Inside round ends | 3 → 3 | The R15 round on `6/mount` stops at the edge limits. The assembly has 3.947 mm clearance against a 1 mm minimum. Local blend continuity remains unverified. |
| Point colours | 2 → 2 | `7/abdomen` and its parent retain metadata. The STEP writer does not paint the selected faces. |
| Curved shell thickness | 2 → 2 | The inner offset on `7/cap` uses an 11 × 11 sample grid. The 36 distance samples in the [file checks](compatibility.md) cannot bound minimum thickness everywhere. |
| Spline clipping | 3 → 3 | `7/tibia` and its parents use adaptive subdivision. The Bézier control hull bounds chord deviation to 0.002 mm before clipping. The resulting boundary is piecewise linear. |
| Arc endpoint projection | 1 → 1 | `p4/scale_plate` needs an endpoint projected onto its arc within 0.00005 mm. Preserve the diagnostic for the adjusted input. |
| Variable pitch | 1 → 1 | `p9/spring` interpolates pitch linearly between stations and samples the path at least 48 times per turn. Uniform pitch lists now use the exact helix. |
| External stud | 1 → 1 | `p9/stud` uses a right-handed flat-root 60° helical cut. No tolerance class or runout is inferred. |

## Independent checks and remaining gaps

The [comparison procedure](compatibility.md#reproduce-the-comparisons) checks STEP validity, solid count, axis sizes and volume. For assemblies, it additionally pairs each solid with its nearest reference centroid, rejecting ties and duplicate matches. It applies the same size and volume tolerances to each pair. Centroid distance is reported separately. These checks can miss local surface changes, small displacements and rotations.

| Assembly | Solids meeting size and volume limits |
| --- | ---: |
| RAVEN-AMPS | 30 / 30 |
| Mini-dog | 49 / 49 |
| PulsePhone | 24 / 24 |
| Corner shelf | 20 / 20 |
| Destacking | 114 / 114 |
| Glueing | 31 / 31 |
| Robotic gripper | 33 / 34 |

The initial tube sweep missed the extents of five installed hoses by up to 1.09 mm. The six port normals of three distinct paths agree with a natural cubic at chord-length parameters. The new sweeps pass the component checks, including the hollow adhesive hose. A separate regression checks a symmetric bend with known endpoint slopes.

The [ring cutter](https://github.com/sergiudanstan/robotic-gripper/blob/9b884be1c850bbd46358aa21b575eabab88762df/model/ring_gear.part.txt) has 48 teeth. The radial limits (23 and 25.25 mm) and five stations per flank agree with the published assembly. A flank angle differs by about 0.020737°. The resulting ring measures 8,804.781 versus 8,784.003 mm³, a 0.237% difference that disappears in the aggregate tolerance. A second independent internal gear with a different tooth count or backlash would help identify the convention. No case-specific angular correction is applied.

The other published discrepancy is the [standalone PulsePhone camera](compatibility.md#original-files). The input gives the installed geometry. Twelve self-intersecting meshes and their parent remain blocked. See [crossing witnesses](../tools/mesh-crossings.json).

### What would establish wider compatibility

1. Expand the [four curved skin checks](compatibility.md#parameter-endpoints-and-curved-skins) to outward and high-curvature offsets. Compare [thread geometry](language.md#thread-geometry) with author exports. Profile shift on internal gears, general sheet-metal angles and arbitrary thread designations remain open.
2. Verify blends and curved offsets against local sections and minimum thickness. Exercise coupled joints over continuous travel. Sampled motion, a successful build and the absence of warnings cannot prove these properties.
3. Obtain additional versioned author exports, parameter variants and negative cases. The [community pilots](https://github.com/pzfreo/partdown-conformance) and [independent preview](https://github.com/pzfreo/partup/blob/main/docs/guide/partdown-3/index.md) provide useful tests. The [Claude 3D Builds guide](https://support.claude.com/en/articles/19151300-get-started-with-claude-3d-builds) describes product features. These sources provide no exhaustive official language grammar or pass criterion. Physics and stress analysis are separate product capabilities.
