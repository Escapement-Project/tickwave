# The decode record, version 3

A decode record is part of a tickwave recording. It holds what decoding the recording gives, so a
reader shows it without decoding the recording first. `tickwave decode --record` writes it.
[`FORMAT.md`](FORMAT.md#decode-record) says where it goes in the file, and that a reader can ignore
it. This document is for a reader that uses one, and for a program that writes one.

For each analysis of a recipe (DECODING.md, "The parts") it holds the summaries, every item of its
decoder's summary kinds (DECODING.md, "Summaries"). It also holds a density overview of each row the
analysis's other items take: how many of them start where, which a track draws in that row zoomed
out. For each chain it holds checkpoints, from which a reader decodes a span exactly without
decoding what comes before it (DECODING.md, "Checkpoints and windows").

Every tick in the record is on its analysis's timeline, its source's ticks moved by the channel's
offset, as a decoded item's anchor is (ANNOTATIONS.md, "Decoded items"). The density overview's
buckets are the exception: they lie on the recording's axis, where a track draws them.

## Payload

| Offset | Type | Field |
| --- | --- | --- |
| 0 | u16 | version, 3 |
| 2 | u32 | `f`, the number of checkpoint frames |
| 6 | u32 | the head's decoded length |
| 10 | u32 | `h`, the head frame's length |
| 14 | u32 | the density overview's decoded length |
| 18 | u32 | `d`, the density frame's length |
| 22 | `f` × u32 | each checkpoint frame's length, in order |
| 22 + 4`f` | `h` bytes | the head frame |
| after it | `d` bytes | the density frame |
| after it | the rest | the checkpoint frames, back to back, in order, to the payload's end |

Each frame is one zstd frame with a content checksum and nothing else, as a block's is (FORMAT.md,
"Blocks"). It states its decoded size, which is the decoded length the record gives it. A reader
refuses a frame that breaks either, or that is longer than zstd's bound for its decoded length. A
refused density frame leaves every analysis without a density overview, and the rest of the record
stands. A reader ignores a record of a version it doesn't know. Any change to what this document
says of a record's bytes makes a new version: a reader that ignores the record only decodes as it
would without one.

The version, the head, the density overview and the checkpoints, decoded, are the record's result.
Compression gives the frames' bytes and their lengths, and nothing else in the record. Two records
hold the same result where their versions are equal and their heads, density overviews and
checkpoints, decoded, are equal byte for byte, whatever their frames' bytes. Whether a record is
current, and whether a writer replaces it, is decided on its result, never on its compressed bytes.

## Encoding

The head, the density overview and the checkpoints are encoded as postcard 1 encodes the fields
below, in order, with nothing between them. These are its types:

- **u8**: one byte.
- **u16**, **u32**, **u64**: an unsigned integer in LEB128, as a digital block's numbers are
  (FORMAT.md, "Blocks"), of at most 3, 5 or 10 bytes, and below 2^16, 2^32 or 2^64.
- **i64**: the u64 of its zigzag form, `(n << 1) ^ (n >> 63)`.
- **bool**: a byte, 0 for false or 1 for true.
- **option**: a byte 0 for none, or a byte 1 and then the value.
- **list**: a count, then that many entries. A count is below 2^32, in at most 5 bytes, as postcard
  writes a length on a 32-bit machine. On a 64-bit machine postcard also takes longer forms of it.
- **string**: a count, then that many bytes of UTF-8.
- **bytes**: a count, then that many bytes.
- **choice**: a u32, the index of the one chosen among those its table gives, then its fields.

A writer writes each integer in its shortest form, whose last byte is 0 only where it is the only
byte. A reader takes any form within the lengths above. Two records hold the same result only where
their decoded bytes are equal, so one that spells a number otherwise compares unequal to a fresh
record, and `tickwave decode --record` writes it again. Each entry of a list takes at least one
byte, so a reader refuses a count larger than the bytes left, and allocates for no more entries
than those bytes hold. A reader refuses bytes left after the last field of a head, a density
overview or a checkpoint. Every list goes in the order given below, so one result has one spelling.

