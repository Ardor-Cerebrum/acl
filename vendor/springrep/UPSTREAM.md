# SpringRep in ACL

This is an in-tree fork of [springcraft-ai/springrep at 701a817](https://github.com/springcraft-ai/springrep/tree/701a81715b666a9ba2c40cef1ce7b8176f749517). Cargo resolves the local path. The version string 2.6.1 alone does not identify the source.

The unmodified import in ACL commit `10fc6d01344cc5e26f644a5f418398ee3078e79d` contains Cargo.toml, build.rs, the README, both licenses, src and tests/fixtures. Upstream code is available under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). Retain the fixture notices when copying the tests.

ACL carries local changes in two files.

- `src/blend.rs` handles a change of both tangent supports and the end of a concave taper beside a tangent cylinder.
- `src/blend/rolling.rs` rejects contacts beyond trimmed arcs, bounds the extra fitting span and can refit a short extension of a surface intersection. Both ends must agree with the requested vertices.

The ACL compiler separately implements supported constructions for interrupted rims, local shell offsets and rounded sampled caps. No public fork or external geometry service is required.

To review local patches and run the relevant upstream tests from the ACL root, use

```sh
git diff 10fc6d0 -- vendor/springrep/src
cargo test --release --manifest-path vendor/springrep/Cargo.toml --lib blend::
cargo test --release --locked
```

For updates, import the same paths from a pinned revision in a separate commit. Reapply only the fixes still needed and compare the [file evidence](../../docs/compatibility.md) before switching the pin.
