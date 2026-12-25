# tickwave's web elements

This directory holds the canvas renderer, its interaction, and four custom elements:
`<tickwave-view>`, `<tickwave-inset>`, `<tickwave-ref>` and, in a module of its own,
`<tickwave-chart>`. The first three draw from a small data-source interface, `src/source.ts`.
Behind it, the Rust core compiled to WASM reads `.tickwave` recordings in a worker, and a second
loader reads the dev page's in-memory fixtures.

## Running it

The web build copies the WASM decoder from `crates/wasm/pkg`, the converter from
`crates/convert-wasm/pkg` and the protocol decoders from `crates/decode-wasm/pkg`. So build those
first, from the repository root, with `crates/wasm/build.sh`, `crates/convert-wasm/build.sh` and
`crates/decode-wasm/build.sh`. Then, from `web/`:

```sh
npm install
npx playwright install chromium firefox   # once, for the browser tests
node scripts/vendor.ts                    # tokens.css and fonts for the dev page, into dev/vendor/
node scripts/fixtures.ts --exports DIR --energy CSV --converted DIR   # the local fixtures (optional)
npm run dev                               # http://127.0.0.1:8123/dev/
```

| Command | Does |
|---|---|
| `npm run build` | `dist/`: `tickwave.js`, `tickwave-chart.js`, `tickwave-load.js`, `tickwave-worker.js`, `tickwave.wasm`, protocol decoding's `tickwave-decode-worker.js` and `tickwave-decode.wasm`, the converter's `tickwave-convert-worker.js` and `tickwave-convert.wasm`, the dev page's `dev-loader.js`, the browser tests' `e2e-decode.js`, and the site |
| `npm run generate` | the files the tests generate rather than commit (below) |
| `npm run typecheck` | `tsc` over the sources, tests and scripts |
| `npm run lint` | oxlint over the same, for a promise that nothing awaits or catches. One left running on purpose is marked with `void` |
| `npm test` | the unit tests, with Node's test runner. The converter's compare its output with the CLI's, which they run through `cargo`, or as the built one that `TICKWAVE_CLI` gives the absolute path of. Those of the readouts, times, value scale, time axis, columns and probes read their fixed cases from `testdata/view/`, which `crates/view`'s tests read too |
| `npm run site` | tickwave's site into `dist/site/`, from `site/` at the repository's root (below) |
| `npm run e2e` | generates, then runs Playwright in Chromium and Firefox; screenshots go to `screenshots/` |
| `npm run check` | typecheck, lint, unit tests, build and e2e, in that order |

The browser tests run against `e2e/server.ts`, which serves `web/` twice: on port 8124 it honours
HTTP Range, and on 8125 it ignores it. It logs every request, a worker's included, so a test can
check what was fetched.

The dev page's stress cases and one unit test need the ignored `fixtures-local/`, which
`scripts/fixtures.ts` writes from the Escapement Project's captures, outside this repository.
`--exports` names the folder of Saleae exports, one folder per capture, `--energy` names verge's
energy CSV, and `--converted` the folder of converted recordings. The script skips what it isn't
given, and says so, and the test skips without it.

## The site

tickwave's site lives in `site/` at the repository's root, and `scripts/site.ts` builds it into
`dist/site/`, as `npm run build` does too. The site is static and every URL in it is relative, so
it works under any path, such as `/tickwave/` on GitHub Pages. The one exception is the project's
shared header, whose places lead to the project's other pages at the published site. In it,
tickwave's own place gives way to its group: tickwave's pages beside its name, with the page shown
marked. The site's pages:

- `index.html`, tickwave's overview, laid out as the project's product pages are: its mark and
  name, a live inset beside them, then a section for each part, each leading to its doc. It cites
  the committed fixtures as a project page would, with references, an inset and two views
- `open.html`, the viewer: a recording by its address (`?src=`, `?annotations=`) or from files, or
  a capture from files, converted in a worker by `tickwave-convert.wasm`, saved and shown
- `docs/index.html`, the docs, each with what it covers, and their search
- `docs/getting-started.html`, rendered from `site/docs/getting-started.md`: from a recording in
  the browser to a decoded item cited, then the command line
- `docs/viewer.html`, rendered from `site/docs/viewer.md`: reading a recording in a view
- `docs/native-viewer.html`, rendered from `site/docs/native-viewer.md`: `tickwave-viewer`, the
  desktop app
- `docs/elements.html`, rendered from this file's "The elements" section
- `docs/charts.html`, `docs/format.html` and `docs/annotations.html`, rendered from `CHARTS.md`,
  `FORMAT.md` and `ANNOTATIONS.md`
- `docs/converter.html`, rendered from `site/docs/converter.md`
- `docs/worked-example.html`, rendered from `site/docs/worked-example.md`: a published capture's
  citations, checked from the command line and in the viewer
- `docs/decoding.html` and `docs/egui.html`, rendered from `DECODING.md` and
  `crates/egui/README.md`, for program and decoder authors
- `docs/architecture.html`, rendered from `ARCHITECTURE.md`: the crates, and how a recording
  reaches the screen
- `docs/building.html`, rendered from the repository's README, its "Building and testing" section

A doc's links are written to work on GitHub, and `scripts/site.ts` turns each into the site's own. A
link to another document names its file, relative to the one it's in, such as
`../../web/README.md#loading` in `site/docs/`. A link to the overview, the Open page or a file the
site serves gives its published address, such as
`https://escapement-project.github.io/tickwave/open.html`, and becomes a relative link. A link to a
file, a heading or a page that isn't there stops the build. In the address of a release's files,
`vX.Y.Z` becomes the version built. A Mermaid diagram, which GitHub draws, becomes a link to its
document there.

