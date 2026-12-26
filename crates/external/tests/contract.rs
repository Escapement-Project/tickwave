//! The reference decoders' contract tests, with each decoder run from a WASM module: windows and
//! checkpoints, in memory and as data, give what a pass does.

mod common;
#[path = "../../decoders/tests/contract/main.rs"]
mod contract;

use common::through;
