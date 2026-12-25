# Getting started

tickwave shows logic and mixed-signal captures in your browser, and decodes the protocols they
carry, such as SWD, JTAG, cJTAG, UART and I2C. Below, you'll open a recording of a debug probe
attaching to a target, decode its SWD traffic, find the first read the probe made and cite it from a
page. Then you'll convert a capture of your own with `tickwave`, the command-line program.

## What you need

For the first part, a current browser is all you need, with nothing to install. For your own
capture, you'll need a Saleae Logic 2 export, a sigrok session (`.sr`) or a VCD file. The Open page
converts those in the browser too, or you can use `tickwave`, which runs on Linux on x86_64, macOS
on Apple silicon and Windows on x86_64.

## Open a recording

Open [a debug probe starting an SWD
session](https://escapement-project.github.io/tickwave/open.html?src=fixtures/identify-swd.tickwave).
It opens in the viewer on the Open page:

![The viewer on the Open page, showing identify-swd.tickwave: 524 ms, two channels, SWCLK and SWDIO, idle apart from a short burst just before 400 ms](img/getting-started/open-day.webp)

The recording is 524 ms long and holds two channels, SWCLK and SWDIO: the clock and the data line
of a target's SWD debug port. The probe only talks between 377 ms and 390 ms, which is the burst you
can see, and the lines sit idle on either side of it.

To zoom, hold Ctrl (Cmd on a Mac) and turn the wheel over the plot, or pinch on a trackpad or a
touch screen. Drag to move along the recording, and choose Fit the whole capture from the ⋯ menu
beside Panel to see all of it again. [Moving and zooming](viewer.md#moving-and-zooming) covers the
rest.

## Add a decoder

That burst is SWD traffic, so let's decode it. Press ⋯ beside Panel, at the top of the view, choose
Add decoder… and type `swd`:

![The Add decoder dialog with "swd" typed, offering SWD on its own and the stack "SWD, ADIv5, MEM-AP"](img/getting-started/add-day.webp)

SWD on its own decodes the wire. The stack goes further: ADIv5 reads the debug port's and the access
ports' registers out of SWD's transfers, and MEM-AP reads the target's memory accesses out of
ADIv5's register accesses. Choose the stack, and its form opens:

![The stack's form, with its SWCLK and SWDIO inputs on the channels of the same names and each channel listed with its number of edges](img/getting-started/form-day.webp)

The form has already put the SWCLK and SWDIO inputs on the channels of those names. Each channel in
the inputs' lists shows how many edges it has, so a channel on the wrong input stands out. The
default settings are fine here, so press Save.

Each decoder gets a track under the channels, named in the names column along with each of its
rows:

![The view with three tracks under the channels: SWD with its rows (transfers, parts, after ack, errors, WAIT runs and bits), then ADIv5 and MEM-AP, each shaded where the burst is](img/getting-started/decoded-day.webp)

Zoomed out this far, a track shades the columns where its items start, the same way a channel
shades a stretch of crowded edges. The line above the plot says the view decoded the recording from
the start. That's because this recording has no decode record, which `tickwave decode --record`
writes into a recording so that a view draws its tracks at once, decoding nothing first.
[A worked example](worked-example.md) writes one.

## Select an item

Point at the SWD track's shaded columns near 377 ms. A tip says "Click to zoom in", and a click does
just that, until the track has the room to draw its items as boxes:

[![The pointer over the SWD track's shaded columns, the tip "Click to zoom in", and the view zooming in to 374 to 381 ms, where each transfer is a box](img/getting-started/zoom-day.webp)](img/getting-started/zoom-day.mp4)

Now click the first box in the transfers row, the track's top row, at 377.09 ms. The box gets an
outline, and the panel opens on its Selected tab, under the plot. In a view at least 1200 px wide,
it opens beside the plot instead.

## Read it in the panel

![The first transfer outlined in the transfers row, and the panel's Selected tab under the plot: the heading "Read DP 0x00: OK, 0x6BA02477", its time, status, citation, fields and parts, and the line "read as DP read DPIDR 0x6BA02477 (ADIv5, its transfer)"](img/getting-started/selected-day.webp)

Selected shows the whole transfer. Its heading, "Read DP 0x00: OK, 0x6BA02477", says the probe read
the debug port's register at address 0x00, and the target acknowledged with OK and returned
0x6BA02477. Under the heading come its time ("377.094557 ms for 46.003 µs"), its status
("complete") and its citation, then its fields (`port` DP, `dir` Read and `a` 0x00) and its parts:
`request`, `trn`, `ack`, `data`, `parity`, `trn2` and `idle`. Open a part to see its bits.

The last line, "read as DP read DPIDR 0x6BA02477 (ADIv5, its transfer)", names the ADIv5 item that
reads this transfer. ADIv5 knows a read of the debug port's address 0x00 as DPIDR, the debug port's
ID, and clicking the line selects that item.

The stepper at the toolbar's end shows the kind of the item you've selected. Its › selects the next
item of that kind, and ‹ the one before.

## Cite it

Go back to the transfer, with the link to it in the ADIv5 item's panel or a click on its box. The
line under its status, `swd/transfer/377095057`, is its citation. It names the analysis, `swd`, and
the item's kind, `transfer`, then gives the time of the clock edge its first bit was read on, in
ticks, the recording's unit of time. Decode the recording again and the transfer gets the same
citation. Copy the citation is in the ⋯ beside it.

A page cites a decoded item by its citation, as it cites an annotation by its id. For that to work,
the recording's sidecar, the file of annotations beside it, has to say how to decode the recording,
in `[[decode]]` tables. The Open page has already written those for you. Press Edit annotations,
above the view, and the editor opens under it on a new sidecar that holds the decoders you added:

![The editor's head: Annotations, the button Download the sidecar with the name it saves as, identify-swd.annotations.toml, and New annotation](img/getting-started/sidecar-day.webp)

Press Download the sidecar to save it as `identify-swd.annotations.toml`, and download
[the recording](https://escapement-project.github.io/tickwave/fixtures/identify-swd.tickwave) too.
With both beside a page, a reference to the transfer reads:

```html
<script type="module" src="tickwave.js"></script>
<p>The probe's <tickwave-ref src="identify-swd.tickwave" annotations="identify-swd.annotations.toml"
  annotation="swd/transfer/377095057">first read</tickwave-ref> asks for the debug port's ID.</p>
```

Point at "first read", and an inset of the transfer opens beside the text:

[![A page's sentence "The probe's first read asks for the debug port's ID." with the pointer on "first read" and an inset under it: the transfer's SWCLK and SWDIO, its SWD rows, and SWCLK's rate](img/getting-started/inset-day.webp)](img/getting-started/inset-day.mp4)

[Elements](../../web/README.md#loading) says where `tickwave.js` comes from and what else a page can
show, and [Citing a decoded item](viewer.md#citing-a-decoded-item) says how a sidecar names one.

## Your own capture

### Install tickwave

Each [release](https://github.com/Escapement-Project/tickwave/releases) comes with `tickwave` for
three systems, each build with the viewer that `tickwave open` serves:

| System | Archive |
|---|---|
| Linux on x86_64 | `tickwave-vX.Y.Z-x86_64-unknown-linux-musl.tar.gz` |
| macOS on Apple silicon | `tickwave-vX.Y.Z-aarch64-apple-darwin.tar.gz` |
| Windows on x86_64 | `tickwave-vX.Y.Z-x86_64-pc-windows-msvc.zip` |

Each archive unpacks to a folder of the same name, holding the program and its licences. Put
`tickwave` (`tickwave.exe` on Windows) in a folder on your `PATH`. The Linux program is linked
statically, so it doesn't depend on your system's C library. [Getting it](converter.md#getting-it)
in the converter's doc shows how to check an archive against the release's `SHA256SUMS`, and
[Building and testing](../../README.md#building-and-testing) how to build `tickwave` yourself.

### Convert a capture

In Saleae Logic 2, click Options at the bottom right, then Export Raw Data, and choose the binary
format. The export is a folder with one file for each channel. Pick each channel you want by its
file's name without `.bin`, and give it a name of its own:

```sh
tickwave convert saleae identify-swd/ --channel digital_3_0=SWCLK --channel digital_3_1=SWDIO \
    -o identify-swd.tickwave
```

```text
identify-swd.tickwave: 0.00 MB, 2 blocks, blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697 in 0.0 s
```

That's the export the example above came from, and tickwave's repository keeps it in
`testdata/saleae/identify-swd/`. The last field is the recording's content id. It's the same as the
example's, because both hold the same capture.

A sigrok session or a VCD file converts every channel unless you name some:

```sh
tickwave convert sigrok capture.sr -o capture.tickwave
```

Before it keeps the file, the converter decodes what it wrote and compares it with the capture, edge
by edge and sample by sample. [The converter](converter.md) has every option.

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
computer alone, until you stop it with Ctrl-C. Add a decoder as above, then press Edit annotations.
This time the editor's button reads Save the sidecar, and it writes `identify-swd.annotations.toml`
beside the recording. The next `tickwave open` reads it, and the view decodes as you left it.

`convert` with `--open` converts and opens in one command.

## Where next

- [The viewer](viewer.md): reading channels, measuring with cursors and spans, decoded items and
  the panel, annotations, and the keys.
- [A worked example](worked-example.md): checking a long cJTAG capture's citations from the
  command line, and writing its decode record.
- [The converter](converter.md): every command and its options.
- [Elements](../../web/README.md#the-elements): putting a recording in your own page.
- [Sidecar](../../ANNOTATIONS.md): the annotations and decoders beside a recording.