A **tick** is an i64, a difference from another tick, its base, which the place it is used names.
The tick and its base each lie in `−2^62..2^62`. A **maybe tick** is an option of a tick: none
stands where a host has had nothing yet, such as a frontier before the first. An **id** names
another item: u16, its kind; a tick, its anchor, against the start of the item that names it; u32,
its discriminator.

An item, as an analysis's store holds it (DECODING.md, "Items"):

| Field | Encoding |
| --- | --- |
| start | tick, against the base its list gives |
| kind | u16, its index in its analysis's schema |
| anchor | u64, its distance after the start |
| discriminator | u32 |
| parent | option of an id |
| state | choice: 0, open, then u64, how far after its start the latest of its spans, elements and closed children ends, and a list of u32, one for each sequence its kind declares, in order, the elements it has had; or 1, closed, then u64, the extent after the start, and an option of u16, the close code below |
| fields | list, each: u16, the field; its value; an option of its span, as u64, its start after the item's start, and u64, its length; an option of u16, the role that drives it |
| links | list, each: u16, the link; bool, false for an item of its own analysis and true for one of the analysis it reads; that item's id |

For an observed end, the close code is absent for a complete item or the schema's cause index (0 to
255) for an incomplete one. An item that its input was cut off under has no observed end, and its
extent says how far to draw it. Its code is 0x1000 where a gap cut it off, 0x2000 where the
recording ended, or 0x3000 where its decoder needed more edges for one frame than it may hold
(DECODING.md, "What the host checks"), plus zero for a complete item or one plus the cause index for
an incomplete one. A reader refuses any other code, and a cause the schema doesn't declare. It
checks the decoder's output version before it interprets these codes.

Fields go in the order the decoder set them, and links in the order it made them. An item holds no
elements: the pass that writes the record keeps none (see Writing the record).

A value is a choice:

| Choice | Value | Then |
| --- | --- | --- |
| 0 | a part with no value | nothing |
| 1 | a flag | bool |
| 2 | a word | u8, its bits, 1 to 64; then u64, below 2^bits |
| 3 | a name | u16, its index in the field's names |
| 4 | text | string |
| 5 | a bit string | u32, its length in bits; then bytes, as many as its bits fill, the first bit in the lowest bit of the first byte, and the last byte's unused bits 0 |
| 6 | not known | u16, the reason; then an option of u16, the need |

A reader holds every item to its analysis's schema as the host holds one a decoder gives it
(DECODING.md, "What the host checks"). Its kind, each field and the value's type and bounds, each
link's role and the kinds it may name, its parent's kind, and every role, reason, need and cause it
names are ones the schema declares. No field is set twice. Its anchor lies at or after its start.
Each span starts at or after the item's start. A closed item ends at or after every span's end, and
an open item's latest end, as its state gives it, lies at or after every span's end too.
A list of items goes in order of id: anchor, then kind, then discriminator, and holds no id twice.

## The head

In order:

1. The recording's content id: the 32 bytes of its digest, each a u8, with no count. A reader
   ignores a record whose id is not the header's `content_id`.
2. u32, the host version: the version of a checkpoint's host part and of where tickwave's writer
   takes checkpoints (see Writing the record). A reader takes no checkpoint of a host version it
   doesn't run.
