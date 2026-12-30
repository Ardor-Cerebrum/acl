# ACL modules

An ACL 1 file starts with a version, an optional module selector and one named design. `module mechanics` is the default. Run `acl modules --json` to see which design kinds this executable understands. Selection happens at compile time through Cargo features. Source files cannot load executable plugins.

| Cargo features | Design kinds | Output |
| --- | --- | --- |
| None | Simple mechanical `part` | STEP and STL with ACL's analytic writers |
| `brep` | Mechanical `part` and `assembly` | STEP and STL, including general solids and assemblies with SpringRep |
| `electronics` | Simple mechanical `part` and electronic `board` | Simple part exports and KiCad or JSON for boards |
| Both (default) | `part`, `assembly`, `board` | All of the above, plus 3D board envelopes and board imports |

## Simple mechanical parts

ACL can build a centred rectangle or circle extruded to a constant thickness, with optional through holes. For these [simple profiles](language.md#original-stock-grammar), the default compiler checks hole placement, counts the holes and calculates volume directly from the profile. It writes STEP and STL without constructing a SpringRep solid. General features and assemblies use the [SpringRep fork](../vendor/springrep/UPSTREAM.md).

To build only the simple part compiler from a source checkout, use a separate target directory so the full CLI stays available.

```sh
cargo build --release --locked --no-default-features --target-dir target/simple
./target/simple/release/acl info examples/jig.acl
```

## Implementation

- [Document](../src/document.rs) selects a linked compiler after checking the header and source limits. Each `Module` has a descriptor and an associated output type. `compile_design` and `compile_design_file` return a typed `Design`. The mechanical API still returns `Model`.
- The [expression parser](../src/language/mod.rs) and [evaluator](../src/language/eval.rs) share units, argument checks, arithmetic, parameter handling and expansion limits. Each domain chooses which quantities make sense in a given statement.
- [Mechanics](../src/mechanics/compiler/) owns features, frames, assembly constraints, poses and checks. [Geometry](../src/mechanics/compiler/kernel/) isolates SpringRep operations. The [stock compiler](../src/parser.rs) remains available without either feature.
- [Electronics](../src/electronics/) resolves components and nets, validates the circuit and planar layout, and serializes checked boards. The [electronics tests](../tests/electronics.rs) run independently with `cargo test --locked --no-default-features --features electronics --test electronics`.
- The [CLI](../src/main.rs) handles input, output protection, strict mode and JSON. The [parameter sweep](../src/agent.rs) uses the same file compiler with one override at a time.

## Move an assembly from Rust

With `brep` enabled, `AssemblySession` keeps the loaded part definitions and joint graph in memory. Run this example from the repository root.

```rust
use ardor_cad::{Overrides, mechanics::AssemblySession};
use std::path::Path;

fn main() -> Result<(), ardor_cad::Diagnostic> {
    let path = Path::new("examples/slider/main.asm");
    let mut session = AssemblySession::open(path, &Overrides::new(), None)?;
    session.set_pose(Some("raised"))?;
    let state = session.set_joints(&Overrides::from([("lift".into(), 4.5)]))?;
    println!("{:?}", state.details.frames["slider.origin"].origin_mm);
    let step = session.step()?;
    assert!(!step.is_empty());
    session.set_pose(None)?;
    Ok(())
}
```

Use millimetres for prismatic joints and degrees for revolute joints. A batch can address nested drives such as `right.rise`. It preserves other drive values. Selecting a named pose replaces all drives, and `None` restores rest. A rejected update leaves the last accepted pose available through `state()`.

The session and `acl info --json` report local results first. In `details.checks`, a nested result carries the component path in `instance` (for example, `right.carriage`). Its check expression and measurements belong to that instance. An empty list means no checks were reported. In `details.metadata.joints`, names, frame references and motor references include the instance path. Use the full name of an independent drive, such as `right.carriage.lift`, in `set_joints`.

For a child with a drive named `lift`, `use pair = assembly("main.asm", copies: 2)` creates two independent drives, `pair[0].lift` and `pair[1].lift`. Use the zero-based index in both named poses and interactive edits. A single instance uses `pair.lift`.

An out-of-range edit points to the joint declaration in its source file. An invalid named pose in the source points to the pose declaration. For nested errors, `import_chain` lists the files leading to the failing component.

Each move recomputes placement, measurements and declared checks. Inspect `state().details.diagnostics` before export. STEP and STL are generated on request. Reopen the session to pick up source edits or different dimensional overrides.

## Crossing the boundary

The [project loader](../src/mechanics/compiler/project.rs) resolves sibling files, detects cycles and caches default instances. Each sibling owns its header. A mechanical project can bind a validated board with `use pcb = board("carrier.acl", shift: shift)`. With `brep`, the board supplies an envelope, mounting holes, a frame and dimensions for connector openings. The [carrier and tray example](../examples/xiao/) demonstrates this interface. A wiring error blocks assembly construction. A successful fit check covers only the modelled geometry. See [board limitations](electronics.md).

PartUp runs only when requested through [cargo xtask compare](../tools/src/compare.rs). The separate [Open Cascade reader](../tools/occt/) checks STEP files independently. Both run outside the compiler.

## Future domains

A packaged IC belongs to a board. Designing silicon would require a separate circuit or HDL representation, process libraries, layout rules and verification tools. A future biomechanics module could reuse dimensions and frames while providing its own material models, solvers and validation data.
