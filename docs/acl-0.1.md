# ACL CLI reference

Keep the language header `acl 1`. Pin the compiler version for repeatable work. See the [agent walkthrough](guide.md#fix-a-clearance-failure) for an example with a measured gap and an offline preview.

## Documents and modules

Each file has one document. Use `acl 1 module mechanics part`, `acl 1 module mechanics assembly` or `acl 1 module electronics board` followed by a quoted title and a braced body. The mechanical module is the default. See the [language reference](language.md), [electronic board rules](electronics.md) and [Partdown coverage](compatibility.md).

Modules are linked at build time. [Feature combinations](modules.md) determine which design kinds can be compiled. Use `acl modules --json` before choosing a workflow. A full build supports parts, assemblies, boards and the board-to-enclosure interface. A design cannot install a module or execute code.

- Import sibling sources by name. If `x.part` or `x.asm` is missing, the loader also looks for `x.part.txt` or `x.asm.txt`. Keep siblings together. Use a file for an assembly or a design with imports.
- Override one or more declared parameters with `--set NAME=VALUE` for a single invocation. Use numeric values in the parameter's native unit, including mm for lengths and degrees for angles. Use `--pose NAME` to check a named assembly pose.
- For a board, `check` evaluates the circuit and layout. Mechanical import and STEP/STL use a simplified fit envelope. Check both the product and any access gauges at the same settings.

## CLI contract

Run `acl --version --json` and `acl modules --json` to identify the installed compiler and its capabilities. Use `acl --help --json` for commands and `acl schema mechanics --json` for operation signatures.

Use `check`, `info`, `sweep`, `preview` or `build` with a source path. Both `preview` and `build` require `-o PATH`. Choose a fresh path or use `--force` to replace a generated file you own. Preview writes a PNG of the selected pose and skips motion sweeps. Build runs the declared checks and exports STEP or STL for mechanical designs. Boards also support JSON and KiCad PCB.

With `--json`, a successful invocation of these commands exits 0 and prints one object with `ok: true` on stdout. Failure exits 1 and writes `ok: false` and an `error` object on stderr. Ignore additional fields. Use machine codes for decisions. Text messages can change.

| Result | Fields to inspect |
| --- | --- |
| Inspection or export | `module`, `title`, `dialect`, `parameters` and `output` for export |
| Solid | `solids`, `size_mm`, `volume_mm3`, `details.checks`, `details.diagnostics` and `details.pose` |
| Board inspection or 2D export | `board` with components, nets and layout |
| Source error | `code`, `message`, `file`, one-based `line` and `column`. A document-wide error may point at 1,1. |
| Nested error | `import_chain` lists importers from entry to immediate parent. `file` holds the failing source. An unreadable or missing sibling points to the importing statement. |
| Selection or parameter error | `choices` can contain up to 32 valid names for the current design. |
| Strict rejection | `error.code` is `strict_warnings`. `error.diagnostics` lists all notices. The primary location is one of the highest severity. |
| Sweep | `tested`, `failed` and `trials` at top level on success or under `error` for `sweep_failed`. A failed trial includes its own source error and a `verified_value`. |

`invalid_design` covers general source and geometry errors. More specific codes include `invalid_parameter`, `invalid_selection`, `import_failed`, `check_failed`, `electrical` and `layout`. `command_failed` covers invocation and output errors, which may have no source location. `sweep_limit` rejects more than 512 ranged parameters.

Joint dependencies can refer to later declarations. If `error.check.kind` is `follows`, inspect `error.check.reason` in JSON or the same fields in Rust's `Diagnostic::check`.

- `missing_leader` points to the declaration of `check.joint`. Correct the unknown name in `check.leader` or declare that joint.
- `cycle` lists each joint's `name`, `file`, `line` and `column` in `check.chain`, following dependencies until the first joint repeats. Remove or redirect one `follows` in that chain.

`sweep` starts at defaults, then tests each distinct non-default endpoint independently. A failed endpoint triggers up to four intermediate probes. The verified point can equal the default. Check combinations and poses explicitly. A successful sweep can include approximations. It proves neither the entire range nor strict acceptance.

## Mechanical notices

Each diagnostic carries `file`, `line`, `column`, `code`, `severity` and `message`. Stdin can have a null warning path. An assembly retains source locations for inherited notices. The original `warnings` list contains distinct message strings for older clients. `--strict` blocks every severity before output.

| Severity | Codes | Review |
| --- | --- | --- |
| `note` | `point_color` | Check presentation. |
| `review` | `arc_projection`, `ellipse_chords`, `spline_chords`, `spline_tangent`, `grid_interpolation`, `sampled_surface`, `trimmed_stroke`, `thread_pilot`, `thread_profile`, `gear_profile`, `spring_pitch`, `bend_defaults`, `chamfer_ends`, `round_ends`, `round_intersection` | Check the approximation or assumed defaults against the drawing. |
| `risk` | `mesh_repair`, `head_overlap`, `line_contact`, `no_material_removed`, `offset_thickness`, `sampled_motion`, `thread_fit` | Inspect the affected geometry, fit or motion independently before relying on the result. |

These levels guide review. They do not quantify physical risk. A clean build only covers modelled constraints. See the [mechanics audit](mechanics-audit.md) for remaining discrepancies.
