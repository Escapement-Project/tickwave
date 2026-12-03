# Protocol decoding

tickwave decodes the protocols in a recording, such as SWD, JTAG and cJTAG, and draws what they
carried under the graph. This document describes how that works: the parts, how data moves between
them, and the rules a decoder keeps. It is for someone writing a decoder, or a program that runs
them. The API itself is documented in the crates: `crates/decode` holds the contract and the host,
and `crates/decoders` the reference decoders.

## The parts

A decoder turns input into items: a transfer, a scan, a register access. Each item has a start and
an end in time, fields with values, and links to other items. A decoder declares what it emits up
front, in its definition: its name and versions, its inputs, its settings, and the schema of its
items.

An analysis is a decoder bound to its input with its settings, in a host. The host runs every
analysis, checks everything each one emits, and keeps what the views ask for. An analysis reads one
of two kinds of input:

- A wire analysis reads channels of a recording, bound to the decoder's ports. SWD reads SWCLK and
  SWDIO.
- A stacked analysis reads the items another analysis emits. ADIv5 reads SWD's transfers, and MEM-AP
  reads ADIv5's accesses.

A wire analysis and everything stacked on it make a chain. Each analysis's output goes into its
store, which the views read.

```mermaid
flowchart LR
    rec[("Recording")] --> source["Wire source"] -- "observations" --> host
    subgraph host ["Host"]
        direction TB
        swd["SWD<br/>wire analysis"] -- "items" --> adi["ADIv5<br/>stacked analysis"] -- "items" --> mem["MEM-AP<br/>stacked analysis"]
    end
    host -. "items" .-> views["Tracks and<br/>side panel"]
```

The wire source reads the recording through the view core's exact cursors. They keep each edge's own
tick and its place among the channel's edges, and merge several channels by exact time. So a decoder
sees edges in the order the instrument recorded them, even where two of them land on the same tick
of the time axis.

## A turn

The host runs a decoder a turn at a time. A decoder never reads a file and never blocks. It asks for
input, and the host answers between turns. So the same decoder runs on a worker thread, on the UI
thread, or later in a browser, and the host can schedule, cancel and checkpoint it without its help.

In a turn, a decoder:

- takes the input that is ready: the reply to its request for a window of observations, or the
  deliveries from the analysis it is stacked on;
- emits operations on its items: open one, set a field, extend a sequence, link it to another item,
  close it;
- moves its start frontier, a promise that nothing it emits from then on starts earlier;
- declares input it lost, where the recording has a gap;
- asks for its next window, if it reads the wire;
- returns whether it waits for input, has more to do with what it holds, or has finished.

```mermaid
sequenceDiagram
    participant S as Wire source
    participant H as Host
    participant D as Decoder
    participant U as Analyses stacked on it
    D->>H: asks for the window from..upto (in a turn)
    H->>S: reads it (between turns)
    S-->>H: the observations (edges, levels known and not)
    H->>D: turn: the reply is ready
    D-->>H: operations, frontier, losses, the next request
    H->>H: checks every operation against the schema and the items' lifecycle
    alt every rule holds
        H->>H: admits the turn's output whole, into the store
        H->>U: delivers it in place, with the frontier and any loss
    else a rule is broken
        H->>H: refuses the turn whole, and runs that analysis no more
    end
```

Each step, the host completes the reads waiting for it, then runs one turn. It prefers analyses
further down a chain, so their input drains before the analyses feeding them produce more. An
analysis whose stacked analyses hold too much undelivered input waits until they catch up.

## What the host checks

A decoder may be loaded at run time, so the host treats every decoder as untrusted input, as a
reader treats a file. Every rule a decoder can break comes back as a refusal, never a panic.

When an analysis is added, the host checks its definition: the schema's names and bounds, its inputs
and settings, each kind's measure, and the contract version it targets. A binding to the wire that
leaves a measured port without a channel is refused. Each turn, it checks every operation:

- each field, sequence and link is one the schema declares, and each value fits its type;
- an item opens once, before anything touches it; each field is set once, a sequence's elements come
  in order, and everything an item holds lies within its time;
- nothing starts before the start frontier, and the frontier never moves back or past the input
  taken;
- a loss the decoder received is declared again, in the same place;
- the turn makes at most one request, and finishes with nothing still open;
- nothing passes the host's bounds: items open at once, operations in a batch, closed ids held.

A turn's output is admitted whole or refused whole. A refused turn leaves nothing in the store and
delivers nothing downstream.

## Items

