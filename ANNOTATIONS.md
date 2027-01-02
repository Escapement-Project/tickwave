# tickwave sidecar annotations, version 1

Annotations mark spans and points on a recording: a transfer, an acknowledge, a misread, a stretched
clock period. They live beside the recording in text files, so you can diff them, edit them by hand,
and regenerate them without touching the recording. To send a recording with them as one file, put
them inside it (see [Bundling](#bundling)). A page's text cites an annotation by its id.

Status: stable, with the recording format.

## Files

A recording `rec.tickwave` has one hand-written TOML file, `rec.annotations.toml`. A program that
generates annotations, such as a protocol decoder, writes its own JSON Lines file,
`rec.wire_swd.jsonl`, and the TOML file includes it. An included file sits beside the hand-written
one and is named on its own, without a directory.

A generator's file is its own: it rewrites it whole on each run, or adds, changes and removes its notes
one at a time. It may start the hand-written file when there is none. After that it may add its own
file's name there, last in `include`, or an `include` line below `recording_id` if there is none, and
every other byte stays as it was. Only tickwave's editor edits the rest, and it keeps the file's
comments, order and layout, so a rerun can't touch a hand edit.

A script that re-pins a sidecar to a reconverted recording may rewrite `recording_id` there and in the
first line of each file it includes, and nothing else.

A sidecar includes one file of each generator: a bundle's annotation parts name a line's generator,
not its file (FORMAT.md, "Annotations").

A generator runs after the recording is converted, and reads the recording's id from
`tickwave info --json` (`header.content_id`).

## The hand-written file

```toml
format = "tickwave-annotations/1"
recording = "rec.tickwave"               # optional; checked against the file name when known
recording_id = "blake3:4f2a…"            # the recording's content id
include = ["rec.wire_swd.jsonl"]         # generator files, beside this one

[[annotation]]
id = "read-ack-check"
start = "317.85882 ms"
end = "317.85891 ms"
channels = ["SWCLK", "SWDIO"]
label = "The 12-cycle period before read data"
kind = "period"
measure = { channel = "SWCLK", what = "rate" }

[[annotation]]
id = "first-misread"
ref = "wire_swd/misread/412093311"
label = "NXP's firmware misreads at 25 MHz"
```

A `text` may go over several lines, as TOML's `"""` strings do. Each line end in it reads as a line
feed, whether the file ends its lines in LF or CRLF.

A file that uses what version 1.1 adds says so, with `format = "tickwave-annotations/1.1"`. Its
`[[decode]]` tables and its refs to decoded items are described below. A file that overlays
channels names version 1.2, `format = "tickwave-annotations/1.2"`, for its `[[overlay]]` tables, and
a file that holds persistence views names version 1.3, for its `[[persistence]]` tables. One whose
`[view]` lists errors that are expected or decoders that are hidden names version 1.4.

## A generator's file

The first line names the generator, and each later line is one annotation. Blank lines are skipped.

```
{"format": "tickwave-annotations/1", "source": "wire_swd", "version": "9f3c2e1", "recording_id": "blake3:4f2a…"}
{"id": "misread/412093311", "kind": "misread", "start": 412093311, "end": 412094105, "channels": ["SWDIO"], "label": "parity wrong"}
```

`source` is the generator's name. It isn't empty and holds no whitespace, `/` or `\`, because
tickwave names the generator's file after it, `rec.<source>.jsonl`, beside the recording. `version`
is optional: the generator's own commit or hash, for provenance. `role` is optional too: the paint
roles the generator's lines paint with, each a table as the hand-written file's `[[role]]` gives one
(below).

```
{"format": "tickwave-annotations/1", "source": "wire_swd", "recording_id": "blake3:4f2a…", "role": [{"name": "probe", "label": "probe drives"}, {"name": "target", "label": "target drives", "weight": 1}]}
```

## Fields

| Field | Meaning |
| --- | --- |
| `id` | Hand-written: any name without whitespace or `/`. Generated: the full id is `<source>/<id>`. |
| `start`, `end` | Times. `end` is absent for a point, never null. |
| `channels` | Names of the recording's channels, derived ones included. Absent or empty means every channel. |
| `label` | Short text shown with the annotation. |
| `kind` | A free word (`transfer`, `misread`, `stall`). Styling and filtering key on it. |
| `text` | Longer text, shown in an inset's caption. |
| `paint` | A role the sidecar declares (below), such as `probe`: the annotation's channels draw over its span in the role's look. |
| `measure` | `{channel, what}`: the inset shows a measure taken from the channel's edges inside the span (below). The channel must be digital, and the annotation a span. |
| `values` | Figures the annotation states, by name, each a decimal and its unit (below). |
| `ref` | Hand-written only: the full id of a generated annotation, whose fields this one takes where it leaves them out; or, in a file of version 1.1 or later, the citation of a decoded item, whose label it adds to (see "Decoded items"). This one takes its span and channels. |

A file may hold no other fields, `measure`'s included: a misspelt one is an error, not ignored. A
key stated twice in any object of an annotation, its `measure` and `values` included, is an error
too, whatever the file's version. A later minor version can add fields (see Versions).

## Roles

A paint role says who drives a line, or anything else a page colours a stretch of a channel by.
The sidecar declares each role it paints with: the hand-written file in `[[role]]` tables, and a
generator in its file's first line, as `role`.

```toml
[[role]]
name = "neither"
label = "neither drives"
colour = ["#8a8a8a", "#5c5c5c"]
dash = [2, 1]
```

| Field | Meaning |
| --- | --- |
| `name` | What a `paint` names. Lower-case letters, digits and `_`, starting with a letter, at most 32 bytes. |
| `label` | What a key and a readout say for the role, at most 200 bytes. The name where it is left out. |
| `colour` | `"#rrggbb"` for both faces, or a `[day, night]` pair of them. |
| `weight` | CSS pixels added to the trace's line weight, from 0 to 4. 0 where it is left out. |
| `dash` | The role's dash and gap lengths, in pairs: at most 8 numbers, each from 0 to 64, together at least 1. Each is a number of the role's line widths, its weight included. A solid line where it is left out. |

A role takes no other field. A file declares at most 64 roles, and so do a sidecar's files between
them. A file that declares more is one problem, and its roles past the 64th aren't read.

A `paint` names a declared role. The check reports one that names no declared role, once for each
name, where it's first used. A reader that shows such a sidecar keeps the annotation, but draws its
channels as if it painted nothing and keys nothing for it.

Roles keep the order they're declared in: the hand-written file's, then each generator's, in the
order `include` lists the files. One name may be declared in several files, alike. Each field is
compared once its default is filled in: a label left out is the name, a weight left out is 0, and
one colour is the pair of it. A colour or a dash left out equals only one left out. A name declared
differently in two files is a problem. A name declared alike again keeps the place it first took. A
file that declares one name twice is a problem.

A decoder declares the roles it paints with, such as `probe`, `target` and `neither`. Where decoders
run, a role the sidecar declares wins by name, with its label, colour and dash, and that isn't a
problem. A decoder's role that the sidecar doesn't declare takes what a declaration of its name
alone would give: its name as its label, its colour by its place, and a solid line. The sidecar's
roles come first, in their order, then the decoders' others, in the order of the `[[decode]]` tables
and each decoder's own. The first role without a colour of its own takes the trace's colour, so a page
that declares its roles keeps it.

Each field of a role's look comes from the first of these that gives it:

1. The host: the page's `--tickwave-role-<name>`, `-weight` and `-dash` (web/README.md, "Styling"),
   or an egui host's `Palette::roles`. A host's weight or dash outside the bounds a declaration's
   is held to is left to the declaration, and a host can make a dashed role solid.
2. The role's declaration.
3. For the colour alone, the role's place in the order of declarations: the first one that declares no
   colour takes the trace's, and the rest ink. A role that neither gives a dash is solid.

A declared colour takes the host's face: its day colour by day, and its night colour by night.

Where several annotations paint a channel at a tick, the latest in sidecar order draws it. A dash
runs on along a painted stretch from where the stretch starts, across the line's edges, and
starts again after a gap in the data.

The roles travel with the recording when it's bundled, in the hand-written file and the generators'
first lines. A recording that a writer finishes bundles each generator's roles in its file's first
line. But the writer holds them until it finishes, so a recording repaired after it was cut off
before it finished keeps none of them. A recording read from a writer's snapshot while it's being
written doesn't have them either.

## The stored view

The hand-written file may store how a view of the recording starts, in a `[view]` table. A page or
a host that says how to show the recording wins over it.

```toml
[view]
channels = ["SWDIO", "SWCLK"]
start = "377.09 ms"
end = "377.25 ms"
colour = ["#d9480f", "#ff8a50"]
```

| Field | Meaning |
| --- | --- |
| `channels` | The channels a view shows, in this order. Every channel where it is left out. |
| `start`, `end` | The span a view shows first: times, as annotations' are. The capture's start and end where they are left out. |
| `colour` | The trace's colour, `"#rrggbb"` or a `[day, night]` pair, under the page's `series` colour. Ink where it is left out. |
| `expected` | Errors that are no news in this recording, each by what it says, such as `"No answer from 0x50"`. In a file of version 1.4 or later. |
| `expected_kinds` | Kinds of which every error is no news, each `"<analysis>/<kind>"`, such as `"i2c/no-answer"`. In a file of version 1.4 or later. |
| `hidden_decoders` | The decoders that have no row, each by its analysis's id. In a file of version 1.4 or later. |

Each channel is the recording's, a derived channel included, and named once, and `channels` lists
at least one. The span lies in the capture and ends after it starts. The table takes no other field.

A memory on I2C doesn't answer while it writes, and software asks until it does. A decoder reports
each of those as an error, because it can't know that they were meant. A view doesn't mark an error
that is expected, and leaves it out of the errors it counts and lists. It says how many it left out,
and the item itself still says what happened. An error's words are those a viewer shows for it, of
whichever analysis, compared as they are written. They are the decoder's, and a later version of one
may say it otherwise: the error is then marked again. So an entry that fits no error isn't a problem,
and neither is a kind of an analysis the file doesn't have. Each list holds at most 64.

A decoder that is hidden still decodes: its items are listed and searched, its errors count, and a
decoder that reads it goes on. A view gives it no row until the reader asks for that, and the lines it
reads keep theirs. `hidden_decoders` holds at most 64, and an id of an analysis the file
doesn't have isn't a problem, since a page can show the recording with decoders of its own.

## Overlays

A hand-written file of version 1.2 or later may hold `[[overlay]]` tables, at most 64. Each one
draws two or more analog or derived channels in one row of a view, on one value range or each on
its own, as a scope overlays its traces.

```toml
[[overlay]]
label = "Supply current"
scale = "shared"
traces = [
  { channel = "I (verge)", series = "verge" },
  { channel = "I (stock)", series = "nxp", dash = [2, 1] },
]
```

| Field | Meaning |
| --- | --- |
| `scale` | `"shared"`: one value range over every trace, whose channels then share a unit. `"own"`: each trace its own range. Required: a table without it is a problem. |
| `traces` | Two or more tables, in the order they draw: the later over the earlier. |
| `traces[].channel` | An analog or derived channel of the recording, or one of a kind the reader doesn't know, which it holds to no kind and no unit. A channel is in one overlay at most, and named once in it. |
| `traces[].series` | Optional: a series name, such as `verge`, which a page's `--series-<name>` colours. Lower-case letters, digits, `_` and `-`, starting with a letter, at most 32 bytes. |
| `traces[].colour` | Optional: `"#rrggbb"` or a `[day, night]` pair, under the page's series colour, as `[view]`'s `colour`. Where neither gives one, the first trace in the list takes the trace's colour and the rest the second ink, `--ink-2` on a page: by place in the list, as with the dash. |
| `traces[].dash` | The trace's dash and gap lengths, as a role's `dash` takes them. Optional for the first four traces: where it is left out, the first draws solid and the second to fourth each take a pattern of their place in the list that means nothing else, `--dash-overlay-2` to `--dash-overlay-4` on a page. A trace keeps its pattern in a view that leaves an earlier one out. Required for a fifth trace and later. |
| `label` | Optional: the row's name, at most 200 bytes. Its traces' channel names, joined by ` / `, where it is left out. |

A table takes no other field, and a trace no other. A reader leaves out an overlay that breaks a
rule, and draws its channels in rows of their own; it keeps every other overlay. An overlay a
reader leaves out holds no channel, so a later one may name its channels.

An overlay is part of what the recording shows, not of how a view starts: it applies whichever
channels a page or a host shows, and a `<tickwave-inset>` draws the same rows as a
`<tickwave-view>`. A view draws an overlay in one row, at the place in its order of the
earliest of the overlay's channels it shows: the page's `channels`, else `[view]`'s, else the
recording's order, or a host's. The overlay's other channels have no row of their own. A
channel the view doesn't show is left out of the row. So is one it can't read (FORMAT.md,
"Unavailable channels"), which keeps a row of its own that says so. An overlay with fewer than
two channels left in its row is a channel's row as any other.

The tables travel with the hand-written file, so a bundle carries them as it carries `[view]`.
"Merging" says which of them a merge carries.

## Decoding

The hand-written file may hold `[[decode]]` tables, at most 64. Each one is an analysis a reader
runs over the recording: a protocol decoder reading some of its channels, or reading another
analysis's output.

```toml
[[decode]]
id = "swd"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
settings = { pause = "20 ms" }
```

| Field | Meaning |
| --- | --- |
| `id` | The analysis's name, which citations use. Not empty, no whitespace, `/` or `\`, and not the name of another analysis or a generator in the sidecar. |
| `decoder` | The decoder's name. |
| `version` | The decoder's major version, a whole number. A reader runs the newest decoder it has with that major. |
| `label` | Optional: the name its track shows. The decoder's name where it is left out. |
| `inputs` | One entry per input the analysis uses, by the decoder's name for it: a channel's name, or `{ analysis = "<id>" }` for another analysis's output. An input the decoder marks optional may be left out. |
| `settings` | Optional: the decoder's settings by name. One left out takes the decoder's default. Each is a flag (`true`), a whole number, a choice by its name (`"fast"`), a list of whole numbers, a time with its unit (`"20 ms"`), or a decimal: a whole number or a float with no more decimal places than the setting takes (`share = 2`, `share = 0.5`). |

The table takes no other field. Each channel an input names is the recording's, each analysis an
input reads is another table's, and the analyses read each other in no cycle. A reader checks the
decoder, its inputs' names and its settings when it binds the analysis, not when it reads the file.

A reader leaves out an analysis that breaks a rule here, and one whose decoder or major it lacks, or
can't run. It also leaves out every analysis that reads one it leaves out, and says why. It shows
the rest: the recording, its annotations, roles and view as before. Losing a decoder never loses the
file.

The tables travel with the hand-written file, so a bundle carries them as it carries `[view]`.
"Merging" says which of them a merge carries.

tickwave's editor writes the tables from a view's decoders. A reader's change, from the decoder
dialog or a track's name, puts the view's tables in place of the file's, in the order of their
tracks. A table that doesn't change keeps its text, and one that does keeps the comments above it
and how each field that doesn't change is written. A new table is laid out as above, with the
others, before the first annotation where the file had none. A file of format 1.0 that's given a
table names 1.1, and one left with none keeps its format.

The view's tables include each one it left out because it can't run it, so a change keeps that
table as the file has it. Where a change would leave the table reading an analysis that's gone, or
the file holds a table that breaks a rule, the editor refuses the change and names the table.

## Decoded items

A decoded item is cited as `<analysis>/<kind>/<anchor>`, with `.<discriminator>` after it where the
decoder gives one: `swd/transfer/412093311`. The anchor is a tick on the analysis's timeline, its
source's ticks. Those are the axis's ticks where the recording has one source starting at the axis's
tick 0, and the anchor doesn't move when a merge moves the source on the axis. The anchor is the
clock edge the decoder reads the item's first bit on, such as the rise that samples an SWD
transfer's start bit. A UART has no clock, so its byte is anchored at the edge its start bit begins
at. An item with no bits of its own, such as one clock period, is anchored at the edge it starts at:
an I2C transfer's bits are its bytes', so it's anchored at its START.
A span's padding never moves an anchor.

A decoder gives a discriminator only where two items of one kind can share an anchor, and takes it
from the wire too, such as a TAP's place in the chain. A decoder keeps both across its versions, so
a citation stays put. An item's parts are items too, of their own kinds, and cited the same way:
`swd/request/412093311`.

The anchor is written in digits, with a `-` before them where it's negative and no leading zero, and
lies within 2^53 of 0. The discriminator is a whole number from 1, in digits with no leading zero. A
discriminator above 2^32 − 1 names no item: no decoder gives one. The kind isn't empty and holds no
whitespace.

A page may cite a decoded item directly, as it cites an annotation by its id, without an alias (an
annotation whose `ref` names the item, below). A citation resolves as an alias with no fields of its
own does: to its item's span, channels, measure, label and values. Where the file has an annotation
whose id is the citation, the page cites that annotation.

A citation, or an alias's `ref`, resolves to the item at it that holds its anchor: one that starts
at or before the anchor and ends after it, or one of no length that lies at it. A decoder may anchor
an item at or past its end. Such an item resolves to nothing, and a check reports the citation as
naming an item that doesn't hold its anchor.

In a file of version 1.1 or later, a `ref` whose first segment is a `[[decode]]` table's id cites a
decoded item. No analysis takes a generator's name, so that segment says which of the two a `ref`
names. An alias of a decoded item takes the item's span and channels, the measure its kind declares,
and its values: its fields by name, each as its decoder writes it, such as `"0x00000040"` for a
register's value. It gives no `start`, `end`, `channels` or `measure` of its own: one it gives is a
problem. Its own `label` comes before the item's, joined by a colon and a space, as one label: "50
MHz asked: 17,095 transfers, 17,010 OK, 85 WAIT; read data 37.5 MHz, write data 49.9 MHz". An empty
label, the alias's or the item's, counts as none. Its own `values` add names the item doesn't have.
One that names a value the item has is a problem, so a file can't restate a figure from the wire,
but a page can state one the wire doesn't hold beside the ones it does. Its own `kind`, `text` and
`paint` stand, and its kind is the item's where it gives none.

```toml
[[annotation]]
id = "session-50"
ref = "sessions/session/377858886"
label = "50 MHz asked"
values = { asked = "50 MHz" }
```

An alias of a generated annotation joins nothing: its own fields replace the annotation's.

## Persistence

A hand-written file of version 1.3 or later may hold `[[persistence]]` tables, at most 64. Each one
is a persistence view: a window of the recording around each occurrence of an anchor, laid over the
others, as a scope's persistence display lays its sweeps. Each point is shaded by the share of
occurrences that pass through it. A page shows a table by its id, in place of the timeline, and so
does the native viewer, in place of its plot. `tickwave render --persistence` draws one.

```toml
[[persistence]]
id = "swdio-eye"
label = "SWDIO around each SWCLK rise"
anchor = "SWCLK:rise"
around = "-20ns..80ns"
span = "317.8ms..318.2ms"
traces = [{ channel = "SWDIO" }]

[[persistence]]
id = "supply-per-read"
anchor = "swd/transfer"
around = "-2us..20us"
paint = { channel = "SWDIO", role = "target" }
scale = "shared"
traces = [
  { channel = "I (verge)", series = "verge" },
  { channel = "I (stock)", series = "nxp", dash = [2, 1] },
]
```

| Field | Meaning |
| --- | --- |
| `id` | What a page names the view by. Not empty, with no whitespace and no `/`, at most 200 bytes, and unique among the file's `[[persistence]]` tables. Required. |
| `label` | Optional: the view's name, at most 200 bytes. Its traces' channel names, joined by ` / `, where it is left out. |
| `anchor` | What an occurrence is, below. Required. |
| `around` | The window around each occurrence, `"START..END"`: two times from the occurrence, such as `"-20ns..80ns"`. Once each rounds to a tick, START is zero or less and END more. Required. |
| `span` | Optional: where the occurrences are taken from. `"START..END"` in the recording's own time, which lies in the capture and ends after it starts, as `[view]`'s span does. Or `"@<id>"`: the span of the annotation the sidecar gives that id, a generated one by its full id, and an alias of a decoded item by its item's span. The whole recording where it is left out. |
| `paint` | Optional: `{ channel, role }`. Only the occurrences at whose tick that channel is painted that role count, below. The channel is any of the recording's but a derived one. |
| `scale` | `"shared"` or `"own"`, as an overlay's. Required where two or more traces are analog or derived, and a problem where fewer could be: a trace of a kind the reader doesn't know may be either. |
| `traces` | 1 to 16 tables, in the order they draw. |
| `traces[].channel` | A channel of the recording: digital, analog or derived, or one of a kind the reader doesn't know, which it holds to no kind. |
| `traces[].series`, `colour`, `dash` | Optional, as an overlay trace's. The analog and derived traces share a row, and each takes the dash of its place among them, as an overlay's traces do. So a fifth one and later needs a dash of its own. A trace on a channel the reader can't read takes no row, and keeps its place among them. |
| `traces[].anchor` | Optional: the trace's own anchor, in place of the table's, such as each run's clock in a merged recording. A channel may be traced twice only under two different anchors. |

An anchor is one of three:

- `<channel>:rise`, `<channel>:fall` or `<channel>:edge`: each rising, falling or either edge of a
  digital channel, or of one of a kind the reader doesn't know. The name ends at the last `:`, so it
  may hold colons of its own.
- `<analysis>/<kind>`: the start of each decoded item of that kind, from the analysis whose
  `[[decode]]` table has that id. Each part is as a citation's (Decoded items): not empty, and with
  no whitespace. The kind holds no `/`, because the anchor names a kind, not an item.
- `#<kind>`: the start of each annotation of that kind. The kind may hold whitespace, as an
  annotation's may, and is at most 200 bytes.

A reader looks for the `#` first, so a channel whose name starts with `#` can't anchor by its edges.
An anchor takes no `@<id>` or `@<time>`: `span` narrows the occurrences instead. Where an anchor
names no analysis but is a channel's name, such as `run1/CLK`, the problem says so: an edge anchor
ends in `:rise`, `:fall` or `:edge`.

`around` and `span` give each time as a string with its unit (Times), never as a bare number of
ticks. `around`'s may be negative. Each lies within 2^53 ticks of 0.

Where a table has `paint`, an occurrence counts where the channel is painted that role at its tick.
An annotation's paint there wins over a decoded item's, whatever their order, and among annotations
the latest in sidecar order wins, as in a view (Roles). Where two analyses' items paint it there,
the later analysis's wins. Analyses run in the order of their `[[decode]]` tables, each after the
analyses it reads. The role is one the sidecar declares. Where the file keeps a `[[decode]]` table,
it may be any role instead, because a decoder may declare it. `check --decode` holds such a role to
the decoders, and so do a view and `tickwave render --persistence` once the analyses bind. A view of
a table whose role no decoder declares says so, naming the role, and folds nothing, and a render of
one fails, naming the role, and draws nothing.

A table takes no other field, its `paint` no other and a trace no other. A reader leaves out a
table that breaks a rule, and keeps every other. A table it leaves out takes no id, so a later one
may give its id.

A view counts, for each pixel, the occurrences whose trace passes through it, each once however
often it crosses the pixel, and shades the pixel by their share. Where one occurrence's window holds
more than 64 edges or samples a pixel column, the view draws that occurrence from the recording's
overview, as it draws a wide window on the timeline. An overview's buckets lie where the recording
puts them, not where the occurrence does, so a pixel there counts the occurrences whose overview
reaches it.

## Measures

`measure` takes the channel's edges at ticks in `[start, end)`, so an edge at `end` is outside. It
counts the time between them in the ticks of the channel's source (FORMAT.md, "Sources"), and shows
no more digits than those carry. A span meant to measure from one edge to another starts at the
first edge's tick and ends one tick past the last.

- `rate` and `period`: the running clock. Its periods run from one rising edge to the next, so a
  span needs at least two rising edges. A period that runs across a gap, where the level wasn't
  known, isn't counted. Sort the span's n periods as p[0..n). Take
  Q1 = p[⌊(n − 1)/4⌋], Q3 = p[⌈3(n − 1)/4⌉], and IQR = Q3 − Q1, but at least one tick of the
  channel's source. Keep the periods within [Q1 − 1.5 IQR, Q3 + 1.5 IQR]: Tukey's fences. The
  measure is the mean of the kept periods, as a rate or a period, and the inset says how many it
  kept ("mean of 31 of 32 periods"). The fences keep a clock's edge jitter and its quantisation,
  such as 26 and 27 ns for a 26.67 ns clock. They drop pauses, and a long period that occurs in
  fewer than a quarter of the periods, such as a slow acknowledge check or a stretched cycle.
- `duration`: the time from the channel's first edge in the span to its last, of either
  polarity. A span needs at least two edges.

## Values

`values` holds the figures an annotation states, for a page's charts and tables to read. An
annotation gives them beside its label, as this alias of a session does:

```toml
[[annotation]]
id = "session-50"
ref = "wire_swd/session/377858886"
values = { asked = "50 MHz", read_data = "37.5 MHz", write_data = "49.9 MHz" }
```

In a generator's file the same is `"values": {"asked": "50 MHz", ...}`. A name is lower-case
letters, digits and `_`, starting with a letter. A value is a decimal, then one space and a unit
where it has one; a count, such as a marker's number, has none. It's a string, so `"81.0 KiB/s"`
keeps its last digit. tickwave never converts or rounds a value. A page compares units as text, so
micro is always `µ` (U+00B5 MICRO SIGN), as in times, and never the Greek letter mu (U+03BC). These
rules hold a file's own values. A decoded item's values are as its decoder writes them (Decoded
items).

## Times

A time is either a whole number of ticks from the capture's start, or a string holding a decimal and
a unit. The whole number is a JSON integer: digits with an optional `-`, and no fraction or
exponent, so not `12.0`. In the string, the decimal is digits with at most one `.` among them and at
least one digit, such as `12`, `12.5`, `.5` or `12.`, with an optional `-` or `+` before it. The
unit is `s`, `ms`, `us`, `µs`, `ns` or `ps`, after the decimal with or without whitespace between.
Whitespace around the whole is ignored, and whitespace means any character Unicode's `White_Space`
property holds, so `"12 ms"`, `"12ms"` and `" 0.012 s "` are one time. An exponent, digits grouped
with spaces, or a decimal without a unit is an error. A decimal converts to ticks exactly, without
floating point, and rounds to the nearest tick, halves away from zero. A time still lies in
`0..2^53` ticks once converted.

## Ids stay stable

Page text cites ids, so they must survive a decoder's rerun. A generator derives each id from the
recording, not from the run: its kind and start tick, as `misread/412093311`, not a counter. A
hand-written `ref` gives a generated annotation a name that reads well in prose. A decoded item's
anchor follows the same rule: it comes from the wire, not from the run.

## Order

Annotations keep sidecar order: the hand-written file's, in its order, then each included file's, in
the order `include` lists the files, line by line. The order matters, because a view steps through
the kind of the first annotation unless it was opened at another. So an author lists first an
annotation of the kind a page steps through.

## Resolved annotations

`tickwave annotations check --json` prints the annotations resolved, in sidecar order, and the
browser's decoder hands the page the same. Each has its full id, `source` (the generator's name;
null for a hand-written one), `start` and `end` in ticks, and the fields above. An alias keeps
`ref`, the full id of the generated annotation it names, so a page can tell the two apart. A reader
that leaves out a generated annotation leaves out an alias of it too, and says so, because a `ref`
resolves only to an annotation the reader keeps.

Resolving an alias of a decoded item needs the item. `tickwave annotations check --decode` resolves
it from the recording's decode record. Where the record is missing or stale, it decodes to resolve
the aliases, but still exits non-zero. Without `--decode`, check prints the alias with its `ref` and
no span, and that isn't a problem. The browser resolves it when a view or inset shows it, which
loads the decoders, and draws it in the annotation lane, current, pending or missing (DECODING.md,
"In the browser"). The native viewer resolves it as `--decode` does and shows it as a marker,
current, pending or missing (DECODING.md, "In the native renderer"). A reader that leaves out an
analysis leaves out each alias of its items too, and says so.

## Checks

`tickwave annotations check rec.tickwave` checks `rec.annotations.toml` beside the recording, or the
sidecar `--sidecar` names. It reports every problem it finds, then exits non-zero if there was any.
A page's build runs it, so a decoder rerun that drops an annotation the prose cites breaks the build
instead of the page. It checks that:

- both files declare format `tickwave-annotations/1`, or a later minor version of it (see
  Versions), and their `recording_id` matches the recording;
- `recording`, if given, names the recording's file;
- every included file is named without a directory, is provided, and every provided file is
  included;
- each generator's name is one the rule above allows, and no two files are of one generator;
- ids are unique, hand-written ids hold no `/`, and every `ref` names a generated annotation, or,
  in a file of version 1.1 or later, has a decoded item's shape and names a declared analysis;
- an alias of a decoded item gives no span, channels or measure, and names no value the item has
  (with `--decode`, where the item's values are known);
- every channel is one the recording stores or derives, a point and a span's `start` lie in
  `0..length`, and a span's `end` is not before its `start` and not past `length`;
- every `measure` names a digital channel, or one of a kind this version doesn't know, which may
  have edges; a known measure; and sits on a span;
- every value is a decimal, with one space and a unit where it has one, under a name of lower-case
  letters, digits and `_`;
- each role declaration holds to the rules above, no name is declared twice in a file or
  differently in two, and no file declares more than 64 roles, nor the files between them;
- every `paint` names a declared role;
- a `[view]` table holds to the rules above;
- each `[[decode]]` table holds to the rules above: its fields, a unique id, every channel it names
  exists, every `{ analysis }` names another table, and the analyses read each other in no cycle;
  a file holds at most 64, and a file of minor version 0 holds none;
- each `[[overlay]]` table holds to the rules above: its fields and its traces', a scale, two or
  more traces each naming an analog or derived channel of the recording, a channel in one overlay
  at most, a dash for a fifth trace and later, and for a shared scale one unit; a file holds at
  most 64, and a file of minor version 0 or 1 holds none;
- each `[[persistence]]` table holds to the rules above: its fields, its `paint`'s and its traces',
  a unique id, an anchor the grammar takes on a digital channel or a `[[decode]]` table the file
  keeps, a window around the occurrence, a span in the capture or naming an annotation the sidecar
  holds, a `paint` on a channel that isn't derived with a role the sidecar declares or leaves to
  its analyses, 1 to 16 traces on the recording's channels with a channel once under each anchor, a
  scale where two or more traces are analog or derived and none where fewer, a dash for a fifth of
  those and later, and for a shared scale one unit; a file holds at most 64, and a file of minor
  version 0 to 2 holds none;
- with `--decode`: each analysis binds (its decoder is known, its major available, its inputs and
  settings fit), no decoder that the items named need breaks a rule and is stopped
  ([DECODING.md](DECODING.md#what-the-host-checks)), each decoded item a `ref` names exists and is of its kind, each persistence view's
  `<analysis>/<kind>` anchor names a kind its decoder declares, each `paint` role the sidecar
  doesn't declare is one a decoder declares, and the recording's decode record is present and up
  to date. Anything else exits non-zero.

`--cite <citation>` checks a citation a page makes directly, as `--decode` checks a `ref`: the
decoded item exists and is of the kind the citation names. Give it once for each citation. With
`--json`, it prints each one's kind and span.

`--persistence <id>` checks a persistence view a page shows: the file has the table, keeps it, and
each of its anchors has an occurrence in its span. Give it once for each table. It decodes as
`--decode` does where an anchor, the `paint` or `@<id>` needs decoded items. It stops once each
anchor has an occurrence, so it counts none. With `--json`, it lists the tables it checked beside
the annotations, as `--cite` lists its citations.

`--full` decodes as `--decode` does, then resolves each alias and citation again by a pass from the
recording's start, and compares the two items whole: span, parent, status, fields, links and parts.
It doesn't compare their elements, the sequences of bits and states an item lists, because the
decode record holds none and the check keeps none. A field is compared by the value its decoder
wrote, not by its text, which two values can share. An item's parts are the items whose parent it
is, not their parts in turn. Where the two differ, it names the citation and the first difference.
Where differences and a broken record are the only problems, it exits with status 4, as for a broken
record alone. Without a current record there's nothing to compare, and it exits as `--decode` does.

## What a reader leaves out

A viewer shows what it can of a sidecar, beside the recording or bundled in it. It leaves out what
breaks a rule above, names it, and shows the rest. That can be one annotation, one table, the
`[view]`, or a generator's lines where its first line breaks a rule.

Beside a recording, an included file that isn't there, or a second file of one generator, costs its
own lines alone. A sidecar shows nothing where its hand-written file doesn't parse as TOML, names a
format the viewer can't read, or is for another recording, and the viewer says which.

A command that reads a sidecar given to it, such as `bundle`, `render --sidecar` or `chart`, checks
it first and stops at any problem. A `[[decode]]` table whose decoder it lacks isn't one, as the
check without `--decode` knows no decoder: `render`, `decode`, `chart` and a merge's `--anchor` name
the table and go on without it.

## Versions

A file's `format` names its version: `tickwave-annotations/1` is version 1, minor version 0, and
`tickwave-annotations/1.<n>` is minor version `n`. A minor version adds what a reader of an earlier
one can leave out and still read everything else as the file means it: top-level keys of the
hand-written file or of a generator's first line, fields of an annotation, of a role, of `measure`,
of the `[view]` table, of a `[[decode]]` table, of an `[[overlay]]` table and of its traces, of a
`[[persistence]]` table, of its `paint` and of its traces, and values of `measure`'s `what`.

In a file of a later minor version than it knows, a reader leaves out each such key it doesn't know,
and each `measure` whose `what` it doesn't know. It says which in a note that isn't a problem, and
keeps the annotation, role, view, analysis, overlay or persistence view they were in. In a file of
its own minor version or an earlier one, a key it doesn't know is an error, as everywhere else in
these files. Any other version is another format, which `check` refuses.

Version 1.1 adds `[[decode]]` tables and refs to decoded items. A file that names minor version 0
and holds `[[decode]]` tables is a problem, and its tables aren't read. A 1.0 reader leaves out
`[[decode]]` in a 1.1 file, with a note. It can't resolve a ref to a decoded item, so it leaves that
annotation out, as a problem, and reads everything else.

Version 1.2 adds `[[overlay]]` tables. A file that names minor version 0 or 1 and holds
`[[overlay]]` tables is a problem, and its tables aren't read. A 1.1 reader leaves out `overlay` in
a 1.2 file, with a note, and draws each channel in a row of its own.

Version 1.3 adds `[[persistence]]` tables. A file that names minor version 0, 1 or 2 and holds
`[[persistence]]` tables is a problem, and its tables aren't read. A 1.2 reader leaves out
`persistence` in a 1.3 file, with a note, and reads everything else.

Version 1.4 adds `expected`, `expected_kinds` and `hidden_decoders` to `[view]`. In a file that names
an earlier minor version, each is a problem, as a field the table doesn't take is, and the view isn't
read. A 1.3 reader leaves them out of a 1.4 file, with a note, marks every error and shows every
decoder.

A tool that writes these files again carries what it doesn't know rather than leaving it out. A
re-cut and repair carry an annotation's keys and `measure`s they don't know, whatever its file's
version, and name them. They do so because a generator's first line, which says its version, may
reach them after its annotations do (FORMAT.md, "Annotations"). Repair writes a first line of its
own version for a generator whose first line was lost with the cut, so a reader of that version then
counts the keys it carried as errors. A merge reads a file's version before the rest of it, and
carries what it doesn't know only from a file of a later minor version than its own, but no
top-level key of a hand-written one. Each of them still leaves out, and names, a line that breaks a
rule on a key it knows.

## Bundling

`tickwave bundle rec.tickwave -o shared.tickwave` checks the sidecar beside the recording, or the
one `--sidecar` names, then writes a copy of the recording with the sidecar's files in it, so you
can share a single file. The hand-written file and each generator file's first line go in its
annotation bundle, and each generator file's other lines in annotation parts (FORMAT.md,
"Annotations"). The content id stays the same. The roles, the stored view and the `[[decode]]`,
`[[overlay]]` and `[[persistence]]` tables are in the bundle, so a reader has them before it reads
any part.

## Merging

`tickwave merge` carries what each input's sidecar says of its recording into the merged
recording's. It takes the sidecar beside the input, or else the one the input bundles, its generator
files joined from the bundle and the annotation parts. They're bundled again as one sidecar under
the merged recording's id, each time on the merged recording's axis.

A sidecar goes only with the recording it was made for. A merge leaves out one whose hand-written
file gives another `recording_id` than the input's, and names both ids. A generator's file whose
first line gives another is left out by itself. Of a sidecar whose hand-written file doesn't parse
as TOML, or names an unknown format, only the generator files are carried. Where either lies beside
an input that bundles a sidecar too, the bundled one is carried in its place.

An annotation keeps the edges it marks: a time where a source tick lies in the input goes where that
tick lies in the merged recording (FORMAT.md, "Times"). With a `measure`, the source ticks are those
of the channel it measures, as the merge moves that channel. Otherwise they're those of its
channels' source, moved where the merge moves all its channels alike. Where it moves them apart, the
annotation goes with none of the moves, and where they have several sources, it goes by each of
those, unmoved: a span runs from the earliest start they give to the latest end, and a point goes to
the earliest. An annotation on no channel is on every one the merge takes from the input, and a
channel the merge leaves out doesn't count.

Where two source ticks share a tick of the input, a time there goes with the first. A time `d` ticks
past a source tick, and before the next, goes `floor(d × s × R / R_input)` ticks past it, but at
least one, and no further than the next. Here `s` is the input's stretch and `R / R_input` the
merged rate over the input's. A span's end lies at least one tick past the last source tick the span
held.

So a span holds every edge it held of the channels it goes by. An edge just outside can come in
where two source ticks share a merged one, or where the span goes by several sources, each with
floors of its own. A span's other channels, and a channel the merge moves by itself beside others,
can gain or lose edges in it.

Inputs go in the order given, and what each holds in its sidecar's order. Where two inputs give one
name to a generator or analysis, a hand-written annotation or a persistence view, the first keeps it
and the later one is renamed `<stem>-<name>`. `<stem>` is the input's file name without its
extension, with any whitespace, `/`, `\`, `#` or `@` written as `_`. Where that's taken too, it's
`<stem>-2-<name>`, and so on. What names the thing follows: a `ref`, a `span`'s `@<id>`, an anchor,
another analysis's input, `hidden_decoders` and `expected_kinds`. A generator's `source` changes with
its name, so a tool that looks for its own generator's file by name finds only the first input's.

A role that two inputs declare alike is one role. Where they declare it differently, the later one
is renamed `<stem>_<name>`, the stem in the letters a role's name takes, and gives its old name as
its `label` where it had none. What that input's annotations paint with follows. A decoder's items
keep the name the decoder gives, so they take the first input's look, and so does a persistence view
painted with a role that only they have. A declaration that breaks a rule above, or more than 64
roles between the inputs, stops the merge, because the merged sidecar would fail its check.

An annotation whose times move outside the merged recording is left out: a span that ends at or
before its start, or anything that starts at or past its end. A span that reaches over either end is
cut there. The merge counts these.

Each line and table is held to the rules above in its own input, as that recording's readers hold
it, before anything about it changes. One that doesn't read, breaks a rule, starts at or past its
recording's end or gives an id again is left out, and a span that runs past that end is cut there.
So a merge takes the same from a sidecar beside a recording as from one bundled in it. It counts
what it leaves out and names the first few, each with why.

Channel names follow the names the merge gives. A channel the merge leaves out is dropped from
`channels`, and an annotation left with none is left out. A `measure` on a channel left out is
dropped. A generated annotation without `channels`, or with an empty list, meant every channel of its
recording, so it names that input's channels, derived ones included. A hand-written one stays
without.

What reads or names something that isn't carried is left out as well:

- an alias, where what its `ref` names is;
- an analysis, where a channel or analysis it reads is;
- an overlay with fewer than two of its channels left;
- a persistence view, where its anchor, its paint's channel or the annotation its `span` names is, or
  where it has no trace left or its span lies outside the merged recording.

So is what would be false of the merged recording: a persistence view anchored on `#<kind>` where
another input has annotations of that kind, and an `expected` text that another input with analyses
doesn't expect. Of `[view]` only `expected`, `expected_kinds` and `hidden_decoders` are carried, as
the rest says how a view of the input starts. Where the inputs hold more than 64 of a table between
them, the first 64 are carried.

Each carried generator's file keeps its first line as it was, except for `source` and the roles'
names, changed as above, and `recording_id`, which becomes the merged recording's. The hand-written
file names the latest of the versions the inputs' files name.

`tickwave merge --overlay` puts the merged recording's sidecar beside it, not in a bundle, with an
`[[overlay]]` table for each name two or more inputs give an analog or derived channel. Those come
before the inputs' own, which lose each channel that one of those holds.
