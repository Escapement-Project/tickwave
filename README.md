# tickwave

tickwave is a web viewer for mixed-signal captures. It draws digital channels from their edges and
analog channels from their samples, all on one time axis. A page cites a stretch of a capture the
way it cites a figure: a phrase in the text opens an inset of that stretch, and the whole capture
is a click away.

[The Open page](https://escapement-project.github.io/tickwave/open.html) opens a recording or
a capture in your browser. [Getting
started](https://escapement-project.github.io/tickwave/docs/getting-started.html) goes from a first
recording to a decoded item cited on a page. There's more on [tickwave's
site](https://escapement-project.github.io/tickwave/).

This README describes `main`, which can be ahead of the latest release. The docs [on the
site](https://escapement-project.github.io/tickwave/docs/) are the released version's.

![A page with the whole capture in a closed view, its Open button at the end, and under it the sentence "The probe's first read asks for the debug port's ID." with the pointer on "first read" and its inset open under the phrase: "Reading the debug port's ID register", SWCLK and SWDIO, and the clock's measure](site/docs/img/readme/cites-day.webp)

It's built to sit inside a page, so its custom elements take the page's colours and fonts, size
with its layout, and only fetch the part of a recording a view shows. Nothing runs on a server, so
any static host can serve a page and its recordings, and the viewer also opens files from the
reader's computer.

## What is here

| Path | What |
| --- | --- |
| `crates/format` | the `.tickwave` recording format: encoding, decoding, the block index, and the sidecar annotations' resolver |
| `crates/import` | readers for Saleae Logic 2's binary export, sigrok session files, VCD and CSV, the conversion and the merge the CLI, the browser and the native viewer share, the repair the CLI and the native viewer share, and writers of VCDs and sigrok session files |
| `crates/files` | how the CLI and the native viewer write a file: whole or not at all, through a link, with the permissions of the file it replaces |
| `crates/cli` | `tickwave`, the command-line converter: convert, merge, describe, open, read an open viewer, verify, check, bundle, decode, render, chart, repair and re-cut |
| `crates/wasm` | what a page asks of a recording, for the browser: `crates/view`'s reads of a span and the annotations a file bundles, compiled to WASM |
| `crates/convert-wasm` | the converter compiled to WASM, for the site's Open page |
| `crates/decode-wasm` | protocol decoding compiled to WASM, for the browser's decode worker: a recording's analyses as `crates/present` runs them, read by byte range, answering a view's windows and its side panel, and folding its persistence views |
| `crates/view` | the viewer's logic apart from the drawing: a recording opened finished or read while it is written, a view's columns, samples, statistics and markers, the rows a sidecar overlays, the fold of a persistence view, and the web's readouts, times, value scale, time axis and point probes |
| `crates/egui` | the native renderer: draws analog traces, in rows of their own or overlaid, and digital lanes through `crates/view`, with an overview strip, and a sidecar's persistence views in their place. The `decode` feature adds protocol tracks and a panel for inspecting decoded items. |
| `crates/render` | `tickwave render`'s drawing: a window of a recording, or one of its persistence views, laid out as the web view lays it out, through `crates/view` and `crates/present`, its text shaped in the site's fonts, written as an SVG or a PNG |
| `crates/viewer` | `tickwave-viewer`, the native desktop app for opening captures |
| `crates/viewing` | what an open viewer shows, told to a program of the same user that asks: the answer, the local socket or named pipe a viewer answers on, and the asking. The native viewer, `tickwave open` and `tickwave viewing` use it |
| `crates/desktop` | the Escapement Project's face for its desktop apps, the native viewer and Verge: the design tokens, the fonts, egui's widgets set in them, following the desktop's day or night and reduced motion, and work and file dialogs that leave the window drawing |
| `crates/decode` | the contract a protocol decoder is written against, and the host that runs protocol decoders over a recording, checks what they emit and stacks one on another's output |
| `crates/decoders` | the reference protocol decoders, written against `crates/decode`'s contract alone: SWD, JTAG and cJTAG, with JTAG-DP, ADIv5 and MEM-AP stacked on them, SWD's sessions stacked on SWD, a UART's line, I2C, with SMBus stacked on it, a CAN bus, SPI, and a clock's sessions and bursts on any channel |
| `crates/present` | what a view shows of decoded items, apart from the drawing: an item's labels and heading, its fields' values, conditions, the density a zoomed-out track draws, the side panel's List rows, text lines and the items that read an item, and a decode's analyses as a view runs them: the decode record, the window chains, the sidecar's cited items, a reader's changes and the spans a persistence view walks. `crates/egui` and `crates/render` draw from it, and it builds for wasm32 |
| `crates/look` | what a recording holds, told in a few statements: each channel's pulse lengths by class, its bursts and pauses, the unit of its line, the levels an analog channel keeps, which channel follows which, whose edges a set of places lies beside, and an edge that was probably not on the wire. A rule that can't tell says nothing |
| `crates/bench` | instruction-count benches, under Callgrind, for the writer, repair, the view, decoding, the native renderer's frames, `tickwave render`'s drawing, what a recording holds, and reading zips and sigrok files |
| `web` | the custom elements, the chart, the converter's worker, and the build of the site |
| `site` | the site's pages: an overview, a viewer that also converts, and the docs |
| `fuzz` | a fuzz target for each reader, for the writer, for each stack of reference protocol decoders, for the UART's, I2C's and SPI's, for the decoder contract and its host, for the decode record and for a decoder made from its state, in a workspace of its own |

## Documents

- [`ARCHITECTURE.md`](ARCHITECTURE.md): the crates, what each owns and depends on, and how a
  recording reaches the screen.
- [`FORMAT.md`](FORMAT.md): the recording format, version 1: how a writer streams it, and how a
  reader reads it from its end, in order, or repairs one cut off.
- [`testdata/format/README.md`](testdata/format/README.md): the format's reference vectors, for
  another implementation to check itself against.
- [`DECODE-RECORD.md`](DECODE-RECORD.md): what decoding a recording gave, kept in the file: what is
  in it, when a reader may use it, and how it is written.
- [`ANNOTATIONS.md`](ANNOTATIONS.md): the sidecar annotations that sit beside a recording.
- [`CHARTS.md`](CHARTS.md): `<tickwave-chart>`, its data, and the recipes `tickwave chart` writes it
  from.
- [`DECODING.md`](DECODING.md): protocol decoding: how a decoder runs in the host, what the host
  checks, and how a view gets a window's items.
- [`web/README.md`](web/README.md): the elements, how they read recordings, and how to run the web
  build and tests.
- [`crates/egui/README.md`](crates/egui/README.md): drawing a recording in an egui program.
- [`testdata/view/README.md`](testdata/view/README.md): the cases the web's view modules and
  `crates/view` share.
- [`testdata/charts/README.md`](testdata/charts/README.md): the recipe fixture `tickwave chart`'s
  tests and the chart's parser share.
- [`site/docs/getting-started.md`](site/docs/getting-started.md): a first sitting, from a recording
  in the browser to a decoded item cited, then a capture of your own on the command line.
- [`site/docs/viewer.md`](site/docs/viewer.md): reading a recording in the viewer, decoding it, its
  persistence views, and the viewer's keys.
- [`site/docs/native-viewer.md`](site/docs/native-viewer.md): `tickwave-viewer`, the desktop app:
  getting it, reading a recording in it, and shaping, saving and merging captures.
- [`site/docs/converter.md`](site/docs/converter.md): every command of the converter.
- [`site/docs/render.md`](site/docs/render.md): drawing a window of a recording as an SVG or a PNG,
  with `tickwave render`.
- [`site/docs/worked-example.md`](site/docs/worked-example.md): a published capture's citations,
  checked from the command line and in the viewer.

## Using a release

### The elements

Each release puts the elements' files on tickwave's site, in a directory named after its version,
such as `https://escapement-project.github.io/tickwave/v0.3.0/`. A published directory never
changes, and its `SHA256SUMS` lists each file's SHA-256 digest. A page on any site can load the
elements from there:

```html
<link rel="stylesheet" href="https://escapement-project.github.io/tickwave/v0.3.0/tickwave.css">
<script type="module" src="https://escapement-project.github.io/tickwave/v0.3.0/tickwave.js"></script>
```

To serve them from the page's own host instead, unpack the release's `tickwave-web-vX.Y.Z.zip`
there. Its README says which of its files a page loads, and when.
[`web/README.md`](web/README.md#the-elements) covers the elements themselves, and what a page with a
Content-Security-Policy has to allow.

### The converter

Each release on GitHub comes with the `tickwave` command-line program for Linux on x86_64, macOS on
Apple silicon and Windows on x86_64, each with the viewer that `tickwave open` shows a recording
in. Each comes as `tickwave-vX.Y.Z-<target>.tar.gz`, or `.zip` for Windows, and the release's
`SHA256SUMS` lists each archive's SHA-256 digest. The Linux program is linked statically, so it
doesn't depend on the system's C library. [Building and testing](#building-and-testing), below,
shows how to build it from source, and [The converter](site/docs/converter.md) has its commands.

### The native viewer

Each release also comes with `tickwave-viewer`, the desktop app, for the same three systems, as
`tickwave-viewer-vX.Y.Z-<target>`. The Linux program needs glibc 2.35 or later, and the system warns
before it first runs the macOS or the Windows one, as they aren't signed. [The native
viewer](site/docs/native-viewer.md#getting-it) is its guide.

### The Rust crates

The crates aren't on crates.io, so depend on them by git, at a release's tag:

```toml
[dependencies]
escapement-tickwave-format = { git = "https://github.com/Escapement-Project/tickwave", tag = "v0.3.0" }
```

`escapement-tickwave-view` and `escapement-tickwave-egui` come the same way. Which one you want
depends on what your program does with a recording:

- [`escapement-tickwave-view`](crates/view/README.md) opens a recording, and gives you what a window
  of it shows: its channels' edges, samples, pixel columns and statistics.
- [`escapement-tickwave-format`](crates/format/README.md) reads or writes the file itself, as a
  recorder or another tool's exporter does.
- [`escapement-tickwave-egui`](crates/egui/README.md) draws a recording in an egui program.

Each one's README starts with an example.

## Building and testing

The Rust crates need a current Rust toolchain, and a C compiler for libzstd. The wasm32 builds take
clang with the wasm32 target. This builds the converter, at `target/release/tickwave`:

```sh
cargo build --release -p escapement-tickwave-cli
```

### Native viewer

`tickwave-viewer` is tickwave's desktop app, which opens recordings and captures without a browser.
Build it from the repository's root, and give it a recording to open:

```sh
cargo build --locked --release -p escapement-tickwave-viewer
target/release/tickwave-viewer web/fixtures/energy.tickwave
```

[The native viewer](site/docs/native-viewer.md) is its guide, the Linux launcher's installation
included.

### Renderer demo and web build

The native renderer's demo opens a recording, or records a synthetic one live:

```sh
cargo run --release -p escapement-tickwave-egui --features decode,face --example demo -- web/fixtures/energy.tickwave
cargo run --release -p escapement-tickwave-egui --features decode,face --example demo -- --live 100000
```

The browser's decoder, converter and protocol decoders also need `wasm-bindgen` and `wasm-opt`:

```sh
crates/wasm/build.sh                      # the decoder, into crates/wasm/pkg
crates/convert-wasm/build.sh              # the converter, into crates/convert-wasm/pkg
crates/decode-wasm/build.sh               # the protocol decoders, into crates/decode-wasm/pkg
```

Then the web build and its tests, from `web/`:

```sh
npm install
npx playwright install chromium firefox   # once, for the browser tests
npm run check                             # typecheck, lint, unit tests, build and browser tests
```

The converter carries the viewer for `tickwave open` when it's built after the web build, with the
`viewer` feature:

```sh
cargo build --release -p escapement-tickwave-cli --features viewer
```

The docs' screenshots and clips in `site/docs/img/` come from the viewer itself. After a change
to what the viewer or the Open page shows, `npm run build` and then `npm run figures` takes them
again, in both faces. It also checks what the docs quote about those screens, such as a
transfer's heading and citation, and stops where one no longer holds. It needs ffmpeg. Name pages
after it, as `npm run figures -- viewer`, to take only theirs. The worked example's figures need
its published recording, as `--worked-example=<file>`, and are skipped without it. The render
page's figures are `tickwave render`'s own PNGs, so they need the converter built first, at
`target/release/tickwave`, and are skipped without it.

### Fuzz targets

The fuzz targets build with cargo-fuzz on nightly, from `fuzz/`, and `seeds` writes each target's
seed corpus from the fixtures and testdata. A reader target takes a structured input that it builds
into a file with its checks right, so mutations get past the checksums:

```sh
cargo install cargo-fuzz
cd fuzz
cargo run --no-default-features --bin seeds -- .. seeds
mkdir -p corpus/reader                                   # libFuzzer adds what it finds here
cargo +nightly fuzz run reader corpus/reader seeds/reader -- \
    -rss_limit_mb=2048 -malloc_limit_mb=1024 -timeout=10
cargo run --no-default-features --bin show -- <input>   # the file an input builds, as read
```

Each file in `fuzz/fuzz_targets/` says what its target reads and what must hold.

### Checks for a change

CI runs these on every push to main and every pull request, in
[`.github/workflows/ci.yml`](.github/workflows/ci.yml), and a release runs them again before it
publishes. Each commit's checks on GitHub show the results. Run them in this order, as some use what
earlier ones build. First the Rust workspace, from the repository's root:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
.github/scripts/webpki-check.sh
cargo clippy -p escapement-tickwave-view --no-default-features -- -D warnings
cargo clippy -p escapement-tickwave-decode --no-default-features -- -D warnings
cargo clippy -p escapement-tickwave-decode-wasm --all-targets -- -D warnings
cargo clippy -p escapement-tickwave-present --all-targets -- -D warnings
cargo clippy -p escapement-tickwave-egui --all-targets -- -D warnings
cargo clippy --manifest-path fuzz/Cargo.toml --bins -- -D warnings
cargo clippy --manifest-path fuzz/Cargo.toml --bins --no-default-features -- -D warnings
cargo test --workspace --no-fail-fast
cargo about generate -m crates/cli/Cargo.toml --features viewer \
    -o target/THIRD-PARTY-LICENSES.md about.hbs
cargo about generate -m crates/viewer/Cargo.toml -c crates/viewer/about.toml \
    -o target/VIEWER-THIRD-PARTY-LICENSES.md about.hbs
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --features \
    escapement-tickwave-decode/recipe,escapement-tickwave-decoders/recipe,escapement-tickwave-egui/decode
cargo build -p escapement-tickwave-view --target wasm32-unknown-unknown --no-default-features
cargo build -p escapement-tickwave-decode --target wasm32-unknown-unknown --no-default-features
cargo build -p escapement-tickwave-present --target wasm32-unknown-unknown
```

The clippy runs on one crate build it without features that the whole workspace turns on.
`webpki-check.sh` fails if the native viewer takes in a list of root certificates, as it trusts the
system's. `cargo about`, from `cargo install cargo-about`, fails on a dependency of the converter or
the native viewer whose licence its `about.toml` doesn't accept. The renderer's tests need a GPU, or
a software Vulkan driver such as Mesa's lavapipe.

Then the web, whose tests use a converter that carries the viewer:

```sh
crates/wasm/build.sh
crates/convert-wasm/build.sh
crates/decode-wasm/build.sh
(cd web && npm ci && npm run build)
cargo build --release -p escapement-tickwave-cli --features viewer
(cd web && npm run generate)
cargo test -p escapement-tickwave-viewer             # again, with the files generated above
(cd web && npx playwright install chromium firefox)
(cd web && npm run check)
```

Then each fuzz target over its seeds, from `fuzz/`:

```sh
cargo +nightly fuzz build
cargo run --no-default-features --bin seeds -- .. seeds
for f in fuzz_targets/*.rs; do
  t=$(basename "$f" .rs)
  cargo +nightly fuzz run "$t" "seeds/$t" -- \
      -runs=0 -rss_limit_mb=2048 -malloc_limit_mb=1024 -timeout=60 || break
done
```

Last, the copies of the project's design system, against its site's repository:
[`web/README.md`](web/README.md#the-site) has the command for those in `site/`, and
[`crates/desktop/README.md`](crates/desktop/README.md#taking-a-new-build) the one for the native
viewer's. In CI, the unit test that needs the ignored `web/fixtures-local/` skips.

CI can't check two more rules:

- A change to drawing or querying comes with its frame times and its latency, before and after, in
  the pull request.
- A change to the format that breaks published recordings comes with a reader for the old version.

## Licence

MIT or Apache-2.0, at your choice: `LICENSE-MIT` and `LICENSE-APACHE`.

tickwave's icon and the project's dial in `site/` (`tickwave.svg`, `tickwave-mark.json`, `dial.svg`
and `favicon-tickwave.ico`) are the Escapement Project's marks, under CC BY 4.0 in
`site/CC-BY-4.0.txt`. Credit the Escapement Project. Use the marks to refer to the project or its
tools. Don't use them, changed or not, as another project's mark, or to suggest that the project
made or endorses something it didn't. The fonts in `site/fonts/` are under the SIL Open Font
License, each beside its text. The `tickwave` binary built with the `viewer` feature carries the
marks and those fonts, so its crate's licence is `(MIT OR Apache-2.0) AND CC-BY-4.0 AND OFL-1.1`.
The native viewer carries the tickwave icon and fixed instances of the same fonts, and the fonts
egui falls back to, one of them under the Ubuntu Font Licence. So its crate's licence is `(MIT OR
Apache-2.0) AND CC-BY-4.0 AND OFL-1.1 AND Ubuntu-font-1.0`. The design's fonts are in
`crates/desktop/fonts/` beside their texts, and that crate's licence is `(MIT OR Apache-2.0) AND
OFL-1.1`. Every `tickwave` binary carries three of them, from Hanken Grotesk and Martian Mono, for
`tickwave render`, which sets an SVG's text in subsets of them that keep each font's copyright and
licence notice. So the render crate's licence is `(MIT OR Apache-2.0) AND OFL-1.1` too, and each
release archive holds the fonts' licence texts.
