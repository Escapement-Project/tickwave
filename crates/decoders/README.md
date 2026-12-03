# escapement-tickwave-decoders

These are tickwave's reference protocol decoders, written against `escapement-tickwave-decode`'s
contract alone, as a decoder loaded at run time would be.

| Decoder | Reads | Decodes |
|---|---|---|
| `swd` | SWCLK and SWDIO | Serial Wire Debug transfers: request, acknowledge, data and parity, and their bits; who drives SWDIO; each transfer's parts; WAIT, FAULT, a missing or invalid acknowledge and wrong data parity; each run of WAITs to one request |
| `jtag` | TCK, TMS, TDI and TDO, or cJTAG's output | the TAP controller's states and paths, and the IR and DR scans with their TDI and TDO bits; with `chain` set, each TAP's part of a scan |
| `cjtag` | TCKC and TMSC | IEEE 1149.7: escapes, control levels and commands, Check Packets, scan formats and the OScan1, 2, 5 and 6 Scan Packets, and the clocks JTAG reads from them; who drives TMSC; each JTAG bit's frame and its TDO packet |
| `jtag-dp` | JTAG's TAP parts | Arm's JTAG Debug Port: its instruction, and each DPACC and APACC access as a transfer |
| `adiv5` | SWD's or JTAG-DP's transfers | ADIv5 DP and AP register accesses, each AP's registers named by the class its IDR gives |
| `mem-ap` | ADIv5's accesses | MEM-AP memory accesses: the address, size and bytes each moved, single, packed, wide or banked; a read's bytes are its text |
| `swd-sessions` | SWD's transfers | SWD's sessions: their transfers by acknowledge and their clocks; groups of transfers by kind and typical data period; stretched data periods; each error numbered among its session's |
| `clock` | any clock line | a clock's sessions, its bursts grouped by median period with each group's share, and an example run of each group |

So the stacks are SWD, ADIv5 and MEM-AP; JTAG, JTAG-DP, ADIv5 and MEM-AP; and cJTAG with the same
stack on its JTAG. SWD's sessions stack on SWD beside ADIv5, and the clock reads any channel. Each
module's doc says what its decoder follows and what it leaves unknown, with the reason.

## SWD's parts, paint, errors and runs of WAITs

Rise k of SWCLK samples bit k of a transfer, counted from its request's start bit, and bit k is on
SWDIO from rise k − 1 to rise k. A transfer takes SWCLK's rate over its whole span, as the
sessions' transfer does. Its parts are items of their own, each over the rises it takes, from the
first's tick to one past the last's, and anchored at its first rise. Each declares a measure on
SWCLK too. Whatever reads the recording takes a measure as an inset reads an annotation's
`measure`:

| Part | Rises (one turnaround cycle) | Measure |
| --- | --- | --- |
| `request` | 0 to 7 | rate |
| `ack`, the turnaround and acknowledge | 8 to 11 | rate |
| `ack-check` in a read, `turnaround` in a write | the longer of the periods after rises 11 and 12; the later where they are equal | period |
| `data`, the data and parity | a read's 12 to 44, a write's 13 to 45 | rate |

The `ack` part holds the transfer's acknowledge as its field `ack`, named as the transfer names it:
"Turnaround and acknowledge: WAIT". A data part says in its label that its clock changes within the
word where one of the word's periods inside the quartile fences a measure keeps is over 1.5 times
another.

The fields' drivers say who drives SWDIO. The probe drives it until rise 7, nobody through the
turnaround, and the target from then until the rise that samples its last bit: a read's parity,
otherwise the acknowledge's last. Nobody drives it again until the probe takes it back: at SWDIO's
first change after that rise, where the change comes before SWCLK falls after the rise that ends
the turnaround, and otherwise at that rise. The probe drives it from then on.

An acknowledge other than OK is an item over rises 0 to 11, of kind `wait`, `fault`, `no-ack` (the
line left high) or `bad-ack` (any other pattern, its bits written most significant first). An
OK transfer whose data parity is wrong has a `parity` item over its data and parity.

