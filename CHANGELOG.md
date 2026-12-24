# Changelog

## Unreleased

A page reads a recording and its bundled annotations through the view crate, as the native viewer
does, in place of TypeScript of its own. What a view shows is the same, except that a page refuses
to read a recording's annotations past 256 MiB of them. Where a channel's gaps or breaks are in
pages, a span of it often takes one round trip fewer. `cacheBytes` now bounds the bytes a page's
recordings keep as well as what they decoded. `tickwave.wasm` is larger and `tickwave-worker.js`
smaller.

A page said that a persistence view's `span` names no annotation where it named a generated one of a
bundled sidecar that no `ref` names too. The view is no longer called a problem.

For Rust hosts that fetch a recording's bytes, the view crate has `Held`, which keeps fetched ranges
and says which a read lacks, and `Recording::from_footer`, which opens a recording from a footer
already read. `Recording::samples`, `Recording::overview` and `Recording::listed` give a span's
samples, its buckets at a level, and the gaps or breaks it needs of a list in pages.
`Recording::annotations` gives a bundled sidecar's annotations as far as a host has read them, a span
at a time, into a `PartsRead` the host keeps.
`Cache::another_file` lets recordings share one cache, and `Cache::resize` changes its size.

Decoding a slow or mostly silent line takes a fraction of the time it did, in the viewers and in
`tickwave decode`. With `--json`, the items of several analyses may interleave in another order; each
analysis's own keep theirs. For Rust hosts, `HostOptions::filling` turns this on.

In the native viewer, a decoder's changed setting could clear the selected item and say "The change
leaves no such item here" where the item was still there.

`tickwave convert` names a capture that is missing, and `tickwave merge` says that a missing file is
missing, where it called it no recording.

`tickwave` and the native viewer keep a file's permissions when they write over it, follow a link to
it, and leave the files beside it alone. If you ran `tickwave decode --record` on a recording only
you could read, check its permissions: others may be able to read it. Runs that write one file at
the same moment all succeed. A `tickwave repair` that fails leaves a recording already at its output
as it was.

`tickwave` refuses to write to a file you may not write to, to a file the same command reads, and to
a stream such as `/dev/stdout`. `tickwave render` writes to standard output without `-o`. The native
viewer's Save refuses the capture or recording it's saving from. Where a file can't be replaced
because its folder takes no new file, the error says so.

`tickwave repair` finishes more of the recordings a crash cuts off: with stray bytes after the
crash, with a mark after the last data, and with overview blocks written as soon as FORMAT.md
allows. Where it can't keep the file's bytes, it writes the recording again and says why. If you
repaired a recording that held more than 64 KiB of one generator's annotations after its last flush,
check the copy with `tickwave verify`. Where that refuses it, repair the cut-off file again.
`tickwave recut` takes stray bytes after a crash too.

A cut-off recording with a derived channel and no known-through records keeps everything but the
samples one operand holds past the other. `tickwave repair` and `tickwave recut` say how many they
leave out, and keep a loss the recorder had reported.

`tickwave verify` takes each overview block from the moment FORMAT.md says it settles, whatever
order the channels come in. A long recording that tickwave writes can hold some overview blocks a
little earlier than before.

FORMAT.md asks a live recorder that knows a loss is running to report it at each flush. Without that,
a recording cut off during the loss says the level was known. It also asks one that writes no
known-through records to close the blocks of a derived channel's operands together.

For Rust hosts, `Repairer::finish` rather than `feed` gives an error that a re-cut mends, and
`RepairError::recuts` tells it from the others. `Repaired::trimmed` and `Recutter::trimmed` say what
a derived channel's operands lost.

If another recording takes a recording's name while `tickwave decode --record` runs on it, the
command stops and leaves both alone, where it used to write the old one over the new one. A sidecar
bundled into the recording meanwhile stays.

An edit you save in a text editor while the native viewer, or the page that `tickwave open` serves,
is saving the same sidecar is much less likely to be lost. The native viewer saves a sidecar that is
a link.

The commands that read a sidecar name what they leave out of one written for a later version of the
format: `annotations check`, `bundle`, `render`, `chart`, `decode`, `merge` and `open`. The lines go
to standard error. Exit statuses and what `--json` prints stay as they were.

