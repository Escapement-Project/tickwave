#!/usr/bin/env bash
# Builds the browser's protocol decoding into crates/decode-wasm/pkg: an ES module and its .wasm.
# As for the viewer's (crates/wasm/build.sh), clang must have the wasm32 target for libzstd.
set -euo pipefail
cd "$(dirname "$0")/../.."
. crates/wasm/paths.sh
cargo build -p escapement-tickwave-decode-wasm --target wasm32-unknown-unknown --profile wasm
wasm-bindgen --target web --out-dir crates/decode-wasm/pkg target/wasm32-unknown-unknown/wasm/escapement_tickwave_decode_wasm.wasm
wasm-opt --remove-exports --pass-arg='remove-exports@rust_zstd_wasm_shim_*' \
  -O3 --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext \
  crates/decode-wasm/pkg/escapement_tickwave_decode_wasm_bg.wasm -o crates/decode-wasm/pkg/escapement_tickwave_decode_wasm_bg.wasm
