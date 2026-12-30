# Protocol decoding

tickwave decodes the protocols in a recording, such as SWD, JTAG, cJTAG, UART, I2C and SPI, and draws
what they carried under the graph. This document is for you if you're writing a decoder, or a
program that runs them. The API itself is documented in the crates: `crates/decode` holds the
contract and the host, and `crates/decoders` the reference decoders.

## The parts

A decoder turns input into items: a transfer, a scan, a register access. Each item has a start and
an end in time, fields with values, and links to other items. A decoder declares up front, in its
definition, its name and versions, its inputs, its settings, and the schema of the items it emits.

An analysis is a decoder bound to its input with its settings, in a host. The host runs every
analysis, checks everything each one emits, and keeps what the views ask for. An analysis reads one
of two kinds of input:

- A wire analysis reads channels of a recording, bound to the decoder's ports. SWD reads SWCLK and
  SWDIO, and a UART reads one line.
- A stacked analysis reads the items another analysis emits. ADIv5 reads SWD's transfers, and MEM-AP
  reads ADIv5's accesses.

A wire analysis and everything stacked on it make a chain. Each analysis's output goes into its
store, and the views read it from there.

```mermaid
flowchart LR
    rec[("Recording")] --> source["Wire source"] -- "edges" --> host
    subgraph host ["Host"]
        direction TB
        swd["SWD<br/>wire analysis"] -- "items" --> adi["ADIv5<br/>stacked analysis"] -- "items" --> mem["MEM-AP<br/>stacked analysis"]
    end
    host -. "items" .-> views["Rows and<br/>shelf"]
```

The wire source reads the recording through the view core's exact cursors. These keep each edge's
own tick and its place among the channel's edges, and merge several channels by exact time. So a
decoder sees edges in the order the instrument recorded them, even where two of them land on the
same tick of the time axis.

## How a decoder runs

A decoder never reads a file and never blocks. The host reads its input, gives it that a little at a
time, and takes what it emits. That's what lets the same decoder run on a worker thread, on the UI
thread or in a browser, and lets the host schedule and checkpoint it without its help.

There are three kinds of decoder, by what each is given:

| Kind | Given | For |
| --- | --- | --- |
| `WireDecoder` | its lines, from which it reads a frame at a time | a protocol whose frames each mean something on their own, such as a UART's bytes |
| `EdgeDecoder` | every edge of its lines, one at a time | a protocol where what an edge means shows only long after it, such as SWD |
| `StackedDecoder` | the items of the analysis it's stacked on, one at a time | a protocol carried in another's items, such as ADIv5 in SWD's transfers |

With each frame, edge or item, the host hands the decoder its state and a place to put items. The
decoder opens items, sets their fields, adds elements to their sequences, links them to others and
closes them. An item can stay open over many frames. What a decoder emits starts no earlier than the
frame, edge or item it comes of, or than what the decoder says it's holding back.

```mermaid
sequenceDiagram
    participant S as Wire source
    participant H as Host
    participant D as Decoder
    participant U as Decoders stacked on it
    H->>S: reads the lines on from where the last step ended
    S-->>H: the lines' edges, and where a line stops or starts being known
    loop each frame, or each edge
        H->>D: the input, and the decoder's state
        D-->>H: items
        H->>H: checks each item against the schema and the items' lifecycle
        alt every rule holds
            H->>H: admits the items into the store
            H->>U: gives them those they read
        else a rule is broken
            H->>H: stops the decoder there, and those stacked on it
        end
    end
```

The host works in steps. A step reads the lines of one chain on, about 256 edges of them, and runs
the chain's decoders until they've taken all they can. A frame that goes on past what was read is
read again from its start once there's more. A stretch in which no line changes takes one step,
however long it is.

A decoder can't tell where one read ended and the next began, and it doesn't need to. A recording
has one answer. The forward pass gives it, and so do a window decoded from a checkpoint and a
recording still being written.

Its input comes in stretches in which every line is known. A stretch begins at the recording's start
or where a gap ends, and the decoder hears of that (`begin`). It ends at a gap or at the recording's
end, and the decoder hears of that too (`cut`). There it closes what it has open and forgets what a
gap makes doubtful. A decoder stacked on it hears of both.

## What the host checks

A decoder may be loaded at run time, so the host treats every decoder as untrusted input, the way a
reader treats a file. Breaking a rule is never a panic.

When an analysis is added, the host checks its definition: the version of the contract it was built
for, the schema's names and bounds, its inputs and settings, and each kind's measure. A binding to
the wire that leaves a measured port without a channel is refused. Then it checks each frame, edge
or item the decoder is given, and each item it gives:

- Each field, sequence and link is one the schema declares, and each value fits its type.
- An item opens once, and each of its fields is set once. All it holds lies within its time, and it
  closes after its parts.
- Nothing starts before the frame, edge or item it comes of, or before what the decoder holds back.
  What it says it holds back never moves back in time.
- A read asks for no level from before its own frame, and waits for nothing once it has ended. It
  waits for no line to change that its decoder doesn't declare.
- No more than 16 frames in a row take no input.
- Nothing passes the host's bounds: items open at once, what one frame gives, and the closed ids and
  the losses the host holds until the decoder can emit nothing before them.

A decoder that breaks a rule is stopped at the frame, edge or item where it did. What it gave before
then stands, and so does what those stacked on it made of that. Neither it nor what's stacked on it
runs any more, and the rest of the chain goes on. `Host::stopped` says why it stopped, and where: the
tick at which the frame or edge that broke the rule begins. For a stacked decoder, that's the frame
or edge that gave it the item. A decoder that's stopped never finishes, so a program that waits for a
pass to end asks `Host::over`, which is true of both.

Both viewers show where a decoder stopped ("Checkpoints and windows"), and `tickwave decode` says so
and fails ("From the command line").

A decoder can also stop itself. Its `bind` may refuse the input as it's bound, as the UART's does at
a rate too fast to read. It then stops where the input begins, with the decoder's own sentence as the
reason, figures and all: "at 3,000,000 baud a bit is 1.33 ticks long, and reading one takes 2, so
capture faster". It stops there too where its `bind` reads a setting as another type than it declares,
or asks for a run of lines that it doesn't declare.

Two things break no rule:

- **A frame of more than 65,536 edges.** The host ends the read there, as a gap would, and says that
  the frame was too dense (`CutBy::TooDense`). The next one begins at that tick, so a decoder loses
  the frame and no more.
- **An item left open where the input ends.** The host closes it there, and `Host::left_open` names
  it. A decoder should close it itself, with what it knows.

## Items

An item's id is the tick it's anchored at, its kind, and a number that tells apart items of one kind
with the same anchor. It carries nothing of the order the decoder ran in. So decoding a recording
again gives every item the same id, and an id names the same item in a citation, in a view and in a
rerun.

