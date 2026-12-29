# ACL domain boundaries

An ACL 1 file starts with a version, an optional module and one named design. `module mechanics` is the default. Unknown domains fail at the header. An imported file has its own dialect. Project files cannot load executable plugins.

## Implemented

| Boundary | Responsibility |
| --- | --- |
| [Document](../src/document.rs) | Header, source limits, module selection, typed diagnostics and numeric overrides |
| [Mechanics](../src/mechanics/) | Resolving sibling files, evaluating parametric solids, poses and constraints, publishing frames and measurements |
| [Stock](../src/parser.rs) | Small centred extrusion grammar with the original analytic STEP and STL writers |
| [CLI](../src/main.rs) | Input mode, output protection, strict warning handling and JSON serialization |

This split keeps the first module statically linked. Adding a second domain will require a domain-specific result alongside the current mechanical `Model`. Keep the existing mechanical entry points for callers. Introduce a shared type only when two domains need the same behaviour.

## Proposed extension sequence

1. Stabilize mechanical compatibility against paired designs and reference exports. Capture every assumption with a diagnostic or fixture. Obtain reference data for the remaining gaps in [compatibility](compatibility.md).
2. For electronics, define component IDs, pin numbers, power domains, nets, footprints, package dimensions, layer stacks, outlines and explicit design constraints. Keep circuit connectivity separate from 3D solids. Validate unconnected mandatory pins, incompatible drivers and power rails, then clearances, trace widths and drills. Start with a design that can be exchanged and checked in KiCad.
3. Exchange a board outline, thickness, mounting holes, connector frames, component envelopes and keep-out regions with mechanics. A connector position or board revision must update fit checks in the enclosure. Keep the electrical and mechanical checks independently reportable. Validate a real board and case together before generating fabrication files.
4. Treat a packaged IC used on a PCB and a custom chip as distinct designs. A chip-design domain would need HDL or a circuit netlist, a technology library, physical layout rules and external verification tools. Reading a package model establishes no such support.
5. A future biomechanics domain can reuse coordinates, dimensions and joints. Give its material models and numerical validation their own semantics when an application and reference data exist.

These are design decisions for future work. Only mechanics is executable in this revision.
