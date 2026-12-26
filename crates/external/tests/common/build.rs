//! The modules under `crates/external/decoders`, built.

use std::{path::Path, process::Command};

/// The module that the crate `decoders/<name>` makes, `file` in its output.
pub fn module(name: &str, file: &str) -> Vec<u8> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../external/decoders")
        .join(name);
    let mut cargo = Command::new(env!("CARGO"));
    let args = ["build", "--release", "--target", "wasm32-unknown-unknown"];
    let built = cargo.args(args).current_dir(&dir).status().unwrap();
    assert!(built.success(), "{name} builds");
    let out = dir.join("target/wasm32-unknown-unknown/release").join(file);
    std::fs::read(out).unwrap()
}
