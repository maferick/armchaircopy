//! Hamlib, for the tests with radios. Without it they fail, and do not pass without having tested anything.

use std::path::{Path, PathBuf};

use armchaircopy::radio::fetched::{Hamlib, look};

pub fn rigctld() -> Option<PathBuf> {
    let found = match look(Path::new(env!("CARGO_MANIFEST_DIR"))) {
        Hamlib::Whole(rigctld) => Some(rigctld),
        _ => None,
    };
    if found.is_none() {
        let on_purpose = std::env::var("ARMCHAIR_NO_HAMLIB").is_ok_and(|v| v == "1");
        assert!(on_purpose, "Hamlib is not in this folder, so nothing about radios can be tested. Unzip it here, or set ARMCHAIR_NO_HAMLIB=1 to leave these tests out.");
        println!("NOT TESTED: Hamlib is not in this folder.");
    }
    found
}
