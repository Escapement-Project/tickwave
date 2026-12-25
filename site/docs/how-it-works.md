# How tickwave works

A logic capture can hold hundreds of millions of edges. tickwave opens one in a web page, shows all
of it at once, zooms to a single edge, and decodes any moment of it, without reading most of the
file. This page is about the ideas behind that: summaries at every scale, and an index at the end
of the file.

Each figure here draws a real recording, and you can take hold of it. On GitHub the figures are
stills, and each leads to the live one. [The recording format](../../FORMAT.md) is
the exact account.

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

## Where the figures' data comes from

The recording is gcc-oscan1-probe-rs, from the Escapement Project's
[mculink-recordings](https://github.com/Escapement-Project/mculink-recordings), under CC BY 4.0. The
figures carry cut-down copies: overview levels and a few short stretches of edges. tickwave's
own reader made them, with
[`web/scripts/how-it-works.ts`](../../web/scripts/how-it-works.ts). That script also checks that the
fetching figure asks for the same bytes as the real web reader. Where a figure simplifies something,
it says so under itself.
