//! Finds the source of ShackPatch 0.6.2 that cargo fetched. Its station is part of the program and not of its
//! library, so the test takes in those files as they are.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../Cargo.lock");
    let cargo = std::env::var("CARGO").unwrap();
    let out = Command::new(cargo).args(["metadata", "--locked", "--offline", "--format-version", "1"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let all: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let packages = all["packages"].as_array().unwrap();
    let shackpatch = packages.iter().find(|p| p["name"] == "shackpatch").unwrap();
    let app = Path::new(shackpatch["manifest_path"].as_str().unwrap()).with_file_name("src").join("app").join("mod.rs");
    let code = format!("#[allow(dead_code, clippy::all)]\n#[path = {:?}]\nmod app;\n", app.to_str().unwrap());
    std::fs::write(PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("shackpatch.rs"), code).unwrap();
}
