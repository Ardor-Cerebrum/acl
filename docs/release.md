# Private development and provenance

The repository is private. Cargo publication is disabled with `publish = false`. The proposed license for Ardor's code is [MIT](https://opensource.org/license/mit). This proposal does not grant redistribution rights.

ACL implements its own grammar, expression evaluator, project loader, feature construction and assembly solver. Its original stock geometry and exporters also remain available. The V2 drilling jig example comes from Ardor's `artifact-service/cad/examples/plate.part.txt` at `3ee8c37ebafe00620704bbc51d786567aca9117f`. The ACL and V3 jigs adapt it for comparison. The repository excludes service code, cloud integrations, production data and compiled binaries.

## Build a private alpha archive

Use a native macOS arm64 or Linux x86_64 host with Rust, Python 3 and unzip. From a clean checkout run `cargo build --release --locked`, then `python3 tools/package.py`. The archive in `target/dist` contains the compiler, examples, documentation, agent skill, installer and notices. The packager installs in a temporary home and runs the skill commands against the extracted examples. CI repeats this on Linux and tests the four feature combinations. See the [0.1 contract](acl-0.1.md).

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

Before a public release, confirm the copyright holder and fixture rights, add the agreed license and Cargo metadata, and collect required dependency notices for the exact distribution. Check transitive dependencies from the pinned lockfile, including the Unicode data license in unicode-ident. Keep repository visibility and registry publication as separate release decisions.

The full compiler builds the pinned [SpringRep sources and local patches](../vendor/springrep/UPSTREAM.md) from the checkout. The kernel keeps its upstream licenses. Open Cascade runs only in separate verification tools. [PartUp](https://github.com/pzfreo/partup) can be run externally for comparison. Its code, IR and assets are absent from the current ACL source tree and distribution. Historical previews used it as a dependency.

The polygonal ASCII lettering in the full build derives from DejaVu Sans and DejaVu Sans Bold. [Font terms](notices/dejavu.txt) accompany the data. To regenerate both subsets run `python3 tools/font.py /path/to/matplotlib/mpl-data/fonts/ttf` using the fonts distributed with Matplotlib 3.11.2 and fontTools 4.69.1. This step is optional.

The preview API uses `Model.solid.drilled_holes() -> Option<usize>` because a general solid has no reliable drill count. The prior `hole_count()` method is specific to prism stock.

The manifests store source links, revisions and byte hashes. The public comparison designs stay outside the checkout. The kernel includes its own upstream unit-test fixtures and notices. Public access to a design does not grant a license to redistribute it. The sample comparisons use independent measurement of published geometry. Construction assumptions are documented per feature.
