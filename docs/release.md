# Release archives and source provenance

Ardor's ACL code, examples and documentation use the [MIT License](../LICENSE). Third-party components, font data and test fixtures retain their own terms. Download tagged builds from [GitHub Releases](https://github.com/Ardor-Cerebrum/acl/releases). The crate is built from source and is not published to crates.io.

The [Partdown 2 drilling jig](../examples/jig-v2.part) is an Ardor design. The [ACL](../examples/jig.acl) and [Partdown 3](../examples/jig-v3.part) versions adapt it to compare the three input formats.

## Build a release archive

Use stable Rust on macOS arm64 or Linux x86_64. Start at the root of a clean checkout of the revision to ship. Remap local paths before compiling so that embedded source locations omit the builder's home and checkout directories.

```sh
CARGO_ENCODED_RUSTFLAGS="$(printf '%s\037%s\037%s' \
  "--remap-path-prefix=$HOME=/home/build" \
  "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" \
  "--remap-path-prefix=$PWD=/acl")" cargo build --release --locked
cargo xtask verify examples
cargo xtask package
```

The Rust packager builds a ZIP in `target/dist`, extracts it, exercises the shell installer in a temporary home and runs the agent skill against the packaged examples. It publishes the ZIP to the output directory only after a successful test. The optional `--out DIR` selects another destination. CI repeats this on Linux and tests the four feature combinations. See the [0.1 contract](acl-0.1.md).

CI keeps the Linux build for each successful pull request or push to `main` for seven days. For a release, verify both platform archives against the same tested commit on `main`. Match `acl --version` to the tag and attach both ZIPs and their SHA-256 checksums to the GitHub release. Keep existing tags fixed.

## Dependencies

| Direct crate | Role | License |
| --- | --- | --- |
| [SpringRep, in-tree fork](../vendor/springrep/UPSTREAM.md) | Optional B-rep geometry, STEP, tessellation | MIT or Apache-2.0 |
| [base64 0.22.1](https://crates.io/crates/base64/0.22.1) | Optional decoding of binary STL assets stored as text | MIT or Apache-2.0 |
| tempfile | Rust tests only | MIT or Apache-2.0 |
| earcutr | STL cap triangulation | ISC |
| serde | Serialization | MIT or Apache-2.0 |
| serde_json | Reports and quoted strings | MIT or Apache-2.0 |

Release archives include ACL's `LICENSE` at the root, SpringRep's licenses in `vendor/springrep/`, font terms in `docs/notices/` and Cargo dependency licenses in `notices/`, including the Unicode data license from `unicode-ident`.

The full compiler builds the pinned [SpringRep sources and local patches](../vendor/springrep/UPSTREAM.md) from the checkout. The kernel keeps its upstream licenses. Open Cascade runs only in separate verification tools. [PartUp](https://github.com/pzfreo/partup) can be run externally for comparison. Its code, IR and assets are absent from the current ACL source tree and distribution. Historical previews used it as a dependency.

The polygonal ASCII lettering in the full build derives from DejaVu Sans and DejaVu Sans Bold. [Font terms](notices/dejavu.txt) accompany the data. To regenerate both subsets use `cargo xtask font /path/to/ttf` with the two source fonts distributed with Matplotlib 3.11.2. The generator uses the Rust crate `ttf-parser`. Pass `--out DIR` to compare the results without replacing the committed outlines.

## Test models

The [comparison manifests](compatibility.md#original-files) record links, revisions and hashes. The external designs stay outside the checkout and the CLI archives.

The source tree includes SpringRep's STEP test inputs from the [pinned upstream revision](../vendor/springrep/UPSTREAM.md). Keep its licenses and the notices alongside the files in `src/step/fixtures` and `tests/fixtures` when copying the kernel. The CLI archives omit these test inputs.
