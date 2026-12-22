# Changelog

## Unreleased

A sidecar of format `tickwave-annotations/1.3` may hold `[[persistence]]` tables. Each declares a
persistence view: a window around every occurrence of an anchor, laid over the others as a scope's
persistence display lays its sweeps, each pixel shaded by the share of the occurrences that pass
through it. An anchor is a digital channel's rises, falls or edges, the start of each decoded item
of a kind, or of each annotation of a kind. A table can take its occurrences from one span, and
keep only those where a channel is painted a role. `persistence="<id>"` shows one in a view or an
inset in place of the timeline, growing denser as its key counts the occurrences in. In a view,
cursors and a selection measure time from the anchor. The Open page lists a recording's persistence
views in a dropdown, and its link names the one shown. `tickwave render --persistence <id>` draws
one as an SVG or a PNG, and `tickwave annotations check --persistence <id>` fails where a page's
view is missing, left out or has no occurrence. `tickwave-persistences` tells a page an element's
views, and `tickwave-persistence` when one's fold starts and completes. tickwave 0.2.0's viewer
shows such a sidecar without its persistence views, and says so under the view.

`tickwave-viewer` shows persistence views too. Where the sidecar declares any, a Persistence
dropdown at the end of the toolbar lists them, and `--persistence <id>` opens on one. A view takes
the plot's place and grows denser as the key under its time axis counts the occurrences in. It
takes the plot's wheel, drags and keys inside the window around each occurrence, and Home, or Fit
the window around each occurrence in the View menu, shows that whole window again. Cursors A and B
in the readout, and a selection in Measurements, give their times from the anchor. A view whose
anchor, paint or span needs decoded items folds what the viewer's decoders give.

For hosts of the native renderer, `Graph::persistence` draws one of a recording's persistence views
in place of a graph's rows, folding it on the viewer's query thread a slice at a time.
`Shown::persistence` says what the view showed, as a `Folded`: for each anchor, a `FoldedAnchor`
with the occurrences folded, their total and the key's line; whether the fold is complete; and the
view's window, cursors and selection in ticks from the anchor. A `DecodedGraph` feeds the fold from
its decode, and its tracks keep their room while a view shows. `Palette::rule` colours the view's
anchor rule. The view crate's `persistence::Fold` steps within a `Budget`: at most
`Budget::occurrences(n)` occurrences a step, and with `.pixels(n)` about that many pixels drawn,
which `STEP_PIXELS` sets for a host stepping between frames.

Save on the Open page takes a channel's move and a merge's alignment of any number of ticks, at
any sample rate.

On the Open page and in `tickwave-viewer`, decoders on a shaped capture read its channels moved and
trimmed, as the recording Save writes holds them. They start again once a move or a trim settles: as
you let go of a grip, a trim bar or a key, type a Time, or trim to the selection. The panel, its
dialog and the decoders stay as set. A decoded item's citation follows its channels' ticks, so an
item selected on a moved channel goes, and so does one a trim leaves out. In a merge, a channel's
own move lands on a whole number of its own instrument's ticks, as Save writes it, and an alignment
takes any tick. A persistence view on a shaped capture folds nothing while a channel is moved or
trimmed, and says it folds the capture as converted.

A trimmed analog channel's data stops where its trim does. Its readouts and statistics leave out the
part of the last sample's period past the trim, and samples the instrument lost show only inside it.

A merge saves when every channel is trimmed into samples its instrument lost before the first or
after the last. It was refused. A trim keeps the lost samples that lie whole inside it, and the
merged recording states how many.

A merge's progress, on the Open page and in `tickwave merge`, stays within its total. Where a
conversion trims a channel, its progress counts only the items it keeps.

A recording opened on the Open page comes into view in one step, and not while a button is held. A
press made as the page scrolled to it could be lost.

After a merge, the Open page's report of what the merge carried, left out or renamed reads as
sentences.

`tickwave merge` and the Open page's merge copy each channel's blocks as its recording holds them,
rather than compressing them again, so a merge takes less time. A channel is encoded again where it
can't be copied: it is cut, stretched or moved by part of a tick of its recording, it holds a gap or
a break, or its recording's ticks aren't a whole number of the merge's. `--level` and `--block-kib`
apply to those channels alone. Copying changes a merged file's bytes, but not its content id. In
`tickwave-viewer`, Cancel stops a merge without waiting for a large channel to finish.