An item's id is the tick it is anchored at, its kind, and a number telling apart items of one kind
with the same anchor. It carries no order of execution. So decoding a recording again gives every
item the same id, and an id names the same item in a citation, in a view, and in a rerun.

A field can be spanned: it covers part of its item's time, as a transfer's acknowledge and data do.
A spanned field may name the role that drives the line through it. A sequence holds the elements an
item is made of, such as the bits of a scan, each with the observation it came from. A part that a
citation names, such as an SWD transfer's request, is an item of its own kind, inside its parent.

A kind names the row of its analysis's track that its items draw in, and how many of them may
overlap there, each in a lane of its own. An item takes the first lane of its row that holds no item
it overlaps, and keeps that lane while it stays in the window: as the view moves, only the items new
to the window take a lane, around those that stay. Where the window's answer turns from provisional
to exact, or back, its items are laid afresh, as the track redraws them pale or solid. A track
stacks its rows in order, and a part's kind goes in a row under its parent's.

A decoder says what it cannot know. A field whose value depends on input the decoder has not seen is
unknown, with a reason from the schema, such as SELECT not having been written yet. An item cut
short closes incomplete, with a cause, such as a gap in the recording.

A link may name an item still open. Each SWD WAIT names the run of WAITs it is in, which the
transfer that ends the run closes.

A kind lists its labels fullest first, and a view heads an item with the first that applies to it.
A label writes text and the item's fields, each in its field's notation: hex, decimal, binary, or a
count with its thousands marked, as 33,690. A label may also name a field of the item one of its
links points to, in the same analysis. An SWD transfer's label gives its group's count that way:
"one of 900 whose data periods are mostly 27 ns". Such a label applies once the item it reads
has closed, so the transfer is headed without the count until its group closes.

## Settings

A decoder's settings are each a flag, a whole number in a range, a choice of names, a list of whole
numbers, a time, or a decimal. A recipe gives a time with its unit, as "20 ms", "5 us" or "50 ns".
Binding it converts it to the nearest whole number of the analysis's ticks, which is what the
decoder reads. The wire source says how long a tick is, and a stacked analysis takes its chain's.
Where the source does not say, a time of zero binds and any other is refused.

A decimal (`SettingDecl::decimal`) declares its places, at most 18, and its range and default in
units of its last place: the clock's `share` has 2 places, 0 to 10,000 hundredths, 200 by default.
A recipe gives it as a whole number or a number with no more places than it takes, `share = 2` or
`share = 0.5`, and the decoder reads the whole number of units (`Bound::decimal`): 200 or 50. It
holds no float, so a decoder compares it exactly, in integers. More places than it takes is refused,
saying how many it takes.

## Measures

A kind may declare a measure on one of its definition's wire ports: the rate or the period of the
clock there, or the time from the first edge to the last. The decoder computes no figure. Whatever
reads the recording takes the measure over each item's span, on the channel bound to that port, as
an inset takes an annotation's `measure` ([ANNOTATIONS.md, "Measures"](ANNOTATIONS.md#measures)).
The same fences leave out a stretched period, and the figure keeps to the digits the recording
supports. So an item and an annotation over the same span read the same figure.

A kind of a stacked analysis measures a port of the wire analysis at its chain's root: SWD's
sessions measure SWCLK. Binding it is refused where that analysis has no such port, or leaves it
without a channel.

Measures are part of version 1.1 of the contract, as are time and decimal settings, counts with
their thousands marked, and labels that name a linked item's field. A decoder that declares any of
them targets 1.1, and a host of 1.0 refuses it when it is added.

## Stacking

A stacked analysis declares which definitions it accepts as its upstream, which of their kinds it
reads, and how:

- **Pieces**: every operation on those items, as the upstream's batch commits. ADIv5 reads SWD's
  transfers this way, field by field.
- **Completed**: each item once it closes, with its fields and links. MEM-AP reads ADIv5's accesses
  this way.

The host delivers each in order with the rest of the upstream's output: its start frontier as it
moves, its losses at their place among its items, and its end. A stacked decoder declares each loss
it receives again, so a gap shows on every track of the chain.

## Stores, keeping and tallies

A store holds the items still open, and whole items only where they meet a span a view asked to
keep. So the forward pass over a long recording holds a few items at any moment, however many it
decodes. A store can also tally each item as it closes, so a view zoomed out can count items without
keeping them. Or it can hand each item over whole as it closes, so a program reads every item of a
long recording without the store keeping any.

A store logs which items each change touched. A view that keeps its own reading of a store, such as
the side panel's list, takes in only what changed.

