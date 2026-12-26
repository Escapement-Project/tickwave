#!/usr/bin/env bash
# Makes tickwave-web-v<version>.zip in <to>: the files a page needs to show recordings, for somebody
# who serves them from a site of their own. In it is one folder, with web/page-files.md as its README,
# tickwave's licences and the notices of what the files are built from. The source maps stay out. Fails
# where a script names a file it leaves out.
#
# usage: web-zip.sh <version> <dist> <to>
#   <version>  X.Y.Z, without the v
#   <dist>     web/dist after `npm run build`
#   <to>       the folder to make the zip in
# Needs cargo-about, and web/node_modules.
set -euo pipefail

die() {
  echo "web-zip.sh: $*" >&2
  exit 1
}

[ $# = 3 ] || die "usage: web-zip.sh <version> <dist> <to>"
version=$1
dist=$(cd "$2" && pwd)
mkdir -p "$3"
to=$(cd "$3" && pwd)
cd "$(dirname "$0")/../.."

files=(tickwave.js tickwave.css tickwave-load.js tickwave-chart.js tickwave-worker.js tickwave.wasm tickwave-decode-worker.js tickwave-decode.wasm tickwave-convert-worker.js tickwave-convert.wasm)
name=tickwave-web-v$version
scratch=$(mktemp -d)
trap 'rm -r "$scratch"' EXIT
dir=$scratch/$name
mkdir "$dir"
for f in "${files[@]}"; do
  [ -f "$dist/$f" ] || die "$dist/$f is missing: run npm run build"
  cp "$dist/$f" "$dir/"
done
for f in $(grep -hoE 'tickwave(-[a-z]+)*\.(js|wasm|css)\b' "$dir"/*.js | sort -u); do
  [ -f "$dir/$f" ] || die "the files name $f, which isn't among them"
done

sed "s/vX\.Y\.Z/v$version/g" web/page-files.md > "$dir/README.md"
cp LICENSE-MIT LICENSE-APACHE "$dir/"

# The notices: of the crates each module is built from, then of the packages bundled in the scripts.
notices=$dir/THIRD-PARTY-LICENSES.md
{
  echo "# Third-party licences"
  echo
  echo "The files beside this one are built from the crates and the packages below, each under the"
  echo "licence it names. tickwave's own licences are in LICENSE-MIT and LICENSE-APACHE."
} > "$notices"
for module in wasm:tickwave.wasm decode-wasm:tickwave-decode.wasm convert-wasm:tickwave-convert.wasm; do
  printf '\n## The crates in `%s`\n\n' "${module#*:}" >> "$notices"
  cargo about generate -m "crates/${module%%:*}/Cargo.toml" -c web/about.toml web/about.hbs >> "$notices"
done
printf '\n## The packages in the scripts\n' >> "$notices"
(cd web && npm ls --omit=dev --all --parseable) | tail -n +2 | sort -u | while read -r package; do
  licence=$(find "$package/" -maxdepth 1 -iname 'licen[sc]e*' | sort | head -1)
  [ -n "$licence" ] || die "$package has no licence file"
  printf '\n### %s\n\n```\n%s\n```\n' "$(node -p 'const p = require(process.argv[1]); `${p.name} ${p.version}`' "$package/package.json")" "$(cat "$licence")"
done >> "$notices"

rm -f "$to/$name.zip"
(cd "$scratch" && zip -qr -X "$to/$name.zip" "$name")
echo "web-zip.sh: $to/$name.zip"
