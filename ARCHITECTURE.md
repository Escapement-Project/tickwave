# How tickwave is put together

This is a map for finding your way in the code. It says what each part owns, which way the parts
depend on each other, and how a recording gets from a file to the screen.

tickwave has one file format and three things that draw it: the web elements, the native renderer
and `tickwave render`. All of them read and write recordings through one Rust crate,
`crates/format`, natively or compiled to WebAssembly (WASM).

## The crates

An arrow points from a crate to one it depends on. The diagram leaves out `bench`, which holds the
benchmarks, and any dependency that the arrows already lead to by another way.

```mermaid
flowchart BT
    format["format<br/>the file, and its sidecar"]
    files["files<br/>a file written whole"]
    import["import<br/>captures in, merge, shaping"] --> look
    import --> files
    view["view<br/>what a window shows"] --> format
    decode["decode<br/>decoder contract and host"] --> view
    decoders["decoders<br/>SWD, JTAG, cJTAG, UART, I2C, SMBus, SPI, flash, ..."] --> decode
    present["present<br/>what is said of decoded items"] --> decode
    desktop["desktop<br/>the project's look for its apps"] --> files
    viewing["viewing<br/>what an open viewer shows"] --> view
    look["look<br/>what a recording holds"] --> view
    egui["egui<br/>native renderer"] --> present
    egui --> look
    egui --> desktop
    render["render<br/>SVG and PNG"] --> present
    render --> look
    viewer["viewer<br/>desktop app"] --> egui
    viewer --> import
    viewer --> decoders
    viewer --> viewing
    cli["cli<br/>the tickwave program"] --> import
    cli --> render
    cli --> decoders
    cli --> viewing
    wasm["wasm"] --> look
    convertwasm["convert-wasm"] --> import
    convertwasm --> present
    convertwasm --> decoders
    decodewasm["decode-wasm"] --> present
    decodewasm --> decoders
```

- **`format`** owns the bytes. It has the writer, the readers, verifying, repairing and re-cutting,
  the decode record, and the sidecar's text. It opens no files: callers hand it bytes and take
  bytes from it. [`FORMAT.md`](FORMAT.md) and [`ANNOTATIONS.md`](ANNOTATIONS.md) specify what it
  reads and writes.
- **`files`** puts a file in place whole, over the one there or as a new one. Everything the CLI
  and the native viewer write for the user goes through it.
- **`import`** turns other tools' captures into recordings, and merges, moves and trims channels. It
  writes a recording as a VCD too.
- **`view`** answers what a window of a recording shows: columns, samples, statistics, markers,
  readouts, the time axis, and persistence views. It draws nothing.
- **`look`** tells what a whole recording holds in a few statements, for a reader who hasn't seen it:
  what each channel does, which follows which, and what is unlike the rest. A rule that can't tell
  says nothing. It also gives the name each channel shows under, for a dump whose wires share scopes. It
  has the rule by which `import` makes a digital channel from an analog one, and reads what a channel made
  by it would show.
- **`decode`** is the contract a protocol decoder keeps, and the host that runs decoders. `decoders`
  has the reference ones. [`DECODING.md`](DECODING.md) explains both.
- **`present`** decides what a view says of decoded items: labels, the rows and the text of its lists,
  and how crowded a zoomed-out track looks. It draws nothing either.
- **`egui`**, **`render`** and **`viewer`** draw. `egui` is a library that other programs embed.
  `viewer` is the app around it, with files, the annotation editor and saving.
- **`viewing`** is what an open viewer tells a program that asks what it shows, and the local socket
  that crosses. `viewer` and `tickwave open` answer, and `tickwave viewing` asks. A page answers its
  `tickwave open` over a WebSocket (`site/viewing.ts`). Its `open` module hands a recording from one
  `tickwave-viewer` to another, at a socket of its own, so that asking never opens anything.
- **`wasm`**, **`convert-wasm`** and **`decode-wasm`** are thin layers that give the browser the
  crates beneath them.

Lower crates know nothing of the ones above. A rule about what a recording says belongs in `view` or
`present`, so that every renderer can use it. A rule about pixels belongs in the renderer.