3. The analyses: a list of 1 to 64, each as its `[[decode]]` table gives it (ANNOTATIONS.md,
   "Decoding"), in the recipe's order with each analysis after every analysis it reads: of those
   left, the first the recipe lists whose inputs are all in the list comes next. So an input names
   an earlier analysis, and tables listed after what they read keep their order. Its label is left
   out, since it changes no result. Each is:
   - string, its id; string, its decoder; u32, the decoder's major version; u32, its output
     version; u32, its state version (DECODING.md, "Versions and state as data"). Ids are unique.
   - Its inputs: a list, in the byte order of their names, each: string, the input's name; then a
     choice: 0, a channel, then string, its name; or 1, an analysis, then u32, its index in this
     list, which is earlier.
   - Its settings: a list of each setting its decoder declares, in the order it declares them, as
     the analysis was bound with it. After them comes `pulse_at_least`, a time that the host adds to
     a decoder of the wire (DECODING.md, "Short pulses"), left out where it's 0. Each is string,
     its name, then a choice: 0, a flag, then bool; 1, a whole number, then i64; 2, a choice of
     names, then string, the name chosen; 3, a list of whole numbers, then a list of i64; 4, a time,
     then i64, the time in the analysis's ticks; 5, a decimal, then u8, its places, then i64, its
     value in units of its last place (0.5 with 2 places is 50).
   - Its summaries: a list of every item of its summary kinds that the pass closed, in order of
     id. Each item's start is a tick against the start of the item before it, the first's against
     0. A summary item that breaks a rule leaves its analysis without summaries, and the rest of
     the record stands.

   The analyses' summaries hold at most 2^20 items, fields and links in all. A reader refuses a head
   that holds more, so what it holds of the summaries stays bounded however few bytes they take.
4. The checkpoint frames: a list of `f` as the payload gives it, each: u32, the index of the wire
   analysis of the chain whose checkpoints it holds; then a list of its checkpoints, at least 1,
   each: `consumed`, a tick against the one before it in its chain, the first's against 0; u64, the
   edges its wire analysis took since the one before, or since its start for the first (see Writing
   the record); and u32, its decoded length. A chain's checkpoints come in consecutive frames, the
   chains in the order of their wire analyses, and its `consumed` ticks strictly increase. A frame's
   decoded length is the sum of its checkpoints'.

A chain is a wire analysis and every analysis that reads it, near or far, in the order of the
analyses. A frame names a wire analysis, one with no input from another analysis.

## Density overview

The density frame holds, for each analysis, how many of its items start where along the recording's
axis, a row at a time, so a view draws each row of the analysis's track zoomed out before anything
is decoded. A row is one its schema puts kinds in (DECODING.md, "Items"), and a track draws its
items in that row's lanes. Zoomed in past the overview's finest buckets, a view derives the window
it shows from a checkpoint instead.

Each row counts the items of its kinds that are not summary kinds three ways: the starts of those
with no parent, the starts of those with one, and its conditions, the items that closed incomplete
or hold a value not known. An item counts in the bucket that holds the axis tick its start maps to:
the first bucket for a start before tick 0, and the last for one at or past the length. A level of
shift `s` has a bucket for every `2^s` of the axis's ticks from tick 0, `ceil(length / 2^s)`
buckets in all. Bucket `j` of the level of shift `s + 1` holds buckets `2j` and `2j + 1` of the
level of shift `s`. The overview stores each count at its row's finest level alone, and a reader
adds pairs of buckets to make each coarser level. Each row states its finest shift, so a reader
builds its levels from the record, never the other way round. These levels are the record's: a
change to them is a new version of it.

A row's starts, both counts together, are what its track draws in that row, and its conditions
what it marks there. The starts of items with no parent, every row's together, are what tells a
view where items would crowd: a part lies within its item, so counting parts there would turn a
decoder that emits them to density sooner than one that doesn't.

It is a list of one entry for each analysis, in the head's order, each a list of its rows'
overviews, in order of row, each:

- u8, the row, as its schema numbers it;
- u8, the finest level's shift, from 0 to 62;
- a list of its counts, in the order above, each: u8, what it counts, 0 for the starts of items
  with no parent, 1 for the starts of items with one and 2 for conditions; then a list of the
  level's buckets that aren't 0, in order, each a u64, how many buckets of 0 come before it since
  the one before, or since bucket 0, and a u64, its count.

A count with no item is left out, and so is a row with no count, so an analysis whose kinds are all
summary kinds has none: a view draws it from its summaries. An entry with rows out of order or a
row twice, counts out of order or one twice, a count of anything but the three, a shift past 62, a
bucket past its row's level's last or a bucket's count of 0 leaves its analysis without a density
overview, and so does a row its schema puts no kind in that isn't a summary kind.

## Checkpoints