The docs follow the project's docs, in the markup the site's `design/README.md` gives ("A product's
docs"), so they read and work as Verge's do. `scripts/site.ts` writes `docs/search.json`, the
search's index, to that README's definition of a section ("The search index").

`scripts/highlight.ts` colours the docs' code blocks with Shiki as the site is built. Catppuccin's
rules decide which parts of the code share a colour, and each colour is one of the project's code
roles in `tokens.css`, such as `--code-string`, with comments and punctuation in `--ink-2`. So the
code follows the page's day or night face. A block marked `text` is output, and stays plain. A
block in a language the script doesn't list stops the build until the language is added or the
block is marked `text`.

`site/tokens.css`, `site/fonts/`, `site/favicon-tickwave.ico`, `site/dial.svg`, `site/tickwave.svg`
(tickwave's mark, on the overview's plate) and `site/tickwave-mark.json` (its motion) are copies of
the design system's files. `site/base.css`, `site/header.html`, `site/footer.html`, `site/face.js`,
`site/header.js`, `site/copy.js`, `site/mark.js`, `site/doc.css`, `site/doc.js` and `site/search.js`
are copies of the project's shared header, footer, base sheet, Copy buttons, the marks' motion, and
the docs' sheet, frame and search. Check them all from the site repository with:

```sh
uv run design/build.py --check ../tickwave/site/tokens.css ../tickwave/site/fonts/* \
    ../tickwave/site/favicon-tickwave.ico ../tickwave/site/dial.svg ../tickwave/site/tickwave.svg \
    ../tickwave/site/tickwave-mark.json ../tickwave/site/base.css ../tickwave/site/header.html \
    ../tickwave/site/footer.html ../tickwave/site/face.js ../tickwave/site/header.js \
    ../tickwave/site/copy.js ../tickwave/site/mark.js ../tickwave/site/doc.css \
    ../tickwave/site/doc.js ../tickwave/site/search.js
```

## The data source

`src/source.ts` is the renderer's only view of a recording. Every method is async, but the
renderer never waits on one: it draws the data it has, and redraws when more arrives. Channels are
indices into `info().channels`, and ticks are integers below 2^53, counted from the capture's
start.

- `info()`: the timebase in ticks a second, the length, the title, the download size, and each
  channel's name, kind and end tick. An analog channel adds its unit, first tick, sample period,
  sample count, the value of one code step (null for a source that stored floats), its range, and
  the samples it lost before its first and after its last.
- `edges(channel, start, end)`: the level at `start` and the edges in `[start, end)`.
- `overview(channel, start, end, maxBucket)`: the coarsest level no coarser than `maxBucket`, or
  null when there's none, and the renderer then reads edges or samples. With no limit, it's the
  channel's coarsest level, which a first draw takes from the footer alone.
- `samples(channel, start, end)`: an analog channel's values. Sample i sits at
  `first + floor(i × period)`.
- `prefetch()`: the footer, ahead of a view.

A channel with more than 64 gaps or breaks keeps them out of `info()`. It says `paged` instead,
and each answer for it carries, as `listed`, the ones its span needs, so the renderer draws each
answer's span with them.

A loader reads the recordings at the URLs it accepts (`registerLoader`), and every element on the
page shares one source per URL.

## Reading `.tickwave` files

`tickwave.js` registers a loader for `.tickwave` URLs, in any case, and for local files made into
URLs with `registerFile(file)`. A loader registered later is asked first. While the page loads, a
URL no loader takes waits for one; after that, it's refused (`TickwaveNoLoader`). Each recording is
opened once, in the page's one worker, which compiles the WASM module once and gives each recording
an instance of its own.

- The footer comes first, by HTTP Range: the file's last 32 KiB (`bytes=-32768`), then the rest of
  the footer if it's longer. It holds the header, the top of each channel's index, and each
  channel's strip, its coarsest overview level. So a view draws from the strips of the channels it
  shows while the rest comes.
- Each channel has blocks, an overview and an index of its own. For the span a view shows, and a
  span's width either side, a view reads each of its channels' index pages, then the overview
  blocks or blocks they place, by Range. A long gap or break list is in pages too, read only for
  the span. Reads asked for together, as a view's channels' are, that lie within 512 bytes of each
  other share one request, and a read inside the first isn't fetched again.
- Where a digital channel's level wasn't known (a gap), or an analog channel's instrument lost
  samples, the row is shaded and the trace breaks: between runs, before the first sample and after
  the last. A pause only breaks it. A view spans the samples lost at either end. A derived channel,
  such as power from current and voltage, reads as an analog channel after the stored ones.
- An answer of 200 instead of 206 has the whole file. Chromium can bring one about by itself, where
  its cache holds part of an older version. So the worker stops one longer than 32 KiB and asks
  again, past the browser's cache. A file sent whole again is kept, and every later read is served
  from it.
- A 206 with a `Content-Encoding` is refused, because its ranges count bytes of the compressed
  stream.
- An answer from another file than the one read is refused (`TickwaveChanged`). What tells the two
  apart is the file's size and its end, whose footer names the content. An `ETag` or a
  `Last-Modified` only says that the file may have changed: GitHub Pages gives every file new ones
  with each publish, and copies on several servers behind one address each have their own. So where
  an answer comes under a version the worker hasn't met, it reads the file's end again. The same
  bytes make the version they came under a known one. If that isn't the answer's, the worker asks
  for both again. After twelve such tries it takes it that no version comes twice there, and accepts
  an answer if the end read after it is the same. The native viewer follows the same rule
  (`crates/viewer/src/http.rs`).
- After a refusal the worker renews the browser's cache, so that reloading the page reads the new
  file alone. A sidecar is asked for anew at each open, since the browser's copy can belong to the
  recording that was replaced.
- A recording that doesn't open though the server answered, as one that seems cut off, is opened
  again, once, past the browser's cache, which can hold part of an older file.
- A request with no answer after 5 s goes out a second time, past the browser's cache, and the first
  answer of the two is taken. Chromium holds a request for an address until the one before it is
  answered, so one lost request would hold up those after it. A read that has brought nothing for
  30 s fails, as the native viewer's does, and the next request for its span reads it afresh.
- An address on the page's own site can lead to a recording on another site. A read from the end
  then fails, as it takes a preflight, and the file is read from its start, as any on another site.
- A local file reads through `File.slice`.
- The recordings on a page keep 192 MiB between them (`src/wasm/instances.ts`). Each may keep up to
  one level, the highest at which they fit, so a small one keeps all it needs and the large ones
  share the rest evenly. Seven eighths of a recording's part hold what it decoded, blocks and index
  pages, and the least recently used goes first. The last eighth holds the bytes it read, so what was
  let go of decodes again without another request while its bytes are still there.
- An instance's memory only grows, and comes back when the instance is dropped. A recording that no
  element has shown for 10 s drops its own, and a view off the page as long lets its decode go, to
  bind it again if it comes back. Where a page's instances take more than twice what the
  recordings may keep, or number more than 64, those used longest ago are dropped too. The worker
  keeps each recording's footer, so the next read makes a new instance without asking for it again.
- A fault inside the decoder ends the read it happens in (`TickwaveFault`), and that recording's
  instance. The next read of the recording has a new one, and the page's others go on as they were.
- An aborted request stops at once. A read it started goes on, and its bytes are kept, so a request
  that takes its place, as a view's next window takes its last one's, finds them there, or shares
  the read while it's under way. Bytes that don't decode are let go of, and the next request reads
  them afresh.
- `configure({ firstRead, maxDecodedBytes, cacheBytes })` changes the first read, the most the
  decoder takes from one block, and how much the page's recordings keep.

The module reads a span through `crates/view`, as the native viewer does, and a bundled sidecar's
annotations with it. A request asks it for an answer; where it lacks bytes it names every range it
can tell it needs, and the worker (`src/wasm/opened.ts`) reads those, hands them in and asks again.
An instance keeps each annotation part it has read, outside `cacheBytes`, and refuses a read that
would take them past 256 MiB; a new instance reads them again when annotations are next asked for.
Each answer for annotations holds all of those read so far, and the page has one list of them for
every element that shows the recording.

`scripts/answers.ts` records what one build answers over a set of recordings, with the ranges and
round trips each answer took, and checks another build against the record:

```sh
node scripts/answers.ts record /tmp/answers.jsonl --web ../../other-checkout/web fixtures/*.tickwave
node scripts/answers.ts check /tmp/answers.jsonl fixtures/*.tickwave
```

For a bundled sidecar's annotations, `cargo run -p escapement-tickwave-format --example annotated --
DIRECTORY`, from the repository, writes recordings whose sidecars break the rules a reader checks.
Of annotations asked for together, a request may also answer as it would after any of the others,
since each finds the parts another has read.

An element's `annotations` attribute names a sidecar's TOML file. The worker fetches it and the
files it includes, each by its name beside that file, while the recording's footer comes, and
resolves them with the Rust core once both are in. Without the attribute, a recording with a bundled
sidecar uses that, read from the file when a view first asks for it. A view draws before its
annotations come, with room kept for their lane, and once they've come, a lane with none on the
channels shown says so. A sidecar's problems go to the console and to a short notice in the element.
Past 100 of them, the console gets the rest in one message. The recording still draws, with what
holds to the rules (ANNOTATIONS.md, "What a reader leaves out"). A `[[decode]]` table that can't run
here is named there too, and the others decode. A sidecar of a later minor version than this reader
knows (ANNOTATIONS.md, "Versions") reads as far as this reader can, and what it leaves out goes to
the console and to the notice too, without a `tickwave-error`. A notice shows a problem before a
note. A notice goes with its cause, so a new recording or sidecar starts without the last one's.

Resolved annotations keep the sidecar's order: the hand-written file's, then each included file's.
That order says which kind a view steps through first, while the lane and the stepping sort by time
themselves. An alias carries `ref`, the generated annotation it names, which the lane then draws
once, as the alias.

## Fixtures

Committed, in `fixtures/`:

| File | What it is |
|---|---|
| `identify-swd.tickwave` | `tickwave convert saleae testdata/saleae/identify-swd --channel digital_3_0=SWCLK --channel digital_3_1=SWDIO` |
| `identify-swd.4k.tickwave` | the same with `--block-kib 4`: nine blocks across its two channels, for edges across block boundaries |
| `identify-jtag.tickwave` | the `identify-jtag-cjtag` export's TCK, TDI and TMS (`digital_4_0`, `_4_2`, `_4_3`), converted, then written again with its finest overview level at 2^12 by `cargo run -p escapement-tickwave-import --example reshift -- <converted> fixtures/identify-jtag.tickwave 12`. The converter gives its channels 2^20 to 2^26 for so sparse a capture; at 2^12, each channel's levels 2^12 and 2^16 sit in overview blocks, a quiet stretch as one run, and its strip is 2^20 |
| `swd50-cut.tickwave` | `tickwave convert saleae testdata/saleae/swd50-cut --channel analog_0=SWCLK --channel analog_1=SWDIO --channel digital_4_0=NRST`: 50 µs of a mixed-signal oscilloscope's analog inputs as 12-bit codes, in an 11 ms capture |
| `session50-cut.tickwave` | `tickwave convert saleae testdata/saleae/session50-cut --channel analog_0=SWCLK --channel analog_1=SWDIO --channel digital_4_0=NRST`: 50 µs of the same oscilloscope's analog inputs during an SWD session, its probe writing and the target acknowledging each write, as 12-bit codes. The site's analog example |
| `energy.tickwave` | `cargo run -p escapement-tickwave-format --example energy -- web/fixtures`, from the repository: a synthetic recording with V and I samples, a range flag, `under_range` and a DIO lane, as verge's energy captures have when they record a DIO pin, and nothing from a capture. V and I as 32-bit integer codes in mV and nA every 960 ticks at 96 MHz, with a loss and a pause; P derived from them; `range`, `under_range` and DIO0, which has a pulse at tick 0 and a gap; markers bundled into the file; six short blocks of V and of I, as a recorder flushing every 5 ms leaves them |
| `unavailable.tickwave` | `cargo run -p escapement-tickwave-format --example unavailable -- web/fixtures`, from the repository: channels a reader of this version can't read, kept in their places (FORMAT.md, "Unavailable channels"). V requires a feature and E states a codec, neither defined; P is derived from V, and Q requires the feature itself; I, J, D and S = I − J read. Seven annotations bundled: two name V or E, and of two with one id, the first starts past the length |
| `burst.tickwave` | `cargo run --release -p escapement-tickwave-format --example burst -- web/fixtures`, from the repository: an hour at 1 GHz, idle but for an edge every 10 s, and on D a burst of 20,000,000 edges 2 ticks apart from 30 minutes and a tick, far denser than D's finest overview level. For a row's bound on the edges it reads, and the period figures of a span with more periods than distinct ones |
| `phased.tickwave` | `cargo run -p escapement-tickwave-format --example phased -- web/fixtures`, from the repository: analog samples whose places fall between ticks (FORMAT.md, "Times"). A every 5/2 ticks with a declared phase of 3/4 of a tick, then a break with a phase of its own, 1/4; B every 5/2 ticks with none; D, digital |
| `identify-swd.annotations.toml` | the hand-written sidecar for `identify-swd.tickwave` |
| `jtag-dap.recipe.toml`, `cjtag.recipe.toml` | the recipes `crates/decoders/tests/expected.rs` runs over the decoders' synthetic fixtures, `testdata/decoders/jtag-dap.tickwave` and `cjtag.tickwave` |
| `roles.annotations.toml` | another hand-written sidecar for `identify-swd.tickwave`: a stored view, probe and target declared as the SWD decoder declares them, and a third role with colours and a dash of its own, painting four turnarounds |
| `identify-swd.tickwavefx` | the in-memory route's fixture, cut from the same export by `scripts/extract-fixtures.ts` |
| `figure1.chart.json`, `evidence.chart.json`, `wire.chart.json` | chart data: the landing page's Figure 1, with NXP's points past 20 MHz and the limit from the measurements page's SWD write chart; a chart whose points name annotations; and the 2026-11-04 request-clock chart |
| `crafted/` | recordings built to break a reader that trusts what a file states; its README says what each states |
| `zip/` | zips as the tools people use write them, for the Open page and the zip reader; its README says what each holds, and `make.sh` writes them |

`scripts/generate.ts` generates the rest, which isn't committed. It writes `identify-swd.swd.jsonl`,
the SWD decoder's annotations of `identify-swd.tickwave` with its `recording_id`, which the TOML
files include. Where the converter is built, it writes `identify-swd.bundle.tickwave` and
`roles.bundle.tickwave`, the recording with each sidecar bundled. It also writes, where the
converter is built, `swd-long.tickwave`: 48 ms of synthetic SWD converted from a VCD in blocks of 4
KiB, 381 KB, so that its blocks lie past an open's first read. From another VCD it writes
`uart.tickwave`, a UART's two directions at 115,200 baud: two lines of text on TX, and an answer on
RX with one framing error in it. From a third it writes `i2c.tickwave`, a synthetic I2C bus at 400
kHz: a memory's text read back, a sensor that holds the clock, an address nobody answers and a byte
refused. From two more it writes `spi.tickwave`, a flash on four data lines, and `octal.tickwave`,
one on eight: an ID, and text read on one line and on all of them. And it writes decode records into
recordings with
`tickwave decode --record`: `decoding.record.tickwave` with `decoding.bundle.tickwave`'s own table,
`swd-long.record.tickwave` with SWD, and `jtag-dap.record.tickwave` and `cjtag.record.tickwave` with
the recipes above. `swd-longer.record.tickwave` is 384 ms of the same SWD, 2.9 MB, which a find in
the List reads in several pieces. For persistence views it writes `persistence.bundle.tickwave`,
`swd-long.tickwave` with an SWD table and three views bundled, and
`persistence-analog.bundle.tickwave`, the overlaid rails of `overlaid.tickwave` with two.

`scripts/swd-annotations.ts` decodes SWD in a `.tickwave` (through the same WASM code, in Node) or a
`.tickwavefx`: line resets, the JTAG-to-SWD select, and each transfer with its request, acknowledge
and data. It paints who drives SWDIO, and its file's first line declares the two roles: `probe`
("probe drives") and `target` ("target drives", a pixel heavier).

### `.tickwavefx` files

The dev page's in-memory route, `src/memory-source.ts`, serves `.tickwavefx` fixtures, with an
artificial delay on request (`?latency=MS`). It computes their overview at the levels FORMAT.md
gives a file whose finest level is 2^12. `src/fixture-file.ts` reads them, and its opening comment
gives their layout.

The dev page's stress sections read these by default. `dev/?stress=tickwave` switches them to the
same captures converted to `.tickwave`, which `scripts/fixtures.ts` links into `fixtures-local/`.

## The elements

tickwave puts a capture into a web page with three custom elements. `<tickwave-view>` shows a whole
recording, and `<tickwave-inset>` shows one annotated stretch of it, magnified. `<tickwave-ref>`
turns a phrase in the text into a reference, so pointing at it opens an inset beside the text, or
rings a chart's points. A fourth, `<tickwave-chart>`, in a module of its own, draws measurements
against a setting. None of them answers a key held with Alt, Ctrl or Cmd, because those are the
browser's, such as Alt with an arrow to go back or forward.

Here is a page that uses all four, with its recording, the recording's sidecar of annotations and
the chart's data beside it:

```html
<!doctype html>
<title>A debug probe's first read</title>
<script type="module"
  src="https://escapement-project.github.io/tickwave/vX.Y.Z/tickwave-load.js"></script>

<tickwave-view id="capture"
  src="identify-swd.tickwave"
  annotations="identify-swd.annotations.toml"></tickwave-view>

<tickwave-inset
  src="identify-swd.tickwave"
  annotations="identify-swd.annotations.toml"
  annotation="dpidr-read"></tickwave-inset>

<p>The probe first <tickwave-ref for="capture"
  annotation="dpidr-read">reads the debug port's ID</tickwave-ref>.</p>

<tickwave-chart src="figure1.chart.json"></tickwave-chart>
```

- `<tickwave-view>` shows the recording's title and facts, with an Open button. Open, it's the
  viewer.
- `<tickwave-inset>` draws the span of the annotation `dpidr-read`, with its label and a reading.
- `<tickwave-ref>` cites the same annotation from the text. Point at the phrase, and an inset of it
  opens beside the text. Click it, and the view `capture` opens there.
- `<tickwave-chart>` draws the measurements in its data file.

The script loads each element's module as the reader nears one ([Loading](#loading)).

### Loading

Each [release](https://github.com/Escapement-Project/tickwave/releases) puts the elements' files on
tickwave's site, in a directory named after its version. Link its stylesheet and one module from
there, and the three elements are defined:

```html
<link rel="stylesheet" href="https://escapement-project.github.io/tickwave/vX.Y.Z/tickwave.css">
<script type="module" src="https://escapement-project.github.io/tickwave/vX.Y.Z/tickwave.js"></script>
```

A published directory never changes, and its `SHA256SUMS` lists each file's SHA-256 digest. To serve
the files from your own site instead, unpack the release's `tickwave-web-vX.Y.Z.zip` there and link
the two from its folder. The snippets below leave the address out, as for files beside the page.

`tickwave.js` reads recordings through a decoder in a worker. The first time a page needs a
recording, it loads `tickwave-worker.js` and `tickwave.wasm` from beside itself, so keep the three
files together. They can be on another site, such as a release's directory on tickwave's site, as
long as that site sends them with `Access-Control-Allow-Origin`, as GitHub Pages does. The worker
then starts from a small script the page makes, which imports `tickwave-worker.js` from that site.
That way, a page opened from disk can load them from a site, and its recordings too, by their full
URLs.

Protocol decoding has a worker and a module of its own, `tickwave-decode-worker.js` and
`tickwave-decode.wasm`, which sit beside `tickwave.js` too. A page only loads them when it first
decodes a recording or shows a persistence view. It starts that worker the way it starts the
decoder's, so they can be on another site as well. DECODING.md, "In the browser", says how it reads
a recording.

Or a page loads `tickwave-load.js`, from the same directory, and the elements load as they're
needed:

```html
<script type="module" src="tickwave-load.js"></script>
```

The loader defines nothing itself. It imports `tickwave.js` from beside itself once the first view,
inset or reference comes within 600 px of the window, and `tickwave-chart.js` once the first chart
does, and elements a page adds later load the same way. So a page names its version once, in the
loader's address, and loads nothing until the reader nears an element. Until then, a reference
reads as its text.

The loader also puts `tickwave.css`'s rules (below) first in the page's head, so a closed view and
a chart hold their room before they're defined. The rules have no specificity and come before the
page's own, so any rule of the page's wins, even one with no specificity. They arrive when the
loader runs, once the page is parsed, but a page that links `tickwave.css` in its head has them
from its first frame.

A page with a Content-Security-Policy has to allow `'unsafe-inline'` in `style-src`, for the styles
in the elements' shadow roots. The decoder needs `'wasm-unsafe-eval'` in `script-src` of the policy
its worker runs under, and so does protocol decoding. On the files' own site, that's the policy
sent with `tickwave-worker.js` or `tickwave-decode-worker.js`, if there is one. When the files are
on another site, it's the page's policy, which then also has to allow `blob:` in `worker-src`, and
that site in `connect-src`.

Recordings are fetched by byte range: the footer first, then only the channels and the span a view
shows. A server that ignores ranges still works, as long as it sends the whole file. A recording on
another site needs that site to send `Access-Control-Allow-Origin`, as GitHub Pages does. The
decoder then asks for the whole file, and stops the read once the answer gives the file's size, so
a recording larger than the first read, 32 KiB by default, takes one more request to open.

When a recording is replaced on its server while a page shows it, the page stops reading it, and the
element's notice says to reload the page. The page looks into it where an answer shows another size,
`ETag` or `Last-Modified` than before. For a recording on another site, a browser shows the page
only `Last-Modified`, unless that site also sends
`Access-Control-Expose-Headers: Content-Range, ETag`. If it sends no date and exposes neither, a
recording of any size can take another's place there without the page noticing, and the view can
draw the new one's samples beside the old one's. A recording published again as it was stays
readable, and so does one with copies on several servers, each with an `ETag` and a date of its own.

A page that shows a closed view can write the view's title and facts into it. The view then lays
out before `tickwave.js` has loaded, and keeps its height once it has:

```html
<link rel="stylesheet" href="tickwave.css">
<tickwave-view src="reads.tickwave">
  <span slot="title">SWD reads</span>
  <span slot="facts">524 ms; 2 channels: SWCLK, SWDIO; 4.7 KiB</span>
</tickwave-view>
```

`tickwave.css` lays out a view that isn't defined yet the way the view lays out its summary: from
the two spans, with an empty cell where the button goes, and, on a view with `download`, where the
download links go too. That's what the reader sees without scripts. Put nothing else inside the
view. The sheet's rules carry no specificity, so any rule of the page's wins, and that's why the
page should leave the view's `display` alone: the sheet sets its own.

### `<tickwave-view>`

A whole recording. Closed, it shows the recording's title and, under it, the recording's length to
three significant figures, its channels and its size, with an Open button beside them. A view of
some of the channels names those out of the recording's, as "2 of 3 channels: TCKC, TMSC", and
gives the length they span. Once it scrolls into view, it fetches the recording's footer and, where
the page names no channels, the stored view a sidecar or a bundle may give, and nothing else. Open,
all of that stays, and the button reads Close. Below it come the time axis, a row for each channel,
the annotations above the rows, and a readout under the rows. The button keeps the focus, and names
its recording to a screen reader.

A page can write the title and the facts itself, as spans with `slot="title"` and `slot="facts"`
(see Loading), and the view shows the page's text in place of its own. Once the footer is in, it
compares the two, taking any run of spaces as one, and warns in the console of each that differs.
Where the page names no channels and the recording has a sidecar, named or bundled, the facts count
the channels its stored view names. So the view reads that first, and only then fills in its own
facts, compares, and sends its summary. A sidecar that doesn't read leaves the facts on every
channel. The view shows the first 1,000 characters of a longer title. `summary` gives it whole.
`summary` and the `tickwave-summary` event say that the view has compared, so a page's check can
tell a match from a view whose footer never came.

| Attribute | Means |
|---|---|
| `src` | the recording's URL |
| `annotations` | its sidecar's TOML file. Without it, a recording with a bundled sidecar shows that |
| `channels` | the channels to show, by name, in order: the names with spaces between them (`"SWCLK SWDIO"`), or a JSON list of them, which a name that holds a space needs (`'["CLK", "I (verge)"]'`). A name that starts with `[` goes in a list too. Without it, those the sidecar's stored view names (ANNOTATIONS.md, "The stored view"), or else all of them. The view then goes as far as the furthest of them ends |
| `window` | what an open view shows first: two times (`"317.8 ms 318.0 ms"`), an annotation's id, or a decoded item's citation. A text that's none of these changes nothing, and the view's notice says so, as it says that a window starts past the recording's end. Without it, the stored view's span, or else the whole capture |
| `open` | open the view |
| `series` | a series name, such as `verge`: the traces take `--series-verge`. Lower-case letters, digits, `_` and `-`, starting with a letter. Without it, or where the page doesn't set that, the stored view's colour on the page's face, or else ink |
| `download` | a Download control in the summary: a link to the recording, or, with `annotations`, a button that lists the recording and its sidecar's files to download (below) |
| `values` | `fit`: each analog row's scale fits the values in view, and follows them as the window moves or data arrives. The scales take no wheel, pinch, drag, double click or key, and aren't Tab stops; a drag on a trace moves along the capture only, and Fit the whole capture fits time only. Without it, or with any other value, the scales take the gestures below. Set or removed at any time; removed, each scale keeps the range it shows |
| `wheel` | `zoom`: the plain wheel over the plot zooms at once, with no press first, for a page whose reader came for the view. Over an analog channel's value scale it zooms the values, and over the other names at the left it still scrolls the page. Without it, or with any other value, the plain wheel zooms once the reader has pressed in the plot (below) |
| `shaping` | the reader can move, trim and reorder the channels, as on the Open page ([Shaping a recording](#shaping-a-recording)). Without it, there are no grips or bars, and no room kept for them |
| `persistence` | the id of one of the sidecar's persistence views, to show in place of the timeline (below). Set, changed or removed at any time; removed, the timeline is back as it was |

Times in attributes are a decimal with a unit (`s`, `ms`, `us`, `ns`, `ps`), or a whole number of
ticks.

A sidecar's stored view applies once its sidecar is in: the view opens on the recording's footer,
then shows the stored channels and span. A bundled recording opened with no `annotations`,
`channels` or `window` reads its bundle first, and draws its first frame in the stored view, so a
downloaded file looks the way its page showed it.

With `download`, a Download control sits beside Open, in its look. Where the view has no
`annotations`, it's a link that saves the recording as served, so a bundled file carries its
sidecar. Where it has, it's one button, "Download ▾", that opens a list over the page, under the
button. The list holds a link to the recording, then one to each file of the sidecar: the
hand-written file first, then each file it includes, in its order, each under its own name. Press
the button again, or Escape, and the list closes, and so does the focus going anywhere else. The
list takes the focus at its first link, and the arrow keys move along it. Escape gives the focus
back to the button, and the down and up arrows on the button open the list at its first or last
link. Each control is named for its recording to a screen reader, as Open is: "Download SWD reads",
"Download SWD reads, or its annotations", and in the list "Download swd.jsonl, from the annotations
of SWD reads".

![A closed view of identify-swd.tickwave with its sidecar named and download set: its title and facts, with Download ▾ and Open beside them, and the list Download ▾ opens under its button: identify-swd.tickwave, then the hand-written identify-swd.annotations.toml, then identify-swd.swd.jsonl, which it includes](../site/docs/img/elements/download-day.webp)

Nothing is fetched until a link is clicked, with one exception: the list reads the hand-written
file for the files it includes when it first opens, unless the view has read the sidecar already.
If that file doesn't read, the list offers it alone and says why. A browser only takes a link's
file name for a file on the page's own site, so one on another site downloads under the name its
server gives it, or opens in the tab. A local file the page registered downloads under its own
name, and lists the sidecar files it was registered with, under theirs. A merge preview, which no
file holds, has no links.

The reader zooms with Ctrl or Cmd and the wheel, a trackpad pinch, or two fingers. Once they've
pressed in the plot, the plain wheel zooms too, until the pointer leaves it. Before that it scrolls
the page, so a view doesn't trap a reader scrolling past it, and the view says how to zoom. Shift
with the wheel, a sideways swipe, a drag or the left and right arrow keys move along the capture,
an arrow by an eighth of the span shown, or half of it with Shift. With the view focused, the up
and down arrows, or plus and minus, zoom in and out. Home shows the whole capture, or all of the
channels the view shows, with each analog channel's whole range. The toolbar's ⋯ menu, beside
Panel, does the same three as Fit the whole capture, Zoom in and Zoom out, each naming its key.
Escape clears the cursors and the selection, and so does Clear, at the end of the readout's first
line while either is placed. Where the keyboard brings the focus to the plot, the plot shows these
keys over itself for a few seconds, or until a key is pressed there, and its accessible name gives
them too.

A zoom step, and an arrow key's move, eases into place over about 150 ms, and the rows read for
where it goes at once. The decoded tracks, and the decode's paint on the wire, ask for where it goes
at once too, and outside that window they keep what they drew until the view is there. A key
pressed during an ease goes on from where the last one was going, and the view eases there from
where it's drawn, so a held arrow key glides. A reader who prefers reduced motion sees each step
jump there. So does any reader while the view's last three draws each took longer than a frame at
60 Hz, and an ease under way then ends. A drag, a swipe and the wheel move the view at once, and so
do Home, Fit and stepping to an annotation. A window the page sets ends an ease there, unless it's
the window the ease is going to.

Over an analog row's scale, Ctrl or Cmd with the wheel, or two fingers, zoom its values about the
pointer instead. A drag moves them, and a double click fits them to the values in view. A scale
takes the focus, and then up and down move it, plus and minus zoom it, Enter fits it and Home shows
its whole range. Once a row's values are zoomed in, a drag over its traces with a mouse or a pen
moves them too, as well as along the capture. With `values="fit"`, a scale takes none of these.

An analog row's whole range is the least and greatest value in its channel's coarsest overview,
which are those of all its samples, so the row reads that overview first. The plot draws nothing
until every analog row's overview has landed, come back empty or failed, so that each scale is in
place from the first frame. When the channels shown change,
it keeps its last frame until the new rows' overviews are in. A channel with no overview, as in a
merge preview whose recording's ticks don't fall on whole merged ticks, shows its name alone, with
no scale, until the view has read all of it, and then its scale too. The names column keeps room for
the widest label an analog channel's unit can take, such as "−888.888 MV", whatever range its scale
shows, so a zoom or a move of a scale, a fit or data arriving leaves the plot where it is. A
channel's name that the names column can't hold squeezes to fit it, to no less than 55 % of its
width. Past that it's cut with an ellipsis, and left off where fewer than six characters would
show. A name of six characters or fewer, which no cut can shorten, squeezes to 45 % of its width
before it's left off.

A scale's labels never carry a digit finer than its channel's resolution: one code step of an `int`
channel, or the step of a derived channel of two `int` channels (FORMAT.md, "Derived channels").
At the channel's whole range they sit at its two ends, its least and greatest values rounded out
to steps no finer than that, so a channel that holds 100 mV all through at a 1 mV step reads
100 mV to 101 mV. Zoomed or fitted, they sit at round values inside the range, on a step no finer
than the channel's: two, one where only one such value falls inside, and none where none does. A
float channel has no step, and its labels follow its range alone.

Where the recording's sidecar overlays channels (ANNOTATIONS.md, "Overlays"), the view draws each
overlay in one row, at the place of the earliest of its channels the view shows, and
`<tickwave-inset>` draws the same rows. `channels` chooses among them as among any channels: one
it leaves out leaves the row, and an overlay with one channel left draws it in a row of its own.
No attribute declares an overlay. The sidecar does, so a recording downloaded with its sidecar
bundled shows the same rows wherever it's opened. The names column gives the row's label, or its
channels' names joined by " / ", then a key of each trace's line and name, its swatch at least one
whole period of the trace's dash. The traces draw in the overlay's order, each over the ones
before it. A trace takes the page's `--series-<name>` where the sidecar names its series, else the
sidecar's `traces[].colour`, else one by its place in the list: the first the colour its channel
would draw in a row of its own, and the rest `--ink-2`. Its dash is the sidecar's, else solid in
the first place and `--dash-overlay-2` to `--dash-overlay-4` in the second to fourth (Styling,
below). Traces on one scale share one set of labels. On scales of their own, each trace's labels
give its range's two ends, stacked beside its swatch, and the names column keeps room for the
widest. The row is never shorter than its names column needs.

Over an overlaid row, the label reads every trace, each on a line of its own after its key, and
marks the point read on each in ink. Its scale takes the gestures above: traces on one scale move
as one, and scales of their own move together, each trace by the same share of its own range. A
double click or Enter fits each trace, Home shows each one's whole range, and with `values="fit"`
each trace follows its own values. A range or a height the reader sets stays when the page shows
another set of the overlay's channels.

A mouse over a row reads it at the pointer. An analog channel gives the value of the sample there
in a label, or the smallest and largest value where one pixel covers several samples. The point
read is marked on the trace in ink, with a dot on the sample or a bar over the range. On a digital
channel, two spans mark the pulse there: one between its edges for its width, and one over its
period to the next edge the same way. A label under the pulse gives its duty, its frequency and
1/width, which is the width's reciprocal as a rate, so one UART bit's gives the baud rate. The
width and the period sit on their spans once the row is tall enough for them, and until then the
label gives them too, with the pulse's level.

A pulse's edges can lie far past what the row has read, as on a quiet line zoomed in close. Once
the pointer rests, the view finds them through the overview, and reads just those. Moving within
the pulse lets the search go on, and once they're found, the pulse reads at once anywhere in it.
Where one pixel holds several edges, the label gives their count and how much of the pixel's time
was high, and asks for a closer look. Read from the overview, it leaves the time high out where the
pixel meets a gap, or an end of the channel's data. In a pause, an analog channel has no label.

The label sits beside the row it reads, towards the middle of the rows, so it never covers the wave
there, and the row is washed and its name drawn in ink. A measured pulse's label is centred under
the pulse, and any other sits beside the pointer, to its left where there's room. A row at least
three times as tall as the longest label it can show (six lines for a digital channel, one for an
analog one) isn't washed. The label sits inside it instead, beside the pointer, clear of what the
row draws, or beside the row where nothing is clear. Where there's no room for its lines, the label
goes on one line, or over the time axis. It stays on the part of the view on screen, and hides when
the page, or a box the view sits in, scrolls.

Each row's lower edge, in the names column, is a handle that sets the row's height. Drag it, or
focus it and press the up and down arrows (Shift for bigger steps). Home and End give the row its
least and greatest height, and Enter or a double click its default. The view grows and shrinks with
its rows, and another recording starts every row at its default height.

Give the view a height, or a box that gives it one, and the rows share what they leave of it: a
digital row up to 84 px and an analog one up to 320. A row whose height the reader has set stays as
it is, and as they set it, so do the rows over it. A click or a drag under the rows does what it
does on them.

A click places cursor A, and the next click cursor B. A tap does the same, and until B is placed,
the readout's first line after a tap says the next tap places B. With the view focused, Enter
places them at the middle of the view. On a view with decoded tracks, Enter selects the decoded item
under cursor A instead, the highest track's first, and opens the panel, placing A at the middle
first where there's none, and the stepper's ‹ and › go on from that item. Where a track counts its
items there, Enter zooms in on them first, as a click on the column does. Shift+Enter places cursor
B at the middle of the view, or A where none is placed, on any view. A click's cursor snaps to an
edge within 6 pixels on the row clicked. A click on the annotation lane, between its notes, places a
cursor too, on no row's edges.

A drag that starts within 4 pixels of a cursor's rule, or on its flag in the axis band, moves the
cursor. It snaps as a click does, to the edges of the row the pointer is on, and on the axis band to
those of any row. Escape puts it back. A finger takes only the flag, within 14 pixels, as it pans
over the rows. `tickwave-cursor` fires as the cursor goes, and the readout follows, read out only once
it's let go. The panel's List of what lies between the cursors waits for that too.

With the view focused, `.` and `,` take cursor A to the next edge and the one before, and `>` and `<`
cursor B. They go along the digital channel a cursor was last placed or dragged on, or the first one
shown, and with the focus on a row's lower edge, along that row. The plot names the channel as it
changes. A step starts from the cursor, or from A where B isn't placed, and from the middle of the
view where that isn't in it. The view pans to an edge outside it. The search reads the overview
first, so a long quiet stretch downloads little.

A cursor's time in the readout is a button (`::part(cursor-time)`) that turns into a box in the same
place. Enter takes a time such as `12.4 ms`, or a number alone in the unit the time had, moves the
cursor there and pans to it. The box stays, with `aria-invalid`, for what isn't a time or lies
outside the capture.

The readout gives both cursors' times, the interval between them, and each analog channel's value
at each. That value is the sample whose time holds the cursor, to the digit one code step carries.
Where samples were lost or the instrument paused there is none, and the readout shows a dash. Where
the recording gives the channel no unit, its line says "no unit". The readout also gives each
digital channel's pulse at cursor A, with the figures the pointer gives. With B placed, it gives
how far each analog channel's value at B lies from its value at A, to the coarser of the two
readings' last digits, and each digital channel's periods between the cursors, with the figures a
selection gives for one channel (below). A period that ends on the later cursor counts. From the
view's first layout, the readout keeps room for cursor A's line, with Clear and a tap's words. The
lines a cursor or a selection adds under it grow the readout the first time they come, and it keeps
the most it has been, so after that no readout, and no Clear, moves anything under the view. In a
view the page gives a height, that first line comes out of the plot's.

A drag along the time axis that doesn't start on a cursor's flag, or a Shift-drag anywhere on the
plot, selects a span, and a plain drag
on the plot moves along the capture. A Shift-press that moves less than a drag's few pixels is a
click, and places a cursor. As the pointer comes onto the axis, the plot says that a drag there
selects, until the reader has selected there once on the page. A plain drag that can't move, with
the whole capture shown, says that Shift-drag selects. On a touch screen, two taps place A and B,
and the List can list the span between them (below).

The readout gives the span's length and each channel's edges in it. For one channel, it gives the
periods' count, minimum, median and maximum, and the running clock. The running clock is the mean
of the periods inside Tukey's fences, as the sidecar's measures define it, so it keeps a clock's
jitter and quantisation, and drops pauses. The figures come from a count of each distinct period,
so their memory grows with how many different periods the span holds, not with how many periods it
holds. Past 2,097,152 distinct periods, far more than a clock's, the count, minimum and maximum
stay exact. But the median is null (the readout shows a dash in its place), and the running clock
is the mean of every period, the pauses included, and the note says so. `tickwave-select`'s
`periods` carries the same figures. Its `min`, `median`, `max` and `span` are in the recording's
ticks, and need not be whole: a period is a whole number of its source's ticks, and in a merged or
stretched recording one of those may not last a whole number of the recording's.

Each analog channel has a line of its own: how many samples the span holds, their minimum, mean and
maximum, and their integral over time, which is the charge of a channel in A and the energy of one in
W. A sample counts for as long as it lasts inside the span, and time the recording lost or the
instrument paused counts in neither the mean nor the integral. A channel stored as whole numbers, or
a product of two, keeps sums in its overview, so a span of any length takes few reads. Any other,
which is what most captures convert to, takes every sample of the span. The view reads at most
4,000,000 of them for a selection, shared evenly between the analog channels shown. Past that the
line gives how many samples the span holds, and says how many to select at most, and nothing is
fetched for it. In a preview of a merge, each end of the span is taken to the tick of the channel's
own recording.

With both cursors placed and at rest, the readout has a button, "Every pair like this"
(`::part(pairs-button)`). It finds the digital edge each cursor is on, of the channel the cursor was
put on or else of the first shown with an edge there, and reads every pair of such edges in the
recording, or in the selection. Where a cursor is on no edge, the plot says which. The rule for a pair
is in `crates/view/src/pairs.rs`, which the native viewer reads them with too. The answer
(`::part(pairs)`) opens under the readout's lines and stays as the cursors move. It gives the count,
the least, the median and the greatest time, the pairs under and over a typed limit, those exactly at
it in neither, and the edges in no pair. With a rise or a fall chosen for an end, a line gives the
count and the least time with both, where that finds more pairs. The median is a dash past
2,097,152 different times. The reading goes a stretch of the recording at a time in the worker, and
the first line says how much is read. A figure pressed takes the cursors and the view to its pair,
and the toolbar's stepper then goes through that list, whose first 1,000 it holds. The page scrolls
by a row the toolbar takes for it, so the figure stays under the pointer. While a capture is shaped,
the pairs are those of the shaped channels. The preview of a merge says to save it first.

The stepper at the toolbar's end, a dropdown of kinds, ‹, a count and ›, steps through one kind of
annotation, as "3 of 16". It starts with the kind of the annotation the view opened at, or else the
kind of the sidecar's first annotation. From no place among them, › goes to the first that starts
in the view or after it, and ‹ to the last that starts in it or before it, so from the whole
recording, the first and the last. A decoded item selected that an annotation of the kind names, as
an alias names a session, is the place the steps go on from. An annotation names an open item
only by its citation. Once the end is known, a matching span also counts. The first match in
the chosen kind wins. Clicking an annotation's label shows its span.

While a decoded item is selected that no annotation of the kind shown names, the stepper shows the
item's kind, last among the kinds, and ‹ and › step through that kind's items. Where the window's
items hold no other, they look past the window and select the one they find. The view jumps, at its
width, to the nearest stretch where the row's counts say items start, and on past one that holds
none of the kind. Within counts coarser than the view, as a small recording's decode record keeps
them, and past where the pass has come, each window is twice as wide as the last. Where the
decode's counts say none lies that way, the step is disabled, and where it finds none, the plot
says so and the window goes back. A drag, a zoom or Escape on the plot meanwhile ends the look, and
the window stays where the reader has it. The decode counts a row's items, and a row may hold other
kinds, so a decoded kind shows a dash for its count. Choosing an annotation kind steps through
annotations again. The dropdown is as wide as the widest kind it can show, so the stepper holds its
width as the selection moves.

Where the sidecar has `[[decode]]` tables (ANNOTATIONS.md, "Decoding"), the view decodes the
recording in a worker of its own (Loading, above), and draws a track for each analysis under the
rows, in the tables' order. A track has the rows its decoder lays its items out in, with its name
and its rows' names in the names column. Under an analysis that reads the wire, it also has a row
of its items' parts, named "bits". Where the names column is narrower than the names, as it is on a
narrow page, a row's name fits the column, and the track's name fits the room left of its first
row's name, as a channel's name fits the column (above). Where that room can't show six characters
of the track's name, the first row's name gives way, cut or left off, because the track's name,
which opens its dialog, shows wherever the column holds it. A row with more than one lane, where
its items may overlap, has a bracket down its lanes beside the plot, so a lane under its name reads
as part of that row. An item keeps its lane while it stays in view, and one coming into view takes
the first lane free. Where the window turns from pale to exact, or back, the items are laid out
afresh.

Zoomed out, each row shows where its items start the way a crowded channel shows its edges. A
column where any starts is filled to the row's height, shaded by the rate they start at on the
channels' scale, so a steady run reads as one band. A mark along the row's top shows where any of
them is a condition. A bits row shows where the items start whose bits it draws, since a part
lies inside its item. A decoder of several lines at once has a bits row for each. A row of summary kinds, such as SWD's sessions and groups, keeps its boxes at
every zoom beside the other rows' bands, from the decode record or as the pass hands them over,
wherever few enough fall in the window to stand 3 px apart, and they select as any box does.

Zoomed in, each item is a box with the fullest label that fits. A bits row shows each part in
the colour of the role that drives it, with its value, or with its bits once every cell of its bits
is as wide as a digit's ink and a pixel. A channel on a port that several drivers take turns on,
such as SWD's SWDIO or cJTAG's TMSC, is drawn in the look of the role that drives each part of its
analysis's items. Input that isn't decoded yet is hatched, and lost input is shaded. A track is
shaded the same way from where its decoder broke a rule and was stopped (DECODING.md, "What the host
checks"), and the pointer there says when and why, as the line above the plot does. A condition is
outlined in the attention ink. A window decoded ahead of the pass is pale and dashed, and so is its
paint on the wire. After a change of settings, the window on screen decodes that way at once, and
is exact once the pass has passed it. Where the change keeps the decode record's checkpoints
(below), it's exact at once. A window decoded again fills in a lane at a time: each lane
draws its new items once its own decoder has decoded past the window, the wire's first, and a lane
stacked on it keeps what it drew until its own has.

A recording whose bundle has the tables can lay its tracks out from its first frame, when the page
gives neither `annotations` nor `annotationsText`. A bundle that holds a decode record (DECODING.md,
"Checkpoints and windows") does, whatever `channels` and `window` say, and its tracks draw from the
record. One without a record does only where the page gives neither `channels` nor `window`.
Anywhere else, the tracks join the view once the sidecar is read, as for a sidecar the page names,
and the view grows by their rows.

The pointer on a box, or within a few pixels of one too thin to aim at, washes it and shows its
label and its time. A click or a tap selects its item, outlined in ink, and opens the panel under
the rows, on the tab it was on, and the List and the Text show the item among their rows. Zoomed
out, the pointer on a column where a row's items start washes the column under a zoom-in cursor,
with a tip that says a click zooms in. A click or a tap there zooms in on it until the track draws
those items as boxes. The wash follows the window as it moves under a still pointer, and goes where
the track draws boxes. Where the panel then lies under the screen's foot, as it can on a phone, the
page stays where it is, and the plot says the item's details are below. A double click on a box
zooms the plot to its item, as Zoom to it does (below).

The toolbar's Panel button opens the panel at any time, and puts it away again with the selection
kept, and opening it brings it into sight. Over a recording with nothing decoded, Selected says to
add a decoder with Add decoder… in the ⋯ menu beside Panel, and nothing of decoding loads before
one is added. Under the rows, the panel's content takes its own height, up to
`--tickwave-panel-lines` lines, 24 where the page sets none, read again each time the view resizes.

In a view at least `--tickwave-panel-beside` wide, 1200px where the page sets none, the panel opens
beside the rows instead. It takes a third of the view, from 360 to 480 px, and the record line, the
rows and the readout share the rest, while the toolbar still spans the view. The panel is as tall as
the rows and the readout, at most the screen under the toolbar and at least 12 lines, and it sticks
under the toolbar while the rows are on screen. Its column is only taken once it opens. As it opens,
the plot keeps its scale and where it starts, so the window's end comes in, and the window only
moves as far as keeps the selected item whole. Put the panel away, and the end goes back out. A
narrower view, or `none`, has the panel under the rows.

Each tab's own actions are in its ⋯ menu, and each choice among several is one control: a dropdown,
or a button that opens a list filtered as the reader types. The panel's menus and lists open over
the page, inside the view, on whichever side of their button has room.

Selected shows the item in full: its heading, time and status, and its citation, with the tab's ⋯
menu beside it. Then come its fields, its parts as sections that open to their elements, the values
it couldn't know and why, and its links, each named by its item's analysis, kind and label, with
its citation on hover. Last come the items that read it, each a link that says how it reads the
item. The menu holds Copy the citation, Copy as text, which copies the whole tab, and Zoom to it.
Zoom to it zooms the plot to the item, with a quarter of its length either side so its label shows,
and a double click on the item's box does the same. A change in the decoder dialog keeps the
selection, and reads it again once the change has decoded its analysis over a window that holds it,
so Selected shows the item as the change leaves it, its new readers among them. Until then, as
where the decode only counts the window, it shows the item as it was. Selected says why the track
marks an item that is one, in the ink it marks it with.

List shows one analysis's items as rows, the analysis chosen from a dropdown where the view has
several, and a second dropdown says what it lists. The window lists those that meet the
window: zoomed in, from the window's own decode, and zoomed out, from the summaries the decode
record holds or the pass keeps. The selection, A to B, and the selected session, or another item of a
summary kind, are each offered while they exist, and list their span instead. The decode then
decodes that span for the List alone, exactly, wherever the window is. The List says how far it has
come, or, where the pass hasn't reached the span's end and nothing counts its items yet, that it
waits for it. A span of more than 150,000 items, every analysis of its chain counted, isn't decoded,
and the List says about how many it holds. Going back to the window, choosing another span or
putting the panel away lets the span's decode go.

The Find box under the dropdowns lists the items that say what the reader types, in place of the
others. It looks through the whole capture where the List is of the window, and through the span
where it's of one. Words match in the order the items stand along a row of the track, and `"text"`
in quotes matches its bytes, so `0x1A 0x20` finds a 0x1A with a 0x20 right after it. Each row is a
match, named by its items, and selecting it selects the first of them. The line over the rows says
how many are found and how far the find has looked. It's a live region for a screen reader once the
find is over, and stays quiet while it runs. New rows go below those there, so nothing moves, and a
find ends at 10,000 rows. The box keeps its text as the reader changes tab or puts the panel away.
Choosing another analysis or span finds the same text there, and a changed setting finds it again. A
recording opened in the view's place empties it.

A find reads the capture from its start, whatever the window shows. With a decode record it fetches
the blocks it needs, at most 1 MiB at a time, and a pan or a zoom stops that fetch and goes first.
Without one it follows the pass and fetches nothing of its own, so a short capture's rows come
together as the pass ends. Until something is typed, nothing is fetched or decoded for it.

A Kinds button opens a list of the analysis's kinds, filtered as the reader types, each ticked while
the List shows it. At its top is "marked only", which shows only the items their tracks mark: those
decoding cut short, or that hold a value it couldn't know. The button says how many are shown, as
"Kinds: 3 of 12", or "Marked: 3 of 12" with "marked only", and it's as wide as the widest it can
say. A protocol's own errors, such as SWD's WAIT, are kinds of their own, which the list picks out.

The List's ⋯ menu holds Copy the rows, which copies the rows the List shows as text. That's a line
naming each column, then a row a line, its columns tab-separated: the item's start in milliseconds
as a plain number, its kind where the List names each row's, its label, and "!" where the track
marks it. The line beside the menu says "Copied 120 rows" for a moment. Download as `wire.tsv`,
named after the analysis's id, saves the same. While something is typed, both give the find's rows.
Both wait for a row, so where the window counts an analysis's items, zoomed out, the List says to
zoom in to list them.

Text shows the lines an analysis's text kind declares, where one does, the analysis chosen from a
dropdown where several do. An analysis with several such kinds is in it once for each, so that what two
lines carried at once doesn't read as one text. MEM-AP's reads give theirs, each read's bytes in memory order, so a
string or a log read from the target reads as it is. So do a UART's bytes, in the order its line
sent them, the data bytes on an I2C bus, those written among those read, and the words of 8 bits on
an SPI bus. A decoder with several texts, such as SPI's MOSI, MISO and the words that came on
several lines, has an entry for each in the dropdown. A line ends at a newline, shown as `\n` with a
carriage return before it left out. Any
other byte that doesn't print shows as an escape: `\r`, `\t` or its hex, as `\x1b`. A line longer
than the panel is wide goes on in the rows under it, which give no time. Where the tracks count the
window's items, the decode decodes the window for the Text alone, once it has stood still for 250
ms, as it does a span for the List and within the same bound. It decodes for one of the two at a
time: the List's span is decoded again when its tab comes back. After a change in the decoder
dialog, or of a channel's place in time, both are read again, and keep their rows until the new ones
are in. Text's ⋯ menu copies the text whole, a line a line, its start's time then its text,
tab-separated, or downloads the same as `mem.txt`, named after the analysis's id, and after its kind too where it has
several. What the tabs say
of the items comes from the decode, as the native renderer's panel has it.

The decoders are set in the decoder dialog, which opens over the page. The toolbar's ⋯ menu holds
Add decoder…, after Fit and the zoom steps, and a decoded track's name opens its analysis's dialog.
The dialog is at most the screen's width less 16 px either side. Its top stays where it is, so
nothing in it moves as it grows or shrinks, and it scrolls inside itself where it's taller than the
screen. It leaves the page's own scrolling and styles alone. As it opens, the focus goes to its
first control, and as it closes, the focus goes back to what opened it, brought into sight where
the page has scrolled under the dialog. Escape closes a dropdown's open list first, then the
dialog, as Cancel does.

Add decoder… opens the dialog on a list of what can be added, filtered as the reader types: a
decoder reading the recording's channels, a decoder that reads an analysis already there, and a
preset, which adds several decoders at once. Beside a preset's name, the list says what it is: "a
stack" where one of its decoders reads another, and otherwise how many it adds side by side, as "2
decoders" for a UART's two directions. The decode ranks what's typed, as the native renderer's lists
rank it, and marks the letters that matched, and with nothing typed, the picks made on the page come
first. A decoder on an analysis is offered while it doesn't read that analysis already, and a preset
while not all of it is there. Under the list are the sidecar's aliases of items whose analysis the
view doesn't decode, with where each stands.

Load a module… beside Cancel picks a WASM module of decoders, which then lead the list (DECODING.md,
"Decoders from WASM modules"). A line under the buttons says what came of it. The page keeps them, for
each recording it shows, until it closes. A view whose sidecar names a decoder that nothing loaded
has decodes the rest, says so in its notice, and binds that analysis once a module gives it.

Picking one shows its form in the same dialog, as "Add SWD". Each port is a dropdown of the
recording's channels, each named with its edges in all. Each setting is one control under its label,
as "Turnaround cycles", with the key a recipe names it by on hover: a flag is a checkbox, a choice a
dropdown, and a whole number, a decimal, a time and each of a list's rows a field, each with its
default and what it does beside it. A preset's form has a section for each decoder. A form starts
each port on the channel of its name. A decoder's clock (SWCLK, TCK, TCKC, SCL, SCK or clock) that no
channel is named for starts on the channel with clearly the most edges, at least twice any other's.
Save adds it, and so does Enter in a field, but Save waits for every port that needs a channel. Over
a run of lines that comes in several counts, such as SPI's data lines, a dropdown chooses how many.
The ports past that aren't shown and give up their channels, and a line under the rest says which of
them still needs one.
Cancel or Escape closes the dialog, and Reset puts every setting at its default. One added that's
there already, the same decoder on the same inputs, is refused, saying so. A preset adds those of
its analyses that aren't there yet, and in a stack they read the ones that are.

A track's name opens the dialog on its analysis's form. The form also says the decoder and what it
reads, and what the analysis takes from the decode record, in plain words with the worker's on
hover. It says what the analysis has decoded, or, while it has decoded nothing, why, where its
channels tell: two ports on the same channel, or a port's channel with no edges in the recording.
Where its decoder stopped, that line says when and why, cut to one line with the whole on hover.
Beside each setting that differs from the recording's tables, it gives their value. Under them are
the sidecar's aliases of the analysis's items, with where each stands. Save makes the ports and
settings changed into one change, and with none changed, closes the dialog, changing nothing. A
value the decoder doesn't take is refused, naming the setting by its label and saying what it
takes. The dialog then stays open with what was typed and the setting marked, to be put right.

A decoded track's name is a button over its name in the names column. While it has the pointer or
the focus, a grip (⠿) and a ⋯ show after the name, so the name stays whole. Where they reach the
row's label, the label is left off until they hide. On a touch screen, a first tap on a name shows them, and the next opens its dialog.
The ⋯ holds Move up and Move down, each disabled at its end of the track's siblings, and Remove,
which removes the track with every analysis reading it. A drag of the grip up or down moves the
track, and so do the up and down arrows while the grip has the focus. A track moves among its
siblings, those reading the same analysis or the wire analyses among themselves, with every track
stacked on it. Its table moves in the recipe with theirs, so the sidecar lists the tables in the
tracks' order. A move decodes nothing again. A track added later lies right under the one it reads.
An inset's names are plain text.

The toolbar's ⋯ also holds "Use the recording's settings", which puts the tables back as the view
bound them, in their order. Until it's taken again, it then reads "Use my settings", which puts the
reader's back, and it shares what it keeps with a reference's control (below). It's offered where
the reader's analyses differ from the recording's tables, their order included. A recording without
tables has no settings of its own, so it's disabled there, and the form marks a setting changed from
its decoder's default as it marks one that differs from the recording's tables. The window on screen
decodes at once after a change, pale and dashed until the pass behind it reaches it. A change only
to settings a decoder marks output-only, such as cJTAG's least TDO element (DECODING.md,
"Settings"), keeps the decode record's checkpoints, so the window draws its final items at once.
The panel keeps its place on screen: where a change adds a track, or the line on the decode record
above it, the page scrolls by what grew. The view keeps out of the browser's scroll anchoring, which
would make up for the same move again. The changes stay in the view until the page reloads, and each
one fires `tickwave-recipe`.

A row, the stepper's ‹ and ›, a link or a reader selects its item. Where the window doesn't show the
item whole, the plot moves to it: the window keeps its span with the item in its middle, or fits an
item longer than it with a quarter of the item's length either side. A row of a find, or of a span
the List decoded for itself, moves the plot first, and the item is selected from the window the plot
then shows. Where the tracks only count the window's items, the plot zooms in to the item, as Zoom
to it does. The row stays where it is in the List. A click on a track never moves the plot.

Tab reaches the panel's tabs after the plot, and the arrow keys move between them. Beside the rows,
the readout comes between, as it sits under the plot. In List, up and down move along the rows and
Enter selects one. In the Find box, Escape empties it and keeps the focus there. A ⋯ menu opens from
its button with Enter, a click, or the down or up arrow, at its first or last item. The arrows, Home
and End move along it, Enter takes an item, and Escape closes it, giving the focus back to the
button. Each ⋯ is named for its place to a screen reader: "More for the view", "More for the List"
and so on. A filtered list takes the focus in its field, where typing filters it, the arrows move
along it, Enter takes the lit choice, and Escape closes it. Escape anywhere else in the panel, an
empty Find box included, gives the focus back to the plot. Tab reaches each decoded track's name
after the plot's row handles. Enter opens its dialog, and Tab goes on to its grip, then its ⋯. A key
the dialog, a menu or a track's controls act on reaches the page marked as handled
(`defaultPrevented`), but none is stopped, so the page's own handlers still see it.

Where the decode record doesn't give every analysis whole, a line between the toolbar and the plot
says so from the first frame, with how far the passes have come, as "decode record: none; decoding,
43 %", and then "decoded" once they've finished. Once shown, the line keeps its room while the view
decodes that recording. A change of settings that has the record give every analysis again empties
the line, and moves nothing. A reader's change gives the line its room at once, before the decode
says what it holds.

An alias of a decoded item (ANNOTATIONS.md, "Decoded items") joins the lane, the steps, `window` and
`show()` once the decode has bound, at its place among the sidecar's annotations. Its note and its
label sit at its anchor whatever its state. While it's current, it's the item's annotation: the
item's label after its own, and a bracket over the item from its start. Where that label doesn't
fit the lane, it's cut from its end, so its own words stay ("30 MHz asked: 17,201 transfers, 1…").
While the pass hasn't reached it, its note is pale and dashed. Where the decode holds no item at its
anchor, the note is dashed in the attention ink. `show()` and `window` frame the alias as it stands:
the item with a quarter of its length either side, or the alias's anchor while it waits.

`show()`, `reveal()` and `window` take a decoded item's citation too,
`<analysis>/<kind>/<anchor>` as ANNOTATIONS.md gives it, without an alias. The view finds the item
as `selectedItem` does, then selects it and frames it as it frames an alias. Where the decode holds
no item at the citation, nothing is selected, and the panel says why. Where the sidecar has an
annotation with that id, the id names the annotation.

An annotation's `paint` draws its channels over its span in its role's look (ANNOTATIONS.md,
"Roles"). Between the toolbar's buttons and the stepper, a key lists every role the sidecar
declares, in its order, each with its label and a short line drawn as the role's lines are. It's
the recording's key, not the window's, so it changes when the roles or the page's colours do, not
as the reader moves. Where the toolbar's line has room for every role, the key sits there. Where it
hasn't, the key takes a line of its own under the buttons, and a second where that one can't hold
them all, and it goes back beside the buttons as the room does.

A sidecar's persistence views (ANNOTATIONS.md, "Persistence") each lay a window of the recording
around every occurrence of an anchor over the others, and shade each pixel by the share of the
occurrences that pass through it. `persistence` names one by its id, and the view shows it in place
of the timeline, at the timeline's height, so nothing under the view moves. A table taller than
that grows the view to the table's own height, and the view keeps it. The timeline's parts
stay where they are, hidden, and so do the stepper and the Panel button. Removing `persistence`
gives the timeline back as it was: its window, cursors and selection, and the roles' key. An id the
sidecar doesn't have, or a table it leaves out, leaves the timeline shown, and the view's notice and
a `tickwave-error` say why. Another `src` or `annotations` stops the fold, and the view folds the
table again from the new recording once its sidecar is in. No attribute declares a persistence view.
The sidecar does, so a recording downloaded with its sidecar shows the same view wherever it's
opened.

The view folds the table's occurrences in the decode worker (Loading, above), in the order they come
in the recording, and draws each image the worker sends, so the view grows denser while the key
counts up. As decoding does, it needs the recording as a `.tickwave` file, by its address or from
the reader's computer. Each digital trace takes a row of its own, and every other trace one row, at
the place of the first, laid out as an overlaid row: its label, a key of each trace's line and name,
and its scale's marks. Each trace's colour and dash are an overlaid trace's (above). The time axis
runs from the anchor, and a rule across the rows marks 0. A pixel's shade runs on a log scale, from
a fifth of the trace's colour for one occurrence to the whole of it for all of them. A change of the
page's face shades the fold again in its colours, with nothing folded again, and a change of the
plot's width folds again at the new width.

The key takes the roles' place on the toolbar, a line for each anchor: each of its traces' swatches,
shading from one occurrence to all of them, then "share of 4,096 so far, of 18,330" while the fold
grows, "share of 18,330 occurrences" once it's complete, and "no occurrence in its span", or "no
occurrence in the recording" for a table without `span`, where there's none. Its figures are
tabular and it's as wide as its widest form, so it keeps its place as it counts. Before the first
image, it says what the fold waits for: "reading the annotations", or "waiting for the decode" where
an anchor, the `paint` or the `span` needs decoded items. Where the fold can't go on, such as for an
anchor whose decoder declares no such kind, the key says why, and so do the notice and a
`tickwave-error`. An anchor on a channel this version can't read says "no occurrence: E is
unavailable to this version", and a trace on one takes no row and draws nothing, and takes a line
of its own after the anchors', "V unavailable to this version". The traces after it keep their
colours and dashes, by their places in the table.

The fold reads the recording as converted. So while `shaping` has any channel moved or trimmed, it
refuses, as above, in the words "it folds the capture as converted: Save the capture to fold its
channels moved or trimmed". Once no channel is, it folds again. A change of the decode's analyses or
their settings, by `recipe` or the decoder dialog, folds a table that reads decoded items again from
the decode as changed.

A mouse or a pen over a trace reads it, a line for each trace there: the time from the anchor, and
how many of the occurrences passed through that pixel, with their share, as "+553 ns from the
anchor · 296 of 7,643 occurrences, 3.9 %".

The view's gestures and keys are the timeline's, inside the table's window around each occurrence:
it zooms in as close as the timeline does, and no further out or along than that window. A zoom or
a move draws the last image moved and stretched at once, then folds again once the gesture ends, or
once the wheel and the keys have rested for 150 ms. Home, and the ⋯ menu's first item, which reads
"Fit the window around each occurrence" while a table shows, show that whole window, with each
analog trace's whole range. Zoom in and Zoom out step about the middle. A click or a tap on a row
places cursor A, then B, at the time there, with no snap to an edge. Enter places them at the middle
of the view, and Shift+Enter places B there, or A where none is placed. A drag along the time axis,
or a Shift-drag on the plot, selects a span, and Escape or Clear clears them all. The readout under
the view gives A and B from the anchor and B − A, and the span's start and end from the anchor and
its duration. After a tap places A, it says the next tap places B, as the timeline's does. These
cursors and the selection are the persistence view's own: `cursors`, `selection` and `window`, and
their events, keep the timeline's. The analog row's scale takes an overlaid row's gestures and keys.
A double click or Enter fits it to the values the fold has met in the window, and a range set there
folds again. The plot's accessible name names the table and gives the key's words as a fold starts
and again as it ends, not each count between, and the keys.

| Method or property | Does |
|---|---|
| `show(id, span?)` | opens the view at an annotation or a decoded item's citation, over `span` (`{start, end}` in ticks) if one is given. Resolves once it has drawn |
| `reveal(id, span?)` | `show(id, span)`, then, once the view has drawn with its tracks and any cited item in its panel, brings it into sight as far as the screen holds it, from its top, and puts the focus on its plot, as a reference, an inset or a chart's point does. Where the focus has moved since `reveal` was called, it stays there |
| `focus()` | puts the focus on the plot, or on the Open button while the view is closed |
| `setWindow(start, end)` | shows a span: ticks, or times such as `"317.8 ms"`. Called before the footer arrives, it shows the span once it has |
| `settled()` | resolves once the view has drawn everything it shows, a decode's tracks over the window included, no alias's item is still being derived from the decode record, and each `<tickwave-ref>` on the view has been told where the item it cites stands. It waits for a `src`, `annotations` or `annotationsText` just set, and while a read that failed waits to go out again. While a persistence view shows, it also waits for the fold, and any fold a move starts, to stop: complete, refused or failed |
| `tickAt(clientX)` | the tick under a point in the window, or null before the view has drawn |
| `open` | whether the view is open; setting it opens or closes it |
| `window` | where the view is going, `{start, end}` in ticks: the span shown, or while a zoom step eases, the span it eases to |
| `cursors` | cursors A and B, `{a, b}` in ticks; null where one is not placed |
| `selection` | the selected span, `{start, end}` in ticks, or null |
| `shaping` | the attribute, as a boolean |
| `values` | the attribute, or null; setting null removes it |
| `persistence` | the attribute, or null; setting null removes it, and the timeline is back |
| `persistences` | the persistence views the sidecar declares and keeps, in its order, each `{id, label}`: its label, or its traces' channels joined by " / ", each by the name it shows under (`names`). Empty until the sidecar is read |
| `shape` | each channel's shape, by its name: `offset`, the ticks it is moved by, and `keep`, the part of its own data kept (`{from, to}` in its ticks before the move), or null for all of it. A group's alignment is not in the offset. Setting it moves and trims the channels it names, each move landing on whole ticks of the channel's source as a grip's does (`shaping`). Nothing changes the recording |
| `groups` | channels that belong together, such as the recordings of a merge: `[{name, channels}]`, the channels by name. Each group's rows sit under a head row with its name. While the view shapes, a channel's grip moves its row only among its own group's rows |
| `aligns` | each group's alignment, by its name: the ticks all its channels are moved by, later when positive, on top of each channel's own offset. Setting it moves the groups it names |
| `names` | the name each channel shows under, by its recorded name: `{recorded: shown}`, as the Open page sets it while a reader types a new name. The names column, the summary's facts, the readout, the controls' accessible names and the decoder dialog's channel choices give it. Everything else keeps the recorded name: the recording, `shape`, `groups`, `channels`, the sidecar's annotations and the events, but for `tickwave-summary`, which gives the facts as shown, and `tickwave-persistences`, whose labels name channels as shown. A name left empty, or the recorded one, shows the recorded name. Setting `shape` leaves it |
| `annotationsText` | the sidecar's hand-written file as text, in place of the file at `annotations`, whose includes it still reads; with no `annotations`, the includes are the recording's bundled files. The view redraws the annotations and keeps its place, cursors and selection. Its `[[decode]]` tables bind the decode again where they differ from those it decodes; a page can write each `tickwave-recipe` back into the text as it fires, and a change's tables bind nothing, even where the text comes after the reader's next change. While it is set, the annotation lane shows even with nothing in it, so the first annotation added moves nothing. Null goes back to the file |
| `summary` | the recording's own `title` and `facts`, the facts as one line, and `matches`: whether the text the page slotted matches them. Null until the footer is in, and any stored view the facts wait on (above) |
| `selectedItem` | the item selected on a track, `{citation, analysis, kind, start, end, label}`: its citation, its analysis's id, its kind, its start and end in ticks and its fullest label. The property is null when nothing is selected. An open item has an `end` key with value null. It stays null if a gap or the recording's end cuts the item short. Check for null before using `end` as a tick. JavaScript treats null as zero in arithmetic. Setting it to a citation, or to another view's `selectedItem`, selects that item and moves the plot to it, as a panel action does, first to a window narrow enough for the decode to hold it at the view's width where the view is zoomed out; until the decode has found it, it reads as it did. A citation the decode can't find there leaves it null, and the panel says why. Set before the decode binds, it applies once it has. Null clears the selection |
| `recipe` | the view's `[[decode]]` tables as TOML, with the reader's changes, or null where the view decodes nothing. Setting it takes what the tables given say: each analysis's settings, analyses added, and analyses left out or given another decoder, version or inputs under the same id; the tracks are laid out for them, and the selection stays unless its analysis is left out. It is read again once the change has decoded its analysis over a window that holds it: where the change leaves no such item, it goes, and the panel says why. Every table is checked before any of it is taken, so tables with any the decoders refuse, such as a decoder this tickwave hasn't, a channel the recording hasn't, a setting out of its range, or an id a generator of the sidecar has as its name, leave the decode as it was: the view's notice says why, as a `tickwave-error`. Setting it fires no `tickwave-recipe`. Set before the decode binds, it applies once it has |
| `decoders` | each analysis, `{id, decoder, settings, from, why}`: its id and decoder, its settings by name, and where its result comes from: `"record"` where the decode record gives it whole, else `"pass"`, with why not the record in `why`. Empty where the view decodes nothing |

| Event | When, and its `detail` |
|---|---|
| `tickwave-open` | the view opens: `{src}` |
| `tickwave-window` | the span shown changes: `{start, end}` |
| `tickwave-select` | a span is selected: its `start`, `end`, `duration`, `edges` by channel, and `periods` for the measured channel, in ticks that need not be whole, and `statistics` by analog channel: `samples`, `min`, `mean`, `max` and `integral`, in the channel's unit, the integral times seconds. The last four are null where the span holds too many samples to read, and the three before the integral where it holds none. It fires once they are all read |
| `tickwave-cursor` | a cursor is placed, moved or cleared: `{a, b}` in ticks, and `{aTime, bTime}`, each a time at the recording's resolution as text; null where a cursor is not placed |
| `tickwave-annotation` | an annotation's label is clicked: `{id}`. Cancel it where the page shows the note itself: the view's panel then stays closed, where it would open on a note that has a text |
| `tickwave-persistence` | a persistence view's fold starts, with none folded, once the annotations and the decode it waits for are in; its first fold is complete; or the view goes back to the timeline: `{id, folded, total, complete}`, the table's id, or null on the timeline, and for each anchor, in the key's order, the occurrences folded and how many there are, null until that's known. A fold that a move or a resize starts fires no event |
| `tickwave-persistences` | the view has read its sidecar, and again whenever its persistence views change: `{persistences}`, each `{id, label}` in the sidecar's order. The `persistences` property holds the same list as the event fires, so a page that listens late reads it there. The first read fires it even where the sidecar declares none, which tells "no tables" from "not read yet". A change is any change to the ids, the labels or their order, a channel's shown name in a label included. A read that fails, such as a sidecar part-way through an edit, empties the list where the view stops showing the tables, and fires it then |
| `tickwave-item` | an item is selected, by a click, the panel or `selectedItem`, or the selection cleared: the `selectedItem`. The view fires the event once more with the same citation when it finds the selected item's end. A cut leaves the end null and fires no second event. A handler that acts only on a new selection can compare citations. Null where `selectedItem` was set to a citation the decode can't find, even where it was already null |
| `tickwave-decode` | the view's decode binds, `decoders` changes, or every pass has finished: the `decoders` |
| `tickwave-recipe` | the reader changes the view's decoders in the decoder dialog, moves or removes a track from its name's controls, or switches its settings from the toolbar's ⋯ or a reference's line (`<tickwave-ref>`, below): `{recipe}`, the view's `recipe` as it stands. Not where the change was refused |
| `tickwave-shape` | the reader moves, trims or reorders a channel, or moves a group: `{shape, aligns, channels, change, channel}`: the whole `shape` and `aligns`, the rows' names in order, what changed (`"move"`, `"trim"`, `"order"` or `"align"`), and the channel's name, or `group` and its name for `"align"` |
| `tickwave-ready` | the view has first drawn: `{height}` |
| `tickwave-summary` | the view has the footer, and any stored view the facts wait on, and has compared the page's title and facts with it: the `summary`. Again if the page slots other text |
| `tickwave-error` | something failed: `{message, error}`. The view also shows it, and logs it to the console |

#### Shaping a recording

With `shaping`, the view shapes the recording as the Open page's converter does. A grip at each
row's name moves its channel in time (sideways) or among the rows (up or down), and bars at its
data's ends trim it. A move up or down rewrites `channels`. A derived channel has no grip or bars:
it moves and trims with its first operand.

A group's head has a grip that moves the whole group in time (see `groups`). An edge of it lands on
another group's within 6 pixels as it moves and within 24 when it is let go, unless Alt is held. It
says the group's alignment beside the pointer. Held at the plot's edge, or past it, it scrolls the
window that way at a plot's width a second.

A channel's own move, by its grip, its keys or `shape`, lands on a whole number of its source's
ticks, as Save writes it. In a merge, a slower recording's tick spans several of the axis's; a
capture's channels, whose source ticks with the axis, take any tick. A group's alignment takes any
tick.

An annotation on one channel is drawn moved with it. Decoders read the channels moved, as the plot
draws them. Once the moves settle, as a grip is let go or its arrow key released, or as `shape`,
`aligns` or `shaping` is set, the decode binds again in place where they changed, never during a
drag: the panel, the dialog and the decoders as set stay. An item's citation follows its channels'
ticks, so an item selected on a moved channel goes, and the panel says why. A persistence view
refuses while any channel is moved or trimmed (above).

### `<tickwave-inset>`

One annotation's span, magnified, with the annotation's label and text above it. The annotations
inside the span show as notes, and an annotation's `paint` draws a line in its role's look where the
role drives it. An inset sweeps in from the left when it appears, but shown again within 800 ms of
hiding, it doesn't sweep again. A reader who prefers reduced motion sees it drawn at once.

| Attribute | Means |
|---|---|
| `src`, `annotations`, `channels`, `series` | as for `<tickwave-view>` |
| `annotation` | the annotation to show, by id, or a decoded item's citation. Set it to switch |
| `persistence` | the id of one of the sidecar's persistence views, to show in place of the annotation (below). It wins over `annotation`. Set, changed or removed at any time |
| `pad` | room either side of the span: a share of it (`"10%"`, `6%` by default) or a time. A text that's neither leaves the default, and the inset's notice says so. None with `persistence` |
| `scale` | a fixed time scale, such as `"50 ns/px"`, so insets side by side compare. With `persistence`, the window the inset shows first: as much time as the plot's width holds at that scale, centred on the anchor, or slid along to lie inside the table's `around` where centring would cross it. Where `around` is shorter than that, the inset shows all of `around`, at the scale it fits |
| `sweep` | `off` to draw at once. A persistence view never sweeps |
| `for` | the id of a `<tickwave-view>` to open at a note |
| `href` | a page to open the recording on at a note, such as tickwave's Open page |

An annotation's `measure` puts a reading under the trace, taken from the channel's own edges:

- `rate` or `period`: the running clock over the span. The note says how many periods it used, such
  as "mean of 31 of 32 periods".
- `duration`: the time from the channel's first edge in the span to its last.

Where the line has no room for the note, the note is left off whole and the figure stays.

A reading only shows the digits its ticks support. The key to the roles' lines sits on a line of
its own, under the reading. It holds the roles painted within the annotation's span on the inset's
channels, in the order the sidecar declares them, each with its label and a short line in its look.

![An inset of identify-swd.tickwave's annotation dpidr-read, with href set: its label "Reading the debug port's ID register" and its text above SWCLK and SWDIO and the notes inside its span, then under the trace the measure "SWCLK 999.93 kHz mean of 45 periods" with Open › at the line's end, and the key, probe drives and target drives](../site/docs/img/elements/inset-day.webp)

A reader can point at the inset. Pointing at a note lights its span, and the line under the trace
gives the note's label, its length and who drives it, in place of the measure, so it names a note
too narrow to label. Pointing at a trace reads the pulse there, as the view's label does: its level
and width and where it starts in the span, then its period, frequency and duty, as many of them as
fit on the line. On an analog channel, it reads the value. Moving away puts the measure back.

A reader can zoom in within the inset's span, as close as the view goes, with Ctrl or Cmd and the
wheel, a trackpad pinch, or two fingers. Zoomed in, a drag with the mouse or a finger moves along
the span, as do Shift with the wheel and a sideways swipe, and a drag opens nothing. The inset zooms
out as far as its span, and moves no further than its ends. A zoom step eases as the view's does.
Where one pixel holds several edges, the line says how to zoom in. Shown again after 800 ms, or at
another annotation, the inset shows its whole span.

The inset is one Tab stop, named by its label. The up and down arrow keys zoom in and out, about the
lit note or else the middle, and the left and right arrows move along the span. Shift with left or
right steps through the notes, and a screen reader says each. Zoomed in, the span moves to take in
the note stepped to. Escape lights none. On a touch screen, a tap lights a note or reads a pulse.

With `for` or `href`, the inset opens the recording at a note. A click on a note, Enter on the note
the keys lit, or a second tap on a lit note opens it there, and a click elsewhere on the plot opens
it at the inset's own annotation. Open, at the end of the line under the trace, opens it as a click
on the plot does: at the lit note, or else at the annotation. On a touch screen, Open is how a
finger opens the inset with no note lit. Zoomed in, the recording opens over the span the inset
shows.

`for` opens a view on the page, and wins where it names one. Otherwise `href` makes the inset a link
to that page: tickwave's Open page, or any page that reads the same parameters. The inset sets
`src`, `annotations` and `annotation` in the page's query, and `window` while zoomed in, as the span
shown, in whole ticks. It keeps the page's other parameters, but while the whole span shows, it
drops any `window` the address had. A recording on the same site goes in by its path, and another
site's whole. As a link, the inset opens a new tab on a middle click or a Ctrl or Cmd click, and
shows its address on hover.

Such an inset marks where it opens, with a small "Opens here" over the plot that moves nothing. It
sits on the note lit by the pointer, a tap or the keys. With no note lit, it sits at the start of
the span shown, while the keys' focus is on the inset, where Enter opens, or the pointer is on Open.

An inset the pointer passes through, as in a chart's popover, where `pointer-events` is `none`, does
none of this. Inside a popover the inset is no Tab stop, and the element that opened it keeps the
focus. A reference passes its arrow keys to `arrowKey(event)`, which answers them as the inset's own
and says whether it did. The reference reads the lit note from `lit` and the zoomed span from
`zoomed` only while its popover is open, and lights none with `clear()` as the popover closes.

An inset of an alias of a decoded item decodes the recording itself, with its sidecar's own
`[[decode]]` tables, so a view's changed settings never reach it. It shows the item's track under
its channels, and loads the decoders the first time it shows, not before, so one in a closed
`<details>` loads nothing until the details open. Its first frame waits for the decode to bind, find
the item and decode the inset's span. Where the pass hasn't reached the item, the inset finds it as
a view's `selectedItem` does, at its own width. The track then has only the rows the span holds an
item in, each as many lanes high as its items take there, and keeps them. Zoomed in within the span,
the items there stay in those rows, and a row with none there stays empty. Where the span holds none
of the track's items, the track keeps its first row, one lane high, for the note that says why. (A
view's track keeps every row its decoder lays out.) The label and the foot come with that first
frame.

The caption and text are the alias's own. An inset of a decoded item cited directly decodes it the
same way, as an alias with no fields of its own. Its caption is set as it first lays out, as the
item's label. A window derived from a decode record gives the label as the inset finds the item.
Otherwise the first frame waits for the pass to reach the item, 500 ms at most, and takes the
citation where the pass hasn't. The pass gives the label as the item closes, so a label that reads a
summary that's still open then, as a stretch's reads its group, is the shorter one its decoder gives
without it. The inset keeps that caption, as an alias keeps its own, so a caption that wraps
differently never changes the inset's height. It has no text.

While the item is current, the inset shows it. While the pass hasn't reached it, the inset shows it
as a window decoded ahead of the pass gives it, pale and dashed, and that becomes current at the
same span once the pass resolves it. Where no window holds the item yet, or the decode holds none at
the anchor, a note over the track says why, in the decode's words. The inset keeps one height
through all of them. Where the decode fails to load, the inset lays out its rows, empty, and its
notice says why. While the decode's first reads fail, it waits for them, and its notice says why.

With `persistence`, the inset shows that persistence view in place of its annotation, as a view
shows it (above), and the annotation comes back once the attribute goes. The table's label, or its
traces' channel names, takes the caption's place, and its key the roles' key's, while the
annotation's text and its measure hide. The inset doesn't sweep, as the fold grows in the
sweep's place. It has no readout, so no cursors and no selection. The left and right arrow keys
move along the window, the up and down arrows or plus and minus zoom, and Home goes back to the
window shown first, with each analog trace's whole range. The inset is then one Tab stop, a group
named as a view's plot is, and a click on its plot opens nothing. Open, at the end of the line under
the trace, opens the table, and so do Enter and Space on the inset. With `for`, they show the table
in that view and bring the view into sight, at the inset's annotation where it has one, as Open does
for an annotation, with the focus on its plot. With `href`, the link names the table as
`persistence`, beside the annotation where the inset has one. The inset's name ends "Enter opens it
in the view." or "Enter opens it on its page.", whichever applies, and says nothing of Enter where
nothing opens. It keeps the annotation's height where it showed one, and else lays out at its rows'
own, then keeps its height as the fold grows and as the table changes, but for a table taller than
it, which it grows to.

An inset takes its final height once its recording's footer and sidecar are in. From then, the line
under the trace is held, where the annotation asks for a measure or a reader can point at the inset,
so neither the data's arrival nor the pointer moves anything below it. Before then it has no label
and no rows to size by. So a page that wants nothing to move at all gives the inset its height, as
tickwave's main page does for the figure beside its name. `settled()` and the `tickwave-ready` event
(`{annotation, height}`) work as on the view, so a page can lay itself out around an inset's final
height. `persistence`, `persistences` and the `tickwave-persistence` and `tickwave-persistences`
events work as on the view too. `sweeping` says whether the sweep is playing. `window` gives the
span shown, `{start, end}` in ticks. `zoomed` gives the span the reader has zoomed to, or null while
the whole span shows, as it does again when the inset is shown after 800 ms hidden. While a zoom
step eases, `window` gives the span drawn on the way and `zoomed` where it's going. Both are the
annotation's while a persistence view shows.

### `<tickwave-ref>`

A phrase that cites an annotation. Pointing at it, or reaching it with Tab, opens an inset in a
popover beside the text, so nothing on the page moves. The pointer can move into the popover to
read the inset, with 300 ms to cross between the text and the popover. Moving the pointer or the
focus away, or Escape, closes the popover. With the focus on the reference, the arrow keys work the
inset as they do an inset with the focus. A click, Enter or Space opens its view at the note the
pointer or the keys lit, or else at the annotation, and over the span the reader zoomed the popover
to. With a view to open, the popover's inset has Open, which does the same.

A finger has no hover, so on a touch screen, a tap on the phrase opens the popover and nothing
else, and the next tap on the phrase closes it. The inset's Open opens the view. A finger held on
the phrase that turns into a scroll closes the popover. With the popover closed, as after Escape,
the view opens at the annotation's own span. A screen reader can't reach into the drawn inset, so
the annotation's label and text describe the reference itself.

| Attribute | Means |
|---|---|
| `annotation` | the annotation it cites, by id, or a decoded item's citation |
| `for` | the id of a `<tickwave-view>` to share a recording with. The reference takes its `src`, `annotations`, `channels` and `series`. Or the id of a `<tickwave-chart>` whose points it cites |
| `src`, `annotations`, `series` | the recording, sidecar and series, for a reference without a view |
| `points` | the chart's points it cites, as `series@x`, apart by spaces: `"clang@50 stock@20"` |

A reference fetches nothing until it scrolls into view. Then it fetches the recording's footer and
the sidecar, and the inset fetches the data when it opens.

A reference to an alias of a decoded item, or to a decoded item cited directly, shows it as the
recording gives it, as its inset does. The item comes from its analysis and the analyses that one
reads, down to the wire: an SWD transfer from SWD, and an ADIv5 access from ADIv5 and SWD. Where the
`for` view's settings for those differ from the recording's, the popover opens with a line above the
inset, which says where the item stands in the view, as "In the view: missing, …", and a button.
"Use the recording's settings" puts those analyses back on the recording's settings, keeping the
reader's, and the button then reads "Use my settings", which puts the reader's back. A setting
changed on an analysis stacked on the item's, such as ADIv5's for an SWD transfer, changes nothing
of the item, so there's no line, and the button leaves that setting alone. Each switch fires
`tickwave-recipe` on the view. The button comes next in the focus order after the reference, and
stays where the reader pressed it, because the line keeps two lines' room and the button the room of
its longer words. The line is a live region, so a screen reader says the change. Where the settings
match, or the view is closed, there's no line. A reference to a citation describes itself to a
screen reader by the item's label, once its view's decode or its popover's inset has resolved it,
and until then by the citation.

![A reference to swd/transfer/377095057 for an open view whose SWD reads two turnaround cycles, where the recording's table reads the default one: its popover's line "In the view: current: Read DP 0x00: OK, 0x6BA02477", the button "Use the recording's settings", and the inset of the transfer as the recording gives it](../site/docs/img/elements/differs-day.webp)

A reference whose `for` names a chart cites the chart's points instead:

```html
Verge writes at <tickwave-ref for="figure-1" points="clang@50 stock@20">3.4×</tickwave-ref> the rate of NXP's firmware.
```

While the pointer or the focus is on it, or a finger has tapped it, the chart rings the points, and
its table rings their figures. Its popover lists the points as the chart's tooltip readout does. The
arrow keys light a point, and Enter or a click opens the lit point's recording, as a click on the
point does. With none lit, they bring the chart into view with the points ringed. The rings go when
the mouse leaves, on Escape, on a tap anywhere but the chart and its table, or when the focus moves
anywhere but the chart, but not as a finger lifts. Once it's in view, the reference loads
`tickwave-chart.js` from beside `tickwave.js` if the page hasn't, and the points' figures describe
it to a screen reader. CHARTS.md, "References to points", says the rest.

### `<tickwave-chart>`

Measurements against a setting, such as throughput against the clock asked for: a line through each
series' points. It's its own module, `tickwave-chart.js`, and loads nothing else:

```html
<script type="module" src="tickwave-chart.js"></script>

<figure>
  <tickwave-chart src="figure1.chart.json" legend="above" end-labels table="table-1"></tickwave-chart>
  <figcaption>Figure 1. 4 KiB writes against the SWD clock asked for.</figcaption>
</figure>
```

The chart draws SVG into its own children, not a shadow root, and writes its colours as attributes,
so Firefox's reader view, and a page without its CSS, still show the figure. Its caption names it,
and the table it names describes it. A reader picks a setting by pointing at it, tapping it or
stepping to it with the arrow keys, and picks a series from the legend or a line's end label. A
point can name a recording and one of its annotations. Pointing at the point opens an inset of that
annotation, and a click opens the page's view of the recording there. On a touch screen, a tap shows
the inset, and its popover's Open opens the view. The chart only loads `tickwave.js`, from beside
itself, once an inset opens. It keeps the page's table that `table` names in step with the plot,
both ways, and a `<tickwave-ref>` can ring its points.

`CHARTS.md`, at the repository's root, specifies the data format, `tickwave-chart/1`, and every
attribute, property and event. `tickwave.css` reserves a chart's room before the module defines it,
from `--tickwave-chart-height` and `--tickwave-chart-readout-lines`, as it lays out a closed view.
Besides the properties below, the chart reads the line patterns (`--dash-second-build`,
`--dash-reference`, `--dash-capture-second`, `--dash-misread`), `--capture-width`,
`--capture-opacity` and `--fault-ink`.

### Styling

The elements draw in the page's own colours and fonts. They read the page's CSS custom properties,
and fall back to system colours on a page without them:

| Property | Draws |
|---|---|
| `--ink`, `--ink-2` | text, traces, cursors; secondary text |
| `--page`, `--surface`, `--raised` | the backgrounds under the elements and their controls |
| `--hair`, `--rule` | dividers; control outlines |
| `--wash` | what the pointer is on |
| `--attention-ink` | a notice of a problem |
| `--series-<name>` | the traces, with `series="<name>"`, and an overlaid trace whose sidecar names series `<name>`. Where the page doesn't set it, the recording's stored colour; an overlaid trace takes the sidecar's `traces[].colour`, else one by its place (above) |
| `--dash-overlay-2`, `--dash-overlay-3`, `--dash-overlay-4` | the dash of an overlaid row's second, third and fourth trace where its sidecar gives none: dash and gap lengths in pixels at a 2 px line, scaled with the line's width. Where the page doesn't set them, `6 2 6 6`, `6 2 2 2 2 2` and `2 2 2 2 2 6` |
| `--tickwave-role-<name>` | the lines paint role `<name>` draws, over the colour its declaration gives (ANNOTATIONS.md, "Roles") |
| `--tickwave-role-<name>-weight` | CSS pixels the role's lines add to the line weight, from 0 to 4, with or without `px` |
| `--tickwave-role-<name>-dash` | the role's dash and gap lengths, in line widths, as its declaration gives them: numbers apart by spaces or commas, in pairs, together at least 1. `none` draws a dashed role solid |
| `--tickwave-line-weight` | the traces' lines in a view and an inset: an analog trace, and a digital row's levels and edges. A number of CSS pixels, with or without `px`; 1.5 where it is unset or not a positive number. A role's weight adds to it. Rules, axes, the selection and markers stay a pixel wide. The chart doesn't read it |
| `--font-text`, `--font-figures` | labels; the readouts' figures |
| `--tickwave-toolbar-top` | where a view's toolbar sticks, from the top of the window, while its plot is on screen, as under a page's own sticky header: any CSS length, 0 where it is unset. `none` keeps the toolbar in its place, as `top` takes no `none` and falls back to `auto`. Past the plot's foot the toolbar goes with it, so it hides none of the rows. The stuck toolbar has the viewer's background, which `::part(viewer)` sets, and a hairline in `--hair` under it, which takes no height and shows only while rows pass under it |
| `--tickwave-panel-lines` | the most lines a view's panel takes under its tabs while it is under the rows, its content's own height under that: a whole number, 24 where it is unset or not one. Read again each time the view resizes, so a media or container query that changes it takes effect then |
| `--tickwave-panel-beside` | the view's width from which its panel opens beside the rows rather than under them: any CSS length, `1200px` where it is unset. `none`, or a length past any view's width, keeps the panel under the rows. Compared with the view's own width, never the window's, and read again each time the view resizes |

A digital row reads at most 2,097,152 edges for a view, and an analog row as many samples: the
view's, and a view's width either side. Where the overview a digital row holds can't rule more out,
it counts them from the recording's index first. Where those hold more, as a burst far busier than
the rest of a long capture can, or an analog channel whose finest overview level is coarse, the row
draws its finest overview level, each bucket across the columns it spans, until the view narrows
enough. Between them, a plot's rows hold at most 33,554,432 edges and samples, those kept from the
views before included. Where they want more, the rows that want the most draw their finest level too,
and rows that want alike draw alike. A row draws what it held until its new read lands, so for that
long the plot can hold the last view's as well.

A plot is one canvas, and browsers draw one only up to a size: Chromium's limits are 65,535 pixels a
side and 268,435,456 in all. Where the rows don't fit at the screen's pixel ratio, the plot draws at
1. Where they don't fit at 1 either, it draws the first that do: some 800 analog rows, or 2,300
digital ones, at their usual heights. The element's notice then says "This view shows the first 2,339
of 4,096 rows." The rows left out read nothing, and the readouts leave them out too. `channels` picks
others.

While a zoom's finer data loads, a row draws the coarser data it has, and where that data shows a
change it can't place yet, the row draws it in the trace's colour, faded. A read still going after
5 s puts "Still loading" in the element's notice until it lands. A read that fails puts "Data did
not load" there, with the cause, and the stretch stays faded. The row asks again when the view next
redraws, 3 s or more later, and the notice goes once the read lands. The notice says "Still loading"
of a recording that takes as long to open, too.

A decode's read from a server that fails puts its cause in the notice too. It goes out again every 3
s until it lands, and the decode goes on from where it was, so the tracks, the pass and a
persistence view's fold need nothing of the reader. Other views of the recording don't wait for it,
nor do decoders that read other channels, once each channel's block index has come. Where the reads
that open the decode fail, the rows draw without their tracks, which join them once those land.

Each field of a role's look comes from the page's property where it sets one, then from the role's
declaration. A colour neither gives comes from the role's place in the order of declarations: the
first role in the trace's colour, the rest in ink. A dash neither gives is a solid line. A role's
value that doesn't read, such as a weight of 5, is left to the declaration. A declared colour takes
the face's: the day colour while the page is lighter than its ink, and the night colour while it's
darker.

The elements follow a change of face as it happens: a `data-face`, a class or a style on `<html>`
that changes the tokens, or the system's preference. A change there that leaves the tokens alone,
such as a header marking the page scrolled, redraws nothing. The elements take a new face in the
frame after it changes. A view's and an inset's panels and text follow the page's CSS, and their
canvas redraws in that frame, while a chart's colours follow the page's CSS without a redraw.

Each element exposes its pieces to `::part()`. On the view: `summary`, `title`, `facts`,
`open-button` (Open, or Close while the view is open), `download-button` (the Download link, or the
Download button), `download-menu-button` (the Download button), `download-menu` (the list it opens),
`download-link` (each link in the list), `download-note` (why the list holds the hand-written file
alone), `viewer`, `toolbar`, `key`, `plot`, `hint`, `reading` (the label at the pointer),
`row-handle`, `readout`, `pairs-button`, `pairs`, `steps`, `notice`, `record-line` (the line on the decode record), `panel`,
`panel-bar` (its tabs), `panel-body` and `button` (each button, and the Download link). Each ⋯
button is a `menu-button`, and its list a `menu`, each also named for its place:
`toolbar-menu-button` and `toolbar-menu`, and likewise `selected-`, `list-`, `text-` and `track-` (a
decoded track's ⋯); the Download button is a `menu-button` too. Each button that opens a filtered
list is a `picker-button`, and its list a `picker`: `list-picker-button` and `list-picker` (Kinds).
The List's Find box is `list-find`. A decoded track's controls over its name are a `track-name`,
holding its `track-grip`, its `track-name-button` (the name, which opens its dialog) and its ⋯. The
decoder dialog is `decoder-dialog`, its add list's field `decoder-dialog-find` and the list
`decoder-dialog-options`. Inside `facts`, each fact is a `fact` and also `fact-length`,
`fact-channels` or `fact-size`, with a `fact-separator` ("; ") between two. On the inset: `inset`,
`label`, `text`, `frame`, `canvas`, `plot` (over the canvas, what the pointer and the keys reach),
`opens-at` (its "Opens here"), `foot`, `measure`, `reading` (what the pointer or the keys lit),
`open` (Open, at the foot's end), `key`, `notice` and `decoded-note` (over an alias's track, why its
item doesn't show). On the reference: `popover` and `differs` (the line on the view's settings).

A part an element hides stays hidden, whatever `display` a page's rule gives it. A page's slotted
spans sit inside `title` and `facts`, and take the page's own rules.

A page sets the view's summary through these properties, set on the view or above it. `tickwave.css`
reads them too, which `::part()` can't reach, so a view styled this way keeps its height when it's
defined:

| Property | Sets | Without it |
|---|---|---|
| `--tickwave-summary-padding` | the summary's padding | `8px 10px 8px 14px` |
| `--tickwave-summary-gap` | the gap between its rows, and between the text and the button | `2px 12px` |
| `--tickwave-summary-border-width` | its border's widths | `1px` |
| `--tickwave-summary-border-color` | its border's colour | `var(--hair)` |
| `--tickwave-summary-background` | its background | `var(--surface)` |
| `--tickwave-summary-radius` | its corners' radius | `10px` |
| `--tickwave-title-size` | the title's font size | the view's |
| `--tickwave-facts-size` | the facts' font size | `13px` |
| `--tickwave-open-button-size` | the Open button's font size | `13px` |
| `--tickwave-open-button-padding` | its padding | `3px 9px` |
| `--tickwave-open-button-height` | its least height | `26px` |

The title and the facts take the view's `font-size` and `line-height`. The title is weight 600, and
breaks anywhere it must. To change that, or the facts' colour, a page styles its own spans.

Nothing moves under the reader. A readout's figures are tabular, and an inset's reading sets a
pulse's level as wide as "high" either way, so what follows it holds still as the pointer crosses
edges. A line of a readout, or of an inset's foot, is as tall from the first as once its figures
come, so a selection's counts, periods and analog figures show "…" in the figures' font, and so does
the periods' menu, while they're worked out. The analog figures keep their places too. The label at
a view's pointer keeps off the row it reads, and stays beside it, on screen. An inset takes its
final height once its footer and sidecar are in, so the data arriving moves nothing below it. A
control stays where the reader pressed it. One that opens or switches something undoes it when
pressed again, so a view's Open button reads Close while the view is open, and it's as wide either
way.

### From the module

`tickwave.js` also exports these functions:

| Function | Does |
|---|---|
| `registerFile(file, sidecar)` | makes a local `File` a `src`. The sidecar's `.toml` and `.jsonl` files can come with it |
| `loadDecoders(module)` | loads the decoders of a WASM module, a `Blob` or its bytes, for every recording the page decodes until it closes: a sidecar's tables may name them, and Add decoder… offers them. Resolves to their names, once each recording shown has them. One of a name loaded before takes its place. Rejects with why the module gives none |
| `registerLoader(loader)` | reads recordings at the URLs `loader.accepts`, asked before the loaders registered earlier |
| `recordingInfo(src)` | what a recording holds, from its footer: title, length, channels, size, content id |
| `previewMerge(inputs)` | several recordings on one time axis, as `tickwave merge` would put them: `inputs` is `[{src, stem}]`, each with its file's name without the extension. Resolves to `{src, merged}`: a `src` a view draws, and the preview, whose `mergedInfo` gives each channel's name (a later recording's clashing name takes its stem, as `stem/name`), `origin(channel)` the recording it comes from, and `ratios` the merged ticks in one of each recording's, as `{num, den}`. The preview ticks at the least common multiple of the recordings' rates, or at the fastest of them where the multiple has a term past 2^53, as `tickwave merge` does. Every recording starts at tick 0; a view moves them with `aligns` |
| `resolveSidecar(src, text, annotations)` | the annotations of a sidecar whose hand-written file is `text`, checked against the recording as `tickwave annotations check` checks them. Its includes are read beside `annotations`, the sidecar's address; when that is null, from the files registered with the recording, else from the files the recording bundles. An include none of them holds is a problem. Rejects with every problem, one a line |
| `readSidecar(src, text, annotations)` | as `resolveSidecar`, resolving to `{annotations, roles, view}`: the annotations, the roles the sidecar declares in their order, and its stored view, in ticks, or null |
| `bundledSidecar(src)` | the hand-written file of the sidecar the recording bundles, `{name, text}`, or null where it bundles none: what a page that edits the recording's sidecar starts from. Handed back with no address, to `readSidecar` or `annotationsText`, its includes are read from the same bundle |
| `configure({firstRead, maxDecodedBytes, cacheBytes})` | the size of the first read, from a recording's end, 32 KiB by default; the most the decoder takes from one block, overview block or strip, 64 MiB, past which it refuses the recording; and how much the page's recordings keep between them of what they decoded and read, 192 MiB |