A sidecar's annotation may name a derived channel, such as a power computed from a voltage and a
current. It shows where that channel does. An earlier version refuses a sidecar file that has one.
Of a recording that bundles one, its views leave the annotation out, and its `render` and `decode`
stop with an error. `tickwave merge` keeps such an annotation, under the channel's name in the
merged recording.

`tickwave info` says how many gaps each digital channel has and for how long its level is unknown,
and how many samples each analog channel lost and where. `--json` gives them under `losses`.

`tickwave bundle` names the annotations the recording held that the new sidecar doesn't. `tickwave
repair` and `tickwave recut` name what they leave out of the hand-written file that a cut-off
recording had bundled.

`tickwave bundle` refuses a sidecar larger than a recording can carry, where it used to write a file
that nothing opens. For Rust hosts, `Writer` refuses a declaration, header, footer, sidecar or
number of generators past FORMAT.md's limits, and `WriteError::FooterTooLarge` holds a
`record::FooterTooLarge` rather than a size. `Repaired::hand_written` and `Recutter::hand_written`
give what a cut-off recording's hand-written file held.

`tickwave verify`, `repair` and `recut` read a recording whose overview blocks don't state their
decoded size, and one written on a machine that stores a NaN sum with other bits.

A decoder that tickwave lacks, or can't run, no longer stops the others. The page, the native
viewer, `tickwave render`, `chart` and `decode` name its `[[decode]]` table, leave it out with every
table that reads it, and decode the rest. A change you make in the decoder dialog keeps the table in
the sidecar as it was. `annotations check --decode` still fails for it.

A sidecar beside a recording with something wrong in it shows the rest, on the page and in the
native viewer, as one bundled in the recording did already. Each problem is named. A sidecar that
doesn't parse, is of a format the viewer can't read, or is for another recording still shows
nothing.

A persistence view of a bundled sidecar counts an alias of a generated annotation, takes its
`paint`, and finds a `span` that names it. `tickwave render` used to draw such a view with no
occurrence.

`tickwave annotations check` finds two included files of one generator, which `bundle` wrote into a
recording that `info`, `verify` and `merge` then refused. It also finds an `end` of null in a
generator's line, which `bundle` refused and `merge` dropped, and a `[[decode]]` setting that isn't
finite. The page refuses an `end` of `inf`, as the check does.

A change in the decoder dialog keeps a setting such as `0.250` as you wrote it.

For Rust hosts, `Recipe::bind_rest` binds what it can and says what it left out, and
`Recording::with_sidecar` leaves out what breaks a rule rather than refusing the sidecar.
`annotations::Resolved::refused` says when none of it is the recording's to show. For a page,
`resolveSidecar` and `readSidecar` still reject a sidecar with any problem.

## v0.3.0

This release adds persistence views, which lay every occurrence of an event over the others, as a
scope's persistence display lays its sweeps. Overlays draw several analog channels in one row.
`tickwave-viewer` is a new desktop app that reads, measures, annotates, converts and merges captures
without a browser. `tickwave merge --anchor` lines recordings up by an event each of them saw.
`tickwave render` draws a window of a recording as an SVG or a PNG, and `tickwave chart` writes a
chart's data from recordings.

### What to change when you update

- **Decode records.** Run `tickwave decode --record` again on each recording that holds a decode
  record. Every reference decoder has a new output version, so the records 0.2.0 wrote are stale: a
  view decodes the recording from its start, and `tickwave decode --check` and `tickwave annotations
  check --decode` exit with status 3. 0.2.0 finds the new records stale too, so update a page's
  elements together with its recordings.
- **Page scripts that read `selectedItem` or `tickwave-item`.** Check `end` for null before you use
  it as a tick. It's null while the view hasn't found the item's end, and stays null where a gap or
  the recording's end cuts the item short. When the view finds the end, it fires `tickwave-item`
  again with the same citation.
- **Rates and periods measured across a gap.** A period that runs across a gap, where the instrument
  lost edges, isn't counted any more, in a measure or over a span. If a page quotes a figure from
  such a span, read it again.
- **`tickwave merge` with `--level` or `--block-kib`.** They only apply to the channels a merge has
  to encode again, since it copies the rest as they are. Run `tickwave recut` on the merged
  recording to set them for every channel. A merged file's bytes also differ from 0.2.0's, but its
  content id doesn't, so compare merges by content id.
- **Scripts that read `tickwave decode --json`.** An item that a gap or the recording's end cuts
  short has a `cut` key. Its `end` then says how far the decoder followed it, not where it ended.
- **Programs that embed the native renderer.** A `Graph` does more by default, and you can turn each
  part off:
  - The wheel over the plot zooms time, where it moved along it. In a scrolling area, use
    `Graph::wheel_after_press(true)`.
  - A trace's scale takes the gestures that move, zoom and fit its values. A vertical drag on a
    fitted trace and a double click on the plot don't change them any more.
    `Graph::value_gestures(false)` turns the scale's gestures off.
  - Annotations take a lane of their own above the rows. `Graph::notes(Notes::Never)` leaves it out.
  - Each row has a handle that sets its height. `Graph::row_handles(false)` leaves them out.
  - Channels the sidecar overlays share a row. `Graph::overlays(Some(&[]))` gives each its own.
- **Protocol decoders in Rust.** `Definition::new` targets version 1.2 of the decoder contract. Call
  `Out::cut` rather than `Out::close` where a gap or the recording's end cuts an item short. Items
  from an upstream decoder come without who drives each field. To keep to 1.1, add
  `.with_contract(Contract { major: 1, minor: 1 })`. `Op::Close` has a `cut` field, `None` for an
  end the recording shows, and a pattern on `Delivery::Lost` or `Delivery::End` needs `..`.
- **The view crate.** `readouts::period_stats` and `readouts::measure_reading` take the span's gap
  ends, which `Recording::gap_ends` gives, and `scale::range_marks` takes the channel's resolution.
  `PeriodStats::median` is an `Option`, and only the crate can build a `PeriodStats`.
- **The import crate.** A match on `convert::Error` or `merge::Error` needs a wildcard arm.
  `saleae::Error::AnalogBefore` is gone, as such an export converts, and `saleae::Error` gains
  `RatesApart` and `merge::Note` gains `NoOverlays` and `OverlaysLeftOut`, which a full match has to
  take. `zipped::Error` and `sigrok::Error` hold `rc_zip`'s error in place of `zip`'s, and
  `zipped::Error::Method` names the method as a `String`. `merge::InputSettings` and
  `merge::Settings` have a new field each, so end a literal with `..Default::default()`.
  `merge::Merged` has one too.
- **The other crates.** egui's `Graph` and `DecodedGraph` aren't `Sync`. In the format crate, a
  match on `WriteError` or `EncodeError` needs a wildcard arm, and `encode::Options` isn't
  `UnwindSafe`. In the present crate, `Running::why_none` is gone: call `decoding::why_none`.
  `DecodeOptions` has a new field, `tally_within`, which is `None` for the whole recording.
  `Selected` has two, for an item cut short, and in the decoders crate `adiv5::Closed` and
  `adiv5::Access` have one. That crate's `swd::Recogniser::gap` and `swd::Recogniser::finish` are
  gone, with nothing public in their place: run the SWD decoder in a host instead.

### On a page and the Open page

A sidecar can declare persistence views. Each takes the window around every occurrence of an anchor,
lays them over each other, and shades each pixel by the share of the occurrences that pass through
it. An anchor is a digital channel's edge, a kind of decoded item or a kind of annotation.
`persistence="<id>"` shows one in a view or an inset in place of the timeline, and the Open page
lists a recording's in a dropdown. `tickwave-persistences` and `tickwave-persistence` tell a page
about them.
[Persistence](https://escapement-project.github.io/tickwave/docs/annotations.html#persistence)
describes the tables, and [Persistence
views](https://escapement-project.github.io/tickwave/docs/viewer.html#persistence-views) how to read
one.

A sidecar can overlay two or more analog or derived channels in one row, on one value range or each
on its own. Pointing at the row reads every trace. Views, insets, `tickwave-viewer` and `tickwave
render` all draw overlays.
[Overlays](https://escapement-project.github.io/tickwave/docs/annotations.html#overlays) describes
the tables.

`values="fit"` on a view keeps each analog row fitted to the values in view as the window moves.

An analog channel's scale, like its readouts, never shows a digit finer than the channel's
resolution. Every channel derived from two integer ones reads to its own step too. The names column
keeps room for the widest label a unit can take, so zooming a scale leaves the plot where it is.

An analog trace breaks at a NaN sample, where it ran straight across. A sample with no neighbour to
join draws as a dot. A fitted scale takes in the trace's line out to the window's edges.

Views and insets stay sharp when you zoom the page or move it to another display.

The annotation lane shows an annotation's `number` before its label, and notes in a crowded lane
don't overlap. Over a span that holds gaps, the readout says how many.

An open view's readout keeps its first line's room from the first frame. A value scale takes a drag
straight after a double click. A renamed channel's trim handles read to a screen reader under its
shown name, and the decoder dialog uses shown names too.

On the Open page, decoders on a capture you're shaping read its channels as you've moved and trimmed
them, which is how Save writes them. They start again once a move or a trim settles. In a merge, a
channel's own move lands on a whole number of its own instrument's ticks.

Save on the Open page takes a move or an alignment of any number of ticks, at any sample rate. It
also saves a merge whose channels are all trimmed into samples the instrument lost. The report after
a merge reads as sentences, and a merge's progress stays within its total.

A trimmed analog channel's readouts and statistics stop at the trim.

A recording opened on the Open page comes into view in one step, so a press while it opens isn't
lost.

### The native viewer

`tickwave-viewer` is a desktop app for recordings and captures. Each release has it for Linux on
x86_64, macOS on Apple silicon and Windows on x86_64. The macOS and Windows programs aren't signed,
and nobody has tried them by hand yet. [The native
viewer](https://escapement-project.github.io/tickwave/docs/native-viewer.html) is its guide.

- It opens a recording from a file, a folder, a zip or an address, with its sidecar, and writes a
  repaired copy of one cut off before its end.
- It reads and measures as a web view does, with cursors and spans. Over a span, a trace's samples
  give their least, mean, greatest and integral, such as the charge or the energy.
- It shows annotations, decoded tracks, overlays and persistence views. You can edit a sidecar's
  annotations and decoders beside the plot.
- It converts captures, moves and trims their channels, and merges recordings, as the Open page
  does.
- `tickwave open --native` starts it from the command line. `--at`, `--window` and `--persistence`
  say what it opens on.

### The command line

`tickwave render` draws a window of a recording, or one of its persistence views, as an SVG or a PNG
for a README, a paper or a slide. It draws what a view shows: channels, overlays, decoded tracks and
annotations. An SVG keeps its text as text and follows its reader's day or night. [Rendering a
figure](https://escapement-project.github.io/tickwave/docs/render.html) covers its options.

`tickwave chart` writes a `<tickwave-chart>`'s data from the annotations of recordings, as a recipe
describes it. `--check` says whether published charts are current. [Charts from
recordings](https://escapement-project.github.io/tickwave/docs/charts.html#charts-from-recordings)
describes recipes.

`tickwave merge --anchor` moves each recording so that its anchor lands on the first recording's. An
anchor is an annotation's start, `@<id>`, or a digital channel's first edge, `<channel>:rise` or
`<channel>:fall`, at or after `@<time>` where you give one. `--overlay` overlays the analog and
derived channels the recordings share by name, in a sidecar beside the merged recording. [Merging
recordings](https://escapement-project.github.io/tickwave/docs/converter.html#merging-recordings)
has examples.

A merge takes less time, on the command line and on the Open page, because it copies the channels it
can rather than compress them again.

`tickwave open` takes `--at`, `--window` and `--persistence`, to open on an annotation or a decoded
item, a span, or a persistence view.

`tickwave annotations check` holds overlays and persistence views to the sidecar's rules. With
`--persistence <id>`, it fails where a view a page shows is missing, left out or has no occurrence.

`tickwave convert saleae` and the Open page convert an export whose files record different rates,
such as a Logic MSO's analog files at 25 MS/s beside digital files at 1 GHz. The recording ticks at
the fastest rate, which has to be a multiple of the others. An export whose analog files begin
before its digital ones converts too, and so does a version 0 export whose digital edges are finer
than its analog rate.

Long sigrok `.sr` files read much faster, in `tickwave convert`, `tickwave verify --against` and the
Open page.

`tickwave verify`, `repair`, `recut` and `bundle` take a recording with thousands of gaps or breaks
in one block, which they refused. `tickwave repair` finishes a recording cut off just before a page
of its index, where its copy didn't read.

`tickwave` colours its messages only on a terminal, and not where `NO_COLOR` is set.

Each release archive holds the licence of every library its program is built from.

### Protocol decoding

An item that a gap or the recording's end cuts short is drawn as far as the decoder followed it,
with a slash at its end, and Selected says why. An item whose end lies past the part decoded has a
break in its right edge, where it could disappear before. A view marks it with a question mark too.

An SWD session or a clock session closes complete at a gap, where the pause before the gap was long
enough to end it. It closed incomplete.

After you change a decoder's settings, the tracks on screen redraw sooner, and `settled()` waits for
them. Where the recording has a decode record, a change to cJTAG's least TDO element, its PAD driver
or whether TDO counts as driven while unknown redraws them at once with their final items.

The selected item stays selected when the decoders change, where it's still there. Items at the
window's edges stay visible as you zoom in several steps in a row. A wide view of a sparse track can
show counts: zoom in to see the items. An inset's crowded track shades as the full view's does.

A track you drag by its grip shows faded where it will land, and the others slide aside. Escape puts
it back, in Safari too. A grip with nowhere to move is dimmed, and its tooltip says why.

For decoder authors, version 1.2 of the contract adds `UpstreamDecl::with_fields`, which names the
fields a stacked decoder reads, `SettingDecl::output_only`, for a setting that changes only what the
decoder writes, and `Out::cut`. `Exchange::lost_with` and `Exchange::finish_with` pass on where
unfinished input began. [Decoding](https://escapement-project.github.io/tickwave/docs/decoding.html)
explains them.

### The recording and the sidecar

Version 1.2 of the sidecar format adds `[[overlay]]` tables, and version 1.3 `[[persistence]]`
tables. 0.2.0 reads such a sidecar without them, and says so in a note.

A sidecar's `[view]` can name a derived channel. 0.2.0 refuses a sidecar that does.

A trimmed channel keeps the samples its instrument lost that lie whole inside the trim, and the
recording states how many.

### The Rust crates

Two crates are new. `escapement-tickwave-render` draws what `tickwave render` does, and
`render_with` draws from a decode you've already run. `escapement-tickwave-desktop` gives an egui
program the Escapement Project's tokens, fonts, widgets, settings file and file dialogs.

The native renderer, `escapement-tickwave-egui`, takes a web view's gestures and keys, and draws its
annotation lane. [Its README](https://escapement-project.github.io/tickwave/docs/egui.html) covers
each part:

- `Graph::traces` draws several analog or derived traces, each on a scale of its own, as straight
  lines between samples rather than steps. `Graph::order` sets the rows' order.
- A focused plot, its scales and the side panel take the web view's keys, and `Graph::press` takes a
  key for the reader. A drag along the time axis or a Shift-drag selects a span.
- `Graph::cursors` places cursors A and B. `Graph::notes` lays out the lane of annotations.
- `Graph::persistence` draws a persistence view, and `Graph::shaping` lets the reader move, trim,
  reorder and align channels.
- `Viewer::open_bytes` opens a recording from bytes you give, such as a file in a zip or one read
  over HTTP, and `Viewer::annotate` reads another sidecar into an open viewer. A failed query is
  asked again every three seconds.
- `Decode::selected`, `Decode::step`, `DecodeState::add_decoder`, `panel::pick` and
  `Decode::record_line` let a host build its own controls. `Decode::restart` runs the decoders again
  over what the opener opens then. A graph with decoded tracks stops drawing once the decoders have
  finished.
- The `face` feature adds `Palette::from(&Face)`, for the desktop crate's face.

The view crate reads a recording with its channels moved and trimmed (`Recording::moved`,
`Recording::shaped`), folds a persistence view (`persistence::Fold`), counts periods over a span
(`Recording::periods`) and lays out an annotation lane (`MarkerQuery::notes`,
`Recording::try_notes`). `Recording::title`, `Recording::meta` and `Recording::shaping` give what a
recording states. `time::parse_span` reads a `START..END` span, and the `shape` module holds the
shaping editor's rules.

The import crate describes and converts a capture through its `capture` module, and repairs or
re-cuts a recording through `repair`. A `convert::Progress` can carry a stop flag, which ends a
conversion or a merge with `Error::Stopped`.

The format crate's `Writer::copy_block` and `encode::Options::copied` take blocks whole from another
recording. `samples::Product::step` gives a derived channel's step.

The decode crate's `Recipe::to_tables` writes a recipe back as `[[decode]]` tables, and a `Decimal`
has an order.

The browser's WASM modules build to the same bytes from the same sources and tools, wherever the
checkout is.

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
