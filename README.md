# ACL · Ardor CAD Language

ACL compiles a text description of a single part into a solid. The Rust library and the `acl` CLI run locally. Once built, the executable needs no installer, network connection, account or external CAD runtime.

**Private prototype.** The current scope is flat stock, round stock, rounded corners and through holes. The parser also accepts a [documented subset of Partdown 2 and 3](docs/compatibility.md). This is an independent implementation.

## Build a part

Use Rust 1.93 or newer with Cargo. Run these commands from the repository root.

```sh
cargo build --release --locked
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

- `check` validates the program and analytic geometry. `info` also lists parameters.
- `build` writes an analytic STEP solid (`.step` or `.stp`) or binary STL mesh (`.stl`). STL has additional precision and topology checks.
- Use `-` for stdin. Repeat `--set name=value` to override multiple parameters. Lengths use mm.
- With `--json`, successful reports go to stdout. Errors go to stderr with a nonzero exit status. Source diagnostics include a one-based line and column.

## Embed in Rust

```rust
use ardor_cad::{compile, Overrides};

let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/jig.acl"));
let settings = Overrides::from([("pitch".into(), 24.0)]);
let part = compile(source, &settings).unwrap();
assert_eq!(part.solid.size_mm(), [38.0, 18.0, 6.0]);
let step: String = part.step();
let stl: Vec<u8> = part.stl().unwrap();
```

See the [language reference](docs/language.md) for units, constraints and export details. The [compatibility matrix](docs/compatibility.md) distinguishes tested inputs from unsupported features.

## Development

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

The compiler consumes UTF-8 data. It has no script evaluator, file imports or host callbacks. The CLI handles file access. The two exporters share the same validated profile, circular arcs and bore geometry.

Registry publication is disabled. MIT is the proposed license for a future public release. See [source provenance and release notes](docs/release.md).