A transfer retries the one before it where that one was a WAIT to the same request, and its link
`retry of` names it. A run of WAITs is the WAIT'd transfers linked so, an item of kind `wait-run` in
a row of its own, "WAIT runs", under the errors. It starts at its first WAIT'd transfer's anchor,
the rise that samples its request's start bit. A retry with any other acknowledge ends it at that
retry's anchor. Where the next transfer is another request, the run ends at its last WAIT'd
transfer's end. Its fields are its request (`dir`, `port`, `a`); `waits`, how many WAITs it holds;
`lasted`, its span's length as text for its labels, in the unit its size takes; and `then`, the
retry's acknowledge, or "not retried". Its links name its first WAIT'd transfer (`first`) and the
retry that ended it (`retry`). Each WAIT, and each WAIT'd transfer, links to its run (`run`). Its
label reads "Read AP 0x0C: 3 WAIT in 2.4 µs, then OK".

A gap in the recording ends a run open, and so does the recording's end: the run closes incomplete
at its last WAIT'd transfer's end, holding the WAITs seen but neither `lasted` nor `then`. No
transfer after a gap is taken as a retry. A run may have begun before its first WAIT where that WAIT
is the first transfer since the decoder's start, a gap or a transfer it dropped. Then its `waits`
and `lasted` are unknown, with that reason, and its label keeps its request and what ended it:
"Read AP 0x0C: WAIT run, then OK".

## cJTAG's frames and paint

A frame is the packets of a Scan Packet that has a TDO element, a packet being one period of
TCKC. It carries one JTAG bit, but for the Scan Packet before a Check Packet, which doesn't advance
the TAP. That is three packets in OScan1, in a Shift state in OScan2, and outside one in
OScan5; two in a Shift state in OScan5 and OScan6, or three for OScan6's first there, which
carries a PAD element. A packet of TMS alone, as OScan2 and OScan6 send outside Shift, has no TDO
element and is no frame.

| Kind | Span | Anchor | Measure on TCKC |
| --- | --- | --- | --- |
| `frame` | its first element's rise to the rise after its TDO element | where its first element is read | duration |
| `tdo`, its TDO packet | its TDO element's rise to the same rise | where its TDO element is read | period |

Each span takes the rise it ends at, so a duration runs rise to rise, and a frame meets the next
on that rise's tick. A frame and its TDO packet end at the next rise of TCKC, or incomplete at a
gap or the recording's end. A frame's label is its count of packets, and its duration comes from
its measure.

A Scan Packet's elements say who drives TMSC, each over its stretch to the fall after its rise.
Inside a burst the stretch starts at the fall before the rise; after a pause, where the element's
cell does, no more than four high phases before the rise. The probe drives every element but the
TDO element, which the target drives where the TDO Bit Drive Policy says so. IEEE 1149.7 lets the
probe drive OScan6's PAD element to either level or leave TMSC undriven (25.4.1.4), and the wire
shows no difference: the setting `pad` says which. A packet whose TDO element runs shorter, from
fall to fall, than the setting `tdo_at_least` names no driver for any of its elements: the target
can't have driven TDO in that time.

## Summaries

`swd-sessions` and `clock` summarise many transfers or periods in a few items, whose fields are the
figures a script reads.

An SWD session is a run of transfers whose pauses are no longer than the setting `pause`, 20 ms by
default. Its label counts its transfers and their acknowledges and gives its clocks, as "1,000
transfers, 990 OK, 10 WAIT; read data 30.0 MHz, write data 50.0 MHz". Its fields `request`,
`read_data` and `write_data` are those clocks in MHz to a tenth, as an annotation's values are
written: each the median over the session's OK transfers of each one's mean period across the
phase. The request's phase is rises 0 to 7. A read's data runs from its data bit 1 to its parity,
and a write's over its 32 data bits, rises 13 to 44 in both. That leaves out the period in which
the probe checks a read's acknowledge, so a pause there moves nothing.

