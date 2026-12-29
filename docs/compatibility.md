# Partdown input compatibility

This table describes what ACL accepts. It is an implementation record for a small subset. The Partdown headers do not imply full compatibility with any external compiler. No official conformance suite was used.

| Input | Partdown 2 | Partdown 3 | Evidence in this repository |
| --- | --- | --- | --- |
| Single part with a quoted name | Yes | Yes | [V2](../examples/jig-v2.part), [V3](../examples/jig-v3.part) |
| Explicit length parameters, expressions, ranges and labels | Yes | Yes | [Compiler tests](../tests/compiler.rs) |
| Inferred parameter type from a unit | Explicit type required | Yes | [Washer](../examples/washer.part) |
| Centred XY rectangle, corner radius, extrusion, point lists, through holes | Yes | Yes | [Paired jig inputs](../examples/) |
| Circle and symmetric extrusion | Shared implementation | Yes | [Washer](../examples/washer.part) |
| More than one sketch, other planes, blind holes, booleans, threads and sweeps | Unsupported | Unsupported | Reject unimplemented operations |
| Assembly, import, frames, joints and simulation | Unsupported | Unsupported | Single part only |

The ACL, V2 and V3 jig inputs must generate identical STEP and STL bytes. Their analytic size is 44 × 18 × 6 mm. The expected volume is approximately 4495.778775 mm³. These tests compare the three input paths in this compiler. They do not compare against an Anthropic-generated STEP.

## Extending support

Start with a minimal redistributable input, the expected output and the relevant units. Record which observations come from a source file and which are backed by an independent CAD export. Add a negative test for unsupported options before widening the accepted grammar. Compare geometry, tolerances and topology when independent exports exist.

Public references for future work include [PartUp's independent observations](https://github.com/pzfreo/partup/blob/main/PROVENANCE.md#partdown-3-source-observations) and [its V3 preview](https://github.com/pzfreo/partup/blob/main/docs/guide/partdown-3/index.md). No PartUp source or third-party model collection is bundled here.