A field can be spanned, covering part of its item's time, as a transfer's acknowledge and data do. A
spanned field may name the role that drives the line through it. A sequence holds the elements an
item is made of, such as the bits of a scan, each with the tick it was sampled at. An element is a
bit, a name from a list, or what up to 8 lines held at one clock, which a view writes in hex
(`ElementType::Lines`). On a wider bus each clock is a word, so give each an item. A part that a
citation names, such as an SWD transfer's request, is an item of its own kind, inside its parent. A
sequence may name its elements by their place (`SeqDecl::with_names`), as an SWD request's eight
bits are `start`, `APnDP` and so on, so a view can say what each one is. Bits without a name are
numbered from 0, by their places in the word they make. Where the highest comes first, as in I2C,
name them `7` to `0`: a word that reads the same both ways doesn't say which end came first.

A view reads an item by its own spanned fields and by those of its parts that lie apart from them. A
part that holds neither is read by its parent's sequence of its own name, as an SWD request is by its
bits. Where another item says more, the kind names that one's kind (`KindDecl::with_read_as`): its
parent, or else the item at its anchor. So a FAULT reads as its transfer, a cJTAG frame as its
packet, and a UART's framing error as its byte. Overlap in time wouldn't find them: a frame runs from
rise to rise and its packet from fall to fall, so the next packet begins inside it.

A kind names the row of its analysis's track that its items draw in, and how many of them may
overlap there, each in a lane of its own. An item takes the first lane of its row that holds no item
it overlaps, and keeps that lane while it stays in the window. So as the view moves, only the items
new to the window take a lane, fitting around those that stay. Where the window's answer turns from
provisional to exact, or back, its items are laid out afresh, as the track redraws them pale or
solid. A track stacks its rows in order, and a part's kind goes in a row under its parent's.

Where a view has room for one row of an analysis, it shows the one its schema says stands for it
(`Schema::with_lead`), else the first: a UART's bytes rather than its rate, and cJTAG's frames.

Under a wire analysis's rows, its track draws the spanned fields and sequences of its items in a bits
row. A schema whose items lie on several lines at once names a bits row for each line and the rows
it draws for, so that one line's bits don't cover another's.

A decoder says what it can't know. A field whose value depends on input the decoder hasn't seen is
unknown, with a reason from the schema, such as SELECT not having been written yet. An incomplete
item names the cause. Whether the recording shows its end is a separate question. A TAP
state can have all its fields and no recorded transition out. A write can end a pending
read before it gets its data.

A link may name an item that's still open. Each SWD WAIT names the run of WAITs it's in, for
example, and the transfer that ends the run closes it.

A kind lists its labels fullest first, and a view heads an item with the first one that applies to
it. A label writes text and the item's fields, each in its field's notation: hex (with its `0x`),
decimal, binary, or a count with its thousands marked, as in 33,690. A label may also name a field
of the item that one of its links points to, in the same analysis. That's how an SWD transfer's
label gives its group's count: "one of 900 whose data periods are mostly 27 ns". Such a label
applies once the item it reads has closed, so the transfer is headed without the count until its
group closes.

## A bus of several widths

Some buses come in several widths: SPI on 2, 4 or 8 data lines, SD on 1 or 4, a display's on 8 or 16.
A decoder declares such lines as a run, with the counts it takes (`Definition::with_lines`):

```rust
.with_lines(LinesDecl::new("data", [2, 4, 8], [
    PortDecl::new("MOSI").also("IO0").optional(),
    PortDecl::new("MISO").also("IO1").optional(),
    PortDecl::new("IO2"),
    // … IO7
]))
.with_lines(LinesDecl::numbered("DAT", [0, 1, 4])) // DAT0 to DAT3
```

Each is a port, and a recipe gives each a channel by its name. A port's second name
(`PortDecl::also`) fills it from a channel of that name in a form, where none has its first, and a
recipe never holds it. The count is the least that takes in every line given, and no setting says
it. A count above the least needs all its lines. The least needs those not declared optional, and at
least one, unless 0 is a count too. The host refuses any other binding, and says what it lacks:
"data takes 2, 4 or 8 lines: for 4, IO3 needs a channel".

A form shows the ports of the count its reader chose. `LinesDecl::covering` gives the one to start on
from the channels a recording has, and `LinesDecl::check` says what a count still lacks, in the host's
words. `PortDecl::called` is a port's two names together, "MOSI, IO0".

`Bound::lines` gives the decoder its lines as a `LineSet`, and `Edge::all_before` reads them as one
number, the first line in the lowest bit. `LineSet::first` narrows them, for a word that comes on one
line of four. The count is how many lines are bound. How many of them a word uses is the protocol's
to say. A line left out of the least count still counts, and reads 0: `LineSet::line` gives None for
it.

## Settings

A decoder's settings are each a flag, a whole number in a range, a choice of names, a list of whole
numbers, a time, or a decimal.

A recipe gives a time with its unit, as "20 ms", "5 us" or "50 ns". Binding converts it to the
analysis's ticks, which the decoder reads (`Bound::time`): the nearest whole number of them. A
setting declared `SettingDecl::at_least` binds to the fewest that last as long, for a decoder that
asks whether something lasted the setting: anything of fewer ticks is shorter. At 24 MHz, 50 ns is
1.2 ticks, so the one gives 1 and the other 2. The wire source says how long a tick is, and a
stacked analysis takes its chain's. Where the source doesn't say, a time of zero binds and any other
is refused.

A decimal (`SettingDecl::decimal`) declares its places, at most 18, and gives its range and default
in units of its last place. The clock's `share`, for example, has 2 places, a range of 0 to 10,000
hundredths and a default of 200. A recipe gives a decimal as a whole number, or as a number with no
more places than it takes: `share = 2` or `share = 0.5`. The decoder reads the whole number of units
(`Bound::decimal`), 200 or 50. It holds no float, so a decoder compares it exactly, in integers. A
value with more places than the setting takes is refused, and the refusal says how many it takes.

A setting may change only what its decoder emits (`SettingDecl::output_only`). It names the fields
whose values it may change, besides who drives each spanned field. Whatever its value, the decoder
keeps the same state and emits the same items at the same ticks, but for those fields and drivers.
cJTAG's `tdo_at_least`, `pad` and `assume_qualified` are such settings. Each changes who drives, and
`tdo_at_least` and `assume_qualified` also change a Scan Packet's `driver` field. Such a setting can
change while a decode record's checkpoints still apply (DECODE-RECORD.md, "Using a record").

### Short pulses

The host adds a setting of its own to a decoder of the wire, after the decoder's:
`pulse_at_least`, a time, 0 where a recipe leaves it out. A pulse shorter than that on one of the
analysis's lines never reaches the decoder, so a decoder has nothing to do for it, and what's
stacked on it reads what it decoded. The setting belongs to the analysis, so another analysis may
read the same channels with another, and the recording and its traces stay as they are.

A decoder can judge short pulses itself, as I2C does to note those it passes over. Its definition
says so (`Definition::judging_pulses`), and it's then given every pulse and has no such setting.

A line changes level where it then holds the new one at least so long. So:

- The decoder is given a change at the tick the line made it, not once it has held.
- A line that goes to and fro, each time for less, keeps the level it had until it holds one. A
  contact that bounces changes where it settles.