Within a session, an OK transfer joins the group of its kind and its typical data period, the
median of those 31 periods at the recording's resolution. Each has an item of its own, linked to
SWD's transfer, its group and its session, and labelled with SWD's label and its group: "Read DP
0x04: OK, 0x00000040 (one of 900 whose data periods are mostly 33 ns)". A data period at least
the setting `stretch` past its group's typical is a stretch, an item with a period measure on
SWCLK: "A read-data period of 6000 ns among mostly 100 ns ones; 10 of 900 reads have one". The
4 ns default is half a cycle of a 150 MHz probe clock, 3.3 ns, rounded up to the nanosecond: a
period counts once it runs closer to a cycle longer than to the typical. Each WAIT, FAULT, missing
or invalid acknowledge and wrong data parity has an item numbering it among the session's of its
kind, as "FAULT to a write DP 0x08 (1 of 1)". A count in a label shows once the group or session
it counts has closed.

A clock session is a run of a channel's rises whose pauses are no longer than `pause`, 20 ms by
default. A gap of at least the setting `gap`, 5 us by default, ends a burst, and a burst of at
least 8 periods joins the group of its median period. The session's label gives the four largest
groups' shares of its periods, those of 1% or more: "Bursts at 33 ns 40%, 53 ns 20%, 100 ns 15%,
200 ns 15% of the periods". Each group of at least the setting `share`, a percent with up to 2
decimal places, 2% by default, has an example: the first run of 32 periods or more each at most
twice the group's period, up to 64 of them, among a burst's first 4,096 periods; else its longest
burst's first 64. Its label gives the group's most common lengths, "Bursts at 33 ns: 33 ns 90%, 53
ns 5%, 73 ns 3% of their 20,000 periods", and its measure the rate on the clock.

Periods are counted at the recording's resolution, and lengths within a tick of the most common
are counted together, written as their mean to the tick. The most common length not yet counted
takes the lengths a tick either side of it, the shorter of two as common first. So a 33.3 ns clock
read every nanosecond, 33 and 34 ns in turn, reads as 33 ns, and a 1000 ns clock that jitters by a
tick as 1000 ns. Groups whose medians are within a tick of each other are counted as one in the
same way, weighted by their periods, with the earliest example. A group is written as its most
common lengths where those lie within a tick of its bursts' median, and as that median otherwise:
where bursts mix lengths, they centre on none of them.

## Settings

Each setting gives what a decoder can't learn from a recording that starts partway through a
session, or a choice the wire leaves open. A recipe names each by its key, below, and a form shows
its label, "Turnaround cycles" for `turnaround`:

- `swd`: `turnaround`, one to four cycles, and `orundetect`, as they stand where the recording
  starts. Writes to DLCR and CTRL/STAT on the wire change both from there.
- `jtag`: `chain`, each TAP's IR length, the TAP nearest TDO first, to cut scans into each TAP's
  part. `tdo_edge`, the TCK edge TDO is read at: the rise, the fall after it, or whichever the IR
  scans' captures show, the default.
- `jtag-dp`: `tap`, the debug port's place in JTAG's chain.
- `adiv5`: `idr`, each AP's IDR where the recording starts, until an IDR read gives it.
- `cjtag`: `start_up`, whether a reset leaves the controller online or offline, and
  `assume_qualified`, whether the target drives TDO where the controller's counts aren't known.
  `tdo_at_least`, a time, is the least a TDO element runs from fall to fall for its packet to
  name drivers. 0, the default, takes every packet. For a TDO delay of n cycles of the probe's
  clock, give n − ½ cycles: a recording reads an n-cycle length a tick or two either side of it.
  8 cycles of 150 MHz, 53.3 ns, gives 50 ns, which keeps the 8-cycle packets a recording at 1 ns
  reads as 52 ns and drops the 7-cycle ones it reads as 46 or 47 ns. `burst_gap`, a time, is the
  longest low phase of TCKC inside a burst. 0, the default, takes a low phase no longer than four
  times the period before it. `pad` says who drives OScan6's PAD element: the probe, the default,
  as reference probes do, or nobody.
