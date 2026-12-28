//! Builds ft8_lib, and gives the program its Windows manifest.

fn main() {
    let lib = "vendor/ft8_lib/ft8";
    let files = ["constants", "crc", "decode", "encode", "ldpc", "message", "text"];
    cc::Build::new()
        .files(files.map(|f| format!("{lib}/{f}.c")))
        .std("c11")
        .include("src/decoder")
        .flag("/FIstpcpy.h")
        // A function that was never declared would lose half of the address it returns.
        .flag("/we4013")
        // Somebody else's code: its warnings are not ours to fix.
        .warnings(false)
        .compile("ft8_lib");
    println!("cargo:rerun-if-changed=vendor/ft8_lib");
    println!("cargo:rerun-if-changed=src/decoder/stpcpy.h");
    println!("cargo:rerun-if-changed=armchaircopy.manifest");
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    // The same as in ShackPatch: no folder names in the program, Windows' own libraries first.
    println!("cargo:rustc-link-arg-bins=/PDBALTPATH:armchaircopy.pdb");
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{dir}\\armchaircopy.manifest");
}
