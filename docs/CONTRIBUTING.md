# Contributing to ACL

Small reproductions, fixes and clearer examples are welcome. For a language change, start with an [issue](https://github.com/Ardor-Cerebrum/acl/issues) showing the model you want to write and the result you expect. For security concerns, follow the [security policy](SECURITY.md).

## Reproduce a problem

Include the command, `acl --version`, OS and architecture. [CI builds](release.md#identify-a-build) include the commit in the version. For a local build, include `git rev-parse --short HEAD`. Keep the entry file and any imports needed to reproduce the problem. Only share models you have permission to publish.

For a geometry bug, give a measurement and units. For example, with `pitch=24` the [jig](../examples/jig.acl) should be 38 mm long. A successful export alone cannot establish the size.

## Check a change

Use stable Rust with rustfmt and Clippy. Run commands from the repository root. This example compares the three jig formats at their defaults, then checks the shorter ACL jig.

```sh
cargo test --locked --release --test compiler three_headers_produce_the_same_solid
cargo run --locked --release -- info examples/jig.acl --set pitch=24 --json
```

For Rust changes, run the following checks locally.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release
```

For ACL 1 syntax changes, update the [grammar](acl.ebnf) and the [language reference](language.md#syntax-and-dimensions) together. `cargo test --locked --release --lib acl_grammar` checks the grammar and compiler on ACL examples and malformed inputs.

CI also tests each [feature combination](modules.md) and [packages the CLI](release.md). To reproduce an isolated build, add `--no-default-features --features brep` or `--no-default-features --features electronics` to the test command.

For the [browser worker](browser.md), run the Chrome comparison with the default features. It reads the native reference from the same example files on each run.

For export changes, run `cargo build --release --locked` and `cargo xtask verify examples`. The [external comparisons](compatibility.md#reproduce-the-comparisons) are optional. See [known warnings](mechanics-audit.md) when interpreting results.

## Review a pull request

Read the relevant [module guidelines](modules.md) and review the full diff against the target branch. Check that the change solves the reported problem and follows the conventions in nearby code.

- Reuse existing helpers. Remove duplication, dead code, temporary logging and generated exports. Keep unrelated refactoring separate.
- Extend the closest existing test first. Add a new test only for a behavior or regression the suite would otherwise miss. Remove obsolete or redundant tests while preserving coverage for supported dialects.
- Run [`/simplify`](https://code.claude.com/docs/en/commands) in Claude Code before requesting review and after each round of code changes. Check that its edits preserve behavior. See [Anthropic’s code simplifier guidelines](https://github.com/anthropics/claude-plugins-official/blob/main/plugins/code-simplifier/agents/code-simplifier.md).
- Then rerun the [relevant checks](#check-a-change). For CAD changes, check a concrete result on a representative model, such as a dimension, pose or diagnostic.

## Submit a pull request

Work on a branch in your fork and target `main`. Explain what changes for a user and how you verified it. For new fixtures, record the source and redistribution terms.

Use `feat:` for new capabilities and `fix:` for corrections. Mark an incompatible change with `!` before the colon, as in `feat(cli)!:`. The [release preview](release.md#prepare-a-release) uses these hints.

Keep comments specific to the work and respectful. Maintainers merge through pull requests after the checks pass and review threads are resolved. Contributions to ACL use the [MIT license](../LICENSE). Third-party files keep their own terms.