## The web

`web/src` holds the elements, in TypeScript.

- `elements/` has the custom elements and their panels, dialogs and gestures.
- `render/` draws on a canvas: `plot.ts` a view's rows, `track.ts` the data each channel draws from.
- `wasm/`, `decode/` and `convert/` each have a worker and the page's side of it. A worker loads one
  WASM module and does its reading and decoding off the page's main thread.
- `chart/` is `<tickwave-chart>`, a bundle of its own.

`site/` holds the site's pages and docs. `web/scripts/site.ts` builds them, and the CLI can carry
the result for `tickwave open`.

### The web's own copy of the view logic

Both workers read recordings through `crates/view`: the reading worker through `wasm`, the decoding
worker through `decode-wasm`. The web's drawing doesn't use it. It has its own TypeScript for
columns, readouts, scales, probes and the rest, because it draws on the main thread, where no WASM
module is loaded.

`testdata/view/` holds the two copies together. Each file there is a table of cases, and the
TypeScript and the Rust tests both run it. If you change one of these rules, change the table first,
then both sides. [`testdata/view/README.md`](testdata/view/README.md) says which modules share which
table.

## From a file to the screen

A recording is compressed blocks with an index at the end of the file. Every viewer reads the end
first, and then only the blocks its window covers.

In the browser:

1. An element gives its recording's URL to the page's reading worker.
2. The worker reads the file's last 32 KiB by HTTP Range, and `wasm` parses the footer. The footer
   has a coarse overview of each channel, so the view draws from that at once.
3. The view asks for each channel's data over its window. The worker picks an overview level, or
   the exact edges and samples once zoomed in, by asking `view` through `wasm`. `view` says which
   bytes it lacks, and the worker fetches those and asks again.
4. The answer goes to the page as a tile. `render/plot.ts` reduces tiles to pixel columns and draws
   them. A frame never waits for data: it draws the tiles it has, and draws again when more come.
5. If the sidecar names decoders, the decoding worker runs them over the same recording and sends
   each window's items.

In the native viewer:

1. A `Viewer` in `crates/egui` opens the recording on a thread of its own, through any
   `view::Bytes`: a file, memory, or HTTP ranges.
2. Each frame, `Graph` works out its window and sends the thread a query. The query asks for
   finished pixel columns, so the thread does the reducing too.
3. `Graph` draws the latest answer, moved to where the window is by then, and repaints when a new
   one comes.
4. Decoding runs on a thread of its own, through `present::decoding`.

A recording that another program is still writing is copied as it comes, by `crates/viewer/src/following.rs`,
through a `Writer` of the app's own. The `Viewer` reads that copy from the writer's snapshots, and the finished
file takes its place.

`tickwave render` asks `view` for one window, waits for it, and writes the picture.

## Where to start for a change

| To change | Start in |
| --- | --- |
| the file format | `FORMAT.md`, then `crates/format/src/writer.rs`, `reader.rs` and `decode.rs` |
| the sidecar | `ANNOTATIONS.md`, then `crates/format/src/annotations.rs` |
| a capture format tickwave reads | `crates/import/src/capture.rs` |
| a format tickwave exports to | `crates/import/src/export_vcd.rs` or `export_sr.rs`, and `crates/cli/src/export.rs` |
| a protocol decoder | `DECODING.md`, "Writing a decoder", then `crates/decoders` |
| what a readout says | `testdata/view/readouts.json`, then `web/src/readouts.ts` and `crates/view/src/readouts.rs` |
| how a row draws | `web/src/render/plot.ts`, `crates/egui/src/draw.rs` and `crates/render/src/plot.rs` |
| what a list or the item selected says | `crates/present`, then `web/src/elements/panel.ts` and `crates/egui/src/shelf.rs` |
| a command of the converter | its file in `crates/cli/src`, such as `merge.rs`; its arguments are in `main.rs` |
| what an agent is told of tickwave | `skills/`, which `crates/cli/src/skill.rs` hands out; `.agents/skills` for work on tickwave itself |
