# Private development and provenance

The repository is private. Cargo publication is disabled with `publish = false`. The proposed license for Ardor's code is [MIT](https://opensource.org/license/mit). This proposal does not grant redistribution rights.

The ACL implementation includes document and project handling, compatibility translations and the original stock exporter. General geometry and Partdown evaluation use independent upstream work. The V2 drilling jig example comes from Ardor's `artifact-service/cad/examples/plate.part.txt` at `3ee8c37ebafe00620704bbc51d786567aca9117f`. The ACL and V3 jigs adapt it for comparison. The repository excludes service code, cloud integrations, production data and compiled binaries.

## Dependencies

| Direct crate | Role | License |
| --- | --- | --- |
| [PartUp and its IR](https://github.com/pzfreo/partup/tree/0d8466183a38f47b843cf4bdbf0cc2756500c130) | Mechanical feature evaluation and assemblies | [Apache-2.0](notices/partup.txt) with [font terms](notices/dejavu.txt) |
| [SpringRep](https://github.com/pzfreo/springrep/tree/881daa98831782943fcf8279313907371008f9ce) | Solid geometry, STEP, tessellation | MIT or Apache-2.0 |
| tempfile | Per-project temporary directory | MIT or Apache-2.0 |
| earcutr | STL cap triangulation | ISC |
| serde | Serialization | MIT or Apache-2.0 |
| serde_json | Reports and quoted strings | MIT or Apache-2.0 |

Before a public release, confirm the copyright holder and fixture rights, add the agreed license and Cargo metadata, and collect required dependency notices for the exact distribution. Check transitive dependencies from the pinned lockfile, including the Unicode data license in unicode-ident. Keep repository visibility and registry publication as separate release decisions.


Cargo applies patches from the workspace root. Consumers integrating this private crate into a different workspace should copy the SpringRep patch in Cargo.toml into the consuming root and keep Cargo.lock pinned. The preview API uses `Model.solid.drilled_holes() -> Option<usize>` because a general solid has no reliable drill count. The prior `hole_count()` method is specific to prism stock.

The manifests store source links, revisions and byte hashes. No external designs, mesh files or third-party STEP files are distributed here. Public access to a design does not grant a license to redistribute it. The sample comparisons use independent measurement of published geometry. Construction assumptions are documented per feature.
