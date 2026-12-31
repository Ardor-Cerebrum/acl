# Run an assembly in a browser

The [slider](../examples/slider) example moves a carriage, draws its two meshes
and reports the clearance at each position. A module worker runs the same Rust
[`AssemblySession`](modules.md#move-an-assembly-from-rust) as a native host.
The page uses WebGL 2. The Rust example serves files on loopback. The browser
does the geometry calculations. No Node.js installation is needed.

## Build and try the viewer

Start at the repository root with stable Rust. Install the target and the CLI
version that matches `Cargo.lock` once.

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.131
```

Build with the default features and an 8 MiB stack. Rebuild the bindings after
changing the Rust library.

```sh
cargo rustc --locked --release --lib --target wasm32-unknown-unknown --crate-type cdylib -- -C link-arg=-zstack-size=8388608
wasm-bindgen --target web --out-dir target/web target/wasm32-unknown-unknown/release/ardor_cad.wasm
cargo run --locked --release --example browser
```

If you set `CARGO_TARGET_DIR`, substitute that directory for `target` in the
`wasm-bindgen` command. Open the printed URL, drag to rotate, then choose
**Raised pose**. Height should change from 12 to 32 mm and clearance from
1 to 21 mm. **Reset** restores the starting pose. Stop the server with Ctrl+C.

To compare against native Rust, run the following command. Set `CHROME` to
the Chrome or Chromium executable if `google-chrome` is outside your PATH.

```sh
cargo run --locked --release --example browser -- --check
```

This starts a temporary Chrome profile. It compares placement matrices,
dimensions, volume, solid count, checks and diagnostics against native sessions
opened from disk. It also checks a missing import, the rejected 31 mm move,
recovery of the last valid state, the [XIAO board and tray](../examples/xiao)
and 20 more slider open, move and close cycles.

## Embed the worker

Serve [client.js](../web/client.js), [worker.js](../web/worker.js) and the
generated `ardor_cad.js` and `ardor_cad_bg.wasm` in one directory. Use
`application/wasm` for the binary. Supply the source text yourself.

```js
import { connect } from "./client.js";

const { send, terminate } = connect();
try {
  // The example server returns { entry: "main.asm", files: { "main.asm": "...", ... } }.
  const project = await (await fetch("./slider.json")).json();
  const { result: scene } = await send("open", project);
  const { result: delta } = await send("move", { values: { lift: 4.5 } });
  Object.assign(scene.transforms, delta.transforms);
  console.log(scene.transforms.slider, delta.size_mm);
  await send("close");
} finally {
  terminate();
}
```

One worker owns one assembly. Requests carry an `id`, an `op` and the fields
below. The client resolves a reply with `{ id, result, memoryBytes }` or rejects
with the diagnostic from `{ id, error }`. ACL errors retain source locations
and the import chain when available. Protocol errors use `worker_error`.

| Operation | Fields | Result |
| --- | --- | --- |
| `open` | `entry`, `files` | Full [scene](modules.md#draw-an-assembly-and-update-its-pose) with local meshes, joints and transforms |
| `scene` | | Full current scene |
| `state` | | Native `AssemblyState` with joint values, frames, named poses and checks, without meshes |
| `move` | `values` keyed by independent joint path in mm or degrees | Pose changes |
| `pose` | `pose` as a name or `null` for rest | Pose changes |
| `close` | | Releases the Rust session and returns `null` |

For controls, request `state` and match `details.metadata.joints` to
`scene.assets.joints` by name. The records include `position` and `rest` for
scalar drives and `tilt_deg` for ball joints. Look up the joint's parent and
child in `details.frames` for their current origins and axes. The worker
leaves this data out of pose updates so a drag can reuse the same meshes.

Each scene or update includes `size_mm`, `volume_mm3` and `solids`. Apply
changed transform entries by instance path. Replace `checks` and `diagnostics`
when present. Omitted fields stay unchanged. A rejected edit keeps the
previous pose. See the [viewer](../web/viewer.js) for matrix layout and reuse.

## Limits and memory

- Supply one entry and up to 256 sibling files as UTF-8 text. Each source
  may use 1 MiB and each STEP or STL asset 16 MiB, with 32 MiB total. Send
  STEP text, ASCII STL or a base64 string for a binary STL under the file's
  original name. The entry key is exact. Imports of `.asm` and `.part` also
  try a trailing `.txt`. The worker never opens a path or fetches a URL from
  a model.
- The worker supports viewing and posing assemblies. Use the native library
  for parameter edits and exports. Existing [sampled geometry limitations](modules.md#inspect-and-export)
  still apply.
- SpringRep runs single-threaded here. Its [display tessellation](../vendor/springrep/src/mesh/display.rs)
  can choose different triangles on different targets. In one 626-instance
  comparison the seven poses had identical world matrices and overall
  dimensions. Triangle counts differed for 24 of 92 local meshes. The largest
  difference between local mesh extrema was 0.0252 mm. Other models may
  differ more. Use the session measurements for dimensions.
- `memoryBytes` reports WebAssembly linear memory. JavaScript and GPU memory
  are additional. Chrome on Apple silicon used about 9.8 MiB for the slider
  and XIAO, unchanged over 20 slider cycles. The 626-instance assembly reached
  1.43 GiB across three opens in one worker. Closing a session makes memory
  reusable. Call `terminate()` when done to release the worker and its
  WebAssembly instance.
- The [Okey-Dokey assembly](compatibility.md#imported-meshes) with 27 STL
  assets reached 3.96 GiB, near the wasm32 limit of 4 GiB. The worker copies
  scene JSON out of WebAssembly in chunks so the whole response can fit in
  JavaScript. Prefer native execution for projects that approach that limit.
