# tickwave

tickwave is a web viewer for mixed-signal captures, the files a logic analyser saves. You can open
one in the browser, send it to somebody who has nothing installed, or put it in the page you're
writing, right beside the sentence it backs up.

![A page with the whole capture in a closed view, its Open button at the end, and under it the sentence "The probe's first read asks for the debug port's ID." with the pointer on "first read" and its inset open under the phrase: "Reading the debug port's ID register", SWCLK and SWDIO, and the clock's measure](site/docs/img/readme/cites-day.webp)

It doesn't do the recording itself. Capture with Logic 2, PulseView or anything else that can save a
VCD or CSV file, and drop the result on [the Open
page](https://escapement-project.github.io/tickwave/open.html). It runs in your browser, so nothing
is uploaded.

- **It opens** a raw data export from Saleae's Logic 2, in the binary format, a sigrok `.sr` session,
  a VCD file's digital channels, and a CSV file with a column of times. Logic 2's own `.sal` files don't open.
- **It decodes** SWD, JTAG and cJTAG, down to the memory accesses a debug probe makes over them, and
  UART, I2C, SMBus, SPI, serial flash and CAN. The last five are written from the documents, and
  haven't been tried on a real bus yet. [The decoders](site/docs/decoders.md) says what each one needs.
- **It's tested** in Firefox and in Chromium, which Chrome and Edge are built on. The same viewer
  comes as an app, and there's a `tickwave` command for scripts. Both are for Linux and Windows on
  x86-64, and for Macs with Apple silicon.
- **Your own recorder** can write a VCD or CSV file, or tickwave's own files with the Rust crate
  [`crates/format`](crates/format/README.md).

[Getting started](https://escapement-project.github.io/tickwave/docs/getting-started.html) goes from
a capture on your disk to one in a page. [The rest of the
docs](https://escapement-project.github.io/tickwave/docs/) are beside it.

## Using a release

The docs on the site are for [the latest release](https://github.com/Escapement-Project/tickwave/releases).
This README is for `main`, which can be ahead of it.

### In your page

tickwave converts a capture into a recording, a `.tickwave` file, and a page shows that. Save one
from the Open page, put it beside your page like a picture, and add:

```html
<link rel="stylesheet" href="https://escapement-project.github.io/tickwave/v0.6.0/tickwave.css">
<script type="module" src="https://escapement-project.github.io/tickwave/v0.6.0/tickwave.js"></script>

<tickwave-view src="capture.tickwave"></tickwave-view>
```

The files at that address never change, so your page won't change under you either. If you'd rather
serve them yourself, unpack the release's `tickwave-web-vX.Y.Z.zip` on your site.
[Elements](web/README.md#the-elements) has the rest: tying a phrase to a stretch of the recording,
matching your page's colours, and what to look at when nothing shows.

### The command

`tickwave` converts, merges, decodes and checks captures, draws them as pictures, and opens them, in the
app or your browser. Get `tickwave-vX.Y.Z-<target>.tar.gz` from the release, or the `.zip` for Windows, and
put the program in it on your `PATH`. The Linux one is static, so it doesn't depend on your system's
C library.

```sh
tickwave convert sigrok capture.sr -o capture.tickwave
tickwave open capture.tickwave
```

[The converter](site/docs/converter.md) has every command. The release's `SHA256SUMS` lets you check
what you downloaded.

### The app

`tickwave-viewer` opens captures without a browser. It's in the release as
`tickwave-viewer-vX.Y.Z-<target>`. The Linux one needs glibc 2.35 or later. The macOS and Windows
ones aren't signed, so the system warns you the first time. [The native
viewer](site/docs/native-viewer.md#getting-it) says how to get past that.

### In a Python script

The `tickwave` package gives a recording's edges, samples and decoded items as numpy arrays. Install
the release's `.whl` for your system with `pip`. It isn't on PyPI. [Python](site/docs/python.md) has the
rest.

```python
import tickwave

rec = tickwave.convert("capture.sr", "capture.tickwave")
reads = rec.items("swd/transfer", recipe="swd")
```

### In a Rust program

The crates aren't on crates.io, so take them from git, at a release's tag:

```toml
[dependencies]
escapement-tickwave-format = { git = "https://github.com/Escapement-Project/tickwave", tag = "v0.6.0" }
```

Which one you want depends on what your program does:

- [`escapement-tickwave-format`](crates/format/README.md) reads and writes the file itself, for a
  recorder or another tool's exporter.
- [`escapement-tickwave-view`](crates/view/README.md) answers what a stretch of a recording shows:
  edges, samples, pixel columns and statistics.
- [`escapement-tickwave-egui`](crates/egui/README.md) draws a recording in an egui program.

## Finding your way in the code

[`ARCHITECTURE.md`](ARCHITECTURE.md) says what each part owns, how a recording gets from a file to
the screen, and where to start for a change.

| Path | What it's for |
| --- | --- |
| `crates/format` | the `.tickwave` file and its sidecar, the text file of notes and decoders beside it |
| `crates/import` | reading captures from other tools, and converting and merging them |
| `crates/files` | writing a file whole or not at all |
| `crates/words` | the viewers' texts, in the reader's language |
| `crates/view` | what a window of a recording shows, without drawing it |
| `crates/decode` | the rules a protocol decoder keeps, and the host that runs one |
| `crates/decoders` | the decoders themselves |
| `crates/kit` | a short way to write a decoder that reads wires |
| `crates/external` | decoders from WASM modules that somebody else built, checked and run |
| `crates/present` | what a view says about decoded items |
| `crates/look` | what `tickwave look` can say of a capture nobody has described |
| `crates/render` | `tickwave render`'s pictures |
| `crates/egui` | the native renderer, for any egui program |
| `crates/desktop` | the project's look for its desktop apps |
| `crates/viewer` | the app, `tickwave-viewer` |
| `crates/viewing` | how an open viewer tells `tickwave viewing` what it shows, and takes a recording opened from outside |
| `crates/cli` | the command, `tickwave` |
| `crates/python` | the Python package, `tickwave` |
| `crates/wasm`, `crates/convert-wasm`, `crates/decode-wasm` | the crates above, for the browser |
| `crates/bench` | benchmarks, counted in instructions |
| `web` | the elements, and the build of the site |
| `site` | the site's pages and the guides |
| `fuzz` | fuzz targets, in a workspace of their own |

The guides are in `site/docs`, and the site publishes them. These are the documents to read before
changing something:

- [`FORMAT.md`](FORMAT.md): the recording format, version 1.
  [`testdata/format`](testdata/format/README.md) has reference vectors for another implementation.
- [`ANNOTATIONS.md`](ANNOTATIONS.md): the sidecar.
- [`DECODING.md`](DECODING.md): how decoders run, and how to write one.
- [`ANSWERS.md`](ANSWERS.md): what `look`, `edges` and `measure` write with `--json`.
- [`CHARTS.md`](CHARTS.md): `<tickwave-chart>` and its data. [`testdata/charts`](testdata/charts/README.md)
  has the cases its tests share.
- [`web/README.md`](web/README.md): the web build, its tests, and how the elements work inside.
- [`testdata/view/README.md`](testdata/view/README.md): the cases that hold the web's viewer and the
  native one to the same answers.

## Building and testing

You need a current Rust toolchain and a C compiler, which builds libzstd. The WebAssembly builds need
clang with the wasm32 target. This builds the command, at `target/release/tickwave`:

```sh
cargo build --release -p escapement-tickwave-cli
```

### Native viewer

This builds the app from the repository's root, and opens a recording in it:

```sh
cargo build --locked --release -p escapement-tickwave-viewer
target/release/tickwave-viewer web/fixtures/energy.tickwave
```

[Its guide](site/docs/native-viewer.md) says how to install the launcher on Linux.

### Python package

The package is built by [maturin](https://www.maturin.rs), which [uv](https://docs.astral.sh/uv/) gets
by itself. This builds it and runs its tests, which compare it with the command:

```sh
cd crates/python
uv run --locked pytest tests
```

`.github/scripts/wheel.sh <folder>` makes the wheel that a release has.

### Renderer demo and web build

The native renderer has a demo, which opens a recording or makes one up as it goes:

```sh
cargo run --release -p escapement-tickwave-egui --features decode,face --example demo -- web/fixtures/energy.tickwave
cargo run --release -p escapement-tickwave-egui --features decode,face --example demo -- --live 100000
```

The browser's side starts with three WebAssembly crates, which also need `wasm-bindgen` and
`wasm-opt`:

```sh
crates/wasm/build.sh                      # what reads a recording, into crates/wasm/pkg
crates/convert-wasm/build.sh              # the converter, into crates/convert-wasm/pkg
crates/decode-wasm/build.sh               # the protocol decoders, into crates/decode-wasm/pkg
```

Then the web build and its tests, from `web/`:

```sh
npm install
npx playwright install chromium firefox   # once, for the browser tests
npm run check                             # typecheck, lint, unit tests, build and browser tests
```

To open a recording in the browser, `tickwave open` needs the viewer inside the command. Build it
after the web build, with the `viewer` feature:

```sh
cargo build --release -p escapement-tickwave-cli --features viewer
```

The pictures and clips in `site/docs/img/` are taken from the viewer itself. If you change what the
viewer or the Open page shows, take them again with `npm run build` and then `npm run figures`,
which needs ffmpeg. It takes each by day and by night, and stops where the docs quote something the
screen doesn't say. To take only one page's, name it: `npm run figures -- viewer`. Two pages are
skipped unless you have what they need: the worked example its published recording, given as
`--worked-example=<file>`, and the render page the command, at `target/release/tickwave`.

### Fuzz targets

The fuzz targets build with cargo-fuzz on nightly, from `fuzz/`. `seeds` makes each target a corpus
to start from, out of the fixtures and test data. A target for a reader builds its input into a file
whose checksums are right, so a mutation gets past them:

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

CI runs these on every pull request and every push to main
([`ci.yml`](.github/workflows/ci.yml)), and a release runs them again before it publishes. Run them
in this order, because some use what earlier ones build. First the Rust workspace, from the
repository's root:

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

The clippy runs on a single crate build it without the features that the whole workspace turns on.
`webpki-check.sh` fails if the app takes in a list of root certificates, because it trusts the
system's. `cargo about` (`cargo install cargo-about`) fails on a dependency whose licence isn't in
the `about.toml` of what ships it. The renderer's tests need a GPU, or a software Vulkan driver such
as Mesa's lavapipe.

Then the web, whose tests use a command with the viewer inside:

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

Last, `site/` and `crates/desktop` have copies of the project's design system, which are checked
against the repository they come from. [`web/README.md`](web/README.md#the-site) and
[`crates/desktop/README.md`](crates/desktop/README.md#taking-a-new-build) have the commands. In CI,
the unit test that needs `web/fixtures-local/`, which isn't committed, is skipped.

CI can't check two more things:

- If you change how something is drawn or read, give the frame times and the latency from before and
  after in the pull request.
- If you change the format so that published recordings don't open, add a reader for the old version.

## Licence

MIT or Apache-2.0, whichever suits you: `LICENSE-MIT` and `LICENSE-APACHE`. A few files that come
with tickwave have licences of their own:

- **The marks.** tickwave's icon and the project's dial in `site/` (`tickwave.svg`,
  `tickwave-mark.json`, `dial.svg` and `favicon-tickwave.ico`) are the Escapement Project's, under CC
  BY 4.0 in `site/CC-BY-4.0.txt`. Credit the Escapement Project, and use them to refer to the project
  or its tools. Don't use them, changed or not, as another project's mark, or to suggest that the
  project made or endorses something it didn't.
- **The fonts.** Those in `site/fonts/` and `crates/desktop/fonts/` are under the SIL Open Font
  License, each beside its text. egui's own fallback fonts are in the app too, one of them under the
  Ubuntu Font Licence.

So a program that carries them has a longer licence:

| Crate | Carries | Licence |
| --- | --- | --- |
| the command, with the `viewer` feature | the marks, and the site's fonts | `(MIT OR Apache-2.0) AND CC-BY-4.0 AND OFL-1.1` |
| the app | the icon, the fonts, and egui's | `(MIT OR Apache-2.0) AND CC-BY-4.0 AND OFL-1.1 AND Ubuntu-font-1.0` |
| `crates/render`, `crates/desktop` | the fonts | `(MIT OR Apache-2.0) AND OFL-1.1` |

Every `tickwave` command carries three of the fonts, from Hanken Grotesk and Martian Mono, for the
text in `tickwave render`'s pictures. An SVG holds subsets of them, with each font's copyright and
licence notice. Each release archive holds the fonts' licences.
