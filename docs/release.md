# ACL 0.1 release and provenance

Ardor's ACL code and documentation are covered by the [MIT License](../LICENSE). Third-party components, font data and fixtures retain their own terms. The repository is private and Cargo publication is disabled with `publish = false`.

ACL implements its own grammar, expression evaluator, project loader, feature construction and assembly solver. Its original stock geometry and exporters also remain available. The V2 drilling jig example comes from Ardor's `artifact-service/cad/examples/plate.part.txt` at `3ee8c37ebafe00620704bbc51d786567aca9117f`. The ACL and V3 jigs adapt it for comparison. The repository excludes service code, cloud integrations, production data and compiled binaries.

## Build a release archive

Use Rust and Cargo on macOS arm64 or Linux x86_64. Run these commands at the root of a clean checkout.

```sh
cargo build --release --locked
cargo xtask verify examples
cargo xtask package
```

The Rust packager builds a ZIP in `target/dist`, extracts it, exercises the shell installer in a temporary home and runs the agent skill against the packaged examples. It publishes the ZIP to the output directory only after a successful test. The optional `--out DIR` selects another destination. CI repeats this on Linux and tests the four feature combinations. See the [0.1 contract](acl-0.1.md).

Keep binary archives and checksums in the private release. The repository contains references to external test inputs. The archive excludes those inputs. Verify the [documented limitations](compatibility.md) before using an export.

## Dependencies

| Direct crate | Role | License |
| --- | --- | --- |
| [SpringRep, in-tree fork](../vendor/springrep/UPSTREAM.md) | Optional B-rep geometry, STEP, tessellation | MIT or Apache-2.0 |
| [base64 0.22.1](https://crates.io/crates/base64/0.22.1) | Optional decoding of binary STL assets stored as text | MIT or Apache-2.0 |
| tempfile | Rust tests only | MIT or Apache-2.0 |
| earcutr | STL cap triangulation | ISC |
| serde | Serialization | MIT or Apache-2.0 |
| serde_json | Reports and quoted strings | MIT or Apache-2.0 |

Release archives include ACL's `LICENSE` at the root, SpringRep's licenses in `vendor/springrep/`, font terms in `docs/notices/` and Cargo dependency licenses in `notices/`. Before a public release, verify the fixture rights and notices for the exact distribution, including the Unicode data license in unicode-ident.

The full compiler builds the pinned [SpringRep sources and local patches](../vendor/springrep/UPSTREAM.md) from the checkout. The kernel keeps its upstream licenses. Open Cascade runs only in separate verification tools. [PartUp](https://github.com/pzfreo/partup) can be run externally for comparison. Its code, IR and assets are absent from the current ACL source tree and distribution. Historical previews used it as a dependency.

The polygonal ASCII lettering in the full build derives from DejaVu Sans and DejaVu Sans Bold. [Font terms](notices/dejavu.txt) accompany the data. To regenerate both subsets use `cargo xtask font /path/to/ttf` with the two source fonts distributed with Matplotlib 3.11.2. The generator uses the Rust crate `ttf-parser`. Pass `--out DIR` to compare the results without replacing the committed outlines.

The preview API uses `Model.solid.drilled_holes() -> Option<usize>` because a general solid has no reliable drill count. The prior `hole_count()` method is specific to prism stock.

The manifests store source links, revisions and byte hashes. The public comparison designs stay outside the checkout. The kernel includes its own upstream unit-test fixtures and notices. Public access to a design does not grant a license to redistribute it. The sample comparisons use independent measurement of published geometry. Construction assumptions are documented per feature.
