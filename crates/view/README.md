# escapement-tickwave-view

This crate is the viewer's logic apart from the drawing, for a native renderer, and the web's reads
of a recording. It opens a recording, finished or still being written, and answers what a view asks
of it: each channel's pixel columns, single samples once there are few enough, the overview strip,
statistics over an interval, and the markers. It also has the web viewer's readouts with exact
digits, times, value scale, time axis and point probes.

```rust
use std::sync::{Arc, atomic::AtomicBool};

use escapement_tickwave_view::{Cache, Recording};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The bytes of a recording: here, a debug probe starting an SWD session.
    let bytes = std::fs::read("../../web/fixtures/identify-swd.tickwave")?;
    // The cache holds about 64 MiB of decoded blocks.
    let recording = Recording::open(Arc::new(bytes), Cache::new(64 << 20))?;

    for channel in recording.channels() {
        println!("{}: {:?}", channel.name, channel.kind);
    }

    // SWCLK's level at 377 ms, and its edges from there to 378 ms. Times are in ticks, which are
    // nanoseconds in this recording: `timebase` gives how many make a second.
    let swclk = recording.channel("SWCLK").expect("a channel named SWCLK");
    let cancel = AtomicBool::new(false);
    let (level, edges) = recording.edges(swclk, 377_000_000, 378_000_000, &cancel)?;
    println!("SWCLK starts at {level}, and has {} edges", edges.len());
    Ok(())
}
```

`edges` stops early, with an error, once another thread sets `cancel`. For what a view draws, ask
`Recording::query` for a window's columns instead (below).

## A recording and a query

`Recording::open` reads a finished file's trailer and footer, from any `Bytes`: a file, or bytes in
memory. Nothing else is read until a query asks for it. A channel's strip is decoded when it is
first drawn. A query reads only the index pages that place the blocks and overview blocks its span
covers, directory pages included. Where a channel has more than 64 gaps or breaks, its list is in
pages too: a query, statistics, `edges` and `index_at` read only the list pages their span needs,
and each block a query decodes is checked against the entries its own ticks need. `runs` and `known`
read the whole list.

A finished file's markers are read a range at a time. `markers` reads the annotation parts its range
meets and the bundle's hand-written file, and `try_markers` reads the same and says why they don't
read, where they don't. `markers_span`, and the extent with it, take their span from the parts
table, with no part read. `roles` gives the paint roles the sidecar declares, in order, and
`stored_view` its stored view (ANNOTATIONS.md, "Roles" and "The stored view"): both read the bundle
alone, or a host's sidecar. So does `overlays`, which gives the channels the sidecar overlays
(ANNOTATIONS.md, "Overlays"), each overlay's channels by index, leaving out any overlay that breaks
a rule. `paints` gives every annotation that paints over a span with a declared
role, from the parts the span meets, and a query's `MarkerQuery::paints` asks for those over its
columns. A query's `MarkerQuery::notes` asks for the window's markers as an annotation lane lays
them out (`NoteLane`). The lane takes those that meet the window, a span reaching in from before it
included, that lie on one of its channels or on every channel and have a label or paint nothing,
leaving out a generated one that a hand-written alias names (`notes::takes`). The page holds those
`notes::layout` places in a lane of the width and sub-lanes the query gives, in the lane's order.
Of a run of spans narrower than a unit, it keeps the last to start in each unit, so it holds at
most `sub_lanes` × (`width` + 3). Its `total` counts every marker the lane takes. Its `next` is
None: no query pages a lane. `notes::lane_x` gives the scale it was placed at. The answer's
`notes_anywhere` says whether any annotation lies on the lane's channels anywhere in the recording.
`Recording::try_notes` and `Recording::notes_anywhere` give the same two without a query, as a
still image asks for them; `try_notes` takes no cancel flag, as a window holds few notes, so a host
checks its own around the call.
A hand-written `ref` shows once every part is read, as `load_markers`, `marker_count`,
`markers_left_out` and a query's marker list read them, and `load_markers` says why they don't
read, where they don't.