- `swd-sessions` and `clock`: their times and `share`, as Summaries says.

A time is given with its unit, as `"50 ns"` or `"5 us"`, and binds to the nearest whole tick of the
recording. The clock's `share` is a whole number or a number with up to 2 decimal places, as `2` or
`0.5`.

## State as data

SWD has output version 2 and state version 2, and every other decoder here 1 and 1. Each writes its
state as postcard's encoding of a struct that mirrors it, with maps in key order and no `usize`. The
longest lists of ticks, SWD's edges and a clock burst's rises, go as differences. Each decoder's
`restorer` makes a decoder from those bytes. It refuses what the decoder's own steps never leave: a
length past a bound it keeps, such as a scan's head of bits or a session's groups, and a value past
the range its steps keep, such as a group's kind or cJTAG's count of zero-bit scans. It refuses a
tick more than 2^60 from 0, and a count past 2^53, alone or added up with the others the decoder
sums it with. `swd-sessions`' `session` and `group` are summary kinds, and so are the clock's
`session` and `clock`.

## Expected output

`tests/expected/` holds each decoder's output on the committed fixtures, at its versions, and
`tests/expected.rs` checks the decoders against it (DECODING.md, "Writing a decoder", says what it
holds and how to write it again). The fixtures and what they exercise:

| Fixture | Decoders |
| --- | --- |
| `web/fixtures/identify-swd.tickwave` | `swd`, `adiv5`, `mem-ap`, `swd-sessions`, and `clock` on SWCLK |
| `web/fixtures/identify-jtag.tickwave`, without TDO | `jtag`, and `clock` on TCK |
| `testdata/decoders/jtag-dap.tickwave` | `jtag` with TDO on a chain of two TAPs, `jtag-dp`, `adiv5` and `mem-ap` |
| `testdata/decoders/cjtag.tickwave` | `cjtag`, and `jtag` on it |
| `testdata/decoders/swd-wait-runs.tickwave` | `swd`'s runs of WAITs |

The clock's state isn't held, since the decode record takes no checkpoints of its chain.

## Recipes

With the `recipe` feature, `recipe::registry()` holds these decoders for a host binding a recipe
(`escapement-tickwave-decode`'s README describes recipes), and offers three stacks whole: the
recipes `swd.toml`, `jtag-adi.toml` and `cjtag-adi.toml` in `recipes/`. `jtag.toml` and
`cjtag.toml` there are JTAG alone and cJTAG with JTAG, for a chain the presets don't fit.

The JTAG presets take one Arm debug TAP with a 4-bit IR. A chain with more TAPs needs its own
`chain`, and JTAG-DP's `tap` the debug TAP's place in it.

## Checking against a recording

The examples run a stack over a recording and print what it decoded, to compare with another
implementation or check against what a standard guarantees:

```sh
cargo run --release -p escapement-tickwave-decoders --example swd_canon -- capture.tickwave
cargo run --release -p escapement-tickwave-decoders --example jtag_check -- capture.tickwave
cargo run --release -p escapement-tickwave-decoders --example cjtag_check -- capture.tickwave
```

- `swd_canon` and `jtag_canon` print counts and a digest of every item rendered by name, which
  doesn't depend on how operations are encoded.
- `jtag_check` checks JTAG where TDO is recorded against what IEEE 1149.1 guarantees: every IR
  scan captures a value whose two lowest bits are 01, and a DR scan after Test-Logic-Reset, before
  any IR scan, shifts out IDCODE or BYPASS.
- `cjtag_check` checks the JTAG that cJTAG feeds in the same way, and prints cJTAG's counts.
- `step_times`, `view_times`, `cjtag_seek` and `cjtag_window` time the host: a step, a decode
  view's forward pass on a worker, a seek through checkpoints, and a window decoded beside the
  pass.

The tests run every stack on seeded random wires and through the host, and `fuzz/` has a target
for each stack and one for the host.
