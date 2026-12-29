# Private development and provenance

The repository is private. Cargo publication is disabled with `publish = false`. The proposed license for Ardor's code is [MIT](https://opensource.org/license/mit). This proposal does not grant redistribution rights.

The compiler and exporters were written in Rust for this project. The V2 drilling jig example comes from Ardor's `artifact-service/cad/examples/plate.part.txt` at `3ee8c37ebafe00620704bbc51d786567aca9117f`. The ACL and V3 jigs adapt it for comparison. The repository excludes service code, cloud integrations, production data and compiled binaries.

## Dependencies

| Direct crate | Role | License |
| --- | --- | --- |
| earcutr | STL cap triangulation | ISC |
| serde | Serialization | MIT or Apache-2.0 |
| serde_json | Reports and quoted strings | MIT or Apache-2.0 |

Before a public release, confirm the copyright holder and fixture rights, add the agreed license and Cargo metadata, and collect required dependency notices for the exact distribution. Check transitive dependencies from the pinned lockfile, including the Unicode data license in unicode-ident. Keep repository visibility and registry publication as separate release decisions.
