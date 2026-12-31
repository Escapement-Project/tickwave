# JSON answers

`tickwave look`, `edges` and `measure` write what they find as JSON if you give them `--json`. This
is what each key says, for when you write a script that reads one. What the commands are for, and
what you can ask of them, is in [the converter's
page](site/docs/converter.md#looking-at-a-capture-you-dont-know).

## Before you write a script

- **Check that the answer is whole.** `edges` and `measure` write several lines, each a JSON object:
  first what you asked, then the rows, and last an object whose one key is `closing`. If that line
  isn't there, the answer was cut off, and you can't go by the rows you got. `look` writes one
  object on one line, so if it was cut off, it doesn't parse.
- **`edges` has rows that aren't edges.** There's one where a channel stops being known, because
  samples were lost or the channel ended, and another where it's known again. These rows have
  `"edge": false`, and they come even if you only asked for rises. The row of an edge has no `edge`
  key. In jq, `select(.tick and .edge != false)` leaves the edges and nothing else.
- **Times are in ticks**, the recording's own unit of time, counted from its start. For seconds,
  multiply by the second number of `recording.ticks_per_second` and divide by the first.
- **A length can be a fraction of a tick.** In a merge, one instrument's time may have been
  stretched to line it up with the other's. Its edges are then rounded to a whole tick, and the
  lengths between them aren't: two edges can be at 1002 and 2004, and 1002.001 ticks apart. An
  average, such as `mean` or a `pulse_unit`, can be a fraction in any recording.
- **`null` doesn't mean no.** A `level` of `null` isn't low: the channel wasn't recorded there. The
  tables say what `null` means for each key that can have it. To jq, `null` and `false` are both
  false, so write `.level == false`, not `.level | not`.
- **`asked.window` is only there if your window was cut.** It's the window you gave, where that goes
  past the recording, and `asked.span` is the part the recording has. Otherwise there's only
  `asked.span`.

## How to read the tables

A dot goes into an object, and `[]` into each entry of a list, as in jq. So `first_edges[].at` is
the `at` of each entry in `first_edges`.

| Type | What it is |
| --- | --- |
| integer | a whole number: how many there are, or a time in whole ticks |
| number | a value in the channel's unit, a rate, or a share, where 1 is all of it |
| tick | a place in the recording, always a whole number |
| length | how long something lasts, in ticks: a whole number, or a fraction |
| reading | what a channel has at one time: a digital one its level, `true` for high, an analog one its value in its unit |
| span | `[from, to]`, two ticks. They go into `--window` as `from..to` |
| pair | an object with two keys: `recording` for the first recording you gave, and `against` for the other. Only `look --against` has these |
| or null | the key is always there, and its value may be `null` |
| or missing | the key may not be there |

A string, a boolean, a list and an object are what JSON calls them. A type that is a link has a
table of its own, with the keys of that object.

## What every answer has

For `look` it's the start of the only object, and for `edges` and `measure` it's the first line.

| Key | Type | What it says |
| --- | --- | --- |
| `format` | string | `"tickwave-answer/1"`, the version of these keys. [What you can rely on](#what-you-can-rely-on) says what it promises |
| `tickwave` | string | the version of tickwave that wrote it |
| `command` | `"look"`, `"edges"` or `"measure"` | the command. `look --against` says `"look"` too, and only its answer has the key `against` |
| `recording` | object | the recording you asked about |
| `recording.name` | string | its file's name. `look --against` puts folders in front if both files have the same name |
| `recording.content_id` | string or null | what identifies its data. If you gave a capture, such as a VCD file, it's that of the recording `tickwave convert` makes of it. `edges` and `measure` convert only the channels you name, and if the capture has others it's `null`, as the whole recording's isn't known |
| `recording.ticks_per_second` | list of 2 integers | ticks per second as a fraction, the first number over the second. `[1000000000, 1]` is a tick of 1 ns |
| `recording.length` | integer | how long it is, in ticks |
| `asked` | object | what you asked. Each command adds keys of its own to it |
| `asked.span` | span | the part it looked at: your window, or the whole recording |
| `asked.window` | span or missing | the window you gave, only where it goes past the recording |

### What you can rely on

While `format` says `tickwave-answer/1`, no key is renamed, and none changes its meaning. A later
version may add keys, or a new value where a key has a few to choose from, such as `what`. So let your
script pass over what it doesn't know.

What `look` finds isn't part of that. Another version may see something this one misses, or say it
another way, and `tickwave` says which version you have.

## What `look` writes

```sh
tickwave look testdata/look/relay.tickwave --json
```

It's all on one line. Here it's laid out, and a line with `…` says what was cut:

```json
{
  "format": "tickwave-answer/1",
  "tickwave": "0.6.0",
  "command": "look",
  "recording": {
    "name": "relay.tickwave",
    "content_id": "blake3:6b0d4746ba8bab0d811a1bbea7eeb172e117fc938434a5684c39aa648077e1c6",
    "ticks_per_second": [1000000000, 1],
    "length": 142894399
  },
  "asked": {"channels": [], "span": [0, 142894399]},
  "channels": [
    {
      "name": "LOG",
      "known": [0, 142894399],
      "unknown": {"count": 0, "ticks": 0, "samples": 0, "first": []},
      "kind": "digital",
      "step": 1,
      "starts": true,
      "edges": 6576,
      "first_edges": [
        {"at": 1000000, "rises": false},
        … the rest of LOG, then RELAY and FAN
  ],
  "follows": [],
  "unlike": [
    {
      "channel": "LOG",
      "what": "pulses",
      "pulse_unit_ticks": 8681,
      "pulses": 24,
      "places": 8,
      "at": [10715161, 28715161, 46715161, 64715161, 83053720, 101053720, 119053720, 137053720],
      "beside": [{"channel": "RELAY", "near": 8, "of": 8, "within": 700, "median": 700, "edges": 8}],
      "no_nearer": ["FAN"]
    }
  ],
  "reads_as": [
    {
      "decoder": "uart",
      "channels": [{"port": "line", "channel": "LOG"}],
      "read": [{"span": [0, 80000000], "bytes": 612}],
      "not_so": [],
      "measured_rate": 115200.0,
      "recipe": "uart:line=LOG,baud=115200",
      "or_recipes": []
    }
  ],
  "not_looked_at": [{"why": "only_protocols", "tried": ["uart", "swd", "i2c", "can"]}]
}
```

These come after [what every answer has](#what-every-answer-has):

| Key | Type | What it says |
| --- | --- | --- |
| `asked.channels` | list of strings | the channels you named. It's empty if you named none, and then the answer has them all |
| `channels` | list of [channels](#a-channel) | what each channel does |
| `follows` | list of [followers](#a-follower) | the channels whose edges come right after another's |
| `unlike` | list of [odd things](#unlike-the-rest) | what doesn't fit in with the rest of its channel |
| `reads_as` | list of [protocols](#a-protocol) | what a decoder read with no errors, or with few |
| `not_looked_at` | list of [things left out](#what-look-left-out) | what `look` can't say anything about |

An empty list says that nothing was found, and there can still be a fault.

### A channel

| Key | Type | What it says |
| --- | --- | --- |
| `name` | string | its name |
| `known` | span or null | where it was recorded, from its first place to its last in `asked.span`. The gaps in between are in `unknown`. It's `null` if there's nothing of it in that span, or if the channel has no data of its own |
| `unknown` | [gaps](#gaps) | where it wasn't recorded. A channel with no data of its own has zeros here |
| `kind` | `"digital"`, `"analog"`, `"derived"` or `"unavailable"` | which of the tables below has the rest of its keys. An `"unavailable"` one is of a kind this version can't read, and has no more |

A digital channel also has these. A pulse is the time between one edge and the next, so what a gap
or an end of the span cuts off isn't one.

| Key | Type | What it says |
| --- | --- | --- |
| `kind` | `"digital"` | it has edges |
| `step` | length | one tick of the instrument that recorded it. No length of the channel is known more finely |
| `starts` | boolean or null | the level at the start of the span, `true` for high. It's `null` if the channel isn't known there |
| `edges` | integer | how many edges it has |
| `first_edges` | list of objects | the first twelve of them |
| `first_edges[].at` | tick | where the edge is |
| `first_edges[].rises` | boolean | `true` for a rise, `false` for a fall |
| `last_edge` | tick or null | where the last edge is, or `null` if there's none |
| `high_share` | number or null | how much of the time it's high, from 0 to 1. Time in gaps doesn't count. It's `null` if the channel isn't known anywhere in the span |
| `lengths` | object | how long its pulses last, the shortest first |
| `lengths.all` | list of [length groups](#length-groups) | all of them |
| `lengths.high` | list of [length groups](#length-groups) | the high ones |
| `lengths.low` | list of [length groups](#length-groups) | the low ones |
| `pulse_unit` | object or null | the time that nearly all pulses are whole multiples of, such as a UART's bit. It's `null` if `look` found none |
| `pulse_unit.ticks` | length | how long it is, on average |
| `pulse_unit.pulses` | integer | how many pulses are shorter than twelve units. Longer ones are taken for idle time |
| `pulse_unit.odd` | integer | how many of those are no whole multiple |
| `bursts` | object or null | its bursts of edges, with pauses between them. It's `null` if no pause stands out from the other lengths |
| `bursts.count` | integer | how many there are |
| `bursts.pauses` | list of 2 lengths | the shortest pause and the longest |
| `bursts.kinds` | list of objects | the bursts in groups of about the same length and number of edges, in the order they first come, 32 at most |
| `bursts.kinds[].count` | integer | how many bursts are of this kind |
| `bursts.kinds[].first` | span | the first of them, from its first edge to its last |
| `bursts.kinds[].edges` | integer | how many edges that one has |
| `bursts.kinds[].length` | length | how long that one is |
| `bursts.kinds[].whole` | boolean | `true` if there's a pause on both sides of each. If not, they may be parts of longer bursts, cut off by a gap or an end |
| `bursts.kinds[].lengths` | list of [length groups](#length-groups) | the pulses in all of them. Those that take up the most time come first, 12 at most |
| `bursts.others` | integer | how many bursts are of none of these kinds |

An analog one has these:

| Key | Type | What it says |
| --- | --- | --- |
| `kind` | `"analog"` | it has samples |
| `unit` | string | its unit, such as `"V"`, or empty if it has none |
| `samples` | integer | how many samples it has. One that starts before the span and lasts into it counts |
| `least` | number or null | the lowest value, or `null` if there are no samples |
| `most` | number or null | the highest, or `null` as well |
| `mean` | number or null | the average over time, or `null` as well |
| `levels` | list of objects | the values it keeps to, the lowest first. It's empty if it keeps to none |
| `levels[].median` | number | the value in the middle of those at this level, to about one part in 64 |
| `levels[].least` | number | the lowest of them. It's worked out again, so it can differ from the channel's `least` in the last digits |
| `levels[].most` | number | the highest of them, in the same way |
| `levels[].share` | number | how many of the samples are at this level, from 0 to 1 |
| `levels[].of_sum` | number or null | how much of the sum of all samples they make up, from 0 to 1. For a current, that's the share of the charge. It's `null` if a sample is below zero, or if all are zero |
| `bursts` | object or null | the times it goes over the widest step between its values. It's `null` if no step is wide enough, or if it goes over it less than twice |
| `bursts.over` | number | the value it goes over |
| `bursts.count` | integer | how many bursts there are |
| `bursts.kinds` | list of objects | the bursts in groups of about the same length and average, in the order they first come, 32 at most |
| `bursts.kinds[].count` | integer | how many bursts are of this kind |
| `bursts.kinds[].first` | span | the first of them, from its first sample to the one that ends it |
| `bursts.kinds[].samples` | integer | how many samples that one has |
| `bursts.kinds[].mean` | number | their average |
| `bursts.kinds[].whole` | boolean | `true` if both ends of each were seen |
| `bursts.others` | integer | how many bursts are of none of these kinds |
| `bursts.between` | list of objects | the level between the bursts, with a new entry each time it changes by a tenth or more. It's empty if that happens more than 32 times |
| `bursts.between[].level` | number | the level |
| `bursts.between[].from` | tick | from where on it's at that level |
| `bursts.between[].count` | integer | how many times in a row it comes back to it |

And one that's worked out from others has these. `look` doesn't read its values.

| Key | Type | What it says |
| --- | --- | --- |
| `kind` | `"derived"` | it's worked out from other channels |
| `from` | list of strings | the one or two channels it's worked out from |

### A follower

| Key | Type | What it says |
| --- | --- | --- |
| `channel` | string | the channel that follows |
| `leader` | string | the channel it follows |
| `after` | list of objects | when its edges come. There are one or two entries, the commonest first |
| `after[].rises` | boolean | `true` if they come after the leader's rises, `false` for its falls |
| `after[].share` | number | how many of the channel's edges do, from 0 to 1. With `picks_up`, how many of the edges that begin a pulse. On a busy channel it's worked out from some of its edges |
| `after[].lag` | list of 2 integers | the fewest ticks they come after it, and the most |
| `picks_up` | object or null | what it looks like if nothing drives the channel and it only picks up the leader. It's `null` if something seems to drive it |
| `picks_up.rests` | boolean | the level it's at between its pulses |
| `picks_up.pulses` | list of 2 lengths | the shortest and the longest of its pulses, leaving out a hundredth of them at each end |

### Unlike the rest

| Key | Type | What it says |
| --- | --- | --- |
| `channel` | string | the channel it's on |
| `what` | `"pulses"`, `"extra_edge"` or `"bursts"` | which of the tables below has the rest of its keys |
| `beside` | list of objects | the channels whose edges are nearer to it than chance would put them |
| `beside[].channel` | string | such a channel |
| `beside[].near` | integer | how many of the places are near one of its edges |
| `beside[].of` | integer | how many places were looked at |
| `beside[].within` | integer | how near, in ticks: all of `near` are this close or closer |
| `beside[].median` | integer | how many ticks after the edge they are, in the middle. It's negative if they come before |
| `beside[].edges` | integer | how many edges that channel has in all |
| `no_nearer` | list of strings | the channels whose edges come no nearer than chance would put them |

A digital channel in neither list couldn't be told, or it follows this one, or this one follows it.

Pulses that are no whole multiple of the channel's `pulse_unit`:

| Key | Type | What it says |
| --- | --- | --- |
| `what` | `"pulses"` | which pulses they are is in `at` |
| `pulse_unit_ticks` | length | the channel's `pulse_unit.ticks` |
| `pulses` | integer | how many such pulses there are |
| `places` | integer | how many places they're in. Pulses less than ten units apart are in one place |
| `at` | list of ticks | where each place begins, for the first 1,024 |

Edges on a clock that probably weren't on the wire. This is a guess:

| Key | Type | What it says |
| --- | --- | --- |
| `what` | `"extra_edge"` | there's one edge too many, and one too few later |
| `count` | integer | how many there are, 256 at most |
| `edges` | list of objects | each of them |
| `edges[].at` | tick | where the edge is |
| `edges[].short` | length | the shorter part of the half-period it splits |
| `edges[].until` | tick | where the clock is the right way up again. It's upside down from `at` to here |

Bursts unlike the kind that nearly all are of:

| Key | Type | What it says |
| --- | --- | --- |
| `what` | `"bursts"` | which bursts they are is in `at` |
| `of` | integer | how many bursts were seen whole |
| `alike` | integer | how many of those are alike |
| `at` | list of spans | the first burst of each other kind |

### A protocol

| Key | Type | What it says |
| --- | --- | --- |
| `decoder` | string | the decoder that read it, such as `"uart"` |
| `channels` | list of objects | what it read it from |
| `channels[].port` | string | what the decoder calls the line, such as `"scl"` |
| `channels[].channel` | string | the channel |
| `read` | list of [readings](#a-reading) | what it read, a stretch at a time. The first is the one that shows the protocol. The others fit it, and hold too little to show it by themselves |
| `not_so` | list of spans | the stretches where it was tried, and that don't read as this |
| `measured_rate` | number or null | the line's rate going by its pulses, in bits a second, to four figures. Only a UART has it, and it's `null` for the rest |
| `recipe` | string | what `tickwave decode -d` takes to read it |
| `or_recipes` | list of strings | others that read it just as well, or with a few errors more, such as 7 bits and a parity bit for 8 bits |

### A reading

A count that the protocol doesn't have is missing.

| Key | Type | What it says |
| --- | --- | --- |
| `span` | span or missing | the stretch it was tried on. It's missing in `look --against`, where the counts are of all the stretches together |
| `frames` | integer or missing | CAN's frames |
| `transfers` | integer or missing | SWD's or I2C's transfers |
| `bytes` | integer or missing | a UART's bytes, or I2C's without the addresses |
| `unanswered` | integer or missing | how many of SWD's transfers, or of I2C's addresses, nobody answered |
| `waits` | integer or missing | how many of SWD's transfers were answered with WAIT. It's missing if none were |
| `faults` | integer or missing | how many were answered with FAULT. It's missing if none were |
| `joined` | integer or missing | how many of I2C's transfers end with a repeated START instead of a STOP |
| `errors` | integer or missing | how many errors the decoder found, such as a UART's framing errors. It's missing if there are none |

### What `look` left out

Gaps aren't here, though the text has them in the same place. They're in each channel's `unknown`.

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"cannot_read"`, `"worked_out"`, `"clock_never_pauses"`, `"too_many"` or `"only_protocols"` | which of the tables below has the rest of its keys |

A channel this version can't read:

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"cannot_read"` | the channel is `"unavailable"` |
| `channel` | string | which one |
| `reason` | string | why it can't be read, in words |

A channel that's worked out from others:

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"worked_out"` | the channel is `"derived"` |
| `channel` | string | which one |

A clock that runs all the time. What follows a clock shows after a pause, so it can't be told here:

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"clock_never_pauses"` | the channel may have followers that aren't in `follows` |
| `clock` | string | which one |
| `channels` | list of strings | the channels that may follow it |
| `see` | span | a stretch where you can look at them |

More busy channels than were tried:

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"too_many"` | 16 channels are tried for a protocol at most: those you named, and then the busiest |
| `channels` | list of strings | those that weren't |

The protocols that were tried, which is there if any channel was busy enough to try one:

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"only_protocols"` | `tickwave decoders` lists more |
| `tried` | list of strings | the decoders that were tried |

## What `look --against` writes

```sh
tickwave look web/fixtures/middle-gap.tickwave --against web/fixtures/paged-gaps.tickwave --json
```

This is one object on one line too. Laid out, with what was cut on the lines with `…`:

```json
{
  … format, tickwave, command and recording, as in any answer
  "against": {
    "name": "paged-gaps.tickwave",
    "content_id": "blake3:fca2f28b8ca8e93fbc10d6d4b05137ee6d381d985fbabc374da82ae8973471f1",
    "ticks_per_second": [1000000000, 1],
    "length": 1000000
  },
  "asked": {"channels": [], "span": [0, 1000000]},
  "in_both": ["A", "B"],
  "lined_up": {
    "channel": "B",
    "edge": 1,
    "edges": {"recording": 2, "against": 2},
    "rises": true,
    "at": {"recording": 100000, "against": 100000}
  },
  "compared": {"recording": [0, 1000000], "against": [0, 1000000]},
  "differ": [
    … the time from B's fall to A's first rise
    {
      "what": "length",
      "channel": "A",
      "of": "pulses",
      "lasts": {"recording": 5000, "against": 2000},
      "by": 0.6,
      "see": {"recording": [300000, 500000], "against": [300000, 500000]}
    }
  ],
  … alike, with one entry
  "not_compared": [
    … the gaps of A in each
    {"why": "data", "channel": "A", "edges": {"recording": 99, "against": 498}},
    {"why": "only_protocols", "tried": ["uart", "swd", "i2c", "can"]}
  ]
}
```

Its keys aren't those of `look` alone. The ticks in a pair are each recording's own, so the same
moment can be at another tick in each. If the two have different `ticks_per_second`, turn a pair of
times into seconds before you compare them. `by` has done that already.

These come after [what every answer has](#what-every-answer-has), where `asked.span` is about the
first recording:

| Key | Type | What it says |
| --- | --- | --- |
| `against` | object | the other recording, with the same keys as `recording` |
| `against.name` | string | its file's name |
| `against.content_id` | string | what identifies its data |
| `against.ticks_per_second` | list of 2 integers | its ticks per second, as a fraction |
| `against.length` | integer | how long it is, in its own ticks |
| `asked.channels` | list of strings | the channels you named. It's empty if you named none |
| `in_both` | list of strings | the channels both have, of those you asked for. These were compared |
| `lined_up` | [shared edge](#a-shared-edge) or null | the edge that lines the two up. It's `null` if there's none that would do. Then no times are compared, nor how many bursts there are, nor how many edges a busy channel has |
| `compared` | pair of spans | the stretch of each that was compared |
| `differ` | list of [differences](#a-difference) | what differs, the most telling first |
| `alike` | list of [differences](#a-difference) | what was measured in both and is too close to be a difference, the furthest apart first |
| `not_compared` | list of [things left out](#what-wasnt-compared) | what `look` can't hold against each other |

### A shared edge

| Key | Type | What it says |
| --- | --- | --- |
| `channel` | string | the channel it's on |
| `edge` | integer | which of the channel's edges it is, counted from 1 |
| `edges` | pair of integers | how many edges the channel has |
| `rises` | boolean | `true` for a rise, `false` for a fall |
| `at` | pair of ticks | where it is |

### A difference

| Key | Type | What it says |
| --- | --- | --- |
| `what` | `"interval"`, `"edges"`, `"reading"`, `"length"`, `"bursts"`, `"level"`, `"analog_bursts"`, `"lag"`, `"picks_up"` or `"unlike"` | which of the tables below has the rest of its keys. In `alike` it's `"interval"`, `"length"`, `"level"` or `"lag"` |
| `by` | number or null | how far apart the two are, as a share of the larger: 0.1 is a tenth. It's over 1 if they have opposite signs. A level's is a share of how far the channel goes in all. It's `null` if what differs isn't one number |
| `see` | pair of spans or null | a stretch of each where you can look at it. It's `null` in `alike`, if the two aren't lined up, and for `"level"`, `"lag"` and `"picks_up"` |

How long it is from one edge to another:

| Key | Type | What it says |
| --- | --- | --- |
| `what` | `"interval"` | the time between two edges that both have |
| `from` | [shared edge](#a-shared-edge) | the edge it's counted from |
| `to` | [shared edge](#a-shared-edge) | the edge it's counted to |
| `lasts` | pair of integers | the ticks between them. It's negative if `to` comes first |
| `or_from` | object or null | an earlier edge that `to` keeps its distance from, so it may be what `to` waits for. It's `null` if there's none |
| `or_from.from` | [shared edge](#a-shared-edge) | that edge |
| `or_from.lasts` | pair of integers | the ticks from there to `to` |

A channel that does something else, or does it more often:

| Key | Type | What it says |
| --- | --- | --- |
| `what` | `"edges"` | its level at the start differs, or how many edges it has |
| `channel` | string | the channel |
| `edges` | pair of [edge lists](#an-edge-list) | what it does in each |

A protocol that only one of them reads as, that isn't answered or has errors in one, or whose transfers
end otherwise:

| Key | Type | What it says |
| --- | --- | --- |
| `what` | `"reading"` | the same decoder on the same channels |
| `decoder` | string | the decoder |
| `channels` | list of objects | what it reads |
| `channels[].port` | string | what the decoder calls the line |
| `channels[].channel` | string | the channel |
| `read` | pair of ([readings](#a-reading) or null) | what it read in each, or `null` in one that doesn't read as this |

How long a channel's pulses last:

| Key | Type | What it says |
| --- | --- | --- |
| `what` | `"length"` | one length that stands for many pulses |
| `channel` | string | the channel |
| `of` | `"pulses"`, `"high_pulses"`, `"low_pulses"`, `"pulse_unit"`, `"other_pulses"`, `"other_high_pulses"` or `"other_low_pulses"` | which length it is: the one most pulses have, most high ones or most low ones, or the time that all are whole multiples of. The others are the most common length after those, as where a clock waits between two bytes |
| `lasts` | pair of lengths | how long it is |

A digital channel's bursts. What doesn't differ is `null`:

| Key | Type | What it says |
| --- | --- | --- |
| `what` | `"bursts"` | how many there are, how large they are, or how far apart |
| `channel` | string | the channel |
| `count` | pair of integers or null | how many bursts there are |
| `edges` | pair of integers or null | how many edges most of them have |
| `apart` | pair of (list of 2 lengths) or null | the shortest pause between two and the longest |

A level that only one of them keeps to. In `alike`, it's the one the first recording is at the
longest:

| Key | Type | What it says |
| --- | --- | --- |
| `what` | `"level"` | an analog channel's level |
| `channel` | string | the channel |
| `level` | pair of [levels](#a-level) | what it keeps to in each |

An analog channel's bursts. A `count` or `mean` that doesn't differ is `null`:

| Key | Type | What it says |
| --- | --- | --- |
| `what` | `"analog_bursts"` | how many there are, or how high |
| `channel` | string | the channel |
| `over` | pair of (number or null) | the value the bursts go over, or `null` in one that never goes that high |
| `count` | pair of integers or null | how many bursts there are |
| `mean` | pair of numbers or null | the average of the samples in most of them |

How long after its leader a channel's edges come:

| Key | Type | What it says |
| --- | --- | --- |
| `what` | `"lag"` | the channel follows the same one in both |
| `channel` | string | the channel that follows |
| `leader` | string | the channel it follows |
| `rises` | boolean | `true` if it's after the leader's rises, `false` for its falls |
| `lag` | pair of (list of 2 integers) | the fewest ticks it comes after, and the most |

A channel that nothing drives in one of them:

| Key | Type | What it says |
| --- | --- | --- |
| `what` | `"picks_up"` | the channel only picks up another in one of them |
| `channel` | string | the channel |
| `leader` | string | the one it picks up |
| `picks_up` | pair of booleans | `true` for the recording where nothing drives it |

Something that doesn't fit in with the rest of its channel, in one of them only:

| Key | Type | What it says |
| --- | --- | --- |
| `what` | `"unlike"` | the other recording has nothing of the kind on that channel |
| `unlike` | pair of ([odd things](#unlike-the-rest) or null) | what it is, and `null` for the recording without it |

### An edge list

| Key | Type | What it says |
| --- | --- | --- |
| `starts` | boolean or null | the level at the start, `true` for high. It's `null` if the channel isn't known there |
| `count` | integer | how many edges there are |
| `first` | list of objects | the first twelve of them |
| `first[].at` | tick | where the edge is |
| `first[].rises` | boolean | `true` for a rise, `false` for a fall |

### A level

| Key | Type | What it says |
| --- | --- | --- |
| `kept` | object or null | the level it keeps to. It's `null` if it keeps to none near the other's |
| `kept.median` | number | the value in the middle of those at this level |
| `kept.share` | number | how many of the samples are at it, from 0 to 1 |
| `least` | number | the lowest value at that level, or the channel's lowest if `kept` is `null` |
| `most` | number | the highest one, in the same way |

### What wasn't compared

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"only_in_one"`, `"other_kind"`, `"data"`, `"samples"`, `"said"`, `"not_recorded"`, `"not_looked_at"` or `"only_protocols"` | which of the tables below has the rest of its keys |

Channels that only one recording has:

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"only_in_one"` | there's nothing to hold them against |
| `channels` | pair of (list of strings) | those that only this one has. One of the two lists can be empty |

A channel of another kind or unit in each:

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"other_kind"` | the two can't be compared |
| `channel` | string | the channel |
| `kind` | pair of strings | what it is, in words: `"digital"`, `"analog"`, or `"analog (V)"` with its unit |

A digital channel whose edges come at other times, as they would with other data on it:

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"data"` | nothing else was said of it |
| `channel` | string | the channel |
| `edges` | pair of integers | how many edges it has |

An analog channel that keeps to no level and has no bursts to compare:

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"samples"` | there's nothing to go by |
| `channel` | string | the channel |

What a protocol says that both read as:

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"said"` | the bytes, words or messages aren't compared |
| `decoder` | string | the decoder |
| `channels` | list of objects | what it reads |
| `channels[].port` | string | what the decoder calls the line |
| `channels[].channel` | string | the channel |
| `recipe` | pair of strings | what `tickwave decode -d` takes to read it in each |

A channel with gaps. The rest of it is still compared:

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"not_recorded"` | it has a gap in one of them or in both |
| `channel` | string | the channel |
| `unknown` | pair of [gaps](#gaps) | where |

A channel that `look` doesn't read, because it's worked out from others or this version can't read
it:

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"not_looked_at"` | there's nothing to compare |
| `channel` | string | the channel |

The protocols that were tried, which is there if any channel was busy enough to try one:

| Key | Type | What it says |
| --- | --- | --- |
| `why` | `"only_protocols"` | `tickwave decoders` lists more |
| `tried` | list of strings | the decoders that were tried |

## What `edges` writes

```sh
tickwave edges web/fixtures/middle-gap.tickwave A:rise --window 580us..720us --json
```

```json
{"format":"tickwave-answer/1","tickwave":"0.6.0","command":"edges","recording":{"name":"middle-gap.tickwave","content_id":"blake3:c043f9a31f4718829df1ad844fb546ca4a5a365edc136bd80b4aa1f5e10ec3b8","ticks_per_second":[1000000000,1],"length":1000000},"asked":{"channels":["A"],"edges":["rise"],"span":[580000,720000],"level_of":[]}}
{"channel":"A","tick":580000,"level":true,"since":5000}
{"channel":"A","tick":590000,"level":true,"since":5000}
{"channel":"A","tick":600000,"level":null,"since":5000,"edge":false}
{"channel":"A","tick":700000,"level":true,"since":null,"edge":false}
{"channel":"A","tick":710000,"level":true,"since":5000}
{"closing":{"rows":5,"of":5,"channels":[{"name":"A","starts":false,"edges":3,"known":[580000,720000],"unknown":{"count":1,"ticks":100000,"samples":0,"first":[[600000,700000]]}}]}}
```

There are five rows and three rises. The other two rows are where samples were lost, at 600,000, and
where the channel is known again.

The first line, after [what every answer has](#what-every-answer-has):

| Key | Type | What it says |
| --- | --- | --- |
| `asked.channels` | list of strings | the channels you asked for, each once |
| `asked.edges` | list of (`"rise"`, `"fall"` or `"edge"`) | which edges of each, in the same order. `"edge"` is both ways |
| `asked.level_of` | list of strings | the channels you gave with `--level-of` |

The rows, in the order of their ticks. Those at one tick are in the order you named the channels:

| Key | Type | What it says |
| --- | --- | --- |
| `channel` | string | the channel |
| `tick` | tick | where the edge is, or where the channel stops being known or is known again |
| `level` | boolean or null | the level from there on, `true` for high. It's `null` where the channel stops being known |
| `since` | length or null | how long after the channel's last edge this is, whichever way that one went and even if it's before the window. It's `null` if there's no edge before, or if there's a gap in between |
| `edge` | `false` or missing | only there on a row that isn't an edge |
| `level_of` | object or missing | the levels and values just before `tick`. It's only there with `--level-of` |
| `level_of.<name>` | reading or null | what the channel of that name has just before `tick`: for an analog one, its last sample before it. It's `null` where the channel isn't known |

The last line has one key, `closing`. Its value is an object with these:

| Key | Type | What it says |
| --- | --- | --- |
| `rows` | integer | how many rows were written |
| `of` | integer | how many there are, with those that aren't edges. It's more than `rows` only if `--limit` left some out |
| `channels` | list of objects | the channels you asked for, then those that only `--level-of` names |
| `channels[].name` | string | its name |
| `channels[].starts` | reading or null | what it has at the start of the span, before an edge that lies right there. It's `null` if the channel isn't known there |
| `channels[].edges` | integer or missing | how many edges it has of those you asked for: for `A:rise`, only the rises. `--limit` doesn't change it. A channel that only `--level-of` names doesn't have the key |
| `channels[].known` | span or null | where it was recorded, from its first place to its last in the span, or `null` if it wasn't |
| `channels[].unknown` | [gaps](#gaps) | where it wasn't recorded |

## What `measure` writes

```sh
tickwave measure testdata/look/relay.tickwave LOG --after RELAY:edge --json
```

```json
{"format":"tickwave-answer/1","tickwave":"0.6.0","command":"measure","recording":{"name":"relay.tickwave","content_id":"blake3:6b0d4746ba8bab0d811a1bbea7eeb172e117fc938434a5684c39aa648077e1c6","ticks_per_second":[1000000000,1],"length":142894399},"asked":{"channel":"LOG","edge":"edge","after":{"channel":"RELAY","edge":"edge"},"between":null,"level_of":null,"span":[0,142894399]}}
{"count":8,"least":700,"p5":700,"median":700,"p95":700,"most":700,"mean":700,"mixed":false,"exact":true,"lengths":[{"count":8,"least":700,"most":700,"median":700,"total":5600,"first":10714461}]}
{"closing":{"rows":1,"of":1,"left_out":{"no_partner":6567,"not_followed":0,"cut_off":1},"two_sources":false,"channels":[{"name":"LOG","edge":"edge","edges":6576,"known":[0,142894399],"unknown":{"count":0,"ticks":0,"samples":0,"first":[]}},{"name":"RELAY","edge":"edge","edges":8,"known":[0,142894399],"unknown":{"count":0,"ticks":0,"samples":0,"first":[]}}]}}
```

The first line, after [what every answer has](#what-every-answer-has):

| Key | Type | What it says |
| --- | --- | --- |
| `asked.channel` | string | the channel you asked for |
| `asked.edge` | `"rise"`, `"fall"` or `"edge"`, or null | which of its edges. `"edge"` is both ways. It's `null` with `--between` |
| `asked.after` | object or null | the edges you gave with `--after`. It's `null` without that, and if they're the very edges it measures, which gives the same as no `--after` |
| `asked.after.channel` | string | their channel |
| `asked.after.edge` | `"rise"`, `"fall"` or `"edge"` | which of its edges |
| `asked.between` | object or null | the values you gave with `--between`, or `null` without it |
| `asked.between.low` | number | the lower one |
| `asked.between.high` | number | the higher one |
| `asked.between.unit` | string | the channel's unit, which both are in |
| `asked.level_of` | string or null | the channel you gave with `--level-of`, or `null` without it |

There's one row, or four with `--between`, which come in the order of the values of `goes`. With
`--level-of` there's one for low and one for high, and then one for those where the level isn't known, if
there are any:

| Key | Type | What it says |
| --- | --- | --- |
| `goes` | `"rise"`, `"fall"`, `"low_and_back"` or `"high_and_back"`, or missing | which way the channel goes. The last two are those that left one value and came back without reaching the other. It's only there with `--between` |
| `level` | boolean, null or missing | the level of the `--level-of` channel where each of them begins, just before the edge it's timed from: `true` for high, `null` where it isn't known. It's only there with `--level-of` |
| `count` | integer | how many times it was measured. It can be 0 |
| `least` | length or null | the shortest. This and the five after it are `null` if `count` is 0 |
| `p5` | length or null | nine tenths of them or more lie from here to `p95`. A twentieth is left out at each end |
| `median` | length or null | the one in the middle, and of the middle two the shorter |
| `p95` | length or null | the other end of those nine tenths |
| `most` | length or null | the longest |
| `mean` | length or null | the average |
| `mixed` | boolean | `true` if they're spread too far for one figure to stand for them all |
| `exact` | boolean | `false` if more than 65,536 lengths differ. Then `p5`, `median` and `p95` are to within 1/64 |
| `farthest` | object or missing | how far they got before they turned back. It's only on `"low_and_back"` and `"high_and_back"`, and only if there are any |
| `farthest.value` | number | the value |
| `farthest.tick` | tick | where it first got there |
| `lengths` | list of [length groups](#length-groups) | all of them, the shortest first |

The last line has one key, `closing`. Its value is an object with these:

| Key | Type | What it says |
| --- | --- | --- |
| `rows` | integer | how many rows were written |
| `of` | integer | how many there are. `measure` writes them all, so it's the same |
| `left_out` | object | how many edges, or changes from one value to the other, weren't measured |
| `left_out.no_partner` | integer | edges with nothing to count from: the first in the span, or with `--after`, those with none of its edges since the channel's edge before. With `--between`, those under way at the start of the span or its end |
| `left_out.not_followed` | integer or missing | edges of the `--after` channel that have another of them before the next of the channel's. It's only there with `--after` |
| `left_out.cut_off` | integer | edges whose partner may lie in a gap, or, with `--after`, outside the span. With `--between`, those with a gap on the way |
| `two_sources` | boolean | `true` if two instruments recorded the channels and a merge lined them up. The lengths are then only as good as that, and always whole ticks but for `mean` |
| `channels` | list of objects | the channel you asked for, then the one you gave with `--after`, then the one with `--level-of` |
| `channels[].name` | string | its name |
| `channels[].edge` | `"rise"`, `"fall"` or `"edge"`, or missing | which of its edges were measured. It's missing with `--between`, and for the `--level-of` channel |
| `channels[].edges` | integer or missing | how many of those it has in the span. It's missing where `edge` is |
| `channels[].starts` | boolean, null or missing | the level at the start of the span, `true` for high, or `null` if it isn't known there. It's only there for the `--level-of` channel |
| `channels[].samples` | integer or missing | how many samples start in the span. This and the three after it are only there with `--between` |
| `channels[].every` | length or missing | how long it is from one sample to the next |
| `channels[].least` | number, null or missing | the lowest value, or `null` if there are no samples |
| `channels[].most` | number, null or missing | the highest, in the same way |
| `channels[].known` | span or null | where it was recorded, from its first place to its last in the span, or `null` if it wasn't |
| `channels[].unknown` | [gaps](#gaps) | where it wasn't recorded |

## What they share

### Length groups

Lengths of about one size are counted as one group. In a group, each length is at most 4 % and a
tick longer than the next shorter one.

| Key | Type | What it says |
| --- | --- | --- |
| `count` | integer | how many lengths are in the group |
| `least` | length | the shortest |
| `most` | length | the longest |
| `median` | length | the one in the middle, and of the middle two the shorter. It's to within 1/64 if more than 65,536 lengths differ |
| `total` | length | how long they last together |
| `first` | tick | where the first of them begins. With `measure --after`, that's the edge it's counted from |

### Gaps

A gap is where a channel wasn't recorded: samples were lost, or the channel begins after the span
does or ends before it.

| Key | Type | What it says |
| --- | --- | --- |
| `count` | integer | how many gaps there are |
| `ticks` | integer | how long they last together |
| `samples` | integer | how many samples the capture says were lost. It's 0 if the capture doesn't say, as for any digital channel |
| `first` | list of spans | the first twelve gaps. An analog channel's go from the last sample before to the first one after, so one at its end begins a sample before its `known` ends |
