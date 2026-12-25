# How tickwave works

A logic capture can hold hundreds of millions of edges. tickwave opens one in a web page, shows all
of it at once, zooms to a single edge, and decodes any moment of it, without reading most of the
file. This page is about the four ideas behind that: summaries at every scale, an index at the end
of the file, decoders that read each other's items, and checkpoints.

Each figure here draws a real recording, and you can take hold of it. On GitHub the figures are
stills, and each leads to the live one. [The recording format](../../FORMAT.md) and
[Decoding](../../DECODING.md) are the exact accounts.

## Drawing 200 million edges

This is the clock of a real capture: 29.5 seconds of cJTAG, 200,733,032 edges. A screen has about a
thousand columns to show it in, so most of those edges can never be seen one by one. What a column
can show is that the wire was changing, how fast, and how much of the time it was high.

So a recording keeps those two numbers, worked out ahead, for every bucket of time: once in fine
buckets, again in buckets 16 times as long, and so on up. A view is drawn from the coarsest buckets
that are still no wider than a pixel column. Zoom in, and watch the buckets under the marked column
grow, until one outgrows it and the drawing drops to the level below.

[![The clock's trace over 29.5 seconds, twelve of its pixel columns enlarged to show the buckets each covers, and a chart of how many numbers a view reads at each zoom: a sawtooth that stays low while the edges in view climb to 200 million](img/how-it-works/drawing-day.webp)](https://escapement-project.github.io/tickwave/docs/how-it-works.html#figure-drawing)

The green line is why drawing stays quick. A column covers between 1 and 16 buckets, or a couple
more where they straddle its sides, so the work follows the width of the screen and not the length
of the recording.

The last step is different. Below the finest level, the reader takes the edges themselves. A writer
picks that level so that its buckets hold about 64 edges each on average, which keeps this step
small too. It's an average over the whole recording. This clock sped up near its end, so its buckets
there hold more. [Overview](../../FORMAT.md#overview) has the levels and how a bucket is stored.

## Fetching only what a view shows

The same recording is 13.3 MB. On a page, that file is somewhere across a network, and a reader who
glances at it shouldn't have to wait for all of it.

A recording is written from start to end, so what's in it is only known at the end. That's where the
index goes, beside the coarsest level of every channel. A viewer's first request is for the file's
last 32 KiB, with no need to know how long the file is. That one answer holds this recording's index
and a first, coarse picture of all of it.

Everything else is in small blocks, compressed one by one. To zoom in, the reader looks up which
blocks hold the time in view at the level it wants, and asks for those byte ranges alone. In the
figure, each range that was asked for is joined to the stretch of time it holds. Each wire has a
colour, and a lane of the file: the clock, TCKC, takes 72% of it, and SWO only 0.3%.

[![Three wires of the recording, each in its own colour, and under them the file from its first byte to its last, with a lane for each wire's bytes, and the few ranges a view asked for picked out and joined to the time they hold](img/how-it-works/fetching-day.webp)](https://escapement-project.github.io/tickwave/docs/how-it-works.html#figure-fetching)

Drawing the whole recording across 1,600 columns takes 36 KB, 0.3% of the file. Zoom in, and the
ranges spread along the file. Each channel has blocks of its own, so a view pays only for the
channels it shows.

A large index is itself in pages, so a view of a new place can take two round trips: one for the
index's page, and one for what it points to. The reader also takes a view's width on either side,
which is why a short pan asks for nothing. Ranges within 512 bytes of each other share a request, as
the bytes between them cost less than another trip.

## Decoders that read each other

A protocol is often several, one on top of another. A debug probe reading a target's memory sends
SWD transfers. Some of those are accesses to a debug port, as ADIv5 defines them, and some of those
accesses, through a memory access port, are reads and writes of memory.

tickwave has a decoder for each. SWD's decoder reads the wires and gives transfers. ADIv5's never
sees a wire: it reads the transfers, and gives accesses. MEM-AP's reads the accesses, and gives
memory reads and writes. A decoder keeps in mind only what its own layer needs. Slide along the wire,
and watch each one wait for the one above it.

[![Two wires, SWCLK and SWDIO, with rows under them for SWD's transfers, ADIv5's accesses and MEM-AP's memory reads, and what each decoder holds at that moment](img/how-it-works/stack-day.webp)](https://escapement-project.github.io/tickwave/docs/how-it-works.html#figure-stack)

Two things here are invisible on the wire. A read of memory gets its value in the *next* transfer,
so an access stays open until that one ends. And the later reads carry no address at all: the target
steps it by 4 after each, because of a setting written milliseconds earlier. A layer that only
remembers such things can stay small.

Each item keeps links to what it was made from. Select one in the figure to follow them back down to
the bits. The viewer does the same with a decoded item, and
[Writing a decoder](../../DECODING.md#writing-a-decoder) shows how one is made.

## Decoding from the middle

Drawing and fetching can start anywhere in a file. Decoding can't, quite. What a transfer means can
depend on something said long before, so a decoder that starts in the middle has missed it.

The sure way is a pass from the beginning. This recording has 6,791,956 edges, and tickwave does run
that pass, in the background. On its way it leaves a checkpoint every 100,000 edges, or further
apart where a long recording's would take too much memory. Each is a copy of what every decoder in
the stack had in mind at that moment. To show a window, the decoders start from the last checkpoint
before it, and take only the edges since.

Drag the window ahead of the pass, where there's no checkpoint yet, and the decoders start with
nothing in mind. SWD's transfers come out the same, since each says all it needs. Which register an
access is of isn't known, so ADIv5 writes a question mark there, and MEM-AP can't tell which
accesses reach memory. When the pass gets there, the window is decoded again, exactly.

[![A recording's length with a mark at each checkpoint, a flag at the last one before a window, and that window enlarged: its two wires, and the items three decoders made of them from the flag on](img/how-it-works/jump-day.webp)](https://escapement-project.github.io/tickwave/docs/how-it-works.html#figure-jump)

A recording can also carry its checkpoints with it, in a decode record. Then every window is exact
as soon as it's opened, and there's no pass to wait for.
[Checkpoints and windows](../../DECODING.md#checkpoints-and-windows) has the rules, and [Decode
record](../../FORMAT.md#decode-record) what a file holds.

## Where the figures' data comes from

The recordings are gcc-oscan1-probe-rs and gcc-swd-reads, from the Escapement Project's
[mculink-recordings](https://github.com/Escapement-Project/mculink-recordings), under CC BY 4.0. The
figures carry cut-down copies: overview levels and a few short stretches of edges from the first, and
decoded items from the second. tickwave's own reader and decoders made them, with
[`web/scripts/how-it-works.ts`](../../web/scripts/how-it-works.ts). That script also checks that the
fetching figure asks for the same bytes as the real web reader. Where a figure simplifies something,
it says so under itself.
