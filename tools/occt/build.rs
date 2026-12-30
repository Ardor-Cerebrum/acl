use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=OCCT_PREFIX");
    println!("cargo:rerun-if-changed=src/main.rs");
    println!("cargo:rerun-if-changed=src/occt.hxx");
    let root = PathBuf::from(
        env::var_os("OCCT_PREFIX").expect("set OCCT_PREFIX to the Open Cascade installation"),
    );
    cxx_build::bridge("src/main.rs")
        .include(root.join("include/opencascade"))
        .std("c++17")
        .compile("step");
    println!(
        "cargo:rustc-link-search=native={}",
        root.join("lib").display()
    );
    for lib in [
        "TKDESTEP",
        "TKXSBase",
        "TKTopAlgo",
        "TKGeomAlgo",
        "TKGeomBase",
        "TKBRep",
        "TKMath",
        "TKG3d",
        "TKernel",
    ] {
        println!("cargo:rustc-link-lib=dylib={lib}");
    }
}
