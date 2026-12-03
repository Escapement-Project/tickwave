# A worked example: checking a capture's citations

A page that cites decoded items wants to know they're there, and that they stay put. Here you'll
check the citations a page makes into a published capture, first from the command line and then in
the viewer. It follows on from [Getting started](getting-started.html), on a much larger capture.

The capture is the Escapement Project's gcc-oscan1-probe-rs: 29.5 seconds of a debug probe working
a target over cJTAG. It holds cJTAG's two lines, TCKC and TMSC, with 200 million clock edges, and
SWO. The project's pages cite three of its items. The Verge page cites a cJTAG frame it gives as
127 ns, and the TDO packet inside that frame, and a measurement page cites another frame.

## What you need

You'll need `tickwave`, which [Getting started](getting-started.html#install-tickwave) says how to
install, and the recording:

```sh
curl -O https://escapement-project.github.io/mculink-recordings/2026-11-04/gcc-oscan1-probe-rs.tickwave
```

## Write its sidecar

A recording's sidecar says how to decode it, in `[[decode]]` tables
([Decoding](annotations.html#decoding)). Save this beside the recording, as
`gcc-oscan1-probe-rs.annotations.toml`:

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

The tables run cJTAG on TCKC and TMSC, with JTAG, JTAG-DP, ADIv5 and MEM-AP stacked on it, and a
clock decoder on TCKC. They're the tables the project's own sidecar for this recording holds.
JTAG's `chain` gives the target's scan chain: a 4-bit TAP nearest TDO, then a 6-bit one. The roles
name who drives TMSC, which cJTAG paints. The annotation at the end is an alias, which gives the
TDO packet the page cites a label of its own, and an id a page can cite it by.

The published recording is a bundle that carries the project's own sidecar, and `decode` runs that
sidecar's tables without `--sidecar`. So you only write a sidecar of your own to add an alias, as
this one does.

## Check for a decode record

A decode record holds what a recording's decoders give: their summaries, how many items start
where, and checkpoints to decode any stretch from. With one, a view and a check don't decode the
whole recording first. `--check` says whether the recording holds one that's current for these
tables:

```sh
tickwave decode gcc-oscan1-probe-rs.tickwave --sidecar gcc-oscan1-probe-rs.annotations.toml --check
```

```text
gcc-oscan1-probe-rs.tickwave: its decode record is current for 6 analyses
```

The published recording holds a record written with these tables. `--check` writes nothing, and
exits with status 0 where the record is current, as here. Where the record is missing, or stale
for the tickwave you run, it exits with 3 and names the analysis that differs. Then write the
record again, as the next section does.

## Where the record is missing or stale

```sh
tickwave decode gcc-oscan1-probe-rs.tickwave --sidecar gcc-oscan1-probe-rs.annotations.toml --record
```

```text
gcc-oscan1-probe-rs.tickwave: decode record of 6 analyses, 2934 checkpoints, 1317841 bytes, in 82.6 s
```

`--record` decodes the whole recording once and writes the record into it, in place. For this
recording, that adds 1.3 MB to a file that holds none. Where the record already holds what it would
write, it leaves the file as it is. Either way, `--check` then says the record is current, as
above.

A tickwave release that changes a decoder's output raises the decoder's version, so `--check` then
says the record is stale. Run `--record` again after an upgrade.

## Check the citations

Give the check each citation the page makes with a `--cite` of its own, as
`<analysis>/<kind>/<anchor>`:

```sh
tickwave annotations check gcc-oscan1-probe-rs.tickwave gcc-oscan1-probe-rs.annotations.toml \
    --decode --full --cite cjtag/frame/28412491163 --cite cjtag/tdo/28412491210 \
    --cite cjtag/frame/28420785224
```

```text
gcc-oscan1-probe-rs.annotations.toml: resolved 1 alias of a decoded item and 3 citations from the decode record and by a pass from the start, and compared them
```

`--cite` checks that each citation names an item, of the kind it gives, and `--decode` resolves the
alias too. Both take each item from the record's nearest checkpoint before it, so they decode the
recording only from there, not from its start. `--full` then resolves each item again by decoding
from the recording's start, and compares the two: the items' spans, parents, status, fields, links
and parts. Status 0 says every item is there, and that the record gives it as a pass from the start
does. So run the check in a page's build before it publishes, and stop on any other status
([Checking what a sidecar decodes](converter.html#checking-what-a-sidecar-decodes)).

With `--json`, the check prints the alias as it resolves, and each citation's kind and span, in
ticks:

```sh
tickwave annotations check gcc-oscan1-probe-rs.tickwave gcc-oscan1-probe-rs.annotations.toml \
    --cite cjtag/frame/28412491163 --cite cjtag/tdo/28412491210 --cite cjtag/frame/28420785224 --json
```

```text
{
  "annotations": [
    {
      "channels": [
        "TCKC",
        "TMSC"
      ],
      "end": 28412491291,
      "id": "tdo-packet",
      "kind": "tdo",
      "label": "The target's TDO: TDO packet",
      "measure": {
        "channel": "TCKC",
        "what": "period"
      },
      "paint": null,
      "ref": "cjtag/tdo/28412491210",
      "source": null,
      "start": 28412491210,
      "text": null,
      "values": null
    }
  ],
  "cited": [
    {
      "citation": "cjtag/frame/28412491163",
      "end": 28412491291,
      "kind": "frame",
      "start": 28412491163
    },
    {
      "citation": "cjtag/tdo/28412491210",
      "end": 28412491291,
      "kind": "tdo",
      "start": 28412491210
    },
    {
      "citation": "cjtag/frame/28420785224",
      "end": 28420785358,
      "kind": "frame",
      "start": 28420785224
    }
  ]
}
```

## Read one item

`decode --json` writes out each item it decodes in full, and `--kinds` with a short span between
`--from` and `--to` keeps one frame:

```sh
tickwave decode gcc-oscan1-probe-rs.tickwave --sidecar gcc-oscan1-probe-rs.annotations.toml \
    --kinds frame --json --from 28412491200 --to 28412491250
```

```text
{"citation":"cjtag/frame/28412491163","analysis":"cjtag","kind":"frame","start":28412491163,"end":28412491291,"incomplete":null,"parent":null,"label":"3 packets","fields":{"packets":{"value":"3"}},"links":[],"paint":[],"measure":{"channel":"TCKC","what":"duration","value":"127 ns","note":"first edge to last","text":"TCKC 127 ns first edge to last"}}
```

The frame holds three packets. Its span is 128 ns, from its first element's rise to the rise after
its TDO element. Its measure, the page's 127 ns, is the time from TCKC's first edge in that span to
its last. This decode doesn't read the record: it runs from the recording's start, and stops once
every frame that starts before `--to` has closed.

## Open it at the item

```sh
tickwave open gcc-oscan1-probe-rs.tickwave
```

```text
gcc-oscan1-probe-rs.tickwave: with its sidecar gcc-oscan1-probe-rs.annotations.toml, 1 annotation
http://127.0.0.1:35451/open.html?src=88f4cd3e2cdc398b138248546d622e92/gcc-oscan1-probe-rs.tickwave&annotations=88f4cd3e2cdc398b138248546d622e92/gcc-oscan1-probe-rs.annotations.toml&save=88f4cd3e2cdc398b138248546d622e92/gcc-oscan1-probe-rs.annotations.toml&local
serving the viewer until Ctrl-C
```

The Open page takes a citation in its address, as `annotation`. So add
`&annotation=cjtag/frame/28412491163` to the address `tickwave open` printed, and open that. The
view opens 192 ns wide on the frame, with the frame selected and the panel open on "3 packets",
"28.412491163 s for 128 ns":

![The view opened at cjtag/frame/28412491163: 192 ns of TCKC, TMSC and SWO with the cJTAG, JTAG, JTAG-DP, ADIv5, MEM-AP and TCKC clock tracks under them, the alias's label "The target's TDO: TDO packet" bracketed over the TDO packet, the frame outlined in the frames row, and the panel's Selected tab on "3 packets", "28.412491163 s for 128 ns"](img/worked-example/opened-day.webp)

Every track draws from the decode record at once, so there's no line over the plot saying the view
is decoding. Over the plot, the alias's label reads "The target's TDO: TDO packet", bracketed over
the TDO packet.

## Change a setting, and set it back

1. Press the cJTAG track's name. Its dialog says "From the recording's decode record.", and how many
   items cJTAG has decoded:

![The cJTAG track's dialog: "cjtag decoder, version 1", "From the recording's decode record.", the 66,910,248 items cJTAG has decoded, its inputs TCKC and TMSC with their edges, and its settings, among them Least TDO element at 50 ns, then under Cited the alias's item, cjtag/tdo/28412491210, "current, from the decode record"](img/worked-example/dialog-day.webp)

2. Set Least TDO element to `100 ns`, and press Save. That setting is the least time a TDO element
   runs, from fall to fall, for the target to have driven it, and the sidecar's table gives 50 ns.

The line over the plot then reads "cJTAG: decoding from the start, 0 %, as the decode record was
made for other settings". The record holds cJTAG's chain with other settings, so the view decodes
that chain again, from the recording's start, in the browser. The alias is pending until that pass
reaches it, so its label goes pale and dashed. The window on screen decodes at once, ahead of the
pass, from its own start. It has none of what came before it, and cJTAG frames nothing there, so
its tracks draw empty and dashed. With no frame there, the selection goes, and the panel says "The
decoders' change leaves no such item here.":

![The same 192 ns after the change: the line saying cJTAG is decoding from the start, as the decode record was made for other settings, over the plot; the alias's label pale and dashed; the tracks of cJTAG and the analyses on it empty and dashed, and TCKC clock's from the record; and the panel saying "The decoders' change leaves no such item here."](img/worked-example/pending-day.webp)

3. Press ⋯ beside Panel and choose Use the recording's settings.

The line goes, and the tracks and the alias draw from the record again at once, with no pass. The
selection doesn't come back, so click the frame to select it again. The menu's entry then reads Use
my settings, which puts your 100 ns back:

![The ⋯ menu beside Panel after Use the recording's settings, its entry reading Use my settings, over the tracks drawn from the record again, the alias's label solid, and the panel still saying "The decoders' change leaves no such item here."](img/worked-example/restored-day.webp)

## Where next

- [The viewer: Decoding](viewer.html#decoding): the tracks, the panel and the decoder dialog.
- [The converter: Decoding a recording](converter.html#decoding-a-recording): `decode` and its
  options.
- [Sidecar: Decoded items](annotations.html#decoded-items): citations and aliases, exactly.
- [Elements](elements.html): citing an item on a page.
