# Release archives and source provenance

Ardor's ACL code, examples and documentation use the [MIT License](../LICENSE). Third-party components, font data and test fixtures retain their own terms. Download tagged builds from [GitHub Releases](https://github.com/Ardor-Cerebrum/acl/releases). The crate is built from source and is not published to crates.io.

The [Partdown 2 drilling jig](../examples/jig-v2.part) is an Ardor design. The [ACL](../examples/jig.acl) and [Partdown 3](../examples/jig-v3.part) versions adapt it to compare the three input formats.

## Identify a build

Each [CI run](https://github.com/Ardor-Cerebrum/acl/actions/workflows/ci.yml) keeps macOS arm64 and Linux x86_64 archives for seven days. Extract the artifact for your platform, verify the ZIP against its `.sha256` file with `shasum -a 256 -c *.sha256`, then extract the ZIP.

- A pull request build such as `0.2.0-pr.42+gabcdef012345` identifies the PR and its head commit.
- A push to `main` produces a build such as `0.2.0-dev.57+gabcdef012345` with the workflow run number and commit.
- A published prerelease such as `0.2.0-alpha.1` has its own tag and archives. [Latest stable](https://github.com/Ardor-Cerebrum/acl/releases/latest) continues to point to the stable release.
- Local builds use the Cargo package version by default. To reproduce a CI build from a full checkout with tags, run `ACL_BUILD_VERSION="$(cargo xtask release --build pr.42)" cargo build --release --locked`.

`acl --version`, `acl --version --json` and the ZIP name report the same compiler version. The language header stays `acl 1`.

## Prepare a release

Run `cargo xtask release` from an up-to-date `main` to preview the next version and notes without editing files. The proposal considers compiler, dependency, model, skill and installer changes since the last reachable stable tag. Changes only to documentation, tests or CI do not warrant a compiler release.

Before 1.0, `feat:` and breaking changes bump the minor version. Other changes bump the patch. Scoped subjects such as `feat(scene):`, a `!` before the colon and a `BREAKING CHANGE:` footer are recognized. Review the proposal and choose the actual version when the milestone is ready.

To prepare a prerelease from a clean checkout, use

```sh
git switch -c release/v0.2.0-alpha.1
cargo xtask release --prepare 0.2.0-alpha.1
```

Edit `docs/releases/v0.2.0-alpha.1.md` for users. Commit it with `Cargo.toml` and `Cargo.lock` and open a pull request against `main`. The preparation command runs locally and creates no tag. Use the same steps for a later prerelease or the final `0.2.0`. Each version must advance from the one in `Cargo.toml`. Reserve `+build` metadata for CI.

After merging the release PR, run **Actions → Rust → Run workflow** on `main`. Enter the reviewed tag, for example `v0.2.0-alpha.1`. Leave **Publish** off for a dry run. Check both native archives, then run again with **Publish** enabled on the same revision. Every run tests the selected revision and checks the tag against the compiler version, notes and archives. The workflow marks versions with a prerelease suffix as GitHub prereleases.

Publication creates a tag only if it is missing. A tag at a different commit stops the run. Retrying a published version at the same commit leaves its files intact. If an upload left a draft, inspect it before retrying.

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

The Rust packager builds a ZIP in `target/dist`, extracts it, exercises the shell installer in a temporary home and runs the agent skill against the packaged examples. It publishes the ZIP to the output directory only after a successful test. The optional `--out DIR` selects another destination. CI packages the default build on macOS and Linux and tests each [module](modules.md) separately on Linux. See the [CLI reference](acl-0.1.md).

## Dependencies

| Direct crate | Role | License |
| --- | --- | --- |
| [SpringRep, in-tree fork](../vendor/springrep/UPSTREAM.md) | Optional B-rep geometry, STEP, tessellation | MIT or Apache-2.0 |
| [base64 0.22.1](https://crates.io/crates/base64/0.22.1) | Optional decoding of binary STL assets stored as text | MIT or Apache-2.0 |
| [boolmesh 0.2.3](https://crates.io/crates/boolmesh/0.2.3) | Triangle booleans on sampled surfaces ([unmodified source](https://crates.io/api/v1/crates/boolmesh/0.2.3/download)) | MPL-2.0 |
| [clipper2-rust 2.0.4](https://crates.io/crates/clipper2-rust/2.0.4) | Polygon offsets for rounding sampled profiles | BSL-1.0 |
| tempfile | Native output staging and tests | MIT or Apache-2.0 |
| serde | Serialization | MIT or Apache-2.0 |
| serde_json | Reports and quoted strings | MIT or Apache-2.0 |

Release archives include ACL's `LICENSE` at the root, SpringRep's licenses in `vendor/springrep/`, font terms in `docs/notices/` and Cargo dependency licenses in `notices/`, including the Unicode data license from `unicode-ident`.

The full compiler builds the pinned [SpringRep sources and local patches](../vendor/springrep/UPSTREAM.md) from the checkout. The kernel keeps its upstream licenses. Open Cascade runs only in separate verification tools. [PartUp](https://github.com/pzfreo/partup) can be run externally for comparison. Its code, IR and assets are absent from the current ACL source tree and distribution. Historical previews used it as a dependency.

The polygonal ASCII lettering in the full build derives from DejaVu Sans and DejaVu Sans Bold. [Font terms](notices/dejavu.txt) accompany the data. To regenerate both subsets use `cargo xtask font /path/to/ttf` with the two source fonts distributed with Matplotlib 3.11.2. The generator uses the Rust crate `ttf-parser`. Pass `--out DIR` to compare the results without replacing the committed outlines.

## Test models

The [comparison manifests](compatibility.md#original-files) record links, revisions and hashes. The external designs stay outside the checkout and the CLI archives.

The source tree includes SpringRep's STEP test inputs from the [pinned upstream revision](../vendor/springrep/UPSTREAM.md). Keep its licenses and the notices alongside the files in `src/step/fixtures` and `tests/fixtures` when copying the kernel. The CLI archives omit these test inputs.