For hosts of the native renderer, `Graph::shaping` shapes a graph's rows as the Open page's editor
does, from a `ShapeState` the host keeps. A grip at the left of each row's name moves its channel in
time, landing an edge of it on another row's, or moves its row among the rows. A bar at each end of
the channel's data trims it, and the part left out fades. Each takes keys and reads to a screen
reader, and `Shown::shape_change` says what a frame changed (`ShapeChange`).
`ShapeState::set_groups` puts channels in groups, each under a band with its name, and a row moves
only among its group's. A grip on the band moves the whole group in time and reports
`ShapeChange::Aligned`, and `ShapeState::align` and `set_align` hold each group's alignment.
`ShapeState::moves` gives each channel's whole move, at which the graph's viewer reads the
recording. `ShapeState::set_steps` gives each channel's source tick, and a channel's own move then
lands on whole ticks of its source (`ShapeState::landed`). `Graph::names` shows channels under names
the host gives. The view crate's `Recording::moved` reads a recording with its channels moved,
through the same bytes and cache. It puts a move of whole source ticks on the source's timeline, as
the recording Save writes keeps it, so channels moved apart by whole ticks still decode together.
`Recording::shaped` takes trims beside the moves, a `shape::ChannelShape` a channel, for a decoder
to read. `Recording::trim` gives the span a channel is trimmed to. A read that doesn't follow a trim,
such as a query, refuses with `Error::Trimmed`, and a recording still being written takes no trim
(`Error::TrimLive`). `ShapeState::shaped` gives the shape in that form.
The view crate's `shape` module gives the editor's rules: where a drag snaps, what a trim keeps,
how far a key moves a grip or a bar, and where a channel's own move lands (`on_source_ticks`).
`Decode::restart` binds a decode again on its worker over what its opener opens now, such as the
recording moved, keeping what it started with, the reader's analyses and the selection where the
item is still there. The decode crate refuses a wire analysis over channels that a recording read
moved puts apart by part of their source's tick (`BindWire::Apart`).

The import crate's `capture` module describes a capture's channels, and converts or reads it, as
`tickwave convert` does. A `convert::Progress` can give a stop flag, which ends a conversion with
`convert::Error::Stopped` and a merge with `merge::Error::Stopped`. `merge::Input::mapping` says where
a channel's source's ticks lie in the recording it comes from. The format crate's
`Writer::copy_block` takes a block whole from another recording of the same source, writing its
frame as it is, and `encode::Options::copied` gives the encoder a channel's blocks to take that way.
Rust callers matching the import crate's `convert::Error` or `merge::Error`, or the format crate's
`WriteError` or `EncodeError`, need a wildcard arm: each can gain variants.

`tickwave merge --anchor` lines recordings up by an event each one saw: the start of an annotation,
`@<id>`, or a digital channel's first rising or falling edge, `<channel>:rise` or `<channel>:fall`,
at or after `@<time>` where one is given. Each recording moves so its anchor lands on the first
recording's. `--anchor <n>=<anchor>` gives one recording its own, for a line each instrument names
differently. `--overlay` overlays the analog and derived channels the recordings share by name, and
puts the merged recording's sidecar beside it, holding the overlays and the annotations the
recordings carried.

`tickwave` colours its messages only on a terminal, and not where `NO_COLOR` is set, so a pipe, a
log file or CI gets plain text.

`tickwave chart` writes a `<tickwave-chart>`'s data from the sidecar annotations of recordings, as a
recipe, `tickwave-chart-recipe/1`, describes it. A reader who downloads the recipe with the
recordings can write the same charts again, and `--check` says whether published charts are current.

The decode crate's `Decimal` orders by number: `2.5` is below `10`, and `20` and `20.0` are equal.

Page scripts reading `selectedItem` or the detail of `tickwave-item` must check for a null
`end` before using it as a tick. The view fires `tickwave-item` again with the same citation
when it finds the selected item's end. A gap or the end of the recording can leave it
null for good. In that case the event doesn't fire again.

Rust callers of egui's `Decode::selected` now read `SelectedItem.start` and `SelectedItem.end`
in place of `SelectedItem.span`. The end is an `Option<i64>`, with `None` for an open or cut item.

`tickwave render` draws a window of a recording as an SVG or a PNG, as a view draws it, for a
README, a paper or anything else that takes an image: the digital lanes, the analog rows with their
value marks, the rows a sidecar overlays, a decode's tracks and the lane of notes, on one time axis.
`--window START..END` gives the window, as `tickwave open --window` takes one, or `--annotation` the
one an inset shows an annotation or a decoded item over; with neither, it's the stored view's span,
else the whole recording. `--channel` gives the channels, else the stored view's, else every one. A
decode runs to the recording's end before anything is drawn, from the decode record where it's
current. Where none is, render says so first and names the `tickwave decode --record` command that
writes one. A trace's series colour is the page's `--series-<name>` where the page sets it, else
the design system's value of it, as each role's colour is, and a series the design system doesn't
name takes the trace's own colour. An SVG keeps its text as text, set in subsets of the project's
fonts that it carries, and follows its reader's day or night. A PNG takes one face's colours, with
`--face`, at `--scale` pixels a CSS px. Each release archive holds the fonts' licence texts.

In an inset or a figure from `tickwave render`, a crowded track now shades columns from a
decode record with the same bucket boundaries the full view uses.

