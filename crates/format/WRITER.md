# tickwave's writer

[`FORMAT.md`](../../FORMAT.md#writing) says what any writer of a recording does. This says how the
one in this crate, `writer.rs`, does it: what a caller can rely on, what it refuses, and what it
costs. Another writer can do all of this in its own way.

## Output

It hands its output to the caller as bytes, and counts every offset it writes, in rows and pages,
from its first output byte, so the caller writes the output from the start of the file.

## Order and promise

It takes each channel's items in that channel's order, and refuses an item before the start of its
channel's open block. A promise, `promise(before)`, says every item of every channel before axis
tick `before` is in; `promise_channel(c, before)` says it of channel `c` alone. It refuses an item
before the latest promise to its channel. A channel's open block closes once its items before the
latest promise to it and to its partners reach the target size, counting the gaps it has taken that
end before that tick at 17 bytes each. Those items go in the closed block, and those at or after
that tick stay in the open one. A derived channel's operands are partners: they close their blocks
together, at one tick. So a producer can write a channel ahead of what it has promised, as a probe's
samples come ahead of the pin edges that lie among them. Without a promise, a block closes only at a
flush or the finish. Promises and flushes go forward: each is at or after the one before, so every
block a writer closes before a flush ends at or before the flush's tick, which repair relies on. A
promise to one channel can close its block ahead of the others, so the writer refuses a flush at a
tick before the end of any block it has closed. The encoder holds some of each channel's items at a
time. It gives the writer those before one tick, a channel after another, and promises that tick. So
its blocks close a little past the target, and a sparse channel's one block at the finish.

A recorder with many of a channel's edges at hand gives them to `edges(c, ticks)`. The file is the
one `edge` would write for each of them in turn, and it refuses what `edge` refuses, with the edges
before that one in. It costs a fraction of the single calls, except in a writer that promises with
each item, where it makes them.

`channels()` lends out the digital channels, each with the same `edges`, for a recorder to fill side
by side on threads of its own. Once they are given back, the next promise closes the blocks they
filled, and the file is the one a single thread would write. A lent channel can't close a block, so
it refuses an edge past the 4 MiB one holds, and the edges it takes promise nothing.

## Limits

Its target is at most 2 MiB, half the most a block can hold, 1 MiB unless it is given another. It
refuses an item that would take a channel's open block past 4 MiB where the block can't close first:
where closing at the latest promise to the channel and its partners would still leave too much,
because the items lie at one axis tick or no promise has come past them. The producer then promises
or flushes, and the item can go in. A flush always closes at its own tick, so a flush never meets
this limit. It refuses a sample of a derived channel's operand that would leave more than 4 MiB of
that operand's samples, in its coding, waiting for the other operand's: an operand can run ahead of
its partner by at most that much.

## Copied blocks

`copy_block(c, span, frame, decoded_length)` takes a block of channel `c` whole from another
recording of the channel's source, for a merge. The frame goes in as the block's payload as it is,
so neither the level nor the target applies to it. The writer decodes the frame and takes its items
as it takes any channel's, so the content id, the overview and every check are what the items would
give. The open block closes at `span`'s start, and the copied block at its end. A gap goes in before
the block that lists it, and a run before its first sample. So a block that lists a gap ending after
its first edge, or holds a run starting after its first sample, has to go in as items: the writer
refuses the first, and can't tell the second, whose samples would go on the run before. The encoder
refuses both. It copies the blocks it is given for a channel as the ticks it promises come to them,
and copies no item between them. A merge gives it a channel's blocks where the channel isn't cut,
stretched or moved by part of one of its recording's ticks, holds no gap or break, and its
recording's ticks are a whole number of the merged recording's.

## Flush

`flush(before)` promises `before`, closes at `before` every channel's open block that holds an item,
or the end of a gap it has taken, before it, and then writes one known-through record at `before`,
after every block record that flush closed. Items at or after `before` stay in the open blocks. A
channel with nothing before `before` in its open block writes no record; the known-through record
says it holds nothing new before `before`. A flush at the latest known-through tick writes nothing.
A live recorder flushes at least every second and syncs the file to disk after each, so how often it
flushes, and the compression still pending, bound what a crash loses.

## Compression

It compresses blocks at the level it is given, and overview blocks at zstd level 3, whatever that
level is. Annotation parts are compressed at the level it is given, strips and the annotation bundle
at the finish. By default the compression of every other frame is spread over the calls after its
record is made, on the caller's thread. A frame is cut into slices of 8 KiB of decoded bytes from
its start, or of 32 KiB in a block of edges of more than 128 KiB. While any frame is pending, every
call, `take_output` included, compresses the next slice, and the frames after it while they fit in 8
KiB together, so no call does much work however large a block is. `edges` and `samples`, which take
many items in one call, compress a slice for each of them, as single calls would, so no more waits
after them than after those. Each slice ends a zstd block inside the frame, so the frame's bytes
depend on the data and the level, never on how the calls fall. Its records leave in file order: a
record waits behind the frames before it, so a flush's known-through record leaves only after the
bytes of that flush's blocks. A closed block reaches the output within one call for each slice still
to compress of the frames up to and including its own, and for a block of edges one more for each 32
KiB. A ready-made option compresses on other threads instead, channels in parallel, and gives the
same bytes. A digital channel's edges are coded there too: the channel goes on in a second list, and
gets the first back once it is coded. A block that closes before then is coded by the call that
closes it. `finish` compresses whatever is still pending.

A block of edges is compressed twice, and the shorter frame is written: once at its level, and once
with matches of 20 bytes and up alone and the other bytes coded by how often each comes. The second
is a small part of the work, and it wins where the intervals are as random as they look, as a data
line's often are. From level 18 on, a block of edges in long slices is searched as levels 16 and 17
search, which takes a fraction of the work and makes files of real traffic smaller.

## Memory

It holds each channel's open block, at most 4 MiB; for a digital channel, a list of its edges, 8
bytes each, and with compression on other threads a second one; each table's open pages at each
depth (at most 4,096 entries each) and the top index's entries; each overview level's open block and
open run with their sums; each derived channel's waiting samples, at most 4 MiB; each generator's
lines since its last annotation part, under 64 KiB and one line; each channel's gaps whose blocks
are still open, at most 4 MiB of them; the frames waiting for compression; and the content id's
running digests. Each of those is bounded whatever the recording's length, so a month-long recording
holds a few open pages of index, not every block's row, gap or annotation. Some fill slowly: a
coarse level's open block over days, a directory's open page over months, so the writer's memory
rises toward that bound for a long while.

## Gaps and runs

It writes a run's record with the run's first sample, so it leaves out no run. It hashes a gap, and
adds it to its list's open page, once the channel's block that holds the gap's `to` closes. It
refuses a gap that would leave more than 4 MiB of gaps waiting, at 17 bytes each, as it refuses an
item past its limit; the producer then promises or flushes. So no block it closes lists more gaps
than a reader takes behind a page (FORMAT.md, "Limits"). At the finish it hashes a gap still waiting
unless the channel's end leaves it out, and refuses an end that would leave out a gap it has hashed.

## Annotations

It writes a generator's annotation part once that generator's lines since its last part reach 64
KiB, after the record whose line takes them there. Before a line that would take them past 4 MiB, it
writes the lines it holds as a part first. At the finish it writes each generator's rest, then the
bundle record, whose hand-written file includes the generator files. It doesn't check a generator's
ids for duplicates. Nothing it does at the finish reads back what it wrote.
