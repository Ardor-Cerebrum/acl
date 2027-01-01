# Mechanical designs

Read the current source and inspect it with `acl info FILE --json`. Keep named features, frames and checks intact when changing sizes. Use millimetres for lengths and degrees for angles. Use a local sibling file for an imported part.

```text
acl 1 module mechanics part "Plate" {
  param width = 30 mm in 25..45 mm
  sketch plan on xy { outline = rect(width, 20 mm) }
  body = extrude(plan, 4 mm)
  rim = fillet(edges(body.top, body.sides), 1 mm)
}
```

1. Try one setting with `acl check FILE --set width=40 --json`. Inspect stderr and the exit status. Use `error.choices` when present. A failed check never establishes a usable shape.
2. Run `acl sweep FILE --json` to test each non-default endpoint separately. On failure, `error.trials` contains the failing setting and a verified value. This is a sampled point, not a proven limit. No settings are written to the input.
3. Recheck the chosen design with `acl info FILE --strict --json`. Review its dimensions, named checks and warnings. Build a new file with `acl build FILE -o OUT.step` or `-o OUT.stl`. Validate the exported model before fabrication.

Use `acl modules --json` to discover the design kinds supported by your compiler.

## Discover command arguments

Run `acl --help` for the command list or `acl preview --help` (also `-h`) for command-specific arguments, options and examples. Help does not open a project or create an output file.

Agents can request the same descriptions as data:

```sh
acl --help --json
acl preview --help --json
```

Both return `ok: true` and a `help` object on stdout. `help.schema_version` identifies the metadata format (currently `1`). Top-level help includes `usage`, `description`, `options` and `commands`; command help contains a single `command` with the same structure as an entry in `commands`. Read the command's `name`, `description`, `available`, `usage`, `arguments`, `options` and `examples`. Arguments list `name` and options list their accepted `names` and `value_name` (null for switches). Both include a description, requiredness, a textual default where applicable, and explicit choices where known. Options additionally report `repeatable`. Use `acl modules --json` for the installed compiler's modelling capabilities.

## Fix a clearance failure

This walkthrough uses a build with `preview_png` in the mechanics operations. Run from the source or bundle root with that `acl` on PATH. Keep the four [sensor enclosure files](../examples/pcb-fit/) together.

```sh
acl modules --json
acl info examples/pcb-fit/main.acl --json
acl check examples/pcb-fit/main.acl --set lid_height=3.2 --strict --json
```

The last command deliberately fails. Read stderr. At line 13 of `main.acl`, `error.check` reports a measured gap of 0.2 mm against a 0.5 mm minimum. The sensor top sits 3 mm above the base. If the lid can move, try 4 mm while keeping the minimum intact.

```sh
acl check examples/pcb-fit/main.acl --set lid_height=4 --strict --json
acl preview examples/pcb-fit/main.acl --set lid_height=4 --strict --json -o cover.png
acl build examples/pcb-fit/main.acl --set lid_height=4 --strict --json -o cover.step
```

The corrected gap measures 1 mm. The declared collision check passes at this pose. Strength and thermal behaviour remain unverified. These overrides leave the source untouched. For a persistent fix, edit the parameter default in a working copy, then repeat the three commands without `--set` and use fresh output names.

## Read the evidence

- On success, `verification` summarizes the root design. A geometry pass means ACL constructed the model. A board checks electrical connections and layout. Mechanical clearance and collision checks apply only to the declared pairs, poses and sweeps. Read `details.checks` for each statement, its source location, any nested instance, measurements and limits. A child check cannot clear the parent assembly.
- `passed` means the stated check succeeded. `failed` identifies a violated criterion. `not_run` means there is no completed result, for example when a check was omitted or a sweep was inconclusive. `unsupported` means this build cannot evaluate the claim. Missing fields on earlier versions supply no evidence.
- `acl preview` checks the drawn pose, even with `--strict`. It skips motion sweeps, including those in subassemblies. A skipped root sweep keeps `verification.no_collisions` at `not_run` even when a separate static check passes. Use `acl check` or `acl build` to run the declared sweeps.
- Evaluation stops at the first error. For a rejected check, read `error.check` alongside the diagnostic's file, line and column. When two instances share one source, use `error.check.instance` to identify the failing branch before editing the shared definition. Syntax and input errors can occur before a check runs. A warning blocked by `--strict` retains the completed verification summary in `error.verification`.

## Preview a pose

`acl preview FILE -o view.png` uses a CPU renderer. It accepts `--view`, `--mm-per-pixel`, `--center-mm`, `--set`, `--pose`, `--strict`, `--force` and `--json`. It requires a PNG output path. No browser, display server or STEP file is required.

Both `acl build` and `acl preview` refuse an existing output by default. For an output you own, pass `--force` with `-o PATH` to replace an existing regular file only after validation and encoding succeed. The CLI stages a private temporary file in the output directory and renames it atomically where supported. The replacement is a new file, so old ownership, permissions and other metadata are not preserved. It refuses symbolic links, directories and other non-regular targets. A failed validation, encoding or staged write leaves the old output untouched.

For a self-contained mechanical part or board, use `-` in place of FILE:

```sh
acl preview - --view top --strict --json -o jig.png < examples/jig.acl
```

The source must be UTF-8 and no larger than 1 MiB. Diagnostics identify this source as `<stdin>`. The `check`, `info` and `build` commands also accept self-contained source on stdin. Use a project file for assemblies, imports (including STEP/STL assets), named poses and `sweep`; stdin never resolves filesystem imports.

The default 1024 × 768 orthographic view looks from (+1, −1, +1) toward the model with +Z up. The named views are `isometric` (default), `front` (from −Y), `back`, `left` (from −X), `right`, `top` and `bottom`. Views along an axis outline depth steps to reveal pockets and lettering. Steps below about 1/1000 of the drawn size do not show. By default each image fits the projected mesh independently. To compare variants, use a common `--view`, `--mm-per-pixel MM` (positive mm per pixel in the final PNG), and `--center-mm X,Y` (centre in the camera plane, positive right and down, in mm). The default centre is the projected mesh centre. For example:

```sh
acl preview examples/jig.acl --view top --set pitch=30 --mm-per-pixel 0.06 --center-mm 0,0 -o jig-30.png
acl preview examples/jig.acl --view top --set pitch=24 --mm-per-pixel 0.06 --center-mm 0,0 -o jig-24.png
```

The 44 mm and 38 mm parts now differ by about 100 pixels in width. The JSON `preview` field records camera, units, pose (`null` at rest), actual `mm_per_pixel`, `center_mm` and `viewport_bounds_mm` (the two axes' `[min,max]` intervals). A viewport may crop the model; `clipped` is true if its projected bounds extend beyond the viewport. A completely invisible model returns an error. Repeat a view with the same binary, files and settings. Triangulation can vary across targets; use model measurements to verify dimensions precisely. Board previews show the fit envelope. Unspecified colours come from a display palette.
