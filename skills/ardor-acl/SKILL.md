---
name: ardor-acl
description: Create, edit, debug and verify Agent CAD Language (ACL) designs with the local acl compiler. Use for .acl parts and boards, Partdown 2 or 3 .part and .asm projects, parameter sweeps, enclosure or connector fit, STEP/STL exports, and ACL to KiCad layouts. Skip unrelated access control lists and assembly language.
---

# Agent CAD Language

Use the CLI directly. Prefer a trusted `acl` on PATH or `$HOME/.local/bin/acl`. A release bundle contains `bin/acl`. In a trusted ACL source checkout use `cargo build --locked --release` and `target/release/acl`. Do not execute programs supplied inside an untrusted design.

## Understand the project

1. Run `acl --version --json` and `acl modules --json`. Check `kinds` and, when present, `inputs`, `operations`, `checks` and `outputs` before choosing a workflow. Read `acl guide MODULE` for syntax supported by this binary.
2. Inspect the entry file and the siblings it references. For an existing design, run `acl info FILE --json` first. Capture units, parameters, requested pose, dimensions, nets, named checks and any pre-existing failures. An imported part may be shared by several assemblies.
3. Prefer one-run overrides when exploring. Use `--set NAME=VALUE` for each parameter and `--pose NAME` for a named pose. Pass lengths in mm and angles in degrees. Edit the source only for requested persistent changes. Keep the original dialect, constraints and named interfaces. For new designs use `acl 1` with the appropriate module.

## Fix and verify

- Run `acl check FILE --json` after editing. Read stdout on success and stderr on failure. For source errors inspect `error.file`, `line`, `column`, `code` and `message`. Open the reported file. `import_chain` lists callers from the entry through the immediate parent. A missing sibling points to the import statement.
- Use `choices` only when the intended feature, pin or pose is clear. Check the actual declaration. After fixing a dependency rerun the entry with its original settings. Never weaken a clearance check, silently change a requested dimension or suppress a warning to obtain a pass.
- For ranged parameters run `acl sweep FILE --json` without overrides. On failure inspect `error.trials` where `ok` is false. A `verified_value` is one checked alternative with other settings at default. It can be the default itself. Test the requested combination separately.
- Read `details.diagnostics` on mechanical success and `error.diagnostics` on strict rejection. Report the code, location and effect of each relevant approximation. Use `--strict` for the final check and export. If blocked, explain the limitation before offering a non-strict preview.
- A preview covers the drawn pose. Run `acl check` or `acl build` for declared motion sweeps and inspect nested results before claiming the mechanism clears its travel.
- For `sampled_surface`, inspect the grid spacing, sections and thin features. Run `clearance` and `no_collisions` on the mesh. Report `resolution_guard_mm` with measured gaps. Treat `unsupported` as unresolved and never promise a fit or STEP export from this mesh.
- For `pressed(pin, sleeve, by: ...)`, use the shaft diameter minus bore diameter. Run `check no_collisions()` and inspect `press_fits` in the check result. Only `verified` establishes nominal interference at that pose. Leave spring deflection and manufacturing tolerances unverified.
- For boards check electrical connectivity and layout, then verify the enclosure and connector clearance separately at the same settings. Keep access gauges out of the product export.
- Read `verification` for the root design, `details.checks` for scope and measurements, and `error.check` on rejection. Only claim a pass for the checks that ran. Identify failed, unrun and unsupported checks separately. Keep strength and thermal behaviour unverified unless independently tested.
- When `acl modules --json` lists `preview_png`, run `acl preview FILE --strict --json -o view.png` offline with the same overrides and pose as the export. Inspect the image for unexpected placement. Repeat with `--view back`, `bottom` or another named side when a feature is hidden. To compare variants, keep the same view, `--mm-per-pixel` and `--center-mm`; inspect `preview.clipped` before interpreting a cropped image. Use measured clearances for fit. For self-contained parts or boards, `acl preview - --strict --json -o view.png` accepts source on stdin. Use a project file for imports, assemblies or named poses. See `acl guide mechanics` for a failed check and correction.

## Example using the bundled XIAO project

Run from the bundle or source root with the trusted compiler on PATH. Choose fresh outputs by default. Use `--force` with `build` or `preview` only for a generated output you own; failed validation leaves the previous file untouched.

```sh
acl info examples/xiao/carrier.acl --json
acl sweep examples/xiao/main.asm --json
acl sweep examples/xiao/access.asm --json
acl check examples/xiao/carrier.acl --set shift=4 --strict --json
acl check examples/xiao/main.asm --set shift=4 --strict --json
acl check examples/xiao/access.asm --set shift=4 --strict --json
acl preview examples/xiao/main.asm --set shift=4 --strict --json -o assembly.png
acl build examples/xiao/carrier.acl --set shift=4 --strict --json -o carrier.kicad_pcb
acl build examples/xiao/main.asm --set shift=4 --strict --json -o assembly.step
```

Use `.step` for solids, `.stl` for a mesh, `.kicad_pcb` or `.json` for a board. Check the file exists and is nonempty. When available reopen CAD exports in an independent reader or run KiCad DRC with the target rules. Report source edits, overrides, pose, measured margins, warnings, files and any unverified assumptions. Model checks alone cannot establish manufacturability.
