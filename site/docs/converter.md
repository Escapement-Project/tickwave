# The converter

`tickwave` is the command-line program for tickwave recordings. These are its commands:

- `convert` turns a capture from Saleae Logic 2, sigrok, a VCD file or a CSV file into a recording.
- `merge` puts several recordings on one time axis.
- `info` describes a recording, and with `--drift` measures how far two instruments' clocks drift apart.
- `open` shows a recording in your browser, served from your computer.
- `viewing` says what the viewers you have open show, for a program that works beside you.
- `verify` checks a recording against the capture it came from, or on its own.
- `annotations check` checks a recording's sidecar of annotations, the decoded items it and a page cite, and the persistence views a page shows.
- `bundle` writes a copy of a recording with its sidecar inside.
- `decode` runs protocol decoders over a recording, and writes their decode record into it.
- `render` draws a window of a recording, or one of its persistence views, as an SVG or a PNG, which [Rendering a figure](render.md) covers.
- `export` writes a recording, or a part of one, as a VCD or a sigrok session file.
- `chart` writes the data that a page's chart draws, from annotations in recordings' sidecars, as [Charts from recordings](../../CHARTS.md#charts-from-recordings) describes.
- `repair` finishes a recording cut off before its end.
- `recut` writes a recording that a recorder flushed often again, in blocks of the usual size.

[The Open page](https://escapement-project.github.io/tickwave/open.html) converts and merges in a browser too, on the same code. `tickwave help`, or `--help` after any command, lists the options.

A command's status lines go to standard error. With `-v`, each has the time and a level in front, such as `2026-12-22T14:06:12.770716Z  INFO tickwave:`, and a command that makes a recording also gives its blocks, its content id and how long it took.

A command writes its output whole, or leaves what was there as it was. Where it replaces a file, it says so. It refuses to write to a file you have made read-only, to a file it reads, and to anything that isn't a file, such as `/dev/stdout`. Only `render` and `export` take `-o -`, for standard output. Two commands can update the recording they read: `decode --record`, and `bundle` with that recording as its output. If another recording takes that one's place meanwhile, they stop and leave it alone.

## Getting it

Each [release](https://github.com/Escapement-Project/tickwave/releases) comes with the program, viewer included, for Linux on x86_64, macOS on Apple silicon and Windows on x86_64. [Getting started](getting-started.md#install-tickwave) names each archive.

The release's `SHA256SUMS` lists each archive's SHA-256 digest, so you can check the one you downloaded. On Linux, with `SHA256SUMS` beside the archive:

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

```text
tickwave-vX.Y.Z-x86_64-unknown-linux-musl.tar.gz: OK
```

[Building and testing](../../README.md#building-and-testing) shows how to build it yourself. The program only carries the viewer when it's built with the `viewer` feature, after the web build. Without the viewer, `tickwave open` and `--open` refuse, and say how to build it.

## Converting a capture

`tickwave convert` reads four kinds of capture:

- `saleae`: Saleae Logic 2's binary export, version 0 or 1, which is a directory with one file for each channel.
- `sigrok`: a sigrok session file (`.sr`), as PulseView, sigrok-cli and verge write them.
- `vcd`: a value change dump (`.vcd`), as simulators and others write them.
- `csv`: a table of text (`.csv`) with a column of times, as oscilloscopes, Logic 2 and many other tools export.

The converter doesn't read Logic 2's own `.sal` files, because Saleae doesn't document that format and may change it. So export the capture from Logic 2 first: click Options at the bottom right, then Export Raw Data, and choose the binary format.

The converter writes the recording beside its destination first. Then it decodes what it wrote and compares it with the capture, edge by edge and sample by sample. Only a recording that matches takes its place, and if the two differ, nothing is left behind.

### From a Saleae export

Name each channel you want with `--channel`: the export's file name without `.bin`, then the channel's name. Channels you don't name stay out.

```sh
tickwave convert saleae identify-swd/ --channel digital_3_0=SWCLK --channel digital_3_1=SWDIO \
    --title identify-swd -o identify-swd.tickwave
```

It reports the file it wrote: how many channels it holds, how long it is and its size.

```text
identify-swd.tickwave: 2 channels, 0.523583100 s, 5 kB
```

An export's files can record different rates. A Logic MSO writes its analog files at the scope's rate, 25 MS/s say, beside digital files timestamped at 1 GHz. The recording then ticks at the fastest of the rates, and each analog channel's samples sit a whole number of ticks apart: 40 ticks at 25 MS/s. That needs the fastest rate to be a multiple of every other one. Where it isn't, the converter refuses the export and names both files. Convert them separately, then join the two recordings with `tickwave merge --align` ([Merging recordings](#merging-recordings)).

Logic 8, Logic Pro 8 and Logic Pro 16 write version 0 of the export, and its digital files don't record the sample rate. The converter infers the rate from the edges of every digital file in the export, named or not: it takes the lowest rate that divides 1 GHz and puts every edge on its grid, each on a tick of its own. If you name an analog channel, the rate is also a multiple of the rate its file records. With many edges, that's the capture's rate. With only a few, it can come out lower, and the recording then claims coarser timing than the capture had, never finer. An export with no edges has no rate to infer.

You can give the rate with `--rate`, in hertz with an optional k, M or G, such as `--rate 50M`. The converter refuses a rate that puts an edge off its grid, and one that isn't a multiple of every rate the export's files record. But it can't catch a rate higher than the capture's, and the recording would then claim finer timing than the capture had. The recording says whether its rate was inferred or given.

So use `--rate` for a version 0 export whose rate you know, and give the rate the capture ran at. It matters most for an export with few edges, whose inferred rate can come out low. If you don't know the rate, leave `--rate` out rather than guess, because a guess that's too high passes the check, and the recording then claims finer timing than the capture had. A version 1 export records its rates, so it needs no `--rate`.

### From a sigrok session

```sh
tickwave convert sigrok session.sr -o session.tickwave
```

Without `--channel`, every enabled channel goes in under its own name. With it, only the channels you name go in, as `--channel <probe name>=<name>`.

### From a VCD file

```sh
tickwave convert vcd dump.vcd -o dump.tickwave --channel top.dut.clk=CLK
```

Without `--channel`, every signal goes in, named by its scope path. With it, name each signal by its scope path.

A bus goes in as a channel for each of its bits, named by the bit's index: `top.dut.data[7]` for bit 7 of `data[7:0]`. A recording holds at most 4,096 channels, so name the ones you want from a large dump. Real signals, strings and events are skipped, and the converter says so.

A level that's neither 0 nor 1, such as the `x` a simulator starts with or a `z`, is unknown, and the channel has a gap there. VHDL's weak `L` and `H` count as 0 and 1. A signal that's never 0 or 1 is skipped.

To convert an FST file, write it as a VCD first, with GTKWave's `fst2vcd`.

### From a CSV file

```sh
tickwave convert csv scope.csv -o scope.tickwave --channel "CH1=VBUS"
```

The table is the first line whose first filled cell is a number, with another number or level after it, and every line after it. Commas, semicolons or tabs part its cells, and between semicolons or tabs a number can have a decimal comma. The line before the table names its columns, and a line of units can come between. The times are in the column headed `Time`, or in the first one. The header has to say their unit, as in `Time [s]`, `Time (ms)` or `time_ns`, unless it's `Time` alone, which counts as seconds. A table without a header or a unit of time is refused. When the converter can't read a table, it names the row and column that stopped it, counting rows as a spreadsheet does.

Without `--channel`, every column goes in under its header, without the unit in brackets after it. With it, name each column by its header, again without the unit. A column becomes one of three things:

- One that holds only 0, 1 and `X` is a digital channel, whether it has a row for each sample or only where a level changes. An `X` is a gap. At an empty cell the level holds, up to the last row that gives one. If its header gives a unit, such as `V`, it's analog.
- One that holds other numbers is an analog channel. Its samples are the rows it has a number in, so two channels in a table can have different rates. They have to lie evenly in time, because a recording has no other kind of analog channel.
- Any other column is skipped, and the converter says why.

A recording claims no finer timing than the file does: one tick is one unit in the last decimal place of the times, down to 1 ps. If those times were rounded, as at 48 kHz in microseconds, the converter takes the simplest sample period that puts every sample within a tick of the time its row gives. The recording starts at the first row, and ends one tick after the last or where the last sample does. Values are stored exactly as they're written.

A capture's own binary format, where the converter reads it, is faster to convert and says more about the capture, such as its sample rate. From Logic 2, prefer the binary export.

### Analog channels

Where a capture's analog values are the instrument's integer codes, the converter stores the codes, and the scale that turns them back into values. It first checks that every sample comes back exactly. Otherwise it stores the values as 32-bit floats. A CSV file's values are stored as whole numbers of the largest decimal step that gives them all, or as 64-bit floats if they have too many digits for that. A readout shows a coded value to the place of one code step. A value stored as a float has no step, and reads to four significant figures.

A capture doesn't state the step, so the converter takes the largest one that gives every value in the channel's whole capture, also where you keep only part of it. That's the instrument's own resolution, unless the channel holds only a few values that lie further apart. A channel that holds one value throughout, such as a steady supply rail, shows no step, so it's stored as floats.

If the source doesn't state a channel's unit, give it with `--unit <name>=<unit>`, such as `--unit A0=V`.

### A current, a power or a difference

An analyser records volts, also where the volts come from a current sensor. Say what the sensor's output stands for, and the recording has the current as a channel of its own, in amps. Here the amplifier gives 100 mV for each mA, and 3 mV when no current flows:

```sh
tickwave convert saleae wakeups/ --channel analog_0=VSENSE --sensor I=VSENSE:100mV=1mA,0=3mV -o wakeups.tickwave
```

It works for any sensor with a straight line between its output and what it measures, such as a pressure or temperature sensor: `--sensor T=VTEMP:10mV=1C,0=500mV`. Leave out the `,0=…` where the output is 0 at 0.

`--power P=VDD,I` multiplies a voltage by a current, and the current can be a sensor's reading you add in the same command. `--difference D=VP,VN` takes the second channel from the first, for example the two sides of a differential line. A power needs a channel in volts and one in amps, a difference two channels in the same unit, and each needs both channels sampled at the same times.

The volts stay in the recording as they were captured, and the file stores the rule beside them instead of a second set of samples. So you can always check it against what was recorded, and the file grows only by what a zoomed-out view draws from, 7 % in this example. You read and measure it like any other channel, including the charge or energy over a span. A program made for tickwave 0.3 or older opens the recording too, but can't show a sensor's reading, or a power worked out from one.

### Moving and trimming channels

`--offset <name>=<time>` moves a channel along the time axis, later when the time is positive, so `--offset SWDIO=-40ns` moves SWDIO 40 ns earlier. Use it to correct a known delay in a channel's path, such as a longer probe lead. The time has to be a whole number of the capture's ticks.

`--keep <name>=<from>..<to>` keeps only that part of a channel, in the capture's time before any move: `--keep SWCLK=1.2ms..9.8ms`. Without a name it keeps that part of the whole capture, every channel: `--keep ..2.6s`. A channel you also name keeps its own part instead. Leave out either end to keep from the start or to the end. Give both ends a unit, or neither: `1..2ms` is refused, and only `0` goes with either.

Here `<name>` is the name the channel takes in the recording, and it ends at the last `=`, since a name can hold one. A time is ticks or a decimal with a unit, as a sidecar writes it. The recording says how far each channel was moved and, for every channel, where it holds the capture's data, so nobody takes a move or a cut for what the instrument recorded. A recording with a channel moved or trimmed starts where its earliest kept data does. Every edge and sample in the part you keep stays where it was, and an analog channel starts at the cut itself, whether or not a sample falls there.

### Options every conversion takes

| Option | Does |
|---|---|
| `-o`, `--output <file>` | where to write the recording |
| `--title <text>` | the recording's title, which a view shows; without one, a view shows the file's name |
| `--meta <key>=<value>` | free metadata, such as `--meta firmware=verge`, as often as you like |
| `--sensor`, `--power`, `--difference` | add a channel worked out from others ([above](#a-current-a-power-or-a-difference)) |
| `--offset <name>=<time>` | move a channel, later when the time is positive (above) |
| `--keep [<name>=]<from>..<to>` | keep only that part of a channel, or of every channel (above) |
| `--level <n>` | the zstd compression level, 19 by default |
| `--block-kib <n>` | how much decoded data each of a channel's blocks aims to hold, 1024 KiB by default and at most 2048 |
| `--open` | open the recording in your browser once it's written, as [`tickwave open`](#opening-a-recording) does |

A block holds one channel's edges or samples over one stretch of time, and it's the smallest piece of a channel's data a viewer fetches. Smaller blocks mean less waiting for a narrow view of a long capture, but a larger file. So use a smaller `--block-kib` for a long capture that pages show mostly in short insets, where each inset then fetches less, and keep the default otherwise.

Every command that reads a recording takes `--max-decoded-mib <n>`, the most it decodes from one block, 64 MiB by default. A recording that needs more is refused, just as a page's viewer refuses it unless the page sets a larger limit. A block at the largest `--block-kib` stays under the default.

### How times become ticks

Every edge in a recording lies on a whole tick from the capture's start, and one tick is the source's resolution. A Saleae export's times become ticks by `round((t − begin) × rate)`. Rather than move an edge, the converter refuses an export with an edge more than 0.01 of a tick off that grid. An analog file whose begin sits off that grid keeps the offset as its samples' phase, to a thousandth of a tick, so each sample keeps its place between two ticks. An analog file can begin before the digital channels. The recording then starts the fewest whole ticks earlier that put its first sample at or after tick 0, and every edge moves later by those ticks, exactly. Until a digital file begins, its channel's level is unknown, and the recording says so.

## Converting in a browser

[The Open page](https://escapement-project.github.io/tickwave/open.html) converts a capture without installing anything. Open the capture there as [Opening a recording](viewer.md#opening-a-recording) says, and the page converts it at once, every channel under the capture's own name, and shows it in a view.

Beside the view, the page lists the capture's channels with the options a command line takes: the channels to take and their names, units, a title, metadata, the zstd level, the block size, and for a version 0 Saleae export, `--rate`. Leave the rate empty to infer it, as the command line does without `--rate`. Take none clears every channel, so you can tick the few you want, and Take all ticks them all again. A name you type shows in the view and its decoder dialog's channel choices as you type it, and Save writes it into the recording. Channels, in the page's bar, puts the list away and brings it back. If an analog channel has no unit in the capture, the page says so over the list, and you type one under Unit. Over the view, the page says how each analog channel is stored: exactly, as the capture's whole-number codes, or as 32-bit floating point.

To see a sensor's volts as what it measures, press Add a channel worked out from these, under the list. Choose the channel, say what its output stands for, such as 100 mV for 1 mA, and give the new channel a name. It shows in the view right under the one it's from. The same form adds a power or a difference, as [`--power` and `--difference`](#a-current-a-power-or-a-difference) do. The page converts the capture again to add the channel, so on a large capture that takes as long as opening it did. Remove, in the channel's row, takes it off again.

![The Open page on identify-swd's Saleae export, converted: Save identify-swd.tickwave, the view of SWCLK and SWDIO, each with a grip at the left of its name, and beside it the list of the export's channels, each with its name and its Time. digital_3_0 is named SWCLK and digital_3_1 SWDIO, and digital_3_2, with 0 edges, is left out](img/converter/convert-day.webp)

In the view, a grip at the left of each row's name moves its channel. Drag it sideways to move the channel in time, as `--offset` does, or up or down to change its row. Zoomed in far enough to show edges, a channel you drag to within a few pixels of another row's edge puts its own nearest edge on it; hold Alt to move it freely. The bars outside the ends of a channel's data trim it, as `--keep` does, and the part left out fades. Escape, or Clear under the view, takes back the trim you just made. Trim every channel to the selection, in the menu beside Save, keeps the part of each channel you selected. With a grip or a bar focused, the arrow keys move it.

[![The view of the export's SWCLK and SWDIO: SWDIO's grip, at the left of its name, dragged sideways to move SWDIO later, then the bar at the start of SWCLK's data dragged in, and the part of SWCLK left out fading](img/converter/shape-day.webp)](img/converter/shape-day.mp4)

A channel's Time in the list shows its move and trim, and takes them typed too, as times such as `-40 ns`. A move takes the channel's trim with it, so you can move and trim in either order. The view always shows all of the capture, so a trim can be undone, and the bar says how much of it Save writes.

Save keeps the recording. With nothing changed, that's the capture as converted; otherwise Save first converts the capture again with the list's settings. The recording saved then opens, and you can edit its annotations. Save keeps those too: press it again, and the file it gives holds what you've added since. The file opens on the stretch of time the view showed when you pressed Save, in any viewer and in [`tickwave render`](render.md). Shape again, in the menu beside Save, goes back to the capture, with the settings as they were.

To set up the next capture the way you set up the last one, choose Use the setup of a recording… from the menu beside Save, and pick the recording you saved. The capture takes the names, units and order of its channels, and its decoders in place of any it has. It goes by the instrument's own name for each channel, such as `digital_3`, and the page says how many it knew. A channel that recording opens without is hidden in the one Save writes too. Moves, trims and notes stay behind, since they belong to one capture.

Edit annotations works on the capture too, before you save it, with the notes in the list's place until you stop editing. A note on one channel moves with that channel, in the view and when saved, and a note on no channel, or on several, stays where it is. Save puts the notes in the recording it writes, and the decoders you added on the capture too, reading the channels by their new names. You get one file, which opens with its notes and decoders anywhere, as [`tickwave bundle`](#bundling-a-sidecar-into-its-recording) writes it. For a page that keeps the sidecar beside the recording, Download the sidecar, in the menu beside Save, gives it alone once the recording is saved. A note outside what its channel keeps still goes in, and the page says how many do. Notes that would land outside the recording, notes on channels you didn't take, names of decoded items, and decoders reading a channel you didn't take are left out, and the page says how many. Shape again brings the notes back with the capture.

Decoders on the capture read its channels moved, as the view draws them and as the recording Save writes holds them. They start again once a move settles: when you let go of a grip, release an arrow key, or type a channel's Time. The panel, its dialog and the decoders as you set them stay. A decoded item's citation follows its channels' ticks, so an item selected on a channel you moved goes, and the panel says why. A persistence view reads the capture as converted, so it folds nothing while any channel is moved, and says why.

For a Saleae export, the page first checks that every edge sits on the sample grid, in order. Then it goes through the capture twice: once to look for exact integer codes in each analog channel, and once to encode.

The page runs the converter's own code, compiled to WebAssembly, so the same capture and settings give the same file, byte for byte. It stores channels in the order it lists them, which for a Saleae export is by file name, numbers in order, until you move one. A command line that names the same channels in that order, with the same moves and trims, makes the same file.

Add…, in the page's bar, takes another to merge with the one shown, and its menu takes an export's folder, as [`tickwave merge`](#merging-recordings) does. Drop it on the view or choose it: a `.tickwave` recording with its sidecar's files, a capture, which converts whole first, or a `.zip` of either. The view then shows them all on one time axis, each recording's rows under its name. Save the merge before you add a decoder, as the page decodes one file.

To line a recording up with the others, drag the grip by its name sideways to move the whole recording in time, as `--align` does. While you drag, its alignment shows beside the pointer. An edge of it lands on another recording's edge within a few pixels as you drag, and within 24 pixels when you let go; hold Alt to move it freely. Hold the pointer at the view's edge, or past it, and the view scrolls that way, taking the recording with it. The list gives each recording a head with its alignment, which takes a time typed too, and Remove. A channel's own grip and bars work as they do for one capture, but a channel's own move lands on a whole number of its own instrument's ticks, as Save writes it. An alignment takes any tick of the merge. Save merges the recordings with the list's settings and opens the result, and the page says what the merge carried, left out or renamed.

The capture stays in the browser. The page reads a Saleae export a slice at a time, so the export can be larger than the 4 GiB WebAssembly gives the converter. A sigrok file is read whole, and a VCD file's edges and a CSV file's values are all held in memory, so these have to fit. And the page converts on one thread, where the command line uses every core, so a large capture takes longer.

## Merging recordings

```sh
tickwave merge analyser.tickwave probe.tickwave -o both.tickwave
```

```text
both.tickwave: 2 channels, 9.029020000 s, 9 kB
```

`merge` puts several recordings on one time axis, such as a logic analyser's beside a probe's own stream from the same target. A capture goes through `tickwave convert` first. Every channel of every recording goes in, in order, under its own name, and a channel whose name an earlier recording took is named after its file as well, as `probe/CLK`.

The merged recording ticks at the least common multiple of the recordings' tick rates, so 500 MHz and 96 MHz merge at 12 GHz, a tick of 83 ps. Where that rate would need a number past 2^53, it ticks at the fastest recording's rate instead. Each channel keeps its own instrument's ticks, and the merged recording states where each instrument's ticks lie on its time axis. Nothing is resampled: every edge and sample keeps its time. A reading still keeps to the tick of the recording it reads, so it never shows more digits than that recording carries.

The recordings share no clock, because none of the captures tickwave reads records the time of day it started. So each recording starts at the merged recording's start. `--align <n>=<time>` moves recording `n`, counting from 1, later when the time is positive, to line it up with the others, on an edge both instruments saw, say. The time is a decimal with a unit, or a whole number of the merged recording's ticks. Those ticks are at the rate the merge picks, so a time with a unit says the same thing whichever rate that is. It has to lie within a hundredth of one of those ticks, or the merge refuses it. But where they're over 100 times as fine as the fastest recording's, the time goes to the nearest one, since no instrument there could tell the difference. The merged recording states an alignment as a claim, as it does a move.

Instruments' clocks drift apart. At 20 ppm, an alignment by one edge stays within one tick of a 96 MHz clock for about half a millisecond either side of the edge, and within 10 µs for about half a second. `--stretch <n>=<ratio>` lengthens recording `n`'s ticks to make up for it, as a ratio such as `1001/1000` or a change such as `+20ppm`. A stretch above 1 says the recording's clock ran slow. The merged recording states the stretch on the recording's sources, as a claim. What a stretch leaves is the clocks' wander.

Two marks give both at once: `--align <n>=<x>@<y>,<x>@<y>`. Each mark is an event both instruments saw, with `x` its time in recording `n`'s own time and `y` its time on the merged recording's axis, both with a unit. A number without one is refused, unless it's 0. For a recording left unaligned, the axis time is that recording's own time. The first mark gives the alignment, and the time between the two gives the stretch. So `--align 2=1s@1.0016s,9s@9.0024s` puts the probe's own 1 s at 1.0016 s and its 9 s at 9.0024 s, which is a stretch of 1.0001, with its tick 0 1.5 ms in. The stretch is out by each mark's error over the time between them, so take the marks far apart. The merge takes the simplest ratio within that error, with each `x` good to one tick of recording `n`'s coarsest instrument and each `y` to one merged tick.

A mark has to be an event the instruments can't confuse with another. A periodic signal, such as a 100 Hz marker, lines up equally well at every whole number of its periods, so an alignment on one of its edges can be off by a period, and nothing in the recording says so. Align on an aperiodic mark, such as a burst, a reset or a single pulse, and use the periodic signal to measure the drift.

`--anchor` finds the event in each recording for you, so there's no time to work out by hand. Each recording after the first moves so its anchor lands on the first recording's anchor:

```sh
tickwave merge run1.tickwave run2.tickwave run3.tickwave --anchor @trigger -o runs.tickwave
tickwave merge pair.tickwave mso.tickwave --anchor 1=DIO3:rise@1.2s --anchor "2=digital 3.0:rise@0.8s" -o both.tickwave
```

An anchor is either an annotation or an edge. `@<id>` is the start of the annotation with that id in the recording's sidecar, bundled or beside it. It can be one written by hand, a decoder's line, or an alias of a decoded item, found as [`annotations check --decode`](#checking-what-a-sidecar-decodes) finds it. `<channel>:rise` or `<channel>:fall` is that digital channel's first rising or falling edge. Add `@<time>` to take its first one at or after that time instead. The channel goes by its name in that recording, and the time is in that recording's own time, before any move. A channel's name may hold a colon, since the anchor splits at its last one. A bare `--anchor` gives every recording the same anchor, and `--anchor <n>=<anchor>` gives recording `n` its own in its place. That's what the second example needs: each instrument names the marker line differently, and each time falls just before that recording's single pulse, so the anchor is the pulse and not an edge of the periodic marker.

The first recording needs an anchor whenever another has one, and a recording takes an anchor or `--align`, not both. An anchored recording's `--stretch` still applies. The anchors land on the same merged tick, each where the merge puts that edge or that annotation's start. The merged recording states each move as a claim, as it does an alignment.

`--overlay` sets up the overlays for runs you merged. For each name that two or more recordings give an analog or derived channel, it writes an `[[overlay]]` table that draws every recording's copy in one row. They share one scale where they're in one unit, and each has its own otherwise. The merged recording's sidecar then goes beside it, not inside it: `<name>.annotations.toml` holds the overlays, and the annotations that came with the recordings sit in their generators' files next to it. Open the merged recording and you see both. `merge` won't overwrite any of those files. Where the recordings share no such name, there's nothing to overlay, so `merge` says so and keeps the annotations inside the merged recording, as it does without `--overlay`. A sidecar holds 64 overlays at most, so past that it writes the first 64 and says so.

| Option | Does |
|---|---|
| `--channel <n>:<name>[=<new>]` | take channel `<name>` of recording `n`, named `<new>` if given. A recording with no `--channel` gives every channel |
| `--align <n>=<time>` | move recording `n`, later when the time is positive |
| `--align <n>=<x>@<y>,<x>@<y>` | place recording `n` by two marks, which give its alignment and its stretch |
| `--stretch <n>=<ratio>` | lengthen recording `n`'s ticks by a ratio `a/b` or a change such as `+20ppm` |
| `--anchor [<n>=]<anchor>` | move every recording, or recording `n`, so its anchor lands on the first recording's: `@<id>`, or `<channel>:rise` or `<channel>:fall`, then `@<time>` if given |
| `--overlay` | overlay each analog or derived channel name the recordings share, in a sidecar beside the merged recording that holds its annotations too |
| `--offset <name>=<time>` | move a channel, later when the time is positive, by a whole number of its own instrument's ticks |
| `--keep [<name>=]<from>..<to>` | keep only that part of a channel, or of every channel, in its own recording's time before any move |
| `--unit <name>=<unit>` | an analog channel's unit |

Here `<name>` is the name the channel takes in the merged recording, up to the last `=`. `-o`, `--title`, `--meta` and `--open` work as they do for a conversion. Each recording's own title and metadata stay with its sources, where `tickwave info` and the Open page's details list them.

A merge copies each channel's blocks as its recording holds them, already compressed, rather than compressing them again. It encodes a channel again where it can't copy it: the channel is cut, stretched or moved by part of one of its recording's ticks, it has a gap or a break, or its recording's ticks aren't a whole number of the merged recording's. `--level` and `--block-kib` apply to those channels alone. Either way the merged recording holds the same edges and samples.

A recording's generated annotations come with it, from its decoders' files, bundled or in a sidecar beside it. Their times move with the recording, and each stays on the edges it marks. One goes along where `--offset` moves the channel it measures, or all its channels alike where one instrument recorded them. [ANNOTATIONS.md](../../ANNOTATIONS.md#merging) gives the rule, and says how their names follow the merge's. The roles they paint with come too. `merge` names any it leaves out for breaking a rule in their own recording. Annotations written by hand don't come, since their times are the recording's own, and `merge` says how many it left out. A derived channel, such as power from a current and a voltage, comes as long as both its channels do, moved and trimmed alike.

A sidecar only goes with the recording it was made for. If you convert a capture again with other settings, the sidecar beside it still names the old recording, and its times may no longer fit. `merge` then leaves the sidecar out, says so with both ids, and merges the recordings without it. To bring its annotations along, run their decoder on the new recording, and give the hand-written file the new `recording_id`.

A channel's move is in its own instrument's ticks, since that's where its edges and samples sit: a whole number of them, or a time with a unit within a hundredth of one.

[`tickwave verify`](#checking-a-recording-against-its-capture) checks a merged recording against the recordings it merged. It goes by what the merged recording states, not by the options it was given.

## Looking at a capture you don't know

`tickwave look` says what each channel does and what stands out. Start there when somebody sends you a capture, or when an agent has to find its way in one:

```sh
tickwave look bench.vcd
```

```text
bench.vcd: 142.894399 ms, 3 channels, ticks of 1 ns, blake3:6b0d4746ba8bab0d811a1bbea7eeb172e117fc938434a5684c39aa648077e1c6
Times are from the capture's start.

LOG: starts high, 6,576 edges from 1 ms to 141.894399 ms, high 64.6 % of the time
  pulses, nearly all multiples of 8.681 us: 8.681 us × 3,888, 17.36 us × 1,696, 26.04 us × 608, 34.72 us × 156 and 6 other lengths
  16 bursts 3.106 ms apart, all alike: 410 edges in 5.894 ms, the first from 1 ms
RELAY: starts low, rises at 10.714461 ms, falls at 28.714461 ms, rises at 46.714461 ms, falls at 64.714461 ms, rises at 83.05302 ms, falls at 101.05302 ms, rises at 119.05302 ms, falls at 137.05302 ms
FAN: starts low, 3,458 edges from 0.003 ms to 141.867909 ms, high 49.7 % of the time
  pulses: 41.04 us × 3,457

Unlike the rest
  LOG: 24 pulses that last no whole number of 8.681 us, in 8 places: 10.715161 ms, 28.715161 ms, 46.715161 ms, 64.715161 ms, 83.05372 ms, 101.05372 ms, 119.05372 ms, 137.05372 ms
    All 8 lie within 700 ns of an edge of RELAY, 700 ns after it at the median. RELAY has 8 edges
    The edges of FAN come no nearer than chance would have them

Reads as
  UART, LOG, without a decoding error from 0 ms to 80 ms: 612 bytes, at 115,200 baud by its pulses
    tickwave decode bench.vcd -d uart:line=LOG,baud=115200 --list

What wasn't looked at
  Protocols other than UART, SWD, I2C and CAN weren't tried. `tickwave decoders` lists what there is

Next
  every burst and length of one channel:
    tickwave look bench.vcd LOG
  a picture of the first odd place:
    tickwave render bench.vcd --window 10.6ms..10.81ms -o look-1.png
```

This capture was made for the example. A relay's edges put short spikes on a serial line.

- **Each channel** comes first. `8.681 us × 3,888` is 3,888 pulses of that length. An analog channel has the levels it keeps to and its bursts.
- **Which follows which** names a channel whose edges come right after another's, as data does after its clock. Nothing does here.
- **Unlike the rest** has the pulses and bursts that don't fit in with the others, and the channels whose edges are beside them.
- **Reads as** has each protocol that a decoder read without an error, and the command that lists what it says. It tries a few stretches of a busy channel, so the rest of it can still hold errors.
- **What wasn't looked at** has what it left out, such as the times for which nothing was recorded.

What it can't tell, it leaves out. If nothing stands out, there can still be a fault.

Name channels after the file to see only those, with every length and burst. `--window 8ms..27ms` looks at a part. The times it prints go into `--window` as they are, for `look` and for `render`. `--json` prints one object for a script, with its times in the recording's ticks. Its `tickwave` key is the version that wrote it, since another version may find other things and name them otherwise.

## Describing a recording

```sh
tickwave info identify-swd.tickwave
```

```text
identify-swd
0.523583100 s at 1000000000/1 ticks a second, 2 channels, blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697
  source 0: saleae-binary-1 at 1000000000/1 ticks a second, its tick 0 at 0: digital_3_0.bin, digital_3_1.bin
  SWCLK        digital, 15286 edges, starts 1, known to 0.523583070 s (digital_3_0)
  SWDIO        digital, 1874 edges, starts 1, known to 0.523583100 s (digital_3_1)
0.005 MB: footer 867 bytes, 2 blocks of 1424-1727 bytes, median 1727
  SWCLK        overview strip at 2^21
  SWDIO        overview strip at 2^24
```

Times are in seconds to one tick, here a nanosecond, and never have more digits than the recording carries. Where the recording holds only part of a capture, a line below the source says which: `holds 0.250000000 s to 0.400000000 s of the original`. Each channel has an overview of its own, which a view draws from when it's zoomed out: levels of buckets of 2^n ticks, from finer ones in the file to the strip in the footer. Where a channel has gaps, its line says how many and for how long its level is unknown, such as `known to 0.010000 s but for 2 gaps, 0.009800 s in all`. An analog channel's line counts its breaks and the samples lost before the first sample, at the breaks and after the last. `--json` prints the header, each channel's gaps or losses and the block statistics as JSON, for a script. `info` reads the recording's footer, at its end, and its index a page at a time, so it holds little however large the recording.

`info`, `look`, `decode` and `render` also take a capture as it is: a sigrok session, a VCD file, a CSV table or the folder of a Saleae export. They convert it in memory as `convert` would with no options, write nothing, and give the `convert` line that keeps the recording:

```sh
tickwave info capture.sr
```

They go by what the file holds, not by its name. `decode --record` and `--check` need a recording, so they refuse a capture.

For a merged recording, `info` lists each instrument's source, with how many of the merged recording's ticks one of its ticks lasts, and any stretch. Where two instruments may have recorded the same periodic signal, such as a marker line, it says that `--drift` measures the drift between their clocks. `tickwave info --drift` decodes the whole recording for it. In this example, an analyser at 1 GHz and a probe at 100 MHz both recorded a 10 ms marker, in two VCD files made for this example. The probe's clock ran 1,000 ppm fast, so it measured each period as 10.01 ms:

```sh
tickwave info --drift both.tickwave
```

```text
9.029020000 s at 1000000000/1 ticks a second, 2 channels, blake3:bf6d9b174fd87fdec0b2bd6811a2a82e032365ccc80a9d1e12da322df24115a9
  source 0: vcd at 1000000000/1 ticks a second, its tick 0 at 0: analyser.vcd
  source 1: vcd at 100000000/1 ticks a second (10 of the recording's ticks each), its tick 0 at 0: probe.vcd
  analyser.MARK digital, 1800 edges, starts 0, known to 9.020000000 s (analyser.MARK, source 0)
  probe.MARK   digital, 1800 edges, starts 0, known to 9.029020000 s (probe.MARK, source 1)
0.009 MB: footer 1030 bytes, 2 blocks of 3210-4057 bytes, median 4057
  analyser.MARK overview strip at 2^28
  probe.MARK   overview strip at 2^28
drift: analyser.MARK (analyser.vcd) against probe.MARK (probe.vcd): +1000.0 ± 0.0 ppm, the stretch that would make the first tick as the second does, `--stretch 1=+1000.0ppm` in the merge; periods 10.000000 ms and 10.010000 ms over 900 and 900 rises, 0.5 µs and 1.5 µs rms off a straight line
```

`--drift` fits each such channel's rising edges to a line. A missed pulse counts as a period with no rise in it, not as one period twice as long. It compares two channels from different instruments whose periods agree within 1 %, and only reads channels of at most 2^20 edges. Their periods' ratio is the drift, given as the stretch that would make the first instrument tick as the second does. Each is named by its file. If you merge again with the `--stretch` it gives, the drift is gone. A merge of three or more doesn't say which recording each instrument came from, so there `info` leaves the option out, and [`verify --against`](#checking-a-recording-against-its-capture) gives it. On a recording that's already stretched, the drift is what the stretch leaves, and neither gives an option, since it would replace that stretch. The rms is each channel's wander about its line.

## Opening a recording

```sh
tickwave open identify-swd.tickwave
```

```text
identify-swd.tickwave: with its sidecar identify-swd.annotations.toml, 695 annotations
http://127.0.0.1:41433/open.html?src=432ea68a447c7c80eb7d150b9265200e/identify-swd.tickwave&annotations=432ea68a447c7c80eb7d150b9265200e/identify-swd.annotations.toml&save=432ea68a447c7c80eb7d150b9265200e/identify-swd.annotations.toml&local
serving the viewer until Ctrl-C
```

`open` shows the recording in your browser, on [the Open page](https://escapement-project.github.io/tickwave/open.html), with its sidecar's annotations. A page can't read a file from your disk, so `tickwave open` serves the recording and the viewer itself. It serves them to your own computer only, at 127.0.0.1, and from your disk it only serves the recording, its sidecar and the files the sidecar includes. The viewer reads the recording as you move through it, so `open` keeps serving until you stop it with Ctrl-C.

It takes the sidecar beside the recording by its name, `identify-swd.annotations.toml` for `identify-swd.tickwave`, and `--sidecar <file>` names another. It checks the sidecar first and lists any problems, and the viewer then shows the recording without its annotations. A recording cut off before its end is refused, and `tickwave repair` finishes it.

It prints the viewer's address and starts your browser on it. `--no-browser` only prints the address, for a browser you start yourself. `--port <n>` serves on that port, where otherwise the system chooses one.

`--at <id>` opens the view at an annotation, by its id, or at a decoded item, by its citation, such as `swd/read/377094557`. `--window <start>..<end>` opens it over a span, both ends in ticks or both with time units, such as `377ms..378ms`. `--persistence <id>` opens it on the sidecar's persistence view of that id, in place of the plot ([Persistence views](viewer.md#persistence-views)). The page takes them in its address as `annotation`, `window` and `persistence`.

The page can [edit the sidecar's annotations](viewer.md#editing-annotations) and save the file back beside the recording. A recording with no sidecar gets one on the first save: `identify-swd.annotations.toml` for `identify-swd.tickwave`. The page won't save over a sidecar that changed on disk after the page read it, or over one with problems.

A conversion opens its recording the same way with `--open`, once the recording is written, and `--port` and `--no-browser` go with it:

```sh
tickwave convert sigrok capture.sr -o capture.tickwave --open
```

To start the native viewer instead:

```sh
tickwave open --native capture.tickwave
```

It starts the separate program `tickwave-viewer`, so put that beside `tickwave` or on PATH ([Getting
it](native-viewer.md#getting-it), in the native viewer's guide). The command returns once it starts
the app. `--sidecar`, `--at`, `--window` and `--persistence` go to the app as they go to the
page, and the recording and its sidecar can each be a file or an address, such as
`https://example.org/capture.tickwave`. Without `--sidecar`, the app reads the annotations and
decoder settings bundled in the capture or, for a file, in the sidecar beside it. It looks for no
sidecar beside an address: name one with `--sidecar`. `--port` and `--no-browser` are the
browser's alone.

## Reading what a viewer shows

```sh
tickwave viewing
```

```text
uart.tickwave, in tickwave open (process 11021)
  Asked       2026-12-25T04:49:41.246+00:00
  Last used   2026-12-25T04:49:41.142+00:00
  Path        /home/sam/captures/uart.tickwave
  Content id  blake3:3c5eabd275573da6dcbef563a0bca6b27646466225b3f4127ee1a70193ae4c6c
  Window      0 ns to 2.643751 ms, 2.643751 ms long (ticks 0 to 2643751)
  Selection   623.272 µs to 1.208736 ms, 585.464 µs long (ticks 623272 to 1208736)
  Cursors     A not placed, B not placed
  Channels    TX, RX
  Decoders    tx (uart), changed and not saved: settings.baud 57600, saved 115200
  Notes       all saved

  To decode what it shows:
    tickwave viewing --recipe /home/sam/captures/uart.tickwave > shown.toml
    tickwave decode --json --recipe shown.toml --from=623272 --to=1208736 /home/sam/captures/uart.tickwave
```

`viewing` lets a program, such as a coding agent, work from what you're looking at: "decode what I selected", with the baud rate you just tried. It asks each viewer you have open on this computer, the native viewer and the pages of [`tickwave open`](#opening-a-recording), and each answers with how things are at that moment. It only reads. It moves no view, changes no setting and writes no file. A page on a website, such as the project's own Open page, tells it nothing.

An answer has the recording by its path and content id and whether it's saved, the window, the span or the decoded item selected, the cursors, the channels shown in their order, the decoders, the persistence view if one shows, and how many notes aren't saved. The decoders are as they run in the viewer, with the settings you changed and haven't saved.

`--recipe` prints only the decoders, as the `[[decode]]` tables that `tickwave decode --recipe` takes. `--json` prints one object: `viewers`, with each time in ticks and with a unit, and `unanswered`, the viewers with nothing to say, each with why.

With several viewers open, name the recording: `tickwave viewing capture.tickwave` asks only those on that file or a copy of it, and a content id works too. The exit status says how it went:

| Status | Means |
|---|---|
| 0 | one viewer answered, with something selected |
| 1 | any other problem, such as a RECORDING that isn't there |
| 3 | no viewer is open, or none on the recording you named |
| 4 | the command may not look |
| 5 | one viewer answered, with nothing selected |
| 6 | several viewers answered, the one you used last first |
| 7 | a viewer is open with nothing to say, such as one with no recording open |

With `--recipe`, a selection makes no difference: the status is 0 where one viewer answered, and where several did it's 6 and only their names print.

Once a program has read a viewer, it shows an eye until you close it, on the native viewer's toolbar or beside Edit annotations on a page, and the recording's details say when it was last read.

### Where the viewers listen

Each viewer listens on a socket that only you can open. It's in `/run/user/<your user id>/tickwave/viewing` on Linux, or in `~/.local/state/tickwave/viewing` on a system without the first, and in `~/Library/Application Support/tickwave/viewing` on macOS. On Windows it's a named pipe. No other user of the computer can ask, and nothing listens on the network.

An agent's sandbox often refuses sockets. `viewing` then exits with status 4 and says that it couldn't look, which doesn't mean that no viewer is open. Allow the sandbox Unix sockets, or that folder where it takes paths, or run the command outside it.

## Checking a recording against its capture

```sh
tickwave verify identify-swd.tickwave --against identify-swd/
```

`verify` decodes the recording and compares it with the capture again, edge by edge and sample by sample, and says whether they match:

```text
identify-swd.tickwave: matches identify-swd/
```

For a Saleae export, `--against` takes its directory. A recording from a version 0 export is checked at the rate it was made at.

Without `--against`, `verify` checks the recording on its own, as for a recorder's file, which has no other source. It checks every record's own check, decodes every block and holds it to the blocks its index places, and checks the overview blocks and strips against the content, and the content id:

```sh
tickwave verify identify-swd.tickwave
```

```text
identify-swd.tickwave: checks on its own: its records, blocks, overview and content id
```

A recording with a channel moved or trimmed is checked through its moves and cuts, as the recording states them.

A merged recording takes `--against` once for each recording merged into it, in the merge's order. Each is the recording's capture, or the `.tickwave` recording itself where there's no capture to import, such as a probe's own stream:

```sh
tickwave verify both.tickwave --against analyser.vcd --against probe.vcd
```

```text
both.tickwave: matches analyser.vcd, probe.vcd
drift: analyser.MARK (analyser.vcd) against probe.MARK (probe.vcd): +1000.0 ± 0.0 ppm, the stretch that would make the first tick as the second does, `--stretch 1=+1000.0ppm` in the merge; periods 10.000000 ms and 10.010000 ms over 900 and 900 rises, 0.5 µs and 1.5 µs rms off a straight line
```

It first checks that each one's sources are the ones the merged recording names in that place, and says so if two are swapped. Once the recording matches, it reports the drift between its instruments, as `info --drift` does, and names each by what `--against` gave.

## Checking a sidecar

A recording's annotations live beside it, in a sidecar: one hand-written TOML file, and the JSON Lines files of any programs that generated annotations. [The sidecar](../../ANNOTATIONS.md) describes them. `tickwave annotations check` checks a sidecar against its recording: its ids, its refs, its included files, its channels, its times and the recording id it names. It takes the sidecar beside the recording by its name, `identify-swd.annotations.toml` for `identify-swd.tickwave`, and `--sidecar <file>` names another.

```sh
tickwave annotations check identify-swd.tickwave
```

```text
identify-swd.annotations.toml: 695 annotations, 8 hand-written and 687 generated, all check
```

It reads the included files from beside the TOML file, and refuses an included name with a directory in it. If it finds a problem, it lists every one and exits with a non-zero status, so a page's build stops instead of publishing a broken reference:

```text
identify-swd.annotations.toml: annotation 1: ref "swd/wait/1" does not resolve
Error: 1 problem
```

A sidecar can be written for a later version of the format than your tickwave knows. Every command that reads one leaves out what it doesn't know and names it on standard error. That isn't a problem, so the exit status doesn't change:

```text
identify-swd.annotations.toml: the TOML file: "tickwave-annotations/1.4" is newer than this reader, which leaves out annotation.weight
```

`tickwave bundle` still copies the sidecar's files whole, and `tickwave merge` carries what a generator's annotations hold.

`--json` prints the annotations as resolved: times in ticks, refs followed, in the sidecar's order. An alias of a decoded item keeps its `ref`, and has no span until a decode resolves it.

### Checking what a sidecar decodes

A sidecar can hold `[[decode]]` tables, as a [recipe](#decoding-a-recording) does, and an annotation can alias an item they decode ([Decoded items](../../ANNOTATIONS.md#decoded-items)). Here the sidecar holds the SWD and ADIv5 tables of the recipe below, and one alias. Its first two lines name the file's format and the recording's content id, which every sidecar has to give:

```toml
format = "tickwave-annotations/1.1"
recording_id = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697"

# The recipe's two [[decode]] tables go here.

[[annotation]]
id = "ctrl-stat"
ref = "adi/dp-read/377536228"
label = "the debug port powered up"
```

`--decode` runs the decoders over the whole recording and resolves each alias with its item. The alias takes the item's span, channels and measure, its label comes before the item's, and its values join the item's fields:

```sh
tickwave annotations check identify-swd.tickwave --decode --json
```

```text
[
  {
    "channels": [
      "SWCLK",
      "SWDIO"
    ],
    "end": 377581731,
    "id": "ctrl-stat",
    "kind": "dp-read",
    "label": "the debug port powered up: DP read CTRL/STAT 0x00000040",
    "measure": null,
    "paint": null,
    "ref": "adi/dp-read/377536228",
    "source": null,
    "start": 377535728,
    "text": null,
    "values": {
      "reg": "CTRL/STAT",
      "value": "0x00000040"
    }
  }
]
identify-swd.annotations.toml: no decode record: the recording holds none, so the check decoded it to resolve the decoded items
```

Each of these is a problem:

- a table that won't bind: its decoder is unknown, its version isn't available, or the decoder doesn't take one of its settings. The check leaves it out, with every table that reads it.
- a `ref` that names no item, or an item of another kind.
- an alias that gives a value its item has.
- a decoder that broke a rule and was stopped, whether or not an alias names an item after that. An alias that does says "swd stopped before it".

The check resolves aliases from the recording's decode record, which `tickwave decode --record` writes ([Writing the decode into the recording](#writing-the-decode-into-the-recording)). It takes a summary, such as a session, a group or a clock example, straight from the record, and decodes any other item from the record's nearest checkpoint, so it doesn't decode the whole recording. Where the recording has no record, one that's stale for this tickwave's decoders or the sidecar's tables, or one that's broken, `--decode` decodes the whole recording instead and reports the record as a problem. If that's the only problem, it exits with status 3 for a missing or stale record and 4 for a broken one; any other problem exits with status 1. So a page's build can accept status 3 and still stop on the rest.

`--cite` checks a citation a page makes directly, with or without an alias, and you give it once for each citation. Each has to name an item of the kind it gives:

```sh
tickwave annotations check identify-swd.tickwave --cite swd/transfer/377536228 --cite adi/dp-write/377536228
```

```text
identify-swd.annotations.toml: decoded the recording for 1 alias of a decoded item and 2 citations
identify-swd.annotations.toml: --cite adi/dp-write/377536228: names a dp-read, not a dp-write
identify-swd.annotations.toml: no decode record: the recording holds none, so the check decoded it to resolve the decoded items
Error: 2 problems
```

`--cite` decodes as `--decode` does. With `--json`, it prints an object: `annotations`, the list `--decode` prints, and `cited`, each citation with its kind and its start and end in ticks.

`--full` checks what the record gives against the decoders themselves. It resolves each alias and citation as `--decode` does, then again by decoding from the start of the recording, and compares the two items: their span, parent, status, fields, links and parts. It doesn't compare their elements, the sequences of bits and states an item lists, because the decode record holds none and the check keeps none. It compares each field's value as its decoder wrote it, so two values that print alike still differ. An item's parts are the items whose parent it is, not their parts in turn. Where the two differ, the check names the citation and the first difference, and exits with status 4. That's a fault in tickwave, as a broken record is. Without a current record there's nothing to compare, and it exits as `--decode` does.

The decode holds only the items an alias or a citation names, and the items their labels read through links, so it holds little however long the recording.

### Checking a persistence view

A sidecar's `[[persistence]]` tables declare persistence views ([Persistence](../../ANNOTATIONS.md#persistence)), and a page shows one by its id ([Persistence views](viewer.md#persistence-views)). The check holds every table to the sidecar's rules. A view with no occurrence in its span breaks no rule of the file, but a page shouldn't publish one. `--persistence` checks a view a page shows: the sidecar has the table and keeps it, and each of its anchors has an occurrence in its span. Give it once for each view. Here the sidecar holds the `rises` table from the viewer's doc:

```sh
tickwave annotations check identify-swd.tickwave --persistence rises --persistence nope
```

```text
identify-swd.annotations.toml: 1 persistence view has an occurrence of each anchor
identify-swd.annotations.toml: --persistence nope: the sidecar has no [[persistence]] table "nope"
Error: 1 problem
```

For a view whose anchor has none, it says "no occurrence in its span", or "no occurrence in the recording" for a table without a `span`. The check stops at each anchor's first occurrence, so it counts none. Where the table needs decoded items, for its anchor, its `paint` or an alias its `span` names, it decodes as `--decode` does, and exits with the same statuses. It names each view it decoded for, as "decoded the recording for persistence view …", or "read the decode record for persistence view …" where the recording has a current record. With `--json`, it prints an object: `annotations`, and `persistence`, the id of each view it checked.

## Bundling a sidecar into its recording

Here the sidecar is the one in [Checking what a sidecar decodes](#checking-what-a-sidecar-decodes), whose tables the decode below reads:

```sh
tickwave bundle identify-swd.tickwave -o identify-swd.bundle.tickwave
```

```text
identify-swd.bundle.tickwave: identify-swd.tickwave with 1 annotation
```

`bundle` writes a copy of the recording with the sidecar's files inside, so one file carries both. It takes the sidecar beside the recording, as `annotations check` does, or the one `--sidecar <file>` names. It checks the sidecar first, and names any annotation the recording already held that this sidecar doesn't. The copy's content id is the recording's, because a bundle holds the same capture. A view of a bundled recording shows its annotations when the page names no sidecar.

Bundling drops a recording's decode record, so bundle a recording first and decode it after.

```sh
tickwave bundle --check identify-swd.bundle.tickwave --sidecar identify-swd.annotations.toml
```

```text
identify-swd.bundle.tickwave: carries identify-swd.annotations.toml as it is, but for its auxiliary records
```

`--check` writes nothing. It bundles the recording with the sidecar as it would, and compares that copy with the recording, leaving out both files' decode records ([Files alike but for their auxiliary records](../../FORMAT.md#files-alike-but-for-their-auxiliary-records)). It exits with status 0 where they're alike, and 3 where they differ, naming where. Any other problem, such as a sidecar that fails its check, exits with status 1. A build runs it to check that a committed recording carries its sidecar as it is.

## Publishing a recording

Any static host can serve a recording and its sidecar for a page to show ([Elements](../../web/README.md#the-elements)). Bundle the sidecar, or serve it beside the recording:

- **Bundle it** once its annotations are done, where the recording travels on its own: as a download, a GitHub attachment or a file you send. It then opens anywhere with its notes and decoders, as a page showed it. Bundle before `decode --record`, since bundling drops the decode record.
- **Serve it beside the recording** while you're still changing it, and name it in the page's `annotations`. A change to its annotations then leaves the recording, and its decode record, as they are.

Then choose how the page shows it:

- **A reference**, `<tickwave-ref>`, where the text makes a claim about the capture. Point at the phrase and an inset of what it cites opens beside the text, and nothing on the page moves.
- **An inset**, `<tickwave-inset>`, where the stretch belongs in the page as a figure: one annotation's span, or one decoded item, magnified.
- **A view**, `<tickwave-view>`, where the reader explores the whole capture. Closed, it gives the recording's title and facts beside an Open button; open, it's the viewer.

## Decoding a recording

A recipe names the protocol decoders to run over a recording. It's a TOML file of `[[decode]]` tables and nothing else, each naming a decoder, its version and what it reads. Its tables follow a sidecar's rules ([Decoding](../../ANNOTATIONS.md#decoding)), so you can copy them into a sidecar as they are. Here SWD reads two channels, and ADIv5 reads what SWD decodes:

```toml
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }
```

```sh
tickwave decode identify-swd.tickwave --recipe swd.toml
```

```text
swd/transfer: 175
swd/request: 175
swd/ack: 175
swd/data: 159
swd/ack-check: 127
swd/turnaround: 32
swd/wait: 16
swd/fault: 0
swd/no-ack: 0
swd/bad-ack: 0
swd/parity: 0
swd/wait-run: 16
adi/context: 0
adi/dp-read: 28
adi/dp-write: 12
adi/ap-write: 20
adi/ap-read: 84
```

`-d` gives a decoder without a file, once for each, and makes the same recipe:

```sh
tickwave decode identify-swd.tickwave -d swd:swclk=SWCLK,swdio=SWDIO -d adi=adiv5
```

It reads `[ID=]DECODER[:KEY=VALUE,...]`, where a key is one of the decoder's channels, inputs or settings. `tickwave decoders` lists the decoders, and `tickwave decoders uart` what the UART one takes, with a `-d` to copy. Without an ID, an analysis takes its decoder's name, a second of the same decoder `uart-2`. A decoder that reads another's output reads the last one before it that gives it, unless you name one, as in `-d adiv5:transfers=swd`. A channel you leave out is the one the viewers' form would start on: found by its name, a clock by its edges, or as the only one no decoder reads yet. `decode` says which it took, and refuses where there's none. A channel's name can hold a comma: one parts two keys only where a key and `=` follow it. `-d` goes with neither `--recipe` nor `--sidecar`.

`decode` runs the decoders from the recording's start and counts the items of each kind. Without `--recipe` or `-d`, it takes the `[[decode]]` tables of a sidecar: the hand-written file `--sidecar` names, checked first, or the sidecar bundled in the recording. A sidecar's table whose decoder this tickwave lacks, or can't run, is left out and named, with every table that reads it, and the others decode. `--record` and `--check` need every table's decoder. `--kinds` counts only the kinds it names, each as `dp-read` or `adi/dp-read`, and runs only the decoders they need. `--from` and `--to` keep the items that meet that stretch of the recording, in ticks or as times with a unit, and stop the decoders once every item that starts before `--to` has closed. Where a decoder finds nothing though its line has edges, or a quarter of a UART's bytes have framing errors, `decode` says so on stderr and names the channel and the settings to check. Its exit status is still 0.

`--list` writes a line for each item instead, in the order they start in: its start, its kind and its label, as the List tab of the viewer's [panel](viewer.md#the-panel) has them. A decoder of text gives its lines of text, as the [Text tab](viewer.md#reading-the-text) does, unless you name its kinds with `--kinds`:

```sh
tickwave decode boot.sr -d uart:line=TX --list
```

```text
200.0000 ms  boot, reset by power\n
2.0000000 s  tick 1, temp 20.1\n
4.0000000 s  tick 2, temp 20.2\n
```

Where several decoders run, each line names its own after the start, as in `uart/byte`. A decoder with more than one text, such as SPI's two directions, gives each its own lines, and each line names its kind. The counts go to stderr. Nothing is kept but the lines waiting for an item that started before them, so a list can be of any length; an item that more than 65,536 others wait for comes after them, once it ends.

What repeats is written once. Here a probe asks a chip that doesn't answer, again and again:

```text
1.030000 ms  transfer  Read DP 0x00: no response
1.030250 ms  request  Request
1.030250 ms  no-ack  No acknowledge to a read DP 0x00
1.034250 ms  ack  Turnaround and acknowledge: no response
# the 4 lines above come 993 times more, the last from 475.153910 ms
475.632722 ms  transfer  Read DP 0x00: OK, 0x0BC11477
```

Up to 64 lines together count as one, where they come three times or more in a row and differ in their times alone. `--json` writes every item.

`--json` writes each item as a line of JSON instead, each analysis's in the order they close: its citation, its kind, its start and end in ticks, its label, its fields, its links, who drives the line, and the measure its kind takes:

```sh
tickwave decode identify-swd.tickwave --recipe swd.toml --kinds dp-read --json --from 377.5ms --to 377.6ms
```

```text
{"citation":"adi/dp-read/377536228","analysis":"adi","kind":"dp-read","start":377535728,"end":377581731,"incomplete":null,"parent":null,"label":"DP read CTRL/STAT 0x00000040","fields":{"reg":{"value":"CTRL/STAT"},"value":{"value":"0x00000040","start":377547229,"end":377579231}},"links":[{"role":"transfer","to":"swd/transfer/377536228"},{"role":"context","to":"adi/dp-write/377384480"}],"paint":[],"measure":null}
```

A transfer takes the clock's rate over its span, and its parts are items too, each of them citable, such as `swd/request` and `swd/data`. Each takes the measure its kind declares, as an inset's does: the first data part here holds `"text":"SWCLK 999.94 kHz mean of 32 periods"`, with the figure's number and unit joined by a no-break space.

Some decoders summarise others. SWD's sessions read SWD's transfers, and give each session its transfers, its acknowledges and its clocks. A setting that's a time takes its unit:

```toml
[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
settings = { pause = "20 ms" }
```

A session's `request`, `read_data` and `write_data` read as a sidecar's values do, such as `"read_data":{"value":"1.0 MHz"}`. A transfer's label here says how many of its group there are: `"Read DP 0x00: OK, 0x6BA02477 (one of 127 whose data periods are mostly 1000 ns)"`. But the group only has that count once it closes, at the session's end, so `decode` reads the recording twice. The first time it keeps the groups and sessions, and the second time it writes every line with its label whole.

A UART takes one table for each line it reads, with the line's rate and format as settings. Here RX runs at 57,600 baud with 7 data bits, odd parity and 2 stop bits, and idles low:

```toml
[[decode]]
id = "uart-rx"
decoder = "uart"
version = 1
inputs = { line = "RX" }
settings = { baud = 57600, data = 7, parity = "odd", stop = "2", inverted = true }
```

`parity` and `stop` are choices, so they go in quotes: `stop = 2` is refused. `measure = true` has the decoder measure the rate instead ([Measuring the baud rate](viewer.md#measuring-the-baud-rate)).

An I2C bus takes one table for both its lines, with `inputs = { SCL = "SCL", SDA = "SDA" }`, and decodes without settings. `pulse` is how long a level has to last to count, 50 ns by default, and `held` how long SCL stays low before a note says so, 50 µs by default ([Reading an I2C bus](viewer.md#reading-an-i2c-bus)). Both are times, so they go in quotes with a unit, a pulse of 0 too: `settings = { pulse = "0 ns", held = "1 ms" }`.

SMBus takes a table of its own, on I2C's. `pec` says which messages end in a packet error code and `blocks` which commands move a block after its count, where the wire leaves that open ([Reading an SMBus](viewer.md#reading-an-smbus)). Each lists its devices or commands in a setting beside it:

```toml
[[decode]]
id = "smbus"
decoder = "smbus"
version = 1
inputs = { transfers = { analysis = "i2c" } }
settings = { pec = "listed", pec_devices = [0x0B], blocks = "listed", block_commands = [0x0B20] }
```

A recording with ticks longer than 50 µs is too coarse for SMBus, so the decoder stops at its start and says so.

An SPI bus takes one table as well. `inputs` names a channel for `SCK`, for `MOSI` or `MISO` or both, and for `CS` where you have it. A bus of 4 data lines adds `IO2` and `IO3`, and one of 8 all up to `IO7`; IO0 is `MOSI` and IO1 `MISO`. Any other number of them is refused, naming what lacks a channel. Its settings are `mode`, `"measured"` or `"0"` to `"3"`; `together`, `"measured"`, `"flash commands"` or `"always"`; `bits`, from 4 to 32; and `lsb_first` and `active_high` ([Reading an SPI bus](viewer.md#reading-an-spi-bus)). So `settings = { mode = "3", bits = 16 }` reads words of 16 bits in mode 3.

If a decoder breaks a rule of how decoders work, tickwave stops it there. `decode` writes the items that came before, says which decoder stopped, when and why, and exits with status 1. Decoders that read other channels, or other items, go on to the end. With `--json`, the last lines say it too: each is an object whose one key is `stopped`. A decoder also stops where the recording begins if it can't read the recording as you set it up, such as a UART at a rate too fast for the recording's ticks, and says why. The decoders that come with tickwave shouldn't stop for any other reason, so if one does, [report it](https://github.com/Escapement-Project/tickwave/issues) with the recording. If it's a decoder you're writing, [What the host checks](../../DECODING.md#what-the-host-checks) lists the rules.

### Writing the decode into the recording

A recording can carry what its decoders give, as its decode record ([Decode record](../../FORMAT.md#decode-record)). That's the sessions, groups and clock examples that take the whole recording to find, how many items start where, which a view draws zoomed out, and checkpoints from which a view decodes any stretch at once. With a record, a view and `annotations check` don't decode the whole recording first, which takes minutes for a long JTAG or cJTAG capture.

```sh
tickwave decode identify-swd.bundle.tickwave --record
```

```text
identify-swd.bundle.tickwave: decode record of 2 analyses, 0 checkpoints, 230 bytes, in 0.0 s
```

`--record` decodes the whole recording and writes its decode record into it, in place, or into a copy with `-o`. It reads which decoders to run from the `[[decode]]` tables of the sidecar bundled in the recording. `--sidecar` takes them from a sidecar's hand-written file instead, and `--recipe` from a recipe, and you can only give one of the two. Where the recording's record already holds what it would write, it leaves the file as it is, byte for byte. Bundling, re-cutting, repairing and merging all drop the record, so `--record` comes last.

```sh
tickwave decode identify-swd.bundle.tickwave --check
```

```text
identify-swd.bundle.tickwave: its decode record is current for 2 analyses
```

`--check` writes nothing. It says whether the recording's record is current: written by this tickwave's decoders, at their versions, for the tables it reads as `--record` does, with every checkpoint in it restoring. It exits with status 0 where the record is current, and 3 where it's missing or stale, naming the analysis that differs. A tickwave release that changes a decoder's output raises its version, so after an upgrade `--check` reports each recording to decode again. Where the versions match but part of the record doesn't read, such as a checkpoint that doesn't restore, the record is broken, and `--check` exits with status 4, as `--full` does below.

`--full`, with `--check`, also decodes the whole recording again and compares the result with the record. Where the versions match but the results differ, or a decoder stops before the end, it exits with status 4. That's a fault in tickwave, as a broken record is: a decoder whose output or state changed without a new version, or a decode that came out differently twice. Any other problem exits with status 1.

## Exporting a recording

`tickwave export` writes a recording for another tool: as a VCD, or as a sigrok session file for PulseView and sigrok-cli. The name after `-o` says which, or `--format` does.

`--channel` picks the channels, in the order you name them, and `--window` a part of the recording, such as `--window 376ms..390ms`. Give it a capture instead of a recording, and it's converted first. Both viewers have the same in a menu, as [Export…](viewer.md#taking-it-into-another-program).

Neither file holds the recording's annotations or decoded items, or a channel worked out from others, such as a power. A line names each channel left out.

### As a VCD

```sh
tickwave export identify-swd.tickwave -o identify-swd.vcd
```

```text
identify-swd.vcd: 2 channels, 0.523583100 s, timescale 1 ns, 240 kB
```

Times are the recording's own. A window from 376 ms starts at 376 ms, not at 0, so you can find the same moment in both files.

Digital channels become wires and analog channels become reals, each value in the channel's own unit. Where samples were lost, or a channel wasn't recorded, a wire is `x` and a real is `nan`.

Three more things don't fit:

- **Units** aren't in it.
- **Names** can't have a space or a character outside ASCII. Those become `_`, and a line gives the new name.
- **Some clock rates.** A VCD counts time in units from 1 s down to 1 fs. A tick of a 96 MHz clock is no whole number of any of them, so such times are rounded to 1 fs, or to a longer unit in a capture over 9 seconds, and a line says by how much.

### As a sigrok session

```sh
tickwave export identify-swd.tickwave -o identify-swd.sr
```

```text
identify-swd.sr: 2 channels, 0.523583100 s, 523583100 samples at 1 GHz, 568 kB
```

A session file has a sample of every channel at one rate, from its start to its end. `export` takes the lowest rate that has a sample at every edge and every analog sample, so nothing moves. Where that comes to more than 4 GB of samples, it stops and says so, with a rate that would do. Give that or any other as `--rate`, such as `--rate 50M`. An edge between two samples then shows at the later one. A pulse between two samples is lost, and a line says how many were.

The file starts at 0, whatever window you give. It has no units either: sigrok shows every analog channel in volts.

Nor can it say that a level isn't known. Where samples were lost, or a channel wasn't recorded, a digital channel keeps the level it had, and an analog one is NaN. A line says in how many places.

## Repairing a recording

A recorder writes a recording as it captures, and the file ends with an index of what it holds. A crash, a power cut or a full disk can stop the file before its index, and a viewer then can't open it. `tickwave repair` finishes such a file:

```sh
tickwave repair identify-swd.cut.tickwave -o identify-swd.tickwave
```

```text
identify-swd.tickwave: 2868 of 3000 bytes kept, to 0.381306210 s
```

A recorder that flushes notes, after each flush, the time up to which every channel's data is in the file. Where the file holds such a note, repair keeps every channel to the latest one. Otherwise it keeps each channel's blocks up to its last whole one, and the capture ends where the latest of those ends. The two channels a derived channel is computed from then keep only the samples both hold, and repair says how many it leaves out. Either way, what came after was lost with the rest of the file. Repair then writes the index and the footer, and writes the copy to `-o`. If the recorder generated annotations, each generator's file goes beside the copy, as `<name>.<generator>.jsonl`. A finished recording is refused, since there's nothing to repair. So is one with a channel moved or trimmed: convert it again from its capture.

Now and then a recording can't be finished as it stands. A loss the recorder was reporting when it stopped can leave a record that a finished file can't hold, for example. Repair then re-cuts the recording instead, as `tickwave recut` does below, and says why. The copy holds the same content either way.

## Re-cutting a recording

A recorder that flushes often, as a live capture does so that a crash loses little, closes each channel's block at every flush. At a low data rate those blocks are small, and each costs the same few dozen bytes of framing and index, so the file comes out larger than its data. `tickwave recut` writes it again with blocks of the usual size. The repository's `web/fixtures/energy.tickwave` is laid out this way: a synthetic recording of five channels over 30 ms, with its current and voltage in six short blocks each, as a recorder flushing every 5 ms leaves them:

```sh
tickwave recut energy.tickwave -o energy.recut.tickwave
```

```text
energy.recut.tickwave: 14 kB from 18 kB
```

`tickwave info` counts 24 blocks of 13 to 360 bytes in the original and 5 of 21 to 530 bytes in the copy, 18 KB against 14 KB.

The copy holds the same content, with the same content id, and is checked before it's written. `--block-kib` and `--level` work as they do for a conversion. A recording cut off before its end is finished as `repair` would finish it. Its annotations are in the copy alone: `recut` writes no generator's file beside it.

## When a command fails

A command that fails says why on its last line, after `Error:`, and exits with a status other than 0. The viewer's doc has the page's share of these ([When a recording won't open or convert](viewer.md#when-a-recording-wont-open-or-convert)).

- **"no trailer at the end: a tickwave recording cut off or still being written, or not one at all"** A recorder stopped before it finished the file, by a crash, a power cut or a full disk, or is still writing it. Once it has stopped, [`tickwave repair`](#repairing-a-recording) finishes the file.
- **"this is a sigrok session, and this command reads recordings"**, or a VCD file, or a Saleae export. The file is a capture, and the message gives the `tickwave convert` line that makes a recording of it. `info`, `decode` and `render` take a capture as it is.
- **"no digital_3_9.bin in the export"** A `--channel` names a file the export doesn't hold. Name each channel by its file's name without `.bin`, as the export's folder lists them.
- **"records a sample rate of … Hz, which does not divide the … Hz given"** The file records its rate, and `--rate` isn't a multiple of it. Leave out `--rate` for a version 1 export, and for a version 0 one give the rate the capture ran at.
- **"records a sample rate of … Hz, which does not divide …'s … Hz"** Two of the export's files record rates, and the faster isn't a multiple of the slower. Convert them separately and join the recordings with `tickwave merge --align` ([Merging recordings](#merging-recordings)).
- **A Logic 2 `.sal` file.** The converter doesn't read Logic 2's own files, as Saleae doesn't document them. Export the capture from Logic 2 as binary raw data first ([Converting a capture](#converting-a-capture)).
- **A VCD's signals listed as skipped.** A recording can't hold a real signal, whose changes don't come at a steady rate, or a signal that's never 0 or 1.
- **A DSView `.dsl` file.** The converter doesn't read DSView's own files. Open the capture in DSView, choose File, then Export, and convert the VCD or CSV file it writes.
- **"row 7, column 1: … is no time"** A cell in the CSV file's column of times doesn't hold a number. Times have to be numbers that count up from row to row, as `0.0015`, and a date or a time of day isn't one. If the row is a note below the table, delete it.
- **"the times' column is headed …, which gives no unit"** Edit the CSV file's header to say what its times are in, as `Time [s]` or `Time [ms]`.
- **"its samples do not lie evenly in time"** The CSV file has a row where a value changed rather than one for each sample, or rows are missing. Export it again with every sample.
- **`annotations check` lists problems.** Mend each one, in the sidecar's hand-written file or in the program that wrote a generator's file ([Checking a sidecar](#checking-a-sidecar)).
- **"this tickwave was built without the browser viewer: run …"** The program was built without the `viewer` feature, which `tickwave open` and `--open` need. A release's program has it, and if you build it yourself, the message says how.

`annotations check --decode`, `bundle --check` and `decode --check` say more with their exit status:

| Status | Means | What to do |
|---|---|---|
| 0 | all is current: the decode record, the bundle | nothing |
| 1 | a problem the command names, such as a sidecar that fails its check or a decoder that stopped | mend it |
| 3 | the decode record is missing or stale, or the bundle differs from the sidecar | `tickwave decode --record`; bundle again |
| 4 | the decode record is broken, or gives other items than a pass from the start does | a fault in tickwave: [report it](https://github.com/Escapement-Project/tickwave/issues), with the recording and its sidecar |

A page's build can accept status 3 and still stop on the rest.

`look` exits with 5 where the recording has no channel by a name you gave, and lists those it has.

`viewing` has statuses of its own ([Reading what a viewer shows](#reading-what-a-viewer-shows)).

## Where next

- [The viewer](viewer.md): reading a recording, decoding it, and the keys.
- [Rendering a figure](render.md): a window of a recording as an SVG or a PNG.
- [A worked example](worked-example.md): `decode` and `annotations check` on a long cJTAG capture.
- [Sidecar](../../ANNOTATIONS.md): what a sidecar holds, its checks, and decoded items.
- [Format](../../FORMAT.md): the recording format, for a program that reads or writes it.