A sidecar of format `tickwave-annotations/1.2` may hold `[[overlay]]` tables. Each draws two or
more analog or derived channels in one row, on one value range or each on its own, as a scope
overlays its traces. A view, an inset, `tickwave-viewer` and `tickwave render` draw them. The row's
names column holds its label and a key of each trace's line and name. Traces on one scale share its
marks, and under scales of their own each trace's marks stack beside its line. Pointing at the row
reads every trace, a line each. A shared scale zooms and moves as one, and scales of their own move
together, each by the same share of its range. Home shows each trace's whole range, and a double
click fits each. `tickwave annotations check` reports an overlay that breaks a rule. tickwave 0.2.0
and earlier read such a sidecar without its overlays, and say so in a note.

The native renderer draws the overlays a recording declares unless the host chooses otherwise:
`Graph::overlays(Some(&[]))` draws each channel in a row of its own, and a list of some of the
declared overlays draws those. `Palette::series` holds the host's colour for each series a trace
may name, and `Palette::dashes` the line patterns later traces take by their place, which
`Palette::from(&Face)` fills. `Reading::traces` names the channels an overlaid row's reading read,
and `ViewState::overlay_heights` keeps the heights a reader gives overlaid rows.

A scale's marks never carry a digit finer than the channel's resolution, in a view, the native
renderer and `tickwave render`: a channel that holds 100 mV at a 1 mV step reads 100 mV to 101 mV.
On a narrow range that leaves one mark, or none. At a trace's whole range, the native renderer
marks the range's two ends, as a view does, and it rounds a shared overlaid row's range once, over
every trace. The view crate's `scale::range_marks` takes the channel's resolution.

A derived channel of two `int` channels that the format keeps as 64-bit floats, as it does once
their codes would pass 64 bits, reads to its step in readouts and on its scale, as one it keeps as
integers already did. The format crate's `samples::Product::step` gives a derived result's step.