`persistences` gives the persistence views the sidecar declares (ANNOTATIONS.md, "Persistence"),
each table's channels by index, leaving out any that breaks a rule. A `Persistence` comes only from
it: a host chooses among a recording's tables, and declares none of its own. `with_persistences`
gives a recording the tables of a sidecar its host read apart from it, as the browser's decode
worker does, in place of those declared before. `persistence::Fold` folds a table over a `Grid`, the
window from the anchor and the pixel rows it counts into, which `PIXELS_AT_MOST` bounds, so its
memory follows the view's size and not the recording's. `step` folds a batch at a time within a
`Budget`, reading the edge anchors' channels itself. `Budget::occurrences(n)` folds at most `n`
occurrences a step, and `.pixels(n)` stops a step after the batch that has drawn about `n` pixels.
Either bound at 0 still folds one occurrence a step where any can fold. The same occurrences fold
into the same counts whatever the budget, which sets only how many steps they take. A host that
steps a fold between its other work, as egui's viewer and the browser's decode worker do, bounds a
step's pixels by `STEP_PIXELS`. `needs` says what the host still owes it, and `give` takes it: the
span an `@<id>` names, the occurrences of the other anchors and the paint on a paint filter's
channel. `annotation_given` gives the parts the recording's own annotations hold, and `named_span`
the span of the annotation an `@<id>` names. `counts` gives a trace's count a pixel, `folded` and
`total` each anchor's occurrences, `values` an analog trace's least and greatest value over the
window, and `at` every trace's count at one pixel.

A query's `strip` and `fallbacks` ask for channels' columns over the whole extent, which a host
draws past `around` while a newer answer is on the way. Each comes with the parts outside `around`
of the columns `around` cuts, read again on their own (`StripAnswer::cut`). A finished recording
keeps the last eight it read, so a query asking the same channel in as many columns takes them again
without reading, and only their cut parts, which follow `around`, are read each query.

A channel this version can't read keeps its place and name as `ChannelKind::Unavailable`, and a
marker that names it is left out.

`Recording::live` reads a file a writer in the same process is still writing, through the writer's
`Snapshot`. `Recording::update` takes each newer snapshot, reading only what the writer added since
and decoding only the blocks it hasn't yet, and of the open block only what it gained since. Its
cost follows those, not the recording's length. Its length is the later of where the writer's data
ends and the writer's promise, so a heartbeat's promise moves it on with no new data. A digital channel
is known to its own promise or its last edge, whichever is later, as in the file cut there and repaired:
one behind the others has no level past that. A file cut off by a crash is `Error::Unfinished`; the format
crate's Recutter repairs it.

Index pages, decoded blocks and overview blocks go in a `Cache`, which a recording's snapshots
share. A query holds what it takes until it ends, so it decodes each block once, however many of
its channels, its strip and its statistics read the block, and whatever the cache drops meanwhile.

`Recording::sketch` draws a query from each channel's coarsest level alone: a finished file's
strips, which its footer holds. It reads nothing past the footer, so a host draws it first, while
the exact answer is on the way. It holds no single samples, statistics or markers. A channel
whose list is in pages is sketched from its header alone: without its gaps, breaks and lost
spans, its data running to the length.

A query's work follows what its window holds, not how long the recording is: a channel's runs,
gaps and lost spans are found by binary search, and each run's columns are worked out over the
columns it reaches.

