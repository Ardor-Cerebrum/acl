use super::*;
use std::fmt::Write;

fn layer(side: Layer) -> &'static str {
    match side {
        Layer::Top => "F.Cu",
        Layer::Bottom => "B.Cu",
    }
}
fn xy([x, y]: Point) -> String {
    // KiCad uses a downward Y axis. Keep local pad offsets relative to the footprint.
    format!("{x:.6} {:.6}", -y)
}
fn board_xy([x, y]: Point) -> String {
    xy([100. + x, y - 100.])
}

impl Board {
    /// Emit a two-copper-layer KiCad board with embedded footprints.
    pub fn kicad(&self) -> String {
        let mut s = format!(
            r#"(kicad_pcb (version 20221018) (generator acl)
  (general (thickness {:.6}))
  (paper "A4")
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal)
    (34 "B.Paste" user "b.paste") (35 "F.Paste" user "f.paste")
    (36 "B.SilkS" user "b.silkscreen") (37 "F.SilkS" user "f.silkscreen")
    (38 "B.Mask" user "b.mask") (39 "F.Mask" user "f.mask")
    (44 "Edge.Cuts" user))
  (setup (pad_to_mask_clearance 0))
  (net 0 "")
"#,
            self.outline.thickness_mm
        );
        let mut assigned = BTreeMap::new();
        for (i, (name, n)) in self.nets.iter().enumerate() {
            let spec = format!("(net {} \"{}\")", i + 1, name);
            writeln!(s, "  {spec}").unwrap();
            for p in &n.pins {
                assigned.insert(p, spec.clone());
            }
        }
        for (id, c) in &self.components {
            writeln!(s,r#"  (footprint "ACL:{id}" (layer "F.Cu") (at {})
    (fp_text reference "{id}" (at 0 0) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
    (fp_text value {} (at 0 1.5) (layer "F.SilkS") hide (effects (font (size 1 1) (thickness 0.15))))"#,
                board_xy(c.center_mm),serde_json::to_string(&c.value).unwrap()).unwrap();
            for (k, p) in &c.pins {
                let (style, end) = if let Some(drill) = p.drill_mm {
                    (
                        "thru_hole",
                        format!(r#"(drill {drill:.6}) (layers "*.Cu" "*.Mask")"#),
                    )
                } else {
                    ("smd", r#"(layers "F.Cu" "F.Paste" "F.Mask")"#.to_owned())
                };
                let d = p.diameter_mm;
                let net = assigned
                    .get(&format!("{id}.{k}"))
                    .map_or("", String::as_str);
                writeln!(
                    s,
                    r#"    (pad "{}" {style} circle (at {}) (size {d:.6} {d:.6}) {end} {net})"#,
                    p.number,
                    xy(p.offset_mm)
                )
                .unwrap();
            }
            s.push_str("  )\n");
        }
        for (i, h) in self.holes.iter().enumerate() {
            let d = h.drill_mm;
            writeln!(s,r#"  (footprint "ACL:Mount" (layer "F.Cu") (at {})
    (attr exclude_from_pos_files exclude_from_bom)
    (fp_text reference "MH{}" (at 0 0) (layer "F.SilkS") hide (effects (font (size 1 1) (thickness 0.15))))
    (pad "" np_thru_hole circle (at 0 0) (size {d:.6} {d:.6}) (drill {d:.6}) (layers "*.Cu" "*.Mask")))"#,board_xy(h.center_mm),i+1).unwrap();
        }
        let [w, h] = self.outline.size_mm;
        writeln!(
            s,
            r#"  (gr_rect (start {}) (end {}) (layer "Edge.Cuts") (width 0.05) (fill none))"#,
            board_xy([-w / 2., h / 2.]),
            board_xy([w / 2., -h / 2.])
        )
        .unwrap();
        for (i, n) in self.nets.values().enumerate() {
            for pair in n.points_mm.windows(2) {
                writeln!(
                    s,
                    r#"  (segment (start {}) (end {}) (width {:.6}) (layer "{}") (net {}))"#,
                    board_xy(pair[0]),
                    board_xy(pair[1]),
                    n.width_mm,
                    layer(n.layer),
                    i + 1
                )
                .unwrap();
            }
        }
        s.push_str(")\n");
        s
    }

    /// A fit model with mounting holes, component envelopes and named port dimensions.
    /// Only numbers and validated identifiers enter the generated mechanical syntax.
    #[cfg(feature = "brep")]
    pub(crate) fn envelope(&self) -> String {
        let [w, h] = self.outline.size_mm;
        let t = self.outline.thickness_mm;
        let mut s = format!(
            r#"acl 1 module mechanics part "Board envelope" {{
  let width = {w:.6} mm
  let height = {h:.6} mm
  let thickness = {t:.6} mm
  sketch outline on xy {{ shape = rect(width, height) }}
  substrate = extrude(outline, thickness)
  frame mount = place(origin:[0,0,0], z:[0,0,1])
"#
        );
        for (i, hole) in self.holes.iter().enumerate() {
            let [x, y] = hole.center_mm;
            writeln!(
                s,
                "  mount{i} = hole(substrate.top, at:[{x:.6},{y:.6}], d:{:.6} mm)",
                hole.drill_mm
            )
            .unwrap();
        }
        for (i, (name, c)) in self.components.iter().enumerate() {
            let [x, y] = c.center_mm;
            let [w, h, d] = c.size_mm;
            writeln!(s,"  sketch pkg{i} on xy(thickness) {{ shape = rect({w:.6} mm,{h:.6} mm,center:[{x:.6},{y:.6}]) }}\n  body{i} = extrude(pkg{i}, {d:.6} mm)").unwrap();
            for (port, v) in &c.ports {
                let [dx, dy, dz] = v.offset_mm;
                let [width, height] = v.size_mm;
                for (field, length) in [
                    ("x", x + dx),
                    ("y", y + dy),
                    ("z", t + dz),
                    ("width", width),
                    ("height", height),
                ] {
                    writeln!(s, "  let {name}_{port}_{field} = {length:.6} mm").unwrap();
                }
            }
        }
        s.push_str("}\n");
        s
    }

    #[cfg(feature = "brep")]
    pub fn mechanical_model(&self) -> Result<crate::Model> {
        crate::compile(&self.envelope(), &crate::Overrides::new())
    }
}