The render crate's `render_with` draws from a `Decode` the caller binds (`Decode::bind`), runs
(`run`, after `from_start` names any analysis the decode record doesn't give) and finds a decoded
item's span in (`item`), so one decode finds a cited item and draws its tracks. It refuses a
decode bound over another recording. `DecodeOptions`, which the native renderer's decode takes,
gains `tally_within`, the span a forward pass's tally counts, which a render keeps to its window;
a host that writes `DecodeOptions` out field by field gives it as `None`, the whole recording. The
view crate's `Recording::try_notes` and `Recording::notes_anywhere` are public: a window's notes as
a lane lays them out, without a query, and whether any lies on given channels anywhere in the
recording.

A long item no longer disappears just because an exact window stops decoding before it closes.
A break in the box's right edge marks the unknown end, with a question mark where it fits.
A slash means the recording doesn't show the end. Selected and the tip say why.

Wide views can show counts even on sparse decode tracks. Zoom in to see the items.

After a decoder settings change, the tracks on screen redraw sooner, before decoding finishes.

Decoded items stay visible at the edges as you zoom in several steps in a row.

After a decoder settings change, `settled()` waits for the tracks to redraw.

On a recording with a decode record, changing cJTAG's least TDO element, its PAD driver or whether
TDO counts as driven while unknown redraws the tracks on screen at once with their final items,
rather than provisional ones until decoding catches up.

The decode crate implements version 1.2 of the decoder contract. A stacked input may name the fields
it reads of a kind (`UpstreamDecl::with_fields`), and the host delivers only those. A setting may be
marked as changing only its decoder's output (`SettingDecl::output_only`). A decoder built with
`Definition::new` targets 1.2 and receives its upstream's items without who drives each field. One
that needs them targets 1.1, with `Definition::with_contract`.

In 1.2 a decoder calls `Out::cut` when a gap or the recording's end cuts an item short.
Rust callers constructing `Op::Close` supply `cut` (`None` for an observed end).
Matches on `Delivery::Lost` and `Delivery::End` need `..`. Both now carry an optional
`unfinished` tick and are non-exhaustive. A decoder passes that tick with
`Exchange::lost_with` and `Exchange::finish_with`. `Cut` is non-exhaustive, so a match on
it needs a `_` arm. `tickwave decode --json` keeps the numeric
extent and adds `cut` on cut items. All eight reference decoders change output version.
Regenerate their decode records with `tickwave decode --record`.

Views and insets stay sharp when you zoom the page or move it to another display.

A renamed channel's trim handles use its shown name for screen readers.

`tickwave convert saleae` and the Open page convert an export whose files record different rates in
one go, such as a Logic MSO's analog files at 25 MS/s beside its digital files at 1 GHz. The
recording ticks at the fastest rate. An export whose rates don't all divide the fastest is refused,
and the message names both files. A version 0 export whose digital edges are finer than its analog
files' rate converts at a rate fine enough for both. An export whose analog files begin before its
digital files converts too, the recording starting with the analog channels.

A decoded track you drag by its grip shows faded where it will land, and the tracks around it slide
aside; Escape puts it back. A track with no other track to move among has its grip dimmed, and its
tooltip says why.

Escape cancels a track's drag in Safari too. A decoded item you selected stays selected when the
decoders change, where the item is still there; on a slow machine it was sometimes let go. A
focused grip's or ⋯'s ring stays clear of the track's name, and a row label the grip and ⋯ reach is
hidden while they show, rather than left half covered.

A view's annotation lane shows an annotation's `number` value before its label, as the native
renderer's does. A note in a crowded lane no longer overlaps another in its row.

`tickwave-viewer` has Keep values fitted in its View menu: every trace fits the values in view and
follows them, and its scale takes no gesture. It keeps the choice across launches. A web view with
`values="fit"` keeps its analog rows fitted the same way, its `values` property reflecting the
attribute. The native renderer's `Graph::value_gestures(false)` turns a graph's value gestures off.
The desktop crate's `kept` and `keep` read and write an app's own keys in its settings file and
leave its other keys alone. A crash while `keep` writes leaves the old file whole.

A sidecar's `[view]` may name a derived channel among its `channels`. tickwave 0.2.0 and earlier
refuse such a sidecar.

Each release attaches `tickwave-viewer` too, for Linux on x86_64, macOS on Apple silicon and Windows
on x86_64. The macOS and Windows programs aren't signed, and nobody has tried them by hand yet.

`tickwave-viewer` is a desktop app that opens a finished recording. Its analog, derived and digital
channels share one time axis, each trace on its own scale. A and B cursors snap to a digital lane's
edges, and Δt gives the rate a period that long makes. Measurements reads every shown channel at the
cursors and each digital lane's periods between them. Over a selected span it gives each digital
lane's edges, the periods of the lane you choose, and each trace's samples, least, mean, greatest
and integral, charge or energy where the unit makes one. A span holding a gap in a lane says so.
Copy copies the readout's lines. A screen reader announces A, B, Δt and each measurement as they
change. `--at` opens it at an annotation or a decoded item, and `--window` at a span.
`tickwave open --native` starts it from the command line. It wears day or night as the desktop is
set, holds still when the desktop asks for reduced motion, and keeps drawing while a file dialog is
open.

`tickwave-viewer` takes files as the Open page does: a recording with its sidecar's files, a folder,
a zip, or several recordings, which it lists for you to open one at a time. Open an address…, or an
address on the command line, reads a recording from a server as you move through it, with its
sidecar from an address or a file. While you pan or zoom steadily along it, each request also
fetches the parts just ahead. The recording shown stays until the next one opens. Where the plot's
data doesn't load, the viewer asks for it again every three seconds. A recording that won't open
says why, in the Open page's words. A file cut off before its end offers Repair a copy…, which
writes a repaired copy where you choose and opens it. One read by its address or from a zip says to
download or unzip it first, then finish it with `tickwave repair`. View → Recording details lists
the recording's details as the Open page does, and the window takes the recording's title. A sidecar
with no file on disk to write to, as one read by its address or from a zip, asks where on its first
save.

`tickwave-viewer` converts and shapes captures, and merges recordings, as the Open page does. A
capture converts as it opens, every channel under its own name: the toolbar says each pass as it
runs, Cancel stops it, and a list under the plot describes the capture. Grips and trim bars in the
plot, the list's Time fields and Trim to the selection move and trim its channels, and a name typed
in the list shows in the plot as it is typed. Save writes the recording where you choose, with the
list's settings and the plot's moves and trims, and opens it; Shape again goes back to the capture.
A capture shaped and not saved asks before the window closes or another file opens. Notes and
decoders on a shaped capture go into the recording Save writes, in a new sidecar beside it or, with
Save with its sidecar, bundled in it. Add…, after Open's controls, takes another recording, a zip or
a capture to merge with the one shown, and its ▾ an export's folder. The merge opens shaped: each
recording's rows sit under a band with its name, whose grip moves the whole recording in time and
lands an edge of it on another's, and the list heads them with the recording's name, Aligned by and
Remove. Save merges the recordings where you choose, with the list's settings, the plot's moves,
trims and alignments, and their generated annotations, then opens the result. Shape again goes back
to the merge.

`tickwave-viewer` reads the sidecar beside the recording, or one you open. Where a sidecar has
problems, it lists them a line each and opens the recording without it. The annotations on the
channels shown sit in a lane over the first row, as in a web view, and a click on one shows it. The
stepper on the toolbar steps through one kind of annotation, or through the selected decoded item's
kind. The Annotations panel searches them, lists what reading them left out, and shows an
annotation's text and its measure's reading. Edit opens an editor beside the plot: each change
shows in the plot before you save it, a list holds every annotation in the sidecar, and a copy of
the recording can bundle the sidecar. Closing the window or opening another recording asks first
while there are changes not saved. The viewer runs the sidecar's decoders and any you add, drawing
their tracks and the Selected, List and Text panel. Add decoder… works before anything is decoded,
and a decoder you add, change or remove goes into the sidecar's `[[decode]]` tables. Where the
recording's decode record doesn't give a decoder's results, a line above the plot says why and how
far decoding has come.

`tickwave open` takes `--at` and `--window`, which open the page at an annotation or a decoded item
and over a span. `tickwave open --native` hands them to the app with `--annotations`, and takes a
recording or a sidecar by its address.

The native renderer draws several analog or derived traces on one time axis with `Graph::traces`,
each keeping its own scale, and places A and B cursors with `Graph::cursors`. `Viewer::open_bytes`
opens a finished recording from the bytes an opener gives, such as a file in a zip or one the host
reads over HTTP, and such a viewer's `reopen` calls the opener again. `Viewer::annotate` reads a
sidecar's annotations into an open viewer in place of those it has, over the same file and cache.
Its decode view selects a decoded item by citation, and its side panel offers the host its
List, Text and selected item to save, each named after its analysis as a view names its downloads.
`Decode::selected` names the selected item, and `Decode::step` and `Decode::can_step` step from it.
`DecodeState::add_decoder` opens the decoder dialog from a host's own control, and `panel::pick`
gives a host the panel's filtered list behind a button of its own. `Decode::record_line` gives the
line on the decode record that a view shows above its plot. Its `face` feature adds
`Palette::from(&Face)`, the graph in the Escapement Project's desktop face.

The native renderer's graph takes the web view's gestures. The wheel over the plot or a decode's
tracks zooms time, and Shift with it or a sideways swipe moves along it, as a drag does, held inside
the recording. A double click on a decoded item zooms to it. A trace's value scale zooms its values
with the wheel, Ctrl or Cmd and the wheel, or a pinch, moves them when you drag it, and fits them on
a double click. Tab to it or click it, and it takes the web view's keys, Home showing the channel's
whole range. Once a trace's values are zoomed in, dragging the trace moves them too. A vertical drag
or the wheel on the plot no longer moves a trace's values, a drag on its scale no longer zooms it,
and a double click on the plot no longer fits it. Over the rest of the names column the graph leaves
the wheel to the host, and `Shown::scales` says where the scales lay. `Graph::wheel_after_press`
zooms only after a press in the graph, for a graph inside a scrolling area. In `tickwave-viewer`,
the wheel over the lanes' and tracks' names scrolls rows that run past the window.

The native renderer's graph draws its analog and digital rows in the order `Graph::order` gives,
interleaved, and `tickwave-viewer` keeps the stored view's order. Each row has a handle on its lower
edge in the names column that sets its height, as in the web view, and `ViewState::heights` keeps
the heights. A graph of a fixed height keeps it: a trace's handle trades with the row below, and a
lane's takes its height from the traces. Where the traces at their least leave the lanes too little,
the lanes give way, down to 24 points each. `Graph::least_height` gives the least height a graph
draws at. A channel this version can't read keeps its row and says so, and `tickwave-viewer` lists
such channels in its Channels menu.

The native renderer's graph draws a recording's annotations as the web view does, in a lane of notes
of its own above the first row, three label rows tall, which a graph of a fixed height takes from
its rows. A span shows as a bracket and a point as a tick, each with its number and label where they
fit, on the channels shown, a span that starts before the window included. Where the lane has no
room for every note, the names column beside it says how many it left out. A click on a note brings
the window round it and focuses it (`ViewState::note`), and `Shown::clicked_note` reports it; with
`Graph::cursors`, a click between notes places a cursor. The graph decides whether the lane shows as
it first draws its viewer, by whether the recording has annotations then, and keeps to that through
`Viewer::reopen` and `Viewer::annotate`. `Graph::notes(Notes::Always)` shows the lane for a
recording that gains annotations later, and `Notes::Never` leaves it out. `Graph::empty_notes` gives
the words an empty lane says, and `Graph::note_rules` rules every note's bounds across the rows.

The native renderer's graph selects a span as the web view does: drag along the time axis, or
Shift-drag on the plot or a decode's tracks, where a plain drag pans as on the plot. Coming onto
the axis or clicking it says so until you have selected once, and a click there places no cursor. A
drag that moves nothing says to Shift-drag. A drag that starts on the Live toggle does nothing.

A focused plot in the native renderer takes the web view's keys. ← and → glide along time, ↑ ↓ + −
zoom, and Home shows the whole recording with each trace at its whole range; each step eases as
`Graph::motion` says, and jumps where the graph's frames are slow. Enter places cursor A, then B, at
the middle, and Shift and Enter places B; under decoded tracks Enter selects the item under A,
zooming in first where a track counts its items there. Tab to the plot and a hint names its keys,
as after any key press or screen reader's focus, though not after a click. Home's whole range
reaches zero where the graph includes zero, and while a recording is being written Home leaves each
trace fitting it. The hint and a track grip's tooltip say the arrows in words where their font
lacks them. `Cursors::place_at` places a cursor at a tick, and `Graph::press` takes a key for the
reader, as `tickwave-viewer`'s new View menu does with Fit the whole capture, Zoom in and Zoom out.

The native renderer's graph asks a failed query again three seconds after it draws the failure,
and every three seconds after that until an answer lands. `Viewer::failure` keeps the failure until
then.

A graph with decoded tracks stops drawing once its decoders have finished and nothing moves. Its
tracks take clicks but not the focus: a click or a drag on them gives the plot the keys, and Tab
passes over them.

The native renderer's side panel takes the web view's keys. Its tab row, its List and its Text are
one Tab stop each. Escape in the panel gives the plot the focus. Selected's previous and next look
past the window where it holds no other item of the kind, as a view's stepper does. A change to the
decoders keeps the selected item while its analysis decodes again, and across a change that binds
the analyses afresh where an analysis of its id is still bound. Where the change leaves no such
item, Selected says so.

`escapement-tickwave-desktop` is the Escapement Project's face for its desktop apps in egui: the
design tokens and fonts, egui's widgets set in them, a focus ring, following the desktop's day or
night and its reduced-motion setting, a face the user keeps, and work and file dialogs that leave
the window drawing. Its fonts draw ← → ↑ ↓ in every role, and its focus ring shows after a key press
or a screen reader's action, not after a pointer press, though a text field a click focuses has it.
`picker::pick_files` and `picker::pick_folder` ask for several files or a folder the same way.

The view crate's `Recording::periods` counts a digital channel's periods over a span as the web
viewer's readouts do, a block at a time in bounded memory, and says which span it read.
`readouts::PeriodCounter` counts them from edges handed to it, and `readouts::period_stats` and a
measure's reading count them the same way. Past 2,097,152 distinct periods a span keeps its count,
least, most and mean, and has no median: `PeriodStats::median` is an `Option`, and a `PeriodStats`
is built only by the crate.

No period runs across a gap, where the instrument lost edges, in a span's periods or a measure's
rate and period: after a gap, the clock counts from the level the gap ends at. Over a span holding
gaps, the readout says how many beside each channel's edge count and periods. The view crate's
`readouts::period_stats` and `readouts::measure_reading` take a span's gap ends, which
`Recording::gap_ends` gives, and `PeriodCounter::gap` takes each in order with the edges.
`Periods::gaps` holds the gaps a span meets.

The view crate's `MarkerQuery::notes` asks for a window's markers as an annotation lane lays them
out (`NoteLane`): those that meet the window on the lane's channels, a span that starts before it
included, placed as the web viewer places them. `MarkerAnswer::notes_anywhere` says whether any lies
on those channels anywhere in the recording. The crate's `notes` module lays a lane out as both
renderers do (`notes::layout`) and gives the window round a note (`notes::around`). For a sidecar
given with `Recording::with_sidecar`, `markers_left_out` names what a later version of the format
holds that this one doesn't know, as it does for a bundled sidecar.

The view crate's `Recording::title` and `Recording::meta` give the title and metadata a recording
states, and `Recording::shaping` how each stored channel was moved and where it keeps its source's
data. `readouts::format_source_interval` writes an interval in a source's own ticks, and
`readouts::format_bytes` a size in bytes, as the web viewer writes them. `time::parse_span` reads a
span `START..END` as both binaries' `--window` takes one, refusing a span with either end missing.

The import crate's `repair` module writes a repaired copy of a recording cut off before its end, as
`tickwave repair` does, with each annotation generator's file beside it. Its `recut_file` writes a
recording again with blocks of the usual size, as `tickwave recut` does, and its `Recut` says what
that wrote.

Where a zip can't be read, the reason given after "it isn't a zip archive tickwave can read:" reads
differently, as does a sigrok `.sr` file's after "not a readable zip archive:".

The decode crate's `Recipe::to_tables` writes a recipe's analyses back as `[[decode]]` tables.

`tickwave verify`, `repair`, `recut` and `bundle` take a recording with thousands of gaps or breaks
in one block, as the default block size gives a channel with many short losses, where they refused
it.

`tickwave repair` finishes a recording cut off just before one of its index's pages, where the copy
it wrote didn't read.

`tickwave convert`, `tickwave verify --against` and the Open page read a long sigrok `.sr` file much
faster.

The browser's WASM modules build to the same bytes from the same sources and tools, wherever the
checkout and Cargo's caches are.

Every viewer draws an analog trace as a straight line from each sample to the next: the web,
`tickwave render` and `tickwave-viewer`. A NaN sample leaves a gap, and a sample with no
neighbour to join draws as a dot. A fitted scale takes what the line draws in the window, out to
where it crosses each end, in a timeline and a persistence view alike.

An analog row's names column keeps room for the widest label its unit can take, on the web, in
`tickwave render` and in persistence views, so zooming or moving a value scale leaves the plot
where it is.

A trace on a channel this version can't read takes no row in a persistence view, and the key says
it's unavailable, on the web as in `tickwave render` and `tickwave-viewer`. The other traces keep
their colours and dashes.

On the web, a persistence view folds again when the decode's analyses or their settings change.
Where two analyses paint one channel, each paints where it does, the later over the earlier. The
decoder dialog names channels as the view shows them when it says why an analysis may decode
nothing. A value scale takes a drag after a double click. An open view's readout keeps its line
from the first frame.

In `tickwave-viewer`, a persistence view's key draws each trace's swatch a whole period of its
dash long.

`tickwave open --persistence <id>` opens on one of the sidecar's persistence views, in the browser
or with `--native`.

## v0.2.0

Each release attaches the `tickwave` command-line program, with its viewer, for Linux on x86_64,
macOS on Apple silicon and Windows on x86_64.

A view decodes protocols in the browser, as the native renderer does. The `[[decode]]` tables of a
recording's sidecar say which decoders run, and each analysis draws as a track under the plot, its
items in the side panel's Selected, List and Text.

A sidecar of format `tickwave-annotations/1.1` may hold `[[decode]]` tables, and an annotation's
`ref` may cite a decoded item, as `<analysis>/<kind>/<anchor>`: the annotation takes the item's
span, channels, label and values. A page may cite a decoded item directly, as it cites an
annotation.

A recording can hold a decode record, which `tickwave decode --record` writes: what decoding it
gives, so a view draws each decoded track, and any stretch of it, at once rather than decoding from
the recording's start. `tickwave decode --check` exits with status 3 where the record is missing or
stale for the sidecar's tables and this version's decoders, and 4 where it is broken. With `--full`
it also decodes the recording again and compares the results.

`tickwave decode` runs a recipe's or a sidecar's analyses over a recording and counts each kind's
items. `--kinds` names the kinds to count, `--from` and `--to` keep the items in a span, and
`--json` writes each item as a line of JSON.

`tickwave annotations check --decode` resolves a sidecar's references to decoded items, from the
recording's decode record where it is current, and reports one that names no item. `--cite` checks
an item a page cites directly, and `--full` compares each cited item with one decoded from the
recording's start.

`tickwave bundle --check` says whether a recording is the copy bundling its sidecar would write,
leaving the decode record aside.

Two more decoders: `swd-sessions`, stacked on SWD, groups its transfers into sessions between
pauses, with their counts, clocks and errors; `clock` finds a clock's sessions and bursts on any
digital channel, and the periods it runs at.

For decoder authors, the contract is at version 1.1: a kind may declare a measure and be a summary
kind, a setting may be a time or a decimal, and a decoder may write its state as bytes, with a
restorer that makes a decoder from them.

The SWD decoder shows each run of WAITs to one request as an item in a row of its own: how many
WAITs, how long they lasted, and how the retry was answered, or that none came. Each WAIT links to
its run, and a transfer's acknowledge part says its acknowledge. A recording's decode record from
an earlier version is stale until `tickwave decode --record` writes it again.

A view shows fewer controls, one for each job. Fit and the zoom steps are in the toolbar's ⋯ menu,
which names their keys, and each tab of the side panel keeps its other actions in a ⋯ menu of its
own. The List picks its analysis and what it lists from dropdowns, and its kinds from a list you
filter by typing. It can list the selection, the span from cursor A to B, or the selected session:
the decoder decodes that span for it, whatever the plot shows. Decoders are set in a dialog, and the
side panel keeps to the results: the selected item, the List and the Text. Add decoder…, in the ⋯
menu beside Panel, finds a decoder or a stack as you type and opens its form, which names each
setting in words, with the name a recipe gives it on hover. A decoded track's name opens the same
dialog, and Save makes its changes at once. A track's grip, and its ⋯ menu, move it among the tracks
beside it, and the sidecar's tables keep that order. The same ⋯ menu removes it. Use the recording's
settings is in the menu beside Panel. The stepper on the toolbar steps through the selected item's
kind. Shift-drag on the plot selects a span, and a double click on a decoded item zooms to it. In a
view at least 1200 px wide, the panel opens beside the plot. A view that names its sidecar has one
Download control, for the recording and its files.

The Open page shows fewer controls too. Choose files and Add a capture or recording each offer a
folder in a menu beside them. Save's menu has Save with its sidecar, which saves one file holding
the recording and its sidecar, as `tickwave bundle` writes it, and Download the sidecar. Shape again
and Trim every channel to the selection are in a menu beside Save. A channel's exact times are
behind its Time, and a note's channels are in a list you filter by typing. Lining up recordings to
merge, a recording let go within 24 px of another's edge lands on it, its alignment shows beside the
pointer as you drag, and holding it at the view's edge scrolls the view.

The native renderer's side panel is reworked the same way: the List's and the Text's analysis from a
dropdown, the List's kinds from a list you filter by typing, and a ⋯ menu for each tab's other
actions. Decoders are set in a dialog, as in a view: a track's name opens its form, which names its
settings in words and saves them as one change, and its grip and ⋯ menu move it among the tracks
beside it. Add decoder… and Use the recording's settings go in a menu the host places
(`Decode::menu`). Its List can list the selection or the selected session, decoded for it, as a
view's can. Its Selected tab keeps previous and next.

A part's bits show once each of them fits, so bits of different widths never overlap.

`tickwave convert` no longer takes `--no-codes`, and the Open page no longer offers to store analog
values as floats. A conversion stores an analog channel as the instrument's integer codes wherever
they give back every sample exactly, and as 32-bit floats otherwise. For the Rust crates, the import
crate's `convert::Settings` has no `codes` field.

For the Rust crates, a program builds the format crate's options and declarations through
constructors rather than struct literals, so they can gain fields without a break. `WriteOptions`,
`Finish`, `Shaping`, `View` and `Auxiliary` start from `Default`, and `Declaration`,
`DeclaredChannel`, `Offset`, and the decode record's `Place` and `Expect` from `new`. A digital or
analog `DeclaredKind` comes from `digital` or `analog`, `Bundle::Generated` from
`Bundle::generated`, and `Derived` from `multiply` or `subtract`. Each `with_` method sets one
field. `IntCoding` and `SourceHeader` start from `new`, and their fields are set after.

`--block-kib` takes at most 2048, and a larger value is refused as the command line is read. The Open
page's Block size refuses one too, before it converts.

An inset of a decoded item cited directly has the item's label as its caption from its first frame.
Without a decode record, the first frame waits up to half a second for the decoders to reach the
item, and shows the citation where they haven't.

On the Open page, a change to the decoders that can't go into the sidecar says why.

On the Open page, a note you add or apply no longer takes the focus to its label when you have moved
on to another field while the editor was taking it.

A decoder added where the sidecar has a generator of the same name takes the next name that is free,
such as `swd-2` beside the SWD example's `swd` annotations, so it can go into the sidecar. Its
items' citations begin with that name. A page's recipe that takes a generator's name is refused.

The Open page says when a recording was cut off before its end, or is still being written, and that
`tickwave repair` finishes it.

In a narrow view, a decoded track's name shows, cut short, where its first row's name left it no
room: that row's name is cut or left off instead.

## v0.1.2

Protocol decoding, in the native renderer. Decoders for SWD, JTAG and cJTAG, with JTAG-DP, ADIv5
and MEM-AP stacked on them, draw their items as tracks under the graph. Zoomed out, a track shows
how many items start in each column; zoomed in, each item, its parts and their bits.

A side panel shows the selected item in full, and steps to the items before and after it and to
the items that read it. It lists an analysis's items, and joins an analysis's bytes into lines of
text. Its Decoders tab changes an analysis's settings, adds a decoder or a whole stack, and
removes one. A changed setting decodes the window on screen again at once, marked provisional
until the full pass catches up.

A recipe file's `[[decode]]` tables say which decoders to run over a recording, and on which
channels. Recipes for SWD, JTAG and cJTAG come with the decoders, and the renderer's demo opens a
recording decoded with `--recipe`.

`escapement-tickwave-decode` is the contract a protocol decoder is written against, and the host
that runs decoders. A decoder that breaks the contract is refused, never a panic.

On a phone or tablet, a tap on a reference or a chart's point shows its figure without leaving it,
and the next tap closes it. A figure that opens a recording has an Open link under its trace, so a
finger can open it with no note lit, and a chart's figure opened by a tap has one beside the
series' name. A finger held on a reference or a point that turns into a scroll no longer leaves
the figure open.

A view's readout has Clear, which removes the cursors and the selection.

On a narrow screen, a view's key of roles that doesn't fit on the toolbar is cut at its end, so its
first roles stay in view beside the zoom buttons.

## v0.1.1

A recording on another site opens when that site sends `Access-Control-Allow-Origin`, as GitHub
Pages does.

A page opened from disk can load the elements and its recordings from a site.

The elements leave keys held with Alt, Ctrl or Cmd to the browser, so Alt with an arrow goes back or
forward while a view has the focus.

An inset that opens a recording marks where a click or Enter opens it: "Opens here" on the note
lit, or at the start of the span shown when the keys' focus is on it.

## v0.1.0

Initial release.
