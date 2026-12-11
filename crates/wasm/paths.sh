# Sourced by the wasm build scripts, from the repository's root. Panic messages name the files of
# crates outside the workspace by where they are on the machine that built them, so this maps
# Cargo's registry and git checkouts, the toolchain's sources and the checkout itself to fixed
# names: the same sources and toolchain then build the same bytes on any machine.
home=${CARGO_HOME:-$HOME/.cargo}
RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$home/registry/src=/cargo/registry"
RUSTFLAGS+=" --remap-path-prefix=$home/git/checkouts=/cargo/git"
RUSTFLAGS+=" --remap-path-prefix=$(rustc --print sysroot)=/rustc"
RUSTFLAGS+=" --remap-path-prefix=$PWD=/tickwave"
export RUSTFLAGS
