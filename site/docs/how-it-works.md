# How tickwave works

A logic capture can hold hundreds of millions of edges. tickwave opens one in a web page, shows all
of it at once, zooms to a single edge, and decodes any moment of it, without reading most of the
file. This page is about how.

The figure here draws a real recording, and you can take hold of it. On GitHub it's a still that
leads to the live one. [The recording format](../../FORMAT.md) is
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

## Where the figures' data comes from

The recording is gcc-oscan1-probe-rs, from the Escapement Project's
[mculink-recordings](https://github.com/Escapement-Project/mculink-recordings), under CC BY 4.0. The
figures carry cut-down copies: overview levels and a few short stretches of edges. tickwave's
own reader made them, with
[`web/scripts/how-it-works.ts`](../../web/scripts/how-it-works.ts). Where a figure simplifies something,
it says so under itself.
