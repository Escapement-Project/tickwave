# Getting started

tickwave shows logic and mixed-signal captures in your browser, and decodes the protocols on them,
such as SWD, JTAG and cJTAG. This page takes one sitting. You open a recording in the browser,
decode it, read one of the transfers it carried and cite it. Then you convert a capture of your own
with `tickwave`, the command-line program.

## What you need

- A current browser. The first part installs nothing.
- For a capture of your own: a Saleae Logic 2 export, a sigrok session (`.sr`) or a VCD file. The
  Open page converts one in the browser too. `tickwave` runs on Linux on x86_64, macOS on Apple
  silicon and Windows on x86_64.

## Open a recording

Open [a debug probe starting an SWD session](../open.html?src=fixtures/identify-swd.tickwave). It
opens on the Open page, in the viewer. The recording is 524 ms long and has two channels, SWCLK and
SWDIO: the clock and the data line of a target's SWD debug port. The probe's traffic is the burst
between 377 ms and 390 ms. Either side of it, the lines are idle.

To zoom, hold Ctrl (Cmd on a Mac) and turn the wheel over the plot, or pinch on a trackpad or a
touch screen. Drag to move along the recording. Fit the whole capture, in the ⋯ menu beside Panel,
shows all of it again. [Moving and zooming](viewer.html#moving-and-zooming) has the rest.

## Add a decoder

1. Press ⋯ beside Panel, at the top of the view, and choose Add decoder… from its menu.
2. Type `swd`. The list offers SWD, and the stack SWD, ADIv5, MEM-AP. SWD decodes the wire. ADIv5
   reads the debug port's and the access ports' registers from SWD's transfers. MEM-AP reads the
   target's memory accesses from those. Choose the stack.
3. The form puts the SWCLK and SWDIO inputs on the channels of those names. Each channel in their
   lists says how many edges it has, so a channel on the wrong input stands out. Leave the settings
   at their defaults, and press Save.

A track for each decoder joins the view, under the channels. Each is named in the names column, and
so are its rows. Zoomed out, a track shades the columns where its items start, as a channel shades a
stretch of crowded edges. Over the plot, a line says the view decoded the recording from the start,
as it has no decode record. A recording that holds one draws its tracks at once, decoding nothing
first. [A worked example](worked-example.html) writes one.

## Select an item

1. Point at the SWD track's shaded columns near 377 ms. The tip says "Click to zoom in". Click, and
   the view zooms in until the track draws its items as boxes.
2. Click the first box in the track's top row, transfers, at 377.09 ms. The box is outlined, and the
   panel opens on its Selected tab, under the plot. In a view at least 1200 px wide, it opens beside
   the plot instead.

## Read it in the panel

Selected shows the transfer in full. Its heading is "Read DP 0x00: OK, 0x6BA02477". The probe read
the debug port's register at address 0x00. The target acknowledged with OK, and gave 0x6BA02477.
Under the heading are its time, "377.094557 ms for 46.003 µs", its status, "complete", and its
citation. Then come its fields: `port` DP, `dir` Read and `a` 0x00. Its parts follow, each of which
opens to its bits: `request`, `trn`, `ack`, `data`, `parity`, `trn2` and `idle`.

The last line names the item that reads this one: "read as DP read DPIDR 0x6BA02477 (ADIv5, its
transfer)". ADIv5 knows a read of the debug port's address 0x00 as DPIDR, the debug port's ID. Click
the line, and Selected shows that item.

The stepper at the toolbar's end shows the kind of the item selected. Its › selects the next item of
that kind, and ‹ the one before.

## Cite it

Select the transfer again, with the link to it in the ADIv5 item's panel or a click on its box. The
line under its status, `swd/transfer/377095057`, is its citation: the analysis, the item's kind,
and the tick of the clock edge its first bit was read on. Decoding the recording again gives the
item the same citation. The ⋯ beside it has Copy the citation.

