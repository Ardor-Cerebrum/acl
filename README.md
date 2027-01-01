# ACL · Agent CAD Language

ACL is a parametric CAD language designed first for AI agents. An agent can discover the available operations, edit a design in text, read a failed check with its source location and verify the correction without opening an editor.

Use the standalone CLI or Rust library to model parts, assemblies and two-layer circuit boards. ACL checks dimensions, clearances and electrical connections and exports STEP, STL or KiCad files.

Follow the [agent walkthrough](docs/guide.md#fix-a-clearance-failure) to find a lid that sits too low, correct the gap and preview the assembly offline. In the [XIAO example](docs/electronics.md#move-the-usb-c-port-and-its-opening), moving the module updates both the traces and the enclosure opening.

## Try ACL

Download [0.2.0-alpha.1](https://github.com/Ardor-Cerebrum/acl/releases/tag/v0.2.0-alpha.1) for macOS arm64 or Linux x86_64 to try the agent walkthrough and offline previews. The [latest stable release](https://github.com/Ardor-Cerebrum/acl/releases/latest) also supports the drilling jig below.

Extract the ZIP into an empty directory and run these commands there.

```sh
./bin/acl --version
./bin/acl info examples/jig.acl
./bin/acl build examples/jig.acl --set pitch=24 --strict -o jig.step
```

The [drilling jig](examples/jig.acl) starts at 44 × 18 × 6 mm. Changing the hole spacing from 30 to 24 mm shortens the plate to 38 mm while keeping both margins at 7 mm. The override applies to this run only. Choose a fresh output name for each export, or pass `--force` to replace a generated output you own.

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

## Explore the examples

| Design | What to try |
| --- | --- |
| [Moving carriage](examples/slider/main.asm) | Use `--pose raised` to lift the shuttle 20 mm and check clearance. |
| [Crowned pad](examples/crown.acl) | Use `--set drop=1` to change the curvature of the top face. |
| [Return spring](examples/spring.acl) | Use `--set mid_pitch=6` to add 3 mm to the coil height. |
| [Board and lid](examples/pcb-fit/main.acl) | Use `--set lid_height=3.2` to see a failed clearance check. |

Read the [mechanical language reference](docs/language.md), [electronics guide](docs/electronics.md) and [tested Partdown 2 and 3 coverage](docs/compatibility.md). The [0.1 CLI reference](docs/acl-0.1.md) covers commands, JSON diagnostics and warning levels.

## Install the CLI and agent skill

For a per-user installation, run the following from the extracted directory. Omit `--skill` to install only the CLI.

```sh
sh install.sh --skill
export PATH="$HOME/.local/bin:$PATH"
acl modules --json
acl schema mechanics --operation text --json
acl guide mechanics
acl guide electronics
```

The installer writes `$HOME/.local/bin/acl` and places the optional [agent skill](skills/ardor-acl/SKILL.md) under `$CODEX_HOME/skills` (default `$HOME/.codex/skills`). It preserves existing installations. The [agent walkthrough](skills/ardor-acl/SKILL.md#example-using-the-bundled-xiao-project) checks a board, its enclosure and connector access.

## Build from source

Use stable Rust and Cargo at the repository root. The first build fetches the packages pinned in `Cargo.lock`.

```sh
cargo build --release --locked
./target/release/acl check examples/jig.acl --strict
./target/release/acl preview examples/slider/main.asm --pose raised --strict --json -o raised.png
./target/release/acl build examples/washer.part -o washer.stl
```

## Embed in Rust

```rust
use ardor_cad::{compile, compile_file, Overrides};
use std::path::Path;

let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/jig.acl"));
let settings = Overrides::from([("pitch".into(), 24.0)]);
let part = compile(source, &settings).unwrap();
assert_eq!(part.solid.size_mm(), [38.0, 18.0, 6.0]);
let step: String = part.step().unwrap();
let stl: Vec<u8> = part.stl().unwrap();

let main = Path::new("examples/slider/main.asm");
let assembly = compile_file(main, &Overrides::new(), Some("raised")).unwrap();
assert_eq!(assembly.solid.solids(), 2);
```

For either domain, use `compile_design` or `compile_design_file`. Check [available operations and outputs](docs/modules.md#inspect-and-export) with `design.module()`. To [edit parameters in memory](docs/modules.md#edit-parameters-in-a-session), open a `DesignSession` or an `AssemblySession`. Both keep the last valid design if an edit fails.

The [browser example](docs/browser.md) runs the Rust assembly session in a WebAssembly worker and draws the moving parts with WebGL.

STEP generation runs on request. When upgrading from 0.1.0, handle the `Result` returned by `Model::step()`.

## Contributing

Found a part that builds incorrectly? A small model, the command you ran and the dimension you expected make a useful [bug report](https://github.com/Ardor-Cerebrum/acl/issues/new/choose). See [Contributing](docs/CONTRIBUTING.md) for local checks and pull requests.

The compiler reads files referenced by the model. See the [security policy](docs/SECURITY.md) before running unfamiliar models or reporting a vulnerability.

## License

ACL is licensed under the [MIT License](LICENSE). Third-party code, fonts and test fixtures retain their own terms. See [source provenance and dependency notices](docs/release.md).
