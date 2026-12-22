# tickwave

tickwave is a web viewer for mixed-signal captures. It draws digital channels from their edges and
analog channels from their samples, all on one time axis. A page cites a stretch of a capture the
way it cites a figure: a phrase in the text opens an inset of that stretch, and the whole capture
is a click away.

![A page with the whole capture in a closed view, its Open button at the end, and under it the sentence "The probe's first read asks for the debug port's ID." with the pointer on "first read" and its inset open under the phrase: "Reading the debug port's ID register", SWCLK and SWDIO, and the clock's measure](site/docs/img/readme/cites-day.webp)

It's built to sit inside a page, so its custom elements take the page's colours and fonts, size
with its layout, and only fetch the part of a recording a view shows. Nothing runs on a server, so
any static host can serve a page and its recordings, and the viewer also opens files from the
reader's computer.

## What is here

| Path | What |
| --- | --- |
| `crates/format` | the `.tickwave` recording format: encoding, decoding, the block index, and the sidecar annotations' resolver |
| `crates/import` | readers for Saleae Logic 2's binary export, sigrok session files and VCD, the conversion and the merge the CLI, the browser and the native viewer share, and the repair the CLI and the native viewer share |
| `crates/cli` | `tickwave`, the command-line converter: convert, merge, describe, open, verify, check, bundle, decode, render, repair and re-cut |
| `crates/wasm` | the same decoder compiled to WASM, for the browser |
| `crates/convert-wasm` | the converter compiled to WASM, for the site's Open page |
| `crates/decode-wasm` | protocol decoding compiled to WASM, for the browser's decode worker: a recording's analyses as `crates/present` runs them, read by byte range, answering a view's windows and its side panel, and folding its persistence views |
| `crates/view` | the viewer's logic apart from the drawing: a recording opened finished or read while it is written, a view's columns, samples, statistics and markers, the rows a sidecar overlays, the fold of a persistence view, and the web's readouts, times, value scale, time axis and point probes |
| `crates/egui` | the native renderer: draws analog traces, in rows of their own or overlaid, and digital lanes through `crates/view`, with an overview strip, and a sidecar's persistence views in their place. The `decode` feature adds protocol tracks and a panel for inspecting decoded items. |
| `crates/render` | `tickwave render`'s drawing: a window of a recording, or one of its persistence views, laid out as the web view lays it out, through `crates/view` and `crates/present`, its text shaped in the site's fonts, written as an SVG or a PNG |
| `crates/viewer` | `tickwave-viewer`, the native desktop app for opening captures |
| `crates/desktop` | the Escapement Project's face for its desktop apps, the native viewer and Verge: the design tokens, the fonts, egui's widgets set in them, following the desktop's day or night and reduced motion, and work and file dialogs that leave the window drawing |
| `crates/decode` | the contract a protocol decoder is written against, and the host that runs protocol decoders over a recording, checks what they emit and stacks one on another's output |
| `crates/decoders` | the reference protocol decoders, written against `crates/decode`'s contract alone: SWD, JTAG and cJTAG, with JTAG-DP, ADIv5 and MEM-AP stacked on them, SWD's sessions stacked on SWD, and a clock's sessions and bursts on any channel |
| `crates/present` | what a view shows of decoded items, apart from the drawing: an item's labels and heading, its fields' values, conditions, the density a zoomed-out track draws, the side panel's List rows, text lines and the items that read an item, and a decode's analyses as a view runs them: the decode record, the window chains, the sidecar's cited items, a reader's changes and the spans a persistence view walks. `crates/egui` and `crates/render` draw from it, and it builds for wasm32 |
| `crates/bench` | instruction-count benches, under Callgrind, for the writer, repair, the view, decoding, the native renderer's frames, `tickwave render`'s drawing, and reading zips and sigrok files |
| `web` | the custom elements, the chart, the converter's worker, and the build of the site |
| `site` | the site's pages: an overview, a viewer that also converts, and the docs |
| `bench` | the decode benchmark: the WASM decoder against JavaScript ones, on real recordings |
| `fuzz` | a fuzz target for each reader, for the writer, for each stack of reference protocol decoders and for their host, for the decode record and for a decoder made from its state, in a workspace of its own |

## Documents

- `FORMAT.md`: the recording format, version 1: how a writer streams it, and how a reader reads it
  from its end, in order, or repairs one cut off.
- `ANNOTATIONS.md`: the sidecar annotations that sit beside a recording.
- `CHARTS.md`: `<tickwave-chart>`, its data, and the recipes `tickwave chart` writes it from.
- `DECODING.md`: protocol decoding: how a decoder runs in the host, what the host checks, and how
  a view gets a window's items.
- `web/README.md`: the elements, how they read recordings, and how to run the web build and tests.
- `testdata/view/README.md`: the cases the web's view modules and `crates/view` share.
- `testdata/charts/README.md`: the recipe fixture `tickwave chart`'s tests and the chart's parser share.
- `site/docs/getting-started.md`: a first sitting, from a recording in the browser to a decoded item
  cited, then a capture of your own on the command line.
- `site/docs/viewer.md`: reading a recording in the viewer, decoding it, its persistence views, and
  the viewer's keys.
- `site/docs/converter.md`: every command of the converter.
- `site/docs/render.md`: drawing a window of a recording as an SVG or a PNG, with `tickwave render`.
- `site/docs/worked-example.md`: a published capture's citations, checked from the command line and
  in the viewer.
- `bench/README.md` and `bench/RESULTS.md`: how the benchmark runs, and what it found.

## Using a release

### The elements

Each release puts the elements' files on tickwave's site, in a directory named after its version,
such as `https://escapement-project.github.io/tickwave/v0.2.0/`. A published directory never
changes, and its `SHA256SUMS` lists each file's SHA-256 digest. A page on any site can load the
elements from there:

```html
<link rel="stylesheet" href="https://escapement-project.github.io/tickwave/v0.2.0/tickwave.css">
<script type="module" src="https://escapement-project.github.io/tickwave/v0.2.0/tickwave.js"></script>
```

To serve them from the page's own host instead, copy the whole directory. `web/README.md` covers
the elements themselves, and what a page with a Content-Security-Policy has to allow.

### The converter

Each release on GitHub comes with the `tickwave` command-line program for Linux on x86_64, macOS on
Apple silicon and Windows on x86_64, each with the viewer that `tickwave open` shows a recording
in. Each comes as `tickwave-vX.Y.Z-<target>.tar.gz`, or `.zip` for Windows, and the release's
`SHA256SUMS` lists each archive's SHA-256 digest. The Linux program is linked statically, so it
doesn't depend on the system's C library. "Building and testing", below, shows how to build it from
source.

### The Rust crates

The crates aren't on crates.io, so depend on them by git, at a release's tag:

```toml
[dependencies]
escapement-tickwave-format = { git = "https://github.com/Escapement-Project/tickwave", tag = "v0.2.0" }
```

`escapement-tickwave-view` and `escapement-tickwave-egui` come the same way.

## Building and testing

The Rust crates need a current Rust toolchain, and a C compiler for libzstd. The wasm32 build takes
clang with the wasm32 target:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p escapement-tickwave-view --target wasm32-unknown-unknown --no-default-features
cargo build -p escapement-tickwave-decode --target wasm32-unknown-unknown --no-default-features
cargo build -p escapement-tickwave-present --target wasm32-unknown-unknown
cargo build --release -p escapement-tickwave-cli     # the converter, at target/release/tickwave
```

### Native viewer

Build and open a finished recording from the repository root.

```sh
cargo build --locked --release -p escapement-tickwave-viewer
target/release/tickwave-viewer web/fixtures/energy.tickwave
```

Start without a path, and the window asks for a recording or a capture. Press Open… (Ctrl+O) and
choose a `.tickwave` recording, with its sidecar's `.toml` and `.jsonl` files if it has them, or a
capture, or drop them onto the window. The ▾ beside Open… holds Open a folder… and Open an address…
(Ctrl+L). The viewer takes files as the Open page does. A recording opens with its own sidecar: the
one named after it, or the only `.toml` file beside the only recording. A folder stands for the
files in it, but not those in folders inside it. Choose or drop several recordings, and a list under
the toolbar names them, numbers in order, so you can open one at a time, each with the sidecar named
after it. The list stays until you close it, or choose or drop other files. A sidecar chosen or
dropped on its own while a recording is shown is read over it, as Open annotations… does. Files
that open as nothing say why and leave what is shown as it was.

A capture converts as it opens, as on the Open page: a Saleae export's folder or its `.bin` files,
or a sigrok `.sr` or `.vcd` file, every channel it offers under its own name. While it converts, the
toolbar says which pass is running and how far it has got, and Cancel gives it up, leaving the
recording shown before. The recording goes into a file of its own in your cache folder's `tickwave`
folder, which goes once the viewer is done with it. A bar under the toolbar then says its size, how
long the conversion took and how each analog channel is stored. A list under the plot describes the
capture as the Open page's form does: a row for each channel, with its edges or samples, then what
the reader left out and why, the sample rate where the capture records none, the title, and the
encoding's level, block size and metadata.

The plot and the list shape the capture together. Drag the grip at the left of a row's name sideways
to move its channel in time, or up and down to move its row. Zoomed in far enough to show edges, an
edge of it lands on another row's edge within a few pixels, unless you hold Alt. Drag the bar at
either end of a channel's data to trim it, and the part left out fades. A focused grip takes ← and →
to move its channel, Shift for ten times as far, and ↑ and ↓ to move its row. A focused bar takes ←
and →, and Home on the start bar or End on the end bar keeps the channel's data from its start or to
its end again. Time, at the end of a row, opens the channel's move and the span it keeps as fields,
in ticks or as times such as `-40 ns`. They follow the grips and bars, and a time typed into one
moves or trims the channel. Trim to the selection, on the bar under the toolbar, trims every channel
to the span selected. A name typed for a channel shows in the plot, in the decoder dialog's channel
choosers and in its words as you type it, and a channel you don't take leaves the plot. Take none,
over the list, unticks every channel, and Take all ticks them again.

Save, at the start of the bar, asks where to write the recording. It offers `<stem>.tickwave` beside
the capture first, then wherever the last Save wrote. With the list and the plot as the capture
opened, Save writes the recording it converted to. Otherwise it converts the capture again with the
list's channels, names, units, rate, title, metadata and encoding, and the plot's moves and trims.
While it converts, Cancel stands in Save's place and the bar says each pass. Cancel leaves the
capture as it was, and nothing at the destination. The recording saved then opens, and Shape again,
in Save's place, goes back to the capture with the list and the plot as you left them. Once you've
changed the list or the plot, or put notes or decoders on the capture, closing the window or opening
another file asks first.

Notes and decoders you add to a shaped capture go into the recording Save writes. The editor says so
where it would name its sidecar file, and has no save of its own. A capture takes no sidecar: Open
annotations… is off while it is shaped, and a sidecar dropped on it is refused. A note on one
channel moves with that channel, in the plot and in the editor's list and form, while the capture
keeps it where it was written. Save carries the notes and decoders into a new sidecar for the saved
recording, each channel under its new name, and the bar says what it carried and what it left out:
notes outside the recording or on channels you didn't take, names of decoded items, and decoders
reading a channel you didn't take. The new sidecar opens with the recording, not saved yet, and the
editor's Save writes it beside the recording, asking first where a file is already there. Save with
its sidecar, in Save's ▾ once there are notes or decoders to carry, writes the recording with the
sidecar bundled in it instead, the recording opens with it as its own, and the bar says the sidecar
saved in it holds what it carried. Shape again asks before it drops notes on the saved recording
that aren't saved.

Decoders on a shaped capture read its channels moved, as the plot draws them and as the recording
Save writes holds them. They start again once a move settles: when you let go of a grip, release ←
or →, or finish typing a Time. The panel, its dialog and the decoders as you set them stay. A
decoded item's citation follows its channels' ticks, so an item selected on a channel you moved is
no longer there: nothing is selected, and Selected says "The change leaves no such item here."

Add…, after Open's controls on the toolbar, merges another recording with the one shown, as the Open
page's Add does. Choose one or more recordings with their sidecars' files, a zip, or one capture;
the ▾ beside Add… holds Add an export's folder…. Each recording comes with its own sidecar, and a
capture converts whole first. Files dropped on the window open rather than add. While the recordings
merge, the toolbar says each pass, and Cancel gives the merge up. What can't be added says why, and
what was shown stays. Add asks first while the annotations have changes not saved. It is off for a
recording read by its address, and while Save writes.

The merge opens shaped, every channel of each recording under its own name. Where two recordings
share a channel's name, the later one's takes its recording's name in front, as `energy/DIO0`. In
the plot, each recording's rows sit under a band with its name; in the list, under a head row with
its name, Aligned by and Remove. Drag the grip on a band sideways to move the whole recording in
time: beside the pointer it says the alignment, and held at the plot's edge it scrolls the plot that
way. An edge of it lands on another recording's edge within a few pixels as you drag, and within 24
points when you let go, unless you hold Alt. A focused band's grip takes ← and → too. Aligned by
shows the move, and a time typed into it moves the recording. A channel's own grip moves only that
channel, among its recording's rows. A channel's own move, by its grip, ← and → or its Time, lands
on a whole number of its own instrument's ticks, as Save writes it. An alignment takes any tick of
the merge. Remove merges the rest again, or shows the one left on its own.
Each new merge keeps the list's fields as you left them. Edit is off while you shape a merge.

Save on a merge asks where, offering the recordings' names joined by `+`, as
`identify-swd+energy.tickwave`, beside the first. It merges the recordings again with the list's
channels, names, units, title, metadata and encoding, and the plot's moves, trims and alignments.
Each recording's generated annotations go into the merged recording, and those written by hand stay
out, as their times are their own recording's. While it merges, Cancel stands in Save's place. The
merged recording then opens, and the bar says its size, how long the merge took, and what the merge
carried, left out or renamed. Save with its sidecar is off on a merge. Shape again goes back to the
merge as you left it.

A `.zip` opens just as the files in it would, whatever folders it keeps them in, and the viewer
refuses one as the Open page does, such as a zip holding two files of one name. The viewer reads a
file the zip stores as it is straight from the zip, and unzips a deflated one into a file of its own
in your cache folder's `tickwave` folder, as it keeps a converted capture.

Open an address… takes a recording's address, and its sidecar's if it has one, as the Open page's
form does. Each starts `http://` or `https://`. The viewer reads the recording as you move through
it, as a page does: its end first, then the parts the view needs, by HTTP Range requests. While you
pan or zoom steadily along it, each request also takes the parts just ahead, more of them the longer
you keep going. A server that ignores Range sends the whole file instead. The viewer keeps that in a
file of its own, up to 1 GiB, and the toolbar shows how much has come. Stop, on the toolbar, gives
up an open from an address. The sidecar comes whole, with each file it includes read from beside it
at the same address. No sidecar is looked for beside a recording's address, so give its address too.
One whose address can't be read doesn't stop the recording: it opens without the sidecar, and the
box under the toolbar says why.

The recording shown stays while another opens, and stays if that one fails. Meanwhile the toolbar
says what is opening, and "Still loading after 5 s." once that long has passed. Where the plot's
data doesn't load, the toolbar says "Data did not load:" and why, and the viewer asks for it again
three seconds later, until it comes.

On the command line, the recording and `--annotations` each take a path or an address:

```sh
tickwave-viewer https://example.org/capture.tickwave
tickwave-viewer --annotations notes.toml capture.tickwave
tickwave-viewer --at first-read capture.tickwave
tickwave-viewer --window '377.09 ms..377.25 ms' capture.tickwave
tickwave-viewer --persistence rises capture.tickwave
```

`--at` opens at an annotation's ID or a decoded citation, and `--window` at a span, in ticks or
times with units. Give both to open the target in that window. `--persistence` opens on the
sidecar's persistence view with that ID, in the plot's place (below). Where the sidecar declares no
view of that ID, the plot shows and the toolbar says so. Given on its own, a capture converts,
and a folder or a zip opens as its files would, as Open… takes them. Any other file opens as a
recording, whatever its name. With the CLI installed, `tickwave open --native capture.tickwave`
starts the viewer and hands it `--annotations`, `--persistence`, `--at` and `--window`. Place
`tickwave-viewer` beside `tickwave` or on PATH. The launcher works with any CLI build, including
builds without embedded browser assets.

If a recording won't open, or a capture won't convert, the toolbar says why, in the Open page's
words where the viewer does what the page does, and so does the empty window under its hint: a file
that isn't a recording, a recording cut off before its end, a server that gave no answer or answered
404 or another status, a capture its reader refuses, or one with no channel tickwave can take. For a
recording file cut off before its end, Repair a copy… shows on the toolbar. It asks where to write
the copy, `<name>-repaired.tickwave` beside the file to start with, then writes it as
`tickwave repair` would, each annotation generator's file beside it, and opens it. The toolbar
counts the repair's progress, and Stop repair stops it with nothing written. The file you opened is
only read, and the viewer won't write the copy over it. A cut-off recording at an address or in a
zip has to be downloaded or unzipped first, and the toolbar says so.

View → Recording details shows a panel under the plot with the recording's details, as the Open page
lists them: its title, its length and the time one tick stands for, its channels, its size, what it
was converted from and by what, whether its sample rate was inferred or given, the metadata it
states, and its content id. The panel stays shown as you open other recordings. The window takes the
recording's title, or its file's name where it has none.

The window wears day or night as the desktop is set, or as you choose in the toolbar's Desktop menu,
which it keeps across launches. It holds still when the desktop asks for reduced motion. Use
Channels to show or hide analog traces, derived traces and digital lanes. The rows share a time
axis. Turn the wheel over the plot or the decoded tracks to zoom in time, and drag or Shift-scroll
to pan. Where the rows run past the window, the wheel over the lanes' and tracks' names scrolls
them. Each trace's value scale sits beside it. Turn the wheel over the scale to zoom the trace's
values, drag it to move them, and double-click it to fit them to the visible values. Once you've
zoomed a trace's values in, dragging the trace moves them up and down too. A scale you click or Tab
to takes ↑ and ↓ to move it, + and − to zoom it, Enter to fit it, and Home to show the channel's
whole range. The first visible trace supplies the overview.

Click the plot, or Tab to it, and it takes keys: ← and → move along time, an eighth of the window
or half with Shift; ↑ and ↓, or + and −, zoom; Home shows the whole recording and each trace's whole
range. Tab brings up a hint naming them. Home does the same with nothing in the plot focused, and
the View menu holds Fit the whole capture, Zoom in and Zoom out.

Turn on Keep values fitted in the View menu, and every trace fits the values in view and follows
them as you move. The scales then take no wheel, drag or key, a drag on a trace moves along time
only, and Home and Fit the whole capture show the whole recording and leave the values fitted. The
viewer keeps the choice across launches. Turned off, each trace stays fitted until you move its
values.

Drag along the time axis, or Shift-drag on the plot or the decoded tracks, to select a span. With
Select on in the toolbar, any drag on the plot selects. Until you've selected once, the time axis
says how when you point at it.

Drag a row's lower edge in the names column to make the row taller or shorter. With that edge
focused, the up and down arrows do it too, with Shift for bigger steps. Home and End give the row
its least and greatest height, and Enter or a double click gives it its default. With an analog row
shown, a window too short for the rows shrinks the digital ones to fit, down to their least height,
and they grow back as the window grows. Resize a row while they're shrunk, and they keep the height
they're drawn at. The rows follow the order the recording's stored view gives. A channel this
version can't read keeps its row and says so; the Channels menu lists it under Unavailable to this
version.

Channels the sidecar overlays ([ANNOTATIONS.md, "Overlays"](ANNOTATIONS.md#overlays)) draw in one
row, at the place of the first of them shown, as in the web viewer. The names column gives the
row's label, or its channels' names, then a key of each trace's line and name. Traces on one scale
share its marks, and traces on scales of their own each mark their range's two ends, stacked beside
the trace's line. Point at the row, and its reading gives every trace, each on a line of its own
after its key, and marks the point read on each. A gesture on the row's scale moves every trace,
each by the same share of its own range where they have scales of their own. A double click fits
each trace, and Home shows each one's whole range.

Click the waveform to place cursor A, then click again to place B. A third
click starts a new pair. A click on a digital lane snaps to a nearby transition on that
lane. With the plot focused, Enter places A, then B, at the middle of the window, and Shift and
Enter moves B there; with decoders, Enter selects the decoded item under A. Read A, B and their time
delta below the plot, with the rate one period that long makes. Use Clear or press Escape with the
plot focused to remove the cursors and selection.

Open Measurements below the plot to read the visible channels at the cursors. Analog
and derived traces show the recorded values at A and B and the difference, B − A.
Digital lanes show the pulse at A. A dash means there is no value at that position. With B placed
too, each digital lane gets a line of its periods from A to B: how many, the shortest, the median
and the longest, and the clock they make.

Select a span and Measurements gives its start, end and length, each digital lane's edges in it,
and the periods of the lane chosen beside Periods of, the first lane until you choose another. Each
analog or derived trace gets its samples in the span, their least, mean and greatest value, and
their integral over time: charge from a current, energy from a power. A lane whose level isn't known
somewhere in the span, in a gap, says how many gaps the span holds, since its counts and periods
leave them out. A figure still being read shows "…". The panel stays as tall as its lines have
made it until you close the recording, up to almost half the window, and scrolls past that. Copy,
beside Clear, copies every line the readout shows.

The viewer reads bundled annotations or a `<name>.annotations.toml` sidecar beside the recording on
disk, including its JSONL files and stored starting view. Use Open annotations… to choose another
sidecar. A sidecar with problems doesn't stop the recording opening: it opens without the sidecar,
and a box under the toolbar lists each problem on a line of its own until you close it. A sidecar
with problems that you open over a recording already shown isn't opened: the recording keeps its
annotations, and the same box lists the problems.

The annotations on the channels shown sit in a lane over the first row, as in the web viewer: a
span as a bracket and a point as a tick, each labelled where its label fits. Where the lane has no
room for every note in the window, the names column beside it says how many it left out, such as
"37 more". Point at a note for its time and its words. Click it to show it: the window moves to
it, and the note is drawn in full ink with its bounds ruled across the rows.

The stepper after View steps through the annotations of one kind. Choose the kind in its dropdown,
and ‹ and › show the one before and the one after. The count between them says where you are,
such as 3 of 16. Click a note in the lane, or pick one in the Annotations panel, and the stepper
moves to it and its kind. Decoded aliases join the steps at their places. Select a decoded item that
an annotation of the stepper's kind names, and the stepper moves to that annotation. Otherwise it
takes the item's kind, and ‹ and › step through the decoded items of that kind.

Open Annotations to search by label or ID, or to list one kind. Select a row to show it. Beside
the list, the panel gives the selected annotation's text, and its measure with the reading, such
as the rate of a clock over the annotation's span. Enter an exact annotation ID or decoded citation
and choose Go to open it. Anything reading the annotations leaves out, such as an annotation past
the end of the recording, one on a channel this version can't read, or a table from a newer version
of the format, is listed at the top of the panel. The toolbar counts it at its end too, when
nothing else shows there, as "3 left out of the annotations".

Choose Edit to open the editor beside the plot, where you add, change, move or delete
hand-written notes; Edit again closes it, and the plot stays in use meanwhile. Its head names the
sidecar's file and says whether it is saved: "New sidecar, not saved yet", "Changes not saved", or
"Saved" and the file's name. Under the form, a list holds every annotation in the sidecar's order,
the hand-written ones first. Each row gives what an alias names, and the annotation's times unless
it is an alias of a decoded item; a generated annotation's says where it comes from and the alias
that names it. Click a row, or a note in the lane, to show it in the form; a row's click shows it in
the plot too. ↑ and ↓ beside a hand-written row move it in the file. Generated annotations are
read-only there: ⋯ → Name it starts an alias of one, its label, kind and text shown faintly in the
empty fields until you write your own. If the form has changes you haven't applied when you pick
another annotation, the editor asks whether to apply them, discard them or keep editing.

New annotation takes the span you selected on the waveform, or a point at cursor A, so select a span
or place A first. ⋯ → Take the selection does the same for the annotation in the form. Use Reference
to name a generated annotation or a decoded citation. An alias takes its span and channels from what
it names, so those fields are off. Channels lists the recording's channels, filtered as you type,
and says "Every channel", the channel's name or how many. Kind offers the kinds the sidecar already
uses that match what you type. Each edit you apply shows at once in the plot, the stepper and the
Annotations panel, before any save. While the editor is open the lane stays over the first row, and
where no annotation lies on the channels shown anywhere in the recording it says "No annotations on
the channels shown". Save sidecar writes the active TOML, or creates one beside the recording, and
the view stays where it is. Where it would write over a file other than the sidecar the editor read,
it asks first, unless you chose that file in the save dialog, which has asked already. A sidecar
read by its address or from a zip has no file on disk to write to, and nor has a new one for a
recording read either way, so the first Save sidecar asks where, offering `<name>.annotations.toml`
in your Downloads folder. Discard changes… puts the sidecar back as it was last saved, its decoders
too. With the editor closed, the toolbar gives the editor's words while there are changes not saved.
Closing the window, or opening anything else, asks first while there are changes not saved. Save a
copy can write the sidecar with its included files or make a new `.tickwave` recording with the
sidecar built in.

Decoder settings from the active sidecar open with the recording. To add an analysis, choose
Decoders, then Add decoder…; with nothing decoded yet, the same press starts decoding. A decoder you
add, change, move or remove goes into the sidecar's `[[decode]]` tables as a change not saved, the
sidecar read first if the editor hasn't read it. Where the sidecar can't take it, as with a
`decode = [...]` array written inline, the editor's head says why, and so does the toolbar with the
editor closed, and the change stays in the view only. Where the recording's decode record doesn't
give an analysis, a line above the plot says which one decodes from the start, how far it has come
and why; point at it for the record's own words.

Select a decoded item in its track to inspect it in the Selected, List and Text panel, and
double-click it to zoom to it. Choose A to B in List to see decoded items between the cursors. Each
tab's ⋯ menu can save what it copies, in a file named after the analysis: the List's rows as TSV,
such as `swd.tsv`, the Text's lines as `mem.txt`, and the selected item's details and citation as
`swd-item.txt`.

A sidecar can declare persistence views
([ANNOTATIONS.md, "Persistence"](ANNOTATIONS.md#persistence)): a window around every occurrence of
an anchor, laid over the others. Where the sidecar declares any, a Persistence dropdown comes last
on the toolbar. It lists None, then each view by its label, or by its traces' channel names joined
by " / " where it has none. Choose one, and it takes the plot's place at the plot's height. A view
that needs more room takes it, and the plot scrolls. Choose None to go back to the plot as you left
it, with its window, cursors and selection.

Each digital trace has a row of its own, and the analog and derived traces share one, with a label,
a key and a scale, as channels the sidecar overlays do. A trace on a channel this version can't read
takes no row, and the key says it's unavailable. The time axis gives the time from the
anchor, and a rule across the rows marks 0, where each occurrence lies. The view folds the
occurrences in from the recording's start and grows denser as it goes, and the key under the time
axis counts them in. A view whose anchor, `paint` or `span` needs decoded items folds what the
decoders give as they give it, and its key says what it waits for meanwhile. Point at a trace, and
the reading beside the pointer gives the time from the anchor and how many of the occurrences
passed through that pixel, with their share.

A view takes the plot's gestures and keys, inside the window around each occurrence. Turn the wheel
to zoom, and drag or Shift-scroll to move along it; with the view focused, ← and → move and ↑ and ↓
zoom. The view stretches what it shows at once, then folds again at the new zoom once you stop.
Home, or Fit the window around each occurrence in the View menu, shows the whole window again, and
each analog trace's whole range. A double click or Enter on the analog row's scale fits it to the
values the fold has met. A click places A, then B, but a cursor doesn't snap to an edge. Drag along
the time axis, Shift-drag on the rows, or drag anywhere with Select on to select a span. The readout
gives A and B from the anchor and B − A, and Measurements gives the selection's start and end from
the anchor and its duration. Clear, or Escape with the view focused, removes them, and Copy copies
those lines. While a view shows, the stepper, the overview strip and the decoded tracks keep their
room and draw nothing. A view shows its own traces, whichever channels Channels shows, even none.

On Linux, install the launcher and register `.tickwave` for your account. These commands use
`desktop-file-utils`, `shared-mime-info` and `xdg-utils`. The file picker uses the desktop portal
or Zenity.

```sh
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
app_id=io.github.escapement_project.Tickwave
binary="$HOME/.local/bin/tickwave-viewer"
launcher="$data_dir/applications/$app_id.desktop"
install -Dm755 target/release/tickwave-viewer "$binary"
install -Dm644 "crates/viewer/linux/$app_id.desktop" "$launcher"
desktop-file-edit --set-exec="\"$binary\" -- %f" --set-key=TryExec --set-value="$binary" "$launcher"
install -Dm644 crates/viewer/linux/tickwave.xml "$data_dir/mime/packages/tickwave.xml"
install -Dm644 crates/viewer/icons/tickwave-128.png "$data_dir/icons/hicolor/128x128/apps/$app_id.png"
update-mime-database "$data_dir/mime"
update-desktop-database "$data_dir/applications"
xdg-mime default "$app_id.desktop" application/x-tickwave
```

### Renderer demo and web build

The native renderer's demo opens a recording, or records a synthetic one live:

```sh
cargo run --release -p escapement-tickwave-egui --features decode,face --example demo -- web/fixtures/energy.tickwave
cargo run --release -p escapement-tickwave-egui --features decode,face --example demo -- --live 100000
```

The browser's decoder, converter and protocol decoders also need `wasm-bindgen` and `wasm-opt`:

```sh
crates/wasm/build.sh                      # the decoder, into crates/wasm/pkg
crates/convert-wasm/build.sh              # the converter, into crates/convert-wasm/pkg
crates/decode-wasm/build.sh               # the protocol decoders, into crates/decode-wasm/pkg
```

Then the web build and its tests, from `web/`:

```sh
npm install
npx playwright install chromium firefox   # once, for the browser tests
npm run check                             # typecheck, lint, unit tests, build and browser tests
```

The docs' screenshots and clips in `site/docs/img/` come from the viewer itself. After a change
to what the viewer or the Open page shows, `npm run build` and then `npm run figures` takes them
again, in both faces. It also checks what the docs quote about those screens, such as a
transfer's heading and citation, and stops where one no longer holds. It needs ffmpeg. Name pages
after it, as `npm run figures -- viewer`, to take only theirs. The worked example's figures need
its published recording, as `--worked-example=<file>`, and are skipped without it. The render
page's figures are `tickwave render`'s own PNGs, so they need the converter built first, at
`target/release/tickwave`, and are skipped without it.

The fuzz targets build with cargo-fuzz on nightly, from `fuzz/`, and `seeds` writes each target's
seed corpus from the fixtures and testdata. A reader target takes a structured input that it builds
into a file with its checks right, so mutations get past the checksums:

```sh
cargo install cargo-fuzz
cd fuzz
cargo run --no-default-features --bin seeds -- .. seeds
mkdir -p corpus/reader                                   # libFuzzer adds what it finds here
cargo +nightly fuzz run reader corpus/reader seeds/reader -- \
    -rss_limit_mb=2048 -malloc_limit_mb=1024 -timeout=10
cargo run --no-default-features --bin show -- <input>   # the file an input builds, as read
```

The protocol decoder targets take a structured input too. Their seeds, like the writer's, are a
few fixed strings of bytes, which they read as inputs. `decode_swd`, `decode_jtag` and
`decode_cjtag` build the lines a stack of reference decoders reads, and `host` builds the decoders
it runs:

```sh
mkdir -p corpus/decode_swd
cargo +nightly fuzz run decode_swd corpus/decode_swd -- \
    -rss_limit_mb=2048 -malloc_limit_mb=1024 -timeout=10
```

`restore` makes one of those stacks' decoders from arbitrary bytes, as a decode record's
checkpoint would, then runs the stack. `seeds` writes its seeds from the states the decoders wrote
on the three decoder targets' seeds, and on a sample of their corpora where those exist:

```sh
mkdir -p corpus/restore
cargo +nightly fuzz run restore corpus/restore seeds/restore -- \
    -rss_limit_mb=2048 -malloc_limit_mb=1024 -timeout=10
```

The converter carries the viewer for `tickwave open` when it's built after the web build, with the
`viewer` feature:

```sh
cargo build --release -p escapement-tickwave-cli --features viewer
```

CI runs all of this on every push to main and every pull request, in `.github/workflows/ci.yml`,
with the browser tests in Chromium and Firefox, and a release runs it again before it publishes.
Each commit's checks on GitHub show its results. In CI, the tests that need the ignored
`web/fixtures-local/` or `web/dev/vendor/` skip, and the fuzz targets only replay their seeds.

## Licence

MIT or Apache-2.0, at your choice: `LICENSE-MIT` and `LICENSE-APACHE`.

tickwave's icon and the project's dial in `site/` (`tickwave.svg`, `tickwave-mark.json`, `dial.svg`
and `favicon-tickwave.ico`) are the Escapement Project's marks, under CC BY 4.0 in
`site/CC-BY-4.0.txt`. Credit the Escapement Project. Use the marks to refer to the project or its
tools. Don't use them, changed or not, as another project's mark, or to suggest that the project
made or endorses something it didn't. The fonts in `site/fonts/` are under the SIL Open Font
License, each beside its text. The `tickwave` binary built with the `viewer` feature carries the
marks and those fonts, so its crate's licence is `(MIT OR Apache-2.0) AND CC-BY-4.0 AND OFL-1.1`.
The native viewer carries the tickwave icon and fixed instances of the same fonts, and the fonts
egui falls back to, one of them under the Ubuntu Font Licence. So its crate's licence is `(MIT OR
Apache-2.0) AND CC-BY-4.0 AND OFL-1.1 AND Ubuntu-font-1.0`. The design's fonts are in
`crates/desktop/fonts/` beside their texts, and that crate's licence is `(MIT OR Apache-2.0) AND
OFL-1.1`. Every `tickwave` binary carries three of them, from Hanken Grotesk and Martian Mono, for
`tickwave render`, which sets an SVG's text in subsets of them that keep each font's copyright and
licence notice. So the render crate's licence is `(MIT OR Apache-2.0) AND OFL-1.1` too, and each
release archive holds the fonts' licence texts.
