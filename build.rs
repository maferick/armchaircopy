//! Builds ft8_lib, and gives the program its Windows manifest and its icon.

include!("src/gui/emblem.rs");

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
    println!("cargo:rerun-if-changed=src/gui/emblem.rs");
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    // The same as in ShackPatch: no folder names in the program, Windows' own libraries first.
    println!("cargo:rustc-link-arg-bins=/PDBALTPATH:armchaircopy.pdb");
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{dir}\\armchaircopy.manifest");
    let res = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("icon.res");
    std::fs::write(&res, icon_for_windows()).unwrap();
    println!("cargo:rustc-link-arg-bins={}", res.display());
}

/// The icon in every size that Windows shows, as the file that its linker takes.
fn icon_for_windows() -> Vec<u8> {
    const SIZES: [usize; 6] = [16, 24, 32, 48, 64, 256];
    let mut all = piece(0, 0, &[]);
    let mut list: Vec<u8> = [0u16, 1, SIZES.len() as u16].iter().flat_map(|v| v.to_le_bytes()).collect();
    for (i, n) in SIZES.into_iter().enumerate() {
        // A bitmap from the bottom up, and after it a mask that is not used with this many colours.
        let mut b: Vec<u8> = [40u32, n as u32, 2 * n as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        for row in draw(n).chunks(4 * n).rev() {
            b.extend(row.chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]));
        }
        b.resize(b.len() + n.div_ceil(32) * 4 * n, 0);
        // Here 0 means 256.
        list.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        list.extend((b.len() as u32).to_le_bytes());
        list.extend((i as u16 + 1).to_le_bytes());
        all.extend(piece(3, i as u16 + 1, &b));
    }
    all.extend(piece(14, 1, &list));
    all
}

/// One part of a .res file.
fn piece(kind: u16, name: u16, data: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = [data.len() as u32, 32].iter().flat_map(|v| v.to_le_bytes()).collect();
    out.extend([0xFFFF, kind, 0xFFFF, name, 0, 0, 0x1030, 0, 0, 0, 0, 0].iter().flat_map(|v: &u16| v.to_le_bytes()));
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
    out
}
