//! Standalone reader. No ACL parser or SpringRep code is linked into this process.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("acl-read-step/src/occt.hxx");
        type Shape;
        type Solids;
        type Ray;
        fn read_step(path: &CxxString, label: &CxxString) -> Result<UniquePtr<Shape>>;
        fn valid(s: &Shape) -> Result<bool>;
        fn solids(s: &Shape) -> Result<UniquePtr<Solids>>;
        #[cxx_name = "More"]
        fn more(self: &Solids) -> bool;
        #[cxx_name = "Current"]
        fn current(self: &Solids) -> &Shape;
        #[cxx_name = "Next"]
        fn next(self: Pin<&mut Solids>) -> Result<()>;
        fn properties(s: &Shape, gauss: bool, eps: f64) -> Result<[f64; 11]>;
        fn intersector(s: &Shape, tol: f64) -> Result<UniquePtr<Ray>>;
        fn cast_down(ray: Pin<&mut Ray>, x: f64, y: f64, z: f64, length: f64) -> Result<()>;
        #[cxx_name = "NbPnt"]
        fn count(self: &Ray) -> i32;
        fn height(ray: &Ray, index: i32) -> Result<f64>;
    }
}

fn measure(shape: &ffi::Shape, gauss: bool) -> Result<Value> {
    let [x, y, z, u, v, w, volume, cx, cy, cz, error] = ffi::properties(shape, gauss, 1e-7)?;
    ensure!(
        (0.0..0.0001).contains(&error),
        "volume integration failed: {error}"
    );
    Ok(json!({"size_mm":[u-x,v-y,w-z],"center_mm":[cx,cy,cz],"volume_mm3":volume}))
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let path = args
        .next()
        .context("usage: acl-read-step PATH [gauss|kronrod] [#entity|section]")?;
    let method = args.next().unwrap_or_else(|| "kronrod".into());
    ensure!(
        matches!(method.as_str(), "gauss" | "kronrod"),
        "unknown integration method"
    );
    let gauss = method == "gauss";
    let probe = args.next().unwrap_or_default();
    cxx::let_cxx_string!(file = path);
    cxx::let_cxx_string!(label = if probe == "section" { "" } else { &probe });
    let shape = ffi::read_step(&file, &label)?;
    ensure!(ffi::valid(&shape)?, "invalid STEP shape");
    let mut iter = ffi::solids(&shape)?;
    let mut bodies = Vec::new();
    while iter.more() {
        let mut body = measure(iter.current(), gauss)?;
        body["solids"] = json!(1);
        bodies.push(body);
        iter.pin_mut().next()?;
    }
    ensure!(!bodies.is_empty(), "STEP contains no solids");
    let mut result = measure(&shape, gauss)?;
    result["solids"] = json!(bodies.len());
    result["bodies"] = Value::Array(bodies);
    result["integration"] = json!(method);
    result["valid"] = json!(true);
    if probe == "section" {
        let mut ray = ffi::intersector(&shape, 1e-7)?;
        let mut heights = vec![];
        for i in 0..15 {
            let radius = 84.1 + f64::from(i) * 0.2;
            ffi::cast_down(ray.pin_mut(), 0., -15. - radius, 40., 42.)?;
            ensure!(ray.count() > 0, "missing section at radius {radius}");
            let mut top = f64::NEG_INFINITY;
            for j in 1..=ray.count() {
                top = top.max(ffi::height(&ray, j)?);
            }
            heights.push(top);
        }
        result["heights_mm"] = json!(heights);
    }
    println!("{result}");
    Ok(())
}
