//! The recordings of WSJT-X, for the tests of what is really received. They are not in this repository. Without them
//! these tests fail, and do not pass without having tested anything.

use std::path::PathBuf;

pub fn sample(name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("test-material/wsjtx-samples").join(name);
    if path.is_file() {
        return Some(path);
    }
    let on_purpose = std::env::var("ARMCHAIR_NO_SAMPLES").is_ok_and(|v| v == "1");
    assert!(on_purpose, "{name} is not here, so real reception cannot be tested. Get it with python tools/samples.py, or set ARMCHAIR_NO_SAMPLES=1 to leave these tests out.");
    println!("NOT TESTED: the recording {name} is not here.");
    None
}
