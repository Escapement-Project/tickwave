# The converter

`tickwave` is the command that turns a capture into a recording. A capture is what your logic
analyser saved. A recording is tickwave's own copy of it, in a file that ends in `.tickwave`, and
that's what you look at, leave notes on, send to somebody or put in a page.

What you type depends on what you have:

| You have | The command |
|---|---|
| [a raw data export from Logic 2](#from-a-logic-2-export) | `tickwave convert saleae export/ --channel digital_0=CLK -o capture.tickwave` |
| a `.sr` session from PulseView or sigrok-cli | `tickwave convert sigrok capture.sr -o capture.tickwave` |
| [a `.vcd` file](#from-a-vcd-file) | `tickwave convert vcd capture.vcd -o capture.tickwave` |
| [a `.csv` file](#from-a-csv-file) with a column of times | `tickwave convert csv capture.csv -o capture.tickwave` |
| something else | save it as one of these. From a recorder you built, you can also write `.tickwave` files with the [Rust crate](../../crates/format/README.md) |

It answers with what it made:

```text
capture.tickwave: 8 channels, 0.0020000 s, 4 kB
```

Add `--open`, and the recording [opens](#opening-a-recording) as soon as it's written. Before you throw
the capture away, [have the recording compared with it](#checking-a-recording-against-its-capture), edge
by edge.

[Getting started](getting-started.md#install-tickwave) says where to get the command. If you'd
rather not install anything, [the Open page converts too](#converting-in-a-browser). And if you only
want to know what's in a capture, `tickwave info capture.sr` says so, and writes nothing.

Once you have a recording, the same command [opens it](#opening-a-recording), [reads a bus from
it](#decoding-a-recording), [puts it beside another one](#merging-recordings), [draws a part of
it](render.md) for a report, and [exports it](#exporting-a-recording) for another program.

## Naming your channels

`--channel` takes one channel of the capture and gives it a name, so give it once for each:

```sh
tickwave convert sigrok capture.sr --channel D0=SCL --channel D1=SDA \
    -o capture.tickwave
```

The capture's name for it is on the left and yours is on the right. Name a channel after what it was
wired to, because the decoders look for theirs by name.

As soon as you name one channel, the ones you don't name stay out. If you name none, they all go in
as they are. From a Logic 2 export you have to name each one you want. To see what the capture calls
them, ask what's in it:

```sh
tickwave info identify-swd/
```

```text
  digital_3_0  digital, 15286 edges, starts 1, known to 0.523583070 s (digital_3_0)
  digital_3_1  digital, 1874 edges, starts 1, known to 0.523583100 s (digital_3_1)
  digital_3_2  digital, 0 edges, starts 0, known to 0.523583030 s (digital_3_2)
```

Those are the channels. `digital_3_2` has no edges, so you'd leave it out. Above them is the command
that would convert the capture with all of them in it, which you can copy and change the names in.

| In | The capture calls a channel |
|---|---|
| a Logic 2 export | by its file, without `.bin`: `digital_3_0` |
| a sigrok session | as PulseView does: `D0` |
| a VCD file | by its scopes and its name: `top.dut.clk`, or `top.dut.data[7]` for a bit of a bus |
| a CSV file | by its column's header, without the unit: `CH1` for `CH1 [V]` |

Every other option goes by the name you gave. If the capture doesn't say an analog channel's unit,
say it with `--unit`, as in `--unit VBAT=V`.

The recording can have a title too. `--title "First boot"` is what a viewer shows over it, in place
of the file's name. `--meta firmware=1.2` adds a fact of your own, which the Open page has under the
recording's name, in All details.

## What was left out

If something in the capture can't go in, a line says what and why, and the rest is converted:

```text
Warning: left out top.dut.ev: event: only nets, regs and logic are read
```

- **A VCD's real signals, strings and events.** A dump only has a real signal's value where it
  changed, and an analog channel needs samples at a steady rate. A signal that's never 0 or 1 is
  left out too.
- **A CSV column whose "samples do not lie evenly in time".** It only has a row where its value
  changed, or it has rows missing. Export it again with every sample.
- **A CSV column with something that "is no level and no number".** The line gives the row and the
  column where it is.
- **A sigrok channel with "no probe1 key".** It was switched off when the session was saved.

Channels you left out yourself, by not naming them, aren't listed.

## From a Logic 2 export

In Logic 2, click Options at the bottom right, then Export Raw Data, and choose the binary format.
That gives you a folder with a file for each channel. Logic 2's own `.sal` files won't convert,
because Saleae doesn't document them and may change them.

```sh
tickwave convert saleae identify-swd/ --channel digital_3_0=SWCLK \
    --channel digital_3_1=SWDIO -o identify-swd.tickwave
```

The analog and the digital channels can have different sample rates, as long as the fastest is a
multiple of the others. If it isn't, the converter says which two files don't fit. Convert those
apart, and [merge the two recordings](#merging-recordings).

A Logic MSO's two digital ports don't start at quite the same time. Export a channel of each into one
folder, one after the other, and each file keeps its own start. The converter lines them up by those,
and the later channel has nothing recorded until it begins. It tells you when it does that:

```text
Warning: the files start at different times: digital_4_0.bin 30.809 ms after digital_3_0.bin. A Logic MSO's two ports do that, but files of two captures don't belong in one folder
```

If they are of two captures, convert them apart. An export of both channels in one go starts at the
later one, and leaves out what the earlier port recorded before that.

### The sample rate

An export from a Logic 8, a Logic Pro 8 or a Logic Pro 16 is in version 0 of the format, and that
doesn't say how fast the digital channels were sampled. So the converter works it out from the
edges, and tells you what it got:

```text
sample rate 50000000 Hz, inferred from the edges
```

If the capture has many edges, that's the rate you captured at. If it only has a few, it can come
out too low. Every edge keeps its time, but the recording then says that it tells time less finely than
your capture did. If there's no edge at all, there's nothing to work it out from, and it's refused.
Give it the rate yourself, and neither can happen:

```sh
tickwave convert saleae export/ --channel digital_0=CLK --rate 50M \
    -o capture.tickwave
```

Only do that if you know the rate. One that doesn't fit the edges is refused, but twice the real
rate fits them just as well, and then the recording claims a precision your capture never had. An
export from a Logic MSO says its rate, so it needs no `--rate`.

## From a VCD file

```sh
tickwave convert vcd dump.vcd --channel top.dut.clk=CLK \
    --channel "top.dut.data[7]=D7" -o dump.tickwave
```

Only the digital signals go in, and a bus goes in as a channel for each of its bits. A recording
holds at most 4,096 channels, so from a large dump you name the ones you want. A signal you don't
rename keeps its whole path in the recording, and the viewer [leaves out the scopes that all of them
share](viewer.md#whats-on-the-screen).

Where a signal is neither 0 nor 1, such as the `x` a simulator starts with or a `z`, its level is
unknown, and its row has a gap there. VHDL's weak `L` and `H` count as 0 and 1.

If your simulator writes FST files, turn one into a VCD first with GTKWave's `fst2vcd`.

## From a CSV file

```sh
tickwave convert csv scope.csv --channel CH1=VBUS --channel EN=EN \
    -o scope.tickwave
```

The file needs a column of times, and a header that says what they're in:

```text
Time [s],CH1 [V],EN
0.000,3.291,0
0.001,3.288,1
0.002,3.290,1
```

- **The times** are in the column headed `Time`, or else in the first one. Say their unit in the
  header, as in `Time [s]`, `Time (ms)` or `time_ns`. `Time` alone is in seconds. A date or a time
  of day won't do.
- **A column of 0s and 1s** is a digital channel. It can have a row for each sample, or only for
  each change. An `X` is unknown, and an empty cell keeps the level from before. After a column's
  last filled cell, that's only so if it has empty cells between the filled ones too. Otherwise the
  channel ends there, and nothing is known after it.
- **A column of other numbers** is an analog channel. It needs a row for every sample, evenly spaced
  in time. Two columns can have different rates, with empty cells where one has no sample. If a
  header gives a unit, as in `EN [V]`, its column is analog even if it only has 0s and 1s.
- **Any other column** is left out.

Commas, semicolons or tabs can go between the cells, and with the last two a decimal comma is fine.
It doesn't matter if there are other lines above the header, or a line of units under it.

If a digital channel ends before the table does, a line says so:

```text
Warning: channel EN ends at 2.000 ms: nothing is known of it after that
```

The time counts from the table's first row, as it does in the recording. The line is right if the
instrument stopped recording the channel there. If its level held, write that level in the last row
too.

The recording tells time as finely as the file does. In the example the times have three decimals,
so that's 1 ms. So export them with as many decimals as you're offered. And if tickwave reads your
instrument's own format, use that and not a CSV, which says less about the capture and takes longer
to convert.

## A current, a power or a difference

An analyser records volts, even when they come out of a current sensor. Say what the sensor's output
stands for, and you get the current as a channel of its own, in amps:

```sh
tickwave convert saleae wakeups/ --channel analog_0=VSENSE \
    --sensor I=VSENSE:100mV=1mA,0=3mV -o wakeups.tickwave
```

This sensor gives 100 mV for each mA, and 3 mV when nothing flows. If yours gives 0 at 0, leave out
`,0=3mV`. It doesn't have to be a current. Any sensor will do whose output rises in a straight line
with what it measures, such as a temperature sensor: `--sensor T=VTEMP:10mV=1C,0=500mV`.

- **Power** is a voltage times a current: `--power P=VDD,I`. The current can be the one a `--sensor`
  gives you in the same command.
- **A difference** is the first channel less the second: `--difference D=VP,VN`. That's how you see
  a differential line from its two sides.

Both channels have to be sampled at the same times. You read and measure the new channel like any
other, and that includes the charge or the energy over a stretch.

The volts stay in the recording as they were captured, with the rule beside them, so anybody can
check your sum. tickwave 0.3 or older opens the recording too, but it can't show a sensor's channel,
or a power worked out from one.

## A digital channel from an analog one

Edges are what you list, time and decode, and an analog channel has none. If you recorded a UART line
with one, say at which levels the line turns high and low, and you get it as a digital channel too:

```sh
tickwave convert saleae uart/ --channel analog_0=V --digital RX=V:0.8V..2V -o uart.tickwave
```

RX goes high at the first sample of 2 V or more, and low at the first of 0.8 V or less. In between it
stays as it was, so noise on a slow edge doesn't turn it back and forth. If the line has no noise to
speak of, one level will do: `--digital RX=V:1.5V`.

An edge is only as exact as the analog samples are close: it stands at the sample that reached the
level, up to a sample after the line did. Until a sample reaches either level, RX could be high or low,
so it can have a gap at the start, and after a pause in the capture.

It works on a channel from `--sensor`, `--power` or `--difference` too. For a differential line, that's
`--difference D=VP,VN --digital RX=D:-0.2V..0.2V`.

To find the levels by eye, set them [on the trace itself](viewer.md#a-digital-channel-from-an-analog-one)
in the viewer, where you see the edges they give.

## Keeping only a part

`--keep` keeps a stretch of the capture and drops the rest:

```sh
tickwave convert sigrok boot.sr --keep 1.9s..2.1s -o part.tickwave
```

Leave out one end to keep everything from the start or to the end, as in `--keep ..2.6s`. Both ends
need a unit. Put a channel's name in front, as in `--keep RX=1.9s..2s`, and that channel keeps a
part of its own.

Time starts at 0 again in the new recording. So what was at 2 s in the capture is at 0.1 s here, and
`tickwave info part.tickwave` says which part you have:

```text
    holds 1.9000000 s to 2.1000000 s of the original
```

A recording you've already made can be [cut too](#cutting-a-part-out-of-a-recording).

### Moving a channel

If one channel reached the analyser late, for example through a longer lead, `--offset SWDIO=-40ns`
puts it 40 ns earlier. A time without the minus moves it later. It has to be a whole number of the
capture's own steps of time, so at 10 MHz you can move a channel by 100 ns but not by 40.

The recording says which channels were moved or cut, and by how much, so nobody takes that for what
the instrument saw.

## Converting in a browser

[The Open page](https://escapement-project.github.io/tickwave/open.html) does the same, and there's
nothing to install. Drop the export's folder or the file on it, and it's converted at once. Nothing
is uploaded. [Getting started](getting-started.md#open-your-capture) goes through it from the
beginning.

![The Open page on a Logic 2 export, converted. The name of its file is a field at the upper left, with Save beside it. Each of the export's three channels has a row with a tick, the name it has there and a field for its own: digital_3_0 is SWCLK, digital_3_1 is SWDIO, and digital_3_2, which says "still", has no tick](img/converter/convert-day.webp)

What you'd type as an option is at the rows. Untick a channel to leave it out, and its row goes
pale. Type its name beside the one it has in the capture, and an analog channel's unit after that.
Each row says how many edges the channel has, so you can see which ones never moved. The box over
the rows takes all of them, or none.

The rest is under the ▾ beside the recording's name: the title, and under Encoding how hard the file
is packed and facts of your own. If an export doesn't say its sample rate, a line under the rows tells
you, and Give it… leads to the field for it. You can leave that empty to have it worked out.

Type what the file should be called in the corner, and press Save. It's written with the same code
as the command has in it, and opens in place of the capture. Shape again, under the recording's
name, takes you back to the capture with your settings as they were.

### Working out a current in the view

For [a sensor, a power or a difference](#a-current-a-power-or-a-difference), press + Row, under the
last row's name, and choose A channel worked out from others….

1. Press what you want: Current, Power or Difference.
2. Choose the channel or the two it's worked out from.
3. For a current, give the shunt's resistance and the amplifier's gain, as they stand in the drawing.
   If you know what the sensor's output stands for instead, press By what its output stands for.
4. Look at the trace under them. It's the result over the whole capture, with its smallest and its
   largest value, so a wrong gain shows before you go on.
5. Give it a name, and press Add the row.

It takes a row like any other. To change it, press Remove at its name and work it out again.

The fourth one there, Digital, asks for its levels
[on the trace itself](viewer.md#a-digital-channel-from-an-analog-one).

A recording you've already saved can have one too, if there's a voltage or a current in it. It's the
same form, under the same + Row. Your window, cursors, notes and decoders stay as they are, and Save
gives you the recording with the new channel and all of that in it. The channels you captured aren't
touched. To take the new one out again, press its name and choose Take it out. If a note is on it, you
have to change the note first.

The file you save has another content id than the one you opened. So a sidecar you keep beside the old
file, or a page that names its id, won't fit the new one. Your notes are inside it already.

### Moving and trimming in the view

[![SWDIO's grip, at the left of its row, dragged sideways to move SWDIO 80.28 ms later, which the row says after its name. Then the bar at the strip's left end is dragged in. What's left out is hatched there and washed in the rows, and the line at the foot says how much Save writes](img/converter/shape-day.webp)](img/converter/shape-day.mp4)

- **Move a channel in time** by dragging the grip beside its name sideways. If you're zoomed in far
  enough to see edges, it catches on another row's edge as it gets near. Hold Alt to stop it doing
  that.
- **Put it on another row** by dragging the grip up or down. A drag does the one or the other,
  whichever way it sets off.
- **Trim the capture** by dragging the thick bar at either end of the strip. It catches on edges, and
  Alt stops that too. What goes is hatched on the strip, and nothing is gone until you save. Escape
  takes back the last trim, and [Ctrl+Z](viewer.md#undo-and-redo) the changes before it too.
- **Trim to A and B** by putting [the two cursors](viewer.md#between-two-points) around what you want
  to keep, then pressing the scissors between their flags. Press them again to put back what was
  there.
- **Trim one channel** by pressing its name. Its row then has a bar at either end of its data, which
  you drag in the same way.
- **Type an exact time** over the one at either end of the strip. A channel's name has its own: how
  far it's moved, and what's kept of it.

### Setting it up like the last one

If you capture the same board again, you don't have to name everything a second time. Press the
capture's name, choose Take names and decoders from a recording…, and pick one you saved before. The
capture takes over its names, units, order and decoders. It matches channels by what the instrument
calls them, such as `digital_3`. Channels that the saved one doesn't have are left out, and a line under
the rows says how many. Tick any that you'd like to keep after all.

### Notes and decoders on a capture

You can add decoders and [notes](viewer.md#editing-annotations) before you save, and they go into
the file. If you move a channel, the decoders read it where you put it, and a note on that channel
moves too. A note on several channels moves once they've all moved by the same time. Some can't come
along: a note on a channel you left out, one outside the recording, and a name you gave to a decoded
item. The page says how many it left out. Give decoded items their names once you've saved.

### Adding another capture

Press the capture's name and choose Add a recording to this one…, or drop the file on the view. A
folder has an entry of its own, Add a Logic 2 export to this one…. Both are then on the same time
axis, each under a line with its name. + Row has both entries too.

Drag that line sideways to line the capture up with the first. It moves all of its channels, and
catches on edges as a single one does. The line then says which two edges met, such as PGOOD ↑ on
nRESET ↑, so you can see if it caught on the wrong one. You can also type the time in the line, such as
+184.9123 ms. The chevron before the name folds the capture's rows away, and the × after it takes the
capture out again.

If the two line up at one event and are apart at a later one, their clocks don't run alike. Go back to
the first event and press Hold it here in the capture's line. Then find an event as far from there as
you can, and drag the line again. This time the capture stretches from the place you held, and the line
says how far its clock is off, such as 38.0 ppm slow. Press that to let go.

Save then [merges](#merging-recordings) them. [The same things come along](#what-comes-along) as with
the command, even notes you haven't saved. You see the notes of every recording while you line things
up, and each moves with its recording. The decoders, overlays and persistence views show once you've
saved. The line under the rows says how many there are. If you want a new decoder on the result, save
first.

### Large captures

A Logic 2 export can be larger than your browser's memory, because the page reads it a piece at a
time. A `.sr`, VCD or CSV file has to fit. The page only uses one of your processor's cores, so for
a large capture the command is faster.

## Merging recordings

If two instruments watched the same thing, you can put both on one time axis. Convert each capture
first, then:

```sh
tickwave merge analyser.tickwave probe.tickwave -o both.tickwave
```

```text
both.tickwave: 2 channels, 9.029020000 s, 5 kB
```

Nothing is resampled, so every edge and sample stays exactly where its own instrument put it. If two
recordings have a channel of the same name, the second one gets its file's name in front, as in
`probe/CLK`. To take only some of a recording's channels, name them with the recording's number:
`--channel 2:CLK=PROBE_CLK`.

### Lining them up

A capture doesn't say what time of day it started, so both begin at 0 until you say how they fit.
The easiest way is something that both of them saw:

```sh
tickwave merge analyser.tickwave probe.tickwave \
    --anchor 1=nRESET:rise --anchor 2=RST:rise -o both.tickwave
```

That finds the first rise of nRESET in the first recording and of RST in the second, and moves the
second so that they lie on each other. You can give:

| Anchor | What it is |
|---|---|
| `nRESET:rise`, `nRESET:fall` | the channel's first rise or fall |
| `nRESET:rise@1.2s` | its first one from 1.2 s on, in that recording's own time |
| `@trigger` | the start of the note with that id |

If they all have the same one, say it once, without a number: `--anchor nRESET:rise`.

Choose something that only happened once, such as a reset or a burst. A signal that repeats every 10
ms fits just as well 10 ms too late, and nothing will tell you.

If you know the time instead, `--align 2=1.5ms` moves the second recording 1.5 ms later, and
`--align 2=-1.5ms` earlier.

### If the clocks drift apart

Two instruments' clocks never run at quite the same speed. If they differ by 20 ppm, their channels
are 20 µs apart a second after the edge you lined them up by. If both recorded the same periodic
signal, `info` measures it:

```sh
tickwave info --drift both.tickwave
```

It describes the recording, and the last line is the drift. Here both recorded a 10 ms marker, and
the probe's clock ran 1,000 ppm fast:

```text
drift: analyser.MARK (analyser.vcd) against probe.MARK (probe.vcd): +1000.0 ± 0.0 ppm, the stretch that would make the first tick as the second does, `--stretch 1=+1000.0ppm` in the merge; periods 10.000000 ms and 10.010000 ms over 900 and 900 rises, 0.5 µs and 1.6 µs rms off a straight line
```

Merge them again with the `--stretch` in that line, here `--stretch 1=+1000.0ppm`, and the drift is
gone. If you merged three or more, `info` leaves the option out, but `tickwave verify` with
[`--against`](#checking-a-recording-against-its-capture) gives it.

Without a periodic signal, use two events far apart. `--align 2=1s@1.0016s,9s@9.0024s` says that
what the second recording has at 1 s belongs at 1.0016 s, and what it has at 9 s at 9.0024 s. That
gives both the move and the stretch, and the farther apart the two are, the better. In either viewer, you
[do it by dragging](#adding-another-capture).

### Laying runs over each other

If you've captured the same thing several times, `--overlay` draws the analog channels that share a
name in one row, and on one scale if they're in the same unit:

```sh
tickwave merge run1.tickwave run2.tickwave run3.tickwave \
    --anchor @trigger --overlay -o runs.tickwave
```

The overlays are in a sidecar beside the result, `runs.annotations.toml`, with whatever else comes
along. A sidecar is a text file that goes with a recording, with its notes and its decoders. If
there's one by that name already, `merge` stops, so move it first.

### What comes along

The notes on each recording come along and stay on their edges, whether you or a program wrote them.
So do its decoders, overlays and persistence views. What was on a channel you leave out stays
behind, and `merge` says how much that was and why.

If two recordings have a note with the same id, the later one's gets its file's name in front, so
`boot` from `run2.tickwave` becomes `run2-boot`. Decoders and persistence views do the same, and
whatever refers to them follows. `merge` names each one it renamed.

How a recording opens, such as its order of rows and the part it starts on, isn't carried, since the
result is a new recording.

A channel that's worked out from others, such as a power, comes along if the ones it's from do. One you
made with `--digital` comes along without them, because its edges are in the recording.

If `merge` says that a sidecar "was made for" another recording, you've probably converted the
capture again with other settings. Its times may not fit any more. If they still do, change its
`recording_id` to the second id in that line.

### Cutting and moving in a merge

`--keep`, `--offset`, `--unit`, `--title` and `--meta` work as they do in a conversion. They go by
the names the channels have in the result. A time after `--keep` is in the channel's own recording,
before anything was moved.

## Opening a recording

```sh
tickwave open identify-swd.tickwave
```

If you have [the app](native-viewer.md), `tickwave-viewer`, beside `tickwave` or on your PATH, the
recording opens there. Otherwise it opens in your browser, in [the viewer](viewer.md). Its notes come
with it either way, whether they're in the recording or in a sidecar beside it.

Your own computer serves the page, and only to itself. It stays up until you press Ctrl-C. Over SSH, and
where there's no desktop, you always get the page, and its address to open somewhere else.

Save on the page writes your notes and decoders beside the recording. If the file has changed on your disk
meanwhile, it won't write over it.

| Option | What it does |
|---|---|
| `--at swd/read/377094557` | opens at a note, by its id, or at a [decoded item](viewer.md#citing-a-decoded-item) |
| `--window 377ms..378ms` | opens on that stretch |
| `--cursor 377.2ms` | puts a cursor there. Give it twice for A and B |
| `--persistence rises` | opens on that [persistence view](viewer.md#persistence-views) |
| `--sidecar notes.toml` | takes that sidecar, not the one beside the recording |
| `--module one_wire.wasm` | loads [somebody else's decoders](decoders.md#a-decoder-somebody-else-built). Give it again for another file |
| `--browser` | opens the page, even if you have the app |
| `--no-browser` | serves the page and only prints its address, for a browser you start yourself |
| `--port 8080` | serves the page on that port. Otherwise it's any that's free |
| `--native` | opens the app, and fails if you don't have it |
| `--new-window` | opens the app in a new window, not a tab |

The app takes a recording's `https://` address too. It also takes a capture that you haven't converted, if
you don't say where to open it.

## Reading what a viewer shows

If you've selected something odd in a viewer, an agent on your computer can look at the same thing.
It runs this:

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

  To ask more of ticks 623272 to 1208736:
    tickwave look --window 623272..1208736 /home/sam/captures/uart.tickwave
    tickwave edges --window 623272..1208736 /home/sam/captures/uart.tickwave TX RX
    tickwave measure --window 623272..1208736 /home/sam/captures/uart.tickwave TX
    tickwave render --window 623272..1208736 --channel=TX --channel=RX -o shown.svg /home/sam/captures/uart.tickwave
```

So you can say "decode what I selected", and it uses the baud rate you've just tried, even if you
haven't saved it. The last four look closer at the channels you have on screen: what they do there,
[their edges](#listing-edges), [the first one's periods](#measuring-times), and a drawing. The command asks [the app](native-viewer.md) and the pages of [`tickwave
open`](#opening-a-recording). It can only look, and a page on a website tells it nothing.

If you have more than one viewer open, name the recording: `tickwave viewing uart.tickwave`. Do the same
for one that you have in a tab behind another in the app. Without its name you get the tab in front, and
"Also open in it" lists the others.

`--json` prints it all for a program, with `"behind": true` on the tabs behind. `--recipe` prints only
the decoders, as [a recipe](#keeping-the-settings-in-a-file).

You can tell when it has happened. From the first time a program asks, an eye stays beside the
recording's name, in the app and on a page, until you close it. The recording's details say when it was
last read.

The exit status says what the command found:

| Status | What it means |
|---|---|
| 0 | one viewer answered, with something selected. With `--recipe` it doesn't matter if anything is |
| 1 | something else is wrong, for example that there's no such recording |
| 3 | no viewer is open, or none on that recording |
| 4 | the command isn't allowed to look |
| 5 | one viewer answered, with nothing selected |
| 6 | several answered. The one you used last comes first, and `--recipe` only prints their names |
| 7 | a viewer is open, but has nothing to say, for example because no recording is open in it |

### If an agent can't look

An agent often runs in a sandbox that refuses sockets, and that's how the viewers answer. The
command then exits with status 4. Let the sandbox use Unix sockets, or run the command outside it.
If it wants a folder, this is it:

| System | Where the viewers listen |
|---|---|
| Linux | `/run/user/<your user id>/tickwave/viewing`, or `~/.local/state/tickwave/viewing` if there's no such folder |
| macOS | `~/Library/Application Support/tickwave/viewing` |
| Windows | a named pipe |

Only you can ask your viewers, not another user of the same computer, and they don't listen on the
network.

## Looking at a capture you don't know

`tickwave look` says what each channel does and what stands out. Start there when somebody sends you
a capture, or when an agent has to find its way in one:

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
  UART, LOG: 612 bytes from 0 ms to 80 ms, the stretch that was tried, none with a decoding error, at 115,200 baud by its pulses
    tickwave decode bench.vcd -d uart:line=LOG,baud=115200 --list

What wasn't looked at
  Protocols other than UART, SWD, I2C and CAN weren't tried. `tickwave decoders` lists what there is

Next
  every burst and length of one channel:
    tickwave look bench.vcd LOG
  a picture of how long the pulses of LOG last:
    tickwave render bench.vcd --window 0ms..142.894399ms --lengths=LOG -o look-1.png
  how long after an edge of RELAY the next of LOG comes:
    tickwave measure bench.vcd LOG --after=RELAY:edge
```

This capture was made for the example. A relay's edges put short spikes on a serial line. If you'd like
to try the commands on it, it's `testdata/look/relay.tickwave` in tickwave's repository.

- **Each channel** comes first. `8.681 us × 3,888` is 3,888 pulses of that length, each
  within 5% of it. If they aren't, it also says from where to where they lie, as in `1.485 ms (698.8 us
  to 2.298 ms) × 2,598`. An analog channel has the levels it keeps to and its bursts.
- **Which follows which** names a channel whose edges come right after another's, as data does after
  its clock. Nothing does here.
- **Unlike the rest** has the pulses and bursts that don't fit in with the others, and the channels
  whose edges are beside them.
- **Reads as** has each protocol that a decoder read, how many errors were in it, and the command that
  lists what it says. It tries a few stretches of a busy channel, so there can be more errors in the
  rest.
- **What wasn't looked at** has what it left out, such as the times for which nothing was recorded.

What it can't tell, it leaves out. If nothing stands out, there can still be a fault.

[The picture it suggests](render.md#how-long-the-pulses-last) shows those eight places at a glance,
and [the measurement](#measuring-times) says that each comes 700 ns after the relay switches.

Name channels after the file to see only those, with every length and burst. `--window 8ms..27ms`
looks at a part. The times it prints go into `--window` as they are, for `look` and for `render`.
`--json` prints one object for a script, with its times in the recording's ticks. [JSON
answers](../../ANSWERS.md#what-look-writes) says what each key is. Its `tickwave` key is the version
that wrote it, since another version may find other things.

### Against one that works

With a capture of a board that works and one of a board that doesn't, ask what differs:

```sh
tickwave look works.vcd --against fails.vcd
```

```text
works.vcd: 200 ms, ticks of 1 ns, blake3:4b028e073721c878f594b860569b86ab1b93f3ecc97f2b01192ea4af6ad8f03e
against fails.vcd: 200 ms, ticks of 1 ns, blake3:c194c60e2718db05562535fb53ec75701ad26fa248fff1c60d0116cc23518e61
Both have VDD, PG, nRST, SCL and SDA.

Lined up where VDD rises, at 5 ms in works.vcd and 8.2 ms in fails.vcd: a time in fails.vcd is 3.2 ms later. It's the earliest edge in both of a channel that was still before it.
Compared 0 ms to 196.8 ms of works.vcd with 3.2 ms to 200 ms of fails.vcd.

What differs
  nRST rises 2.1 ms after PG rises in works.vcd, and 120 us after it in fails.vcd
  I2C, SCL as scl and SDA as sda: 40 transfers and 80 bytes in works.vcd; 3 transfers, none answered in fails.vcd
  SCL: 40 bursts in works.vcd, 3 bursts in fails.vcd; bursts of 56 edges in works.vcd, bursts of 20 edges in fails.vcd

The same to within 0.97 %: SDA first falls 804.3 us and 796.5 us after nRST rises; PG rises 1.894 ms and 1.892 ms after VDD rises; SCL first falls 5 us after SDA first falls; SCL: pulses of 5 us; 1 more, as near or nearer

What wasn't compared
  What is said over I2C on SCL and SDA
  Edges at other times, as other data would have them: SDA (694 and 24)
  Protocols other than UART, SWD, I2C and CAN

Next
  each by itself, with what wasn't looked at in it:
    tickwave look works.vcd
    tickwave look fails.vcd
  what is said over I2C in each:
    tickwave decode works.vcd -d i2c:scl=SCL,sda=SDA --list
    tickwave decode fails.vcd -d i2c:scl=SCL,sda=SDA --list
  a picture of the same stretch of both, where the first of these differs:
    tickwave render works.vcd --window 6.7ms..9.2ms -o look-1.png
    tickwave render fails.vcd --window 9.9ms..12.4ms -o look-2.png
```

These two were made for the example. The second board lets go of reset too soon, and its sensor
isn't answering yet when it's asked.

Record the same signals on both boards, under the same names. The two are lined up by the earliest
edge they share, on a channel that was still before it, so begin both recordings before the board
powers up. The answer names that edge. If it's one that has nothing to do with the board, such as a
button you pressed, the times counted from it mean nothing. Convert both captures without that
channel, with a `--channel` for each one you keep, and compare those.

Two boards never run alike to the nanosecond. Something seen a few times has to change by more than
a tenth to be listed as a difference, and something seen often by more than it varies in either
capture. The bytes on a bus aren't compared, only whether they're answered, how fast they come, and on
I2C whether a repeated START or a STOP ends a transfer. To see the bytes, run the two `tickwave decode`
commands under Next.

`--window` is a part of the first capture, and the same part of the other once they're lined up.
`--json` has [keys of its own](../../ANSWERS.md#what-look---against-writes) here.

## Listing edges

`tickwave edges` lists when channels change, with the time between one edge and the next. Here's what
the relay did to the serial line in [the capture above](#looking-at-a-capture-you-dont-know), around
the first odd pulse:

```sh
tickwave edges bench.vcd RELAY LOG --at 10.715161ms --around -1us..12us
```

```text
# bench.vcd: 142.894399 ms, ticks of 1 ns
# Edges of RELAY and LOG, from 10.714161 ms to 10.727161 ms
# tick    time          channel  to    after
10714461  10.714461 ms  RELAY    high  ?
10715161  10.715161 ms  LOG      low   12 us
10715461  10.715461 ms  LOG      high  300 ns
# 3 of 3 rows
# RELAY: low at the start, 1 edge, no gap recorded
# LOG: high at the start, 2 edges, no gap recorded
```

`after` is how long the channel had been still before that edge. The spike came 700 ns after the relay
switched and lasted 300 ns. `?` means there's nothing to count from, as before a channel's first edge.
If the instrument lost samples, a row says where the level stops being known, and another where it's
known again. No time is given across that.

| Option | What it does |
|---|---|
| `LOG:fall`, `LOG:rise` | only those edges of the channel. `after` still counts from the edge before, whichever way that went |
| `TXD` for `capture.TXD` | the last part of a name is enough, unless two channels share it. `look`, `measure`, `decode` and `render` take it too |
| `--level-of FAN` | adds what another channel's level was just before each edge, such as a data line at each edge of its clock. For an analog channel it's the value, such as the supply's as a motor starts |
| `--limit all` | lists every row. Without it you get the first 40, and how many there are |
| `--json` | writes [one object a line](../../ANSWERS.md#what-edges-writes) for a script, every row of them. The last holds `closing`, and an answer without it was cut off. Where samples were lost, there are rows that aren't edges |

These say which part of the recording you mean. `look`, `measure`, `render` and `export` take them too:

| Option | Which part |
|---|---|
| `--window 8ms..27ms` | that stretch. Leave an end out, as in `8ms..`, and it goes on to the recording's own |
| `--at 8.6ms --around -1us..12us` | from 1 us before that time to 12 us after it |
| `--window @boot` | the stretch of the note whose id is `boot`, from the sidecar or the recording itself |
| `--at @reset --around -1us..1us` | either side of where a note starts |

Times without a unit are ticks, the recording's own unit of time.

On a capture, each command converts what it needs and keeps nothing. `edges` and `measure` need only the
channels you name, `decode` those that its `-d` or `--recipe` reads, and `render` those of `--channel` and
its decoders. So on a large capture, name them. If you have a lot to ask, convert it once and ask the
recording.

## Measuring times

`tickwave measure` says how long a clock's periods are, how long after one channel's edges another's
come, or how long an analog channel takes to rise and fall. In the same capture, this is how long
after the relay switched something happened on the serial line:

```sh
tickwave measure bench.vcd LOG --after RELAY:edge
```

```text
# bench.vcd: 142.894399 ms, ticks of 1 ns
# How long after an edge of RELAY each edge of LOG comes, from 0 ms to 142.894399 ms
# count  least   nine tenths  median  most    mean
      8  700 ns  700 ns       700 ns  700 ns  700 ns
# Left out: 6,567 edges of LOG with no edge of RELAY since the one before, 1 edge cut off by a gap or an end
# LOG: 6,576 edges, no gap recorded
# RELAY: 8 edges, no gap recorded
```

The relay switched eight times, and a spike came 700 ns later every time. The line's other edges have
one of its own before them, not one of the relay's, so they're left out and counted.

| You ask for | You get |
|---|---|
| `CLK` | the clock's periods, from each rise to the next. `CLK:fall` goes from fall to fall |
| `CLK:fall --after CLK:rise` | how long each high pulse is |
| `DATA --after CLK:rise` | how long after a rise of the clock the data changes |
| `DONE --after START:rise --level-of BUSY` | the same with `BUSY` low and with it high, each in a row of its own. The level is the one just before each is timed from |
| `VDD --between 0.5V..2.8V` | how long an analog channel takes from one value to the other, both ways. One that turns back on the way is counted apart, with how far it got |

- **`nine tenths`** is from where to where nine tenths of them lie, without the shortest and the
  longest few.
- **`mean`** has everything in it, so on a clock that stops now and then, the pauses are in there too.
- **No one figure stands for these** means they're spread too far for that, as on a clock that changes
  speed. Go by the list then.
- **The list** comes where they aren't all alike. It has each length, how many there are, and where
  the first one starts, which goes into `--window` or `--at` as it is.

Nothing is measured across lost samples. `--json` writes it all for a script, in the recording's ticks,
and [JSON answers](../../ANSWERS.md#what-measure-writes) says what each key is.

## Letting an agent write notes

An agent that has found something can put a note there, and you see it in the viewer. It needs a
recording, not a capture, as a note goes in a [sidecar](../../ANNOTATIONS.md) beside it:

```sh
tickwave annotations add bench.tickwave --window 10.715161ms..10.715461ms \
    --channel LOG --kind spike --label "300 ns low, 700 ns after RELAY switches"
```

```text
added agent/spike/10715161  10715161..10715461  LOG
# In bench.agent.jsonl, which is new. bench.annotations.toml is new too, and includes it.
# To send the recording with its notes, as one file: tickwave bundle bench.tickwave --agent-notes -o bench.bundle.tickwave
# The sidecar checks: 1 annotation, 0 hand-written and 1 generated.
```

Reload the page to see a note that was written while you had it open. In [the app](native-viewer.md),
open the recording again.

The agent's notes have a file of their own. In yours, `bench.annotations.toml`, only the line that
includes it is added, and what you wrote stays as it was. Several agents can write at once. Give each
a `--source`, such as `agent-uart`, to tell their notes apart.

That one line does change your file. If you're adding notes in a viewer when an agent writes its first,
Save tells you the file changed on disk, and doesn't write over it. Save your version as a file of its
own then, and open the recording again. After that, an agent's notes don't get in the way of yours.

| To | Run |
|---|---|
| say more in a note | `add` with `--text "…"`, or with a figure, as `--value low="300 ns"` |
| mark one time, not a stretch | `add` with `--at 10.7ms` |
| change a note | `tickwave annotations change bench.tickwave agent/spike/10715161 --label "…"` |
| take one out | `tickwave annotations remove bench.tickwave agent/spike/10715161` |

The bin on an agent's note takes it out on the [Open page](viewer.md#editing-annotations) too, in a
recording from your computer.

`change` and `remove` leave a note that you wrote alone, unless they're given `--hand-written`. A
note that wouldn't check, such as one past the end of the recording, isn't written.

## Teaching an agent to use tickwave

An agent finds its own way in the commands from their `--help`. Where that isn't enough, tickwave has
[skills](https://agentskills.io) for it, short instructions that an agent reads once a task calls for
them:

| Skill | What it's for |
|---|---|
| `tickwave-embed` | putting a recording on a web page |
| `tickwave-logic-mso` | getting a recording from a Saleae analyser: in a script, or from a `.sal` file or an export |
| `tickwave-read-capture` | finding out what a capture shows. It's short, and sends the agent to `tickwave look` |

```sh
tickwave skill --install
```

That puts them in your home folder, in `.agents/skills`, for every project. If you have a `.claude`
folder there, they go into it too, for Claude Code. To have them in one project only, name its folder,
as in `--install=.`. When you update tickwave, install them again. `tickwave skill tickwave-embed`
prints one, if you want to read it first.

## Describing a recording

`tickwave info` says what's in a recording, or in a capture:

```sh
tickwave info identify-swd.tickwave
```

```text
0.523583100 s at 1000000000/1 ticks a second, 2 channels, blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697
  source 0: saleae-binary-1 at 1000000000/1 ticks a second, its tick 0 at 0: digital_3_0.bin, digital_3_1.bin
  SWCLK        digital, 15286 edges, starts 1, known to 0.523583070 s (digital_3_0)
  SWDIO        digital, 1874 edges, starts 1, known to 0.523583100 s (digital_3_1)
0.005 MB: footer 844 bytes, 2 blocks of 1424-1727 bytes, median 1727
  SWCLK        overview strip at 2^21
  SWDIO        overview strip at 2^24
```

- **The first line** has its length, how finely it tells time, here 1 ns, and its content id. The id
  stays the same as long as the channels and their names do, however the file is packed. It's what a
  sidecar's `recording_id` has to be.
- **Each source** is an instrument, with the files it came from.
- **Each channel** has its edges or samples, and at the end what the capture called it. One made with
  `--digital` says which channel it's from, and at which levels it turns. If the instrument lost data,
  the line says so, as in "but for 1 gap of 0.250 s: 100..350". Up to three gaps have their places
  there, in ticks. `--json` has them all.
- **The rest** is how the file is laid out, which only matters if you're [making it
  smaller](#re-cutting-a-recording).

`--json` prints it for a script.

## Checking a recording against its capture

`tickwave verify` compares every edge and sample of a recording with the capture it was made from.
The converter doesn't do that by itself, so do it before you delete a capture, or publish what you
made of it:

```sh
tickwave verify identify-swd.tickwave --against identify-swd/
```

```text
identify-swd.tickwave: matches identify-swd/
```

If you cut the recording or moved a channel, it compares the part that's there. For a merged one,
give `--against` once for each recording in it, in the same order as you merged them. Each can be
the recording or its capture.

A channel you made with `--digital` isn't in the capture, so it can't be compared, and a line says so.

If you haven't got the capture, leave `--against` out. That checks that the file is whole and hasn't
been damaged.

## Decoding a recording

`tickwave decode` reads a bus without a viewer, from a recording or straight from a capture:

```sh
tickwave decode boot.sr -d uart:line=TX --list
```

```text
200.0000 ms  boot, reset by power\n
2.0000000 s  tick 1, temp 20.1\n
4.0000000 s  tick 2, temp 20.2\n
```

`-d` names the decoder, then after a colon its channels and settings: `-d uart:line=TX,baud=9600`.
`tickwave decoders` lists the decoders, and `tickwave decoders uart` says what the UART one takes and
what it finds, with a `-d` to copy, and the same as a table for a sidecar. [The decoders](decoders.md)
says what each one needs.

- **You can leave the channels out** if they have the names the decoder looks for. `-d swd` finds
  SWCLK and SWDIO, and a line says what it took.
- **To go further up**, give one after the other: `-d swd -d adiv5 -d mem-ap`. Each reads the one
  before it.
- **For two of the same**, name them: `-d tx=uart:line=TX -d rx=uart:line=RX`.
- **If a value has a space**, put quotes round it all: `-d 'i2c:held=1 ms'`.

What you get depends on what you ask for:

| Option | What it prints |
|---|---|
| none | how many of each kind of item it found |
| `--list` | a line for each item, with its time, its kind and its label. A UART gives its text, and a bus its transfers with their bytes |
| `--list --gaps` | the same, with how long the bus was idle before each line, such as `+23.960 µs`. A line that starts before those above it have ended has `-` |
| `--json` | [a line of JSON](../../DECODING.md#from-the-command-line) for each item, with its fields and its citation |
| `--kinds dp-read,dp-write` | only those kinds, by the names the counts have. `'mem-ap/*'` is every kind of one decoder |
| `--from 377ms --to 378ms` | only what's in that stretch |

`--list` writes what repeats once. Here a probe asks a chip that doesn't answer, a thousand times:

```text
1.030000 ms  transfer  Read DP 0x00: no response
1.030250 ms  request  Request
1.030250 ms  no-ack  No acknowledge to a read DP 0x00
1.034250 ms  ack  Turnaround and acknowledge: no response
# the 4 lines above come 993 times more, the last from 475.153910 ms
475.632722 ms  transfer  Read DP 0x00: OK, 0x0BC11477
```

It does so where the same lines, up to 64 of them, come three times or more in a row and only their
times differ. `--json` writes each one.

In the JSON, `start` and `end` are in ticks, the recording's own unit of time. `tickwave info` says
how many there are in a second.

If a decoder finds nothing on a line that has edges, a warning says which channel and settings to
check. The command still succeeds, so if a script depends on it, have the script look at the counts.
If a decoder has to stop, you get what it had found, and why it stopped, and the command fails.

### Keeping the settings in a file

If you use the same decoders again and again, put them in a file. That's called a recipe:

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

A sidecar has the same tables, so you can copy them from one to the other. Without `-d` or
`--recipe`, `decode` runs those in the sidecar beside the recording, or else in the one inside it, or
in the one you name with `--sidecar`.

The settings are the ones `tickwave decoders` lists. A choice goes in quotes, and so does a time,
with its unit:

```toml
[[decode]]
id = "uart-rx"
decoder = "uart"
version = 1
inputs = { line = "RX" }
settings = { baud = 57600, parity = "odd", stop = "2", inverted = true }
```

### Writing the decode into the recording

Whenever somebody opens a recording with decoders, the viewer has to decode it from the start. For a
long JTAG or cJTAG capture that takes minutes. So you can have it done once, and keep what the
decoders found in the recording. That's its decode record:

```sh
tickwave decode capture.tickwave --record
```

```text
capture.tickwave: decode record of 2 analyses, 0 checkpoints, 230 bytes, in 0.0 s
```

It runs the decoders in the sidecar beside the recording, or else those the recording has in it, and
changes the file itself, or writes a copy if you give it `-o`. If you saved the recording from the
Open page with your decoders added, it has them. The page [can write the record
too](viewer.md#sending-a-recording-to-somebody).

Do this last. Bundling, merging, repairing and re-cutting a recording all drop its record. If you
change the decoders, or get a newer tickwave, the record may not fit any more, and a view then
decodes from the start as before. To find out:

```sh
tickwave decode capture.tickwave --check
```

```text
capture.tickwave: its decode record is current for 2 analyses
```

If it isn't, write it again. `--check --full` also decodes everything again and compares.

## Checking a sidecar

If you write a [sidecar](../../ANNOTATIONS.md) by hand, or a program of yours does, this finds the
mistakes in it:

```sh
tickwave annotations check identify-swd.tickwave
```

```text
identify-swd.annotations.toml: 695 annotations, 8 hand-written and 687 generated, all check
```

It takes the sidecar beside the recording, or the one you name with `--sidecar`. It doesn't look at
one that's bundled in the recording. If something is wrong, you get every problem in one go, and the
command fails:

```text
identify-swd.annotations.toml: annotation 1: ref "swd/wait/1" does not resolve
Error: 1 problem
```

So put it in the build of your page, and the build stops before a broken reference goes out.
[Checks](../../ANNOTATIONS.md#checks) lists what it looks for. `--json` prints the notes as a viewer
reads them, with their times in ticks.

If a sidecar was written for a newer tickwave than yours, a warning names what yours leaves out.
That doesn't count as a problem.

### Checking what a sidecar decodes

The plain check doesn't run the decoders, and says so if your sidecar has any. Add `--decode` then. It
also finds a decoder that tickwave doesn't have, a setting it doesn't take, or a name you gave to a
decoded item that isn't there.

If your page cites a [decoded item](viewer.md#citing-a-decoded-item) directly, check that with
`--cite`, once for each. The sidecar has to have the decoders in it. This one has the two from [the
recipe](#keeping-the-settings-in-a-file):

```sh
tickwave annotations check identify-swd.tickwave \
    --cite swd/transfer/377536228 --cite adi/dp-write/377536228
```

```text
identify-swd.annotations.toml: resolved 0 aliases of decoded items and 2 citations from the decode record
identify-swd.annotations.toml: --cite adi/dp-write/377536228: names a dp-read, not a dp-write
Error: 1 problem
```

If the recording has no [decode record](#writing-the-decode-into-the-recording), the check decodes
it all, and the missing record counts as a problem too, though a build can [tell that
apart](#in-a-script). With `--full` it decodes everything even if there is one, and compares the
two. [The worked example](worked-example.md#check-the-citations) does all this on a published
capture.

### Checking a persistence view

`--persistence rises` checks a [persistence view](viewer.md#persistence-views) that your page shows:
that the sidecar has it, and that there's something in it to see.

## Bundling a sidecar into its recording

```sh
tickwave bundle identify-swd.tickwave -o identify-swd.bundle.tickwave
```

```text
identify-swd.bundle.tickwave: identify-swd.tickwave with 695 annotations
```

The new file has the notes and the decoders in it, so you only have one to send, and it opens with
them anywhere. That's also what Save on the Open page gives you. `-o` can be the recording itself.
If the sidecar isn't the one beside it, name it with `--sidecar`.

[An agent's notes](#letting-an-agent-write-notes) are left out, and a line says how many. To send them
along, give `--agent-notes`. The Open page sends them unless you take the tick off.

In a build, `--check` says whether a recording still has the sidecar in it as it is:

```sh
tickwave bundle --check identify-swd.bundle.tickwave \
    --sidecar identify-swd.annotations.toml
```

## Cutting a part out of a recording

If the interesting bit of a long recording is half a millisecond, you can send just that:

```sh
tickwave trim identify-swd.tickwave --window 376.7ms..377.2ms -o attach.tickwave
```

```text
attach.tickwave: 2 channels, 0.000500000 s of 0.523583100 s, 3 kB, with 14 annotations, 681 outside it left out
```

The recording stays as it is, and the new one has the notes and the decoders in it. It opens where the
recording does, if that's in the part you keep.

`--window @dpidr-read` takes the stretch that a note covers, and `--at 377.1ms --around -20us..60us`
takes what's around a moment.

Time starts at 0 again, and the notes move along with the edges they mark. Whatever a page cites, such
as `swd/read/377094557`, keeps its name in the new recording. A transfer that the cut goes through isn't
decoded any more. A session that it goes through starts at the cut instead, with only the transfers that
are left, so that one has another name. If the recording had [its decode written into
it](#writing-the-decode-into-the-recording), write it again.

The new recording says which part it holds, so you can check it against the whole one:

```sh
tickwave verify attach.tickwave --against identify-swd.tickwave
```

Both viewers do the same: [put cursors A and B on its ends and press the
scissors](viewer.md#sending-only-a-part-of-it).

## Publishing a recording

Any web server can serve a recording, and [Elements](../../web/README.md#the-elements) says how a
page shows it. What you have to decide is where its notes go:

- **In the recording**, if it travels by itself, as a download or an attachment. Bundle it, then
  [write its decode record](#writing-the-decode-into-the-recording).
- **In a sidecar beside it**, if you're still changing them. Name it in the page's `annotations`.
  The recording and its decode record then stay as they are.

And how your readers see it:

- **`<tickwave-ref>`** is for a sentence that says something about the capture. Point at the phrase,
  and the stretch it's about opens beside it.
- **`<tickwave-inset>`** puts a stretch in the page as a figure.
- **`<tickwave-view>`** is the whole capture, for somebody who wants to look around. In your page
  it's for reading. Open in tickwave, beside its name, takes your reader to the same place on the
  Open page, with the lists and the rest of the tools.

## Exporting a recording

To take a recording into another program, export it, as a VCD file or as a sigrok session. The end of
the name you give it says which:

```sh
tickwave export identify-swd.tickwave -o identify-swd.vcd
tickwave export identify-swd.tickwave -o identify-swd.sr
```

```text
identify-swd.vcd: 2 channels, 0.523583100 s, timescale 1 ns, 240 kB
identify-swd.sr: 2 channels, 0.523583100 s, 523583100 samples at 1 GHz, 568 kB
```

A VCD is what simulators and most waveform viewers read. A session is for PulseView and sigrok-cli.
Give `--channel` once for each channel you want, and `--window 376ms..390ms` for only a part. Both
viewers do the same from a menu, with [Export…](viewer.md#taking-it-into-another-program).

Your notes stay behind, and so do decoded items, units, and any channel worked out from others.
sigrok calls every analog channel volts, so if yours is a current, tell whoever gets the file.

### What changes in a VCD

The times stay the recording's own, so a part from 376 ms starts at 376 ms. Where samples were lost,
or a channel wasn't recorded yet, a digital channel is `x` and an analog one is `nan`.

A name can't have a space or an accent in it, so those become `_`. And a VCD counts in units from 1 s
down to 1 fs, which some clocks don't fit: a tick of a 96 MHz clock is no whole number of any of
them. Then the times are rounded, by less than a femtosecond unless the capture is over 9 seconds
long. Whichever of these happens, a line says so.

### What changes in a sigrok session

A session is samples at one rate, and it starts at 0. You get the lowest rate that has a sample at
every edge, so no edge moves. For a long capture with one edge out of step that can come to a lot of
samples. Over 4 GB, `export` stops and names a rate that would do:

```sh
tickwave export identify-swd.tickwave --rate 50M -o identify-swd.sr
```

```text
samples were lost or not recorded in 1 place: a digital channel holds the level before, or else the one after, and an analog one is NaN
a change between two samples shows at the later one, up to 20 ns late
between two samples, and so left out: 78 pulses
identify-swd.sr: 2 channels, 0.523583100 s, 26179155 samples at 50 MHz, 49 kB
```

At a rate of your own, look at what it says it left out. A pulse shorter than the time between two
samples can be gone.

A session also can't say that something isn't known. Where samples were lost, a digital channel keeps
the level it had, and an analog one is `nan`.

## Repairing a recording

If a recorder crashed, or the disk filled up, its file stops short and won't open. `tickwave repair`
finishes it:

```sh
tickwave repair identify-swd.cut.tickwave -o identify-swd.tickwave
```

```text
identify-swd.tickwave: 2262 of 3000 bytes kept, to 0.523583100 s
```

In a browser, open the file on [the Open page](https://escapement-project.github.io/tickwave/open.html)
and press Repair a copy.

You get everything up to where the recorder last wrote all its channels out. If it doesn't do that
as it goes, you get what's whole of each channel, and some can end earlier than others. If the
recorder also wrote notes, the new recording has those, and the command puts them in a file beside it
too.

One that was cut, moved or merged can't be repaired, so make it again from its captures.

## Re-cutting a recording

A recorder that writes to disk often, so that a crash loses little, leaves a file of many small
pieces. That makes it larger than it needs to be, and `tickwave recut` packs it again:

```sh
tickwave recut energy.tickwave -o energy.recut.tickwave
```

```text
energy.recut.tickwave: 14 kB from 18 kB
```

Every edge and sample is the same, and so is its content id.

## In a script

- **What you asked for goes to standard output**, and everything else, warnings too, to standard
  error. So you can pipe `info`, `decode` and `--json` straight on.
- **A file is written whole or not at all.** If there was one by that name, it's replaced, and a
  line says so. A command won't write over a file you made read-only, or one it's reading, except
  that `decode --record` and `bundle` can change a recording in place. Only `render` and
  `export` write a file to standard output.
- **`-v`** puts the time in front of each line. When it makes a recording, it also gives its content
  id and how long it took.
- **What `look`, `edges` and `measure` write with `--json`** is in [JSON answers](../../ANSWERS.md), key
  by key, and [Decoding](../../DECODING.md#from-the-command-line) has the same for `decode`.

The exit status is 0 if it worked, 1 if there's a problem, which the last lines name, and 2 if the
command line made no sense. [`tickwave viewing`](#reading-what-a-viewer-shows) has its own, and a
few commands have more:

| Status | From | What it means |
|---|---|---|
| 3 | `annotations check` with `--decode`, `--cite` or `--full`, `decode --check` | the decode record is missing or out of date, and nothing else is wrong. Write it with `tickwave decode --record` |
| 3 | `bundle --check` | the recording has another sidecar in it. Bundle it again |
| 3 | `chart --check` | a [chart's file](../../CHARTS.md#charts-from-recordings) is out of date or missing. Run `tickwave chart` again |
| 4 | the same commands as in the first row, and `chart` | the decode record is damaged or wrong. That's a fault in tickwave, so please [report it](https://github.com/Escapement-Project/tickwave/issues) with the recording |
| 5 | any command that takes a channel's name | the recording has no channel by a name you gave. The message lists the ones it has |
| 5 | a command given a note's id | no note has that id. The message lists those that come closest |
| 6 | [`edges`](#listing-edges), [`measure`](#measuring-times) and `render --lengths` | a channel you named has no edges, as an analog one, or no values for `--between`. One whose level never changes is no problem: the answer is empty, and the status is 0 |
| 6 | a command given `@ID` | the id is a decoded item's, and it takes a decode to find where that is. Give its times instead |

If only the decode record is out of date, the page still works, and its readers wait while it
decodes. So a build can let that one pass, and stop on the rest.

## When a command fails

The last line, after `Error:`, says why. [When a recording won't open or
convert](viewer.md#when-a-recording-wont-open-or-convert) has what the Open page says.

About the file:

- **"no trailer at the end: a tickwave recording cut off or still being written, or not one at
  all"** The recorder is still writing it, or stopped too early. If it has stopped, [`tickwave
  repair`](#repairing-a-recording) finishes the file.
- **"this is a sigrok session, and this command reads recordings"**, or the same of another capture.
  The message goes on with the `tickwave convert` line you need.
- **A `.sal` file from Logic 2.** tickwave doesn't read those. [Export the raw
  data](#from-a-logic-2-export) instead.
- **"this is a DSView capture, which only DSView reads"** In DSView, choose File, then Export, and
  convert the CSV or VCD file it writes.

About its channels:

- **"no channel …"**, or **"no digital_3_9.bin in the export"** The capture has no channel by that
  name. [`tickwave info`](#naming-your-channels) lists the ones it has.
- **"… channels, and a recording holds at most 4096: name the ones to convert"** Take the ones you
  want with `--channel`.
- **"an offset of … is … ticks, more than 0.01 of a tick off the grid"** The capture doesn't tell
  time that finely. [Move the channel](#moving-a-channel) by a whole number of its steps.

About a Logic 2 export:

- **"… analog chunks"** The analog channel was captured in several pieces, with time missing between
  them, and only one in a single piece converts. Leave it out: name the others with `--channel`.
- **"… lies … samples off the sample grid"** It wasn't captured at the `--rate` you gave.
- **"records a sample rate of … Hz, which does not divide the … Hz given"** The file says its own
  rate, so leave `--rate` out. If the export has channels that don't say theirs, give the rate those
  were captured at.
- **"records a sample rate of … Hz, which does not divide …'s … Hz"** The two files' rates don't fit
  in one recording. Convert them apart, and [merge them](#merging-recordings).

About a CSV file:

- **"row 7, column 1: … is no time"** Times have to be plain numbers that count up. If that row is a
  note under the table, delete it.
- **"the times' column is headed …, which gives no unit"**, or **"has no header to give their
  unit"** Write what they're in at the top of the column, as `Time [s]` or `Time [ms]`.

About the command itself:

- **"this tickwave was built without the browser viewer"** To open a recording in your browser, the
  program needs the viewer inside it. A release has it. If you built the command yourself, the message says how to
  add it.

## Getting it

Each [release](https://github.com/Escapement-Project/tickwave/releases) has the command, with the
viewer inside it, for Linux, macOS and Windows. [Getting
started](getting-started.md#install-tickwave) says which file is yours. To make sure that it's what
the release has, download `SHA256SUMS` next to it. On Linux:

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

```text
tickwave-vX.Y.Z-x86_64-unknown-linux-musl.tar.gz: OK
```

[Building and testing](../../README.md#building-and-testing) says how to build it yourself.

## How it works inside

You don't need any of this to convert a capture. It's here if you want to know how far to trust one.

### Times

A recording counts time in ticks, and every edge lies on a whole one. A tick is the finest step of
time the capture has: a sample, or for a VCD file its timescale. For a CSV file it's one unit in the
last decimal place of the times, down to 1 ps. If an edge in a Logic 2 export is more than a
hundredth of a tick off, the export is refused, and no edge is moved to make it fit.

If a CSV file's times were rounded, as they are at 48 kHz in microseconds, the converter takes the
simplest sample period that puts every sample within a tick of its row.

### Analog channels

An instrument measures in steps, but a capture usually only has the volts. So the converter looks
for the largest step that gives every value in the channel. If there's one that gives them all back
exactly, it stores whole numbers of that step, and a reading shows no finer than the step. If not,
it stores the values as they came, and a reading shows four figures.

If a channel only has a few values, that step can be larger than the instrument's own.

### A merge's ticks

Two instruments count time differently, so a merged recording gets a tick that fits both: 500 MHz
and 96 MHz go together at 12 GHz. Each channel still knows its own instrument's tick, so a reading
shows no more digits than that instrument had. If the instruments' rates have no common multiple
below 2^53, it ticks as the fastest of them does.

### Blocks

A recording is made of compressed blocks, and a page only fetches the ones it draws. If your page
shows short stretches of a long capture, smaller blocks mean less to download for each, though the
whole file gets larger. `--block-kib 256` makes them a quarter of the usual size, and `--level` sets
how hard they're compressed, from 1 to 22, usually 19. `convert`, `merge` and `recut` take both.

A block that comes to more than 64 MiB once it's unpacked is refused, in case a file is made to fill
your memory. `--max-decoded-mib` raises that, but tickwave doesn't make blocks that large.

## Where next

- [The viewer](viewer.md): what you do with a recording once you have it.
- [The decoders](decoders.md): what each one needs, and what it shows.
- [Rendering a figure](render.md): a part of a recording as an SVG or a PNG.
- [A worked example](worked-example.md): a measurement from a published recording, put in a page's
  text.
- [Sidecar](../../ANNOTATIONS.md): what goes in one, if you write it by hand.
- [Format](../../FORMAT.md): what's in a `.tickwave` file, for a program that reads or writes one.
