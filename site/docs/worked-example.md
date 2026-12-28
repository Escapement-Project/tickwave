# A worked example

[Verge's page](https://escapement-project.github.io/verge/) says that a bit of JTAG takes 127 ns
over cJTAG. Point at the number there, and the stretch of wire it was read from opens under it. Here
you'll write a page that does the same. You start from the recording, find the bit, read its time,
and put that in a sentence. At the end, one command checks that the sentence still points at
something.

cJTAG is JTAG over two wires, a clock called TCKC and a data line called TMSC. Each bit of JTAG goes
over them as a frame of three packets, and the last one is TDO, the chip's answer. That's all you
need to know about it to follow along.

## Get the recording

You need the [`tickwave` command](getting-started.md#install-tickwave) and this file:

```sh
curl -O https://escapement-project.github.io/mculink-recordings/2026-11-04/gcc-oscan1-probe-rs.tickwave
```

It's a recording, tickwave's own copy of what a logic analyser saved. It has 29.5 seconds of a debug
probe talking to a chip, with 200 million edges on the clock alone. With a capture of your own,
you'd [convert it](converter.md) first.

## Write its sidecar

A sidecar is a text file beside a recording, with the decoders to run on it and the notes on it. The
Open page can [write one for you](getting-started.md#leave-a-note). This one has six decoders, so
copy it instead, and save it beside the recording as `gcc-oscan1-probe-rs.annotations.toml`:

```toml
format = "tickwave-annotations/1.1"
recording = "gcc-oscan1-probe-rs.tickwave"
recording_id = "blake3:8a6942769e8fed3b05d571fc167dcbc43a4276828fe281e4f8cfe99c3a97028d"

[[role]]
name = "probe"
label = "probe drives"

[[role]]
name = "target"
label = "target drives"

[[decode]]
id = "cjtag"
decoder = "cjtag"
version = 1
label = "cJTAG"
inputs = { TCKC = "TCKC", TMSC = "TMSC" }
settings = { tdo_at_least = "50 ns", burst_gap = "5 us", pad = "probe" }

[[decode]]
id = "jtag"
decoder = "jtag"
version = 1
label = "JTAG"
inputs = { clocks = { analysis = "cjtag" } }
settings = { chain = [4, 6] }

[[decode]]
id = "dp"
decoder = "jtag-dp"
version = 1
label = "JTAG-DP"
inputs = { scans = { analysis = "jtag" } }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
label = "ADIv5"
inputs = { transfers = { analysis = "dp" } }

[[decode]]
id = "mem"
decoder = "mem-ap"
version = 1
label = "MEM-AP"
inputs = { accesses = { analysis = "adi" } }

[[decode]]
id = "clock"
decoder = "clock"
version = 1
label = "TCKC clock"
inputs = { clock = "TCKC" }
settings = { pause = "20 ms", gap = "5 us", share = 2 }

[[annotation]]
id = "tdo-packet"
ref = "cjtag/tdo/28412491210"
label = "The target's TDO"
```

- **`recording_id`** says which recording the sidecar is for. `tickwave info` prints it, in its
  first line.
- **Each `[[decode]]`** is a decoder. cJTAG reads the two wires. JTAG, JTAG-DP, ADIv5 and MEM-AP
  each read the one before, all the way up to the memory accesses. The last one measures the clock.
- **`chain = [4, 6]`** says that the chip has two devices on its JTAG chain, and how long the
  instruction register of each is, starting from the one nearest TDO. [The
  decoders](decoders.md#jtag) says how to find yours.
- **Each `[[role]]`** is a name for who's driving the data line, the probe or the chip.
- **The `[[annotation]]`** is a note on something that a decoder found, the chip's answer in the bit
  you're about to look at. It has an id of its own, `tdo-packet`.

## Find the bit

```sh
tickwave open gcc-oscan1-probe-rs.tickwave --at cjtag/frame/28412491163
```

That opens it in your browser, at the bit that Verge's page is about. What comes after `--at` is a
citation: the decoder, the kind of item, and the tick it starts at. A tick is the recording's own
unit of time, here 1 ns, so this is 28.4 seconds in. In a capture of your own you'd [look for
it](getting-started.md#find-the-transfer), click its box, and copy the citation from under its time.

![The view opened at cjtag/frame/28412491163: 192 ns of TCKC, TMSC and SWO with the cJTAG, JTAG, JTAG-DP, ADIv5, MEM-AP and TCKC clock tracks under them, the alias's label "The target's TDO: TDO packet" bracketed over the TDO packet, the frame outlined in the frames row, and the panel's Selected tab on "3 packets", "28.412491163 s for 128 ns"](img/worked-example/opened-day.webp)

The box with the thick outline is your frame. Over the plot is the note from the sidecar, on the TDO
packet. That's the longest of the three, because the probe waits for the chip to answer.

## Read its time

Under the rows it says "28.412491163 s for 128 ns", but Verge's page says 127. A box takes in its
last edge, so it's a tick longer than the time from its first edge to its last. The decoder gives
that time as the frame's measure. Press Ctrl-C to stop `tickwave open`, and ask for it:

```sh
tickwave decode gcc-oscan1-probe-rs.tickwave \
    --sidecar gcc-oscan1-probe-rs.annotations.toml \
    --kinds frame --json --from 28412491200 --to 28412491250
```

```text
{"citation":"cjtag/frame/28412491163","analysis":"cjtag","kind":"frame","start":28412491163,"end":28412491291,"incomplete":null,"parent":null,"label":"3 packets","fields":{"packets":{"value":"3"}},"links":[],"paint":[],"measure":{"channel":"TCKC","what":"duration","value":"127 ns","note":"first edge to last","text":"TCKC 127 ns first edge to last"}}
```

It's near the end of that line, under `measure`: "TCKC 127 ns first edge to last". The command
decodes the recording from its start to get there, so it takes a while.

## Put it in a page

Save this as `page.html`, in the same folder:

```html
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width">
<meta name="color-scheme" content="light dark">
<title>A bit of JTAG over two wires</title>
<link rel="stylesheet"
  href="https://escapement-project.github.io/tickwave/vX.Y.Z/tickwave.css">
<script type="module"
  src="https://escapement-project.github.io/tickwave/vX.Y.Z/tickwave.js"></script>

<p>Over cJTAG, a bit of JTAG takes <tickwave-ref for="capture"
  annotation="cjtag/frame/28412491163">127 ns</tickwave-ref>. Most of that is
  <tickwave-ref for="capture" annotation="tdo-packet">the chip's answer</tickwave-ref>.</p>

<tickwave-view id="capture" src="gcc-oscan1-probe-rs.tickwave"
  annotations="gcc-oscan1-probe-rs.annotations.toml"
  channels="TCKC TMSC"></tickwave-view>
```

A browser won't let a page on your disk read the files beside it, so serve the folder:

```sh
python3 -m http.server
```

Now open `http://localhost:8000/page.html` and point at "127 ns". The frame opens under the phrase,
with its packets, and the line at its foot says "TCKC 127 ns first edge to last". So your reader can
see where the number comes from. Click the phrase, and the whole recording opens there.

The two phrases name their stretch in the two ways you can: by a decoded item's citation, or by the
id of a note. [Elements](../../web/README.md#the-elements) has everything else a page can do.

To publish it, put all three files on your site.

## Check the citations

If you change a decoder's settings later, or capture the bus again, there may be no frame at that
citation any more, and your reader is told it's missing. So have the command look first:

```sh
tickwave annotations check gcc-oscan1-probe-rs.tickwave \
    --cite cjtag/frame/28412491163
```

```text
gcc-oscan1-probe-rs.annotations.toml: resolved 1 alias of a decoded item and 1 citation from the decode record
```

Give a `--cite` for each citation in your page. The notes in the sidecar are checked without one.
That's the "alias" it speaks of, a note that names a decoded item. If one of them isn't there, the
command says "names no item" and fails, so put it in the build of your page. It looks for the item,
not at your sentence: the 127 is still yours to get right.

With `--full` it also decodes the whole recording again, and compares that with the record. Do that
once, before you publish.

## Make sure it opens at once

Your page didn't have to decode 200 million edges, because the recording has a decode record. That's
a copy of what the decoders found, kept in the file. It was made with the same six decoders as in
your sidecar, and this says whether it still fits them:

```sh
tickwave decode gcc-oscan1-probe-rs.tickwave \
    --sidecar gcc-oscan1-probe-rs.annotations.toml --check
```

```text
gcc-oscan1-probe-rs.tickwave: its decode record is current for 6 analyses
```

If you change a decoder in the sidecar, or a newer tickwave has changed one, it says "its decode
record is stale". Your page still works then, but each reader waits while their browser decodes. Put
`--record` in place of `--check`, and the command decodes the recording once and writes a new record
into it. A recording you've converted yourself has none, so do that before you publish.

## Try another setting

How much of this depends on the settings somebody chose? You can try others without losing your
place, and so can your readers. Open the recording as before, with `tickwave open` and `--at`.

1. Click cJTAG, the track's name. Its settings open:

![The cJTAG track's dialog: "cjtag decoder, version 1", "From the recording's decode record.", the 66,910,248 items cJTAG has decoded, its inputs TCKC and TMSC with their edges, and its settings, among them Least TDO element at 50 ns, then under Cited the alias's item, cjtag/tdo/28412491210, "current, from the decode record"](img/worked-example/dialog-day.webp)

2. Set Least TDO element to `100 ns` and press Save. That's how long the last packet's bit has to be
   for the decoder to believe that the chip drove it. The one here is shorter than that.

![The tracks after Save, drawn with their final items: the line over the plot says cJTAG is decoding from the start, the OScan1 packets are outlined in the attention ink, the frame row holds the selected frame, the alias's label is over the TDO packet, and the panel shows the selected frame.](img/worked-example/changed-day.webp)

The packets have an orange outline, because the decoder can't say any more who drove their last bit.
But your frame is where it was, and as long as it was, so the 127 ns doesn't depend on this setting.

3. Press ⋯ in the toolbar, and choose Use the recording's settings. The outlines go. Use my settings
   brings your 100 ns back:

![The restored tracks with the frame selected and Use my settings in the menu beside Panel.](img/worked-example/restored-day.webp)

If a reader of your page changes a setting in the recording there, the phrase "127 ns" still shows
the frame with yours.

## Where next

- [The viewer](viewer.md#reading-a-bus): reading the tracks and the lists.
- [Elements](../../web/README.md#the-elements): everything you can set on a page.
- [The converter](converter.md#checking-what-a-sidecar-decodes): checking a sidecar in a build.
- [Sidecar](../../ANNOTATIONS.md#decoded-items): what a citation is, exactly, and notes on decoded
  items.