A frame's decoded bytes are its checkpoints' decoded bytes, back to back. A checkpoint holds what a
host restores of each analysis of its chain as it was between two of the host's steps, once the wire
analysis had taken its input up to `consumed`. Every analysis stacked on it had taken all that the
one it reads had given. A frame still under way isn't in it: its input lies from `consumed` on, so a
host reads it again. A checkpoint is a list of one entry for each analysis of its chain, in the
order of the analyses, each:

1. Its run, every tick against `consumed`: maybe ticks for its start frontier, its settled frontier
   and where it finished; its losses not yet settled, a list, each a tick for its start and u64 for
   its length, at least 1; and u64, how many losses it has had. A host restores the wire analysis's
   run as having taken its input up to `consumed`, with the edges the head gives its chain's
   checkpoints up to this one, summed. A stacked analysis's run has taken none.
2. Its items: a list of each item open at the checkpoint and each closed item that ends past
   `consumed`, each item's start against `consumed`.
3. Its recent ids: a list of the id of each closed item whose anchor is at or past its start
   frontier, the anchor against `consumed`, in order of anchor and then of id. The host refuses an
   item that opens again with one of them.
4. Its decoder's state: bytes, as its decoder wrote them (DECODING.md, "Versions and state as
   data").

A reader holds a checkpoint's items to the rules above and these: an open item's parent is an open
item of the same analysis, no more items are open than its schema allows, and no more recent ids
are held than the host holds. Its decoder makes a decoder from the state's bytes, or refuses them.
A checkpoint that breaks any rule, whose frame doesn't decode, or whose state its decoder refuses,
leaves its chain without checkpoints from then on. A reader fetches a checkpoint when a window
needs it, so it stops using the chain's checkpoints at the first that fails, decodes the chain as
it would without a record from then on, and says so. A window it derived from an earlier one was
exact. The summaries and the density overview still stand.

## Using a record

A reader runs the analyses its sidecar's `[[decode]]` tables give, through its own decoders. It
finds each in the record by its id, whatever order the tables come in. It uses an analysis's
summaries and density overview where the record holds that analysis, and each analysis it reads,
near or far, as the reader runs them: with the same id, decoder, major version, inputs and settings
once bound, and with its own decoder's output version. It uses a chain's checkpoints where the
record holds the chain's analyses, no more and no fewer, each as it runs them, with its own
decoders' state versions as well, and where the head's host version is its own. An analysis's
settings may differ from the record's in those its decoder declares output-only (DECODING.md,
"Settings"), where no analysis that reads it directly reads a field those settings name. The reader
then uses the chain's checkpoints, though not that analysis's summaries or density overview, nor
those of any analysis that reads it. It decodes a chain whose checkpoints it doesn't use as it would
without a record: a window at once, provisional, with the forward pass behind it (DECODING.md,
"Checkpoints and windows"). It says which, and why.

A view draws each row of an analysis's track zoomed out from that row's density overview, and
derives a window of a chain from the latest of its checkpoints whose `consumed` is at or before the
window's start. It holds the summaries as items of their analyses whatever window it derives, so a
label that reads a summary item through a link reads it at once.

`tickwave decode --check` takes a record as current for a recipe where a reader with tickwave's
decoders would use all of it: the record holds the recipe's analyses, each by its id, no more and no
fewer, whatever order the tables come in, with tickwave's output and state versions, its host
version and its version of the record. So reordering a sidecar's tables leaves a record current.
With `--full` it also decodes the recording again and compares the two results. A missing record, or
one that is not current, fails the check.

## Writing the record

`tickwave decode --record` runs the recipe's forward pass from the recording's start to its end,
keeping no items, with the host's default bounds. The pass keeps every item of a summary kind as the
item closes.

The pass goes by **steps**. A step reads the lines of one chain's wire analysis on from where its
last step ended, gives its decoder the edges, and gives each analysis stacked on it what comes of
them. It reads up to the tick after the next `n` at which one of those lines becomes known, changes
or stops being known. `n` is 256, or twice as many as the edges the host has at hand if that's more,
but no more than bring those to 65,537: one past the most a frame holds. The edges at hand are those
read and not yet taken, as below. Where some line isn't known the host has none, so `n` is 256. A
step reads a stretch in which nothing changes whole, however long it is.

