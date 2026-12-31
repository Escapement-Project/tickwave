# Python

The `tickwave` package opens a recording as [numpy](https://numpy.org) arrays. They come with the
channels' names and exact times, and they say where nothing was recorded. Anything a decoder reads on
the wires is an array too.

```python
import tickwave

rec = tickwave.open("identify-swd.tickwave")
clk, dio = rec.edges("SWCLK"), rec.edges("SWDIO")

# SWDIO as each rise of SWCLK samples it
bits = dio.level_before(clk.rises)
print(len(bits), "bits, the first at", rec.seconds(clk.rises[0]), "s")

reads = rec.items("swd/transfer", recipe="swd")
for start, label in zip(reads.start[:3], reads.label[:3]):
    print(start, label)
```

```text
7643 bits, the first at 0.376720063 s
377094557 Read DP 0x00: OK, 0x6BA02477
377230478 Write DP 0x00: OK, 0x0000001E
377277681 Read DP 0x0C: OK, 0x00000000
```

A recording is tickwave's own file, which holds a capture from your logic analyser or scope. [Make
one](#from-a-capture) of a capture first. When you've found something, the same file opens in [the
viewer](viewer.md), so you can look at it or send it to somebody.

## Getting it

It needs Python 3.11 or later. The [release](https://github.com/Escapement-Project/tickwave/releases)
has a wheel for each system, beside the other downloads. Get the one for yours and install the file:

| System | The wheel ends in |
|---|---|
| Linux on x86-64, with glibc 2.28 or later | `manylinux_2_28_x86_64.whl` |
| macOS on Apple silicon | `arm64.whl` |
| Windows on x86-64 | `win_amd64.whl` |

```sh
pip install tickwave-X.Y.Z-cp311-abi3-manylinux_2_28_x86_64.whl
```

It isn't on PyPI, so `pip install tickwave` won't find it.

## From a capture

`convert` takes what [`tickwave convert`](converter.md) does: a sigrok session, a VCD file, a CSV
table, or the folder of a raw binary export from Logic 2. It writes a recording and opens it:

```python
rec = tickwave.convert("bench.sr", "bench.tickwave")
rec = tickwave.convert("export/", "boot.tickwave",
                       {"digital_3_0": "SWCLK", "digital_3_1": "SWDIO"})
```

Name channels and you get only those, under the names you gave. If there's a file at that path
already, you get a `FileExistsError` and the file stays as it was.

### Straight from Saleae's automation API

If a script of yours records with Saleae's [automation
API](https://saleae.github.io/logic2-automation/), hand the capture over:

```python
import tickwave.saleae

with manager.start_capture(device_id=mso, device_configuration=device,
                           capture_configuration=trigger) as capture:
    capture.wait()
    capture.save_capture("boot.sal")
    rec = tickwave.saleae.record(capture, device, "boot.tickwave")
```

The channels keep the names your configuration gives them. One that you record as analog and digital has
a single name there, so its digital half gets `_digital` after it: `VDD` and `VDD_digital`.

Save the `.sal` first, as above: if anything fails inside the `with`, the capture is gone once it ends.

If all you have is the `.sal`, convert that. Saleae's software has to read it, so give the `Manager`
too:

```python
rec = tickwave.saleae.convert(manager, "boot.sal", "boot.tickwave")
```

You get every channel in it, under the names they have in Logic 2. To see what's there before you wait
for an export, `tickwave.saleae.channels("boot.sal")` lists them, without Saleae's software:

```python
{'analog_0': 'VDD', 'digital_3_0': 'digital_3_0', 'digital_3_1': 'digital_3_1'}
```

Nobody named the last two, so they're called what an export calls their files: port 3, channels 0 and
1. Give `convert` the ones you want and what to call them, and you get only those:

```python
rec = tickwave.saleae.convert(manager, "boot.sal", "boot.tickwave",
                              {"digital_3_0": "SWCLK", "digital_3_1": "SWDIO"})
```

An MSO's two digital ports start a little apart. Each channel has all that its port recorded, and
[`unknown`](#where-nothing-was-recorded) covers the time before the later one began.

While it works, the raw export lies in a folder beside the recording, so the disk needs room for that.
Saleae's server has to run on the same machine.

## Times

Times are ticks: whole numbers, counted from the start of the recording. How long one is depends on
the instrument, and `rec.seconds(ticks)` turns one or an array of them into seconds. Do your
arithmetic on the ticks, which are exact, and convert the result.

Where a call takes `start` and `stop`, give ticks or a time with its unit. `stop` isn't included:

```python
rec.edges("SWCLK", "377 ms", "378 ms")
```

## What you can ask for

| Call | What it gives |
|---|---|
| `rec.channels` | each channel's `name`, `kind`, `unit` and `known`, the span it was recorded over |
| `rec.edges("SWCLK")` | `ticks`, or only the `rises` or `falls`. `first` is the level at the start |
| `dio.level_before(ticks)`, where `dio` is some `rec.edges` | the level just before each of those ticks, or -1 where it isn't known. `level_at` is the level from the tick on |
| `rec.edges("VBUS", low=0.8, high=2.0)` | the edges of an analog channel, which rises where it reaches `high` and falls where it reaches `low` |
| `rec.samples("I")` | `values`, in the channel's unit. If they're evenly spaced, `first` and `step` say where they are, and `ticks` has each one's place either way |
| `rec.periods("SWCLK")` | how many periods there are, the `mean`, `least` and `most`, and how long the clock is `high` in one. `mixed` is true where no one figure stands for them, as where the clock changes speed |
| `rec.items("swd/transfer", recipe="swd")` | [what a decoder read](#decoded-items) |
| `rec.annotations` | the notes, by place or by id: each has its `id`, `label`, `start`, `end` and `channels` |

The notes and the decoders' settings come from the sidecar beside the recording, the text file that a
viewer saves, such as `boot.annotations.toml` for `boot.tickwave`. Without one, they come from inside
the recording.

`help(tickwave.Recording)` has the rest, and an editor shows it as you type.

## Where nothing was recorded

An instrument can lose samples, and one channel can start later or end sooner than another. `unknown`
has the spans where that's so, in what you asked for:

```python
print(rec.samples("I").unknown)
```

```text
[[ 960000 1008000]
 [1776000 2000000]
 [2768000 2880000]]
```

Nothing is made up to fill them. `level_at` and `level_before` give -1 there. Samples that were lost
aren't in `values` at all, so two values next to each other can lie on either side of a gap. `ticks` says
where each one belongs.

## Decoded items

Ask for a kind of item, and say how to decode it. `recipe` is what [`tickwave decode
-d`](converter.md#decoding-a-recording) takes, and `tickwave decoders` lists the decoders:

```python
bytes_ = rec.items("byte", recipe="uart:line=TX,baud=115200")
reads = rec.items("mem-ap/mem-read", recipe=["swd", "adiv5", "mem-ap"])
```

Each item has a `start`, an `end`, a `label` as the viewer writes it, and an `item`, the name by which
[a note or a page can point at it](viewer.md#citing-a-decoded-item). Its fields are columns too:

```python
transfers = rec.items("swd/transfer", recipe="swd")
waits = transfers["ack"] == "WAIT"
print(waits.sum(), "transfers were told to wait")
```

Some items lack a field, as a transfer that was told to wait has no data and no parity. The column is
then a masked array, and numpy leaves those items out of whatever you do with it. In a condition on two
columns that drops an item the other one is true of, so fill the column first:

```python
import numpy as np

bad_parity = np.ma.filled(transfers["parity"], "") == "bad"
failed = (transfers["ack"] != "OK") | bad_parity
```

An item can start before its first edge. An SWD transfer starts half a clock before the first rise of
its clock, so that the whole bit is in it. To time something from that rise, look it up:

```python
rises = rec.edges("SWCLK").rises
first = rises[np.searchsorted(rises, transfers.start)]
```

If the recording already says how it's decoded, leave `recipe` out. It can also be the path of a file of
`[[decode]]` tables, as the viewers write them.

## Cutting and merging

`trim` writes part of a recording to a new one, and opens that:

```python
fault = rec.trim("fault.tickwave", "376 ms", "380 ms")
```

The notes in that part and the decoders come along, so you can send the file to somebody as it is.

`merge` puts recordings on one time axis. If two instruments saw the same edge, say where each of them
has it:

```python
board = tickwave.open("board.tickwave")
supply = tickwave.open("supply.tickwave")
both = tickwave.merge([board, supply], "both.tickwave",
                      align=[board.edges("RESET").rises[0], supply.edges("TRIG").rises[0]])
```

`align` takes a tick or a time of its own for each recording. The first recording stays where it is, and
the others move until their moments fall together with its. Without `align`, they all start together. To
take only some channels, or to make up for a clock that runs fast, use
[`tickwave merge`](converter.md#merging-recordings).

The new recording has ticks of its own, counted from its own start, so ask it for its edges again. Its
notes are the ones that were there when you opened the old one. If there's a file at that path already,
you get a `FileExistsError` and the file stays as it was.

## Leaving a note

The package only reads notes. To mark what a script found, have it run [`tickwave annotations
add`](converter.md#letting-an-agent-write-notes), from the [command line tool](converter.md#getting-it).
The note then shows in the viewer:

```python
import subprocess

for start in transfers.start[waits]:
    subprocess.run(["tickwave", "annotations", "add", "identify-swd.tickwave",
                    "--at", str(start), "--kind", "wait", "--label", "Told to wait"], check=True)
```

`rec` keeps the notes that were there when you opened it. Open the recording again to read the new ones.

## When something's wrong

- **`tickwave.NotFound`**: there's no channel, note, item or field by that name. The message lists the
  ones there are.
- **`ValueError`**: a file can't be read, or an argument makes no sense. The message says which.
- **A warning** says what a call left out and went on without, such as a note that breaks a rule, or a
  decoder that found nothing on its channel.

Channels that `recipe` didn't name are chosen for you. To see which, turn on the log:
`logging.basicConfig(level="INFO")`.