For a reader that wants the samples themselves, as an export does, `Recording::each_sample` gives
each sample's value and its integer code over a range of indices, `index_at` the index at a tick,
`edges` a digital channel's edges, `edge_count` how many there are in a span, from the index with
only the blocks at its ends decoded, and `runs` and `known` where a channel's data lies. Every tick
they take and give is on the recording's time axis. A channel's source keeps its own ticks: `runs`
states an analog channel's samples in them, its methods place them on the axis, and `mapping` gives
the source's `m`, origin and the channel's offset, for a readout exact to the source's tick.
`shaping` gives how a stored channel was moved and where it keeps its source's data, in those ticks,
as its header states them. `title` and `meta` give the title and metadata the recording states, and
`sources` the sources it was converted from.

`Recording::moved` gives the recording with each listed channel moved along the axis by its ticks,
later where positive, read through the same bytes and cache, as the web's convert flow previews a
move (`web/src/shaped-source.ts`). Every per-channel read answers at the moved ticks: a query's
columns, edges, gaps, lost spans and samples, `edges`, `edge_count`, `known`, `runs`, `mapping`, the
statistics, and the probe's and the cursors' reads. A read of a span asks the channel's data over
the span moved back, and nothing is resampled. A move leaves a channel's source's ticks as they are.
A channel moved before tick 0 reaches below it, and `length` and `extent` reach the latest moved
end. An annotation moves with its channels where they all move alike, as `moved_with` has it: one that
measures a channel goes with that one, and one on no channel moves where every channel does.
`with_annotations_moved` takes how far each goes from you instead, as a merge's preview needs, where a
note goes with its recording and with the channels that aren't left out. A move replaces the one the
recording had, so `moved(&[])` reads it unmoved again.
`testdata/view/shaped.json` holds its reads to the web's.

