# escapement-tickwave-egui

This is tickwave's native renderer, which draws a recording with egui, through the view core. A
`Graph::new` draws one analog trace using the host's `ViewState::y`. Use `Graph::traces` to draw
several analog or derived rows, each with a `TraceState` for its own scale. Digital lanes share
the same time axis, and `Graph::lanes_only` draws them on their own. A `Strip` draws the first
trace over the whole recording. Both widgets draw what a `Viewer` answers.

## Adding it

The crate isn't on crates.io, so depend on it by git, at a release's tag:

```toml
[dependencies]
escapement-tickwave-egui = { git = "https://github.com/Escapement-Project/tickwave", tag = "vX.Y.Z", features = ["decode"] }
```

It draws with egui 0.37, so you build against that egui too. The `decode` feature adds protocol
decoders' rows, and the shelf that lists what a recording holds ([Decoding](#decoding)). The `article`
feature adds a view to put in your app's own text ([A view for reading](#a-view-for-reading)). The
`live` feature, on by default, follows a recording a writer in the same process is still writing ([A
recording being written](#a-recording-being-written)). If you only open finished files, leave it out
with `default-features = false`. The `face` feature adds a palette in the Escapement Project's desktop
face ([The palette](#the-palette)); without it the crate depends on none of the project's tokens
or fonts.

This program shows one recording, its analog channels as traces and its digital ones as lanes. It
needs `eframe` 0.37 beside this crate:

```rust no_run
use std::path::Path;

use eframe::egui;
use escapement_tickwave_egui::view::ChannelKind;
use escapement_tickwave_egui::{Graph, Palette, TraceState, ViewState, Viewer};

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1).expect("a recording's path");
    let mut state = ViewState::default();
    let mut opened = None;
    let options = eframe::NativeOptions::default();
    eframe::run_ui_native("A recording", options, move |ui, _| {
        let (viewer, traces, lanes) = opened.get_or_insert_with(|| open(ui.ctx(), path.as_ref()));
        let palette = Palette::from_visuals(ui.visuals());
        let graph = Graph::traces(viewer, &mut state, &palette, traces).lanes(lanes);
        egui::CentralPanel::default().show(ui, |ui| ui.add(graph));
    })
}

fn open(ctx: &egui::Context, path: &Path) -> (Viewer, Vec<TraceState>, Vec<usize>) {
    let viewer = Viewer::open(ctx, path).expect("a finished recording");
    let (traces, lanes): (Vec<_>, Vec<_>) = viewer.recording(|r| {
        let analog = |c| matches!(c, ChannelKind::Analog | ChannelKind::Derived { .. });
        (0..r.channels().len()).partition(|&c| analog(r.channels()[c].kind))
    });
    let traces = traces.into_iter().map(TraceState::new).collect();
    (viewer, traces, lanes)
}
```

## A view for reading

If your app explains something, the recording can stand in its text, as it does in a web page with
`<tickwave-view>`. Turn on the `article` feature and keep an `Article` for as long as you show the
recording:

```rust no_run
use eframe::egui;
use escapement_tickwave_egui::Article;

fn main() -> eframe::Result {
    let mut opened = None;
    let options = eframe::NativeOptions::default();
    eframe::run_ui_native("A probe's first words", options, move |ui, _| {
        let article = opened.get_or_insert_with(|| {
            Article::open(ui.ctx(), "attach.tickwave").expect("a finished recording")
        });
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("The probe starts by asking the chip");
                article.link(ui, "who it is", "dpidr-read");
            });
            article.figure(ui, "dpidr-read");
            article.show(ui);
        });
    })
}
```

`"dpidr-read"` is a citation: the id of a note in the recording's sidecar, or that of a decoded item, such as
`swd/transfer/377095057`. To get an item's, right-click it in the view and choose Copy its citation. If a
citation names nothing, the page says so in its place.

`link` underlines a phrase of your text. Point at it, or reach it with Tab, and a small figure of what it
cites drops beside the words. A press goes there in the view and scrolls your page until it's in sight.
Where you don't show the view at that moment, `Linked::away` says that it was pressed, so you can.

`figure` puts such a figure in the text itself: the note's words, its channels, a decoded item in its
decoder's row, and what the note measures. It's laid out once it has been read, and keeps its height
from then on, so your text moves down for it once.

`show` draws the recording with the rows and the stretch that its stored view opens it with, and a card
under them that says what is selected. It's as tall as what it shows; with `Article::height`, its rows
scroll in the height you give. The wheel scrolls your page, and only moves the plot once the reader has
pressed it. `go_to` takes a citation from your own code, and `set_window` and `set_cursors` place the
rest.

A figure and a link can come without the view, and a page can hold several articles. Each opens its
file twice, once to draw and once to decode, and lets go of both when you drop it. `Article::open`
gives an error for a recording that is cut off or still being written, whose `Display` says so in words
for a reader. `Article::of_bytes` takes a recording you hold in memory, and a sidecar in place of its own.

The view has an Open in tickwave button where something can open the recording: the app, if it's beside
your program or on `PATH`, or else tickwave's Open page, if you give `Article::address` where the
recording is on the web. `open_in_tickwave(false)` leaves the button out.

It draws in your egui theme's colours unless you give it a [`Palette`](#the-palette). The reference decoders
come with the feature, and `Article::decoders` puts others in their place. If the sidecar asks for one that
isn't among them, the view goes without its rows, and what cites its items says why. `Article::problems`
has what else of the sidecar couldn't be used.

The feature adds about 8.5 MB to a stripped release build. On x86-64 Linux the program above comes to
33.4 MB, and the one before it, with only a graph, to 25.0 MB. The reference decoders are 1.2 MB of that.

`examples/article` is a page of text around a recording:

```sh
cargo run --release -p escapement-tickwave-egui --features article,face --example article
```

## Rows

The traces come first, then the lanes, unless `Graph::order` gives the channels' order: then the
rows follow it, analog and digital interleaved, and those it leaves out come after. A host may
give its whole order of channels, since a channel without a row is passed over, as the native
viewer passes the stored view's.

Each row has a handle on its lower edge in the names column, drawn as a short bar. Drag it to set the
row's height. While the pointer is on it, the bar is longer and in ink, and the edge shows across the
row. With the handle focused, ↑ and ↓ move the edge 4 points, or 16 with Shift; Home and End give the row the
least and greatest height it can take; and Enter or a double click gives it its default. AccessKit
reads the handle's height with those bounds. A lane takes 24 to 400 points and is 24 until set; a
trace takes at least 40. The heights live in `ViewState::heights`, by channel, and one for a channel
the graph has no row for is passed over.

A graph whose height is fixed fills exactly that height: one given by `Graph::height`, or the space
left, which its traces take up. There, the traces share what the lanes leave in proportion to their
heights, an unset trace taking an equal share. A trace's handle trades height with the row below it,
so the total holds, and a last trace has none; a trace's default is an equal share. A lane's handle
sets that lane's height, as far as the traces can give down to their least heights, and the traces
take up the difference. Where the traces at their least leave the lanes less than their heights,
the lanes give way, each in proportion to what it holds above 24, down to 24 points. They take
their heights again as the graph grows. A handle moved while they give way keeps each lane at the
height it is drawn. A graph with no trace and no height given is as tall as its rows, and a handle
makes it taller or shorter.

`Graph::grips(false)` leaves out what's drawn in the names column for the pointer to drag: the handles'
bars, and the dots by a name whose row can move. The buttons beside the strip of `Graph::overview` go
too. They still take the pointer. The native viewer does that for the frame it takes a picture of. The
`grip` module draws the same bar on a host's own edges, such as a panel's.

A graph in a scrolling area that shows less than its height keeps its time axis at the foot of what
shows, and the strip for the cursors' flags at the top. The rows scroll between them.

`Graph::names_column(true)` arranges a graph as tickwave's own viewer has it, and `Graph::decoded`
always draws so. The time axis and the lane of notes lie over the rows and stay in sight while those
scroll. The names stand in a column 232 points wide, or two fifths of a graph too narrow for that.
There each row reads what its channel does at the pointer, and the column's corner gives the time. A
name gives way to its reading, and the pointer resting on a name that's cut shows it whole. A wire's
path through a simulator's scopes, as `top.i2c.scl`, is cut at its start, and `controls::cut_name` does
the same for a name of yours. The key of who drives a wire stands under the wire's name, where a decoder or the sidecar paints it and
they don't all look the same.

In that column, a grip before a name moves its row among the others, by a drag or by the up and down
arrows while the grip has the focus. The graph keeps no order: `Shown::rows_moved` says which
channels moved and before which, and the host changes what it gives `Graph::order`. A row that's
dragged moves as it passes the middle of its neighbour, and Escape puts it back. Moved rows slide to
their places over 150 ms, or are there at once with `Graph::motion(false)`.

A channel shows under the name you give it with `Graph::names`, else under its recorded one without the
scopes that all of the recording's channels share: `testbench.board.i2c.scl` can be `i2c.scl`. The
pointer over it, a screen reader and what is copied have the whole name. For words of yours beside the
graph, `Viewer::names` gives both, and a `ChannelSheet` takes them.

`Graph::kept` keeps the first channels of `Graph::order` at the top, where they stay in sight as the
others scroll under them. A decoder stays there with all its rows. A row then moves only among those
kept or among the others. Where the kept ones would take over three fifths of what shows, they scroll
with the rest. `Shown::rows` and `Shown::row_of` say of a row whether it's kept, and `Shown::rows_from`
is where the others come into sight.

To move rows from a menu or a sheet of your own, ask `Shown::place_of` for the place of a channel's row.
`Place::ways` has what can be done with it now, up, down, and to the top or back, each with its words. The
reader's choice is a `Placing`, for you to make in the order you keep.

`Graph::name_buttons` makes the names buttons, and `Shown::name_pressed` says which was pressed. With the
`decode` feature, a `ChannelSheet` drops a sheet down there: the whole of the channel drawn small, how far
its values go or how many edges it has, and under that what can be done with its row. `ChannelRow::of`
gives the row. Fill in what is yours to know, such as whether the channel can be taken out, and make the
`RowWay` the reader asks for. `ChannelRow::entries` is the same list for a menu of yours.

`Graph::overview` draws the whole recording in a strip over the time axis, as wide as the plot, in a
graph arranged like that. The window is a raised piece of it, never narrower than 10 points, and two
curves join its ends to the plot's. Fine upright lines show how much happens on the digital channels
in view, each as high as the logarithm of its edges, and the first trace draws as a line above them. Both
come from the recording's overviews. The strip's drawing is kept until its size, its colours, its
marks or the recording changes, so a pan draws only what moves with the window again.

You give it an `Overview` each frame: `errors`, the ticks to mark along the strip's foot; `searched`, how far
the search for them has come, with the rest hatched; `quiet`, how long nothing has come of a recording still
being written; and `leads`, whether there is a window to go back to or forward to. Two buttons beside
the strip go there, and a third shows the whole recording. The graph keeps no windows itself:
`Shown::goes` says which way the reader asked to go, and `Shown::target` is the window the graph is
going to, for your `present::trail::Trail`. The native viewer does both.

`Shown::corner` is what the names' column has beside the strip: `name`, left of the strip and as tall,
and `lane`, under it past the three buttons. A viewer can put the recording's name there, with what is
done with it. The graph stays out of as much of the lane's right end as `Overview::keeps` says.

A recording still being written leaves room ahead of it at the strip's right end, with a dot where it has
got to and Follow, which keeps the window at the end or lets it go. The strip spans at least the time that
`Window::Follow` first shows, so the recording's end goes on across it until it has that much. Then the end
rests, and what came before draws together. The dot breathes unless `Graph::motion` is off. When nothing has
come for a while, say so with `Overview::quiet`: the strip counts it there in place of Follow, and
`Corner::quiet` is the line under the count, for a way out such as the native viewer's "Repair a copy".

`Graph::lanes_fill` gives the lanes a height to grow into. Those the reader hasn't sized share what
the rows leave of it, as much each as an unset trace, up to 84 points. A handle moved then keeps the
lanes over it at the height they are drawn.

`Graph::least_height` gives the least the graph draws at: its rows, each lane at 24 points where
the graph's height is fixed, the head bands of a shaped graph's groups ([Shaping](#shaping)), the
time axis, the key, the strip for the cursors' flags in a graph that has cursors, and the lane of
notes where it shows.

A channel this version can't read (FORMAT.md, "Unavailable channels") among the lanes keeps its
row, with its name and "unavailable to this version", and draws nothing.

## Overlaid rows

A recording's sidecar can overlay its analog channels ([ANNOTATIONS.md,
"Overlays"](../../ANNOTATIONS.md#overlays)), and the graph draws the traces of each overlay it
shows in one row, at the place in the rows' order of the earliest of them. They have no rows of
their own, and an overlay with fewer than two traces shown is a channel's row as any other.
`Graph::overlays` says which overlays draw. None, the default, draws every one the recording
declares (`Recording::overlays`), `Some(&[])` draws none, and a list of some of the declared ones
draws those. The view core's `Overlay` has no public constructor: a host chooses among the
overlays a recording declares, and declares none of its own.

The traces draw in the overlay's order, each over the ones before it. A trace takes the palette's
colour for its series where it names one (`Palette::series`), else its own colour from the
sidecar, on the palette's face, else one by its place in the list: the first trace takes the
trace's colour, as a channel's row does, and every later one `ink_2`. Its dash is the sidecar's,
else solid in the first place and in the second to fourth a pattern that means only its place
(`Palette::dashes`, else the view core's own). Where any trace lost data, the row is shaded once.

The names column gives the row's label, else its traces' channel names joined by " / ", then a
key: each trace's swatch, a whole period of its dash and at least 18 points long, and its name.
Traces on one scale share the row's marks. Under scales of their own, each trace marks its range's
two ends, stacked beside its swatch, and the column keeps room for the widest of them, so nothing
moves as the values change. The row is never shorter than its names column needs. Its height lives
in `ViewState::overlay_heights`, by the first channel in the overlay's list, so it holds whichever
of the overlay's traces show.

With `Graph::names_column`, each trace has a line of the column instead: its swatch, its name and what
it reads, under the row's label where the file gives one. The first trace's scale stands beside the
row. Under scales of their own, the second one's stands at the row's right, and of more than two, that
of the name pressed last (`ViewState::overlay_right`).

`Graph::shares` lets the reader choose which analog channels share a row, in a graph with
`names_column`. A row let go by its grip over the middle of another joins it, a × at each name but the
first gives that channel its row back, and `ChannelRow` offers both. `Shown::share` says what was
asked, or `RowWay::Share` where it was an entry. The graph changes nothing itself: `present::one_row`
turns it into the edits of the sidecar's tables, and the rows follow once the recording has them.

The probe reads every trace the row shows, each on a line of its own in the list's order: its
swatch, its name, and its value or range as a channel's row reads it, or "–" where it holds none.
A spot in `ink` marks the point read on each trace. `Reading::traces` names the channels read, a
line each, and `Reading::channel` is the first of them.

The row's scale takes the gestures a trace's scale takes ([Gestures](#gestures)). On one scale,
the traces move as one, and zoom in as far as the finest of their resolutions allows. On scales of
their own, a gesture moves each trace by the same share of its own range, within its own limits.
A double click or Enter fits each trace to the values in view, and Home shows each one's whole
range. A range the reader sets holds whichever of the row's traces show.

## Persistence views

A recording's sidecar can declare persistence views ([ANNOTATIONS.md,
"Persistence"](../../ANNOTATIONS.md#persistence)): a window around every occurrence of an anchor,
laid over the others, each pixel shaded by the share of the occurrences that pass through it.
`Graph::persistence(Some(id))` draws the table with that id in place of the graph's rows, and None,
the default, draws the rows. As with overlays, a host chooses among the tables the recording
declares (`Recording::persistences`) and declares none of its own.

Each digital trace has a row of its own, and the analog and derived traces share one, with its
label, a key of its traces and its scale's marks. Under scales of their own, each trace's marks
follow its swatch, as an overlaid row's do. The time axis counts from the anchor, and a rule in
`Palette::rule` across the rows marks 0. Under the axis, the key has a line for each anchor: its
traces' swatches and its words, which say how many occurrences are in (`key_words`), what the fold
waits for (`waiting_words`), or why it refuses or failed.

The fold runs on the viewer's query thread, after every other job, a slice at a time: at most 4,096
occurrences and about `STEP_PIXELS` pixels drawn, with the thread's other jobs between slices. A
frame draws what has come. A viewer folds one table at a time, so two graphs of one viewer showing
two tables take each other's fold, and the first frame without a table drops the fold and its image.

The graph keeps the height its rows would take, and takes more only where the table needs it:
`least_height` gives the larger of the two, once the viewer has read the table. While a table shows,
the graph changes none of the host's state. The window, the cursors, the traces' values and the
shape are the rows', and come back as they were with None. The view keeps its own window, value
ranges and cursors, in ticks from the anchor, until another table shows or none does. It
takes the timeline's gestures and keys inside the table's `around`, and folds again 150 ms after the
last wheel turn or key, or as a drag lets go. Home shows the whole `around`, a cursor doesn't snap
to an edge, and `press(Some(Key::Escape))` clears the view's cursors.

`Graph::shown` gives a `Shown` whose `persistence` is a `Folded`: each anchor's count, total and key
line, whether the fold is complete, and the view's window and cursors in ticks from the
anchor, where zero is each occurrence. While a table shows, `Shown::plot` and `Shown::scales` are
the view's own. `window`, `y`, `traces`, `grid` and `cursor_span` stay the rows' as they last drew,
and `reading` is None. `Folded` and `FoldedAnchor` are `#[non_exhaustive]`, and a host builds
neither.

A table whose anchor, `paint` or `@<id>` span needs decoded items folds only under a `DecodedGraph`
([Decoding](#decoding)). The decode's worker feeds the fold what it decodes, and the fold starts
again when the decode starts again. The decoders' rows keep their room and draw nothing, and a
shelf draws as it is. A plain `Graph` refuses such a table in the view crate's `NO_DECODE` words. A
graph that `shaping` shows with a channel moved refuses any table in its `MOVED` words, since the
fold reads the recording as converted. A table whose grid is past the side a texture holds refuses
too, and says so.

### Views the reader sets up

With the `decode` feature, a `Lays` that you keep beside the `Viewer` lets the reader set up views of
their own. Give it to the graph with `Graph::lays` and to the shelf with `Shelf::lays`. The shelf's foot
then has an entry that opens the first one, on a clock where the recording has one, and goes back to the
rows. `Lays::entry` is another way in, for a menu of yours: `Lays::near` gives the edge nearest the
pointer, and the entry says "Lay every rise of SCL over the others", with a small picture of that.

Over the plot, a sentence says what's laid over what, and its dropdowns change that. Each row has a cross
that takes it out, and "+ Row" under them adds one. The strip that `Graph::overview` asks for shows the
whole recording, with a mark at each occurrence, and its window is the part of the recording that the view
looks at. Pan and zoom move the window around each occurrence, up to 12 of the usual times before it and
24 after. A drag sets cursors A and B, a pair for each view. Your `ViewState` and your cursors stay as they
were.

`Lays::read` takes in the tables of the recording's file, and `written` gives back what a save is to
write: the file's own, and those the reader changed. A view that was only opened isn't among them. Once
you've saved, `saved` says so. `resume` and `open` go on from what an earlier run left. For an Undo of
yours, `kept` gives every view as it stands, and `put_back` has those that a change left be as they were
before it. `take_said` says when the file holds no more views, for you to tell the reader.

### How long each pulse lasts

With the `decode` feature, `Graph::lengths` puts a row under each channel that the `Lengths` you keep
beside the `Viewer` shows: a dot for each pulse, where it starts and how long it lasts, the ones unlike the
rest in orange with their length beside them. `Lengths::show` gives a channel its row or takes it away, as
the reader asks with `RowWay::Lengths` in the channel's sheet or your menu. The recording is gone over once
for each such channel, away from your frames. A click on a dot sets your `Cursors`, if the graph has them.

### A digital channel from an analog one

With the `decode` feature, `Graph::two_levels` shows a form for a digital channel that is high once an
analog one reaches one level and low once it falls to another. Both levels lie on the analog channel's
trace, where the reader drags them, and start at a third and two thirds of the way between the two values
that the signal rests at. A row under that one has the channel's name, fields for the levels, how many
edges they give in the whole recording, and the digital trace. The pointer near an edge shows the sample
that made it.

You keep a `TwoLevels` while the form is open and give it to the graph in every frame. Its trace and its
count are read away from your frames. `TwoLevels::asked` says what the reader asked: to put it away, or to
make the channel, with its name and both levels. Making it is yours, for example with the `levels` rule of
`escapement-tickwave-import`. While you do, `TwoLevels::works` holds the levels still, and
`TwoLevels::refused` says why there is no channel. For other levels of a channel made so,
`TwoLevels::changes` puts the form in that one's place. The channel's sheet and your menu ask for either
with `RowWay::Digital` and `RowWay::Levels`, once your `ChannelRow` says that they can.

## The viewer

`Viewer::open` opens a finished recording at a path. `Viewer::open_bytes` opens one from the `Bytes`
an opener gives, as a recording inside a zip or one read over HTTP needs, with a sidecar in place of
the bundled annotations where you give one. `Viewer::live` opens a recording that a writer in the
same process is still writing, from the writer's snapshot, and `Viewer::update` takes each newer
snapshot. When the writer finishes the file, or a compacted copy replaces it, `Viewer::reopen` opens
it again, finished, from the path or by calling the opener again, and the view stays as it was. A
`Viewer` is `Send` and `Sync`, so you can open it off the UI thread and hand it over, or call it
from your file thread.

A viewer keeps decoded data in a cache: index pages, blocks and overview blocks, letting the least
recently used go first. It holds about 256 MiB unless `ViewerOptions::cache_bytes`, given to
`Viewer::open_with`, `Viewer::open_bytes` or `Viewer::live_with`, says otherwise, and `reopen` keeps
that budget. A recording followed as it's written fills the cache with the tail's blocks, each
decoded as the next answer reads it, until it reaches its budget. With the default, that's about 160
seconds into a verge capture at 100,000 samples a second.

A compaction renames a copy over the file, and Windows refuses that while the file is open. So
`Viewer::release` lets go of the file first. It cancels the query under way and runs none until
`reopen`, while the graph draws the answer it holds, moved to the window on screen. Meanwhile,
whatever `Viewer::recording` reads of the file fails. A `reopen` that finds the file still being
written returns `Error::Unfinished`, and a live viewer that was let go of reads the file again and
carries on live. Dropping a `Viewer` doesn't wait for a read under way, so call `release` first
where the file must be closed.

Queries run on a thread of their own. A newer query replaces one that hasn't started and cancels one
that has, so only the newest answer is kept, and its arrival asks egui for a frame. Until the first
answer arrives, the graph and the strip draw a sketch of the first query from each channel's
coarsest level. A finished file's footer holds that level, so the first frame waits on nothing past
the footer. That frame also settles whether the graph shows the lane of notes by default: it does
where the recording has annotations then, read or not ([The lane of notes](#the-lane-of-notes)).

A graph following a recording as it's written draws every frame while the host gives it a now, and
otherwise as each snapshot's answer lands. After each snapshot the viewer answers the last request
again itself, at once, whatever its window: it keeps the columns of the answer it holds before the
first tick the snapshot changed, and reads only from there. A followed window ends at the now the
graph gave it last.

The graph asks again when what it asks changes, or when the window has moved past what the answer
covers. A change of the channels drawn is asked at once. Any other change waits only for a request
of the graph's own that's under way, so a pan draws its answers as they come rather than cancelling
each one. Such a change does cancel a snapshot's follow-up, which the next snapshot runs again. An
answer covers its window and at least a width either side, so a moving now alone asks nothing: the
graph draws the answer it holds, moved to the window on screen, and the trace scrolls every frame. A
followed window's columns sit at fixed ticks, so its answer's window ends a whole column on, and now
scrolls the picture between columns. A query that failed is asked again three seconds after a frame
first draws the failure, while nothing else asks, and the graph asks egui for a frame when it's due.
One whose bytes fail with `io::ErrorKind::StaleNetworkFileHandle`, as a host says that another file
has taken the place of the one it opened, waits for the window or the channels to change.


`Viewer::answer` gives the latest answer, with the window's statistics for your panel, and with
`Graph::cursor_statistics(true)` those from cursor A to B, whose `interval` is what was asked about
even where the recording hasn't got that far yet. A float channel's take every sample of the span, so
where no panel shows the window's, turn them off with `Graph::window_statistics(false)`: else a
capture is read whole as it opens.
`Viewer::busy` says a request or a snapshot is waiting, a snapshot is being taken, or a query
runs, a follow-up included, so the answer drawn may be older than the view. Once it's false, the
answer is of the last snapshot given, unless `Viewer::failure` says why not. `Viewer::failure` says
why the last query or snapshot failed. A query's failure stays until a query's answer lands, a retry
under way included, so a host can show it as a notice. `Viewer::recording` reads the recording
itself, for what it says of the whole capture: samples lost, gaps, sources and markers.
With the `decode` feature, `Viewer::valued` words a value of a channel as the card does, with its unit
and only the digits its samples carry.

`Viewer::annotate` reads the recording's annotations from a sidecar in place of those it has, or,
given None, the ones the file bundles. It opens the recording again over the same file and cache:
its trailer and footer are read again, and its blocks come from the cache. It returns once the
query thread holds the new recording: from then on `recording` and every query read the new
annotations, and the graph asks again for its view. A query under way can hold it up, so call it
off the UI thread; the graph draws meanwhile. A sidecar that doesn't fit the recording, a file its
writer hasn't finished, or a viewer `release` let go of returns an error, and the viewer keeps the
annotations it had.

`SmallRecording` draws a whole recording in small, for a list of them: up to six of its channels, from its
first tick to its last. Read one from an open `Recording`, in about two columns for each point it will be
wide, and paint it in a rect of any size. `read` takes the first channels, and `of` those you name. `to_bytes` and `from_bytes` let you keep it, so that a list shows
its recordings without opening them.

`Pictures` draws small traces of an open recording, such as one beside each field of a form: what one
channel did over a stretch, in a rect of yours, and for an analog channel its least and greatest value
there. Keep one while the form is open. The viewer's thread reads them, so the first frame has none,
and a trace whose stretch changes stays until the new one is read. To compare two traces, give both the
same scale, from the value at the foot to the one at the top. A trace is cut off past its scale, and
without one it's drawn from its own least value to its greatest.

## A recording being written

What you do for a viewer of a recording that its writer is still writing:

- **One snapshot a frame.** Give `Viewer::update` the writer's newest snapshot at most once a
  frame, taken on the UI thread. The viewer keeps only the newest it was given, but each one taken
  costs the query thread its update and follow-up: given every millisecond at 100,000 samples a
  second, they keep it busy almost all the time.
- **Bytes first.** Give a snapshot only once the bytes it covers are in the file.
- **One viewer a capture.** Open a new `Viewer::live` for each capture. A snapshot of another
  writer is the `failure`.
- **A finite span.** A followed window with a finite span is that span wide from the capture's
  start: its part before the capture is empty, and the data enters from the right. Its width stays
  the same, so each snapshot's follow-up extends the answer held. A window following the whole
  recording, `Follow { span: i64::MAX }`, starts at the recording's start and widens with each
  snapshot, so each follow-up is a whole query.
- **Now.** Each frame while recording, give `Graph::now` in the recording's ticks: the newest
  snapshot's data end plus the time since it was published, kept a little ahead of the data at
  most. From the writer's finish on, give None: a now left set moves a followed window past the
  recording's end. With a now, the graph asks for every frame while it follows. Without one, a
  followed window ends where the data does, and moves only as a snapshot is taken: nothing is drawn
  again while nothing comes.
- **Busy.** Once `busy` is false, a followed window's answer is of the last snapshot given, or
  failed. To wait for the answer to a snapshot, wait for `busy` to turn false.
- **The window's statistics.** A snapshot's follow-up ends its window at the now the graph gave the
  frame before, so `statistics[0]` is of the window drawn then, a frame behind at most.
- **The finish.** After the writer's finish, `reopen`. A snapshot given after that is one taken
  before the finish, and is dropped. `release` can come before the finish: a `reopen` then finds
  the file unfinished, returns `Error::Unfinished`, and the viewer carries on live.
- **A copy over the file.** To replace the finished file with a compacted copy, write the copy
  beside it while the viewer reads the original, then `release`, rename the copy over the file,
  and `reopen`. Windows refuses the rename while the viewer holds the file.
- **Another file's end.** Where the finished recording is a file of its own, as when you copy one that
  another program writes, open a `Viewer` on it and call `take_place_of` with the live one. It draws the
  live one's last answer until it has its own, so no frame between is empty.
- **The reader's notes.** A recording being written is read with no sidecar, which names a finished one.
  `Viewer::annotate_from` shows the annotations of another recording beside its own: write one with the same
  channels and no data, and read it with the sidecar.
- **Decoders** read a finished recording. `Decode::again` starts a second decode of what your opener gives by
  now, beside the one drawn. Once `Decode::matched_by` says it draws as much, `Decode::take_over` puts it in
  the first one's place, with what's selected. What the recording has grown by since is hatched.

## The view the host keeps

A `ViewState` holds the window, the value range, the rows' heights the reader set, and the focused
note. The
window follows the recording's end, or stays where it was put. The value range fits what the window
shows, or stays where it was moved. The graph and the strip change the state as the reader moves
them, and you can change it too: a window you set is drawn at once, and `ViewState::go` eases to one,
as a zoom step does. A pan or a zoom gives the window a place of its own,
and setting it to follow again resumes following. A zoom while following a recording being written
keeps following, at the new span, about the end; with `Graph::follow_zoomed` off it stops there, as a
pan does. A drag that sets cursors A and B stops following, so the stretch stays where it was drawn.

`Graph::shown` reads, from the graph's response, the window and the value range it drew last, and
what the probe read. To fix Y where it is on screen, set `Y::Fixed` from that range.

Build a `ViewState` from `ViewState::default()`, the whole recording followed, and set the fields
you want on that value. The `Extras` a graph adds to its query for your own panel come the same way,
from `Extras::default()`. The view core's `Query` starts from `Query::new(window, columns)` and its
`MarkerQuery` from `MarkerQuery::default()`. None of the four can be built as a literal outside its
crate, so a later version can add a field, and a match on the view core's `Error` keeps an arm for
errors added later.

While a recording is being written, you pass its now, in ticks, to the graph and the strip. A
followed window ends at the later of now and the data's end. Nothing is drawn between the data's end
and now: the trace and the lanes stop where the data does. A finished recording takes no now.

## What the graph draws

- The trace, a band from each column's least to its greatest value; zoomed in far enough, a
  straight line from each sample to the next, with a dot on each once the samples stand apart. A
  NaN sample and a pause break the line, and a sample joined to neither neighbour is a dot.
- A column that touches lost time draws pale, and so does a sample where the flag channel (such
  as `under_range`) is high. Lost time is shaded at least a pixel wide, so a loss stays visible
  at every zoom. A pause only breaks the trace.
- Each digital lane's levels as lines, and its gaps shaded. Where edges crowd closer than a
  device pixel, the band between the levels shades by the edge rate, in edges a second, on one
  scale at every zoom and in every recording: 20 % at one edge a second or fewer, 60 % at 100
  million and above, linear in the rate's logarithm between. Each level's line takes the band's
  opacity times its share of time over five columns divided by the larger share, at least a
  fifth of the band's where those hold an edge, so a rare excursion stays visible; with no edge
  in them, the band's opacity times its share. A short pause between two runs, under the join
  distance (a line's width and a device pixel), keeps its gap, and its line takes the larger of
  the two runs' bands. An edge standing apart is a line across the band. So is a busy column, or
  a run of edges whose first and last are under the join distance apart, with no other edge
  within a device pixel: one line at its middle, so a short pulse reads alike wherever the
  columns fall. A line with neighbours near is faded towards the shade their spacing gives; a
  pulse counts no pulse as a neighbour, so pulses near each other stay full ink. The view core's
  `shade` module holds the model, which the web's drawing ports.
- Over the first row, the lane of notes ([below](#the-lane-of-notes)).
- What's between the cursors (`Graph::cursors`), washed across the plot, the lanes and the time axis.
- The time axis and the value labels, in one unit and with the digits their source carries and no
  more. At a channel's whole range they sit at its two ends, as the web view's do. Zoomed or
  fitted, they sit at round values near the top and bottom of the range, on a step no finer than
  the channel's resolution: two, one where the range holds a single such value, and none where it
  holds none.
- Where an annotation paints a channel ([ANNOTATIONS.md, "Roles"](../../ANNOTATIONS.md#roles)), that
  stretch of the trace or the lane in the role's look: its colour, its weight added to the line
  weight, and its dash, in line widths. A dash starts where its stretch starts, and again after a
  gap in the data. The latest paint in sidecar order draws a column, and a paint that names no
  declared role draws as none. Every paint over the answer's span draws, however many markers the
  window holds.
- Under the time axis, the key: every role the recording declares, in its order, right-aligned,
  each a short line drawn as the role's lines are, then its label. Its room is kept whenever the
  recording declares a role, so the plot keeps its height as the reader moves. A recording that
  declares none has no key and no room for one.
- At the time axis's right end, while the recording is being written, a Live toggle: filled in
  ink while the window follows, outlined while it doesn't, in one place and one size either way.
  A click, or Space or Enter while it has the focus, stops following at the window drawn, or
  follows again at its span. It shows a followed window the host sets from the next frame, and
  makes the response `changed()` when it toggles. AccessKit reads it as a toggled button. In a graph
  with the strip of `Graph::overview`, that is Follow, at the strip's end.

A dash whose period comes to less than a device pixel, as a tiny `line_weight` makes it, draws
solid.

A graph from `Graph::lanes_only` draws its lanes, the lane of notes over them where it shows, and
the time axis: no trace, no value scale, and no flag. Its height is what those take unless the host
gives one. It has no `Strip` either, which draws the trace alone. `Graph::overview` draws digital
channels too.

While a query runs, the graph draws the latest answer moved to the window on screen. An answer
covers the window and a width either side, so a pan draws at once and a zoom stretches what is
held. Past that, the trace comes from the strip's columns and each lane from its own columns over
the extent, which the graph asks for with every query, so no column goes blank. A column of those
that the answer's span cuts draws the levels of its part outside the span, read again, not the
whole column's. A drag never waits for a query.

## The lane of notes

Over the first row, a trace or a lane, the graph keeps a lane for the recording's annotations:
three sub-lanes, each a label's row with room for a bracket. `Graph::notes` says when. With
`Notes::Annotated`, the default, the lane shows where the recording has annotations at the graph's
first frame, a decode's aliases of decoded items among them, and keeps to that, so it never comes
or goes under the reader. `Notes::Always` shows it whatever the recording holds, for a recording a
writer adds annotations to later, and `Notes::Never` leaves it out. Shown, the lane keeps its
height whatever the window holds.

The lane takes the annotations that meet the window, a span from before it too, that lie on a
channel shown or on every channel and have a label or paint nothing, as the view core's
`MarkerQuery::notes` gives them; and the aliases a decode resolves whose anchors lie in the window
([Decoding](#decoding)). A span is a bracket over its ticks and a point a tick. A point's label
sits beside its tick, an alias's beside its anchor, and a span's over its middle, cut short where
its neighbours leave less room. The notes go into the sub-lanes in time order, each into the one
free longest, across the whole window. A note no sub-lane has room for is left out. So is each of
a run of spans narrower than a point in one sub-lane, but for the last to start in each point:
they overlap there anyway. The names column beside the lane says how many it leaves out:
"37 more". The pointer over that count says "Zoom in or use the list". Where no annotation lies
on a channel shown, anywhere in the recording, the lane says the host's words,
`Graph::empty_notes`; with none given, it says nothing. The aliases a decode resolves count
wherever their anchors are, and an annotation that names no channel lies on every one.

The pointer within 3 points of a note washes it, and a tooltip gives its time at the recording's
tick, then its words; an alias's says where it stands. A click on a note shows it, as the web view's
label click does. The window goes to a quarter of a span's length either side of it, or for a point
to the larger of ten of the closest span the view shows and a two-thousandth of the recording, held
inside the recording and eased there. The note becomes the focused one, `ViewState::note`, and
`Shown::clicked_note` gives its id, its cursor and its span in the frame of the click. With
`Graph::cursors`, a click between notes places a cursor where it is, snapped to no edge; without,
or with `Graph::cursor_clicks` off, it does nothing. The focused note draws in `ink`, the others in
`ink_2`, and the focused and the hovered note have their bounds ruled across the rows in `hair`.
`Graph::note_rules(true)` rules every note's, as the web's inset does, and washes the hovered span
across the rows.

`Graph::writing` draws a note that a reader is still writing, in the lane's first row, which it has to
itself. Meanwhile a click on another note only says which, and Escape on the plot leaves the cursors
alone and says so (`Shown::escaped`). One with no place yet (`WrittenNote::annotation`) isn't drawn. Until
it has one, a click on the plot always places a cursor, on a note or a decoded item too. The second click
of a double click that placed it does nothing.

## The probe

The probe reads the row under the pointer. It reads the answer the graph holds, so nothing in a
frame waits on a query.

- **The trace.** A pixel holding one sample reads that sample's value. One holding several reads
  the range it draws, "1.21 mA to 1.36 mA". Values carry the digits one code step supports, and
  a range whose ends read alike in them reads as one value. Over samples the instrument lost,
  the reading is "unmeasured". A host can name a digital channel that flags some of a trace's
  samples, with a word for them, "under range" say, in `Graph::flags`. A reading over samples that
  channel is high at then carries the word as a second line, and a range carries it where any of its
  samples is flagged. Each trace has a flag of its own. Nothing in a recording says what a flag
  means, so without the word there is no line.
  The point read is marked on the trace at the pointer's x in `ink`: a dot on one value, a bar
  over a range. "Unmeasured" marks nothing.
- **A lane.** The pulse under the pointer reads its level and width, then its period, duty,
  frequency and the width's inverse: "low 627 ns", "period 1.274 µs", "duty 50.78 %",
  "784.9 kHz", "1/width 1.595 MHz". Its width and its period are marked on the lane as spans
  with arrowheads. A pulse that runs from the channel's start, or to the end of what is known,
  reads "at least" its width. A gap of lost edges bounds a pulse's width too, and a line says
  "edges lost before" or "edges lost after"; in the gap itself the reading is "edges lost". A
  channel known only from part way through reads nothing before that point.
- **A crowded pixel.** A pixel holding several edges reads their count over its time, its share
  of time high, and "zoom in to measure". Where the answer holds the edges these are exact.
  Where the pixel was read from an overview, they are the bounds its buckets give,
  "3 to 5 edges in 1.250 µs" and "high 37.5 to 62.5 %". Where the pixel or one of its buckets meets
  a gap, or an end of what the channel knows, it reads the count alone: a bucket's time high takes
  no account of either.
- **Measuring.** A pulse with an edge outside the answer reads its level and "measuring…". Once
  the pointer has rested within it for 150 ms, the viewer's query thread finds the missing edges.
  It runs this ahead of a snapshot waiting to be applied, among the other queries. Moving within
  the pulse doesn't restart the rest. A measured pulse then reads at once anywhere within it,
  except where the answer says for certain the tick is at the other level, and not past a gap of
  lost edges that bounds it. A measurement that
  fails reads the level alone, and the pulse isn't asked again until the rest ends. So does a
  pointer at a tick before the channel's data starts or past its end, in a column that holds some of
  it: there is no pulse there to measure, and the next tick the pointer comes to is asked anew.
  While a recording is being written, a measured pulse that runs to the end of what is known is
  measured again after each rest, its end searched for from where it was known to, and its figures
  read meanwhile. A graph handed another `Viewer` under the same id reads nothing the old one
  measured.
- **Where it sits.** The reading sits beside the row it reads, on the side toward the middle of the
  rows. A measured pulse's is centred under the pulse. Any other sits beside the pointer's x, as far
  from it on either side. It takes the left, or the right where the left has no room on screen, and
  the neighbour it covers stays in view at the pointer. It never covers the row it reads, but may
  cover a neighbour. A row is tall when it is at least three times as tall as the tallest reading it
  gives: on the trace a value, and the flag word's line where the host names one; on a lane a
  measured pulse's six lines. In a tall row, whatever it reads, the reading sits inside the part of
  the row on screen at the pointer's height, beside the pointer on the side on screen, moved up or
  down to clear the trace there. Where the trace leaves no clear place on either side, it sits
  beside the row as in a short one. Where no side of the row has room inside the graph, it goes on
  one line beside the row, or over the time axis clear of the Live toggle: in a graph of the trace
  alone, that is where a reading the trace leaves no room for goes. Wherever it goes, it stays
  inside the part of the graph on screen, the graph's rect within the `Ui`'s clip, at its left or
  top where it is wider or taller than that part, so a graph in a scroll area keeps it on screen. It
  is painted over everything else, so it takes no room. Its ground is the palette's `surface` with a
  `hair` edge. Its first line is in `ink` and the rest in `ink_2`, its figures tabular, and a level
  word as wide as "high".
- **Around it.** A lane read is washed across the plot in `wash`, and its name is drawn in `ink`.
  A tall row isn't washed, wherever the reading sits; in a graph that is the trace, which has no
  name drawn.
- **When it hides.** The reading hides while a drag holds the graph: a pan, a select drag or a drag
  on a value scale. It comes back when the drag ends. An ease, a scroll and a zoom step read again
  every frame instead. A drag, a move of the window by the reader, or a zoom step's ease ends a
  rest and cancels its measurement, so nothing lands from it.

`Graph::shown` gives the reading drawn in each frame. AccessKit gets one label node for it: the
row's name, then the lines, "SWCLK: low 627 ns, period 1.274 µs, ...", which a kittest's
`get_by_label_contains` finds. `Graph::probe(false)` turns the probe off: no reading, no marks,
no spot, no wash and no node. Nothing the probe does resizes the graph.

## Gestures

The wheel over the plot zooms time about the pointer, as Ctrl or Cmd with the wheel and a pinch do.
Shift with the wheel, a sideways swipe and a drag move along time, held inside the recording where
the window fits there, as the arrows are; a drag over the whole recording moves nothing. While the
recording is being written, the recording so far runs to the host's now where that is past the data.
A decoder's rows (`Graph::decoded`) take the wheel as the plot does. Zooming out
stops at the whole recording, and never narrows a window the host set wider than it. Over the names
column, left of the plot, the graph leaves the wheel in the `Ui`'s input, so a scroll
area around the graph scrolls there; a value scale in it is the exception (below).

With `Graph::cursors`, a drag along the time axis, or a Shift-drag on the plot's traces and lanes or
on a decoder's rows, sets cursor A where it began and B where it goes, each on an edge near it as a click
does. Escape, a second finger, or coming back to where the drag began puts back the cursors there were.
`Cursors::stretch` is what's between the two, whichever is first. Without Shift, a drag on a decoder's
rows moves along time, as on the plot. A click on the axis places no
cursor. As the pointer comes onto the axis, or clicks it, the plot says how to set both for two
seconds, until a drag has in any graph of the app. A drag that moves neither the window
nor a trace's values says to Shift-drag. A press on the Live toggle stays the toggle's: a drag from
it sets nothing, moves nothing and leaves the focus where it was, and the pointer coming onto the
axis there says nothing. In a graph without cursors, a drag along the axis moves along time.

With `Graph::cursors`, each cursor has a flag in a strip of its own over the rows, there whether or
not one is placed. A drag that starts on a cursor moves it: within 4 points of its line, over the rows
or a decoder's, or of its flag. Where both are as near it takes B. A finger takes the flag
alone, within 14 points, as it pans over the rows. The cursor keeps its distance from the pointer,
stays inside the plot, and may cross the other. It snaps to an edge within 6 points, as a click does,
of the digital row under the pointer, or, held by its flag with the pointer up there, of any digital
row. Escape puts it back. With Shift, a drag that
starts on a cursor sets both anew. The response is `changed()` as the cursor goes. `Shown::cursor_span`, and
so the span between them that a list offers, stays as the drag found it until the search after the
release is done, and `Cursors::moving` is true until then.

With `Graph::overview`, a flag carries its cursor's time. Two stand outside the stretch between them,
whose length is written there, and neither covers the other. A press on a flag opens a field for its
time: "5.2 ms", or a number alone in the unit shown. Enter puts the cursor there, or says at the flag
why it can't, and Escape leaves it as it was. The flag of a cursor out of sight waits at that end of
the plot, and a press on it brings the cursor into view. `typed_tick` reads a time as the field does,
for one of your own.

A click on the plot is easily made by accident. If your reader types A and B, or takes them from
somewhere else, `Graph::cursor_clicks(false)` has a click place no cursor and leave both alone. A drag
along the time axis or with Shift, the flags and the keys still place them.

`Graph::drag_sets_cursors(true)` has any drag on the plot set A and B, as one with Shift does, in place of
moving along time. A drag on a cursor or its flag still moves that one. It's off by default, and there for
a button of your own that switches between the two.

With that strip too, `Graph::cursor_tools` puts what your reader can do from A to B beside the length:
Measure, Every pair, the scissors, and a cross that takes the cursors away. They show with their words
where there's room, else as marks, else as one mark that opens a menu of them all. Beside a single
cursor there's Measure and the cross. A `CursorTools` says which you have and which of them is showing
something now, so that it stands pressed in. `Shown::tool` gives what was pressed, for you to do. Where you
draw [the shelf](#the-foot-and-the-shelf), it opens and shuts the lists of Measure and Every pair itself. In a
graph with `Graph::shaping`, the scissors trim every channel to A to B themselves, and put it back when
pressed again; `Graph::press_scissors` presses them from a menu of your own.

On the strip over the plot, a drag on the raised piece moves the window, a drag on an end of it changes
that end, and a press elsewhere brings the window there and goes on as a drag. The wheel zooms about
the time under the pointer.

The wheel zooms at once. For a graph inside a scrolling area, `Graph::wheel(Wheel::ZoomsAfterPress)`
takes the web view's rule instead: the wheel zooms once the reader has pressed in the graph, until the
pointer leaves it, and stays in the input until then, over a value scale too. With `Wheel::Scrolls`
it stays in the input wherever it turns over the plot, for a host that scrolls the rows by it.
Ctrl or Cmd with the wheel zooms either way.

A trace's value scale, beside it in the names column, zooms and moves its values on its own:

- **Zoom.** The wheel over the scale, Ctrl or Cmd with it, or a pinch there zooms the values about
  the pointer.
- **Move.** A drag on the scale moves them. Once they are zoomed in from the channel's whole range,
  a drag on the trace moves them up and down as well as along time; until then it moves time alone.
- **Fit.** A double click on the scale fits it to the values in view again (`Y::Fit`). A double
  click on the plot fits nothing. With `Graph::names_column`, a press on the scale fits it, and
  another goes back to the whole recording's range.
- **Keys.** Each scale is a Tab stop after the plot, and a press on it gives it the focus. With the
  focus, ↑ and ↓ move it an eighth of its span, or half with Shift; + and − zoom it about its
  middle; Enter fits it to the values in view, or does what a press does with
  `Graph::names_column`; and Home shows the channel's whole range. A key held
  with Alt, Ctrl or Cmd is left to the host.

`Graph::value_gestures(false)` turns all of that off, for a host whose values stay fitted. No scale
then takes the wheel, a pinch, a drag, a double click or a key, and none is a Tab stop: the wheel
over a scale is left in the `Ui`'s input, as over the rest of the names column, and `Shown::scales`
lists none. A drag on the plot moves time alone, and Home, on the plot or pressed by the host, shows
the whole recording and leaves each trace's `Y` as it is. A trace's values change only as the host
sets them. Each scale keeps its labels, and its AccessKit node names its range and no keys. The
switch holds for the frame the graph is built in and nothing keeps it, so a host that turns it off
once a gesture fits a trace takes no gesture from the next frame.

A trace at `Y::Whole` keeps its channel's whole range whatever the window shows, so its scale holds
still as the reader zooms and moves. While the recording is being written the range grows with it.

A channel's whole range is its least and greatest values over the recording, reaching zero where the
graph has `include_zero(true)`, out to round steps no finer than its resolution, as the web view
gives it. An overlaid row's on one scale is the range over all its traces, rounded once by the
finest resolution among them. A scale keeps its middle inside that range, zooms out to four times
it, and zooms in no further than four steps of the instrument's resolution. Until the graph's first
answer gives the range, Home does nothing and the values in view stand in for it. A graph of lanes
alone has no value scale.

The strip over the plot is a Tab stop. ← and → move the window a tenth of its span, or all of it with
Shift; Home and End go to the recording's ends; + and − zoom. While the recording is being written, End
follows it.

The plot is a Tab stop too, and a press on it or on a decoder's rows gives it the focus. Those
aren't Tab stops themselves. With the focus it takes the web view's keys:

- **Move.** ← and → move the window an eighth of its span, or half with Shift, kept inside the
  recording where it fits there. Held down, the window glides on as the key repeats.
- **Zoom.** ↑ and + zoom in by 1.6 about the window's middle, ↓ and − zoom out.
- **Fit.** Home shows the whole recording, followed, and each trace at its channel's whole range.
  While the recording is being written, each trace fits its values instead (`Y::Fit`), so it
  grows with the recording; a focused scale's Home still fixes its whole range.
- **Cursors.** With `Graph::cursors`, Enter places A at the window's middle, then B, as a click
  does but snapping to no edge; Shift and Enter places B there, keeping A, or A where none is.
  Escape clears the cursors. With `Graph::cursor_tools`, M presses Measure and E presses Every pair,
  wherever the focus is but in a field. `Cursors::channels` gives the digital channel of the
  edge each was put on by a click, a drag or a step.
- **From edge to edge.** With `Graph::cursors`, `.` and `,` take A to the next edge and the one
  before, and `>` and `<` take B, by the character typed, whatever keys the layout has it on. They
  go along the digital channel a cursor was last placed or dragged on, or else the first digital
  row shown; pressed on a row's lower edge, along that row. The plot names the channel
  as it changes, and says where there is no edge to go to. A step starts from its cursor, B's from A
  where B isn't placed, or from the window's middle where that is out of view. Where A isn't placed,
  B's keys place A. The window pans to an edge outside it. The search runs on the viewer's thread,
  from the overview first, and up to 8 steps wait their turn; Escape, `Cursors::clear` or another
  viewer drops them.
- **Decoded items.** With a decode (`Graph::decoded`), Enter selects the decoded item
  under cursor A instead, placing A at the middle where none is, or under the middle without
  cursors: the topmost decoder's, and of it the topmost row's. Where a crowded row counts items
  there, it zooms in on them first, as a click on the column does, and selects once one is drawn.
  Where there is none, the plot says so.

A key held with Alt, Ctrl or Cmd is left to the host. When the plot takes the focus after a key
press or an AccessKit action, not a pointer press, as a page's `:focus-visible` has it, a hint over
the rows names the keys this graph takes for five seconds, or until a key is pressed there. That
holds whichever frame the focus moves in, the host's own `request_focus` included: the graph adds
an egui plugin that watches the input. A graph without cursors names no Enter or Esc. The hint, and
a row's grip's tooltip, draw the arrows where their font has them, and say them in words where it
doesn't, as egui's own proportional fonts don't; the desktop face's fonts have them.
`Graph::press` takes a key for the reader as the focused plot takes it, for a control of yours that does
what its key does. `Cursors::place_at` places the next
cursor at a tick, as Enter does, and `place_a_at` and `place_b_at` place one of them, keeping the
other. `Cursors::bring_into_view` pans to a tick outside the window, as a step does. `Graph::say`
has the plot say a line of yours for two seconds.

A focused scale or plot takes its keys out of the input as the graph draws, so a host that answers
Home itself reads it after the graph and presses it for the next frame (`Graph::press`), as the
native viewer does. The graph draws no focus ring on the plot, a scale or a row's height handle:
draw one as for your other widgets. A handle's focus is its edge itself, a line, so a ring drawn
round it hugs the edge. A host that scrolls with the wheel over the names column leaves out where
`Graph::shown` says the scales lay (`Shown::scales`), as the native viewer does.

Following a recording as it is written, a zoom by the wheel or a key keeps following at the new
span, and a pan by a drag, the wheel or a key stops following, as a drag that sets the cursors does.

A zoom step, by the wheel or a key, and an arrow's move set the host's window to where the view is
going at once, so the response is `changed()` once for each, and the graph eases the window it
draws there over 150 ms, quick at first. The step's query goes out in that frame, by the usual
rule, and until its answer lands the graph draws what it holds mapped onto the window drawn, as for
any query. A step during an ease goes on from where the last one was going, from the window drawn.
A pan by a drag or the wheel during an ease moves on from where it was going, at once. The graph
eases only toward the window it set itself: a window the host sets is drawn at once, and a host that
states the same window every frame, as one following a recording might, stops nothing. If your
reader asked for less motion, pass `Graph::motion(false)` and each step jumps. The graph doesn't
read the platform's setting. A step jumps too while the graph's own last three frames each took
longer than a frame at 60 Hz.

The strip has a time axis along its foot. A click or a drag on it centres the window. A handle
at each end of the window, with a grip on it, drags that end, at least one tick short of the other.

## Shaping

`Graph::shaping` shapes the rows as the web view's shaping editor does, from a `ShapeState` the host
keeps as it keeps a `ViewState`. The state holds each channel's move along the axis, in ticks, later
where positive (`offset`, `set_offset`), and the span of its own data it keeps, in its own ticks
before the move (`keep`, `set_keep`). Each row draws at its channel's move, and the parts of its
data outside the kept span fade under the surface.

`ShapeState::set_steps` gives each channel's step: the axis ticks one tick of its source spans, as
in a merge, where a slower recording's tick spans several of the merge's. A channel's own move then
lands on a whole number of its source's ticks, as Save writes it (`landed`): `set_offset`, a drag
and the keys all land there, and a key steps a whole number of its source's ticks. A group's
alignment takes any tick. Without steps, as for a capture, a move takes any tick.

A grip at the left of each row's name moves its channel. A drag sideways moves it in time, an edge
of it landing on another row's edge shown within 6 points unless Alt is held, and a drag up or down
over another row moves its row there. While it moves its channel, it says beside the pointer by how
much. A bar at each end of the kept span trims it: a drag moves that end, landing on the channel's
own edge shown within 6 points, else on the nearest whole tick. An edge is shown where the answer
held reads the channel's columns from its edges, so a window too crowded for that snaps to none.
With a grip's focus, ← and → move the channel about a point's worth, ten with Shift, and ↑ and ↓
move its row; with a bar's, ← and → move its end, and Home a start bar and End an end bar back to
the data's own. A grip washes under the pointer and draws its own ring in ink with the keys' focus,
and a bar shows at full ink while it is pointed at, dragged or focused. While it's dragged or
focused, a bar says beside it what the channel keeps, as "1.200 ms to 3.400 ms". AccessKit reads a
grip as a group named for what it moves and where that lies now, and a bar as a slider at its end's
time. A derived channel's row, an overlaid row and the row of a channel this version can't read have
neither, nor has one that follows another (`ShapeState::set_follows`), which moves and is trimmed with it.

The graph changes the host's `ShapeState` itself and says what a frame changed in
`Shown::shape_change`: `ShapeChange::Moved`, `Trimmed`, `TrimmedAll`, `Reordered` or `Aligned`, one a frame. A
frame that both moves a row's channel and its row says it reordered it. The rows stay in the host's
`Graph::order`: a row moves among them once the host puts its channel where `Reordered` says, and
its grip stays under the pointer meanwhile.

`ShapeState::set_groups` puts channels in groups, as a merge's recordings are. A band with each
group's name heads each run of its rows in the host's order, and a channel's grip moves its row only
among its group's rows. Every channel of a group draws at the group's alignment on top of its own
move (`align`, `set_align`). A grip on each group's first band aligns the group: a drag sideways
moves it by the ticks the pointer crosses, an edge of it landing on another row's edge shown within
6 points, and on its let-go within 24, unless Alt is held. Beside the pointer it says the alignment,
and which two edges met, such as "Aligned by 184.9123 ms, PGOOD ↑ on nRESET ↑", by the names the rows
have. Held at the plot's edge, or past it, it scrolls the window that way. With its focus, ← and →
move the group about a point's worth, ten with Shift. It comes before its rows' grips in the focus
order, and reports `ShapeChange::Aligned`. `ShapeState::moves` gives every channel moved with its
whole move, its own and its group's alignment, and `clear` puts every channel back where the
recording has it, keeping the groups.

Annotations are drawn where Save has them. One goes with its group's alignment and stretch, and with its
channels' own moves where those are alike, or with the move of the channel it measures. One on no
channel counts as on all of them. `ShapeState::set_left_out` has the channels that Save leaves out, which
don't count beside others. `ShapeState::note_moves` gives all of this as a `NoteMoves`, for a list of
annotations or a form of yours: `NoteMoves::of` is how far an annotation goes, by its channels and what it
measures.

`ShapeState::met` has the two edges of a group let go of, for as long as they lie on each other: once
the channel or the group of either is moved they're gone, and a move of yours doesn't bring them.
`Met::words` writes them with the names you give it. Put them back with `set_met` where you show
another recording with the same groups.

A recording whose clock doesn't run as the others' do can be held at one place and stretched about it.
`ShapeState::hold` holds a group at a tick of the axis, or lets go of one that is held, and
`Taking::hold` has the graph choose the place: the edge that the group shares with another's nearest the
middle of the window, else that middle. A drag on the band then leaves that place where it is and moves
the one under the pointer, and says how far the clock is off, such as "38.0 ppm slow". It lands on an edge
as a move does, but on none in the half of the way nearest the place held, where an edge says little of a
clock. ← and → stretch it too. A dashed line down the rows and a dot on the strip mark both places.
`ShapeState::clock` has the stretch as a ratio, with the places, and `set_clock` puts one back.

A stretch is drawn from what was read before it, with nothing moved in the recording: the viewer goes on
reading it as it was. Once the reader lets go, make a recording with the group's ticks that long, as `tickwave
merge --stretch` does, show that, and say with `ShapeState::set_read` how long each group's ticks are in
it. `ShapeState::is_read` is whether the recording shown has every group as its clock is.

`Graph::taking` makes the rows the table of what a host takes of a recording that isn't saved yet, as
the native viewer's Convert does. The channels in `Taking::channels` are the ones taken, and the rows
of the others are drawn pale, with no edge for a drag to catch on. The graph leaves the names' column
to the host: `Shown::rooms` has where each channel's name was, with room for the host's fields, each
group's whole band, and the room over the names, where a box can take all of them.
`Rooms::beyond_sight` has the rows to lay out besides those that show, so that Tab goes from each to
the next. A row says `Taking::says` of its channel, and in its place what the channel reads while the
pointer is on the plot. A row has bars at its ends only where `Taking::cut` names its channel. The
part of a group's band beside the plot is its grip, and `HeadRoom::grip` is that grip's id: a field of
yours that lies there takes a click and leaves the drag to the band. `Taking::band` makes the bands
taller, where you have a second line of your own for them. Set `Taking::pressed` while a press that
began on such a field is down, so that the band moves only once it is a drag. A group none of whose
channels the graph shows keeps its band.

With `Graph::overview` too, the strip has a bar at each end of all that the channels taken keep, with
its time in a field beside it, and what goes is hatched. Dragged in, an end cuts every channel there,
and those not taken with them; dragged out, it takes along the channels that stood at it, and one cut
shorter stays. It lands on an edge within 6 points unless Alt is held. With its focus, ← and → move
it, ten times as far with Shift, Home puts the start back at the start and End the end at the end, and
Escape takes back the last trim, a run of keys as one. A time typed goes there too, a number alone in
the unit shown. Where both times have no room, the one of the end in use shows. Each says
`ShapeChange::TrimmedAll`.

A frame whose moves differ from those the graph last gave its viewer gives them, and the viewer
reads its recording moved (`Recording::moved`) from its next query on; while a drag holds a grip or
a bar, once it lets go. Until that answer lands, each row draws the answer held, moved by its
channel's move since, and each note and paint goes with its channels where they all move alike, so a
drag never waits for a query.
The probe reads none of those rows meanwhile, nor anything while a grip or a bar drags.

A decode opens the recording through its own opener, apart from the graph's viewer. To decode the
channels moved, as the native viewer does, open the recording moved in the decode's opener and
call `Decode::restart` once the moves settle: at a drag's let-go, a key's release or a typed move.

`Graph::names` shows the channels listed under names the host gives, in the names column, the
probe's reading, AccessKit's labels and the decoders' sheet's channel choosers and words, as the web
view shows a name as it is typed. Where two channels would show under one name, the sheet's words
name them by their own. What names a channel to the recording keeps its own name: the lane of
notes takes the annotations on it, a row draws the paints on it, and a decoder reads it.

The grips' words, what AccessKit reads of a grip and what one says beside the pointer, are held to
`shape.json` and `capture-rows.json` in `testdata/view`, which the web's shaping editor reads too.

## The palette

Every colour, font, opacity and line weight comes from your `Palette`, and the crate has none of its
own. Start from `Palette::from_visuals`, which takes the colours from your egui theme, as the web's
elements take the system's colours on a page without tokens, and the web's opacities and line
weight. Then set what your own tokens give. A `Palette` can't be written out field by field,
because a later version may add a field. `line_weight`, in points, draws the trace's lines and the
lanes' levels and edges, 1.5 from `from_visuals`. verge keeps that weight and fills the colours and
fonts from its design tokens.

With the `face` feature, `Palette::from(&Face)` takes a face of escapement-tickwave-desktop, the
project's day or night: its colours, its figures font for the figures and its text font for the
labels, and `from_visuals`' opacities and line weight. Its fonts are the ones that crate's `install`
adds, so install them before drawing. The demo and the native viewer draw with it.

`trace` is the trace's colour and the lanes'. None, as `from_visuals` leaves it, takes the colour
the recording stores ([ANNOTATIONS.md, "The stored view"](../../ANNOTATIONS.md#the-stored-view)) on
the face `dark` names, else `ink`. `from_visuals` sets `dark` from the theme. `roles` holds the
host's own look for a role, by its name: a `view::roles::Host` whose colour, weight and dash each
win over the role's declaration, as a page's `--tickwave-role-<name>` properties do. A weight
outside 0 to 4, or a dash outside the bounds a declaration's is held to, is left to the declaration,
and `Dash::Solid` draws a dashed role solid. A role's colour that neither gives comes from its place
among the declared roles: the first that declares none takes the trace's, the rest `ink`.

`series` holds the host's colour for each series an overlaid trace may name, as a page's
`--series-<name>` tokens do, over the trace's own colour. `dashes` holds the host's line patterns
by token name, `--dash-overlay-2` to `--dash-overlay-4`, in points at a 2 point line, for the
traces in the second to fourth places of an overlay that give no dash; where it has none, the view
core's own values draw ([Overlaid rows](#overlaid-rows)). `from_visuals` leaves both empty, and
`Palette::from(&Face)` fills them from the desktop face's tokens.

`rule` draws a persistence view's anchor rule ([Persistence views](#persistence-views)): the face's
rule colour, the design system's `--rule`, or from `from_visuals` the text colour mixed into the
panel's, further toward the text than `hair`.

`grip` draws what the pointer drags, at rest. It has to stand out on whatever your window puts under the
graph's names, so pick one with 3:1 against that and against `surface`. `raised` is the ground of what
stands out from the window, such as a button. A window that puts the graph on another colour than `surface` can fill
`Shown::ground` with that first, as the native viewer does: it's the notes, the rows and the time axis,
without the names or the cursors' flags.

`fault_fill` marks an error a decoder found, and `fault_ink` writes its words. `from_visuals` takes both
from your theme's error colour.

`backdrop` lies over the window behind a dialog, and is darker than either face: a wash of ink would light
up a dark window. `title` is the font of a dialog's title.

## The stored view

A recording's sidecar may store the channels a view shows and the span it opens at. The graph draws
the channels and the window you give it, so applying them is up to you: `Viewer::recording` reads
them with `Recording::stored_view`. The trace's stored colour is the graph's own, through
`Palette::trace`. The demo applies the stored view: the first analog channel it names is the trace
and its digital ones the lanes, in its order, and its span is the window where `--window` gives
none.

## Spans

A frame's work is in `tracing` spans at debug level: `graph`, and in it `layout`,
`build query`, `axes`, `trace`, `lane`, `notes` and `tessellate`, and `strip`. The query
thread's are `sketch job`, `query job`, `shape job`, `fold job` and `snapshot`, around the view
core's own: `sketch`, `query`, and `extend` where a snapshot's answer extends the one held, followed
by `query` where it can't.

## Decoding

With the `decode` feature, a graph draws protocol decoders' items in rows among its channels', one
decoder for each analysis, on the graph's time axis. `escapement-tickwave-decode` runs the decoders, and
`escapement-tickwave-decoders` holds the reference ones and their registry. What the rows and the
shelf write of an item, the fullest of its labels that fits a box (`first_fitting`), the
density a zoomed-out row draws, and the analyses a `Decode` runs on its worker come from
`escapement-tickwave-present`, which has no drawing in it and builds for wasm32.

`Decode::start` takes a recipe, the registry to bind it through, and a function that opens the
recording. It returns at once, and a worker opens the recording, binds the recipe and runs the
forward pass. `Decode::progress` says where that stands, or why the recording didn't open. Wait for a
pass to end by `Reached::over`: one whose decoder was stopped never finishes. An analysis that doesn't
bind is left out with those that read it, `Decode::left_out` says why, and the others decode.
`Decode::recipe` keeps its table, so a sidecar written from it loses none.

The pass keeps no items. It tallies each analysis's items as they close, each in its kind's row, and a row
draws that tally zoomed out as a crowded lane draws its edges. In each row, a column where its items
start is filled to the row's height, shaded by the rate they start at on the lanes' scale, so a
steady run reads as one band. A bits row, named "bits" where the schema names none, shows where
the items start whose bits it draws, since a part lies inside its item. Rows of summary kinds, such as SWD's sessions and
groups, still draw their items there, from a decode record or as the pass hands them over, wherever
few enough fall in the window to stand 3 points apart. The pointer on a column where a row's items
start washes it under a zoom-in cursor, and a click there zooms in on it until the row draws those
items as boxes (`Track::zoomed`, `Running::window_apart`).

Zoomed in, the window on screen and a width either side are decoded again from the nearest
checkpoint before them, and the rows and the shelf read those items. Each lane reads them once its
own decoder has decoded past them, the wire's first, and a lane stacked on it keeps what it drew
until then. A window the pass hasn't reached yet is decoded from its own start, and draws pale with
dashed outlines until the pass gets there, its analysis's paint on the wire too: each `DecodedPaint`
says whether its window is provisional. Checkpoints take at most 64 MiB, unless `DecodeOptions` says
otherwise. After a change of the analyses, each lane draws what it drew before until it has decoded
the window, or for 250 ms (`DecodeOptions::keeps_drawn`).

On a row of more than one lane, an item keeps its lane from frame to frame while it stays in the
window, and one coming into view takes the first lane free. Where the window turns from provisional
to exact, or back, the items are laid afresh. Keep a `Kept` for each analysis and give it to the
analysis's `Track` (`Track::kept`), as the decoded graph does.

A recording that holds a decode record current for the recipe (`tickwave decode --record`) draws
from it at once: zoomed out each row's density overview, and its summaries, such as SWD's sessions
and groups. A chain the record gives whole runs no forward pass, and `Decode::progress` says it has
finished. Its windows are decoded from the record's checkpoints, each fetched from the file as a
window needs it, and are never provisional. A chain the record doesn't give, stale or broken,
decodes as it would without one. `Decode::record_line` gives the line a view shows above its plot
while that happens: `said` in plain words, which analysis decodes from the start, how far it has
come and why the record doesn't give it, and `worker` in the record's own terms, for a tooltip.
None where the record gives every analysis. The name of each such decoder says the same of it on
hover, where the name opens its settings.

The sidecar's aliases of decoded items are notes in the lane of notes, laid out with the recording's
own, each at its anchor. The decode reads them from the recording its open function returns: a
sidecar bundled in it, or one given with `Recording::with_sidecar`. Each resolves as
`tickwave annotations check --decode` resolves it, from the record where it is current, else from
the pass. An alias is current; or pending, drawn pale and dashed, until a result under the view's
settings reaches its anchor; or missing, dashed in the attention ink. It keeps its sub-lane in each,
and the pointer resting on it says where it stands.

`Graph::decoded` draws a graph with a decode's rows among its own, from a `DecodeState` you keep as
you keep the `ViewState`. A channel on a port that several drivers take turns on, such as SWD's SWDIO,
is drawn in the look of the role that drives each part of its analysis's items;
`DecodedGraph::painted` names other channels. `DecodedGraph::shelf` puts what lists the items under it
(below). For a list of the decoders, `Decode::analyses` has what each reads, `DecodeState::edit_decoder`
opens one's settings, and `Decode::settings` and `Decode::switch_settings` go between the recording's and
the reader's. `DecodeState::take_picked` says when the reader has gone to an item on a row, for a host
that shows what is selected itself. `Decode::release` and `Decode::reopen`
let go of the file and open it again, as the viewer's do, and dropping a `Decode` waits for no read
either. A read that fails is made again as a failed query is: three seconds later, or at once for
another window. What doesn't need those bytes decodes on. `Decode::failure` says why until one
succeeds, and the rows stay as they were. `Decode::restart` opens the recording and binds the
analyses again on the worker, as the reader has them, for an opener that now opens it otherwise,
such as moved (`Recording::moved`). What the decode started with, the reader's analyses kept for
"Use my settings", the window asked for and the `DecodeState` stay. The selection is read again as
after a change of the decoders (below).

A decoder's settings and what can have a new row are in the decoders' sheet (below), which stands beside
the name that opened it. Nothing in the graph or the shelf adds a decoder, so give your own control for a new
row to `DecodeState::add_row`, as the demo's `+ Row` does. Before you have a decode, start one with no
analyses and call `add_row` in the same press: the list has the decoders once that is bound.

The graph shows the sheet by itself. Where more than a decoder can have a row, call `Decode::sheet` in every
frame before you draw the graph. Its `OtherRows` has the channels you hide, which lead the list, and entries
of your own under it, such as the viewer's for another recording. With `OtherRows::places`, a decoder's sheet
moves its rows too, and keeps them at the top. What the reader took of all that comes back as a `RowAsk`, for
you to make.

A decoder can go on decoding without its rows. Give `DecodeState::hide` the ids of those that do, as a
sidecar's `[view]` table has them in `hidden_decoders`. A wire that no other decoder reads has a channel's row
then. With `OtherRows::hides`, a decoder's sheet hides it, and the list has it first, to bring it back.
`DecodeState::hidden` is what the reader made of that, for you to keep.

A right click on a decoder's row, or a menu's key at its name, asks for a menu you draw:
`DecodeState::take_row_menu` says where, and of which decoder. `Decode::decoder_row` has that one's rows, and
`DecoderRow::entries` what can be done with them, in the words of its sheet. Say in `DecoderRow::listed`
whether you have a list of its items open. For the `RowWay` the reader takes, there are `DecodeState::set_up`,
`DecodeState::unfold`, `DecodeState::hide_rows` and `Decode::take_off`; its list and its place are yours to
change.

A decoder is shut at first: one row stands for it, in the place of the wires it reads, with their
names after its own. The row draws the items of the kind the decoder's schema leads with, and items
that overlap share its height. The chevron before the name opens its wires and its other rows under
it, and shuts them again. Decoders that read the same wires are a tree under one set of them, joined
to it by lines, and one that reads another decoder lies under that one. Which rows a view has comes
from `present::rows`, so the web view has the same.

As the first decoders come, the topmost opens by itself if you'd see no trace otherwise, because they
read every channel. `DecodeState::opened` names the open ones. To open the same ones next time, keep
what `DecodeState::left_open` gives, and hand it to `DecodeState::open`. It gives None while the reader
hasn't opened or shut any.

A decoder's row reads its item at the pointer, in the fullest words that fit, or while the pointer
is elsewhere, at the item selected. A box too narrow for its label has it to its right, where it
ends before the next box begins.

An error has a row of its own, which a shut decoder doesn't show. So the row that stands for the decoder
marks the item each error happened to, as `present::wrong` gives them: along the foot of its box and in
its words, in the palette's `fault_fill` and `fault_ink`. The box says "Write 0x48, 0 bytes: No answer from
0x48", or the error's words alone where that doesn't fit. An error that happened to no item of the row has a
box there itself, or a line along the row's foot where another item is in its place. `Track::wrong` does the
same for a track of your own, and `Track::errors` marks errors on a row that only counts its items.

A decoder's rows keep their height from the first frame. One with more than one lane, where its
items may overlap, has a bracket down its lanes beside the plot.
Lost input is shaded as the graph shades lost time, input not decoded yet is hatched, and decoded
input with nothing in it is left bare. Where a decoder broke a rule and was stopped, its row is
shaded from there on, and the pointer resting on that says when and why (`Track::stopped`). An item closed incomplete, or holding a value the decoder
couldn't know, is marked at every zoom. The pointer resting on a box shows its fullest label,
start and length, and a click selects it, outlined in ink. A double click zooms to it, as Zoom to it
does.

Under a shelf, a decoder's name is a button that opens its analysis's settings in the decoders' sheet
(below), which also takes it off. The grip before the first row moves the decoder with its wires
and everything on them (`Shown::rows_moved`), and nothing decodes again. Without one, the
names are plain text.

### The foot and the shelf

The foot is one line under the rows that says what the recording holds: how many items each decoder found,
of the kind its schema leads with, how many errors, how many notes, the way to find something, and the time
between two wires. Press an entry and the shelf over the foot lists it. Press it again and the shelf shuts. A decoder whose list is
lines of text says no count, only a 0 where nothing was sent. Decoders of one name each have their first
wire after it, or the first of the decoder they read. A count that still grows has the room of the
largest it can come to, and where the entries don't all fit, their names go before their figures do.

`DecodedGraph::shelf` draws both from a `ShelfState` you keep. For notes, or a recording with nothing to
decode, draw a `Shelf` yourself. `ShelfState::room` divides the view's height before the graph is drawn,
the graph goes in `Room::above`, with `DecodedGraph::shelved` where it has decoders, and
`Shelf::show` draws the rest after it. `Shelf::notes` takes your notes as rows and the card of the one
chosen, and the `Asks` it returns say what the reader wants of you: to go to a note, to write one, or to
bring a row the shelf covers into sight. `NoteCard::by` says who wrote it, and so what its card offers: the
reader's own can be changed and removed, an agent's removed, and a program's neither, as it writes that again.
An open shelf covers the lowest rows, and the others stay where they were. `ShelfState::marks` has the times
of the rows listed, for `Graph::overview`.

The shelf is as tall as what it holds, up to a bit under half the view. Its upper edge drags, and
`ShelfState::height` is what the reader set. The list is at its left and what's selected at its right. Under
760 points wide, what's selected takes the list's place, with a way back.

- **A list** has all there is, in time order, or what meets the window, the
  span between the cursors (`Shelf::marked`) or the selected session. The chips over it narrow it: by kind
  for items and notes, and by their words for errors. It opens at the time the plot shows, and then moves
  only for its reader. A decode's items are decoded for the list alone, on the decode's worker, and the list
  says how far that has come. Its Copy gives the rows shown, tab-separated: each one's start in milliseconds
  as a plain number, its kind where the list names it, its label, and "!" where its row marks it.
- **What each channel does from A to B** is a list too, with no entry in the foot. Measure beside the
  cursors' flags opens it and shuts it (`Graph::cursor_tools`), and so does M. It shuts with the last cursor.
  An analog channel has its value at A and at B, the least, the greatest and the mean, with the charge or the
  energy where its unit has one. A digital one has its edges and rises, the shortest, median and longest
  period, and the clock those make. A press on an analog channel's name shows under its row how long its rises
  and its falls take from one level to another, 10 % and 90 % of its range there until the reader types
  others, and that's read only once it's asked for. With one cursor, it's what each channel reads there. A press on the least,
  the greatest, the shortest or the longest asks you to show where that is, `Asks::window` the window and
  `Asks::channels` the rows, and a second press to go back, with `Asks::rows_back` for the rows. Every figure is
  read on a thread of its own, so a long capture doesn't hold up the plot, and Escape stops one that takes
  long. While a cursor is dragged, what takes every sample waits until it's let go. For
  `CursorTools::measure`, `ShelfState::opened` says whether it's `List::Cursors`.
- **The time between two wires** lists every edge of one kind on a wire with the next of another, or a wire's
  with its own, for a clock's periods. Its entry in the foot is there where the recording has a digital
  channel. Every pair beside the cursors' flags, and E, open it on the edges that A and B are on, and
  `ShelfState::every_pair` is for `CursorTools::pairs`. The sentence at its top says which edges, and changes
  them. Under it are bars that show how the times spread. A drag over them sets a limit, which can be typed too,
  and the pairs over it are in the attention ink, a press away from a list of their own. A pair that's selected
  is lit on the plot and has a card, whose Measure and Note ask as an item's do (`Asks::measure`,
  `Writes::AboutPair`), and `ShelfState::pair` says which it is. All of the recording is read for the answer, on
  a thread of its own. It can be stopped and gone on with. While the figure beside the small traces is a
  charge, an energy or an integral, the pairs can go by the most or the least of it too. Over a capture that
  your reader moves and trims, give `Shelf::shaped` the shape that the graph draws.
- **Errors that are expected**, such as the NAKs of a bus scan, count as none. The crossed-out cross at the
  end of an error's chip marks all that say the same, and the chip goes behind the others. The list, the
  foot's count, the strip and the rows then show the rest alone, and the card of an expected one says
  "expected". A press on either takes it back. `DecodeState::expected` names them, by their words or by their
  analysis's id and their kind, so they stay so while its decoders change, and `DecodeState::expect` sets
  those a host kept from before.
- **A small trace** in each row shows what one channel did around the item, on the scale that the channel's
  whole range has on the plot, and what it read as the item starts: "as it starts" stands over those
  figures. That's the first analog channel or, in a recording that has none, the first wire the decoder
  reads that isn't its clock. The reader can choose another over the list. Only the rows in sight are read.
- **The figure beside the traces** is a choice where their channel is an analog one. "As it starts" is a
  dropdown there, with the least, the most and the mean over each row's own time, and the charge of a current,
  the energy of a power or the integral of anything else. What's chosen stays from list to list. A charge, an
  energy or an integral also has its sum over all the rows, beside how many there are or, where that leaves no
  room, beside the dropdown. Copy and Save have any of them as a last column. All that is read on threads of
  its own, the rows in sight before the sum, and Escape or Stop stops a sum that takes long. A row that would
  take more than 4,000,000 samples has a dash, and so has the sum with it. A list that has only some of its
  rows decoded has no sum.
- **A list of any length** scrolls from its first row to its last. Where all the items of its chain, every
  analysis's with their parts, are more than 150,000 (`DecodeOptions::list_at_most`), only the rows around
  those in sight are decoded, and the counts give the list its length. A row that isn't decoded yet shows
  about when it is. Copy and Save read all the rows first, on the decode's worker, and stop when pressed
  again. `Decode::list_at_most` changes that number while the decode runs, and `Decode::list_keeps` says how
  many rows stay decoded and where in the recording they are, for a setting of yours.
- **Values** are in hex where their decoder doesn't say how they're written, and `Decode::write_values` has
  them in decimal or binary, on the tracks, in the lists and on the card. An error keeps its decoder's words.
- **Text**: a decoder whose schema declares a kind's text lists its lines, joined from its items'
  bytes, each kind apart where there are several. "As text" shows them as one text. MEM-AP's reads give
  theirs, each read's bytes in memory order, and so do a UART's bytes, in the order its line sent them,
  an I2C bus's data bytes, those written among those read, and an SPI bus's words of 8 bits, MOSI's,
  MISO's and those on several lines each a text of its own. The characters of an item whose row marks it,
  or with a field at the name its declaration calls wrong (`FieldDecl::with_wrong`), are underlined in the
  attention ink.
- **The find** looks through every decoder's items, the notes and the channels' names, and lists what it
  finds in time order. A time typed there, such as "260.3 ms", is somewhere to go, and so is an item's
  citation.
- **The item selected** has a card. At its left are its label, its start and length, its place among its
  like, what it is part of, and what can be done with it. Beside them are its parts as cells, in the order
  they came, each as wide as it lasted but never narrower than its words. Lines join them to the item's
  place on the plot, and the cell under the pointer shows its own stretch there. A press on a cell goes to
  the part it stands for, or brings its stretch into view and opens what it holds, such as a word's bits.
  Under the cells are its other fields, the notes within it, why its row marks it, the values it couldn't
  know and why, its links, each named by its item ("the SWD transfer Read AP 0x0C: OK") with its citation
  on hover, and the items stacked on it that read it. Links and readers select their item.
- **At the same moment**, on the card, draws what else happened around the item over one stretch of time:
  the wires its decoder reads, the analog channels, and what each other decoder found. Around an item that
  went wrong the stretch is longer, and the wires come last. Once an item has been selected for 0.15 s, the
  decoders on other wires decode that stretch, unless it holds more than a window may.
- **The card's arrows** go through the open list where the item is one of its rows, and otherwise through
  its row on the plot as `Decode::step` does (below), whatever the kind. An item off screen comes into view,
  keeping the window's span. The pin keeps a card beside the next one's.
- **A note** has a card too (`Notes::card`): its words, when it lies, what it measures, and what happened
  while it lasted where that is 0.4 s at most. Its arrows go through the open list of notes, and otherwise
  through the notes of its kind, those with none being a kind of their own. A pencil and a bin ask you to
  change it or take it out, and one a program wrote has Note instead, which asks for one that names it. An
  item's card lists the notes within it, the one that names it first (`Note::names`), each with what it
  measures (`Notes::figures`). `Asks::reads` says which of those to read.
- **A note being written** has the card's place. Keep a `NoteForm` for as long as the reader writes, give it
  to `Shelf::writing`, and put your cursors on its ends. `Asks::form` says what they want: to have it added
  or changed, to drop it, or to leave it for something else. That last one is yours to ask about first. What
  they went to comes once the form is gone, or never where you say `ShelfState::stay`. A note can begin with
  no place (`Written::start`). The form then asks for a click on the plot, and Escape takes your cursors away
  again (`FormAsk::Unplace`) before it leaves the note. With
  `NoteForm::adds_roles` they can name a role that isn't there yet. `Written::role` then has its label and its
  look. The name is yours to give it, and it goes into the file with the note. With `WrittenNote::role`,
  `Graph::writing` draws the note's wires in it at once.

A right click on the card's heading asks for the same menu as one on the item's box
(`DecodeState::take_menu`). For its entries, `DecodeState::item_text` gives the item as text, and
`DecodeState::frame_item` fits the window to it with a quarter of its length either side, no closer than the
closest zoom and inside the recording, eased as a zoom step is. On an error, `ItemMenu::error` is what to
add to `DecodeState::expect`, or to take out of it, for an entry that has the reader expect it. With
`Shelf::measures`, the card has a button to put your cursors on the item's ends (`Asks::measure`), and where
notes can be written, one for a note about it (`Asks::writes`).

Where you turn saving on (`ShelfState::enable_export`), what copies can be saved too, for you to write
where the reader picks (`ShelfState::take_export`), offering a name after the analysis's id, as the web
viewer names its downloads: a list's rows as `swd.tsv`, the one from A to B as `a-to-b.tsv`, the pairs as
`pairs.tsv`, the lines of text as `mem.txt`, with the kind after the id where the analysis has several. An
analysis with no id gives `items.tsv` and `text.txt`. For a menu of yours that saves the selected item as
text, `ShelfState::save` takes what `DecodeState::item_text` gives.

`/` opens the find with the caret in it, and N and P go to the next row of the open list and the one before,
or with none open, where the card's arrows go. All three work wherever the focus is but in a field. A list
is one Tab stop: ↑ ↓ Page Up Page Down Home End move its active row, and Enter goes to it. Those scroll the
list from A to B, whose figures are Tab stops, and ← → scroll it sideways where it has no room. Escape in the
shelf gives the plot the focus, unless it closes a menu or leaves a note being written. `keys::KEYS` has
them all.

`Decode::selected` returns a `SelectedItem` with the item's citation, kind, start and end in
axis ticks. Its `end` is `None` while the item is open. Once the decode finds the end, the
next call gives `Some(tick)`. If a gap or the recording's end cuts the item short, its
end stays `None`. With no item selected or held, the call itself returns `None`.

`Decode::step` steps from the selected item as the shelf's previous and next do.
A step goes to the next item of its row on the plot, whatever the kind, and shows it, in the shelf
where there is one. Where the window holds no other item
of that row, a step looks past the window over
the frames that follow: one window after another where its row's counts say items start, 24 at
most. The one found is selected and centred at the window's width. Where none turns up, the window
goes back, the plot says so ("No next item found past this one"), and that way stays off for
the item until another is selected. The reader moving the window, a window you set, or another
item selected ends the look where it is, and a step while a look is under way does nothing.

The decoders' sheet is a `sheet` (below), so the plot stays in use beside it. It scrolls where the window is too
low for it, and Escape, its cross, a press on what opened it or a press elsewhere shuts it. For a new row it
opens on a list, filtered as you type and ranked as the web viewer's lists are, the last picks first while
nothing is typed: the channels you hide, a decoder reading the recording's channels, one reading an analysis
already there, or a preset, which adds several at once and says beside its name what it is: "a stack", or "2
decoders" for a UART's two directions. A decoder on an analysis is offered while it doesn't read it already,
and a preset while not all of it is there. Under the list are your own entries, and the sidecar's citations of
items of analyses the recipe lacks, with where each stands. Taking a decoder shows its form in the same sheet,
a section for each decoder of a preset, with each port on the channel of its name, and the clock that no
channel is named for on the channel with clearly the most edges. The arrow left of the form's title goes back
to the list. "Put it on", or Enter in a field, adds it, right under the one it reads, and shuts the sheet. One
that is there already is refused, saying so.

Where another decode takes the place of one, as for a capture you've converted again, start it with
`Decode::recipe` of the one before, and give that and its state to the new one's `DecodeState::carry_sheet`.
The sheet stays open, with what is typed in it, and nothing in it moves while the new decode is bound. What
the reader presses meanwhile is done then.

For a host that loads modules of decoders, `DecodeState::enable_modules` has the list offer one, and
`DecodeState::take_module_asked` says when the reader asks for it. Give its decoders to `Decode::set_registry`
and what came of it to `DecodeState::module_loaded`. The list then says so, and leads with them.

`modal` draws a dialog of your own: `show` for the dialog, with a `title`, `Rows` for a form's names and
fields, `inset` for what it says of the thing it's about, and its `buttons`, `primary` for the one it's for.

`sheet` drops a sheet down from a control of yours, over the graph: a `Sheet` with a title and what you
lay out in it, and `Entry`s in a `group` under a line for what can be done, each with its drawing from
`icons`, its key, and why it can't be pressed where it can't. The control shuts it again, as do its
cross, Escape, and a press or the focus going elsewhere, unless it `lasts` or that lies in what it
`keeps`, as the graph's plot for a sheet on one of its rows. Show it before the graph in the frame, or
the graph takes the Escape.

The filtered list is yours to use behind a button of your own, from `pick`: `pick::pick` draws
the button a `Pick` describes and, while it is open, the field and the `Choice`s that match what is
typed, each a checkbox where the list takes several at once. It gives the place of the choice taken
that frame. With `Pick::current` the list opens with the choice the button says lit and in sight.

A decoder's name opens its analysis's form. At the top is what it's called, with its decoder's own name where
you haven't given it another. Under that is what it has decoded, or while it has decoded nothing, why where
its channels tell: two ports on the same channel, or a port's channel with no edges in the recording; and where
its decoder stopped, when and why, on one line, whole on hover. Each port's channel is a dropdown naming each
channel with its edges, beside a small trace of it over the window (`Pictures`). Each setting is one control
under its label, its key on hover, with its default under it, and where it differs from the recording's tables,
their value. Where the recording has settings for it, "the recording's" and "yours" go between the two for this
decoder alone. More has the decoder and its version, what each setting does, what it takes from the decode
record, in plain words with the worker's on hover, and each of its items the sidecar cites, with whether it is
current, pending or missing, and why.

The form acts at once, and has no Save. A dropdown's choice is made as it's taken, and what's typed on Enter, as
its field is left or as the sheet is shut. Escape lets go of what's being typed, though with one of the
dropdowns open it closes that alone. A value the decoder doesn't take is refused, saying what it takes, with the
setting marked and the focus back on it once; where the sheet is shut by then, the plot says so. A setting
changed decodes that analysis's chain again, and the window on screen at once, provisional until the pass
reaches it; changed back to what the record holds, the chain takes the record again. "Take it off" takes off the
decoder and what reads it.

A change keeps the selection while its analysis decodes again. Once the decode has settled where
the window holds the item, and the item isn't there, nothing is selected, and the shelf says "The
change leaves no such item here." A change that binds the analyses afresh, one removed or a port
moved, keeps the selection where an analysis of its id is still bound, at its place there.

`Decode::settings` and `Decode::switch_settings` are for a control of yours that puts the recording's tables
back in place of the reader's analyses, in their order: "Use the recording's settings". Then it is "Use my
settings" until pressed again, which puts the reader's back, and any other change lets the reader's go.
`Settings::can_switch` says whether the reader's analyses differ from the recording's tables, their order
included.

`Decode::recipe` gives the recipe as the reader has changed it, so you can save it. `Decode::take_recipe`
has the decode go on with one you kept, for an Undo of yours. What's the same in both goes on as it is.
`Decode::row_of` says where an analysis's first row lies, if you want to bring it into sight.

## The demo

```sh
cargo run --release -p escapement-tickwave-egui --features decode,face --example demo -- web/fixtures/energy.tickwave
cargo run --release -p escapement-tickwave-egui --features decode,face --example demo -- --live 100000
```

A recording opens as its stored view says (above), its trace in its stored colour, else ink. The
probe reads the row under the pointer, a flagged sample with the word "under range". `--live N`
records a synthetic capture at N samples a second, with V and I samples, a range flag, `under_range`
and DIO lanes, as verge's energy captures have when they record DIO pins, and shows it as it is
written. It writes a batch of samples every 10 ms, as an instrument's messages arrive, and hands the
viewer a snapshot at most once a 16 ms frame. The now it passes to the graph is the newest
snapshot's data end plus the time since that snapshot, at most 50 ms past the data. With `--seconds
S` the recording finishes after S seconds and the demo reopens it finished; with `--from S` it
starts S seconds in, those written as fast as they can be before the window shows them. `--trace
FILE` writes every span as a Chrome trace, for Perfetto or chrome://tracing, and `--quit-after S`
closes the window S seconds after its first frame. For measuring a frame, `--window FROM..TO` opens
at a window, in seconds, and `--repaint` draws every frame though nothing changes. As it exits, the
demo logs its peak resident set where the system gives one.

`--recipe FILE` decodes the recording as the file's `[[decode]]` tables say, with the foot and the shelf
under the plot, and `+ Row` in its top bar, with what puts the recording's settings back.
`--decode` opens it with nothing decoded yet, to add decoders from there.
The decoders' recipes are in `crates/decoders/recipes/`:

```sh
cargo run --release -p escapement-tickwave-egui --features decode,face --example demo -- capture.tickwave --recipe crates/decoders/recipes/swd.toml
```

`tests/shots.rs` renders the graph and the strip to PNG files through egui_kittest's wgpu
renderer, in both faces: set `TICKWAVE_SHOTS` to a folder and run it with `--features face` and
`--ignored`. It and `tests/probe_shots.rs` build only with `face`, and `tests/track.rs` with
`decode` and `face`.
`tests/probe_shots.rs` renders the probe's readings the same way, at the window sizes verge's
tests use, over the 600 s recording the view core's `synth` example writes at 100,000 samples a
second, named by `TICKWAVE_SYNTH`. `tests/probe_frames.rs` prints the probe's frame times and
its rest's measurement on that recording and live: run it with `--release`, `--ignored` and
`--nocapture`, held to one core.
