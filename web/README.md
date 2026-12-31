# tickwave's web elements

This directory holds the canvas renderer, its interaction, and four custom elements:
`<tickwave-view>`, `<tickwave-inset>`, `<tickwave-ref>` and, in a module of its own,
`<tickwave-chart>`. The first three draw from a small data-source interface, `src/source.ts`.
Behind it, the Rust core compiled to WASM reads `.tickwave` recordings in a worker, and a second
loader reads the dev page's in-memory fixtures.

If you want to put a recording in a page, read [The elements](#the-elements), or [the same thing on
tickwave's site](https://escapement-project.github.io/tickwave/docs/elements.html). In its examples,
`vX.Y.Z` stands for a [release](https://github.com/Escapement-Project/tickwave/releases), such as
v0.6.0, and the site fills that in.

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
  a capture from files, converted in a worker by `tickwave-convert.wasm`, set up in the view's rows,
  saved and shown
- `docs/index.html`, the docs, each with what it covers, and their search
- `docs/getting-started.html`, rendered from `site/docs/getting-started.md`: from a capture on the
  reader's disk to a decoded item cited in a page, then the command line
- `docs/viewer.html`, rendered from `site/docs/viewer.md`: reading a recording in a view
- `docs/native-viewer.html`, rendered from `site/docs/native-viewer.md`: `tickwave-viewer`, the
  desktop app
- `docs/elements.html`, rendered from this file's "The elements" section
- `docs/charts.html`, `docs/format.html` and `docs/annotations.html`, rendered from `CHARTS.md`,
  `FORMAT.md` and `ANNOTATIONS.md`
- `docs/converter.html`, rendered from `site/docs/converter.md`
- `docs/worked-example.html`, rendered from `site/docs/worked-example.md`: a measurement from a
  published recording, put in a page's text and checked
- `docs/decoding.html`, `docs/answers.html` and `docs/egui.html`, rendered from `DECODING.md`,
  `ANSWERS.md` and `crates/egui/README.md`, for program and decoder authors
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
annotations come, with room kept for their lane. Once they've come, a lane with none on the channels
shown says so, and a recording with none at all has no lane. A sidecar's problems go to the console
and to a short notice in the element. Past 100 of them, the console gets the rest in one message. The
recording still draws, with what holds to the rules (ANNOTATIONS.md, "What a reader leaves out"). A `[[decode]]` table that can't run
here is named there too, and the others decode. A sidecar of a later minor version than this reader
knows (ANNOTATIONS.md, "Versions") reads as far as this reader can, and what it leaves out goes to
the console and to the notice too, without a `tickwave-error`. A notice shows a problem before a
note. A notice goes with its cause, so a new recording or sidecar starts without the last one's.

Resolved annotations keep the sidecar's order: the hand-written file's, then each included file's.
That order says which kind stands first in the notes' list, while the lane, N and P sort by time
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

You can put a capture in a page you're writing, and let your readers look into it for themselves.
Point at a phrase, and the stretch it's about opens beside the text. The whole thing is a click away.
It takes a few lines of HTML, and you don't have to write any JavaScript.

A capture is the file your logic analyser saved. tickwave turns it into a recording, a `.tickwave`
file, and that's what goes in the page. This one uses a recording from tickwave's site, so you can
save it as `page.html`, open it, and it works:

```html
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width">
<meta name="color-scheme" content="light dark">
<title>A debug probe's first read</title>
<link rel="stylesheet"
  href="https://escapement-project.github.io/tickwave/vX.Y.Z/tickwave.css">
<script type="module"
  src="https://escapement-project.github.io/tickwave/vX.Y.Z/tickwave.js"></script>

<p>The probe starts by asking the chip <tickwave-ref for="capture"
  annotation="dpidr-read">who it is</tickwave-ref>.</p>

<tickwave-view id="capture"
  src="https://escapement-project.github.io/tickwave/fixtures/identify-swd.tickwave"
  annotations="https://escapement-project.github.io/tickwave/fixtures/identify-swd.annotations.toml">
</tickwave-view>
```

- **The link and the script** load tickwave. The files at that address never change, so your page
  won't change under you either.
- **`<tickwave-view>`** is the recording, closed until somebody presses Open. Its `annotations`
  attribute names the sidecar, a text file with the notes and the decoders that go with a recording.
  tickwave calls the notes annotations.
- **`<tickwave-ref>`** ties a phrase to one of those notes. `for` is the view's `id`, and
  `annotation` is the note's.

### Show your own recording

1. Open your capture on [the Open page](https://escapement-project.github.io/tickwave/open.html), add
   a decoder and a note or two, and press Save. [Getting started](../site/docs/getting-started.md)
   goes through it. You get one `.tickwave` file with the sidecar inside.
2. Put that file beside your page, like a picture.
3. In the page, change the view's `src` to the file's name and take out `annotations`.
4. Change the reference's `annotation` to the id of your note. It can also be the citation of a
   decoded transfer, such as `swd/transfer/377095057`, which the viewer gives when you select one.

To see it before you publish, you need a web server, because a browser won't let a page opened from
your disk read the files beside it. Python has one. Run `python3 -m http.server` in the page's
folder, and open `http://localhost:8000/page.html`. To publish, any host that serves plain files will
do, such as GitHub Pages.

### Which element to use

| Element | Use it for |
|---|---|
| [`<tickwave-ref>`](#tickwave-ref) | a phrase that says something about the recording. The stretch it's about opens beside the text, and nothing on the page moves |
| [`<tickwave-inset>`](#tickwave-inset) | that same stretch as a figure of its own, always in sight |
| [`<tickwave-view>`](#tickwave-view) | the whole recording, for a reader who wants to look around. Open, it's [the viewer](../site/docs/viewer.md) |
| [`<tickwave-chart>`](#tickwave-chart) | measurements against a setting, such as throughput against the clock. A point can open the recording it was read from |

### Phones, dark pages and your own colours

Two tags in that page are easy to forget. Without `viewport`, a phone shows the page tiny. Without
`color-scheme`, the page and the elements stay light on a phone that's set to dark.

If your page has colours of its own, hand them to the elements as CSS variables:

```html
<style>
  :root {
    --ink: #24292f; --ink-2: #57606a;
    --surface: #f6f8fa; --series-bus: #0a6c74;
  }
  @media (prefers-color-scheme: dark) {
    :root {
      --ink: #e6edf3; --ink-2: #9aa4ae;
      --surface: #161b22; --series-bus: #5cc8d0;
    }
  }
</style>

<tickwave-view src="capture.tickwave" series="bus"></tickwave-view>
```

`--ink` is for the text and the traces, `--ink-2` for quieter text, and `--surface` goes behind the
view. `--series-bus` is a colour for the traces alone, which `series="bus"` picks, and `bus` can be
any name you like. [Styling](#styling) has the full list.

### When nothing shows

Open the browser's console first (F12, then Console). tickwave and the browser both say there what
went wrong, and an element usually says it too, in a line at its foot.

If the phrase is plain text, and the view is an empty box or nothing at all, tickwave didn't load:

- The script needs its `type="module"`. Without it, the console says "Cannot use 'import.meta'
  outside a module".
- The script's address may be wrong. The console then says it couldn't be loaded.
- If you opened the page from your disk, with tickwave's files beside it, use [a web
  server](#show-your-own-recording) instead.
- Your server has to send `tickwave.js` as JavaScript. If it doesn't, the console names the type it
  sent, such as `text/plain`.
- If tickwave's files are on another site of yours, that one has to let your page load them (CORS).
  Use the ones on tickwave's site, or [put them beside the page](#on-your-own-site).
- Your host may have taken the script out of the page. See [Where scripts aren't
  allowed](#where-scripts-arent-allowed).

If the element has a message, it's one of these:

- **"capture.tickwave: HTTP 404"** There's no file at that address. The message leaves out the
  folder, so check that in `src` too. It starts from the folder your page is in.
- **"capture.tickwave: no answer from the server"** You opened the page from your disk, and the
  browser won't let it read the recording. Use [a web server](#show-your-own-recording).
- **"capture.tickwave: no answer from example.org"** The recording is on another site, which can't be
  reached or doesn't let other sites read its files (CORS). It has to send the header
  `Access-Control-Allow-Origin`, as GitHub Pages does. If you can't change that, put the recording on
  your own site.
- **"… no trailer at the end: a tickwave recording cut off or still being written, or not one at
  all"** Often it's a page that the server sends in place of a missing file. Open the recording's
  address in the browser to see what comes back. If the file really was cut off, the Open page can
  [repair a copy](../site/docs/converter.md#repairing-a-recording).
- **"… no loader reads it; tickwave.js reads .tickwave files"** `src` names the capture itself, such
  as a `.sr`. Convert it on the Open page first.
- **"no annotation the-frist-read"** The sidecar has no note with that id, so check the spelling. If
  the sidecar is missing, the message gives its address with a 404. A closed view says nothing of
  that until it's opened.
- **"the TOML file names "old.tickwave", not "new.tickwave""** The sidecar's `recording`
  line has another file's name. If you've renamed the recording, everything still works, and the new
  name in that line stops the message. If the sidecar was made for another recording, its notes don't
  fit this one.
- **"tickwave's decoder failed to start"**, or a message about WebAssembly. Your site sends a
  Content-Security-Policy, which has to [allow a few things](#with-a-content-security-policy). If the
  view is a line of text with no box around it, that's the policy too.

Two more give no message:

- **Pointing at a phrase does nothing.** Its `for` has to be the `id` of a view on the same page. If
  the phrase is in a shadow root, the view can be in it too, or anywhere around it.
- **Everything after the view is gone.** Close it with `</tickwave-view>`. HTML doesn't take
  `<tickwave-view … />` as closed, so the rest of the page ends up inside it. The same goes for the
  other elements.

### Where scripts aren't allowed

A page has to be allowed two things: loading a script, and keeping the `<tickwave-…>` tags in its
HTML. GitHub allows neither in a README or an issue. WordPress.com only keeps a script [on a paid plan
with hosting features on](https://wordpress.com/support/wordpress-editor/blocks/custom-html-block/).
If you're not sure about yours, publish the example at the top of this page and see if its phrase
comes out as plain text.

On such a page, use a picture that opens the recording when it's clicked. The [`tickwave`
command](../site/docs/getting-started.md#install-tickwave) draws one:

```sh
tickwave render capture.tickwave --annotation the-first-read \
    --width 720 -o first-read.svg
```

In Markdown, that goes in as:

```markdown
[![The probe's first read](first-read.svg)](https://escapement-project.github.io/tickwave/open.html?src=https://example.org/capture.tickwave&annotation=the-first-read)
```

And in HTML:

```html
<a href="https://escapement-project.github.io/tickwave/open.html?src=https://example.org/capture.tickwave&amp;annotation=the-first-read">
  <img src="first-read.svg" width="720" alt="The probe's first read"></a>
```

`src` is the recording's full address, on a site that lets others read its files. For a file in a
public GitHub repository, that's `https://raw.githubusercontent.com/OWNER/REPO/main/capture.tickwave`.
`annotation` is the note to open at. If the recording's sidecar is a file of its own, add
`&annotations=` and its address. The SVG follows the reader's day or night. If your host doesn't take
one, name the file `.png`. [Rendering a figure](../site/docs/render.md) has the rest.

### What your readers get

- **Browsers.** The elements are tested in Firefox and in Chromium, which Chrome and Edge are built
  on. Safari isn't tested.
- **Phones.** A tap on a phrase opens its stretch. In a view, two fingers zoom, and one that rests on
  the rows reads them.
- **Without scripts.** A phrase is still there to read. A view is an empty box, unless you [write its
  title and facts into the page](#the-title-and-the-facts), and an inset is nothing at all. You can
  put a link to the recording in a `<noscript>` beside it.
- **On paper.** An open view prints its title and facts, and its plot on white, laid out for the width
  of the paper. Over a persistence view stand what it's of and how many occurrences its shades count. A
  closed view prints its title and facts alone, and an inset prints as it stands, scaled to the paper. If
  your page has a dark face of its own, give its light colours to `[data-face="day"]`, and a view prints in
  those.
- **Later on.** A page keeps the version whose address it names, so it goes on working as you left it.
  Before you move it to a newer one, read "What to change when you update" in the
  [changelog](../CHANGELOG.md).

### Loading

`tickwave.js` defines the view, the inset and the reference, and loads the rest from beside itself
when a page first needs it. `tickwave.css` keeps the view's room until then. A closed view still grows
by a line or two as its title and facts come in, unless [your page writes
them](#the-title-and-the-facts).

A recording is read a piece at a time: the end of the file first, which says what's in it, and then
only the channels and the stretch a view shows. So a long recording costs a reader what they look at.
That takes a server that answers byte ranges (HTTP `Range`). With one that doesn't, everything still
works, but each reader downloads the whole file.

#### On your own site

Each release has the files in one zip, `tickwave-web-vX.Y.Z.zip`. Unpack it on your site and link two
of them:

```html
<link rel="stylesheet" href="tickwave-web-vX.Y.Z/tickwave.css">
<script type="module" src="tickwave-web-vX.Y.Z/tickwave.js"></script>
```

Keep the folder whole, because `tickwave.js` finds the others beside itself:

| File | When a page loads it |
|---|---|
| `tickwave.js`, `tickwave.css` | always |
| `tickwave-worker.js`, `tickwave.wasm` | with its first recording |
| `tickwave-decode-worker.js`, `tickwave-decode.wasm` | when it first decodes one, or shows a persistence view |
| `tickwave-convert-worker.js`, `tickwave-convert.wasm` | when a reader first exports one or saves a part of it, which takes the view's `download` |
| `tickwave-chart.js` | for a chart, with a script tag of its own |
| `tickwave-load.js` | in place of `tickwave.js` and `tickwave-chart.js` ([below](#only-when-a-reader-gets-there)) |

They can be on a different site from the page, as long as that one sends them with
`Access-Control-Allow-Origin`. In each version's folder on tickwave's site, `SHA256SUMS` lists what
the files should be.

#### Only when a reader gets there

On a long page, link `tickwave-load.js` instead, from the same folder:

```html
<script type="module"
  src="https://escapement-project.github.io/tickwave/vX.Y.Z/tickwave-load.js"></script>
```

It loads `tickwave.js` once a view, an inset or a reference comes within 600 px of the window, and
`tickwave-chart.js` once a chart does. Until then a reference is its plain text. It works for elements
a script adds later too. It has the rules of `tickwave.css` inside, but they only arrive once the page
is parsed, so link the stylesheet as well if the page mustn't move at all.

#### The title and the facts

A view writes the recording's title and facts once it has read them. If you write them into the page
yourself, they're there from the first frame, and for a reader without scripts:

```html
<tickwave-view src="reads.tickwave">
  <span slot="title">SWD reads</span>
  <span slot="facts">524 ms; 2 channels: SWCLK, SWDIO; 4.7 KiB</span>
</tickwave-view>
```

The view compares them with the recording, and warns in the console if one doesn't match. Put nothing
else inside a view, and leave its `display` alone in your CSS, as the stylesheet sets it.

#### Recordings on another site

A recording can be on another site than the page if that one sends `Access-Control-Allow-Origin`, as
GitHub Pages does. One larger than 32 KiB then takes one more request to open.

If you replace a recording while somebody has the page open, the view stops reading it and asks them
to reload the page. It can tell from the file's size, its `ETag` or its `Last-Modified`. Across sites
a browser only shows the page `Last-Modified`, unless that server also sends
`Access-Control-Expose-Headers: Content-Range, ETag`. If it sends none of them, a view can end up
drawing the new recording beside the old one, so publish a changed recording under a new name.

#### With a Content-Security-Policy

If your site sends one, the elements need their own styles allowed, and the recording's reader needs
WebAssembly. With tickwave's files on your own site, that's these two:

```text
style-src 'self' 'unsafe-inline'; script-src 'self' 'wasm-unsafe-eval'
```

With the files on tickwave's site, it also has to allow that site, and a worker made from a `blob:`:

```text
script-src https://escapement-project.github.io 'wasm-unsafe-eval';
style-src https://escapement-project.github.io 'unsafe-inline';
connect-src 'self' https://escapement-project.github.io;
worker-src blob:
```

A recording on a third site needs that one in `connect-src` too.

### `<tickwave-view>`

The whole recording. Closed, it has a title, a line of facts, an Open button and Open in tickwave.
Open, your readers can look around in it, read it at the pointer, time it from A to B, and press an
item or a note for what it was. For the rest, such as the lists, the find and writing notes, Open in
tickwave opens the same stretch, with the same cursors and the same item selected, on [the Open
page](https://escapement-project.github.io/tickwave/open.html). [The
viewer](../site/docs/viewer.md#in-an-article) says which is where.

Open in tickwave is only there if that page can read your recording. It has to be on `https`, and on
a server that [lets other sites read it](#recordings-on-another-site), as GitHub Pages does.

| Attribute | What it sets |
|---|---|
| `src` | the recording's address |
| `annotations` | its sidecar's address. Leave it out if the recording has its sidecar inside |
| `open` | the view starts open |
| `window` | what an open view shows first: two times (`"317.8 ms 318.0 ms"`), a note's id, or a decoded item's citation. Without it, the span the sidecar gives, or else everything |
| `channels` | the channels to show, in order: `"SWCLK SWDIO"`. If a name has a space in it, or starts with `[`, write a JSON list: `'["CLK", "I (verge)"]'`. Without it, those the sidecar gives, or else all of them |
| `series` | a colour for the traces, by name: with `series="bus"` they take your page's `--series-bus`. A name has lower-case letters, digits, `_` and `-`, and starts with a letter |
| `download` | adds a Download control beside Open |
| `values` | `fit` keeps each analog row scaled to what's in view. The reader then can't scale it by hand |
| `wheel` | `zoom` lets the wheel zoom at once. Without it, the wheel scrolls the page until the reader has clicked in the plot, so nobody gets stuck on a view while scrolling past. Set it on a page that people open for the view itself |
| `persistence` | the id of one of the sidecar's persistence views, to show in place of the timeline |
| `shaping` | the reader can move, trim and reorder the channels, and has everything else the Open page's viewer has |

A time is a number with a unit (`s`, `ms`, `us`, `ns` or `ps`), or a whole number of ticks. A tick is
the recording's own unit of time, such as 1 ns.

If `window` or `channels` has something the recording hasn't got, a line under the view says so.

`persistence` lays every occurrence of an event over the others, as [Persistence
views](../site/docs/viewer.md#persistence-views) shows. You can set, change and remove it, `values`
and `shaping` at any time.

#### What the sidecar decides

Most of how a view looks is in the sidecar, not in the page: the [decoders](../ANNOTATIONS.md#decoding)
that run, the channels that [share a row](../ANNOTATIONS.md#overlays), the
[channels and the stretch](../ANNOTATIONS.md#the-stored-view) it starts with, and the persistence
views. So if somebody downloads the recording with its sidecar and opens it elsewhere, they see what
your page showed. The page's own `channels`, `window` and `series` win over it.

A view with decoders says over the plot when the recording has no decode record. That's a copy of
what the decoders found, kept in the recording so that a view needn't decode it all again. For a long
recording it's worth having: [`tickwave decode
--record`](../site/docs/converter.md#writing-the-decode-into-the-recording) writes it.

#### Download

![A closed view of identify-swd.tickwave with its sidecar named and download set: its title and facts, with Download ▾ and Open beside them, and the list Download ▾ opens under its button: identify-swd.tickwave, then the hand-written identify-swd.annotations.toml, then identify-swd.swd.jsonl, which it includes](../site/docs/img/elements/download-day.webp)

With `download`, a reader can save the recording. If the view names a sidecar, the button opens a list
of the recording and the sidecar's files. If the recording is on another site, the browser saves it
under the name that server gives, or opens it in the tab.

#### Its size

A view is as wide as the text around it. Open, it's as tall as its rows, and the card of what's
selected comes under them. If you cite an item, those are only the rows it's about, with a line that
opens the others, so a view on an item is a small one. For a recording with many channels, name the
ones your text is about in `channels`.

A view with `open` grows to that height as it loads. If the page under it mustn't move, give it a
`min-height` in your CSS. Give it a `height` and it keeps to that, and the rows scroll inside it,
under the time axis. So does what a card says that is too tall to leave the rows some of it.

A view draws some 800 analog rows or 2,300 digital ones at most. With more than that it says how many
it shows, and `channels` picks others.

Where the page scrolls a view's rows, its time axis stays at the window's top while the rows go by.
If your page has a sticky header, set `--tickwave-toolbar-top` to that header's height.

### `<tickwave-inset>`

One stretch of a recording as a figure, with the note's label and text above it:

![An inset of identify-swd.tickwave's annotation dpidr-read, with href set: its label "Reading the debug port's ID register" and its text above SWCLK and SWDIO and the notes inside its span, then under the trace the measure "SWCLK 999.93 kHz mean of 45 periods" with Open › at the line's end, and the key, probe drives and target drives](../site/docs/img/elements/inset-day.webp)

```html
<tickwave-inset src="identify-swd.tickwave"
  annotations="identify-swd.annotations.toml" annotation="dpidr-read"
  href="https://escapement-project.github.io/tickwave/open.html"></tickwave-inset>
```

| Attribute | What it sets |
|---|---|
| `src`, `annotations`, `channels`, `series` | as for `<tickwave-view>` |
| `annotation` | the note to show, by its id, or a decoded item by its citation |
| `for` | the `id` of a view on the page, which a click opens at this stretch |
| `href` | a page that a click opens the recording on instead, such as tickwave's Open page |
| `pad` | the room either side of the stretch: a share of it (`"10%"`, and `6%` without the attribute) or a time |
| `scale` | a fixed time scale, such as `"50 ns/px"`, so that insets side by side can be compared |
| `sweep` | `off` draws the inset at once. Without it, the trace sweeps in from the left as the inset appears, unless the reader prefers reduced motion |
| `persistence` | one of the sidecar's persistence views, by its id, in place of the note |

The line under the trace is the note's `measure`, if it has one: the clock's rate or period over the
stretch, or the time between two edges ([Measures](../ANNOTATIONS.md#measures)). Point at one of the
notes inside the inset, or at a pulse, and the line reads that instead. A reader can zoom in and move
within the stretch, but not out of it.

With `for` or `href`, a click opens the recording at the note under the pointer, or at the inset's
own. `for` wins if it names a view on the page. With `href`, the inset adds `src`, `annotations`,
`annotation` and, zoomed in, `window` to that page's address, so any page that reads them will do.

An inset of a decoded item decodes the recording itself, with the sidecar's own settings, and shows
the decoder's track under the channels.

It gets its height once the recording's end and the sidecar are in, and keeps it from then on. If your
page mustn't move even before that, give the inset a `min-height` in your CSS. It takes more room on a
phone, where its text wraps.

### `<tickwave-ref>`

A phrase about the recording. Point at it, or Tab to it, and an inset opens beside the text. The
pointer can go into the inset to read it, and Escape puts it away. If the page has a view of the
recording, a click opens it there. On a touch screen, a tap opens the inset, and Open, inside it, the
view.

| Attribute | What it sets |
|---|---|
| `annotation` | the note it's about, by its id, or a decoded item by its citation |
| `for` | the `id` of a view on the page. The reference takes its recording, sidecar, channels and series |
| `src`, `annotations`, `series` | the recording, its sidecar and the series, if the page has no view of it |
| `points` | with `for` naming a chart, the points it's about, as `series@x`: `"clang@50 stock@20"` |

It fetches nothing until it's scrolled into view. To a screen reader, the note's label and text
describe the phrase.

A phrase about a decoded item always shows it with the recording's own settings. If a reader has
changed the decoder in the view, the inset says how the item stands there, with a button to put the
settings back:

![A reference to swd/transfer/377095057 for an open view whose SWD reads two turnaround cycles, where the recording's table reads the default one: its popover's line "In the view: current: Read DP 0x00: OK, 0x6BA02477", the button "Use the recording's settings", and the inset of the transfer as the recording gives it](../site/docs/img/elements/differs-day.webp)

A phrase can be about points of a chart too. Pointing at it then rings them in the chart and lists
their figures ([References to points](../CHARTS.md#references-to-points)):

```html
Verge writes at <tickwave-ref for="figure-1"
  points="clang@50 stock@20">3.4×</tickwave-ref> the rate of NXP's firmware.
```

### `<tickwave-chart>`

Measurements against a setting, such as write speed against the clock. If each figure in your table
was measured from a recording, its point in the chart can open that recording.

This page works as it stands. Its speeds are made up, and the recording is tickwave's example. Save
it as `page.html`:

```html
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width">
<meta name="color-scheme" content="light dark">
<title>Write speed against the clock</title>
<link rel="stylesheet"
  href="https://escapement-project.github.io/tickwave/vX.Y.Z/tickwave.css">
<script type="module"
  src="https://escapement-project.github.io/tickwave/vX.Y.Z/tickwave-load.js"></script>

<figure>
  <tickwave-chart src="writes.chart.json" legend="above"></tickwave-chart>
  <figcaption>How fast a probe writes, against its clock.</figcaption>
</figure>

<tickwave-view
  src="https://escapement-project.github.io/tickwave/fixtures/identify-swd.tickwave"
  annotations="https://escapement-project.github.io/tickwave/fixtures/identify-swd.annotations.toml">
</tickwave-view>
```

The figures go in a file beside it, `writes.chart.json`:

```json
{
  "format": "tickwave-chart/1",
  "x": { "name": "SWD clock", "unit": "MHz", "values": ["1", "5", "10"] },
  "y": { "name": "Writes", "unit": "KiB/s" },
  "series": [
    {
      "id": "probe", "name": "My probe", "colour": "probe",
      "points": [
        {
          "value": "81.0",
          "evidence": {
            "recording": "https://escapement-project.github.io/tickwave/fixtures/identify-swd.tickwave",
            "annotations": "https://escapement-project.github.io/tickwave/fixtures/identify-swd.annotations.toml",
            "annotation": "dpidr-read"
          }
        },
        { "value": "395.3" },
        { "value": "744.8" }
      ]
    }
  ]
}
```

Look at the page through [a web server](#show-your-own-recording). Point at the first point, and the
stretch it stands for opens under the chart. Click it, and the view further down opens there. With a
finger, a tap opens the stretch, and Open, inside it, the view.

To put your own figures in:

1. Write your settings in `values`, from the lowest to the highest. `points` has an entry for each,
   in the same order. Put `null` where you have no figure.
2. Keep the quotes around the numbers. The chart shows each with the digits you wrote, so `"81.0"`
   keeps its last one.
3. Give each point its `evidence`: the recording, its sidecar, and the id of the note to open at, or
   the citation of a decoded item. Leave out `annotations` if the sidecar is inside the recording. A
   file name on its own is looked for beside the chart's file.
4. Put a view of each recording on the page. Without one the stretch still opens, but a click does
   nothing more.

`colour` picks one of your page's colours, so this line draws in `--series-probe` if you set that,
and in the text's colour if you don't. For a second line, add another entry to `series`. The file
can also say that a run failed, how far the runs were apart, or where a limit is, and it can put an
axis on a log scale. [Charts](../CHARTS.md#the-data-tickwave-chart1) has all of it.

If your figures are in your recordings' notes already, [`tickwave
chart`](../CHARTS.md#charts-from-recordings) writes the file from them.

`tickwave-load.js` brings in whatever the page needs. If your page has `tickwave.js` already, add
`tickwave-chart.js` from the same folder, in a script tag of its own.

| Attribute | What it sets |
|---|---|
| `src` | the file with the figures |
| `legend` | `above` puts a key over the plot. Without it there's none |
| `end-labels` | names each line at its right end |
| `readout` | where the figures at the pointer show: `tooltip`, beside it, or `below`, in rows under the plot. It's `tooltip` unless you set it |
| `height` | the plot's height in pixels, 330 unless you set it |
| `show` | the lines to draw, by id, as in `"probe other"`. Without it, all that the file doesn't hide |
| `selected` | a setting that's picked from the start, and stays so until the reader picks another |
| `highlight` | points to put a ring round, as `line@setting`: `"probe@1 probe@10"` |
| `table` | the `id` of [your table](#a-chart-beside-its-table) on the page |
| `group` | charts with the same group pick the same setting together |
| `sweep` | `off` draws the lines at once. Without it, they draw from left to right as the chart comes into sight |

The chart is as wide as the text around it. It's SVG in the page itself, so it still shows in
Firefox's reader view. A phrase in your text can [ring some of its points](#tickwave-ref).

If it stays empty, it says why:

- **"writes.chart.json: HTTP 404"** There's no file at that address.
- **"Failed to fetch"** You opened the page from your disk. Use [a web
  server](#show-your-own-recording).
- **"series[0].points[1].value: 395.3 is not a decimal string"** A number has lost its quotes. It
  counts from 0, so this is the second point of the first line.
- **"series[0].points: not one a setting (3)"** There are three settings in `values`, and this line
  hasn't got three points.

#### A chart beside its table

If the table is on the page as well, the two can follow each other. Name the table in the chart, and
say in each cell's `data-ref` what it holds: a figure as `line@setting`, a line's name by its id,
and a setting as `@setting`.

```html
<style>
  #writes [data-picked] { background: #8883; }
</style>

<tickwave-chart src="writes.chart.json" table="writes"></tickwave-chart>

<table id="writes">
  <tr>
    <th>SWD clock, MHz</th>
    <td data-ref="@1">1</td> <td data-ref="@5">5</td> <td data-ref="@10">10</td>
  </tr>
  <tr>
    <th data-ref="probe">My probe, KiB/s</th>
    <td data-ref="probe@1">81.0</td> <td data-ref="probe@5">395.3</td>
    <td data-ref="probe@10">744.8</td>
  </tr>
</table>
```

Point at a setting in the chart, and its cells get `data-picked`, for you to style. Point at a
figure in the table, and the chart shows it. [The table](../CHARTS.md#the-table) has the other two
marks. [Charts](../CHARTS.md) also has the chart's events and what it does from JavaScript.

### Styling

The elements draw in your page's own colours and fonts. They read these CSS variables, and use the
browser's own colours for any that your page doesn't set:

| Property | Draws |
|---|---|
| `--ink`, `--ink-2` | text, traces and cursors; quieter text |
| `--page`, `--surface`, `--raised` | the backgrounds under the elements and their controls |
| `--hair`, `--rule` | dividers; the outlines of controls |
| `--wash` | what the pointer is on |
| `--attention-ink` | a line that says something's wrong |
| `--fault-ink`, `--fault-fill` | an error in a decoder's row, on the strip, at the foot and in the list of errors: its words, and its marks. `--attention-ink` unless you set them |
| `--series-<name>` | the traces, with `series="<name>"`, and a trace in a shared row whose sidecar names that series |
| `--font-text`, `--font-figures` | labels; the readouts' figures |
| `--tickwave-line-weight` | how thick the traces are, in pixels, 1.5 unless you set it. The chart doesn't read it |
| `--tickwave-toolbar-top` | how far under the window's top a view's time axis stops as the page scrolls: any CSS length, 0 unless you set it. `none` is 0 too |

If your page doesn't set a series' colour, the trace takes the one its recording has stored, and ink
if it has none. The elements follow your page when it goes from light to dark, whether that's the
system's setting or a class, a style or a `data-face` on `<html>`.

These are for a sidecar that says who drives a line ([Roles](../ANNOTATIONS.md#roles)) or puts several
channels in a row ([Overlays](../ANNOTATIONS.md#overlays)). The ones for a role win over the look
the sidecar gives it:

| Property | Draws |
|---|---|
| `--tickwave-role-<name>` | the colour of the lines that role `<name>` drives |
| `--tickwave-role-<name>-weight` | how many pixels thicker its lines are, from 0 to 4 |
| `--tickwave-role-<name>-dash` | its dash and gap lengths, in line widths: numbers in pairs, apart by spaces or commas. `none` draws it solid |
| `--dash-overlay-2` to `--dash-overlay-4` | the dash of the second to the fourth trace in a row, in pixels at a 2 px line, for a trace whose sidecar gives none. Without them, `6 2 6 6`, `6 2 2 2 2 2` and `2 2 2 2 2 6` |

#### The closed view

These set the look of a view's title and facts, on the view or on anything around it. `tickwave.css`
reads them too, so the view doesn't jump when it loads. A `::part()` rule can't do that.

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

The title and the facts take the view's `font-size` and `line-height`. To change more than that, write
[your own](#the-title-and-the-facts) and style those.

#### Parts

For anything else, each piece has a name that `::part()` takes, such as
`tickwave-view::part(open-button)`. What an element has hidden stays hidden, whatever `display` you
give it.

- **A closed view**: `summary`, `title`, `facts` (each fact in it is a `fact`, and also
  `fact-length`, `fact-channels` or `fact-size`, with a `fact-separator` between two),
  `open-button`, `open-page-button` (Open in tickwave), `download-button`,
  `download-menu-button`, `download-menu`, `download-link` and `download-note`.
- **An open view**: `viewer`, `corner` (the buttons at the time axis's left) and in it
  `errors-button`, `cursor-flag` and in it `cursor-time` (the field with its time), `cursor-tools`
  (what's between the flags) and each `cursor-tool` in it, `plot`, `hint`, `reading` (the label at
  the pointer), `row-name` (what stands before a row's trace, with its `fold-button` and
  `row-reading`), `rows-below` (what says that rows are left under what's in sight), `shelf` and in
  it `details`, the card of what's selected, and `notice`.
- **A view with `shaping`**: `strip` (the whole recording, over the time axis), `row-grip`,
  `row-handle`, `row-out` (the × of a row of pulse lengths), `trace-name` and `trace-out` (a channel's name in a
  row that several share, and the × that gives it a row of its own), `add-row` (the button under the rows),
  `keys-dialog` (the list of the keys), and its
  foot and shelf: `foot`, each `foot-button` in it, `shelf`, in it `list`, with
  `list-kinds`, `list-find` and `list-rows`, and `details`, the card of what's selected (the one
  kept beside it is a `details` too, and also `kept`); and what's measured: `measure`, what each
  channel does from A to B; and over the list of the time between two wires `spread`, its bars, with
  `limit`, the field on their limit's line.
- **A view's decoders**: `track-name`, a decoder's `row-name`, with its `track-grip` and
  `track-name-button`; `decoder-dialog`, `decoder-dialog-find` and `decoder-dialog-options`; and
  `channel-dialog`, what a channel's name opens.
- **What makes a digital channel from an analog one**, on the Open page: `level`, a level's line on the trace
  with its flag, and also `level-high` or `level-low`; and `levels-row`, the form under the trace.
- **A persistence view**: `persistence-select`, the dropdown over the plot where the sidecar has
  several, and `key`, what its shades stand for. On the Open page: `persistence-which`,
  `persistence-edge` and `persistence-what`, the dropdowns of its sentence, `lay-row`, the button under
  its rows, and `lay-dialog`, the list that opens.
- **Buttons and menus**: every button is a `button`, and every ⋯ a `menu-button` and its list a
  `menu`. A ⋯ and its list also have a name for their place: `corner-menu-button` and `corner-menu`,
  or `cursor-tools-menu-button` and `cursor-tools-menu`. The menu that a right click opens is the
  `context-menu`.
- **An inset**: `inset`, `label`, `text`, `frame`, `canvas`, `plot`, `opens-at` (its "Opens here"),
  `foot`, `measure`, `reading`, `open`, `key`, `notice` and `decoded-note`.
- **A reference**: `popover`, and `differs`, the line on the view's settings.

### From JavaScript

You don't need any of this to show a recording. It's for a page that moves a view, or answers what a
reader does in one.

You can set a property at any time, even before `tickwave.js` has loaded. A method has to wait for it:

```js
await customElements.whenDefined("tickwave-view");
document.getElementById("swd").setWindow("317.8 ms", "318.0 ms");
```

React, Vue and the like can write the attributes as they stand in the tables above. `shape`,
`aligns`, `clocks`, `recipe` and `selectedItem` can be set in any order with another `src`, and are for that
recording. Preact writes an empty text where you give null, and an empty `recipe` or
`annotationsText` takes every decoder or note away. Leave those two out instead.

LiveView, Turbo and htmx can update a page in place, and that closes a view the reader has opened, as
the HTML from your server doesn't say it's open. To keep a view, a reference or a chart as it stands,
give it an `id` and tell the tool to leave it alone:

| Tool | On the element |
|---|---|
| LiveView | `phx-update="ignore"` |
| Turbo, when the page refreshes itself | `data-turbo-permanent` |
| htmx | `hx-preserve` |

Times here are in ticks, the recording's own unit of time, counted from its start. A few other words
in these tables:

- the footer is the end of the file, which says what's in it;
- the stored view is what the sidecar says a view starts with;
- the pass is the decoders' run through the whole recording, and a view shows what it can before that
  has finished;
- an alias is a note that names a decoded item;
- a fold is a persistence view laying one occurrence after another over the first.

#### A view's methods and properties

| Method or property | Does |
|---|---|
| `show(id, span?)` | opens the view at an annotation or a decoded item's citation, with its card, over `span` (`{start, end}` in ticks) if one is given. Resolves once it has drawn |
| `reveal(id, span?)` | `show(id, span)`, then, once the view has drawn with its tracks and any cited item in its shelf, brings it into sight as far as the screen holds it, from its top or from where the cited row stands over its card, and puts the focus on its plot, as a reference, an inset or a chart's point does. Where the focus has moved since `reveal` was called, it stays there |
| `focus()` | puts the focus on the plot, or on the Open button while the view is closed |
| `setWindow(start, end)` | shows a span: ticks, or times such as `"317.8 ms"`. Called before the footer arrives, it shows the span once it has |
| `hold(name)` | holds group `name` at an edge in sight that it shares with another group, the one nearest the middle of the window, or at the middle where it shares none. From then on its band stretches it from there. A group that's held is let go: its clock runs as the others do again, and the place it was held at stays where it is |
| `settled()` | resolves once the view has drawn everything it shows, a decode's tracks over the window and the card of what's selected included, no alias's item is still being derived from the decode record, and each `<tickwave-ref>` on the view has been told where the item it cites stands. It waits for a `src`, `annotations` or `annotationsText` just set, and while a read that failed waits to go out again. While a persistence view shows, it also waits for the fold, and any fold a move starts, to stop: complete, refused or failed. While the view is closed, or its recording can't be read, it doesn't resolve |
| `tickAt(clientX)` | the tick under a point in the window, or null before the view has drawn |
| `open` | whether the view is open; setting it opens or closes it |
| `window` | where the view is going, `{start, end}` in ticks: the span shown, or while a zoom step eases, the span it eases to. Setting it, to such a span or to what the attribute takes, sets the attribute |
| `cursors` | cursors A and B, `{a, b}` in ticks; null where one is not placed. Setting it places them, inside the capture, and null takes both away. Like cursors a reader places one after the other, it fires no `tickwave-select`. Set before the recording is in, it waits for it |
| `selection` | from cursor A to cursor B, `{start, end}` in ticks with the earlier first; null unless both are placed, apart. Setting it to whole ticks puts A at its start and B at its end, inside the capture, and `tickwave-select` fires. Null, or a stretch of no length, takes both away. Set before the recording is in, it waits for it |
| `shaping` | the attribute, as a boolean |
| `values` | the attribute, or null; setting null removes it |
| `persistence` | the attribute, or null; setting null removes it, and the timeline is back |
| `persistences` | the persistence views the sidecar declares and keeps, in its order, each `{id, label}`: its label, or its traces' channels joined by " / ", each by the name it shows under (`names`). Empty until the sidecar is read |
| `shape` | each channel's shape, by its name: `offset`, the ticks it is moved by, and `keep`, the part of its own data kept (`{from, to}` in its ticks before the move), or null for all of it. A group's alignment is not in the offset. Setting it moves and trims the channels it names, each move landing on whole ticks of the channel's source as a grip's does (`shaping`). Nothing changes the recording |
| `groups` | channels that belong together, such as the recordings of a merge: `[{name, channels}]`, the channels by name. Each group's rows sit under a head row with its name. While the view shapes, a channel's grip moves its row only among its own group's rows |
| `aligns` | each group's alignment, by its name: the ticks all its channels are moved by, later when positive, on top of each channel's own offset. Setting it moves the groups it names |
| `clocks` | the groups that are held, by name, as two recordings whose clocks don't run alike are lined up: each `{stretch, pins}`, `stretch` how many times as long its ticks are, as `{num, den}`, and `pins` where it's held and where it was stretched from last, in its ticks as recorded. Setting it stretches the groups it names, and null lets one go. Only a merge's preview (`previewMerge`) can be stretched |
| `names` | the name each channel shows under, by its recorded name: `{recorded: shown}`, as the Open page sets it while a reader types a new name. A channel with none here shows without the scopes that all of the recording's channels share (The rows, below), or whole where that would be a name given here. The names column, the summary's facts, what's measured from A to B, the controls' accessible names and the decoder dialog's channel choices give it. Everything else keeps the recorded name: the recording, `shape`, `groups`, `channels`, the sidecar's annotations and the events, but for `tickwave-summary`, which gives the facts as shown, and `tickwave-persistences`, whose labels name channels as shown. A name left empty, or the recorded one, takes the name given away. Setting `shape` leaves it |
| `annotationsText` | the sidecar's hand-written file as text, in place of the file at `annotations`, whose includes it still reads; with no `annotations`, the includes are the recording's bundled files. The view redraws the annotations and keeps its place and its cursors. Its `[[decode]]` tables bind the decode again where they differ from those it decodes; a page can write each `tickwave-recipe` back into the text as it fires, and a change's tables bind nothing, even where the text comes after the reader's next change. Other errors expected in its `[view]` table (`expected`, `expected_kinds`) are taken without binding again. Null goes back to the file |
| `summary` | the recording's own `title` and `facts`, the facts as one line, and `matches`: whether the text the page wrote matches them. Null until the view has read what they need. The title is whole here, where the view shows its first 1,000 characters |
| `selectedItem` | the item selected on a track, `{citation, analysis, kind, start, end, label}`: its citation, its analysis's id, its kind, its start and end in ticks and its fullest label. The property is null when nothing is selected. An open item has an `end` key with value null. It stays null if a gap or the recording's end cuts the item short. Check for null before using `end` as a tick. JavaScript treats null as zero in arithmetic. Setting it to a citation, or to another view's `selectedItem`, selects that item and moves the plot to it, as a row of a list does, first to a window narrow enough for the decode to hold it at the view's width where the view is zoomed out; until the decode has found it, it reads as it did. A citation the decode can't find there leaves it null, and the shelf says why. Set before the decode binds, it applies once it has. Null clears the selection |
| `recipe` | the view's `[[decode]]` tables as TOML, with the reader's changes, or null where the view decodes nothing. Setting it takes what the tables given say: each analysis's settings, analyses added, and analyses left out or given another decoder, version or inputs under the same id; the tracks are laid out for them, and the selection stays unless its analysis is left out. It is read again once the change has decoded its analysis over a window that holds it: where the change leaves no such item, it goes, and the shelf says why. Every table is checked before any of it is taken, so tables with any the decoders refuse, such as a decoder this tickwave hasn't, a channel the recording hasn't, a setting out of its range, or an id a generator of the sidecar has as its name, leave the decode as it was: the view's notice says why, as a `tickwave-error`. Setting it fires no `tickwave-recipe`. Set before the decode binds, it applies once it has |
| `decoders` | each analysis, `{id, decoder, settings, from, why}`: its id and decoder, its settings by name, and where its result comes from: `"record"` where the decode record gives it whole, else `"pass"`, with why not the record in `why`. Empty where the view decodes nothing |

#### A view's events

| Event | When, and its `detail` |
|---|---|
| `tickwave-open` | the view opens: `{src}` |
| `tickwave-window` | the span shown changes: `{start, end}` |
| `tickwave-select` | A and B are set together, by a drag along the time axis once it's let go, or by `selection`, and not where one of them is placed or moved alone: the stretch's `start`, `end`, `duration`, `edges` by channel, and `periods` for the first digital channel shown, in ticks that need not be whole, and `statistics` by analog channel: `samples`, `min`, `mean`, `max` and `integral`, in the channel's unit, the integral times seconds. The last four are null where the span holds too many samples to read, and the three before the integral where it holds none. It fires once for the stretch, when they are all read, and not at all where a cursor has moved by then |
| `tickwave-cursor` | a cursor is placed, moved or cleared, and all along as one is dragged or a stretch is: `{a, b}` in ticks, and `{aTime, bTime}`, each a time at the recording's resolution as text; null where a cursor is not placed |
| `tickwave-annotation` | an annotation's label is clicked: `{id}`. Cancel it where the page shows the note itself: the view's shelf then stays shut, where it would open on the note |
| `tickwave-persistence` | a persistence view's fold starts, with none folded, once the annotations and the decode it waits for are in; its first fold is complete; or the view goes back to the timeline: `{id, folded, total, complete}`, the table's id, or null on the timeline, and for each anchor, in the key's order, the occurrences folded and how many there are, null until that's known. A fold that a move or a resize starts fires no event |
| `tickwave-persistences` | the view has read its sidecar, and again whenever its persistence views change: `{persistences}`, each `{id, label}` in the sidecar's order. The `persistences` property holds the same list as the event fires, so a page that listens late reads it there. The first read fires it even where the sidecar declares none, which tells "no tables" from "not read yet". A change is any change to the ids, the labels or their order, a channel's shown name in a label included. A read that fails, such as a sidecar part-way through an edit, empties the list where the view stops showing the tables, and fires it then |
| `tickwave-item` | an item is selected, by a click, a list or `selectedItem`, or the selection cleared: the `selectedItem`. The view fires the event once more with the same citation when it finds the selected item's end. A cut leaves the end null and fires no second event. A handler that acts only on a new selection can compare citations. Null where `selectedItem` was set to a citation the decode can't find, even where it was already null |
| `tickwave-decode` | the view's decode binds, `decoders` changes, or every pass has finished: the `decoders` |
| `tickwave-recipe` | the reader adds, changes or removes a decoder in the decoder dialog, or switches its settings from the view's ⋯ or a reference's line (`<tickwave-ref>`, below): `{recipe}`, the view's `recipe` as it stands. Not where the change was refused |
| `tickwave-shape` | the reader moves, trims or reorders a channel, or moves, holds or stretches a group: `{shape, aligns, clocks, channels, change, channel}`: the whole `shape`, `aligns` and `clocks`, the rows' names in order, what changed (`"move"`, `"trim"`, `"order"` or `"align"`), and the channel's name, null where every channel was trimmed to A and B, or `group` and its name for `"align"` |
| `tickwave-ready` | the view has first drawn: `{height}` |
| `tickwave-summary` | the view has the footer, and any stored view the facts wait on, and has compared the page's title and facts with it: the `summary`. Again if the page slots other text |
| `tickwave-error` | something failed: `{message, error}`. The view also shows it, and logs it to the console |

#### An inset's

An inset has `settled()`, `persistence`, `persistences` and the events `tickwave-persistence`,
`tickwave-persistences` and `tickwave-error`, which work as a view's do. Its `tickwave-ready` gives
`{annotation, height}`, for a page that lays itself out around the inset's final height. `window` is
the span shown, `{start, end}`, and `zoomed` the span the reader has zoomed to, or null while the whole
of it shows. `sweeping` says whether the sweep is playing.

#### What `tickwave.js` exports

| Function | Does |
|---|---|
| `registerFile(file, sidecar)` | makes a local `File` a `src`. The sidecar's `.toml` and `.jsonl` files can come with it |
| `loadDecoders(module)` | loads the decoders of a WASM module, a `Blob` or its bytes, for every recording the page decodes until it closes: a sidecar's tables may name them, and Add decoder… offers them. Resolves to their names, once each recording shown has them. One of a name loaded before takes its place. Where it's a `File`, a decoder's form says its name. Rejects with why the module gives none |
| `registerLoader(loader)` | reads recordings at the URLs `loader.accepts`, asked before the loaders registered earlier |
| `recordingInfo(src)` | what a recording holds, from its footer: title, length, channels, size, content id |
| `previewMerge(inputs, notes)` | several recordings on one time axis, as `tickwave merge` would put them: `inputs` is `[{src, stem}]`, each with its file's name without the extension. Resolves to `{src, merged}`: a `src` a view draws, and the preview, whose `mergedInfo` gives each channel's name (a later recording's clashing name takes its stem, as `stem/name`), `origin(channel)` the recording it comes from, and `ratios` the merged ticks in one of each recording's, as `{num, den}`. The preview ticks at the least common multiple of the recordings' rates, or at the fastest of them where the multiple has a term past 2^53, as `tickwave merge` does. Every recording starts at tick 0; a view moves them with `aligns`, and stretches them with `clocks`. `notes`, if given, is a promise of the notes that come along, `{src, loose}`, or of null: a recording that bundles them, on the merge's channels, and for each input the ids of those on no channel, which move with their recording. The preview draws before they're there |
| `resolveSidecar(src, text, annotations)` | the annotations of a sidecar whose hand-written file is `text`, checked against the recording as `tickwave annotations check` checks them. Its includes are read beside `annotations`, the sidecar's address; when that is null, from the files registered with the recording, else from the files the recording bundles. An include none of them holds is a problem. Rejects with every problem, one a line |
| `readSidecar(src, text, annotations)` | as `resolveSidecar`, resolving to `{annotations, roles, view}`: the annotations, the roles the sidecar declares in their order, and its stored view, in ticks, or null |
| `bundledSidecar(src)` | the hand-written file of the sidecar the recording bundles, `{name, text}`, or null where it bundles none: what a page that edits the recording's sidecar starts from. Handed back with no address, to `readSidecar` or `annotationsText`, its includes are read from the same bundle |
| `configure({firstRead, maxDecodedBytes, cacheBytes})` | the size of the first read, from a recording's end, 32 KiB by default; the most the decoder takes from one block, overview block or strip, 64 MiB, past which it refuses the recording; and how much the page's recordings keep between them of what they decoded and read, 192 MiB |

## Inside the elements

[The elements](#the-elements) is for somebody writing a page, and
[The viewer](../site/docs/viewer.md) for the reader of one. Neither has to know what's here: how the
elements do it, for a change to the elements themselves. The site doesn't publish this part.

### Starting up

`tickwave.js` reads recordings through a decoder in a worker, and protocol decoding has a worker of
its own. Each starts from beside `tickwave.js` when a page first needs it. If the files are on another
site than the page, the worker starts from a small script the page makes, which imports the real one
from there. That's why a page opened from disk can load them from a site, and why a
Content-Security-Policy then has to allow `blob:` in `worker-src`. DECODING.md, "In the browser", says
how the decoding worker reads a recording.

A page's policy only covers a worker that starts from that small script. One on the files' own site
runs under the policy sent with `tickwave-worker.js` or `tickwave-decode-worker.js`, if there is one,
so `'wasm-unsafe-eval'` has to be in that. `'unsafe-inline'` in `style-src` is for the styles in the
elements' shadow roots.

The loader also puts `tickwave.css`'s rules (below) first in the page's head, so a closed view and
a chart hold their room before they're defined. The rules have no specificity and come before the
page's own, so any rule of the page's wins, even one with no specificity. They arrive when the
loader runs, once the page is parsed, but a page that links `tickwave.css` in its head has them
from its first frame.

`tickwave.css` lays out a view that isn't defined yet the way the view lays out its summary: from
the two spans, with an empty cell where the button goes, and, on a view with `download`, where the
download links go too. Its rules carry no specificity either, so any rule of the page's wins, and
that's why the page should leave the view's `display` alone.

A recording on another site is asked for whole, and the read stops once the answer gives the file's
size. A recording larger than the first read, 32 KiB by default, then takes one more request to open.
One published again as it was stays readable, and so does one with copies on several servers, each
with an `ETag` and a date of its own.

### What an attribute does with what it's given

- `channels` left out, and with no stored view, shows every channel. The view goes as far as the
  furthest of those it shows.
- `window` that's none of the things it takes changes nothing, and the view's notice says so, as it
  says that a window starts past the recording's end.
- `values="fit"` has each analog row's scale follow the window as it moves and data as it arrives. The
  scales take no wheel, pinch, drag, double click or key, and aren't Tab stops. A drag on a trace moves
  along the capture only, and the button for the whole capture fits time only. Removed, each scale keeps
  the range it shows.
- `wheel="zoom"` zooms the values over an analog channel's scale, and over the other names at the left
  it still scrolls the page. Any other value of `values` or `wheel` is as if it weren't there.
- `persistence` removed gives the timeline back as it was.
- `shaping` left out keeps no room for grips or bars.
- `pad` that's neither a share nor a time leaves the default, and the inset's notice says so. With
  `persistence` there's none.
- `scale` with `persistence` gives the window the inset shows first: as much time as the plot's width
  holds at that scale, centred on the anchor, or slid along to lie inside the table's `around` where
  centring would cross it. Where `around` is shorter than that, the inset shows all of `around`, at the
  scale it fits.

The CSS variables are read as follows:

- `--tickwave-line-weight` is a number with or without `px`, and 1.5 where it isn't a positive one. A
  role's weight adds to it. Rules, axes and markers stay a pixel wide.
- `--tickwave-role-<name>-dash` has to add up to at least 1.
- The overlaid traces' dashes scale with the line's width.
- `--tickwave-toolbar-top` is for a view whose rows go with the page. In one whose rows scroll in
  it, the time axis stands over them, and it all goes with the page. Past the plot's foot the axis
  goes with the plot, so it hides none of the rows. With `shaping` the strip is over the axis, and
  they go together. The strip and the axis under it have the viewer's background, which
  `::part(viewer)` sets, and a hairline in `--hair` under them, which takes no height and shows only
  while rows can pass under it. With the names over their rows, the corner's line over the strip
  goes with the page.

Each field of a role's look comes from the page's property where it sets one, then from the role's
declaration. A colour neither gives comes from the role's place in the order of declarations: the
first that declares none has the trace's colour, the rest ink. A dash neither gives is a solid line. A role's
value that doesn't read, such as a weight of 5, is left to the declaration. A declared colour takes
the face's: the day colour while the page is lighter than its ink, and the night colour while it's
darker.

The elements follow a change of face as it happens: a `data-face`, a class or a style on `<html>`
that changes the tokens, or the system's preference. A change there that leaves the tokens alone,
such as a header marking the page scrolled, redraws nothing. The elements take a new face in the
frame after it changes. A view's and an inset's parts and text follow the page's CSS, and their
canvas redraws in that frame, while a chart's colours follow the page's CSS without a redraw.

### A closed view

A whole recording. Closed, it shows the recording's title and, under it, the recording's length to
three significant figures, its channels and its size, with an Open button beside them. A view of
some of the channels names those out of the recording's, as "2 of 3 channels: TCKC, TMSC", and gives
the length they span. Once it scrolls into view, it fetches the recording's footer and, where the
page names no channels, the stored view a sidecar or a bundle may give, and nothing else. Open, all
of that stays, and the button reads Close. Below it come the time axis, the annotations and the rows
(The rows, below), which rise into place as the first of them is drawn. The button keeps the focus,
and names its recording to a screen reader.

A page can write the title and the facts itself, as spans with `slot="title"` and `slot="facts"`
(The title and the facts, above), and the view shows the page's text in place of its own. Once the footer is in, it
compares the two, taking any run of spaces as one, and warns in the console of each that differs. The
facts can name a simulator's wires as they show or by their whole paths.
Where the page names no channels and the recording has a sidecar, named or bundled, the facts count
the channels its stored view names. So the view reads that first, and only then fills in its own
facts, compares, and sends its summary. A sidecar that doesn't read leaves the facts on every
channel. The view shows the first 1,000 characters of a longer title. `summary` gives it whole.
`summary` and the `tickwave-summary` event say that the view has compared, so a page's check can
tell a match from a view whose footer never came.

### A view in a page

A view in a page is for reading. The rest of this part describes the view the Open page has, with
all its tools, and a view with `shaping` is the same. One in a page has these of them:

- **Beside its name**, Open in tickwave, whether the view is open or not. The link takes the recording
  and its sidecar to the Open page, with the span on screen, the cursors, the item or the note
  selected and the persistence view shown, as they are when it's pressed or takes the focus. From a
  view nobody has opened, it takes the page's `window` and `persistence`. It isn't there for a file of
  the reader's own, nor for an address the Open page can't read.
- **At the time axis's left**, back, forward and the whole recording, and how many errors its
  decoders found, which goes to the first of them. In a view under 640 px wide they're a line over
  the axis, which comes with the first of them that has anywhere to go. If that's as the window
  moves, the page scrolls by its height, so the rows stay where they are.
- **The rows**, whole, and no strip over them. A decoder's name is text. The annotations take one
  line or two, as many as overlap anywhere in the recording, and no room where none is on a channel
  shown.
- **Cursors A and B**, with the time between them and the ×.
- **The card** of the item or the note selected, with its cells, its figures and its text, and a ×
  to put it away. The rows stay where they are as it comes and goes. Where the window doesn't hold the
  rows and the card, as on a phone, the row that was cited or pressed stands over the card, which lies
  over the rows under that one, with half the window at most. Scroll on, and the rest of the card
  comes at the view's end.

It has no foot, lists, find, ⋯ or form, and no key for them. None of those is made and hidden, and
nothing is counted or decoded for them.

### How a view starts

A sidecar's stored view applies once its sidecar is in: the view opens on the recording's footer,
then shows the stored channels and span. A bundled recording opened with no `annotations`,
`channels` or `window` reads its bundle first, and draws its first frame in the stored view, so a
downloaded file looks the way its page showed it.

### The Download list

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

Nothing is fetched until a link is clicked, with one exception: the list reads the hand-written
file for the files it includes when it first opens, unless the view has read the sidecar already.
If that file doesn't read, the list offers it alone and says why. A browser only takes a link's
file name for a file on the page's own site, so one on another site downloads under the name its
server gives it, or opens in the tab. A local file the page registered downloads under its own
name, and lists the sidecar files it was registered with, under theirs. A merge preview, which no
file holds, has no links.

### Moving and zooming

The reader zooms with Ctrl or Cmd and the wheel, a trackpad pinch, or two fingers. Once they've
pressed in the plot, the plain wheel zooms too, until the pointer leaves it. Before that it scrolls
the page, so a view doesn't trap a reader scrolling past it, and the view says how to zoom. Shift
with the wheel, a sideways swipe, a drag or the left and right arrow keys move along the capture, an
arrow by an eighth of the span shown, or half of it with Shift. With the view focused, the up and
down arrows, or plus and minus, zoom in and out. Home shows the whole capture, or all of the
channels the view shows, with each analog channel's whole range, and so does the last of the buttons
beside the strip. Escape clears the cursors, and so does the × beside their flags. `?`, or Keys in
the ⋯ menu, lists every key. Where the keyboard brings the focus to the plot, the plot shows these
keys over itself for a few seconds, or until a key is pressed there, and its accessible name gives
them too.

A finger that rests on the rows for a quarter of a second reads them where it is, as the pointer does,
and goes on reading wherever it moves until it lifts: the view neither pans nor scrolls. One that hasn't
moved after half a second opens the menu a right click does, over what it read. One that moves sooner
moves the view along, or scrolls.

A zoom step, and an arrow key's move, eases into place over about 150 ms, and the rows read for
where it goes at once. The decoded tracks, and the decode's paint on the wire, ask for where it goes
at once too, and outside that window they keep what they drew until the view is there. A key
pressed during an ease goes on from where the last one was going, and the view eases there from
where it's drawn, so a held arrow key glides. A reader who prefers reduced motion sees each step
jump there. So does any reader while the view's last three draws each took longer than a frame at
60 Hz, and an ease under way then ends. A drag, a swipe and the wheel move the view at once, and so
do Home, Fit and stepping to an annotation. A window the page sets ends an ease there, unless it's
the window the ease is going to.

None of the elements answers a key held with Alt, Ctrl or Cmd, because those are the browser's, such as
Alt with an arrow to go back or forward.

### The rows

Each channel has a row, and so does each decoder the recording comes with. A decoder's row stands
where the first of its wires would, and takes its wires in: it shows what the decoder reads there,
with the wires' names after its own. The chevron before its name opens it on its wires, its other
rows and its bits, and shuts it again. Decoders that share a wire, or read one another's items, are
a tree under one set of wires, joined by lines at the left. In a page, a decoder's wires always have
rows, and the chevron opens the rest.

The names column is 232 px wide where the view has 860 px or more, and 176 px down to 640. Under
that, each name stands on a line of its own over its row. A name that doesn't fit is cut, and shows
whole on hover. The path of a simulator's wire, as `top.i2c.scl`, is cut at its start. The same goes
for the channel chosen in a form.

A dump from a simulator names each channel by its path, and a view leaves out the scopes that all of
the recording's channels share: `testbench.board.i2c.scl` shows as `i2c.scl`, or as `scl` where every
channel is in `testbench.board.i2c`. That turns on the recording, so hiding or moving rows changes no
name, and no two channels come to show alike. Where one channel isn't named by a path, as `3.3V`, all of
them show whole. The whole name is in the name's title and in the channel's sheet, and it's what a
screen reader says and what is copied. Attributes, properties and the sidecar take the whole name
alone. `tickwave render` draws it whole too.

At the column's right, each row reads at the pointer, or where the selected item starts while the
pointer is elsewhere: a channel its level or its value, or the greatest and the least where one pixel
covers several samples, and a decoder's row the item there in words. A row that can't say one, such
as one with several edges in the pixel, says nothing. An overlaid row leaves it to the label.

A decoder's row marks what went wrong with what it shows, whose own rows are shut away at first. The
item has the fault colour along its foot, and its words say the error with its own, as "Write 0x48,
0 bytes: No answer from 0x48", or the error's alone where both don't fit. The names column says the
error first too. An error with no item at its time is drawn in the row itself. Where the row only
counts its items, it has a mark at its foot at each error the strip shows.

The dots before a name move its row among the others, a decoder with its wires and all that stands on
it. Drag them, or focus them and press the up and down arrows. Where a finger points there are none, and
the sheet a name opens has Move up and Move down. Escape puts back what is being
dragged. Channels grouped in a merge move among their group's. The order lasts until the page gives
other `channels`, and an open or shut decoder keeps its place.

A channel's name opens what the row has: the whole of the channel drawn small, with its least and
greatest value or its edges, and entries to fit its values to the window, move it, keep it at the top
and hide it. A right click on the name or the row has those entries too. `+ Row` brings back
what's hidden. Hiding changes neither `channels` nor the recording. While the view shapes, the name is
the page's (`shaping`).

A right click on a decoder's name, or on its row where no item is, has a menu of its own: its dialog,
its wires and rows, its list, where its row stands, hiding it, and taking it off with what reads it. So
have a long press and the menu key, for a channel too. A hidden decoder goes on decoding, and no row but
its own goes: its wires keep theirs, or get them back where they were folded away under it. Its items
stay in the lists and in Find, and one the reader selects there leaves it hidden. One that the page asks
for, by `show()`, `reveal()` or `selectedItem`, gives it its row again. A sidecar's `[view]` can open a
recording with decoders hidden, by `hidden_decoders`.

The time axis and the annotations stay in sight while the rows scroll, in the view or with the page.
So do the rows kept at the top, which stand first. Where they'd take more than 60 % of the height the
rows scroll in, they scroll with the others.

Where a page cites a decoded item (`reveal()`, `show()`, or `window` with the item's citation or an
alias of it), a view in a page shows the wires that item's decoder reads, the item's row and its
bits, and one line for the rest, such as "5 more", which opens it all. Fewer shuts it again.

### An analog row's scale

An analog row's scale stands at its edge, the greatest value over the least, and holds still while
the view moves. Press it to fit it to the values in view, and press it again to go back. Ctrl or Cmd
with the wheel over it, or two fingers, zoom its values about the pointer, a drag moves them, and a
double click fits them. In a view under 640 px wide, the scale is figures at the end of the name's line,
such as "2.4 to 3.4 V", and takes only the press. Two fingers one over the other on the row's trace
zoom and move its values too. A scale takes the focus, and then up and down move it, plus and minus zoom
it, Enter does what a press does, and Home shows its whole range. Once a row's values are zoomed in,
a drag over its traces with a mouse or a pen moves them too, as well as along the capture. With
`values="fit"`, a scale takes none of these.

An analog row's whole range is the least and greatest value in its channel's coarsest overview,
which are those of all its samples, so the row reads that overview first. The plot draws nothing
until every analog row's overview has landed, come back empty or failed, so that each scale is in
place from the first frame. When the channels shown change,
it keeps its last frame until the new rows' overviews are in. A channel with no overview, as in a
merge preview whose recording's ticks don't fall on whole merged ticks, shows its name alone, with
no scale, until the view has read all of it, and then its scale too.

An inset has its scale in its names column, which keeps room for the widest label an analog channel's
unit can take, such as "−888.888 MV". There, a channel's name that the column can't hold squeezes to
fit it, to no less than 55 % of its width. Past that it's cut with an ellipsis, and left off where
fewer than six characters would show. A name of six characters or fewer, which no cut can shorten,
squeezes to 45 % of its width before it's left off.

A scale's labels never carry a digit finer than its channel's resolution: one code step of an `int`
channel, or the step of a derived channel of two `int` channels (FORMAT.md, "Derived channels").
At the channel's whole range they sit at its two ends, its least and greatest values rounded out
to steps no finer than that, so a channel that holds 100 mV all through at a 1 mV step reads
100 mV to 101 mV. Zoomed or fitted, they sit at round values inside the range, on a step no finer
than the channel's: two, one where only one such value falls inside, and none where none does. A
float channel has no step, and its labels follow its range alone.

### Channels in one row

Where the recording's sidecar overlays channels (ANNOTATIONS.md, "Overlays"), the view draws each
overlay in one row, at the place of the earliest of its channels the view shows, and
`<tickwave-inset>` draws the same rows. `channels` chooses among them as among any channels: one
it leaves out leaves the row, and an overlay with one channel left draws it in a row of its own.
No attribute declares an overlay. The sidecar does, so a recording downloaded with its sidecar
bundled shows the same rows wherever it's opened. On the Open page a reader joins rows and takes
them apart, which goes into the sidecar's file. Each channel has a line in the
names column with its trace's line and its name, under the row's label where the sidecar gives one. An
inset, and a view too narrow for a names column, has a key in place of these. A swatch is at least one whole
period of the trace's dash. The traces draw in the overlay's order, each over the ones
before it. A trace takes the page's `--series-<name>` where the sidecar names its series, else the
sidecar's `traces[].colour`, else one by its place in the list: the first the colour its channel
would draw in a row of its own, and the rest `--ink-2`. Its dash is the sidecar's, else solid in
the first place and `--dash-overlay-2` to `--dash-overlay-4` in the second to fourth (Styling,
above). Traces on one scale share one set of labels. On scales of their own, the first trace's labels
stand in the names column, and those of the second at the row's right after its swatch. In a row of three or
more, a press on a name puts that trace's there instead. An inset stacks every trace's two ends beside its
swatch. The row is never shorter than its names column needs.

Over an overlaid row, the label reads every trace, each on a line of its own after its key, and
marks the point read on each in ink. Its scale takes the gestures above: traces on one scale move
as one, and scales of their own move together, each trace by the same share of its own range. A
double click or Enter fits each trace, Home shows each one's whole range, and with `values="fit"`
each trace follows its own values. A range or a height the reader sets stays when the page shows
another set of the overlay's channels.

### Reading at the pointer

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

A channel's row has a handle on its lower edge, at the left, that sets the row's height. Drag it, or
focus it and press the up and down arrows (Shift for bigger steps). Home and End give the row its
least and greatest height, and Enter or a double click its default. The view grows and shrinks with
its rows, up to its limit (Its size, above), and another recording starts every row at its default
height. Where a finger points, Taller and Shorter in the sheet its name opens do that instead.

Give the view a height, or a box that gives it one, and the rows share what they leave of it: a
digital row up to 84 px and an analog one up to 320. They share it as they are with every decoder
shut, so opening one moves none of the rows over it, and rows that need more than the height scroll.
A row whose height the reader has set stays as it is, and as they set it, so do the rows over it. A
click or a drag under the rows does what it does on them.

A view with `shaping` can give a digital channel a second row, by a right click on its own or from its
sheet: a dot for each pulse, where it begins across and how long it lasts up, as [`tickwave render
--lengths`](../site/docs/render.md#how-long-the-pulses-last) draws it. High pulses are in the trace's
colour, low ones in `--ink-2`, and those unlike the channel's others in `--attention-fill`. The label at a
dot reads its pulse, and a press on it sets the cursors on the pulse's two ends. The row is 76 px high, or
what its handle sets, and its `::part(row-out)` takes it away. The first dots wait until all of the channel
has been read. A view of several recordings that aren't merged into one yet offers no such row.

### The strip

Over the time axis, on the plot's edges, a strip shows the whole recording, however far in the view
is. It has a column for every 2 pixels, taller the more edges the digital channels shown have in it,
and the first analog channel shown as a line above them. A digital channel's columns come from what
its row reads for the whole recording: its edges, or its overview where that is as fine as a column.
A view that opens zoomed in reads those too, once its rows have theirs. An inset, a reference and a
chart have no strip.

What the view shows is a raised piece of the strip, at least 10 pixels wide, with a curve from each
of its ends to that end of the plot. Drag the piece to move along the capture, or an end of it to
change where the view starts or ends. A press beside it brings the view there, and goes on as a
drag. The wheel over the strip does what it does over the plot, about the time under the pointer:
without `wheel="zoom"`, it scrolls the page until the reader has pressed in the view. A finger takes
the piece and its ends too, and one that starts beside it and moves up or down scrolls the page.

The strip is one Tab stop, a slider to a screen reader, whose value reads "259.900 ms to 260.700 ms
of 1.250 s". With the focus on it, the left and right arrows move by a tenth of what's shown, or by
all of it with Shift. Home and End go to the start and the end of the recording, and plus and minus
zoom.

It marks the cursors with dashed lines, and the item selected in a decoder's row with a bar along its
top. Along its foot is every error of the capture, a mark each, or one for all those within a pixel.
The view looks for them once the window's decoded, and the foot is hatched where it hasn't yet. With
a decode record it reads only the blocks around them. It keeps the first 10,000, and past those the
foot stays hatched.

In the corner at the strip's left are three buttons: back to the window before, forward again, and
the whole capture. The ⋯ after them has what else the view does: a picture of the window, the hidden
channels, the decoders' settings and the keys. In a view under 640 pixels wide the corner is a line
over the strip, and has no forward. Back goes to where the view last rested for half a second or so,
and Backspace does the same with the view focused, as Shift+Backspace goes forward. They move the
window only, not the cursors, the item selected or the rows. In a persistence view (below), the
strip still has the whole recording, and its window is the part the view looks at. On the Open page you
can drag it. Anywhere else it takes no press.

### Cursors, and what's from A to B

A click places cursor A, and the next click cursor B. A tap does the same, and until B is placed,
the plot says after a tap that the next one places B. With the view focused, Enter places them at
the middle of the view. On a view with decoded tracks, Enter selects the decoded item under cursor A
instead, the highest track's first, placing A at the middle first where there's none, and N and P
go on from that item. Where a track counts its items there, Enter zooms in on them
first, as a click on the column does. Shift+Enter places cursor B at the middle of the view, or A
where none is placed, on any view. A click's cursor snaps to an edge within 6 pixels on the row
clicked. A click on the annotation lane, between its notes, places a cursor too, on no row's edges.

A drag along the time axis that doesn't start on a cursor's flag, or a Shift-drag anywhere on the
plot, sets both: A where it began and B under the pointer, each on an edge as a click's. Escape, a
second finger, or coming back to where the drag began puts back what was there. A plain drag on the
plot moves along the capture, and a Shift-press that moves less than a drag's few pixels is a click.
As the pointer comes onto the axis, the plot says what a drag there does, until the reader has made
one on the page. A plain drag that can't move, with the whole capture shown, says what Shift does. On
a touch screen, two taps place A and B.

Each cursor has a flag over the time axis, with its letter and its time. With both placed, the flags
stand outside what's between them, which is washed. A cursor out of the view leaves its flag at that
edge, with an arrow, and a press on it brings the cursor into view.

Between the flags (`::part(cursor-tools)`), or beside them where they're too close, is the time from
A to B, and what can be done with it, each a `::part(cursor-tool)`. Where the names don't fit, their
marks stand alone, and in less room than those take, a ⋯ has them.

- **Measure**, or M in the view, lists what each channel does from A to B (below).
- **Every pair**, or E, lists every pair of edges like A and B's (below). A view that shows no digital
  channel hasn't got it.
- **The scissors** save A to B as a recording of its own, with `download` (below). While a capture is
  shaped they keep only A to B of every channel instead (Shaping a recording, below).
- **The ×** takes A and B away.

Measure, Every pair and a capture's scissors stay pressed while what they opened or did stands, and
undo it when pressed again. A right click between the cursors, on the axis or on a row's empty part,
has a menu headed by the stretch: zoom to it, write a note over it where the page takes notes, copy a
`<tickwave-view>` for a page that opens on it, with the channels shown, and what the scissors do.

A drag that starts within 4 pixels of a cursor's rule, or on its flag, moves the cursor. It snaps as
a click does, to the edges of the row the pointer is on, and on the axis band and over it to those
of any row. Escape puts it back. A finger takes only the flag, as it pans over the rows.
`tickwave-cursor` fires as the cursor goes.

With the view focused, `.` and `,` take cursor A to the next edge and the one before, and `>` and `<`
cursor B. They go along the digital channel a cursor was last placed or dragged on, or the first one
shown, and with the focus on a row's lower edge, along that row. The plot names the channel as it
changes. A step starts from the cursor, or from A where B isn't placed, and from the middle of the
view where that isn't in it. The view pans to an edge outside it. The search reads the overview
first, so a long quiet stretch downloads little.

A cursor's time on its flag is a field (`::part(cursor-time)`) and a Tab stop, and a press on the
flag goes to it. Enter takes a time such as `12.4 ms`, a number alone in the unit the time had, or
`1234 ticks`, moves the cursor there and pans to it. What isn't a time, or lies outside the capture,
moves nothing: the field keeps it, with `aria-invalid`, and the flag says why. Escape puts the
cursor's time back.

While there's a cursor and no B, Measure and the × stand beside its flag, by themselves.

#### A to B as a recording

The scissors on a recording open a form over the view (`::part(trim-dialog)`): the name, first the
recording's with `-part`, how long A to B is and, for one at an address, how much is read first. Save
writes the file [`tickwave trim`](../site/docs/converter.md#cutting-a-part-out-of-a-recording) writes,
in the converter's worker, and hands it over as a download. In it are the notes and decoders as the
view has them, with what the page put in `annotationsText` or `recipe` and never saved. A note being
written isn't, and the form says so before.

Then the form says how many notes came along and how many lie outside. A file the sidecar includes
that can't be read is left out, and the form names it. Cancel stops the read or the write and leaves
the form as it was, and Escape closes the form too. The recording open stays, and so do the cursors.

A view being shaped, and one whose recording a page's own loader reads, have no file to cut. In the
stretch's menu the entry of the second is grey, with why.

#### What each channel does

Measure lists what each channel does from A to B in the shelf (`::part(measure)`): the analog
channels, then the digital ones, those folded away under a decoder too. Over them stand how long A
to B is and the rate that is. Each channel of an overlaid row has a row of its own. At a row's end
is its trace from A to B and a little on either side, over the same time in every row. Its figures
follow a cursor as it's dragged, and are read out only once it's let go. No row and no figure moves
as they come: a column is as wide as its widest figure over the whole recording, or where that
leaves the traces no room, over as many digits as A to B has. The cross in the list's head shuts it,
and the cursors stay.

An analog channel has its value at each cursor, which is the sample whose time holds the cursor, to
the digit one code step carries. Where samples were lost or the instrument paused there is none, and
the list shows a dash. How far B's value is from A's, to the coarser of the two readings' last
digits, is on hover. Then come the least, the greatest and the mean between the cursors, with how
many samples there are on the mean's hover, and for a channel in A its charge, or in W its energy.
Where the recording gives the channel no unit, "no unit" stands under its name.

The name of an analog channel is a button: under it open how long its rises and falls take between
two levels, 10 % and 90 % of its range from A to B until the reader types others, in percent or in
the channel's unit. Enter sets a level, Escape puts the old one back, and one that can't be read says
so beside its field. There are the rises and the falls, a row each: how many, and the shortest, the
median and the longest, timed and counted as `tickwave measure --between` does. Over them is how many
turned back before the other level, and how many aren't timed, being under way at A or B or with lost
samples in them: which of the two, and how many of each, is on hover. A press on a time goes to that
slope. Nothing is read for them until the name is pressed, and then every sample from A to B, at most
4,000,000 over all the rows open. A channel worked out from others has no samples of its own, so its
name is no button.

A digital channel has its edges from A to B, its rises, the shortest, median and longest of its
periods, and the running clock, with how many periods that's of on hover. A period that ends on the
later cursor counts. A press on "rises" counts the falls and the periods from fall to fall, and
another counts from rise to rise again. A channel with no edge says "stays high" or "stays low", and
one with fewer than two rises says so. "1 gap in span" under a name says that the instrument lost
edges in there.

A press on a least or a greatest value goes to the first sample that has it, and one on the shortest
or the longest period to the first period that long, and lights it on the plot. The channel's row
scrolls into sight over the shelf, or its decoder's where it's folded away under one. Pressed again,
the figure gives back the window and the rows there were, unless the reader has moved them since.

With one cursor, the list is what each channel reads at it: an analog channel's value, and the pulse
a digital channel is in, with the figures the pointer gives.

Copy takes the list as text, its columns tab-separated: first the cursors' times, how long A to B is
and its rate, then a table of the analog channels of each unit, with one of their rises and falls where
those are open, and one of the digital ones. The units are in the heads, so a cell holds a number
alone, and what's said in words is in the last column. Download saves the same as `a-to-b.tsv`, or
`at-a.tsv` at one cursor.

The running clock is the mean of the periods inside Tukey's fences, as the sidecar's measures
define it, so it keeps a clock's jitter and quantisation, and drops pauses. The figures come from a
count of each distinct period, so their memory grows with how many different periods the stretch
holds, not with how many periods it holds. Past 2,097,152 distinct periods, far more than a clock's,
the count, shortest and longest stay exact. But the median is null (the list shows a dash in its
place), and the running clock is the mean of every period, the pauses included, and says so on
hover. `tickwave-select`'s `periods` carries the same figures, always from rise to rise. Its `min`,
`median`, `max` and `span` are in the recording's ticks, and need not be whole: a period is a whole
number of its source's ticks, and in a merged or stretched recording one of those may not last a
whole number of the recording's. Its `rate` and `period` are null where the periods take no time, as
between two edges at one tick of the source.

A sample counts for as long as it lasts between the cursors, and time the recording lost or the
instrument paused counts in neither the mean nor the charge. A channel stored as whole numbers,
or a product of two, keeps sums in its overview, so a stretch of any length takes few reads. Any
other, which is what most captures convert to, takes every sample of the stretch, so these figures
wait until a cursor that's being dragged is let go. The view reads at most 4,000,000 samples for a
stretch, shared evenly between the analog channels shown. Past that the row says how many to select
at most, and nothing is fetched for it. In a preview of a merge, each end of the stretch is taken to
the tick of the channel's own recording.

#### The time between two wires

The last entry at the foot, "time between two wires", lists every pair of two kinds of edge in the
recording, whatever the window and the cursors are. A sentence over the list says which edges, as
"From REQ ↑ rises to the next ACK ↑ rises", and is where they're chosen. The same channel twice is a
clock's periods or a pulse's widths. The list first opens on the rises of the channel under the
pointer or pressed last, or else of the first one shown that has two, each to the next, and after
that as the reader left it. A recording with no digital channel hasn't got the entry.

Every pair, beside the flags, opens it on the digital edge each cursor is on, of the channel the
cursor was put on or else of the first shown with an edge there. A cursor on no edge stands for the
rises of the channel it was put on. Pressed again, the list has what it was asked before, or shuts
where it wasn't open. The cursors stay where they are.

The rule for a pair is in `crates/view/src/pairs.rs`, which the native viewer reads them with too.
The worker reads a stretch of the recording at a time, and the list, the bars and the figures grow as
it does. Stop beside the meter, or Escape, ends that with what's been read so far, and Read on takes
it up again. While a capture is shaped, the pairs are those of the shaped channels. The preview of a
merge says to save it first.

**The spread** (`::part(spread)`) draws the pairs by how long they last: a bar for each stretch of
times, on a scale that's as long for each doubling. A bar is as tall as it has pairs, except that one
pair still has a bar that shows beside thousands. A press on a bar goes to its first pair. The bar of
the pair selected is lit. Past 2,097,152 different times there are no bars and no median.

**The limit** is a line over the bars, which waits at their right end. It's dragged, or typed on the
line (`::part(limit)`), with a number alone in the unit shown there, or moved by the up and down
arrow keys, and goes when it's dragged off the end or emptied. The pairs over it are in the fault
look, in the bars, the list and the card, and one exactly at it isn't over it. "3 over 10 µs" beside
the line has the list hold those alone. The limit isn't kept in the recording.

**The shortest, the median and the longest** go to the first pair that long, on the plot and in the
list, and give back the window and the list's place when pressed again. Under them stand the edges
in no pair, those whose partner may lie where nothing was recorded, and, with a rise or a fall
chosen for an end, how many pairs there are with both, where that's more. Each is a press away, and
another press undoes it.

**A row** has when its pair starts, how long it lasts and a small trace with both wires, over a
stretch that's the same for all the rows. The pairs are in order of time or by length, or by the
charge or other total over each where that stands beside them (A list, below). The list holds the first
10,000, the 1,000 longest or shortest, or the 10,000 with the most or the least, and its head says so.
What stands there of all together is of every pair, listed or not. A pair pressed is
selected as an item is, with a card that has its first edge, how long it lasts and its second edge.
Copy and Download (`pairs.tsv`) take the pairs listed, tab-separated, with the units in the heads.

### Decoded tracks

Where the sidecar has `[[decode]]` tables (ANNOTATIONS.md, "Decoding"), the view decodes the
recording in a worker of its own (Starting up, above), and draws a track for each analysis among the
rows (The rows, above). Shut, a track is the one row its decoder names to stand for it. Open, it has
every row its decoder lays its items out in, each with its name, and under an analysis that reads the
wire also a row of its items' parts, named "bits". Items of a row that overlap share its height, and
one that overlaps none takes all of it. An item keeps its lane while it stays in view, and one coming
into view takes the first lane free. Where the window turns from pale to exact, or back, the items
are laid out afresh.

An inset draws its track under its channels instead, as a page lays it out, with the track's name and
its rows' names in its names column. Where that is narrower than the names, a row's name fits the
column, and the track's name fits the room left of its first row's name, as a channel's name fits the
column (above). Where that room can't show six characters of the track's name, the first row's name
gives way, cut or left off. A row with more than one lane, where its items may overlap, has a bracket
down its lanes beside the plot, so a lane under its name reads as part of that row.

Zoomed out, each row shows where its items start the way a crowded channel shows its edges. A
column where any starts is filled to the row's height, shaded by the rate they start at on the
channels' scale, so a steady run reads as one band. A mark along the row's top shows where any of
them is a condition. A bits row shows where the items start whose bits it draws, since a part
lies inside its item. A decoder of several lines at once has a bits row for each. A row of summary kinds, such as SWD's sessions and groups, keeps its boxes at
every zoom beside the other rows' bands, from the decode record or as the pass hands them over,
wherever few enough fall in the window to stand 3 px apart, and they select as any box does.

Zoomed in, each item is a box with the fullest label that fits. In a view, a box too narrow for any
has one beside it, where nothing else begins before the words end. A row that says its text, as a
UART's bytes do, has a box for each line of it instead where its widest item has no room for a W. A
silence of 24 px or more parts a line there too. The pointer and a click still find the item under
them. A bits row shows each part in the colour of the role that drives it, with its value, or with
its bits once every cell of its bits is as wide as a digit's ink and a pixel. A channel on a port
that several drivers take turns on, such as SWD's SWDIO or cJTAG's TMSC, is drawn in the look of the
role that drives each part of its analysis's items, and that channel's row has a key of those roles
after its name. Where the decode only
counts the items on screen, nothing says who drives, and the channel is drawn in neutral grey. Input
that isn't decoded yet is hatched, and lost input is shaded. A track is
shaded the same way from where its decoder broke a rule and was stopped (DECODING.md, "What the host
checks"), and the pointer there says when and why, as the line above the plot does. A condition is
outlined in the attention ink. In a line of text, the box's top and foot are in that ink over the
item. A window decoded ahead of the pass is pale and dashed, and so is its paint on the wire. After
a change of settings, the window on screen decodes that way at once, and is exact once the pass has
passed it. Where the change keeps the decode record's checkpoints (below), it's exact at once. A
window decoded again fills in a lane at a time: each lane
draws its new items once its own decoder has decoded past the window, the wire's first, and a lane
stacked on it keeps what it drew until its own has.

A recording whose bundle has the tables can lay its tracks out from its first frame, when the page
gives neither `annotations` nor `annotationsText`. A bundle that holds a decode record (DECODING.md,
"Checkpoints and windows") does, whatever `channels` and `window` say, and its tracks draw from the
record. One without a record does only where the page gives neither `channels` nor `window`.
Anywhere else, the tracks join the view once the sidecar is read, as for a sidecar the page names,
and the view grows by their rows.

The pointer on a box, or within a few pixels of one too thin to aim at, washes it and shows its
label and its time. A click or a tap selects its item, outlined in ink, and the shelf shows it in
full, and a list that's open shows it among its rows. Zoomed out, the pointer on a column where a
row's items start washes the column under a zoom-in cursor, with a tip that says a click zooms in. A
click or a tap there zooms in on it until the track draws those items as boxes. The wash follows the
window as it moves under a still pointer, and goes where the track draws boxes. A double click on a box
zooms the plot to its item, as Zoom to it does (below).

### The foot and the shelf

A line at an open view's foot says what the recording holds: Find, its errors where a decoder can
find any, each decoder in the order of the sidecar's tables, and its notes. Each has a mark, a count
and a name. A decoder's count is of the items in the row that stands for it, and one whose items are
characters, such as a UART, gives a count only where there are none. The counts come from the decode
record, or from the pass as it goes, and one still going has a line under it that fills. A decoder
that broke a rule and was stopped has a mark for that. Nothing is decoded for the foot alone. Where
there isn't the room, the names go under the counts, and then the line scrolls sideways.

A press on an entry opens its list in a shelf over the foot, and a second press shuts it. The rows
stay where they stood, and a line at their foot says how many are left under the shelf and scrolls
to them. Selecting an item scrolls them only as far as shows its row over the shelf, and shutting
the shelf puts them back. A view with few rows grows for the shelf, and the page scrolls so that the
entry pressed stays under the pointer, but no further than keeps the view's top on screen.

The shelf is as tall as what's in it, up to a bit under half the view, or less where that would
leave the rows under 100 px. Find, A to B and a list still being decoded take all of that at once,
as they grow. Drag its upper edge to give it another height, or use the arrow keys on it, and a
double click gives it back its own. An item or a note selected stands in full at the shelf's right,
or in place of the list in a view under 900 px wide. An inset and a closed view have no foot.

In a view under 640 px wide the shelf is a sheet over the rows' lower half, or over all of the view, with
a bar at its top to drag: up to the whole, down to the half, and off. Under 420 px high and
1000 wide, as the Open page is on a phone on its side, it stands beside the rows.

#### A list

A list opens at what's selected, or else where the window starts, and doesn't move by itself after
that. A press on a row takes the plot there and selects it. Beside each row is a trace of what one
channel did around it. Every row's trace has the same length and the same scale, and the row's own
time is in the same place in each, washed. Before it stands the channel's value as the row's item
starts, under "as it starts". The channel is the first analog one, or else the first the decoder
reads, and a dropdown in the list's head takes another. Only the rows in sight are read.

Beside an analog channel "as it starts" is a dropdown too, with the least, the most and the mean over
each row's own time, and the total: the charge of a channel in A, the energy of one in W, and the
integral of any other. Each is what the list A to B says of the same stretch, and a dash where no sample
counts or where it takes more than 4,000,000. The total has its sum beside the count, and in a view under
640 px wide at the start of the dropdown's line. It's of the rows a group, a limit or the window leaves,
and rows that overlap each count in full. The worker adds it up a turn at a time, after the rows in
sight, and it reads "…" until all are in. What takes over a second has a meter and Stop, as the pairs
do. A list decoded only around the rows in sight has no sum. The figure chosen stays from list to list,
and Copy and Download have it as the last column.

"This window" in the head keeps to the rows that meet the window, follows it as it moves, and says
how many of all those are, as "12 of 239". The strip marks where the open list's rows are along its
top, the selected one taller. Copy copies the rows listed as text: a line naming each column, then a
row a line, its columns tab-separated, with the item's start in milliseconds, its kind, its label,
and "!" where the track marks it. Download saves the same as `wire.tsv`, named after the analysis's
id.

**Errors** come from every decoder at once, grouped by their words, the largest group first. A press
on a group lists that one alone.

Some errors are only how a protocol works, such as the NAK that ends a read. Press the crossed-out
cross at a group's end to say that you expect those, and press it again to take that back. The group
then moves behind the others at once, before the errors are counted again, and its items aren't
errors anywhere: the list leaves them out, the plot and the strip don't mark them, N and P pass them
by, and the foot counts only the rest, with how many are expected on hover. "Expect these" in the
menu of an error does the same. A group is one kind of a decoder's items, or all errors with the
same words, so it takes in those still to be decoded.

A view opens with those that its sidecar's `[view]` table lists as `expected`. What a reader changes
of them, the view keeps for as long as the page is open, and the Open page writes into the sidecar.

**A decoder's list** starts with the items of the row that stands for it. A dropdown takes one of
its other kinds, or all of them, and Set up opens its dialog. A decoder that reads text lists its
lines. A line ends at a newline, shown as `\n` with a carriage return before it left out. Any other
byte that doesn't print shows as an escape: `\r`, `\t` or its hex, as `\x1b`. "As text" shows the
lines as running text, where a byte that isn't text shows as its hex in a box, one in doubt is
underlined, and a press on a character selects its item. MEM-AP's reads give theirs, each read's
bytes in memory order, so a string or a log read from the target reads as it is. So do a UART's
bytes, in the order its line sent them, the data bytes on an I2C bus, those written among those
read, and the words of 8 bits on an SPI bus. A decoder with several texts, such as SPI's MOSI, MISO
and the words that came on several lines, has an entry for each in the dropdown. Copy and Download
give the lines, each its start's time and its text, tab-separated, as `mem.txt`, named after the
analysis's id, and after its kind too where it has several.

A list has every row, however many there are. Where a decoder and those it reads give more than
150,000 items, only the rows around those in sight are decoded, and more as the list is scrolled. A
row that isn't there yet says about when it is, in quiet ink. The scrollbar stands for the whole list,
and Home and End go to its first row and its last. Copy and Download read all of it first, which the
line over the rows counts, and pressed again they stop. Copy takes 64 MB of text at most.

**Notes** are the sidecar's annotations, by time, with a group for each kind.

**Find** looks through all of these at once: every decoder's items, the notes' words and the
channels' names. A time typed, such as `260.3 ms`, is offered as a place to go. Words match in the
order the items stand along a row of the track, and `"text"` in quotes matches its bytes, so `0x1A
0x20` finds a 0x1A with a 0x20 right after it. The rows come in order of time, and new ones never
above those there. The head says how many of each kind there are, and a press on one keeps to it. A
find ends at 10,000 rows. It reads the capture from its start, whatever the window shows. With a
decode record it fetches the blocks it needs, at most 1 MiB at a time, and a pan or a zoom stops
that fetch and goes first. Without one it follows the pass and fetches nothing of its own. Until
something is typed, nothing is fetched or decoded for it.

#### What's selected

What's selected has a card. An item's parts are cells on it, in their order, joined to the item on
the plot by two lines. A cell has the part's value and, under it, its name, with a line along its
top that shows who drives the wire then. It's as wide as its time, but no narrower than its words,
and cells that don't fit scroll sideways. A part with an error has the cross, and says what went
wrong. The pointer on a cell lights its stretch of the plot. A press selects the part, or brings the
stretch into view, and opens a sequence, such as a transaction's bytes, element by element, in a row
that hangs from the cell.

Under the cells are the item's figures, the notes on it with what they measure, the values it
couldn't know and why, the items it names and those that read it. **At the same moment** draws what
else went on: the wires its decoder reads and what they did, each analog channel with its value, and
what every other decoder found there, which a press selects.

At the card's left is the item's heading, with the item it's part of. A press on its time zooms the
plot to it, with a quarter of its length either side so its label shows, and a double click on its
box does the same. The arrows go to the one before and the one after, in the open list if that has
the item and else in its row, whatever their kind. Between them is its place there, as "51 of 239".
Measure puts A and B on the item's ends, and pressed again takes them away. The pin keeps the card
beside the next one, except on a phone, which has no room for two. Shutting the card clears the
selection.

Where the row has no other item in the window, the arrows look past it and select the one they find.
The view jumps, at its width, to the nearest stretch where the row's counts say items start. Within
counts coarser than the view, as a small recording's decode record keeps them, and past where the
pass has come, each window is twice as wide as the last. Where the decode's counts say none lies that
way, the arrow is disabled, and where it finds none, the plot says so and the window goes back. A
drag, a zoom or Escape on the plot meanwhile ends the look, and the window stays where the reader has
it.

A right click, a long press or the menu key opens an item's menu, on its box, on its row in a list or
on its card's heading. It copies the item's value, its citation, all of the card as text, or a
`<tickwave-ref>` that shows the item in a page. A page can't find an item of a decoder you've added
until you save it, so that entry waits for that. Zoom to it is there too.

A change in the decoder dialog keeps the selection, and reads it again once the change has decoded
its analysis over a window that holds it, so the shelf shows the item as the change leaves it, its
new readers among them. Until then, as where the decode only counts the window, it shows the item as
it was.

A note's card has its label, its time, its text, what it measures, its id, kind and channels, and
which program wrote it, where one did. Where the note lasts 0.4 s at most, **At the same moment**
has the wires it names, the analog channels and what each decoder found there. A recording that's
never decoded has none.

#### Writing a note

A view only shows notes, unless the page takes them. The Open page does, with a call that isn't part
of the element's interface: `view[WRITING](writer)`, in `src/elements/writing.ts`. Where there's a
writer, an item's card has Note, a note's has the pencil and the bin, and one that a program wrote
has Note, for the reader's own beside it. The view has the form, and what goes with it on the plot.
The page has the file: it checks a note against the sidecar, puts it in, saves it, and says why
where it can't, which the card shows.

The form stands on the card in place of what it showed. Cursors A and B are the note's ends for as
long as it's written, so whatever moves a cursor moves the note, and the lane at the plot's top
shows it in its first row. A note begins from A to B, or at A alone, or else on the item selected.
With none of these it has no place until the reader puts a cursor on one. Until then it isn't drawn
and can't be added, but it can be written, and a press anywhere on the plot places it, on an item or
another note's label too. Its button on the card always takes the card's item, with the wires its
decoder reads. As it ends, the cursors are again where they were.

Whatever a reader does that would take the card from a note with something in it asks on the card
first: a row, a click on an item, a pair of edges, another note, Escape, or the × beside the flags.
In a note that began with no place, Escape and the × first take its cursors away, and what is written
stays.
Cancel doesn't ask, and N and P do nothing meanwhile. A `selectedItem` the page sets is on the card
once the note is done. Another `src` drops the note, so a page asks before it sets one, as the Open
page does.

### The decoder dialog

The decoders are set in the decoder dialog, which drops down at what opened it, and over the page's
own header. Row, the button under the rows, opens it to add a row. A decoded track's name opens its
analysis's own, and so does Set up in the head of its list. It scrolls inside itself where it's
taller than the screen, and on a narrow screen it stands along the bottom. As it opens, the focus
goes to its first control, and as it closes, back to what opened it. Escape, its ×, a press anywhere
else, or what opened it pressed again closes it.

To add a row, the dialog opens on a list of what can be added, filtered as the reader types: first
what is hidden, each channel and decoder and all of the channels, a pick bringing its row back at once,
then a decoder reading the recording's channels, a decoder that reads an analysis already there, and a
preset, which adds several decoders at once. Those that the recording's channels are named for come
before the others. Beside a preset's name, the list says what it is: "a stack" where one of its
decoders reads another, and otherwise how many it adds side by side, as "2 decoders" for a UART's
two directions. The decode ranks what's typed, as the native renderer's lists rank it, and marks the
letters that matched, and with nothing typed, the decoders picked on the page come first. A decoder
on an analysis is offered while it doesn't read that analysis already, and a preset while not all of
it is there. Under the list are the rows that the page can add, a decoder from a WASM module, and the
sidecar's aliases of items whose analysis the view doesn't decode, with where each stands. Where no
decoder can be added, as in the preview of a merge, the list says why in their place.

Picking one shows its form in the same dialog, as "Add SWD". Each port is a dropdown of the
recording's channels, each named with its edges in all, and beside it a small trace of the one
chosen, over the window. Each setting is one control under its label, as "Turnaround cycles", with
the key a recipe names it by on hover: a flag is a checkbox, a choice a dropdown, and a whole number,
a decimal, a time and each of a list's rows a field, each with its default. What they do is on hover
and under More. A preset's form has a section for each decoder. A form for one decoder has a Name,
which goes in its table as `label`. A form starts each port on the channel of its name. A decoder's
clock (SWCLK, TCK, TCKC, SCL, SCK or clock) that no channel is named for starts on the channel with
clearly the most edges, at least twice any other's. Put it on adds it, and so does Enter in a field,
but it waits for every port that needs a channel. The arrow in the form's head goes back to the list. Over a run of
lines that comes in several counts, such as SPI's data lines, a dropdown chooses how many. The ports
past that aren't shown and give up their channels, and a line under the rest says which of them still
needs one. One added that's there already, the same decoder on the same inputs, is refused, saying
so. A preset adds those of its analyses that aren't there yet, and in a stack they read the ones that
are.

A track's name opens the dialog on its analysis's form. It says what the analysis has decoded, or,
while it has decoded nothing, why, where its channels tell: two ports on the same channel, or a
port's channel with no edges in the recording. Where its decoder stopped, that line says when and
why, cut to one line with the whole on hover. Beside each setting that differs from the recording's
tables, the form gives their value. Under More are the decoder and what it reads, what the analysis
takes from the decode record, in plain words with the worker's on hover, and the sidecar's aliases of
the analysis's items, with where each stands.

A change there is made at once: a port or a choice as it's chosen, and what's typed with Enter or as
the focus leaves the field, or the dialog closes. Escape lets go of what is being typed. A value the
decoder doesn't take is refused, naming the setting by its label and saying what it takes. What was
typed then stays in the field, marked, to be put right; with the dialog closed already, the view says
it as it says any other error. Where the recording's tables have the analysis, "the recording's" puts
its settings back on theirs, and "yours" brings the reader's back. Under the settings, Move up and
Move down move the track among the others, Keep it at the top keeps it in sight, and Take it off
removes the analysis with every one that reads it.

A decoder's name is a button that opens its dialog. Its track moves with its wires (The rows, above),
which changes no table and decodes nothing again. Tracks on the same wires stay in their tables'
order, each right under the one it reads. An inset's names are plain text.

The view's ⋯ also holds "Use the recording's settings", which puts the tables back as the view bound
them, in their order. Until it's taken again, it then reads "Use my settings", which puts the
reader's back, and it shares what it keeps with a reference's control (below). It's offered where
the reader's analyses differ from the recording's tables, their order included. A recording without
tables has no settings of its own, so it's disabled there, and the form marks a setting changed from
its decoder's default as it marks one that differs from the recording's tables. The window on screen
decodes at once after a change, pale and dashed until the pass behind it reaches it. A change only
to settings a decoder marks output-only, such as cJTAG's least TDO element (DECODING.md,
"Settings"), keeps the decode record's checkpoints, so the window draws its final items at once. The
shelf keeps its place on screen: where a change adds a track above it, the page scrolls by what
grew. The view keeps out of the browser's scroll anchoring, which would make up for the same move
again. The changes stay in the view until the page reloads, and each one fires `tickwave-recipe`.

### Selecting an item, and the keys

A row, the card's arrows, a link or a reader selects its item. Where the window doesn't show the
item whole, the plot moves to it: the window keeps its span with the item in its middle, or fits an
item longer than it with a quarter of the item's length either side. A row of a list moves the plot
first, and the item is selected from the window the plot then shows. Where the tracks only count the
window's items, the plot zooms in to the item, as Zoom to it does. The row stays where it is in its
list. A click on a track never moves the plot.

Tab reaches the shelf after the plot, then the foot. In a list, the up and down arrows, Page Up,
Page Down, Home and End move along the rows, and Enter goes to one. They do the same from the field
one finds in, but for Home and End, and Escape there empties it and keeps the focus. Escape anywhere
else in the shelf gives the focus back to the plot. Anywhere in the view but in a field, N goes to
the open list's next row and P to the one before. With no list open, or with an item selected that
the list doesn't have, they go to the next item in its row, or the next note of its kind, those
without one being a kind of their own. In a card's cells, the left and right arrows, Home and End go
from one to the next. `/` opens the find with the caret in its field, and does so from anywhere on a
page that's the view's own (`wheel="zoom"`). A ⋯ menu opens from its button with Enter, a click, or
the down or up arrow, at its first or last item. The arrows, Home and End move along it, Enter takes
an item, and Escape closes it, giving the focus back to the button. Each ⋯ is named for its place to
a screen reader, as in "More for the view". What's selected is read out by its heading once it's
stood for a moment, so a held arrow doesn't read out each one it passes. A filtered list takes the
focus in its field, where typing filters it, the arrows move along it, Enter takes the lit choice,
and Escape closes it. Tab goes from the plot to the scales and the row handles, then down the rows:
each one's grip, its chevron and a decoder's name, which Enter opens the dialog of. A key the
dialog, a menu or a row's controls act on reaches the page marked as handled (`defaultPrevented`),
but none is stopped, so the page's own handlers still see it.

### What the decode record gives

Where the decode record doesn't give all of an analysis, its decoder's name says so on hover, from
the first frame: what comes from the record and what from the pass, and why, as "From the pass, as
the recording has no decode record." Under it is how far the pass has come, as "decoding, 43 %:
1,204 items so far", and then "decoded: 2,801 items".

### Aliases and citations

An alias of a decoded item (ANNOTATIONS.md, "Decoded items") joins the lane, the notes' list,
`window` and `show()` once the decode has bound, at its place among the sidecar's annotations. Its
note and its label sit at its anchor whatever its state. While it's current, it's the item's
annotation: the item's label after its own, and a bracket over the item from its start. Where that
label doesn't fit the lane, it's cut from its end, so its own words stay ("30 MHz asked: 17,201
transfers, 1…"). While the pass hasn't reached it, its note is pale and dashed. Where the decode
holds no item at its anchor, the note is dashed in the attention ink. `show()` and `window` frame
the alias as it stands: the item with a quarter of its length either side, or the alias's anchor
while it waits.

`show()`, `reveal()` and `window` take a decoded item's citation too, `<analysis>/<kind>/<anchor>`
as ANNOTATIONS.md gives it, without an alias. The view finds the item as `selectedItem` does, then
selects it and frames it as it frames an alias. Where the decode holds no item at the citation,
nothing is selected, and the shelf says why. Where the sidecar has an annotation with that id, the
id names the annotation.

### Roles

An annotation's `paint` draws its channels over its span in its role's look (ANNOTATIONS.md,
"Roles"). The name of a channel painted so has a key: the roles that paint it, in the sidecar's
order, each with its label, or its name where there's less room, and a short line drawn as the
role's lines are. A role stays in it once it has painted the channel, so the key changes with the
roles or the page's colours, not as the reader moves. It stands under the channel's name, or beside
it where the names are over their rows.

### Persistence views

A sidecar's persistence views (ANNOTATIONS.md, "Persistence") each lay a window of the recording
around every occurrence of an anchor over the others, and shade each pixel by the share of the
occurrences that pass through it. `persistence` names one by its id, and the view shows it in place
of the timeline, at the timeline's height, so nothing under the view moves. A table taller than that
grows the view to the table's own height, and the view keeps it. The timeline's parts stay where
they are, hidden, and so does the shelf. The foot stays in sight, with an entry that goes to the
persistence view and back. The view's label stands over the plot, or, without one, what it's taken at,
as "Every rise of SCL". Where the sidecar has several, a dropdown there chooses which.
Removing `persistence` gives the timeline back as it was, with its window and cursors. An id the
sidecar doesn't have, or a table it leaves out, leaves the timeline shown, and the view's notice and
a `tickwave-error` say why. Another `src` or `annotations` stops the fold, and the view folds the
table again from the new recording once its sidecar is in. No attribute declares a persistence view.
The sidecar does, so a recording downloaded with its sidecar shows the same view wherever it's
opened. The controls that [set one up](../site/docs/viewer.md#setting-one-up) are the Open page's, which
writes them into the sidecar.

The view folds the table's occurrences in the decode worker (Starting up, above), in the order they come
in the recording, and draws each image the worker sends, so the view grows denser while the key
counts up. As decoding does, it needs the recording as a `.tickwave` file, by its address or from
the reader's computer. Each digital trace takes a row of its own, and every other trace one row, at
the place of the first, laid out as an overlaid row: each trace's line and name, and its scale's
marks. Each trace's colour and dash are an overlaid trace's (above). The time axis
runs from the anchor, and a rule across the rows marks 0. A pixel's shade runs on a log scale, from
a third of the trace's colour for one occurrence to the whole of it for all of them. A change of the
page's face shades the fold again in its colours, with nothing folded again, and a change of the
plot's width folds again at the new width.

The key stands over the plot, at its right, or under the label where there isn't the room, a part for
each anchor: each of its traces' swatches, shading from one occurrence to all of them, between 1 and how many are folded so far. On hover it
says "share of 4,096 so far, of 18,330" while the fold grows, and "share of 18,330 occurrences" once
it's complete. It says "no occurrence in its span", or "no occurrence in the recording" for a table
without `span`, where there's none. Its figures are tabular and it's as wide as its widest form, so
it keeps its place as it counts. Before the first image, it says what the fold waits for: "reading
the annotations", or "waiting for the decode" where an anchor, the `paint` or the `span` needs
decoded items. Where the fold can't go on, such as for an anchor whose decoder declares no such
kind, the key says why, and so do the notice and a `tickwave-error`. An anchor on a channel this
version can't read says "no occurrence: E is unavailable to this version", and a trace on one takes
no row and draws nothing, and has a part of its own after the anchors', "V unavailable to this
version". The traces after it keep their colours and dashes, by their places in the table.

Where there's nothing to draw, those words stand in the middle of the plot instead of in the key. If the
recording is slow to come, they are "reading the recording" until there's a first image.

The fold reads the recording as converted. So while `shaping` has any channel moved or trimmed, it
refuses, as above, in the words "it folds the capture as converted: Save the capture to fold its
channels moved or trimmed". Once no channel is, it folds again. A change of the decode's analyses or
their settings, by `recipe` or the decoder dialog, folds a table that reads decoded items again from
the decode as changed.

A mouse or a pen over a trace reads it, a line for each trace there: the time from the anchor, and
how many of the occurrences passed through that pixel, with their share, as "+553 ns from the
anchor · 296 of 7,643 occurrences, 3.9 %".

The view's gestures and keys are the timeline's, inside the table's window around each occurrence:
it zooms in as close as the timeline does, and no further out or along than that window. On the Open
page, it goes past it, as far as 12 of the usual times between two occurrences before each and 24
after. A zoom or a move draws the last image moved and stretched at once, then folds again once the gesture ends, or
once the wheel and the keys have rested for 150 ms. Home, and the button beside the strip, which is
"Fit the window around each occurrence" while a table shows, show that whole window, with each
analog trace's whole range. Zoom in and Zoom out step about the middle. A click or a tap on a row
places cursor A, then B, at the time there, with no snap to an edge. Enter places them at the middle
of the view, and Shift+Enter places B there, or A where none is placed. A drag along the time axis,
or a Shift-drag on the plot, sets A where it began and B where it ended. A and B have the timeline's
flags, which give their times from the anchor and how far apart they are, and Escape takes them away.
After a tap places A, the plot says the next tap places B. These cursors are the persistence view's own: `cursors`,
`selection` and `window`, and their events, keep the timeline's. The analog row's scale takes an
overlaid row's gestures and keys. A double click or
Enter fits it to the values the fold has met in the window, and a range set there folds again. The
plot's accessible name names the table and gives the key's words as a fold starts and again as it
ends, not each count between, and the keys.

### Shaping a recording

With `shaping`, the view shapes the recording as the Open page's converter does. A grip at each
row's name moves its channel in time (sideways) or among the rows (up or down), and bars at its
data's ends trim it. A bar held or with the focus says beside it what the channel keeps, as "1.200
ms to 3.400 ms", and Escape takes the trim back. A move up or down rewrites `channels`. A derived
channel has no grip or bars: it moves and trims with its first operand.

A group's head is a band across the plot, which moves the whole group in time (see `groups`). An edge
of it lands on another group's within 6 pixels as it moves and within 24 when it is let go, unless Alt
is held. It says the group's alignment beside the pointer, and the two edges where one landed, such as
"PGOOD ↑ on nRESET ↑". Held at the plot's edge, or past it, it scrolls the
window that way at a plot's width a second.

A group that is held (`hold`, `clocks`) stretches instead: the place it's held at stays, and what is under
the pointer goes with it. It lands on edges as before, on none nearer that place than half of the way to
the pointer, as they say little of how far a clock is off. The stretch stops at a tenth either way. A line
down the rows, and a dot on the strip, stand where it's held and where it was stretched from last.

A channel's own move, by its grip, its keys or `shape`, lands on a whole number of its source's
ticks, as Save writes it. In a merge, a slower recording's tick spans several of the axis's; a
capture's channels, whose source ticks with the axis, take any tick. A group's alignment takes any
tick.

An annotation is drawn moved with its channels, where they all move alike. One that isn't taken, as the
page's form has it, doesn't count. In a preview of a merge an annotation always goes with its recording's
alignment and stretch, and one on no channel does too. Decoders read the channels moved, as the plot
draws them. Once the moves settle, as a grip is let go or its arrow key released, or as `shape`,
`aligns`, `clocks` or `shaping` is set, the decode binds again in place where they changed, never during a
drag: the shelf, the dialog and the decoders as set stay. An item's citation follows its channels'
ticks, so an item selected on a moved channel goes, and the shelf says why. A persistence view
refuses while any channel is moved or trimmed (above).

### An inset

One annotation's span, magnified, with the annotation's label and text above it. The annotations
inside the span show as notes, and an annotation's `paint` draws a line in its role's look where the
role drives it. An inset sweeps in from the left when it appears, but shown again within 800 ms of
hiding, it doesn't sweep again. A reader who prefers reduced motion sees it drawn at once.

Where the line has no room for the note, the note is left off whole and the figure stays.

A reading only shows the digits its ticks support. The key to the roles' lines sits on a line of
its own, under the reading. It holds the roles painted within the annotation's span on the inset's
channels, in the order the sidecar declares them, each with its label and a short line in its look.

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
sweep's place. It has no cursors. The left and right arrow keys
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

### A reference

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

While the pointer or the focus is on it, or a finger has tapped it, the chart rings the points, and
its table rings their figures. Its popover lists the points as the chart's tooltip readout does. The
arrow keys light a point, and Enter or a click opens the lit point's recording, as a click on the
point does. With none lit, they bring the chart into view with the points ringed. The rings go when
the mouse leaves, on Escape, on a tap anywhere but the chart and its table, or when the focus moves
anywhere but the chart, but not as a finger lifts. Once it's in view, the reference loads
`tickwave-chart.js` from beside `tickwave.js` if the page hasn't, and the points' figures describe
it to a screen reader. CHARTS.md, "References to points", says the rest.

### Slow, failed and very large reads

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
not load" there, with the cause, and the stretch stays faded. The row asks again 3 s later, and the
notice goes once the read lands. The notice says "Still loading" of a recording that takes as long to
open, too.

A read that a decode, a list, a figure or a persistence view makes puts its cause in the notice too
where the server fails it. It goes out again every 3 s until it lands or isn't wanted, and what made
it goes on from where it was, so it needs nothing of the reader. Other views of the recording don't
wait for it, nor do decoders that read other channels, once each channel's block index has come.
Where the reads that open the decode fail, the rows draw without their tracks, which join them once
those land.

### Nothing moves under the reader

Nothing moves under the reader. A readout's figures are tabular, and an inset's reading sets a
pulse's level as wide as "high" either way, so what follows it holds still as the pointer crosses
edges. A line of an inset's foot is as tall from the first as once its figures come. So is a row of
the list A to B, whose columns are as wide too, and show "…" while they're worked out. While the
limit over the pairs of two wires is in hand, the scale under it stays as it is, whatever is read
meanwhile. The label at a view's pointer keeps off the row it reads, and stays beside it, on screen.
An inset takes its final height once its footer and sidecar are in, so the data arriving moves
nothing below it. A control stays where the reader pressed it. One that opens or switches something
undoes it when pressed again, so a view's Open button reads Close while the view is open, and it's
as wide either way.
