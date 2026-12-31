# Getting started

You've got a capture, the file your logic analyser saved, and you want to know what the bus was
doing. You can open it in the browser, find the transfer you're after, put a note on it, and send
the result to somebody or put it in a page you're writing. There's nothing to install.

If you haven't got a capture to hand, open [a debug probe starting an SWD
session](https://escapement-project.github.io/tickwave/open.html?src=fixtures/identify-swd.tickwave)
and go straight to [Read the bus](#read-the-bus). The pictures here are all of that one.

## Open your capture

First get it out of the program you captured it with:

- **Logic 2:** click Options at the bottom right, then Export Raw Data, and choose the binary
  format. You get a folder with a file for each channel. Logic 2's own `.sal` files won't open.
- **PulseView:** use the `.sr` session it saves. sigrok-cli writes the same kind.
- **Anything else:** save a VCD file, or a CSV file with a column of times. From a VCD, tickwave
  takes the digital channels only.
- **A recorder you built yourself:** have it write one of those, or tickwave's own files, with the
  [Rust crate](../../crates/format/README.md) for them.

Then drop the file or the folder on [the Open
page](https://escapement-project.github.io/tickwave/open.html). It's converted in your browser, so
nothing is uploaded. What you get is a recording, tickwave's own kind of file, which ends in
`.tickwave`:

![The Open page on a Logic 2 export, converted. The name of its file is a field at the upper left, with Save beside it. Each of the export's three channels has a row with a tick, the name it has there and a field for its own: digital_3_0 is SWCLK, digital_3_1 is SWDIO, and digital_3_2, which says "still", has no tick](img/converter/convert-day.webp)

Untick the channels you don't need, at the left of their rows, and name the rest after what they were
wired to. Decoders look for their channels by name, so that saves you work in
the next step.

Turn the wheel over the plot to zoom, and drag to move along. The strip over the plot has the whole
capture, with what you see as a raised piece of it. The arrows beside it take you back to what you saw
before, and the button after them back out to all of it. [Moving and zooming](viewer.md#moving-and-zooming) has the rest,
for a trackpad, a phone and the keyboard.

## Read the bus

Press + Row, under the last row's name, and type the name of your bus. tickwave knows [SWD, JTAG,
cJTAG, UART, I2C, SMBus, SPI, serial flash and CAN](decoders.md). The example is SWD, so type `swd`:

!["Add a row" with "swd" typed. It offers SWD, which reads SWCLK and SWDIO, and "SWD, ADIv5, MEM-AP", a stack, and under a line a decoder from a module](img/getting-started/add-day.webp)

SWD on its own gives you the transfers on the wire. The stack goes further: ADIv5 says which debug
register each transfer read or wrote, and MEM-AP which memory accesses they add up to. Choose the
stack, and check that each input is on the right channel:

![The stack's form. SWD has SWCLK and SWDIO on the channels of the same names, a small trace beside each, and its settings, each at its default. ADIv5 reads SWD, and MEM-AP reads ADIv5. In its head is an arrow back to the list, and at the foot Put it on](img/getting-started/form-day.webp)

Beside each is a small trace of its channel, and the list to choose from says how many edges each one
has, so you'd notice a clock that's on the wrong one. The example's settings are right as they are. A UART
needs its baud rate, or you can [have it measured](decoders.md#measuring-the-baud-rate). Press Put it on,
and each decoder gets a row under the channels:

![The recording with its decoders. SWD's row is under SWCLK and SWDIO, then ADIv5, which reads SWD, and MEM-AP, which reads ADIv5, each shaded where the two bursts are. The foot counts what each found: 175 for SWD, 144 for ADIv5 and 82 for MEM-AP](img/getting-started/decoded-day.webp)

Point at a decoder's name, and it says the recording has no decode record. That's a copy of what the
decoders found, kept in the recording so that a view needn't decode it all again. You'd want one for
a long capture, and [the command writes it](converter.md#writing-the-decode-into-the-recording).

## Find the transfer

From this far out you only see where the traffic is. Point at the shaded part of a track, and it
says "Click to zoom in". Do that, and the view goes in until the transfers stand apart as boxes:

[![The pointer over the shaded columns of SWD's row, the tip "Click to zoom in", and the view zooming in to 373 to 381 ms, where each transfer is a box](img/getting-started/zoom-day.webp)](img/getting-started/zoom-day.mp4)

Then click a box, and what it was opens under the rows. This is the first transfer in the example,
at 377.09 ms:

![The first transfer selected, and its card under the rows, joined to its place there: "Read DP 0x00: OK, 0x6BA02477", its time and length, and its parts as cells, from the request 0xA5 to the data 0x6BA02477. Under them are port, dir and a, the line "read as DP read DPIDR 0x6BA02477 (ADIv5, its transfer)", and what SWDIO, SWCLK and ADIv5 did at the same moment](img/getting-started/selected-day.webp)

The probe read register 0x00 of the debug port, and the chip answered OK with 0x6BA02477. "DPIDR
read 0x6BA02477" is ADIv5's reading of the same transfer. It knows that register as DPIDR, the debug
port's ID, and a click on it takes you there.

If you know what you're looking for, press / and type it. In the example, `0x6BA02477` turns up
three transfers in the whole capture.

## Leave a note

Click the box of the first read, and press Note on the card that opens. Say what happens there, such
as "The first read", and press Add the note. Your words show over the plot, and the note gets an id
made from them, `the-first-read`, for a page to call it by. If the note is about a stretch that no
decoder has a box for, drag along the time axis over it instead, and then press Note, at the upper
left.

Now press Save, beside the recording's name. You get one `.tickwave` file with the capture, your
notes and the decoders in it, and it opens at the stretch you had on screen. Send it to somebody,
and they only have to drop it on the Open page. On a GitHub issue, [attach it as a
zip](viewer.md#sharing-a-capture-on-github).

With the example, Save gives you a sidecar instead, because you opened it by a link and its file
isn't on your computer. A sidecar is a text file that keeps the notes and the decoders beside a
recording, for when you'd rather not have them in it.

## Put it in a page

If you're writing about the capture, your readers can look at the same thing. Put the file you saved
beside your page, and this in it:

```html
<link rel="stylesheet"
  href="https://escapement-project.github.io/tickwave/vX.Y.Z/tickwave.css">
<script type="module"
  src="https://escapement-project.github.io/tickwave/vX.Y.Z/tickwave.js"></script>

<p>The probe's <tickwave-ref src="identify-swd.tickwave"
  annotation="swd/transfer/377095057">first read</tickwave-ref> asks for the debug port's ID.</p>
```

The `annotation` is what the phrase is about. It can be a note's id, or a transfer's citation, which
you copy with a right click on its box. Point at "first read", and the transfer opens beside the
text:

[![A page's sentence "The probe's first read asks for the debug port's ID." with the pointer on "first read" and an inset under it: the transfer's SWCLK and SWDIO, its SWD rows, and SWCLK's rate](img/getting-started/inset-day.webp)](img/getting-started/inset-day.mp4)

With the example, download [the
recording](https://escapement-project.github.io/tickwave/fixtures/identify-swd.tickwave) too, and name
the sidecar you downloaded beside `src`, as `annotations="identify-swd.annotations.toml"`.

[Elements](../../web/README.md#the-elements) starts with a whole page to copy. If yours stays empty,
see [When nothing shows](../../web/README.md#when-nothing-shows).

## From the command line

The `tickwave` command does the same work from a script, or for a capture that's too large for the
browser.

### Install tickwave

Each [release](https://github.com/Escapement-Project/tickwave/releases) has it for three systems:

| Your computer | The file to get |
|---|---|
| Linux on x86-64 | `tickwave-vX.Y.Z-x86_64-unknown-linux-musl.tar.gz` |
| A Mac with Apple silicon | `tickwave-vX.Y.Z-aarch64-apple-darwin.tar.gz` |
| Windows on x86-64 | `tickwave-vX.Y.Z-x86_64-pc-windows-msvc.zip` |

Unpack it and put `tickwave` (`tickwave.exe` on Windows) in a folder on your `PATH`. You can [check
the download](converter.md#getting-it) first, or [build it
yourself](../../README.md#building-and-testing).

### Convert and open

A PulseView session, a VCD file or a CSV file needs only a name for the result:

```sh
tickwave convert sigrok capture.sr -o capture.tickwave
```

From a Logic 2 export, name each channel you want by its file, without `.bin`:

```sh
tickwave convert saleae identify-swd/ --channel digital_3_0=SWCLK --channel digital_3_1=SWDIO \
    -o identify-swd.tickwave
```

If you want to be sure of it before you delete the capture, `tickwave verify identify-swd.tickwave
--against identify-swd/` compares the two, edge by edge. Now look at it:

```sh
tickwave open identify-swd.tickwave
```

If you've installed [the app](native-viewer.md), it opens there. Otherwise it opens in your browser.
That's the same page as on the site, served from your own computer until you press Ctrl-C. Save there
writes your notes and decoders beside the recording as `identify-swd.annotations.toml`. The next `tickwave
open` reads them again.

You don't need a viewer to read a bus either:

```sh
tickwave decode identify-swd.tickwave -d swd --list
```

That prints a line for each thing it decoded, starting with:

```text
377.094557 ms  transfer  Read DP 0x00: OK, 0x6BA02477
377.095057 ms  request  Request
377.103058 ms  ack  Turnaround and acknowledge: OK
```

`tickwave decoders` lists the decoders, and `tickwave decoders uart` says what the UART one takes.

## Where next

- [The viewer](viewer.md): measuring, comparing every transfer with the others, and what to do when
  a capture won't open.
- [The native viewer](native-viewer.md): the same viewer as a program of its own.
- [The converter](converter.md): everything the command does.
- [Python](python.md): a recording as numpy arrays, for a script of your own.
- [Elements](../../web/README.md#the-elements): a recording in your own page.
- [A worked example](worked-example.md): a measurement from a published recording, put in a page's
  text.