## Checkpoints and windows

The forward pass decodes each chain from the recording's start to its end. As it goes, the host
keeps checkpoints of the chain: each decoder's state, each store's open items, and what waits to be
delivered. Checkpoints are taken between turns, spaced by time or by observations, within a byte
budget. A decoder that cannot copy its state is replayed from the start instead.

A view that needs the items of a window asks the host to derive it. The host starts a window chain
beside the forward pass, from the latest checkpoint before the window, and runs it until nothing
more will start in the window. Its stores keep the window's items, and the view reads them: each
analysis once its own run will start nothing more in the window, before the analyses stacked on it
have, so the wire's items draw first. Until then an analysis draws what it drew before, so the
tracks fill in and nothing goes blank while a window settles. A window the forward pass has not
reached yet starts at its own start instead, without context. Its items are provisional: they say
what they cannot know, and the view marks them. Once the pass is past the window, or has finished
short of its end, as it does for a window reaching past the recording's end, deriving it again gives
the exact items.

Both views draw what a provisional window gives, its items and its paint on the wire, at an
opacity of 0.35 and dashed 3 on, 2 off, in CSS pixels or egui points; an alias's note while
it is pending takes the same look. `testdata/present/provisional.json` holds the two figures, and a
test on each side holds its view to them. The paint is provisional by the analysis that paints it,
so one analysis's window decoded ahead of its pass draws pale while another's draws as it is.

```mermaid
%%{init: {"gantt": {"leftPadding": 190, "fontSize": 13, "sectionFontSize": 13}}}%%
gantt
    title One chain along the recording's time
    dateFormat YYYY-MM-DD
    axisFormat  
    todayMarker off
    section Forward pass
    Decoded so far                         : pass, 2000-01-01, 60d
    Not decoded yet                        : done, rest, after pass, 40d
    section Checkpoints
    Checkpoint                             : milestone, c1, 2000-01-16, 0d
    Checkpoint                             : milestone, c2, 2000-01-31, 0d
    Checkpoint                             : milestone, c3, 2000-02-15, 0d
    section A window behind the pass
    Replayed from the checkpoint before it : done, replay, 2000-01-31, 8d
    The window's items, exact              : wa, after replay, 10d
    section A window ahead of it
    The window's items, provisional        : done, wb, 2000-03-16, 10d
```

A checkpoint restores only onto the chain it was taken of: the same decoders, at the same versions
and settings, reading the same input. Changing an analysis's settings (`rebind`) decodes its whole
chain again from the start, since a stacked analysis takes its upstream's output only as it comes.

