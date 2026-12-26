#!/usr/bin/env bash
# Builds the Python package's wheel for the machine it runs on, with tickwave's licences and the
# notices of the crates in it. On Linux zig links it, for glibc 2.28: linked by the system's own
# compiler, it loads only where glibc is as new as that system's.
#
# usage: wheel.sh <to>
#   <to>  the folder to put the wheel in
# Needs uv, and cargo-about 0.9 or later: 0.8 leaves licence texts out and says nothing.
set -euo pipefail

[ $# = 1 ] || { echo "usage: wheel.sh <to>" >&2; exit 1; }
mkdir -p "$1"
to=$(cd "$1" && pwd)
cd "$(dirname "$0")/../.."

# pyproject.toml's license-files takes these. A build that doesn't find them goes on without.
cp LICENSE-MIT LICENSE-APACHE crates/python/
{
  echo "# Third-party licences"
  echo
  echo "The module in this wheel is built from the crates below, each under the licence it names."
  echo "tickwave's own licences are in LICENSE-MIT and LICENSE-APACHE."
  echo
  cargo about generate -m crates/python/Cargo.toml -c about.toml web/about.hbs
} > crates/python/THIRD-PARTY-LICENSES.md

cd crates/python
case $(uname) in
  Linux) platform="--zig --compatibility manylinux_2_28" ;;
  *) platform="" ;;
esac
# shellcheck disable=SC2086
uv run --locked --only-group build maturin build --release --locked --strip $platform --out "$to"