A page cites the item by its citation, as it cites an annotation by its id. The recording's sidecar
has to say how to decode it, in `[[decode]]` tables. The Open page has written those already: press
Edit annotations, over the view, and the editor opens on a new sidecar that holds the decoders you
added. Download the sidecar saves it as `identify-swd.annotations.toml`. Download
[the recording](../fixtures/identify-swd.tickwave) too. With both beside a page, a reference to the
transfer reads:

```html
<script type="module" src="tickwave.js"></script>
<p>The probe's <tickwave-ref src="identify-swd.tickwave" annotations="identify-swd.annotations.toml"
  annotation="swd/transfer/377095057">first read</tickwave-ref> asks for the debug port's ID.</p>
```

Pointing at "first read" opens an inset of the transfer beside the text.
[Elements](elements.html#loading) says where `tickwave.js` comes from, and what else a page can
show. [Citing a decoded item](viewer.html#citing-a-decoded-item) says how a sidecar names one.

## Your own capture

### Install tickwave

Each [release](https://github.com/Escapement-Project/tickwave/releases) attaches `tickwave` for
three systems, with the viewer that `tickwave open` serves:

| System | Archive |
|---|---|
| Linux on x86_64 | `tickwave-vX.Y.Z-x86_64-unknown-linux-musl.tar.gz` |
| macOS on Apple silicon | `tickwave-vX.Y.Z-aarch64-apple-darwin.tar.gz` |
| Windows on x86_64 | `tickwave-vX.Y.Z-x86_64-pc-windows-msvc.zip` |

Each unpacks to a folder of the archive's name, holding the program and its licences. Put `tickwave`
(`tickwave.exe` on Windows) in a folder on your `PATH`. The Linux program is linked statically, so
it doesn't depend on the system's C library. To check an archive against the release's
`SHA256SUMS`, see [Getting it](converter.html#getting-it) in the converter's doc.

To build `tickwave` yourself, see [Building and testing](../../README.md#building-and-testing).

### Convert a capture

Export a capture from Saleae Logic 2 first: click Options at the bottom right, then Export Raw Data,
and choose the binary format. The export is a folder with one file a channel. Name each channel you
want by its file's name without `.bin`, and give it a name of its own:

```sh
tickwave convert saleae identify-swd/ --channel digital_3_0=SWCLK --channel digital_3_1=SWDIO \
    -o identify-swd.tickwave
```

```text
identify-swd.tickwave: 0.00 MB, 2 blocks, blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697 in 0.0 s
```

That is the export the example above came from: tickwave's repository keeps it in
`testdata/saleae/identify-swd/`. The last field is the recording's content id. The example's
recording has the same one, as it holds the same capture.

A sigrok session or a VCD file takes every channel unless you name some:

```sh
tickwave convert sigrok capture.sr -o capture.tickwave
```

The converter decodes what it wrote and compares it with the capture, edge by edge and sample by
sample, before it keeps the file. [The converter](converter.html) has every option.

### Open it

```sh
tickwave open identify-swd.tickwave
```

```text
identify-swd.tickwave: no sidecar, so the page starts identify-swd.annotations.toml when it saves annotations
http://127.0.0.1:46775/open.html?src=68ef6ef009e8f473e52f5b99653c2131/identify-swd.tickwave&save=68ef6ef009e8f473e52f5b99653c2131/identify-swd.annotations.toml&local
serving the viewer until Ctrl-C
```

Your browser opens the Open page on the recording. `tickwave` serves it from your computer, to your
computer alone, until you stop it with Ctrl-C. Add a decoder as above. Then press Edit annotations,
and Save the sidecar writes the sidecar beside the recording as `identify-swd.annotations.toml`. The
next `tickwave open` takes it, and the view decodes as you left it.

`convert` with `--open` converts and opens in one command.

## Where next

- [The viewer](viewer.html): reading channels, measuring with cursors and spans, decoded items and
  the panel, annotations, and the keys.
- [A worked example](worked-example.html): checking a long cJTAG capture's citations from the
  command line, and writing its decode record.
- [The converter](converter.html): every command and its options.
- [Elements](elements.html): putting a recording in your own page.
- [Sidecar](annotations.html): the annotations and decoders beside a recording.
