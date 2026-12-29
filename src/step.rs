//! AP214 advanced B-rep for a prism. Every edge is shared by exactly two
//! faces. Circular walls use two half cylinders to avoid closed seam edges.
use crate::geometry::{Edge, Solid};
use std::fmt::Write;

type Id = usize;
struct Step {
    text: String,
    next: Id,
}

fn refs(ids: &[Id]) -> String {
    ids.iter()
        .map(|n| format!("#{n}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn xyz(p: [f64; 3]) -> String {
    p.map(|n| format!("{n:.15E}")).join(",")
}

fn sense(positive: bool) -> &'static str {
    if positive { ".T." } else { ".F." }
}

const UP: [f64; 3] = [0., 0., 1.];
const X: [f64; 3] = [1., 0., 0.];

impl Step {
    fn add(&mut self, record: String) -> Id {
        self.next += 1;
        writeln!(self.text, "#{}={record};", self.next).unwrap();
        self.next
    }

    fn point(&mut self, p: [f64; 3]) -> Id {
        self.add(format!("CARTESIAN_POINT('',({}))", xyz(p)))
    }

    fn direction(&mut self, p: [f64; 3]) -> Id {
        self.add(format!("DIRECTION('',({}))", xyz(p)))
    }

    fn axis(&mut self, origin: [f64; 3], normal: [f64; 3], reference: [f64; 3]) -> Id {
        let p = self.point(origin);
        let n = self.direction(normal);
        let x = self.direction(reference);
        self.add(format!("AXIS2_PLACEMENT_3D('',#{p},#{n},#{x})"))
    }

    fn line(&mut self, origin: Id, direction: [f64; 3]) -> Id {
        let d = self.direction(direction);
        let vector = self.add(format!("VECTOR('',#{d},1.)"));
        self.add(format!("LINE('',#{origin},#{vector})"))
    }

    fn edge(&mut self, a: Id, b: Id, curve: Id) -> Id {
        self.add(format!("EDGE_CURVE('',#{a},#{b},#{curve},.T.)"))
    }

    fn bound(&mut self, edges: &[(Id, bool)], outer: bool, reverse: bool) -> Id {
        let mut ids = Vec::new();
        for &(edge, forward) in edges {
            ids.push(self.add(format!(
                "ORIENTED_EDGE('',*,*,#{edge},{})",
                sense(forward != reverse)
            )));
        }
        if reverse {
            ids.reverse();
        }
        let path = self.add(format!("EDGE_LOOP('',({}))", refs(&ids)));
        let entity = if outer {
            "FACE_OUTER_BOUND"
        } else {
            "FACE_BOUND"
        };
        self.add(format!("{entity}('',#{path},.T.)"))
    }

    fn face(&mut self, bounds: &[Id], surface: Id, forward: bool) -> Id {
        self.add(format!(
            "ADVANCED_FACE('',({}),#{surface},{})",
            refs(bounds),
            sense(forward)
        ))
    }

    fn wall(
        &mut self,
        edges: &[Edge],
        z: [f64; 2],
        outer: bool,
        caps: &mut [Vec<Id>; 2],
        faces: &mut Vec<Id>,
    ) {
        let mut points = Vec::new();
        let mut vertices = Vec::new();
        let mut vertical = Vec::new();
        for e in edges {
            let [x, y] = e.start;
            let p = z.map(|h| self.point([x, y, h]));
            let v = p.map(|id| self.add(format!("VERTEX_POINT('',#{id})")));
            let up = self.line(p[0], UP);
            vertical.push(self.edge(v[0], v[1], up));
            points.push(p);
            vertices.push(v);
        }
        let mut rims = [Vec::new(), Vec::new()];
        for (i, e) in edges.iter().enumerate() {
            let j = (i + 1) % edges.len();
            let [x, y] = e.start;
            let (curves, surface) = if let Some([cx, cy]) = e.center {
                let r = (x - cx).hypot(y - cy);
                let axes = z.map(|h| self.axis([cx, cy, h], UP, [(x - cx) / r, (y - cy) / r, 0.]));
                let circles = axes.map(|a| self.add(format!("CIRCLE('',#{a},{r:.15E})")));
                let cylinder = self.add(format!("CYLINDRICAL_SURFACE('',#{},{r:.15E})", axes[0]));
                (circles, cylinder)
            } else {
                let [dx, dy] = [edges[j].start[0] - x, edges[j].start[1] - y];
                let len = dx.hypot(dy);
                let along = [dx / len, dy / len, 0.];
                let axis = self.axis([x, y, z[0]], [along[1], -along[0], 0.], along);
                let plane = self.add(format!("PLANE('',#{axis})"));
                (points[i].map(|p| self.line(p, along)), plane)
            };
            let [low, high] = [0, 1].map(|k| {
                let id = self.edge(vertices[i][k], vertices[j][k], curves[k]);
                rims[k].push((id, true));
                id
            });
            let path = [
                (low, true),
                (vertical[j], true),
                (high, false),
                (vertical[i], false),
            ];
            let border = self.bound(&path, true, !outer);
            faces.push(self.face(&[border], surface, outer));
        }
        caps[0].push(self.bound(&rims[0], outer, outer));
        caps[1].push(self.bound(&rims[1], outer, !outer));
    }

    fn body(&mut self, solid: &Solid) -> Id {
        let mut caps = [Vec::new(), Vec::new()];
        let mut faces = Vec::new();
        for (i, contour) in solid.contours().iter().enumerate() {
            self.wall(contour, solid.z, i == 0, &mut caps, &mut faces);
        }
        for (i, bounds) in caps.iter().enumerate() {
            let axis = self.axis([0., 0., solid.z[i]], UP, X);
            let plane = self.add(format!("PLANE('',#{axis})"));
            faces.push(self.face(bounds, plane, i == 1));
        }
        let shell = self.add(format!("CLOSED_SHELL('',({}))", refs(&faces)));
        self.add(format!("MANIFOLD_SOLID_BREP('',#{shell})"))
    }
}

pub(crate) fn encode(title: &str, solid: &Solid) -> String {
    // Keep output reproducible. User-controlled strings are encoded as STEP text.
    const HEADER: &str = "ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('Ardor CAD Language'),'2;1');
FILE_NAME('part.step','1970-01-01T00:00:00',(''),(''),'ACL','ACL','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));
ENDSEC;
DATA;
";
    let mut s = Step {
        text: HEADER.to_owned(),
        next: 0,
    };
    let name = if title.is_empty() {
        "Part".to_owned()
    } else {
        let hex: String = title.encode_utf16().map(|n| format!("{n:04X}")).collect();
        format!("\\X2\\{hex}\\X0\\")
    };
    let app = s.add("APPLICATION_CONTEXT('automotive design')".into());
    s.add(format!(
        "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{app})"
    ));
    let pc = s.add(format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
    let product = s.add(format!("PRODUCT('1','{name}','',(#{pc}))"));
    let formation = s.add(format!("PRODUCT_DEFINITION_FORMATION('','',#{product})"));
    let dc = s.add(format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"
    ));
    let def = s.add(format!(
        "PRODUCT_DEFINITION('design','',#{formation},#{dc})"
    ));
    let shape = s.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{def})"));
    let mm = s.add("(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.))".into());
    let rad = s.add("(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.))".into());
    let sr = s.add("(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT())".into());
    let precision = s.add(format!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-7),#{mm},'distance_accuracy_value','')"
    ));
    let ctx = s.add(format!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3) \
         GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{precision})) \
         GLOBAL_UNIT_ASSIGNED_CONTEXT((#{mm},#{rad},#{sr})) \
         REPRESENTATION_CONTEXT('','3D'))"
    ));
    let origin = s.axis([0.; 3], UP, X);
    let body = s.body(solid);
    let rep = s.add(format!(
        "ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{origin},#{body}),#{ctx})"
    ));
    s.add(format!("SHAPE_DEFINITION_REPRESENTATION(#{shape},#{rep})"));
    s.text.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    s.text
}
