# SpringRep in ACL

The Rust sources are based on [SpringRep commit cc3d43a](https://github.com/constantinef/springrep/tree/cc3d43ace10e411b6bb01ba08a7e87c3965218bd/src). Cargo resolves the local path. The version string 2.6.1 alone does not identify the source.

The local snapshot omits the two generator scripts for the band and pinch STEP fixtures. Their [original sources](https://github.com/constantinef/springrep/tree/cc3d43ace10e411b6bb01ba08a7e87c3965218bd/src/step/fixtures) remain available upstream. The generated inputs and their [notice](src/step/fixtures/NOTICE) are unchanged.

The unmodified import in ACL commit `10fc6d01344cc5e26f644a5f418398ee3078e79d` contains Cargo.toml, build.rs, the README, both licenses, src and tests/fixtures. Upstream code is available under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). Retain the fixture notices when copying the tests.

ACL adds `mesh::surface_gap` in `src/mesh/mod.rs` to expose the kernel's existing triangle distance search. The caller handles containment and mesh uncertainty. This adapter is local to ACL.

The pinned fork changes two source files relative to the [upstream base at 701a817](https://github.com/springcraft-ai/springrep/tree/701a81715b666a9ba2c40cef1ce7b8176f749517).

- `src/blend.rs` handles a change of both tangent supports and the end of a concave taper beside a tangent cylinder.
- `src/blend/rolling.rs` checks the contact against the trimmed arc and limits the extra fitting span to the trim's faces. The intersection fitter refines short extensions using the original knots and checks both endpoints.

ACL handles interrupted rims, local shell offsets and rounded sampled caps separately. The build needs no remote kernel checkout or geometry service.

Review the changes and test the vendored source from the ACL root.

```sh
git diff 10fc6d0 -- vendor/springrep/src
cargo test --release --offline --manifest-path vendor/springrep/Cargo.toml --lib blend::
cargo test --release --locked
```

With `../springrep` checked out at `cc3d43a`, review the local adapter and compare the source trees using `diff -ru -x '*-fixtures.py' vendor/springrep/src ../springrep/src`. Its integration tests live in [tests/blends.rs](https://github.com/constantinef/springrep/blob/cc3d43ace10e411b6bb01ba08a7e87c3965218bd/tests/blends.rs).

For updates, import the same paths from a pinned revision in a separate commit and compare the [file evidence](../../docs/compatibility.md) before switching the pin.
