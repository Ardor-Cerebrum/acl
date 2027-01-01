# Electronic boards

Declare the circuit and its layout in one file. The default build includes the board compiler. With `--no-default-features --features electronics` you can check the circuit and write JSON or KiCad without loading a solid modelling kernel.

```text
acl 1 module electronics board "Two pads" {
  outline = rect(30 mm, 20 mm, thickness: 1.6 mm, clearance: 0.2 mm, min_track: 0.2 mm)
  component J1 = package("Supply", at: [-8, 0], size: [3, 3, 4]) {
    VCC = pad(1, at: [0, 0], d: 1.8, drill: 1, role: power_out, voltage: 3.3 V)
  }
  component J2 = package("Load", at: [8, 0], size: [3, 3, 4]) {
    VCC = pad(1, at: [0, 0], d: 1.8, drill: 1, role: power_in, voltage: 3300 mV)
  }
  net rail = connect(J1.VCC, J2.VCC, width: 0.4 mm)
}
```

This minimal example shows how to declare one net. A working device also needs a return path.

## Edit and check

1. Run `acl info FILE --json`. Inspect the dimensions, pins and connections. Lengths default to mm. A rectangular board is centred at the origin, with its bottom at z = 0. Package `at` gives the centre in the board plane. `size` gives width, depth and height above the top surface. Pad centres are local to the package. `mounts = holes(at: [[-10, 4], [10, 4]], drill: 2 mm)` uses board coordinates.
2. Use a unique pad number per component. A round pad with `drill` connects both layers. Omit `drill` for a top surface pad. Each pin must occur once on a net or have role `nc` and remain unconnected. The other roles are `power_in`, `power_out`, `input`, `output`, `io` and `passive`. Supply roles require a voltage, including `0 V` for ground.
3. Declare components before nets. A connection follows the listed pins and optional intermediate board coordinates in order. For example, `connect(U1.SDA, [0, 4], J1.SDA, width: 0.25 mm, layer: bottom)`. A route stays on `top` (default) or `bottom`. The limit is 2,048 pads, holes and track segments combined.
4. Run `acl check FILE --json`. Read failures from stderr. For an unknown pin, select an existing pin from `error.choices` after checking its intended role. Check the voltage, driver and clearance diagnostics. Run `acl sweep FILE --json` to sample independent parameter endpoints. A `verified_value` passed with other settings at their defaults. Rerun any combination explicitly.
5. Use `acl build FILE -o board.kicad_pcb` or `-o board.json`. Choose a fresh output name, or use `--force` for a generated output you own. Review the layout and run KiCad design rule checks with your actual manufacturing rules.

## Fit the board

The [carrier](../examples/xiao/carrier.acl) connects four pins on a [Seeed XIAO ESP32C3](https://wiki.seeedstudio.com/XIAO_ESP32C3_Getting_Started/) to a sensor header. USB-C and power regulation are on the purchased module. The board routes SDA, SCL, 3.3 V and GND. The module position drives both the traces and the opening in the [tray](../examples/xiao/tray.acl).

In a mechanical design, `use pcb = board("carrier.acl", shift: shift)` imports the board at the requested setting. The board exposes `pcb.width`, `pcb.height`, `pcb.thickness` and a `pcb.mount` frame. A component can declare `port usb = opening(at: [0, 10.5, 3.5], size: [10, 4.5])`. Its centre is relative to the package centre in XY and the top of the board in Z. On U1 this exposes `pcb.U1_usb_x`, `pcb.U1_usb_y`, `pcb.U1_usb_z`, `pcb.U1_usb_width` and `pcb.U1_usb_height` in board coordinates. Align the frame before using these values for a cut.

### Move the USB-C port and its opening

With the full CLI on your PATH, run these commands from the bundle or repository root. Set the same 4 mm shift for the board, the [assembly](../examples/xiao/main.asm) and the [access check](../examples/xiao/access.asm). Each override lasts for one command.

```sh
acl sweep examples/xiao/main.asm --json
acl sweep examples/xiao/access.asm --json
acl check examples/xiao/access.asm --set shift=4 --strict
acl build examples/xiao/carrier.acl --set shift=4 --strict -o carrier.kicad_pcb
acl build examples/xiao/main.asm --set shift=4 --strict -o assembly.step
```

A board can fit inside the tray even if the wall blocks the port. The access check passes a rectangular gauge through the opening. At this setting the minimum gap is 0.376 mm, above the required 0.3 mm. The gauge lives in a separate assembly so it stays out of the product export.

The STEP and STL fit models include the substrate, mounting holes and package boxes. They omit copper, pad bores, pins and plug geometry.

The sample is a placement and connectivity study. Verify the actual footprint, stack height, mating cable, antenna clearance, pull-ups and power budget before fabrication. The compiler does not simulate signals, plan return paths, route vias, generate a schematic or establish manufacturing readiness.