- A pulse that a gap or the recording's end cuts is given, since the recording doesn't show how long
  it lasted.
- A glitch that touches an edge of its line only moves that edge. It's no pulse, and no length tells
  it from the edge.

The time is held as the fewest ticks that last as long, so "40 ns" at 32 MHz ignores a pulse of one
sample, 31.25 ns, though the nearest number of ticks would be one. A time of no more than a tick
ignores nothing. One longer than half a clock's period ignores the clock.

A window decodes as the pass does here too. Whether a change is given depends only on the level the
line was given at and on the recording from the change on. A checkpoint holds the level, and is
taken no later than the first change still to be judged. The pass is therefore up to that long
behind what a live recording has settled.

A kind's measure reads the recording as it is, short pulses included.

## Measures

A kind may declare a measure on one of its definition's wire ports: the rate or the period of the
clock there, or the time from the first edge to the last. The decoder computes no figure. Whatever
reads the recording takes the measure over each item's span, on the channel bound to that port, the
same way an inset takes an annotation's `measure` ([ANNOTATIONS.md,
"Measures"](ANNOTATIONS.md#measures)). The same fences leave out a stretched period, and the figure
keeps to the digits the recording supports, so an item and an annotation over the same span read the
same figure. An item's span is in the ticks of the source its analysis reads, and its edges are
those in that span. On a source shortened by a stretch, two of those ticks can share one of the
recording's, and an annotation, whose span is in the recording's ticks, can hold an edge more or
less.

A kind of a stacked analysis measures a port of the wire analysis at its chain's root, as SWD's
sessions measure SWCLK. Binding it is refused where that analysis has no such port, or leaves it
without a channel.

## Stacking

A stacked analysis declares which definitions it accepts as its upstream, which of their kinds it
reads, and how (`Mode`):

- **Whole**: each item once it closes, with its fields and links. ADIv5 reads SWD's transfers this
  way.
- **In parts**: an item that's still open too, a part at a time as each frame of its decoder adds to
  it. JTAG reads cJTAG's output this way, bit by bit. An input that names the sequences it reads is
  read in parts, since the host holds no elements of an open item.

A stacked decoder gets items in the order their decoder gives them. It hears where its upstream's
input begins and where it's cut, at their place among the items. So a gap shows on every track of
the chain, and the host marks the input lost there on each.

An input may name the fields it reads of each kind (`UpstreamDecl::with_fields`), and gets only
those. Where it names none for a kind, it gets every field. JTAG on cJTAG reads a Scan Packet's TMS,
TDI, TDO and advance. Who drives a field is no input to a decoder: an upstream's items come without
their drivers.

An item closes complete or incomplete where the recording shows its end (`Draft::close`,
`Draft::incomplete`). Where a gap, the recording's end or a frame's bound cuts its input off
instead, it's cut (`Draft::cut`), with what cut it (`CutBy`). Its tick then says only how far to
draw it. `Item::recorded_end` gives `None` for an item cut or still open. A stacked decoder carries
the cut through where it uses that item's end.

A decoder stacked on another also hears where the input that its upstream couldn't finish began. SWD
says where the earliest request it could still have framed starts, a header in part included. SWD
sessions count a pause from the last transfer's end to there. A clock session counts from the last
rise. Only a pause longer than the setting proves that a session ended. A session so proven closes
complete, uncut, at its last transfer's end, or just after its last rise for a clock. That's so at a
gap as at the recording's end.

## Stores, keeping and tallies

A store holds the items still open, and whole items only where they meet a span a view asked to
keep. So the forward pass over a long recording, the decode from its start to its end, holds a few
items at any moment, however many it decodes. A store can also tally each item as it closes, so that
a view zoomed out can count items without keeping them. Or it can hand each item over whole as it
closes, so that a program reads every item of a long recording without the store keeping any.

A store logs which items each change touched. So a view that keeps its own reading of a store, such
as the shelf's list, takes in only what changed.

## Checkpoints and windows

The forward pass decodes each chain from the recording's start to its end. The chains take turns,
the one that has come least far first, so all of them are decoded as far at any moment. As it goes,
the host keeps checkpoints of the chain: each decoder's state and each store's open items. It takes
them between steps, spaced by time or by the edges taken, within a byte budget.

A view that needs the items of a window asks the host to derive it. The host starts a window chain
beside the forward pass, from the latest checkpoint before the window, and runs it until nothing
more will start in the window. The window chain's stores keep the window's items, and the view reads
them. It reads each analysis once that analysis's own run will start nothing more in the window,
before the analyses stacked on it get there, so the wire's items draw first. Until then an analysis
draws what it drew before, so the tracks fill in and nothing goes blank while a window settles.

An item still open when an exact window stops decoding has a break in its box's right edge and,
outside an inset, a question mark where it fits. The forward pass can close a summary in the same
window. For other items, such as a TAP state or a WAIT run, the end stays unknown until a new window
reads far enough to find it.

A slash in place of the question mark means the decoder didn't see the end. The tip and Selected say
“end not recorded (gap)”, “end not recorded (recording ended)” or “end not decoded (too many
edges)”. Neither an open item nor a cut one shows a duration. Both have a null selection end in the
browser and `None` in egui.

A window the forward pass hasn't reached yet starts at its own start instead, without context. Its
items are provisional: they say what they can't know, and the view marks them. Once the pass is past
the window, or has finished short of its end, as it does for a window reaching past the recording's
end, deriving it again gives the exact items.

Where a decoder breaks a rule, the pass stops there, and an exact window that reaches past there
stops at the same place. It holds what the pass gave up to the stop, and nothing after. A window
derived ahead of the pass gives way to that one if the pass stops short of it. Such a window can also
come to a stop of its own. Nothing says so, since the pass has context that window lacks and may not
stop there.

From the stop on, both views shade the decoder's track as they shade lost input, because nothing more
will come. The tracks of what's stacked on it are shaded from there too, and the rest of the chain
draws as usual. The pointer over the shading says when it stopped and why: "SWD stopped at
60.000 ms", then "an end before its start (swd/transfer/60000)". The List says the same where it has
no items to list. The line above the plot and the decoder dialog say it wherever the window is. An
item open at the stop is drawn as far as the stop. An alias of an item that the decoder stopped
before is missing, and says why.

Both views, egui's and the browser's, draw what a provisional window gives, its items and its paint
on the wire, at an opacity of 0.35 and dashed 3 on, 2 off, in CSS pixels or egui points. An alias
(an annotation in the sidecar that names a decoded item, below) takes the same look for its note
while it's pending. `testdata/present/provisional.json` holds the two figures, and a test on each
side holds its view to them. The paint is provisional by the analysis that paints it, so one
analysis's window decoded ahead of its pass draws pale while another's draws as it is.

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
and settings, reading the same input. A stacked analysis takes its upstream's output only as it
comes, so changing an analysis's settings (`rebind`) decodes its whole chain again from the start.
A decode record's checkpoints (below) still restore a chain whose settings changed only in
output-only ones, where no analysis downstream reads a field they change.

A recording can carry checkpoints of its own, in its decode record
([DECODE-RECORD.md](DECODE-RECORD.md)). The record also holds the summaries (below), and a
density overview of each row: how many of its items start where. Zoomed out, a track draws that
overview in the row as it would draw a forward pass's tally. `tickwave decode --record` takes all of
these in a forward pass before the recording is published. Where the record's recipe and versions
are the ones a host runs, the host restores a chain from one of the record's checkpoints as it would
from one of its own. So a view derives any window exactly at once, with no forward pass. Each of the
record's checkpoints is taken between steps, where everything stacked on the wire analysis has taken
all that it gave. It holds the items open there without their elements, as a forward pass
that keeps no items holds them.

## Errors

A kind may be an error kind. Each of its items is one thing that went wrong on the lines: a wrong
parity, an address nobody answered, a frame without its stop bit. A view counts these items and
lists them, so somebody who opens a capture sees where to look first.

Nothing that a healthy bus does is an error. An SWD target answers WAIT while it is busy, and an I2C
device may hold the clock low, so neither `wait` nor `held` is an error kind. An item cut short by
the end of the recording isn't an error either, nor is a value the decoder couldn't know: those say
something of the recording ("Items").

Each error is one item. CAN's `error-flag` isn't an error kind, since it follows a `fault`. Nor are
the kinds of SWD sessions that say which of a session's errors one is, since SWD has given the error
itself.

## Summaries

A kind may be a summary kind. Its items are what the whole forward pass gives, there are few of
them, and a view wants them before it decodes any window. SWD sessions' `session` and `group` are
summary kinds, and so are a clock's `session` and `clock` and a UART's `rate`. A recording's decode
record holds every item of every summary kind, whole: its fields and links, without elements. So a
label that reads a summary item through a link, as a transfer's label reads its group's count, reads
it at once in any window, rather than once the group has closed there.

A decoder keeps its summary kinds' items few: one for each session or group, never one for each
transfer. A count that a session holds, such as how many WAITs it saw, is one of its fields. That
way an error item reads its count from its session, and the error items stay out of the summaries. A
decode record holds at most 2^20 summary items, fields and links in all (DECODE-RECORD.md, "The head").
`tickwave decode --record` refuses a recording whose pass closes more, and a view decodes such a
recording without a record.

## Versions and state as data

A definition gives three versions of the decoder, besides the version of the contract it was built
for:

- **Major**: what its kinds and fields mean. A recipe names it, and a citation keeps its meaning
  within it.
- **Output**: within a major, raised each time the items it emits for some input change, or its
  schema's kinds, fields, sequences, links, roles, reasons, needs or causes do. A label's wording, a
  row's name, a setting's label or a sentence about it, or a port's saying that drivers share it
  changes no output.
- **State**: raised each time the bytes of its state change, for some input, or what it makes of
  them does. A decoder whose state version is 0 has no checkpoints in a decode record.

A recording's decode record is keyed to these versions. A reader uses the record's summaries where
its own decoders have the output versions the record states, and its checkpoints where they have its
state versions too. So a tickwave release that changes no decoder's output or state, nor the host's
part of a checkpoint, leaves a decoded recording as it is, byte for byte. A release that changes any
of them raises a version, and `tickwave decode --check` then reports each recording to decode again.
tickwave's gate holds each reference decoder's items on its test recordings, and its state at their
checkpoints, to what the repository stores. So if either changes without its version, the gate
fails.

A decoder keeps its state as data, a type that serde writes and reads back. The host writes it for
each checkpoint and makes a decoder of it again, in memory or from a decode record, in this program
or another. The state keeps these rules:

- It holds all that the decoder's input so far left it, and nothing of what it was bound with. A
  decoder keeps nothing outside its state. Its settings come from the binding that restores it.
- It has one spelling. The same state gives the same bytes each time. A `BTreeMap` does that, and a
  `HashMap` doesn't. Nothing in it depends on an address, a buffer's capacity or the time.
- From a state read back, the decoder emits what the one that wrote it would have, for the same
  input.
- Its bytes are untrusted, as a file is. Where they spell a state the decoder can't go on from, its
  `restore` refuses it.

## In the native renderer

`crates/egui`'s `Decode` runs a chain's forward pass on a worker thread. The pass keeps no items. It
tallies them instead, each in its kind's row, and a track draws that tally zoomed out, the way a
crowded channel draws its edges: each row where its own items start, and each bits row where
the items start whose bits it draws. The items with no parent, every row's together, decide where a track is crowded and
draws so. Parts don't count there because a part lies within its item, so counting them would turn a
decoder that emits parts to density sooner.

The track groups starts into equal spans of time called buckets. It uses the widest buckets
that fit in a column, or the finest it has if even those are wider. Each column counts every
bucket it touches in full. A bucket that crosses the boundary between two columns counts in
both. This holds at every zoom, whether the counts come from a decode record or a forward pass.
Adding the columns can count the same item twice.

Zoomed in, the decode derives the window on screen and a width either side, and the tracks and the
shelf read the window chain's items. A new window can cost too much to read even where
it holds few items. Each chain gets 768 KiB from its checkpoint or starting point through the widened
window and two more host windows. Count each stored frame once, including the checkpoint, at its
stored size or 8 KiB, whichever is larger. A wire block costs at least one byte per four edges,
rounded up. The same charge applies to cached frames.

Over budget, the tracks draw counts. Once the visible window meets at most one block on each wire
channel, the chain derives anyway so zooming in can reach the items. Zoom out from a narrower
window and the chain may already cover the new window. It needs no new read, so the tracks can
show items where opening the same window afresh shows counts. The usual crowding rules still apply.

A label that names a linked item's field reads it from the same
store, once that item has closed there. The UI locks the host briefly each frame, waiting at most
for the decoder step under way.

A chain whose analyses decode summary kinds alone, as a clock does, derives no window and keeps no
checkpoints. A summary can span the whole recording, so a window would wait for it to close. The
chain's lane draws the record's summaries, or without a record the items its pass hands over as they
close, and is hatched as not decoded yet past where the pass has reached.

The pass of any analysis with a summary kind hands those items over, in a chain with other kinds
too, and its track draws them at every zoom. Where the track draws counts, its rows of summary kinds
draw the record's summaries, or those the pass handed over, wherever few enough meet the window to
draw 3 points apart. A row with more draws its counts with the rest. Where a window holds a summary
item open across its end, the view shows the closed one the pass has handed over, once it has, as it
shows the record's.

Where the recording holds a decode record current for the recipe, the decode reads the record's head
when it opens and draws from it at once: each row's density overview zoomed out, and its summaries
wherever no window is derived. It builds each overview from the record's decoded bytes as it reads
them, an analysis at a time, holds none of their buckets in lists, and lets the bytes go once every
overview is built.

A chain the record gives whole runs no forward pass. Its windows are derived from the record's
checkpoints, fetching the frame that holds the latest checkpoint before each, and they're never
provisional. The overview says how many items start where but not how long any of them is. So a
window with few enough items to draw apart is derived, for its items to say whether they are. Where
a window holds a summary item open across its end, the view shows the record's closed one. A chain
the record doesn't give whole decodes as it would without a record, and so does a chain whose
checkpoint breaks as a window fetches it. A reader's change reads the record again for the analyses
as changed: a chain changed runs its pass from the start, and one changed back takes the record
again. A chain changed only in output-only settings keeps the record's checkpoints. Its windows are
derived from them at once, exact, while its pass runs from the start for the counts and summaries
of the analysis changed and those it feeds. An analysis's decoder dialog says what it takes from the
record, and why not where it doesn't.

The sidecar's aliases of decoded items ([ANNOTATIONS.md,
"Decoded items"](ANNOTATIONS.md#decoded-items)) are markers here, read from the sidecar bundled in
the recording or from one the host opens it with. Each resolves as `annotations check --decode`
resolves it. A summary comes from the record. Any other item is derived in a window from the
record's latest checkpoint before its anchor, and derived again in a window twice as long while the
item is open at the window's end. Where the chain drawn for the view's window derives from the
record's checkpoints and holds the item whole, the item comes from there, at once. A chain the
record doesn't give takes the item from its pass, which keeps each item at a cited anchor whole.

A marker is current where its item comes from the record, or from a pass under the view's settings
that has passed it. Until then it's pending, drawn pale and dashed as a provisional window is. It's
missing where that result holds no item at the citation, and then it's dashed in the attention ink.
The decoder dialog of the analysis cited says which, and why. Changing the settings back to the
record's makes the chain's markers current from the record again, with no pass. A marker keeps its
label, and the label its row, in every state.

## In the browser

`crates/decode-wasm` is the same decoding compiled to WASM, `tickwave-decode.wasm`, and a worker of
its own runs it, `tickwave-decode-worker.js`. Its sessions hold a recording's analyses as the native
renderer's `Decode` does, through `crates/present`: the decode record, the window chains, the cited
items and a reader's changes. A session takes the sidecar's `[[decode]]` tables and aliases as the
viewer reads them. Each answer is ready for a page to draw as it is. For a window, that's how many
of each row's items start in each column where they'd crowd, and otherwise each item on its lane,
with its labels fullest first, its parts, and who drives the wire. For the shelf, it's the
selected item in full, the List's rows and the Text's lines. The page fits text to its widths and
paints, and decodes nothing itself.

The worker reads a recording by byte range, and opening one takes two rounds of requests. The first
fetches the magic and the file's last 32 KiB together. The second fetches the decode record's head,
where those 32 KiB don't hold it, with the block index pages of the channels the tables read, up to
64 KiB of them, where those aren't held either. A window's plan reads those pages first, so they
take no round of their own. Where the page's viewer has opened the recording, the page hands the
worker the viewer's read of the file's end. Then the first round fetches only the magic, or nothing
where that read is the whole file. Binding reads none of the channels' blocks where the record gives
a chain whole.

Before a window derives, the session lists the bytes the derive will read: the record's frame
holding the checkpoint it starts from, and its chain's blocks from there to two host windows past
the span it derives. Before the record's first checkpoint, the blocks start at the chain's start.
The worker fetches those it doesn't hold, in parallel, with ranges that touch as one request, and
the derive reads from them. The aliases' derives from the record's checkpoints are listed the same
way once the session binds, and fetched before its first step starts them.

A read nothing fetched goes out as a synchronous range request, or a local file's synchronous read.
That's a forward pass's read, or the read of an alias's derive the session didn't list: after a
change, or again over a longer span for an item still open past the first. On the page's own site it
skips the browser's cache, as the reads ahead do. From another site it can't, and there Chromium can
download the whole recording once after it's published again while a pass runs. Each request has a
timeout, 20 s unless the page sets another. A read that fails or times out comes back to the page as
an error, and the worker makes it again three seconds later, until it lands. It keeps what it
decoded before, and an analysis that doesn't need those bytes decodes on. Where a server answers a
range with the whole file, and does so again when asked again, the file is kept, and every read is
served from it. Where the recording has been replaced on its server since the worker's first read,
or since the viewer's read of the end, a read comes back as an error too.

The worker keeps what it fetched up to a bound, 64 MiB unless the page sets another, letting the
least recently read go first. It keeps the decode record's bytes, the head and the frames read
from it, whatever the bound.

`<tickwave-view>` draws a track for each analysis from those answers, as the native renderer's
tracks draw them. The worker lays each item on its lane, writes its labels fullest first and its
parts, and says who drives the wire, through the same functions in `crates/present` the native
renderer calls (`Lanes` and `Kept`, `driver_paint`, `selected`). A session keeps the lanes of each
analysis's last answer the view drew, for its next. A window asked for only to find a cited item,
which the view won't draw, is laid out without them and leaves them as they were.

The view asks for the window it's going to, counted in columns a CSS pixel wide, as soon as it goes
there, even while another is still out. The worker drops the one it supersedes (below), so a run of
pans decodes where the view went, not each window it passed. Until an answer comes, the tracks draw
the last one where it lies on the time axis.

The view's shelf asks the worker for the selected item in full, a page of an analysis's List or
lines of its Text, and the item a citation names, each with its span on the axis. The words come
from `crates/present`: the item's, the rows', and the line the List or the Text shows in place of
rows, saying how far the List's span has decoded or why there are none. So do the view's line on the
decode record, which says why the record doesn't give an analysis whole and how far the passes have
come (`record_line`), and each analysis's `from` in `decoders` (`origin`).

The host runs in slices of a few milliseconds, and the worker takes its messages between them. A
newer window stops one still fetching or deriving, and an abort stops a request. While a pass runs,
the worker sends how far it has reached, each alias that changed, in the slice that changed it, and
the window last answered again where what it draws has changed. The session says which aliases
changed since it last said (`aliases_changed`), so the worker builds and sends only those. Whatever
the worker sends before the page has its answer to the bind, the page takes in once it has that
answer. A change of settings asks for the window last answered again, so its answer is the window as
the change leaves it. The page asks once more for a window the session skipped, as it skips one a
pass behind it hasn't counted yet, when the pass has gone past it. egui's view asks for its window
every frame, so it needs neither.

The sidecar's aliases of decoded items resolve in the session as they do in the native renderer,
through the same `Running` (`aliased`, `alias_state`). The view draws each one as an annotation in
its lane, at its place in the sidecar's order. Whatever its state, it draws the note and the label
at its anchor, and while it's current, it also draws the item's annotation with a bracket over the
item. A pending note is pale and dashed, and a missing one is dashed in the attention ink, as egui
draws its markers. Two things differ from egui. An alias is a note in the annotation lane, not a
marker across the plot. And a current one is drawn in the lane's secondary ink, as the lane's other
notes are, where egui draws a current marker in ink.

An inset of an alias binds a session of its own, with the sidecar's tables, so a view's changed
settings never reach it. It builds each of the record's density overviews as its rows' finest levels
alone, without the coarser levels above them, because those draw a recording zoomed out and an inset
shows one item's span. Its first frame waits for the session to bind and for the item. The item
comes from the record or the pass while the alias is current, or while it's pending from a window
derived ahead of the pass, which draws pale and dashed as provisional windows do. Then the first
frame waits for the session's answer for the inset's span.

An inset of a decoded item cited directly takes the item's label for its caption at that first
frame. A window derived from the record's checkpoints that finds the item gives the label as it
finds it. Otherwise the first frame also waits for the pass to reach the item, 500 ms at most, and
takes the citation for its caption where the pass hasn't. The inset's track takes only the rows that
the answer for its span holds an item in, each as many lanes high as its items take, or a crowded
row's every lane. It keeps that layout for as long as the inset shows the alias. A span the session
skipped, too far from a checkpoint to derive, keeps every row.

The sessions of one recording share the bytes the worker fetched for it, and the blocks and index
pages decoded from them, up to 64 MiB. So a page with a view, a reference and an inset of one
recording reads its footer and decode record once, and decodes a block once. Where one session is
fetching a range, another waits for it rather than fetching it again. The first session's timeout
and bound hold for the others, and the last of them to close lets the bytes and the blocks go.

A view's `recipe` is its tables as TOML, written by the session (`recipe_text`). Setting it takes
what the tables give (`Running::recipe_changes`), but it checks every table first. It binds the
whole recipe in a host of its own (`Running::check`), through the same registry, over the same
recording. So each decoder and its version, each port's channel, the analysis each reads and the
kinds it reads of it, and every setting are checked as binding checks them, and the decode as it
runs is left as it is. That binding reads nothing the decode doesn't hold. A table refused leaves
the decode as it was, with the session's words saying why.

Then the settings that differ and the analyses added are made one at a time, as the decoder dialog
makes them, each after the one it reads, and the other chains go on as they were. Tables that only
come in another order are moves (`Change::Move`). Each analysis is moved among its siblings, those
reading the same analysis or the wire analyses among themselves, with everything stacked on it, its
table and theirs together. A move decodes nothing again and binds nothing afresh, so the passes go
on. And the record, which matches analyses by id, is taken whatever order the tables come in.

A recipe that leaves an analysis out, or gives an id another decoder, version or inputs, is bound
afresh, as a removal binds what's left: every chain's pass starts again, or the record gives it, and
an alias of an analysis replaced resolves against the new one or goes missing.

The decoder dialog's add is checked the same way, so a preset refused at its second analysis adds
nothing of its first. An analysis the dialog adds that one already bound stands for, the same
decoder and version on the same inputs whatever its settings, isn't added again
(`decoding::tab_added`). The rest of what's added reads the one bound, and an add that leaves
nothing is refused, saying what's there. What it adds takes ids that no analysis bound has and no
generator of the sidecar has, which the sidecar's tables may not take (`Recipe::fresh`): `swd-2`
where `swd` is taken. A session takes the generators' names with the aliases, from the sidecar the
page read, and `Running::bind`, which a native host calls, reads the recording's. A recipe adds
every table it gives, under the ids it gives, so one that takes a generator's name is refused, as
the sidecar's check refuses it, whether it would add its tables or bind afresh.

After a change, the window on screen decodes at once, ahead of the pass. The pass hasn't counted
anything yet, so the lane's estimate (the overview the record gave, or what the pass before counted)
says how many items the window holds. A bucket of it that the window cuts counts its share, so a
window inside one bucket isn't judged crowded for that bucket's whole count. The record's overview
counts the same way wherever the analysis takes the overview but not the checkpoints, as it does
once a decoder added joins the chain the record holds: a record of a sparse capture can hold all its
items in one bucket.

A reader's value for a setting, from the dialog or typed, is held to its type by `crates/present`
(`settings::value`): a whole number in decimal, or in hex or binary with `0x` or `0b`, in its range;
a decimal with at most its places, in its range; a list's rows the same way, at most as many as it
takes; a choice's name; a time with its unit; a flag. Junk is refused, and nothing changes. The
refusal names the setting as its form does, by its label where it has one, and says what it takes:
"Turnaround cycles: A whole number from 1 to 4." Each setting's answer carries its value as the
dialog shows it, in its notation, and that sentence.

A "use the recording's settings" control keeps the reader's recipe while it shows the recording's. A
reference's line has one for the analyses its alias's item is decoded from (`use_recording`). The sheet
under the recording's name has one for every analysis (`use_recording_all`), which binds the sidecar's
tables again whole, in their order. So if the reader changed only the order, it goes back as moves,
decoding nothing again. The two controls keep one recipe, and either's "use my settings" puts it
back. Any other change lets it go, so that button undoes only its own control's change. The session
tells the view whether the reader's analyses differ from the tables' (`differs`): one added, left
out or bound otherwise, the tables in another order, or a setting that decodes otherwise. So a
setting set back to its default, written out or not, doesn't count.

The view's decoder dialog shows what the session's `analyses` answer gives. That's each analysis
with its settings, their values in their notation and the bounds a whole number's value is set as
wide as. It's also what can be added (`add`): each wire decoder and each preset's tables on the
recording's channels, as its form starts, and each decoder that reads an analysis here. A preset
comes with a `hint`, which the list shows beside its name (`decoding::preset_says`): "a stack" where
one of its analyses reads another, and otherwise how many decoders it adds, such as "2 decoders" for
a UART's two directions. A preset, and a decoder on an analysis, can be added only while not all of
it is there already (`Running::fits`). The analyses' `order` is the one their tracks show them in:
each right under the one it reads, and those on one analysis in their tables' order
(`Running::stack_order`), which an analysis added joins last and a move changes. The dialog's words
for a decoder are the session's, and its own words are only its controls'.

A change goes to the session as `change`, and a refusal comes back in `refused`, which the dialog
shows on a line of its own. A change of settings to those an analysis is bound with is no change:
nothing decodes again, and the reader's own analyses that Use the recording's settings put aside
stay kept. A change of an analysis the session doesn't hold is an error rather than a refusal. A
track's name in the view opens its analysis's dialog, and its grip and its ⋯ move it among its
siblings (`{"move": ...}`) and remove it.

On the Open page, a change from the dialog or a track's name reaches the sidecar's text. The editor
puts the view's `recipe` in place of the file's `[[decode]]` tables, in the recipe's order, keeping
the text of each table that doesn't change and how each field that doesn't change is written
(`format::edit`, `Op::Decode`). So a move reaches the text too. A view handed that text keeps its
decode, because its tables are the decode's own as the reader has them.

A reference's line asks the view's session where the cited alias stands, and whether the cited
analysis, or one it reads down to the wire (`Running::decoded_from`), takes other settings than the
bound tables give. An analysis stacked on the cited one doesn't count, because it changes nothing of
the item. The line's control puts those analyses back on the bound tables' settings and keeps the
reader's, then puts those back (`use_recording`). The session's answer for each alias carries the
place of the analysis it cites, and an inset draws that analysis's track.

## From the command line

`tickwave decode REC --recipe FILE` runs a recipe's analyses over a recording, from its start, and
counts the items of each kind. `--sidecar FILE` takes the `[[decode]]` tables of a sidecar's
hand-written file instead, checked first, and with neither it takes those of the sidecar bundled in
the recording. `--kinds` names the kinds to count, each as `<kind>` or `<analysis>/<kind>`, and only
the analyses they need run. `--from` and `--to` keep the items that meet that span of the
recording's axis, and the pass stops once every item that starts before `--to` has closed. The
stores keep no items. Each item is handed over as it closes, so a pass over a long recording holds
little.

With `--json` it writes a line for each item, a JSON object. Each analysis's items come in the order
they close, and those of several analyses interleave in no set order. Where a label it writes names
a field of an item it links to, as a transfer's label names its group's count, the recording is
decoded twice. The first pass writes nothing and keeps only the closed items of the kinds such
labels read. Then the second writes each line, with its label read through them.

| Key | What |
| --- | --- |
| `citation` | `<analysis>/<kind>/<anchor>`, with `.<discriminator>` where there is one, as a citation names the item |
| `analysis`, `kind` | the analysis's id in the recipe, and the kind's name |
| `start`, `end` | the item's extent in axis ticks. `start` can come before the item's first edge: an SWD transfer starts half a clock before the rise its citation names. On a cut item, `end` is how far the view draws it |
| `cut` | what kept the decoder from seeing the end: `gap`, `recording-end`, or `too-dense` where the item's frame needed more edges than a decoder may hold. Otherwise absent |
| `incomplete` | why it closed incomplete, the schema's cause; null when it closed complete |
| `parent` | its parent's citation, or null |
| `label` | what a view heads it with: the first of its kind's labels, in the order the schema lists them (fullest first), that names only fields the item and the closed items it links to hold and know, and is not empty; else the kind's name |
| `fields` | each field it holds, by name: `value` as a label writes it (a bool as itself, null for a part with no value or one not known), `unknown` and `needs` for one not known, `start` and `end` for a spanned one |
| `links` | each link, its `role` and the citation it points `to` |
| `paint` | who drives the line: each stretch a field's driver gives, as `role`, `start` and `end`, adjacent stretches of one role joined |
| `measure` | its kind's measure, or null: the `channel` it reads, `what` (rate, period or duration), the `value` and `note` an inset shows, and `text`, the inset's line, empty where the span says nothing. A value's number and unit are joined by a no-break space, as the inset sets them |

The anchor in a citation is on the analysis's timeline: its source's ticks, moved by the channel's
offset. That's the axis tick where the recording has one source starting at the axis's tick 0.

Where a decoder breaks a rule and is stopped, `tickwave decode` writes what came before. Then it says
on stderr where the decoder stopped, why, and what stopped with it, and exits with status 1:

```text
rec.tickwave: swd stopped at tick 60000, 60.000 ms: an end before its start (swd/transfer/60000). adi, which reads it, stopped there too
Error: 1 decoder stopped
```

A stop doesn't matter to a decode with `--to` if each analysis asked for had given every item that
starts before that time. Near the stop it can be said all the same, as the decoder promises that only
once for each read of its input. Items that a decoder left open where its input ended are a warning,
and don't change the status.

`--json` writes a line for each of these after the items. Neither has an item's keys, only one of its
own that holds the rest:

| Key | What |
| --- | --- |
| `stopped` | a decoder that broke a rule: its `analysis`, `at` which axis tick, `why`, the `item` refused by its citation or null, and the analyses stopped `with` it |
| `left_open` | a decoder that left items open: its `analysis`, their `count`, and the first of them as `items`, each its `citation` and the axis tick it was closed `at` |

`--record` decodes the whole recording and writes its decode record into it, as [FORMAT.md's
"Decode record"](FORMAT.md#decode-record) says, in place or into a copy with `-o`. Where the record
it already holds gives the same result, the file is left as it is, byte for byte.

`--check` writes nothing. It exits with status 0 where the record is current for the tables and this
version's decoders, and every checkpoint in it restores. It exits with 3 where the record is
missing, ignored or stale, its stamps differing from what the tables bind, and names the analysis.
It exits with 4 where the stamps match but a part of the record doesn't read: a summary or a density
count its schema refuses, or a checkpoint that doesn't restore. The record's own check passed, so
only a fault in tickwave writes a record like that. With `--full` it also decodes the recording
again, and exits with 4 where the results differ, as they do where a decoder now stops. Any other
problem exits with 1. These take no `--kinds`, `--from`, `--to` or `--json`. `annotations check
--full` compares each cited item from the record with a pass's in the same way ([ANNOTATIONS.md,
"Checks"](ANNOTATIONS.md#checks)).

`--record` writes no record where a decoder stops, and exits with 1, because the record would hold
only what came before. So `--check` alone finds no record there, and exits with 3.

`--module FILE` lets the tables name the decoders of a WASM module too ("Decoders from WASM
modules"). Give it again for another. A record they made needs the same modules to be checked.

## Decoders from WASM modules

A program can load decoders it wasn't built with, from a WASM module (`crates/external`). They're
written against the same traits as those built in, and checked as they are, in a pass, in a window
and in a decode record. `tickwave decode` takes a module with `--module`. In both viewers, Load a
module… in the list of decoders to add takes one, and a page can call `loadDecoders`. A viewer keeps
the decoders for every recording it shows until it closes, and saves none of them. A module built
again and loaded again takes the place of the one before.

A module is a crate of its own, a `cdylib` that depends on `escapement-tickwave-kit` with its `module`
feature ("A decoder as one function"), or on `escapement-tickwave-decode` with its `guest` feature
alone. It names the decoders it holds:

```rust
export_decoders!(factory::<OneWire>());
```

```sh
cargo build --release --target wasm32-unknown-unknown
tickwave decode capture.tickwave --recipe one-wire.toml --module one_wire.wasm
```

`crates/external/decoders/one-wire` and `i2c` are two whole ones: copy one to begin your own. A
module's decoder is named `<whose>/<decoder>`, as `example/one-wire` is, so it's never taken for one
built in, and a recipe names it so. It may stack on any decoder whose name it gives. The reference
decoders read only each other.

**What a module can do.** It's given the edges or items a run would be, in batches of up to a few
hundred edges, and answers with items. It imports nothing, so its code reaches no file, no clock, no
network and no memory but its own, which is 64 MiB at most. Each run has an instance of its own.
Before a runtime compiles a module, it's rewritten to count what each call spends, and a call that
spends too much traps, mostly within a second. The count is the module's own code's, so a decoder that
never comes back stops at the same place in a browser and natively. One that stops, for this or for
a panic, stops as any that breaks a rule does. What it said last goes to the console, or to stderr.
The items of the call it failed in are lost with it.

**What names it in a record.** Nothing holds somebody else's decoder to its versions, as the gate
holds the reference decoders to theirs. So a decode record names the build too: `example/one-wire@`
and 16 digits of the module's BLAKE3 digest. A record that another build made is stale.

**What a runtime sees.** `escapement_tickwave_decode::external` documents the exports, the calls and
their version, which goes apart from the contract's. A module built for another version of either is
refused. Natively the runtime is Wasmtime. In a page it's the browser's.

## Writing a decoder

A decoder is a type that implements one of three traits of `escapement_tickwave_decode`:
`WireDecoder`, `EdgeDecoder` or `StackedDecoder` ("How a decoder runs"). Begin with the first where
the protocol has frames. An `EdgeDecoder` has to say what it holds back, and a `WireDecoder`
doesn't.

The traits share most of what they ask:

- `definition` gives the `Definition`: the name, the versions, the ports or inputs, the runs of lines
  ("A bus of several widths"), the settings and the schema.
- `bind` makes the decoder of its settings (`Bound`), which the host has checked, with `?` on each.
  The decoder never changes after that. Or it refuses (`Refusal`): a decoder that can't read its
  input as it's bound, such as at a rate that leaves too few ticks a bit, says so in a sentence.
- `start` gives the `State` a run begins in: at the recording's start, or in the middle of it
  without what came before.
- `begin` and `cut` tell it where known input begins and where it ends, and why.
- `restore` works out what a state's bytes leave out, or refuses them.

Between those, a `WireDecoder` has two calls. `read` waits for the lines to change (`Wire`) and
gives the next frame. It can change nothing, because the host may drop a read and make it again once
it has more input. `take` says what the frame means: it changes the state and emits items (`Out`).
An `EdgeDecoder` has `edge` for both, and a `StackedDecoder` has `take`, given an item (`Got`).
Those two also have `holds`: where the earliest item still to come may start, if that's before the
next edge or item. Views draw what's before it as final, so it should move on.

The host refuses most mistakes. These it can't see, and they're yours to keep:

- `read` and `take` return. A loop that never ends hangs the decode.
- The state is all the decoder keeps. A `Mutex` in the decoder itself, a static or a clock gives a
  window another answer than the forward pass.
- The state keeps the rules of "Versions and state as data".

The checks in `escapement_tickwave_decode::testing` find most ways of breaking those, and need no
expected answers, because each compares the decoder with itself. The feature `testing` turns them
on, for a dev-dependency. A test writes lines in memory (`Wires`), and `Checks` runs the decoder on
them, alone or as a stack. `Checks::without` leaves ports without a channel, as a binding may an
optional one: check a decoder that has one with it and without.

`Checks::all` asks that the decoder gives the same when it's put back from a checkpoint, over a
window, and with changes on lines it doesn't declare; that it gives nothing as whole where the input
ends early that the whole input doesn't; and that it gives after a gap what it would were the input
to begin there. The last two aren't every decoder's to keep. cJTAG keeps over a gap what a scan told
it of the controller, and JTAG gives a scan as whole as far as the input went. Call the others one
by one then.

A decoder that views read well also does this:

- It declares everything it emits, with a sentence for each port, setting and input.
- It says what it can't know, with the schema's reasons, rather than guess.
- It declares a measure on a kind whose figure a reader wants, rather than compute it.
- It anchors an item at the clock edge that reads its first bit (`Out::anchored`), which is what a
  citation names ([ANNOTATIONS.md, "Decoded items"](ANNOTATIONS.md#decoded-items)).
- It closes what it has open at a cut (`Draft::cut`), with what cut it.
- It marks as summary kinds those whose items are few, come of the whole pass, and are wanted at
  once.
- It gives each thing that goes wrong on the lines an item of its own, of an error kind ("Errors").
- It has a state version, so that a decode record can hold its checkpoints. It raises its output and
  state versions when either changes.

### A decoder as one function

`crates/kit` is a shorter way to write a decoder that reads the wire. Its `Protocol` has one function
for a frame, which waits for the lines and says what they mean as it goes:

```rust
fn frame(&self, _: &mut (), wire: &mut Reader<'_, '_>) -> Result<(), Stop> {
    let start = wire.rise(0)?.at;
    let pulse = wire.item("pulse", start);
    let end = wire.fall(0)?.at;
    wire.set(pulse, "ticks", (end - start) as u64);
    wire.close(pulse, end);
    Ok(())
}
```

It's a layer on `WireDecoder` and changes none of the rules here. The kit holds what a frame said and
changed until the frame is whole, so `read` and `take` are one. Kinds, fields and settings go by
name, so there are no ids to keep in step. An item that the input's end cuts is closed there, with
what `if_short` said of it. A bus of several widths is `About::port_run`. The kit has no sequences,
links, parents or stacked decoders. For those, write the trait, as the reference decoders do. A
module can hold decoders of both kinds.

### A decoder of tickwave's own

A decoder added to `crates/decoders` also goes in these places:

| Where | What | Left out |
| --- | --- | --- |
| `src/lib.rs` | its module, and its factory in the test that asks each port, setting and input for a sentence | the test fails |
| `src/recipe.rs` | an `Entry` in the registry, which recipes and both viewers offer | no recipe finds it |
| `tests/expected.rs` | a case, with a fixture of its own in `testdata/decoders` where none fits | the test fails |
| `tests/recipe.rs` | its versions, in the test that lists them, and its summary kinds | the test fails |
| `tests/contract/main.rs` | a random wire, for windows and checkpoints | nothing fails |
| `README.md`, and `testdata/decoders/README.md` for a fixture | what it reads and gives | nothing fails |

A `Factory` makes the decoder's runs in a host: `Factory::frames::<Uart>()`, `Factory::edges` or
`Factory::items`. `Host::add` takes one, and so does a registry's `Entry`, which a recipe binds. The
documentation of `crates/decode` says what each call may do, and its tests hold small decoders of
each kind. The reference decoders in `crates/decoders` are larger ones. JTAG-DP's is the shortest,
and the clock's is the shortest that reads the wire.

The reference decoders' expected output holds them to their versions.
`crates/decoders/tests/expected/` holds a file for each decoder, named by its major, output version
and state version. Each file holds what the decoder gives on the committed fixtures: every item in a
canonical rendering (by name, with its raw values, spans, drivers, elements and links), kept as
counts by kind, a SHA-256 of the whole and a short hash of each item, and the state it writes at the
decode record's checkpoints. The test `tests/expected.rs` fails where the output or the state
differs at the same versions, naming the first differing item or checkpoint. It also fails where a
decoder's versions differ from its file's, and where a fixture's content id differs from the one the
file names.

Once you've raised a version, write the file again:

```sh
TICKWAVE_EXPECTED=write cargo test -p escapement-tickwave-decoders --features recipe --test expected
```

That writes each decoder's file and removes its files of other versions. It refuses to write over a
file of the same versions whose content differs, so a change of output can't be written in without a
version raise. `TICKWAVE_EXPECTED=overwrite` writes over it, for a change that isn't one of output
or state: a fixture written again, or a case added. A new decoder needs a case in the test, which
fails for a decoder no case runs. The clock's state isn't held, because its kinds are all summary
kinds and the record takes no checkpoints of a chain whose kinds all are.

[`crates/decode/README.md`](crates/decode/README.md) describes the recipe files that name which
decoders to run over a recording, and the version of the contract, which goes apart from the host's.
