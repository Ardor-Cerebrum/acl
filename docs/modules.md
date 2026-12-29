# ACL domain boundaries

An ACL 1 file starts with a version, an optional module and one named design. `module mechanics` is the default. Unknown domains fail at the header. An imported file has its own dialect. Project files cannot load executable plugins. Run `acl modules --json` to list the linked modules and their design kinds. The standard binary supports `part` and `assembly`. The stock binary lists only `part`.

## Implemented

| Boundary | Responsibility |
| --- | --- |
| [Document](../src/document.rs) | Header, source limits, module selection, typed diagnostics and numeric overrides |
| [Syntax](../src/mechanics/compiler/syntax.rs) | Mechanical statements, poses and manufacturing options |
| [Expression parser](../src/language/mod.rs) and [evaluation](../src/language/eval.rs) | Shared typed values, units, argument validation, arithmetic, parameters, formulas and expansion limits |
| [Project](../src/mechanics/compiler/project.rs) | Bounded in-memory sibling loading, cycle detection, caching of default instances |
| [Assembly](../src/mechanics/compiler/assembly.rs) | Component graph, joint limits, followers, named poses, checks and reported frames |
| [Geometry](../src/mechanics/compiler/kernel/) | Profile and feature construction, geometric queries, STEP exchange and tessellation through the SpringRep API |
| [Stock](../src/parser.rs) | Small centred extrusion grammar with the original analytic STEP and STL writers |
| [CLI](../src/main.rs) | Input mode, output protection, strict warning handling and JSON serialization |

The optional `brep` feature is on by default. All references to SpringRep types are inside the geometry module. Replacing it requires implementing equivalent operations and verifying their behaviour. There is no runtime plugin loader. The stock build has no general-purpose geometry dependency.

PartUp runs only as a separate executable launched explicitly by [tools/compare.py](../tools/compare.py). Neither compilation nor the Rust tests require it. ACL parses its own documents directly. A failed build cannot invoke a fallback compiler.

The internal `Module` trait has a static descriptor and an associated output type. The host selects a statically linked compiler before evaluation. A module receives the original source, tokens, design kind, overrides and optional file and pose context. The mechanical entry points still return `Model`. A [test-only module](../src/document.rs) reads a length expression, rejects incompatible units and returns a number without constructing a solid. It is absent from release binaries.

A second production module needs a descriptor, statement parser, evaluator, output and tests, plus CLI routing and export formats. The existing expression parser and evaluator can be used without importing the mechanics compiler. File dependency resolution and the stock grammar remain specific to mechanics.

## Proposed extension sequence

1. Stabilize mechanical compatibility against paired designs and reference exports. Capture every assumption with a diagnostic or fixture. Obtain reference data for the remaining gaps in [compatibility](compatibility.md).
2. For electronics, define component IDs, pin numbers, power domains, nets, footprints, package dimensions, layer stacks, outlines and explicit design constraints. Keep circuit connectivity separate from 3D solids. Validate unconnected mandatory pins, incompatible drivers and power rails, then clearances, trace widths and drills. Start with a design that can be exchanged and checked in KiCad.
3. Exchange a board outline, thickness, mounting holes, connector frames, component envelopes and keep-out regions with mechanics. A connector position or board revision must update fit checks in the enclosure. Keep the electrical and mechanical checks independently reportable. Validate a real board and case together before generating fabrication files.
4. Treat a packaged IC used on a PCB and a custom chip as distinct designs. A chip-design domain would need HDL or a circuit netlist, a technology library, physical layout rules and external verification tools. Reading a package model establishes no such support.
5. A future biomechanics domain can reuse coordinates, dimensions and joints. Give its material models and numerical validation their own semantics when an application and reference data exist.

These are design decisions for future work. Only mechanics is executable in this revision.
