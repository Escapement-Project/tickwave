# Rendering a figure

`tickwave render` draws a part of a recording as a picture. A recording is tickwave's own copy of a
capture, the file your logic analyser saved. The picture is for a paper, a slide or a README, where
the recording itself can't go. If your readers should be able to look around in it, [put the
recording in the page](../../web/README.md#the-elements).

![tickwave render's drawing of the SWD transfer swd/transfer/23510, under a time axis from 25 µs to 70 µs: SWCLK, SWDIO, and joined to them the SWD row, which holds "Read AP 0x0C: OK, 0x24770011"; under that the bits row, the request as 0x9F, then the data's bits](img/render/transfer-day.webp)

```sh
tickwave render swd-wait-runs.tickwave -d swd \
    --annotation swd/transfer/23510 --width 720 -o transfer.svg
```

That's one SWD transfer, from a recording in [tickwave's test
data](../../testdata/decoders/README.md). `-d swd` reads the bus and writes what it carried under
the signal, as the viewer would.

## The command for your case

| For | The command |
|---|---|
| a README or a web page | `tickwave render capture.tickwave --width 720 -o figure.svg` |
| a paper, in a column of 85 mm | `tickwave render capture.tickwave --width 85mm --background white -o figure.png` |
| a dark slide | `tickwave render capture.tickwave --width 640 --scale 4 --background '#1b1f24' -o figure.png` |