A recording can carry checkpoints of its own, in its decode record ([FORMAT.md, "Decode
record"](FORMAT.md#decode-record)), with the summaries and a density overview of each row: how many
of its items start where, which a track draws in that row zoomed out as it would draw a forward
pass's tally. `tickwave decode --record` takes them in a forward pass before the recording is
published. A host restores a chain from one of them as from a checkpoint of its own, where the
record's recipe and versions are the ones it runs, so a view derives any window exactly at once,
with no forward pass. Each one is taken between steps, where everything stacked on the wire analysis
has taken what was delivered to it. It holds the items open there without their elements, as a
forward pass that keeps no items holds them.

## Summaries

A kind may be a summary kind: its items are what the whole forward pass gives, they are few, and a
view wants them before it decodes any window. SWD sessions' `session` and `group` are summary kinds,
and so are a clock's `session` and `clock`. A recording's decode record holds every item of every
summary kind, whole: its fields and links, without elements. A label that reads a summary item
through a link, as a transfer's reads its group's count, then reads it at once in any window, rather
than once the group has closed there.

A decoder keeps its summary kinds' items few: one a session or a group, never one a transfer. A
count that a session holds, such as how many WAITs it saw, is one of its fields. So an error item
reads its count from its session, and the error items stay out of the summaries. A decode record
holds at most 2^20 summary items, fields and links in all (FORMAT.md, "The head"): `tickwave decode
--record` refuses a recording whose pass closes more, and a view decodes it without a record.

## Versions and state as data

A definition gives three versions of the decoder, besides the contract version it targets:

- **Major**: what its kinds and fields mean. A recipe names it, and a citation keeps its meaning
  within it.
- **Output**: within a major, raised each time the items it emits for some input change, or its
  schema's kinds, fields, sequences, links, roles, reasons, needs or causes do. A label's wording, a
  row's name, a setting's label or a sentence about it, or a port's saying that drivers share it
  changes no output.
- **State**: raised each time the bytes it writes for its state change, for some input, or what it
  makes of them. 0 where it writes no state.

A recording's decode record is keyed to them. A reader uses the record's summaries where its own
decoders have the output versions the record states, and its checkpoints where they have its state
versions too.
So a tickwave release that changes no decoder's output or state, nor the host's part of a
checkpoint, leaves a decoded recording as it is, byte for byte. One that changes any of them raises
a version, and `tickwave decode --check` then reports each recording to decode again. tickwave's
gate holds each reference decoder's items on its test recordings, and its state at their
checkpoints, to what the repository stores, so either changing without its version fails the gate.

A decoder whose state version is not 0 writes its state as bytes, between turns. Its restorer is
given beside its factory, and makes a decoder from those bytes and the binding it is restored with.
A registry's entry holds it, made for a window size as the factory is. So a checkpoint can be kept
in a file and restored by another program, as a decode record's are. Its state keeps these rules:

- The bytes hold what the decoder's input so far left it, and not what it was bound with. Its
  settings come from the binding that restores it, and the window size from the restorer's.
- A state has one spelling. Writing a state, making a decoder from the bytes and writing that
  decoder's state gives the same bytes. A map goes in key order, never in a hash map's, and nothing
  depends on an address, a buffer's capacity or the time.
- A decoder made from the bytes emits from then on what the one that wrote them would have
  emitted, for the same input.
- Its first turn comes with no reply and no delivery, whatever it was waiting for: one that had
  asked for a window asks again. A checkpoint the host keeps in memory restores the same way.
- The bytes are untrusted, as a file is. Bytes that make no state come back as an error, never a
  panic, and nothing is allocated past what the bytes can hold.

A decoder that writes no state still copies it for the host's checkpoints in memory (`save`), and
its chain has no checkpoints in a decode record.

The output and state versions, a state written as bytes, and summary kinds are part of version 1.1
of the contract, with measures and the rest of what "Measures" names. A decoder that targets 1.0
has an output and a state version of 0, writes no state and marks no summary kind.

## In the native renderer

`crates/egui`'s `Decode` runs a chain's forward pass on a worker thread. The pass keeps no items. It
tallies them, each in its kind's row, and a track draws that tally zoomed out, each row where its
own items start and the parts row where they start together, as a crowded channel draws its edges.
The items with no parent, every row's together, decide where a track is crowded and draws so: a part
lies within its item, so counting parts there would turn a decoder that emits them to density
sooner. Zoomed in, the decode derives the window on screen and a width either side, and the tracks
and the side panel read the window chain's items. A window draws counts or items the same however
the reader got there: zoomed out to from a narrower window, whose chain covers it, it draws the
counts where opened afresh it would. A label that names a linked item's field reads it from the same
store, once it has closed there. The UI locks the host briefly each frame, waiting at most for the
decoder step under way.

A chain whose analyses decode summary kinds alone, as a clock does, derives no window and keeps no
checkpoints: a summary can span the whole recording, so a window would wait for it to close. Its
lane draws the record's summaries, or without them the items its pass hands over as they close,
and is hatched as not decoded yet past where the pass has reached. The pass of any analysis with a
summary kind hands those items over, in a chain of other kinds too, and its track draws them at
every zoom: where the track draws counts, its rows of summary kinds draw the record's summaries, or
those the pass handed over, wherever few enough meet the window to draw 3 points apart. A row of
more draws its counts with the rest. Where a window holds a summary item open across its end, the
view shows the closed one the pass has handed over, once it has, as it shows the record's.

Where the recording holds a decode record current for the recipe, the decode reads its head at
open and draws from it at once: each row's density overview zoomed out, and its summaries
wherever no window is derived. It builds each overview from the record's decoded bytes as it reads
them, an analysis at a time, holds none of their buckets in lists, and lets the bytes go once every
overview is built. A chain the record gives whole runs no forward pass. Its windows
are derived from the record's checkpoints, fetching the frame that holds the latest before each,
and are never provisional. The overview says how many items start where but not how long any is,
so a window with few enough items to draw apart is derived, for its items to say whether they
are. Where a window holds a summary item open across its end, the view shows the record's closed
one. A chain the record doesn't give whole decodes as without it, and so does a chain whose
checkpoint breaks as a window fetches it. A reader's change reads the record again for the analyses
as changed: a chain changed runs its pass from the start, and changed back takes the record again.
An analysis's decoder dialog says what it takes from the record, and why not where it doesn't.

The sidecar's aliases of decoded items ([ANNOTATIONS.md, "Decoded
items"](ANNOTATIONS.md#decoded-items)) are markers, read from the sidecar bundled in the recording
or one the host opens it with. Each resolves as `annotations check --decode` resolves it. A summary
comes from the record. Any other item is derived in a window from the record's latest checkpoint
before its anchor, and again in one twice as long while the item is open at the window's end. Where
the chain drawn for the view's window derives from the record's checkpoints and holds the item
whole, the item comes from there, at once. A chain the record doesn't give takes the item from its
pass, which keeps each item at a cited anchor whole. A marker is current where its item comes from
the record, or from a pass under the view's settings that has passed it. It is pending until then,
drawn pale and dashed as a provisional window is, and missing where that result holds no item at the
citation, dashed in the attention ink. The decoder dialog of the analysis cited says which, and why.
Settings changed back to the record's make the chain's markers current from the record again, with
no pass. A marker keeps its label, and the label its row, in every state.

## In the browser

`crates/decode-wasm` is the same decoding compiled to WASM, `tickwave-decode.wasm`, run by a worker
of its own, `tickwave-decode-worker.js`. Its sessions hold a recording's analyses as the native
renderer's `Decode` does, through `crates/present`: the decode record, the window chains, the cited
items and a reader's changes. A session takes the sidecar's `[[decode]]` tables and aliases
as the viewer reads them. Each answer is what a page draws as it is. For a window, that is how many
of each row's items start in each column where they would crowd, else each item on its lane, with
its labels fullest first, its parts, and who drives the wire. For the side panel, it is the selected
item in full, the List's rows and the Text's lines. The page fits text to its widths and paints; it
decodes nothing itself.

The worker reads a recording by byte range. Opening takes two rounds of requests: the magic and
the file's last 32 KiB together, then the decode record's head where those 32 KiB don't hold it,
with the block index pages of the channels the tables read, up to 64 KiB of them, where those
aren't held either. A window's plan reads those pages first, so they take no round of its own.
Where the page's viewer has opened the recording, the page hands the worker the viewer's read of
the file's end, and the first round fetches only the magic, or nothing where it is the whole file.
Binding reads none of the channels' blocks where the record gives a chain whole. Before a window
derives, the session lists the bytes the derive will read: the record's frame holding the
checkpoint it starts from, and its chain's blocks from there to two host windows past the span it
derives. Before the record's first checkpoint, the blocks start at the chain's start. The worker
fetches those it doesn't hold, in parallel, ranges that touch as one request, and the derive
reads from them. The aliases' derives from the record's checkpoints are listed the same way once
the session binds, and fetched before its first step starts them. A read nothing fetched goes out
as a synchronous range request, or a local file's synchronous read: a forward pass's, or an
alias's derive the session didn't list, after a change or again over a longer span for an item
still open past the first. Each request has a timeout, 20 s unless
the page sets another. A read that fails or times out comes back to the page as an error, and is
made again at the page's next request. A server that answers a range with the whole file has it
kept, and every read is served from it.

The worker keeps what it fetched up to a bound, 64 MiB unless the page sets another, letting the
least recently read go first. It keeps the decode record's bytes, the head and the frames read
from it, whatever the bound.

`<tickwave-view>` draws a track for each analysis from those answers, as the native renderer's
tracks draw them: the worker lays each item on its lane, writes its labels fullest first and its
parts, and says who drives the wire, through the same functions in `crates/present` the native
renderer calls (`Lanes` and `Kept`, `driver_paint`, `selected`). A session keeps the lanes of each
analysis's last answer the view drew for its next. A window asked only to find a cited item, which
the view won't draw, is laid without them and leaves them as they were. The view asks for the window
it is going to, counted in a column a CSS pixel, as soon as it goes there, though another is still
out: the worker drops the one it supersedes (below), so a run of pans decodes where the view went,
not each window it passed. Until an answer comes, the tracks draw the last one where it lies on the
time axis.

The view's side panel asks the worker for the selected item in full, a page of an analysis's List
or lines of its Text, and the item a citation names, each with its span on the axis. The words are
present's: the item's, the rows', and the line the List or the Text shows in place of rows, how far
the List's span has decoded or why there are none. So is the view's line on the decode record, which
says why the record doesn't give an analysis whole and how far the passes have come (`record_line`),
and each analysis's `from` in `decoders` (`origin`).

The host runs in slices of a few milliseconds, and between them the worker takes its messages. A
newer window stops one still fetching or deriving, and an abort stops a request. While a pass
runs, the worker sends how far it has reached, each alias that changed, in the slice that changed
it, and the window last answered again where what it draws has changed. The session says which
aliases changed since it last said (`aliases_changed`), so the worker builds and sends only those.
What it sends before the page has its answer to the bind, the page takes in once it has. A change of
settings asks for the window last answered again, so its answer is the window as the change leaves
it. A window the session skipped, as it skips one a pass behind it hasn't counted yet, the page asks
for once more when the pass has gone past it. egui's view asks for its window every frame, so it
needs neither.

The sidecar's aliases of decoded items resolve in the session as in the native renderer, through
the same `Running` (`aliased`, `alias_state`). The view draws each as an annotation in its lane,
at its place in the sidecar's order: its note and label at its anchor whatever its state, and
while it is current, the item's annotation with a bracket over the item. Pending, the note is pale
and dashed; missing, dashed in the attention ink, as egui draws its markers. Two things differ from
egui. An alias is a note in the annotation lane, not a marker across the plot. And a current one is
drawn in the lane's secondary ink, as the lane's other notes are, where egui draws a current marker
in ink.

An inset of an alias binds a session of its own, with the sidecar's tables, so a view's changed
settings never reach it. It builds each of the record's density overviews as its rows' finest levels
alone, without the coarser levels above them: those draw a recording zoomed out, and an inset shows
one item's span. Its first frame waits for the session to bind and for the item: from the record or
the pass while the alias is current, or from a window derived ahead of the pass while it is pending,
which draws pale and dashed as provisional windows do. It then waits for the session's answer for
the inset's span. An inset of a decoded item cited directly takes the item's label for its caption
at that first frame. A window derived from the record's checkpoints that finds the item gives the
label as it finds it. Otherwise the first frame also waits for the pass to reach the item, 500 ms at
most, and takes the citation for its caption where the pass hasn't. The track takes only the rows
that answer holds an item in, each as many lanes high as its items take, or a crowded row's every
lane, and keeps that layout for as long as the inset shows the alias. A span the session skipped,
too far from a checkpoint to derive, keeps every row.

The sessions of one recording share the bytes the worker fetched for it, and the blocks and index
pages decoded from them, up to 64 MiB: a page with a view, a reference and an inset of one
recording reads its footer and decode record once, and decodes a block once. A range one session
is fetching, another waits for rather than fetching it again. The first session's timeout and
bound hold for the others, and the last of them to close lets the bytes and the blocks go.

A view's `recipe` is its tables as TOML, written by the session (`recipe_text`). Setting it takes
what the tables give (`Running::recipe_changes`). It checks every table first: it binds the whole
recipe in a host of its own (`Running::check`), through the same registry, over the same recording,
so each decoder and its version, each port's channel, the analysis each reads and the kinds it reads
of it, and every setting are checked as binding checks them, and the decode as it runs is left as it
is. That binding reads nothing the decode doesn't hold. A table refused leaves the decode as it was,
the session's words saying why. Then the settings that differ and the analyses added are made one at
a time, as the decoder dialog makes them, each after the one it reads, and the other chains go on as
they were. Tables only in another order are moves (`Change::Move`): each analysis is moved among its
siblings, those reading the same analysis or the wire analyses among themselves, with everything
stacked on it, its table and theirs together. A move decodes nothing again and binds nothing afresh,
the passes going on, and the record, which matches analyses by id, is taken whatever order the
tables come in. A recipe that leaves an analysis out, or gives an id another decoder, version or
inputs, is bound afresh, as a removal binds what is left: every chain's pass starts again, or the
record gives it, and an alias of an analysis replaced resolves against the new one or goes missing.
The decoder dialog's add is checked the same way, so a preset refused at its second analysis adds
nothing of its first. An analysis the dialog adds that one bound stands for already, the same
decoder and version on the same inputs whatever its settings, isn't added again
(`decoding::tab_added`): the rest of what is added reads the one bound, and an add that leaves
nothing is refused, saying what is there. What it adds takes ids no analysis bound has and no
generator of the sidecar has, which the sidecar's tables may not take (`Recipe::fresh`): `swd-2`
where `swd` is taken. A session takes the generators' names with the aliases, from the sidecar the
page read; `Running::bind`, which a native host calls, reads the recording's. A recipe adds every
table it gives, under the ids it gives: one that takes a generator's name is refused, as the
sidecar's check refuses it, whether it would add its tables or bind afresh.

After a change the window on screen decodes at once, ahead of the pass. The pass has counted
nothing yet, so the lane's estimate (the overview the record gave, or what the pass before counted)
says how many items the window holds; a bucket of it the window cuts counts its share, so a window
inside one bucket isn't judged crowded for that bucket's whole count. The record's overview counts
the same way wherever the analysis takes the overview but not the checkpoints, as once a decoder
added joins the chain the record holds: a record of a sparse capture can hold all its items in
one bucket.

A reader's value for a setting, from the dialog or typed, is held to its type in present
(`settings::value`): a whole number in decimal, or in hex or binary with `0x` or `0b`, in its range;
a decimal with at most its places, in its range; a list's rows so, at most as many as it takes; a
choice's name; a time with its unit; a flag. Junk is refused, and nothing changes. The refusal names
the setting as its form does, by its label where it has one, and says what it takes: "Turnaround
cycles: A whole number from 1 to 4." Each setting's answer carries its value as the dialog shows it,
in its notation, and that sentence.

A "use the recording's settings" control keeps the reader's recipe while it shows the recording's. A
reference's line has one for the analyses its alias's item is decoded from (`use_recording`). The
view's toolbar ⋯ menu has one for every analysis (`use_recording_all`), which binds the sidecar's
tables again whole, in their order: an order alone the reader changed goes back as moves, decoding
nothing again. The two keep one recipe, and either's "use my settings" puts it back. Any other
change lets it go, so that button undoes only its own control's change. The session tells the view
whether the reader's analyses differ from the tables' (`differs`): one added, left out or bound
otherwise, the tables in another order, or a setting that decodes otherwise, so one set back to its
default, written out or not, doesn't count.

The view's decoder dialog shows what the session's `analyses` answer gives: each analysis with its
settings, their values in their notation and the bounds a whole number's value is set as wide as,
and what can be added (`add`): each wire decoder and each preset's tables on the recording's
channels, as its form starts, and each decoder that reads an analysis here, a preset and a decoder
on an analysis only while not all of it is there already (`Running::fits`). The analyses' `order` is
the one their tracks show them in: each right under the one it reads, those on one analysis in their
tables' order (`Running::stack_order`), which an analysis added joins last and a move changes. Its
words for a decoder are the session's; the dialog's own are its controls'. A change goes to the
session as `change`, and a refusal comes back in `refused`, which the dialog shows on a line of its
own. A change of settings to those an analysis is bound with is no change: nothing decodes again,
and the reader's analyses that using the recording's settings kept stay. A change of an analysis the
session doesn't hold is an error rather than a refusal. A track's name in the view opens its
analysis's dialog; its grip and its ⋯ move it among its siblings (`{"move": ...}`) and remove it. On
the Open page, a change from the dialog or a track's name reaches the sidecar's text: the editor
puts the view's `recipe` in place of the file's `[[decode]]` tables, keeping the text of each table
that doesn't change, and how each field that doesn't change is written (`format::edit`,
`Op::Decode`), in the recipe's order, so a move reaches it too. A view handed that text keeps its
decode, as its tables are the decode's own as the reader has them.

A reference's line asks the view's session where the cited alias stands, and whether
the cited analysis, or one it reads down to the wire (`Running::decoded_from`), takes other
settings than the bound tables give. An analysis stacked on the cited one doesn't count: it
changes nothing of the item. The line's control puts those analyses back on the bound tables'
settings and keeps the reader's, then puts those back (`use_recording`). The session's answer for
each alias carries the place of the analysis it cites, which an inset draws the track of.

## From the command line

`tickwave decode REC --recipe FILE` runs a recipe's analyses over a recording, from its start, and
counts the items of each kind. `--sidecar FILE` takes the `[[decode]]` tables of a sidecar's
hand-written file instead, checked first, and with neither it takes those of the sidecar bundled in
the recording. `--kinds` names the kinds to count, each as `<kind>` or
`<analysis>/<kind>`, and only the analyses they need run. `--from` and `--to` keep the items that
meet that span of the recording's axis, and the pass stops once every item that starts before
`--to` has closed. Its stores keep no items: each is handed over as it closes, so a pass over a long
recording holds little.

With `--json` it writes one JSON object a line for each item, in the order the items close. Where a
label it writes names a field of an item it links to, as a transfer's names its group's count, the
recording is decoded twice. The first pass writes nothing and keeps only the closed items of the
kinds such labels read. The second writes each line with its label read through them.

| Key | What |
| --- | --- |
| `citation` | `<analysis>/<kind>/<anchor>`, with `.<discriminator>` where there is one, as a citation names the item |
| `analysis`, `kind` | the analysis's id in the recipe, and the kind's name |
| `start`, `end` | the item's span, in the recording's axis ticks |
| `incomplete` | why it closed incomplete, the schema's cause; null when it closed complete |
| `parent` | its parent's citation, or null |
| `label` | what a view heads it with: the first of its kind's labels, in the order the schema lists them (fullest first), that names only fields the item and the closed items it links to hold and know, and is not empty; else the kind's name |
| `fields` | each field it holds, by name: `value` as a label writes it (a bool as itself, null for a part with no value or one not known), `unknown` and `needs` for one not known, `start` and `end` for a spanned one |
| `links` | each link, its `role` and the citation it points `to` |
| `paint` | who drives the line: each stretch a field's driver gives, as `role`, `start` and `end`, adjacent stretches of one role joined |
| `measure` | its kind's measure, or null: the `channel` it reads, `what` (rate, period or duration), the `value` and `note` an inset shows, and `text`, the inset's line, empty where the span says nothing. A value's number and unit are joined by a no-break space, as the inset sets them |

The anchor in a citation is on the analysis's timeline, its source's ticks moved by the channel's
offset. That is the axis tick where the recording has one source starting at the axis's tick 0.

`--record` decodes the whole recording and writes its decode record into it, as [FORMAT.md's "Decode
record"](FORMAT.md#decode-record) says, in place or into a copy with `-o`. Where the record it holds
gives the same result, the file is left as it is, byte for byte. `--check` writes nothing: it exits
with status 0 where the record is current for the tables and this version's decoders, and every
checkpoint in it restores. It exits with 3 where the record is missing, ignored or stale, its stamps
differing from what the tables bind, naming the analysis. It exits with 4 where the stamps match and
a part of the record doesn't read: a summary or a density count its schema refuses, or a checkpoint
that doesn't restore. The record's own check passed, so only a fault in tickwave writes one like
that. With `--full` it also decodes the recording again and exits with 4 where the results differ.
Any other problem exits with 1. These take no `--kinds`, `--from`, `--to` or `--json`. `annotations
check --full` compares each cited item from the record with a pass's in the same way
([ANNOTATIONS.md, "Checks"](ANNOTATIONS.md#checks)).

## Writing a decoder

A decoder implements `Decoder` and comes with a `Definition` and a factory that makes it from the
settings it was bound with. The reference decoders in `crates/decoders` are worked examples; SWD's
is the shortest. A decoder should:

- declare everything it emits in its schema, with a sentence for each port, setting and input;
- ask for windows of the size its factory is given, and take the reply it asked for before it waits
  for input again;
- keep its start frontier moving, so the items before it settle and views can draw them as final;
- say what it cannot know, with the schema's reasons, rather than guess;
- declare a measure on a kind whose figure a reader wants, rather than compute it;
- give the same items whatever size its windows are, which the reference decoders' tests check;
- copy its state for checkpoints (`save`), and say about how many bytes it holds (`heap_bytes`), so
  the host can seek without replaying from the start;
- write its state as bytes, and raise its output and state versions when either changes, so a
  recording's decode record can carry its checkpoints;
- mark as summary kinds those whose items the whole pass gives, few, that a view wants at once.

The reference decoders' expected output holds them to their versions.
`crates/decoders/tests/expected/` holds a file for each decoder, named by its major, output version
and state version. Each file holds what the decoder gives on the committed fixtures: every item in a
canonical rendering (by name, with its raw values, spans, drivers, elements and links), kept as
counts by kind, a SHA-256 of the whole and a short hash of each item, and the state it writes at the
decode record's checkpoints. The test `tests/expected.rs` fails where the output or the state
differs at the same versions, naming the first differing item or checkpoint. It fails where a
decoder's versions differ from its file's, and where a fixture's content id differs from the one the
file names.

After raising a version, write the file again:

```sh
TICKWAVE_EXPECTED=write cargo test -p escapement-tickwave-decoders --features recipe --test expected
```

That writes each decoder's file and removes its files of other versions. It refuses to write over a
file of the same versions whose content differs, so a change of output can't be written in without
a version raise. `TICKWAVE_EXPECTED=overwrite` writes over it, for a change that isn't one of output
or state: a fixture written again, or a case added. A new decoder needs a case in the test, which
fails for a decoder no case runs. The clock's state isn't held: its kinds are all summary kinds, and
the record takes no checkpoints of a chain whose kinds all are.

The contract is versioned apart from the host. [`crates/decode/README.md`](crates/decode/README.md)
describes the versions and the recipe files that name which decoders to run over a recording.
