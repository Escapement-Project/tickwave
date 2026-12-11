#!/usr/bin/env bash
# Fails when tickwave-viewer's build for a native target takes in webpki-roots or
# webpki-root-certs, or anything else under a CDLA licence: the viewer trusts the system's
# certificates, and its licence names no CDLA data. Needs no build, only `cargo tree`.
#
# usage: webpki-check.sh
set -euo pipefail
cd "$(dirname "$0")/../.."
status=0
for target in x86_64-unknown-linux-gnu x86_64-pc-windows-msvc aarch64-apple-darwin; do
  tree=$(cargo tree -q -p escapement-tickwave-viewer -e normal,build --target "$target" \
    --prefix none -f '{p} {l}')
  found=$(printf '%s\n' "$tree" | grep -E '^webpki-root|CDLA' | sort -u || true)
  if [ -n "$found" ]; then
    echo "webpki-check.sh: $target takes in:" >&2
    echo "$found" >&2
    status=1
  fi
done
exit $status
