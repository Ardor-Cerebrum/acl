# ACL · Ardor CAD Language

ACL describes physical designs as text. The first domain, **mechanics**, builds parametric parts and assemblies from ACL 1 and a [tested subset of Partdown 2 and 3](docs/compatibility.md). It runs locally as a Rust library or as the standalone `acl` executable. No Node.js, Python, hosted service or CAD installation is required at runtime.

ACL parses and evaluates designs directly. It owns the units, parameters, features, assembly constraints and checks. The full compiler uses a pinned [SpringRep fork](vendor/springrep/UPSTREAM.md) for solid geometry. A smaller build supports [stock parts](docs/language.md#original-stock-grammar) with ACL's own geometry and exporters.

## Build a part

Use current stable Rust and Cargo. The first build fetches the registry packages listed in Cargo.lock. Run these commands from the repository root.

```sh
cargo build --release --locked
./target/release/acl modules --json
./target/release/acl check examples/jig.acl
./target/release/acl info examples/jig.acl --set pitch=24 --json
./target/release/acl build examples/jig.acl --set pitch=24 -o jig.step
./target/release/acl build examples/washer.part -o washer.stl
```

The [drilling jig](examples/jig.acl) is 44 × 18 × 6 mm. Changing the hole pitch from 30 to 24 mm shortens the plate to 38 mm while keeping both margins at 7 mm. Overrides apply to one run. Existing output files are never overwritten.

```text
acl 1
part "Drilling jig" {
  param pitch = 30 mm in 16..30 mm
  let span = pitch + 2 * 7 mm
  sketch plan on xy { outline = rect(span, 18 mm, corner: 2 mm) }
  plate = extrude(plan, 6 mm)
  bores = hole(plate.top, at: [[-pitch / 2, 0], [pitch / 2, 0]], d: 5 mm)
}
```

## Cut a curved surface

[Crowned pad](examples/crown.acl) samples a quadratic roof on a 5 × 7 grid. The top of the pad is 6 mm high at the centre. Integrating over the 8 × 6 mm footprint gives 261.76 mm³. The test also cuts the opposite side to check that both volumes sum to the original block.

```sh
./target/release/acl info examples/crown.acl
./target/release/acl build examples/crown.acl --set drop=1 -o pad.step
```

## Adjust a spring

[Return spring](examples/spring.acl) uses a variable-pitch helix. Increasing the middle pitch from 4 to 6 mm adds 3 mm to the coil height. The compiler checks the end pitch against the wire diameter and flags the spline approximation.

```sh
./target/release/acl info examples/spring.acl --set mid_pitch=6 --json
```

## Inspect a moving assembly

[Carriage](examples/slider/main.asm) loads a base and shuttle. It checks the clearance in the selected pose. Its two solids occupy 60 × 30 × 12 mm at rest and 60 × 30 × 32 mm when raised.

```sh
./target/release/acl info examples/slider/main.asm --json
./target/release/acl build examples/slider/main.asm --pose raised --strict -o raised.step
./target/release/acl build examples/slider/main.asm --strict -o rest.stl
```

- `modules` lists the linked [modules](docs/modules.md) and the design kinds in this binary. Only mechanics is installed.
- `check` compiles a design and enforces declared checks. `info` includes parameters, poses and check results. Use `--json` for frames, joints, materials, manufacturing routes, dependencies and warnings.
- `build` writes STEP (`.step` or `.stp`) or binary STL (`.stl`). Existing files are protected. A failed design check blocks export.
- `--strict` also blocks exports with compiler warnings. Read them when trying the [pinion](examples/pinion.acl), [spring](examples/spring.acl) and [stud](examples/stud.acl).
- Use `-` for self-contained parts. Load projects from disk. Repeat `--set name=value` to override parameters in mm, degrees, grams or unitless numbers.
- With `--json`, successes go to stdout. Errors go to stderr with a nonzero exit status. Imported component errors include the sibling file name.

## Check a board under a lid

The [sensor assembly](examples/pcb-fit/main.acl) places a package on a 1.6 mm board and checks the gap beneath the lid. The package is a 3D envelope with no pin or electrical model. With the lid at 4 mm the clearance is 1 mm. Lowering it to 3.2 mm leaves just 0.2 mm and fails the required 0.5 mm clearance. Opening the lid adds 15 mm of travel.

```sh
./target/release/acl info examples/pcb-fit/main.acl --strict
./target/release/acl info examples/pcb-fit/main.acl --pose open --strict
./target/release/acl check examples/pcb-fit/main.acl --set lid_height=3.2  # expected failure
```

## Embed in Rust

```rust
use ardor_cad::{compile, compile_file, Overrides};
use std::path::Path;

let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/jig.acl"));
let settings = Overrides::from([("pitch".into(), 24.0)]);
let part = compile(source, &settings).unwrap();
assert_eq!(part.solid.size_mm(), [38.0, 18.0, 6.0]);
let step: String = part.step();
let stl: Vec<u8> = part.stl().unwrap();

let main = Path::new("examples/slider/main.asm");
let assembly = compile_file(main, &Overrides::new(), Some("raised")).unwrap();
assert_eq!(assembly.solid.solids(), 2);
```

See the [language reference](docs/language.md) for units, constraints and export details. The [compatibility matrix](docs/compatibility.md) distinguishes tested inputs from unsupported features.

## Development

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

The [domain boundaries](docs/modules.md) separate the document header and diagnostics from mechanical construction. The file compiler reads only referenced siblings and evaluates them in memory. The compiler has no script evaluator. Limit CPU and memory externally when processing untrusted geometry.

For the stock subset, run `cargo build --locked --release --no-default-features --target-dir target/stock`. This build omits SpringRep, general features and assemblies. Test it with `target/stock/release/acl info examples/jig.acl`.

The [file checker](tools/verify.py) reopens STEP in Open Cascade and compares individual assembly solids when a reference is available. The [project checker](tools/projects.py) adds 389 pinned inputs to the original 111, including 94 independent pilot cases. The [comparison tool](tools/compare.py) runs a separate PartUp executable when requested. These are optional development tools. See the [file results and reproduction commands](docs/compatibility.md) and [warning audit](docs/mechanics-audit.md).

Registry publication is disabled. MIT is the proposed license for a future public release. See [source provenance and release notes](docs/release.md).