Each of those draws the whole recording, so [say which part you want](#choosing-what-it-shows) as
well. In place of the recording you can give the capture itself, such as a sigrok `.sr` session.

[Getting started](getting-started.md#install-tickwave) says where to get the command. If you only
want a quick picture of what's on your screen, the viewer [saves one](viewer.md#saving-a-picture), and
the native viewer saves an SVG too.

## Choosing what it shows

**The stretch.** Give two times, or name what you want to see:

| Option | What it draws |
|---|---|
| `--window 377ms..378ms` | that stretch. Both ends need a unit. Without one they're ticks, the recording's own unit of time |
| `--at 377ms --around -1us..2us` | from 1 us before that time to 2 us after it |
| `--annotation the-first-read` | the note with that id, its label over it, and the notes inside its stretch |
| `--annotation swd/transfer/377095057` | an item that a decoder found, by its [citation](viewer.md#citing-a-decoded-item), which the viewer gives you to copy when you select it |
| neither | what the viewer would open at. That's the whole recording, unless whoever made it chose a part |

A note or an item gets some room around it, 6% of its length on each side.

**The channels.** `--channel SWDIO` draws only that one. Give it once for each channel you want, in
the order you want them. The wires of one decoder stay together, over the decoder's own row. Without
it you get the ones the viewer would show.

**The notes and the decoders.** They're drawn, whether they're inside the recording or in a sidecar,
the text file that can go beside it. `render` takes the one that's named after the recording, such as
`capture.annotations.toml` for `capture.tickwave`, and says so. Name any other with `--sidecar`. A
decoder can also come from `-d`, in place of any the recording has, but not together with
`--sidecar`.

**A time, or the time between two.** `--cursor 377.2ms` draws a line there, with the time over it. Give
it twice to mark a stretch, and the figure says how long it is. It takes a note too: `--cursor
@the-first-read` marks where that one starts.

The picture is as tall as its rows need, so to make it shorter, take channels out.

## In a README or on a page

This draws a millisecond of tickwave's example, a debug probe starting an SWD session. You can
[download it](https://escapement-project.github.io/tickwave/fixtures/identify-swd.tickwave) and try
the commands on this page.

```sh
tickwave render identify-swd.tickwave --window 377ms..378ms \
    --width 720 -o figure.svg
```

```markdown
![SWCLK and SWDIO over a debug probe's first reads](figure.svg)
```

`--width` is how wide the picture will be on the page, in CSS pixels. The text is the same size at
any width, so give the width you'll really show it at. Without it you get 960.

An SVG is sharp at any zoom, and has its fonts inside, so it loads nothing else. If your host
doesn't take SVGs, name the file `.png`. A PNG has two pixels for each CSS pixel, or as many as you
say with `--scale`, so give its width in the page too: `<img src="figure.png" width="720">`. A PNG
is also the smaller file if the figure has analog channels. The one of [the supply
rails](#analog-channels) is 297 KB as an SVG and 20 KB as a PNG.

If you'd like a click on the picture to open the recording, [Elements has the line to
write](../../web/README.md#where-scripts-arent-allowed).

### Light and dark pages

An SVG is light on a light page and dark on a dark one, if the page says which it is with
`color-scheme`. If it doesn't say, the figure goes by the reader's system, so on a page that's
always light it still comes out dark for somebody whose system is dark. You can fix that in either
place:

- in the page, with `<meta name="color-scheme" content="light">`, or `light dark` for a page that
  has both;
- in the figure, with `--background white`. It then looks the same to everybody.

A PNG is light, or dark with `--face night`. If you put an SVG's code straight into your HTML, it
takes the page's own colours, by [the variables the elements read](../../web/README.md#styling).

## In a paper

```sh
tickwave render identify-swd.tickwave -d swd \
    --annotation swd/transfer/377095057 \
    --width 85mm --background white -o figure.png
```

Give the width your journal's column has, and put the picture in at its own size. In LaTeX that's
`\includegraphics{figure.png}`, with no width. The names then print at 9.75 pt and the times at
8.25 pt. If you scale the picture, you scale the type too.

It has 300 dots to the inch. If the journal wants more, add `--dpi 600`.

Use a PNG here. Browsers read the fonts inside an SVG, but Typst, Inkscape and `rsvg-convert` leave
them out and set the text in one of your system's.

A box whose label fits neither in it nor beside it is left empty, and there isn't much room in 85 mm.
Draw a shorter stretch, or let the figure go over both columns with `--width 170mm`.

## On a slide

```sh
tickwave render identify-swd.tickwave -d swd \
    --annotation swd/transfer/377095057 \
    --width 640 --scale 4 --background '#1b1f24' -o figure.png
```

On a slide the text has to be larger than on a page. So draw the figure narrow, with many pixels,
and stretch it over the slide. This one is 2,560 pixels wide, with the text twice as large as it
would be at `--width 1280`.

`--background` takes your slide's colour, and the figure is drawn in light or dark, whichever stands
out more on it. Keep the quotes, because a shell takes a bare `#` for a comment. With `--background
none` there's no background at all, and the slide shows through. tickwave can't see what's behind it
then, so add `--face night` if that's dark.

## A decoded bus

Name the decoders with `-d`, one after the other, as [`tickwave
decode`](converter.md#decoding-a-recording) takes them. Each reads the one before it, as in `-d swd
-d adiv5`. [The decoders](decoders.md) says what each one needs.

Each has one row, the one you'd see in the viewer. If something went wrong there, it's marked in red,
with what it was where the words fit. `--unfold swd` draws the decoder's other rows too, as if you'd
opened it in the viewer, if they have something in your stretch. `--unfold all` does that for every
decoder. One that the recording opens with hidden isn't drawn, unless you unfold it. Here's the whole of the recording at the top, with `-d swd --unfold swd`:

![tickwave render's drawing of the whole of swd-wait-runs.tickwave, 1.04 ms: SWCLK shaded as a busy lane, SWDIO's bursts, and SWD's rows. In the first, the transfers are labelled AP or DP where that fits, and one has a red foot. Under it are parts, after ack, and errors with that one again; WAIT runs, holding the run of 40 as "Read AP 0x0C: 40 WAIT in 600 µs, then OK"; and bits, too narrow to show their values](img/render/whole-day.webp)

The transfer with the red foot is a write that the chip answered with a FAULT.

If your notes give a [look to whoever drives a wire](../../ANNOTATIONS.md#roles), its line is drawn in
it, and a key under the wire's name says who is who.

The narrower a box is, the shorter its label, so a figure says more over a shorter stretch. A label
that doesn't fit goes beside its box, if there's room before the next. Once a UART's bytes are too
narrow for their letters, its row says whole lines of text instead. If even the boxes don't fit, the
row is shaded, as it is in the viewer.

`render` decodes the whole recording before it draws, even for a short stretch. For a long capture
that takes a while, so [keep what the decoders found in the
recording](converter.md#writing-the-decode-into-the-recording) first. That's its decode record, and
the figures after that don't have to wait. If there's none, `render` prints the command that writes
one.

A line that several chips take turns to drive is drawn by who's driving it, thinner, heavier or
dashed, as in the viewer. Under the wire's name, a key says which is which.

## Analog channels

An analog row shows its channel's whole range, with a mark at each end. To see a small ripple on a
large voltage, add `--values fit`, and it shows only the range that's in your stretch.

If a sidecar puts [several channels in one row](viewer.md#channels-in-one-row), a figure does too.
Here three supply rails share a scale, and a load's current and power have one each:

![tickwave render's drawing of overlaid.tickwave, the whole 40 ms: under a time axis from 5 ms to 35 ms, the annotation "The load is on" from 10 ms to 25 ms; the Rails row, its key V5 solid and V3 and V1 dashed, on one scale from 1 V to 6 V; the row I / P, its key I and P, each trace's own marks stacked beside its line, 150 mA and 400 mW over 0 mW and 0 mA; and EN in a row of its own](img/render/rails-day.webp)

```sh
tickwave render overlaid.tickwave --width 720 -o rails.svg
```

That recording and its sidecar are in tickwave's repository, beside each other in `web/fixtures`. `--no-overlays`
gives each channel a row of its own again. A very narrow figure has no room for the
short lines beside the marks. The first channel's marks are then the outer ones.

## How long the pulses last

In a long capture of a busy line, one bad pulse is far too narrow to see. `--lengths` draws a second
row under a channel, with a dot for each of its pulses: where it starts, and how long it lasts. High
pulses are dark and low ones grey. A pulse unlike the rest is orange, with how long it is beside it. In
this capture, a relay puts a short spike on a serial line each time it switches:

![tickwave render's drawing of relay.tickwave, the whole 143 ms: LOG's 16 bursts, shaded; under it the lengths row, with marks at 1 µs, 10 µs, 100 µs and 1 ms, the usual pulses in lines from 9 µs to 52 µs under each burst, the pauses between bursts as a dot each at 3 ms, and eight orange dots at 300 ns, all but the last with "300 ns" beside it, each with two more over it among the usual pulses; RELAY, whose eight edges are right under those dots; and FAN, shaded all the way. The time axis over them runs from 20 ms to 120 ms](img/render/lengths-day.webp)

```sh
tickwave render relay.tickwave --lengths LOG --width 720 -o lengths.svg
```

LOG's own row looks the same from end to end. In the row below, the eight spikes are the dots at the
bottom, each over an edge of RELAY. The two orange dots over each spike are what it left of the bit it
fell in. The dots at the top are the pauses between the bursts, and a clock that changes speed would
show as a step.

Each step up the scale is ten times as long. A dot is as dark for one pulse as for a million, so a
single bad one still shows. [`tickwave measure`](converter.md#measuring-times) lists every length there
is.

Which pulses are orange goes by the whole recording, whatever window you draw. On a line of bits, it's
those that last no whole number of bits. On any other, it's a few among many, such as the one pause where a
bus hung. At most 100 high pulses and 100 low ones are marked.

Give `--lengths` once for each channel you want it for. The recording is in tickwave's repository, in
`testdata/look`.

## Persistence views

A [persistence view](viewer.md#persistence-views) lays every occurrence of an event over the others,
so jitter and the odd late edge stand out. `--persistence` draws one of the sidecar's, by its id.

This one shows when the chip changes SWDIO, at every rise of SWCLK where it's the chip that drives
the line. Save it beside the example, as `target.annotations.toml`:

```toml
format = "tickwave-annotations/1.3"
recording_id = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697"

[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[persistence]]
id = "target"
label = "SWDIO where the target drives it, at each SWCLK rise"
anchor = "SWCLK:rise"
around = "-200ns..800ns"
paint = { channel = "SWDIO", role = "target" }
traces = [{ channel = "SWCLK" }, { channel = "SWDIO" }]
```

```sh
tickwave render identify-swd.tickwave --sidecar target.annotations.toml \
    --persistence target --width 720 -o target.svg
```

![tickwave render's drawing of the persistence view "target" of identify-swd.tickwave, from −200 ns to 800 ns around each SWCLK rise the target drives SWDIO at: SWCLK rises at 0 and falls at about 500 ns, and SWDIO's two levels change in a narrow band of strokes just after 0. A rule across the rows marks 0. The key over the rows reads "share of 4,716 occurrences", and the time axis runs from −100 ns to 700 ns](img/render/target-day.webp)

The darker a trace is, the more of the 4,716 occurrences pass there. The table says which stretch
and which channels to draw, so the options for those don't go with `--persistence`.
[Persistence](../../ANNOTATIONS.md#persistence) has everything a table can say.

In an SVG the shade is made of pixels, as many as the PNG would have. If it'll be shown large, give
a higher `--scale`.

## In a build script

- **The same command draws the same file,** byte for byte, so a figure only changes if the
  recording, the command or tickwave does.
- **A file is written whole or not at all.** Without `-o` the picture goes to standard output, as an
  SVG, or as a PNG with `--format png`.
- **It fails if something is wrong,** and says why on standard error. An id that isn't there is an
  error, and so is any mistake in the sidecar you name. One it found by itself is drawn as far as it
  goes, with a warning. So name it in a build. [In a script](converter.md#in-a-script) has
  the exit statuses.
- **If a decoder has to stop part way,** the figure is still drawn, shaded from there on, and
  standard error says why.
- **For many figures of one recording,** write its [decode record](#a-decoded-bus) once, before the
  first.

## How crowded rows are drawn

Where edges come closer together than the figure's pixels, the row is [shaded, as in the
viewer](viewer.md#where-edges-crowd). A figure works the shade out 64 times as finely as the viewer
does. `--oversample exact` reads every edge there is, which takes longer, and `--oversample 1` does
as the viewer does.

## Where next

- [The viewer](viewer.md): what each row and shade means.
- [The converter](converter.md): everything else the command does.
- [Elements](../../web/README.md#the-elements): the recording itself in your page.
- [Sidecar](../../ANNOTATIONS.md): notes, decoders, shared rows and persistence views, if you write
  them by hand.