A move of a whole number of a channel's source's ticks goes on the source's timeline, as the
recording Save writes keeps it: `mapping` gives it in the channel's offset, and the cursors'
timeline moves with it. So channels of one source moved apart by whole ticks still share a
timeline, and a decoder over them gives the same items and citations as the recording Save writes
with the same moves. Where a source's moves aren't all whole ticks but lie whole ticks apart, as a
merge's alignment of part of a tick puts them, the least of them goes in each channel's origin and
the rest on the timeline. Channels of one source moved apart by part of its tick share no timeline,
and a decoder over them is refused as it binds (the decode crate's `BindWire::Apart`). A recording
read moved places no decode record, since the record holds the channels where the file has them:
`decode_place` says so.

A time within one channel is counted in its source's ticks (FORMAT.md, "Sources"). The names that
hold one start with `source`, and `readouts::format_source_interval` and `format_source_rate` write
it, given the source's `m`. `mapping` works an edge's tick on the axis back to its source's, but
where one of the source's ticks lasts less than one of the axis's, two of them can share it: there
the reads that serve a figure give both, `edges_and_source` for a host's own.

`periods` gives a digital channel's periods over a span, as the web viewer's readout counts them:
how many, the least, median and most, and the running clock. It reads the span's blocks a group at
a time and never joins their edges, so a span of any length takes bounded memory, and it keeps a
count of at most 2,097,152 distinct periods. Past that, a span keeps its count, least, most and
mean, has no median and sets no pause aside. It says which span it read, the one asked for held to
the recording as it was then. It blocks while it reads, so a host calls it from a worker.
`readouts::PeriodCounter` counts the same from any edges handed to it in order, in two passes. No
period runs across a gap: `source_gap_ends` gives the ends of a channel's gaps in a span, each where
its level is known again, which `PeriodCounter::gap` takes with the edges, and `periods` gives the
gaps a span meets. `source_edges` gives a span's edges with those ends, as `readouts::period_stats`
and `readouts::measure_reading` take them, and `source_edges_along` those of a span of the channel's
source's own timeline, as a decoded item's is.

`Recording::query` answers a `Query`: a window in ticks, its columns, the channels drawn, the
statistics and the markers. Build it with `Query::new(window, columns)` and set the rest, the
markers from `MarkerQuery::default()`. Neither can be built as a literal outside the crate, so a
later version can add a field. The columns cover the window and one width either side, so a pan has
columns to draw while its own answer is on the way. A column takes the coarsest overview level no
wider than it among its channel's levels, or the samples and edges themselves below the finest. A
digital channel's columns read at most 2,097,152 edges, as the browser's rows do: where a finished
recording's index counts more, as a burst far busier than the rest of a long capture can hold, they
take the finest level until the window narrows enough. An analog trace draws no line across a break.
A column that touches a span the instrument lost is pale: the samples lost at a break, and those
lost before a channel's first sample and after its last. The extent reaches over those, so
statistics count them as time no sample measured.

`Recording::render_columns` reads one channel's window for a still image, as `tickwave render`
draws it. An image is drawn once, so it reads finer than a query, which has to keep up with the
reader. With `Oversample::By(k)`, a window that holds at most 64 × k edges or samples a column is
read from them, exactly. A busier one is read from the coarsest overview level with at least k
buckets a column, or the finest level where none has that many, and a bucket that straddles two
columns is split between them in proportion. `By(64)` is the default, and `By(1)` takes the level
a query takes. `Oversample::Exact` reads every edge or sample, however many, a block at a time.

For a probe, a digital channel the query draws also comes with two things. One is its edges, one
`SpanEdges` for each known span `around` meets, where its columns were read from the edges
themselves and there are no more of them than columns: a pulse is measured from them. The other is
its busy columns read from an overview alone (`Crowded`), and the bounds a column's buckets give,
worked out when a probe reads that column: a crowded pixel's edges, and its share of time high where
the channel is known throughout the column and its buckets. A strip, a fallback, a cut and a sketch
come with neither. The answer and the types in it are `non_exhaustive`: a host reads them and builds
none, so a later version can add a field.

A window that follows a recording as it is written asks for `Query::aligned` columns: each a whole
number of ticks, ⌈width / columns⌉, from tick 0, so every window as wide shares them. The window's
end moves on to the end of its column, and `around` starts on a multiple of a window's columns, two
windows back, so it moves a window at a time. `Recording::extend` answers such a query from the
answer to the one before it: it keeps the columns before the first tick the snapshots since then
changed, works out the rest, and gives exactly what `query` would, but for the fallbacks. It keeps a
digital channel's held fallback, over the extent it had, where what a host draws of it is as it was:
the extent starts where it did and still ends inside `around`, and nothing before `around` changed.
So a followed recording's lanes are not read over the whole extent at each snapshot. The strip is
worked out again, as it shows the extent growing.

`Recording::extend` also answers a query that isn't aligned where its window hasn't moved, as a
window the reader set doesn't move between snapshots: its columns sit at the same ticks. A writer
takes each channel's items in that channel's order, so one channel can lag the others: past a
channel's promise its columns are provisional. A channel changes from the earlier of its promise in
the snapshot before and the length then, or from the start of a gap reported since, which can lie
further back. It declines where it can't, and the caller then queries whole. It can't where the
query asks anything else; where the window moved back, or by more than its width, or at all where it
isn't aligned; where `around`'s start moved on; or where the answer is another recording's, or older
than the 64 snapshots whose changes a recording keeps. Every answer names the recording and snapshot
it was made from.

`Recording::statistics` counts each sample whose time covers part of the interval, one that starts
before it included, and weights its value by the time it covers there, exactly: the measured time
and an integer channel's sum are exact ratios of the axis's ticks, a phase or a stretch included.
Where every sample lasts the same whole number of the recording's ticks, it takes whole overview
buckets where it can. While a recording is
being written, a channel's overview reaches no further than its settled buckets, so the samples
after them are counted one by one.

## Cursors

A protocol decoder reads a recording through `cursor`. A digital channel's cursor gives its edges,
and where its level becomes known or unknown. An analog channel's gives its samples, where its
runs start, and the samples lost. Each comes in source order, with its source tick and its place
among the channel's items, a batch at a time up to a bound. A cursor resumes from that place, so
two edges at one tick of the axis are neither lost nor repeated.

`Merge` puts several channels' observations in one exact order, whatever their sources' mappings: it
orders them by exact time on the axis, not by rounded ticks. Observations from different channels at
the same exact time come out as one group, in no order, so a decoder that needs an order states its
own rule. Timer queries sample the channels at an exact time.

Cursors read through the recording's own reads and cache, so a block a decoder reads is one the
graph can draw from, and a channel's gaps or breaks in list pages are read a page at a time. A read
whose `Budget` doesn't `keep` leaves the blocks it decodes out of the cache, so a reader that passes
each block once, as a decode's forward pass does, crowds no other reader's out. A read that needs a
block such a cursor still holds takes it from the cursor, and keeps it. A cursor reads only the
recording it was made from; given another, a call returns `Error::OtherRecording`. On a live
recording, a cursor carries on across `Recording::update` and reports only what is settled: nothing
the writer can still add comes before what it has reported.

## A span at a time, over bytes fetched

A host that draws for itself, as the web's does, asks for a channel's data over a span: `edges` and
`edge_count` for a digital channel, `samples` for an analog or derived one, and `overview` for its
buckets at the coarsest level no wider than a column. Where a channel's gaps or breaks are in list
pages, `listed` gives those the span needs, read from those pages alone.

Every read is synchronous. A host that fetches a recording's bytes gives the recording a `Held`,
which keeps the ranges handed to it up to a bound, and makes each read a plan: `planning`, the read,
then `planned`. A read that lacks bytes fails, and `planned` gives every range it could tell it
lacked: a span's index pages together, then all the blocks they place. The host fetches those, hands
them in with `add` and reads again. A plan lets none of its ranges go, whatever the bound. Where a
read refuses what it was given, `refused` ends the plan in place of `planned` and lets go of what it
read, so that bytes that came wrong are fetched again.

`annotations` gives a bundled sidecar's annotations as far as the host has read them: a call adds the
annotation parts its span meets to the host's `PartsRead`, and answers with the lines of every part
there and the annotations of the hand-written file the host passes, the bundle's or an edit of it. A
`ref` and the hand-written file's problems wait until every part is read, which `complete` says.
`PartsRead` keeps its parts whatever the cache lets go, and a read that would take it past the bound
it was made with is refused.

`Recording::from_footer` opens a recording whose footer the host has read, with the most it may
decode from one frame, and reads nothing. Recordings can share one bound for what they decode:
`Cache::another_file` gives a cache for another file that shares this one's, and `resize` changes
it. An `overview` of more than 16 million buckets is refused, since a small file can claim any
number of empty ones.

## Modules

| Module | Ports | Holds |
| --- | --- | --- |
| `readouts` | `web/src/readouts.ts` | intervals, a source's own intervals, rates, periods, values, counts and sizes in bytes, with the digits their source carries, in exact arithmetic held to i128, a figure past it reading – as the web's does; `format_code` for an `int` channel's code, exactly; and a scale's marks, as its labels write them (`format_marks`) and as its accessible name says them (`format_marks_said`) |
| `time` | `web/src/time.ts` | a time written as ticks or as a decimal with a unit, to ticks; `parse_span` for a span `START..END`, both ends required |
| `scale` | `web/src/render/scale.ts` | an analog row's value range: its whole range, out to round steps (`rounded`); its limits, zoom, move and fit; and its marks, never on a step finer than the channel's resolution: where they fall (`range_marks`), where each one's label sits (`mark_places`), and the digits an overlaid trace's own scale labels its ends with (`edge_place`) |
| `axis` | `web/src/render/axis.ts` | the time axis's labelled ticks |
| `columns` | `web/src/render/columns.ts` | what each pixel column of a row shows, from edges, samples or overview buckets, and a digital column's edges and time high |
| `shade` | `web/src/render/shade.ts` | how a digital column with edges reads: the edges a density stands for, the band's opacity from the edge rate on one fixed scale, a lone edge's stroke, each level's rail from its share of the time, and each column's look: a stroke, or a run's band and rails |
| `probe` | `web/src/probe.ts` | the pulse around a tick, its figures, a crowded pixel's edges and share high with their figures, a channel's known span around a tick, an analog channel at a pixel, and the searches for a pulse's edges |
| `runs` | `web/src/source.ts` | which sample sits at or around a tick, where a sample's time ends, and a break's lost samples |
| `spans` | `web/src/source.ts` | where a channel's data lies, between its gaps or across its runs |
| `roles` | `web/src/roles.ts` | a paint role's look, field by field from the host's setting, held to a declaration's bounds, then its declaration, and for its colour its place; which role draws each stretch of a row; and where a dash's phase starts |
| `notes` | `web/src/render/notes.ts`, `web/src/render/fit.ts`'s `elide`, the lane's parts of `web/src/annotations.ts` | the annotation lane: which annotations it takes, in what order and with what text (an annotation's `number` value, then its label), where each note lies across the plot and in which sub-lane, a label cut to its room, the span a view shows an annotation over, and the one an inset shows it over (`inset_window`) |
| `overlay` | `web/src/render/overlay.ts` | overlaid channels: the rows a view lays out for the channels it shows, an overlay's value ranges and scale limits, shared or each its own, the resolution each trace is rounded and marked by (`resolutions`) and its whole range (`wholes`), a gesture on an overlaid row's scale (`zoom_each`, `move_each`), a trace's colour and dash by its place in the list, the neutral dashes' tokens and fallbacks, the length of a trace's swatch in the key, and where a dash cuts a trace drawn as its columns' bands (`dash_runs`). An `Overlay` comes only from `Recording::overlays`: a host chooses among a recording's overlays, and declares none of its own |
| `shape` | `web/src/shape-rules.ts` | the shaping editor's rules: the least further move that lands an edge of the rows being moved on another row's edge (`snap`), the part of a channel a trim keeps, inside its data and a tick long at least (`held_keep`), how far a key moves a grip or a trim bar (`key_step`), and where a channel's own move lands, on whole ticks of its source, as Save rounds a move (`on_source_ticks`) |
| `pairs` | `web/src/pairs.ts`, the words | every pair of two channels' edges: how many, the shortest and the longest, the median, how many a limit parts, and the edges in none. The browser reads them with this module too, compiled to WASM |
| `persistence` | `web/src/persistence.ts` | persistence views: the rows a view lays a table out in (`rows`), a pixel's shade by its share of the occurrences (`shade`), the most pixels a fold counts (`PIXELS_AT_MOST`), the key's and the pointer's words (`key_words`, `reading_words`), and the pixel ratio a fold's grid takes under that bound (`fold_ratio`). The role painting a channel at a tick (`paint_at`), the key's words while a fold waits (`waiting_words`) and small folds are held to the same cases, with no TypeScript port: the browser folds through this crate |

Each port takes the same inputs and gives the same outputs as its TypeScript module, and both are
tested against the cases in `testdata/view/`.

It builds for `wasm32-unknown-unknown` with its `live` feature off, given clang with the wasm32
target to compile libzstd. `live`, on by default, turns on the format crate's encoder, which holds
the `Snapshot` of a recording a writer in the same process is still writing.

Opening a recording, each query and sketch, each channel drawn, the strip, statistics, every block
decoded, and every page, list, strip, bundle and annotation part read are `tracing` spans at
debug level, so a host's subscriber shows where a view's time goes.

`examples/synth.rs` writes a recording with V and I samples, a range flag, `under_range` and DIO
lanes, as verge's energy captures have when they record DIO pins, and `examples/timing.rs` times
opening one and a view's queries of it. With `--trace FILE` it writes every span as a Chrome trace,
and `--view` and `--how` run one case alone for a profiler.
