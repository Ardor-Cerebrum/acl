# ACL modules

An ACL 1 file starts with a version, an optional module selector and one named design. `module mechanics` is the default. Run `acl modules --json` to see which design kinds this executable understands. Selection happens at compile time through Cargo features. Source files cannot load executable plugins.

| Cargo features | Design kinds | Output |
| --- | --- | --- |
| `brep` | Mechanical `part` and `assembly` | STEP and STL for SpringRep solids, STL for sampled surfaces |
| `electronics` | Electronic `board` | KiCad and JSON |
| Both (default) | `part`, `assembly`, `board` | All of the above, plus 3D board envelopes and board imports |

Enable at least one module. For example, `cargo build --locked --release --no-default-features --features electronics` builds the board CLI without SpringRep. In this build `acl guide` opens the electronics guide. Boards still require `module electronics`. An unqualified part requests mechanics and reports `unavailable_capability`.

## Inspect and export

With `brep`, the `preview_png` operation supports [offline previews](guide.md#preview-a-pose). Call `scene.preview_png(mechanics::View::default())?` on a session snapshot or use `mechanics::Preview::open(path, &settings, pose)?` to get a checked design and a view together. Call `view.png(mechanics::View::find("back")?)?` to encode it. For fixed-scale comparisons, call `view.render_png(camera, PreviewFraming { mm_per_pixel: Some(0.06), center_mm: Some([0., 0.]) })?` (types in `mechanics`), or `scene.render_preview(camera, framing)?`. The result contains the PNG and `metadata(pose)` for the actual viewport. Inspect `design.inspect().verification()` for root checks and read individual results in `details.checks`.

When upgrading a Rust client, read `Diagnostic::check` for evidence on rejected checks. `Diagnostic::message` now uses `Box<str>` to keep the error size bounded. Use `.into_string()` if you need an owned `String`. The JSON message remains a string.

For a single frame, `mechanics::Preview::pose(path, &settings, pose)?` returns a `PosePreview`. Read `frame.inspect().report()` and render `frame.image`. The frame keeps the design private because motion sweeps are skipped. Use `Preview::open` for a design that has run all declared checks and can be exported.

For [sculpted parts](language.md#sampled-sculpt) and assemblies containing them, `model.solid.is_sampled()` returns true and `details.metadata.representation` is `"sampled"`. Check `scene.mesh(path).is_some_and(|mesh| mesh.sampled)` to identify each affected instance. A sampled mesh has one indexed surface without analytic face names or selectable edges. Exporting a mixed assembly as STEP returns an error for the whole assembly.

`acl modules --json` and `ardor_cad::MODULES` describe the same build. Each module keeps its 0.1 `name` and `kinds`. Use `inputs` for accepted source headers, `operations` for modelling capabilities, `checks` for available validations and `outputs` for file extensions. An operation can have restrictions on shapes and parameters. The [compatibility results](compatibility.md) cover tested Partdown inputs.

```rust
use ardor_cad::{compile_design_file, Overrides};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let design = compile_design_file(Path::new("examples/jig.acl"), &Overrides::new(), None)?;
    let report = design.inspect().report();
    assert_eq!(report["holes"], 2);
    let format = design.module().format("step")?;
    let bytes = design.export(format)?;
    assert!(bytes.starts_with(b"ISO-10303-21;"));
    Ok(())
}
```

Inspection, checks and parameter sweeps skip STEP encoding. Inspecting a board also skips its 3D envelope. To review warnings before export, call `design.prepare_export(format)?`, inspect the selected geometry with `prepared.inspect().details()` and call `prepared.encode()?` when ready. The CLI follows this sequence for `--strict`. A board's 3D report retains its original title and parameters.

An unavailable feature or output returns `unavailable_capability`. Look at `choices` for supported alternatives. An encoding failure returns `export_failed` and the CLI leaves the output path untouched. Direct Rust callers upgrading from 0.1.0 should use `model.step()?` to propagate the diagnostic.

## Discover operation signatures

`acl modules --json` keeps its capability-level contract. Use the versioned
ACL 1 signature catalogue to discover how to write individual calls:

```sh
acl schema mechanics --json
acl schema mechanics --operation text --json
acl schema electronics --operation pad --json
```

The same offline information is available through
`ModuleInfo::find("mechanics")?.operation_schema(Some("text"))?`.
An unavailable module reports the same diagnostic as `guide`. An unknown
operation suggests up to 32 names, closest matches first. Omit
`--operation` to list all signatures. Operation filtering retains all
overloads of a name. Without `--json` the CLI prints indented JSON.

`schema_version` describes the response format (currently 1), independently
of the compiler version. `dialect` is `acl 1`. `operations` is an array of
signatures with the following fields:

- `operation`, `variant`, `context` and `result`: the call name, overload,
  call site and result type. The same name may have different semantics in
  different contexts, for example `ball` in a joint or sculpt.
- `positional` in call order and `named`: argument descriptors with
  `name`, `type`, normalized `unit` (or null), `required`, `default`
  (ACL expression or contextual description, null when absent) and enum
  `choices` when applicable. Positional labels are descriptive, not named
  aliases. `min_positional` and `max_positional` specify arity; the last
  positional descriptor represents repeated entries for variadic calls.
- `constraints` and `example`: semantic restrictions and an ACL snippet
  to use in that context. A snippet is not necessarily a standalone file.

`capabilities` and `checks` remain the build-specific lists from
`modules`. Capabilities such as `preview_png` and automatic checks such as
`parameter_range` are not callable ACL expressions. Board import signatures
are included only when both modules are linked.

The catalogue covers the standard sketch/profile, point generators, solid
features, selected path/selection and sculpt helpers, assembly bindings,
joints, fits and checks, and the six electronics modelling calls.
It is not a complete grammar or solver: expressions, statement syntax,
dynamic child parameter names, specialized geometry selection, and
Partdown compatibility are documented separately. Explicit semantic
restrictions and live compiler diagnostics still take precedence.
Examples should be compiled and checked before relying on geometry.

Argument names and arity of many core calls share the same signature
definitions as the compiler. Tests compile examples composed from the
catalogue and check that reported argument choices match it. This is a
representative test set, not independent execution of every schema example.
For signatures not used directly by argument validation, the compiler remains
the authority on accepted calls and geometry.

## Mechanical parts

All mechanical parts use the same parser, [SpringRep kernel](../vendor/springrep/UPSTREAM.md) and export API. For [simple plates](language.md#plates-and-through-holes), ACL checks the hole clearances and sweeps the outline and all bores together. In the [jig](../examples/jig.acl) the result has two holes, available through `model.solid.drilled_holes()`. General cuts can join or interrupt bores, so the count can be `None`.

Rust clients upgrading from 0.1 should use the methods on `model.solid` in place of matching `Solid::Prism` or `Solid::Brep`. Select `brep` for `Model`, `compile` and `compile_file`. Both standalone builds support `compile_design`, `compile_design_file` and `DesignSession`.

## Implementation

- [Document](../src/document.rs) selects a linked compiler after checking the header and source limits. Each `Module` has a descriptor and an associated output type. `compile_design` and `compile_design_file` return a typed `Design`. The mechanical API still returns `Model`.
- The [expression parser](../src/language/mod.rs) and [evaluator](../src/language/eval.rs) share units, argument checks, arithmetic, parameter handling and expansion limits. Each domain chooses which quantities make sense in a given statement.
- [Mechanics](../src/mechanics/compiler/) owns features, frames, assembly constraints, poses and checks. [Geometry](../src/mechanics/compiler/kernel/) isolates SpringRep operations.
- [Electronics](../src/electronics/) resolves components and nets, validates the circuit and planar layout, and serializes checked boards. The [electronics tests](../tests/electronics.rs) run independently with `cargo test --locked --no-default-features --features electronics --test electronics`.
- The [export API](../src/export.rs) selects a representation and encodes it on request. The [CLI](../src/main.rs) handles arguments, strict mode, presentation and file creation. The [parameter sweep](../src/agent.rs) uses the same file compiler with one override at a time.

## Edit parameters in a session

Open a `DesignSession` for a part, board or assembly. Pass root parameter names to `set_parameters` using the same units as `--set`. Each batch preserves earlier explicit overrides. Defaults that depend on an edited value are recalculated. Use `check_parameters` to try a batch without committing it. This is how `acl sweep` tests each endpoint against the same starting design.

For an interactive mechanism, `AssemblySession` also keeps joint positions. Editing dimensions recomputes a named pose or preserves manual drive values. An invalid parameter, placement, circuit or fit leaves the last accepted design and exports available. Reopen to read source changes.

This example moves the XIAO module and reads the checked board from the same revision as the tray.

```rust
use ardor_cad::{Overrides, mechanics::AssemblySession};
use std::path::Path;

fn main() -> Result<(), ardor_cad::Diagnostic> {
    let path = Path::new("examples/xiao/main.asm");
    let mut session = AssemblySession::open(path, &Overrides::new(), None)?;
    session.set_parameters(&Overrides::from([("shift".into(), 4.)]))?;
    let parts = session.dependencies();
    let board = &parts["pcb"];
    assert!(board.same_definition(&parts["tray"].dependencies()["pcb"]));
    let layout = board.board().unwrap().kicad();
    let assembly = session.step()?;
    assert!(layout.contains("(kicad_pcb") && assembly.starts_with("ISO-10303-21;"));
    Ok(())
}
```

With `brep`, follow `dependencies()` by declaration name at each level. Clone a `Dependency` handle before an edit to compare definitions with `same_definition`. The session evaluates the entry file on each changed batch, reuses matching imports and rebuilds affected definitions as whole parts, boards or subassemblies. The parent still runs its placement and clearance checks.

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

Use millimetres for prismatic joints and degrees for revolute and ball joints. A batch can address nested drives such as `right.rise`. It preserves other drive values. Selecting a named pose replaces all drives, and `None` restores rest. A rejected update leaves the last accepted pose available through `state()`.

The session and `acl info --json` report local results first. In `details.checks`, a nested result carries the component path in `instance` (for example, `right.carriage`). Its check expression and measurements belong to that instance. An empty list means no checks were reported. In `details.metadata.joints`, names, frame references and motor references include the instance path. Use the full name of an independent drive, such as `right.carriage.lift`, in `set_joints`.

For a child with a drive named `lift`, `use pair = assembly("main.asm", copies: 2)` creates two independent drives, `pair[0].lift` and `pair[1].lift`. Use the zero-based index in both named poses and interactive edits. A single instance uses `pair.lift`.

An out-of-range edit points to the joint declaration in its source file. An invalid named pose in the source points to the pose declaration. For nested errors, `import_chain` lists the files leading to the failing component.

Each move solves the joints and runs the declared checks. Between poses with fixed dimensions, the session can reuse a placed component and its measurements when every leaf has exactly the same world transform. Inspect `state().details.diagnostics` before export. STEP and STL are generated on request.

## Draw an assembly and update its pose

Use `AssemblySession::from_sources(entry, files, &overrides, pose)` with a `BTreeMap<String, String>` of sibling names to source text when the host supplies the files. The entry must be a key. Imports only resolve against that map. The [browser worker](browser.md) uses this API.

`AssemblySession::scene()` returns an owned [scene](../src/mechanics/compiler/assembly/scene.rs). The first call tessellates each distinct part definition in its local coordinates. Later poses share the same assets. In Rust, `assets.geometries` stores `Arc<Mesh>` values so unchanged definitions can share meshes across parameter edits. The serialized layout is unchanged. Use `changes_since` for placement-only edits. Send a full scene when the meshes, instance declarations or joints change.

```rust
use ardor_cad::{Overrides, mechanics::AssemblySession};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = AssemblySession::open(
        Path::new("examples/slider/main.asm"), &Overrides::new(), None,
    )?;
    let initial = session.scene()?;
    let full = serde_json::to_vec(&initial)?;
    assert_eq!(initial.assets.joints["lift"].limit, Some([0., 30.]));

    session.set_joints(&Overrides::from([("lift".into(), 4.5)]))?;
    let current = session.scene()?;
    let delta = current.changes_since(&initial)?;
    assert_eq!(delta.transforms.len(), 1);
    assert_eq!(delta.transforms["slider"][2][3], 11.5);
    let update = serde_json::to_vec(&delta)?;
    assert!(update.len() < full.len());
    Ok(())
}
```

- Index `assets.instances` and `transforms` by the same leaf path, for example `pair[1].slider`. Each instance identifies its `use` statement and an entry in `assets.geometries`. Repeated and mirrored parts can share a mesh. Geometry IDs are opaque and scoped to the loaded sources and resolved parameters. After reopening, send a full scene. Comparing snapshots from separate sessions returns an error.
- Apply each row-major 4×4 matrix to a local column vector `[x, y, z, 1]` in millimetres. Matrices already include all parent placements and reflections. For a mirrored instance, account for reversed winding exactly once. The linear 3×3 block transforms the local normals.
- Keep the instance path and the zero-based face or edge index for picking. Each face has its own positions, normals and triangle indices. Edges are polylines with adjacent face indices. Use `scene.mesh(path)` to look up the mesh. Its `features` table maps known generating features to one-based source locations. Imported faces refer to the local `import` statement. Generated board envelopes can lack source features. Face colours override the part colour. Point colours remain metadata.
- `assets.joints` groups frame connections by joint and records the declaration, limits, motor and follower links. Sum the lengths of `connections` to count individual attachments. Read `position` in `state().details.metadata.joints` to initialise a control and `rest` to restore its default. Both are null for fixed joints. A joint with `follows` is read-only. The placement totals `angle_deg` and `travel_mm` include the fixed mounting angle and gap. For example, a 10° drive with a 40° mounting angle reports `position = 10` and `angle_deg = 50`.
- For a ball joint named `left.roll`, drive `left.roll.x` and `left.roll.y` together. Their current values are in `tilt_deg` and both start at zero. The joint's `tilt_limit_deg` bounds their combined magnitude. If `twist` is true, `left.roll` drives the twist and uses `position` and `rest`. A reflected assembly takes the same local inputs as the original.
- Apply changed matrices as absolute replacements. Replace checks or diagnostics only when present. An empty update serializes as `{}`. A rejected edit leaves the last accepted snapshot intact. Display triangles approximate curved faces. Use the checked solid for measurements and export.

## Crossing the boundary

The [project loader](../src/mechanics/compiler/project.rs) resolves sibling files, detects cycles and shares definitions by file, kind and resolved overrides including units. Each sibling owns its header. A mechanical project can bind a validated board with `use pcb = board("carrier.acl", shift: shift)`. With `brep`, the board supplies an envelope, mounting holes, a frame and dimensions for connector openings. The [carrier and tray example](../examples/xiao/) demonstrates this interface. A wiring error blocks assembly construction. A successful fit check covers only the modelled geometry. See [board limitations](electronics.md).

PartUp runs only when requested through [cargo xtask compare](../tools/src/compare.rs). The separate [Open Cascade reader](../tools/occt/) checks STEP files independently. Both run outside the compiler.

## Design principles for new modules

Keep the language useful to an agent working from files and to an editor holding a live session. These principles guide extensions. The [module registry](#inspect-and-export) lists what a particular build actually supports.

1. **Let each module own its representation.** Share expressions, units and diagnostics. A solid, a sampled surface, a circuit and a flat cutting pattern each need different geometry and checks.
2. **Connect designs through named interfaces.** Expose dimensions, frames and named surfaces with their units and coordinate systems. The [XIAO tray](../examples/xiao/tray.acl) uses the board's connector dimensions and position. Consumers should never depend on the producer's internal mesh indices.
3. **Separate placement from shape.** Share meshes across rigid poses. When the shape changes, invalidate the affected geometry and its checks. Today's scene API sends a full scene for geometry changes. A future deformable surface would need geometry updates even when its attachment frames stay fixed.
4. **Make manufacturing outputs module-specific.** Keep evaluation independent of encoding. A board can supply a KiCad layout and a mechanical envelope. A future textile module could supply cutting patterns and seam allowances from the same design.
5. **Make capabilities and evidence discoverable.** Expose operations, checks and outputs through the CLI and Rust API. Report what ran, what failed and what remains unverified. A successful clearance check says nothing about load capacity.

## Adding a domain

Implement `Module` in the library with a static descriptor, a guide and a compiler. Register the domain in `MODULES`, add its ACL 1 signatures to the operation schema registry and wire its typed `Design` variant into evaluation, inspection and export. The CLI discovers linked modules and their guides through the registry. Exercise each advertised output on the guide example with the feature enabled and check the diagnostic with it disabled.

A packaged IC belongs to a board. Designing silicon would require a separate circuit or HDL representation, process libraries, layout rules and verification tools. A future biomechanics module could reuse dimensions and frames while providing its own material models, solvers and validation data.