A unit of **work** is one of two things:

- **An edge that the chain's wire analysis took.** The changes on one tick are one edge, whichever
  lines they are on. Where a line changes more than once there, they are more: the host goes through
  the tick's changes a line at a time in the order of the decoder's ports, each line's in the order
  it made them, and begins another edge with a change of a line that the last one changes already.
  An edge is taken with the frame that it's part of, or once the decoder's read lets go of it on the
  way to a frame. So these are no units: a change while one of the lines isn't known, and the edges
  of a frame that a gap or the recording's end cuts off, or that has too many.
- **An operation that the host admitted from one of the chain's analyses.** An item opened is one,
  and so is an item closed, by its decoder or by the host where its input is cut. Each field set and
  each link made is one. Elements added to a sequence are one, however many the decoder adds at
  once.

It counts every item the pass closes in the density overview, in its kind's row. A row's finest
shift is the coarser of two. The first is its chain's: the coarsest shift at which no 1,024 buckets
in a row take more than 2^18 units of the chain's work, which is the spacing of its checkpoints. So
a view zoomed in past it, a screen of columns each narrower than a bucket, derives its window at
about the cost of a checkpoint's replay. A step's units count in the bucket that holds the axis tick
the chain's wire analysis had taken its input to after it, and the shift is never finer than the one
at which the length takes 2^24 buckets. The second is the finest shift at which the row's counts,
together, have at most 2^21 buckets that aren't 0, which bounds what a reader decodes. Each row has
a budget of its own, so a busy row never makes a quiet one coarser. Where the overview would decode
past its limit, it coarsens the rows' finest levels, the finest first, until the overview fits.

It takes checkpoints of each chain whose decoders all write their state, and one of whose kinds is
not a summary kind. A chain whose items are all summaries, as a clock's are, needs none. It takes
one between two steps, once the chain has done at least 2^18 units of work since the one before, or
since its start. Replaying a stretch costs about the same for each unit, whatever the protocol, so
the work from a checkpoint to any window is about the same everywhere.

A checkpoint's `consumed` is the tick the wire analysis took its input to: every edge before it is
taken, and none after it. That is a tick past the last edge taken, or that edge's own tick where
more edges lie on it, and further where the last frame looked further along its lines. Where the
decoder is given each edge by itself, or its read looks for an edge and finds none, it is where the
last step's reading ended. It is past that of the checkpoint before, and the first's is past the
start: one due where the wire analysis has taken no input since waits for a step after which it has.
The writer takes none once the wire analysis has finished. It leaves out a checkpoint whose bytes
would pass 4 MiB, or that holds a tick or a base outside `−2^62..2^62`, and takes the next a full
2^18 units later, as after one it keeps.

It puts a chain's checkpoints in frames in order, a frame closing once its checkpoints' decoded
bytes reach 32 KiB, and at the chain's last. It compresses each frame of the record, the head's, the
density overview's and each checkpoint frame, whole, in one call, on one thread and with no
dictionary, at zstd level 19 with a window log of 17, which zstd lowers for a smaller frame. It
writes the content size and the content checksum, and leaves every other parameter at the level's
default. tickwave raises the host version when it changes a host's part of a checkpoint or where
checkpoints go: how far a step reads, what a unit is, the spacing, when a checkpoint is due or left
out, and the frames' size included. It raises it too when it changes how it picks the density
overview's finest shifts. So `tickwave decode --check` finds a record written by the old rule stale.

Nothing in the record depends on the time, the machine, threads, hash-map order, how the recording
is cut into blocks or tickwave's release, beyond its decoders' versions and the host version. So the
same recording, recipe and decoders give the same result, and the same libzstd gives the same bytes.
tickwave pins libzstd's version in its lock file. Its changelog notes a release that moves to a
libzstd that compresses these frames into other bytes: decoding a file that has no record then gives
other bytes for the same result.

Where the file already has a record that holds the result it would write, it leaves the file as it
is, byte for byte, whatever libzstd compressed that record. Otherwise it writes the record as
FORMAT.md, "Placement", says.
