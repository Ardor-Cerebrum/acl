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

Use `acl modules --json` to discover the linked design kinds. The minimal stock build only supports centred rectangular extrusions and through holes.
