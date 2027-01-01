# Checking a sampled surface

## What a check means

`clearance(a,b) >= d` tests a minimum gap in mm. `no_collisions()` checks for shared material. Use both if overlap must fail even at a zero clearance limit. Analytic pairs keep their existing solid checks.

For a sampled pair, ACL uses the triangles at their assembly positions and tessellates any analytic partner with a 0.01 mm chord target and a 0.08 radian angle target. A box separation above the resolution guard rules out an interference. For overlapping boxes, a closed-mesh intersection tests for shared material, even when one body sits entirely inside another. A surface distance alone would miss that case.

The resolution guard adds the contributions of both bodies. A sampled body contributes half of the larger source and final grid spacing, with a 0.01 mm minimum. An analytic partner contributes 0.01 mm. This screens out ambiguous cases. It cannot bound the error of an arbitrary implicit surface or recover a feature missed by the grid.

- For a resolved gap, JSON includes `measured` in mm, `representation: "sampled"` and `resolution_guard_mm`.
- A gap within the guard of zero or the requested minimum yields `unsupported`. This includes nominal tangency in the controls below. A mesh intersection is also inconclusive if the box penetration is below the guard or the volume does not exceed the larger of the cubed guard and 10⁻⁹ mm³.
- Continuous sweeps include the guard in the distance needed to clear each interval. A discrete sweep only checks its sampled positions. A preview can return `not_run` for a sweep.
- A `sampled_surface` warning still prevents strict export. Binary STL carries an `ACL sampled surface (mm)` header. STEP requires analytic solids.

## Distance controls

With two 12 mm diameter spheres sampled at 0.3 mm, a 13 mm centre distance gave 1.0006 mm against an analytic 1 mm gap. Replacing one sphere with a centred 12 mm diameter, 12 mm tall cylinder gave 1.0003 or 1.0050 mm side clearance depending on which side the cylinder faced. The respective guards were 0.30 and 0.16 mm. Both pairs flagged 12 mm spacing as unresolved, detected overlap at 11 mm and detected a concentric 4 mm insert inside solid material. A concentric 4 mm ball inside an empty spherical cavity of radius 4.2 mm gave 2.194 mm against 2.2 mm expected.

A cylinder moving axially from −15 to +15 mm through the sphere cleared both endpoints and failed at half travel. Offsetting its axis by 16 mm cleared the continuous sweep. See [the assembly tests](../tests/mechanics.rs) for placement, reflection and motion cases.

## Reproducing the rim measurement

Save this example as `rim.acl`. Run `acl build rim.acl --set pitch=1.1 --json -o rim-1.1.stl` with a fresh output name for each pitch. The unclipped wall is 3 mm thick. The reference is the difference between spherical caps of radii 55.875 and 52.875 mm above z = 0.37 mm.

```acl
acl 1 module mechanics part "Cut dome" {
  param pitch = 1.1 mm in 0.8..2 mm
  stock = sculpt([ball([0, 0, 0], d: 111.75 mm)], detail: 1.3 mm)
  skin = cut(where: [inside > 3], detail: pitch)
  rim = cut(where: [z < 0.37])
}
```

The cut refines crossings on grid edges. For a uniform shell defined by unconditional `inside` inequalities, ACL limits the pitch to the remaining wall thickness divided by √3. This prevents a cell diagonal from spanning the wall in this example. The table compares [alpha.2](https://github.com/Ardor-Cerebrum/acl/tree/v0.2.0-alpha.2) with the updated extraction. Times are medians of three release CLI exports on macOS arm64. Peak RSS is the largest of those runs, rounded to MiB.

| Requested / effective pitch (mm) | Triangles | Max section residual (mm) | Curved normal error, p95 | Time (s) | Peak RSS (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1.1 / 1.1897 | 238,572 | 0.357 → 0.134 | 1.19° → 0.93° | 0.24 → 0.29 | 251 → 251 |
| 1.5 / 1.5 | 149,116 | 0.425 → 0.051 | 29.20° → 1.10° | 0.14 → 0.17 | 165 → 165 |
| 2 / 1.7321 | 84,024 → 114,012 | 0.794 → 0.020 | 65.67° → 1.21° | 0.08 → 0.14 | 89 → 118 |

An independent STL reader intersected triangle edges with y = 0 and measured the smaller radial residual to the two spheres, also considering distance to the plane within the rim. The normal comparison uses triangle centroids more than 2.4 mm above the cut. A ray along +x at y = 0.013 and z = 1.7 crossed 3.002, 3.002 and 3.008 mm of wall against 3.0015 mm expected. All six meshes had one connected surface, no degenerate facets and one opposing edge per directed edge.

Edge pairing alone missed 78 tunnels in the original 2 mm mesh. Its Euler characteristic (vertices − edges + faces) was −154. The updated meshes all have the expected value of 2. The pitch rule covers constant-depth shells. Variable or local cuts still need independent section checks.

The sharp corner still has steep facets. Within 1 mm of the plane and 0.6 mm or more from either radial boundary, the largest tilt from the plane normal increased from 43° to 84° at the finest pitch. A local section does not establish a global tolerance.

## STL limits

Binary STL rounds coordinates to 32-bit floats. ACL contracts coincident edge endpoints only when their neighbourhoods allow it. If a triangle rounds to a straight line, ACL can split the unique adjacent triangle at the middle vertex without moving it. [Small precision cases](../src/mesh.rs) cover both repairs. The writer checks every normal and both directions of each indexed edge.

In a keyboard trial the full model required 3,096,484 triangles, above the 3,000,000 limit. Excluding the two hand references in a copy produced a 2,308,854-triangle STL. The assembly contains coincident edges across bodies. A closed component mesh does not guarantee a single printable union.
