# The native viewer

`tickwave-viewer` is tickwave's desktop app. It shows a recording as [the viewer](viewer.md) in a
browser does, and it converts, shapes and merges captures as [the Open
page](https://escapement-project.github.io/tickwave/open.html) does, without a browser.

## Getting it

Each [release](https://github.com/Escapement-Project/tickwave/releases) comes with `tickwave-viewer`
for three systems:

| System | Archive |
|---|---|
| Linux on x86_64 | `tickwave-viewer-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` |
| macOS on Apple silicon | `tickwave-viewer-vX.Y.Z-aarch64-apple-darwin.tar.gz` |
| Windows on x86_64 | `tickwave-viewer-vX.Y.Z-x86_64-pc-windows-msvc.zip` |

Each archive unpacks to a folder of the same name, with one program in it: `tickwave-viewer`, or
`tickwave-viewer.exe` on Windows. The Linux program needs glibc 2.35 or later, which Ubuntu 22.04
has. Its archive also holds the files that [install the launcher](#installing-the-linux-launcher).
[Getting it](converter.md#getting-it) in the converter's doc shows how to check an archive against
the release's `SHA256SUMS`.

The macOS and Windows programs aren't signed and haven't been tried by hand, so the system warns
before it first runs one. To allow it:

- **On macOS**, take the quarantine mark off the program, in the folder it's in:

  ```sh
  xattr -d com.apple.quarantine tickwave-viewer
  ```

- **On Windows**, choose More info in the warning, then Run anyway.

[Building and testing](../../README.md#native-viewer) shows how to build it yourself.

## Opening a recording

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

### A capture

A capture converts as it opens, as on the Open page: a Saleae export's folder or its `.bin` files,
or a sigrok `.sr`, a `.vcd` or a `.csv` file, every channel it offers under its own name. While it
converts, the toolbar says which pass is running and how far it has got, and Cancel gives it up,
leaving the recording shown before. The recording goes into a file of its own in your cache folder's
`tickwave` folder, which goes once the viewer is done with it. A bar under the toolbar then says its
size, how long the conversion took and how each analog channel is stored. A list under the plot
describes the capture as the Open page's form does: what the reader left out and why, a row for each
channel, with its edges or samples, then the sample rate where the capture records none, the title,
and the encoding's level, block size and metadata.

### A zip

A `.zip` opens just as the files in it would, whatever folders it keeps them in, and the viewer
refuses one as the Open page does, such as a zip holding two files of one name. The viewer reads a
file the zip stores as it is straight from the zip, and unzips a deflated one into a file of its own
in your cache folder's `tickwave` folder, as it keeps a converted capture.

### An address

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

### While one opens

The recording shown stays while another opens, and stays if that one fails. Meanwhile the toolbar
says what is opening, and "Still loading after 5 s." once that long has passed. Where the plot's
data doesn't load, the toolbar says "Data did not load:" and why, and the viewer asks for it again
three seconds later, until it comes. It stops asking where another recording has taken its place on
the server: open the address again to read that one.

### Recording details

View → Recording details shows a panel under the plot with the recording's details, as the Open page
lists them: its title, its length and the time one tick stands for, its channels, its size, what it
was converted from and by what, whether its sample rate was inferred or given, the metadata it
states, and its content id. The panel stays shown as you open other recordings. The window takes the
recording's title, or its file's name where it has none.

### A program that reads the viewer

`tickwave viewing` tells a program on your computer, such as a coding agent, what the viewer shows:
the recording, the window, what's selected, the cursors, the channels, and the decoders with their
settings, saved or not ([Reading what a viewer
shows](converter.md#reading-what-a-viewer-shows)). It can't change anything here. From the first
time a program asks, an eye stays on the toolbar until you close the viewer, and Recording details
says when it was last read. Only programs you run yourself can ask, not another user's.

## Moving and reading

Use Channels to show or hide analog traces, derived traces and digital lanes. While any are hidden,
the line over the plot says how many. The rows share a time axis. Turn the wheel over the plot or the decoded tracks to zoom in time, and drag or Shift-scroll
to pan. Where the rows run past the window, the wheel over the lanes' and tracks' names scrolls
them. Each trace's value scale sits beside it. Turn the wheel over the scale to zoom the trace's
values, drag it to move them, and double-click it to fit them to the visible values. Once you've
zoomed a trace's values in, dragging the trace moves them up and down too. A scale you click or Tab
to takes ↑ and ↓ to move it, + and − to zoom it, Enter to fit it, and Home to show the channel's
whole range. The first visible trace supplies the overview.

Right-click a row for what you can do with its channel: hide it, or fit its values. In a capture you
haven't saved yet, you can also rename it, which takes you to its name in the list under the plot, or
add a sensor's reading worked out from it. A row that overlays several channels lists them first.

### The keys

Click the plot, or Tab to it, and it takes keys: ← and → move along time, an eighth of the window
or half with Shift; ↑ and ↓, or + and −, zoom; Home shows the whole recording and each trace's whole
range. Tab brings up a hint naming them. Home does the same with nothing in the plot focused, and
the View menu holds Fit the whole capture, Zoom in and Zoom out.

### Keeping the values fitted

Turn on Keep values fitted in the View menu, and every trace fits the values in view and follows
them as you move. The scales then take no wheel, drag or key, a drag on a trace moves along time
only, and Home and Fit the whole capture show the whole recording and leave the values fitted. The
viewer keeps the choice across launches. Turned off, each trace stays fitted until you move its
values.

### Row heights

Rows share the height the window has. A digital row takes up to 84 points of it, and analog rows
take the rest. Drag a row's lower edge in the names column to make the row taller or shorter. It
stays that height, the rows over it stay as they are, and those under it share what's left. With
that edge focused, the up and down arrows do it too, with Shift for bigger steps. Home and End give
the row its least and greatest height, and Enter or a double click gives it its default. With an
analog row shown, a window too short for the rows shrinks the digital ones to fit, down to their
least height, and they grow back as the window grows. Resize a row while they're shrunk, and they
keep the height they're drawn at. The rows follow the order the recording's stored view gives. A
channel this version can't read keeps its row and says so; the Channels menu lists it under
Unavailable to this version.

### Channels in one row

Channels the sidecar overlays ([Overlays](../../ANNOTATIONS.md#overlays) in the sidecar's doc) draw
in one row, at the place of the first of them shown, as in the web viewer. The names column gives
the row's label, or its channels' names, then a key of each trace's line and name. Traces on one
scale share its marks, and traces on scales of their own each mark their range's two ends, stacked
beside the trace's line. Point at the row, and its reading gives every trace, each on a line of its
own after its key, and marks the point read on each. A gesture on the row's scale moves every trace,
each by the same share of its own range where they have scales of their own. A double click fits
each trace, and Home shows each one's whole range.

### Cursors

Click the waveform to place cursor A, then click again to place B. A third click starts a new pair.
A click on a digital lane snaps to a nearby transition on that lane. With the plot focused, Enter
places A, then B, at the middle of the window, and Shift and Enter moves B there; with decoders,
Enter selects the decoded item under A. Read A, B and their time delta below the plot, with the rate
one period that long makes. Use Clear or press Escape with the plot focused to remove the cursors
and selection.

Drag a cursor by its line or its flag to move it. It snaps to the edges of the lane the pointer is
on, or of any lane when you hold it by the flag, and Escape puts it back. With the plot focused,
full stop takes A to the next edge and comma to the one before, and `>` and `<` do the same for B.
They follow the lane you last placed or dragged a cursor on, and the window moves along when the
edge is outside it. To go to a time, click A or B below the plot, type one, such as `12.4 ms`, and
press Enter.

### Selecting a span

Drag along the time axis, or Shift-drag on the plot or the decoded tracks, to select a span. With
Select on in the toolbar, any drag on the plot selects. Each end goes to an edge near it, of the
lane it's on or, along the axis, of any, or to a cursor. Until you've selected once, the time axis
says how when you point at it.

### Measurements

Open Measurements below the plot to read the visible channels at the cursors. Analog and derived
traces show the recorded values at A and B and the difference, B − A. A trace in amps also shows the
charge between them, and one in watts the energy. Digital lanes show the pulse at A. A dash means
there is no value at that position. With B placed too, each digital lane gets a line of its periods
from A to B: how many, the shortest, the median and the longest, and the clock they make. A period
that ends on the later cursor counts.

Select a span and Measurements gives its start, end and length, each digital lane's edges in it
without one right at its end, and the periods of the lane chosen beside Periods of, the first lane
until you choose another. Each analog or derived trace gets its samples in the span, their least,
mean and greatest value, and their integral over time: charge from a current, energy from a power.
Where the span holds no measured time, in a pause or over lost samples, those are dashes. A lane
whose level isn't known somewhere in the span, in a gap, says how many gaps the span holds, since
its counts and periods leave them out. A figure still being read shows "…". The panel stays as tall
as its lines have made it until you close the recording, up to almost half the window, and scrolls
past that. Copy, beside Clear, copies every line the readout shows.

### From one channel's edge to another's

With A on one edge and B on another, press "Every pair like this" beside Measurements. It finds every
pair of edges like those two and gives how many there are, their shortest, median and longest time,
and the edges in no pair, at the top of Measurements. It works as in the
[web viewer](viewer.md#from-one-channels-edge-to-anothers), and in a merge you haven't saved too.

### Saving a picture

View → Save a picture… writes the plot as a PNG, with its decoded tracks, your cursors and the
selection. It holds the rows the window shows, so make the window taller first if you want more of
them. The panel beside the tracks and what the pointer adds are left out.

### Taking it into another program

View → Export… writes the recording as a VCD file or a sigrok session, as [in the
browser](viewer.md#taking-it-into-another-program).

### Day and night

The window wears day or night as the desktop is set, or as you choose in the toolbar's Desktop menu,
which it keeps across launches. It holds still when the desktop asks for reduced motion.

## Annotations

The viewer reads bundled annotations or a `<name>.annotations.toml` sidecar beside the recording on
disk, including its JSONL files and stored starting view. Use Open annotations… to choose another
sidecar. A sidecar with problems doesn't stop the recording opening: it opens without what breaks a
rule, and a box under the toolbar lists each problem on a line of its own until you close it. A
sidecar that doesn't parse, is of a format the viewer can't read, or is for another recording shows
nothing. Opened over a recording already shown, it leaves that recording its annotations, and the
same box says why.

The annotations on the channels shown sit in a lane over the first row, as in the web viewer: a span
as a bracket and a point as a tick, each labelled where its label fits. Where the lane has no room
for every note in the window, the names column beside it says how many it left out, such as "37
more". Point at a note for its time, its words and its text. Click it to show it: the window moves
to it, and the note is drawn in full ink with its bounds ruled across the rows.

### Stepping through them

The stepper after View steps through the annotations of one kind. Choose the kind in its dropdown,
and ‹ and › show the one before and the one after. The count between them says where you are,
such as 3 of 16. Click a note in the lane, or pick one in the Annotations panel, and the stepper
moves to it and its kind. Decoded aliases join the steps at their places. Select a decoded item that
an annotation of the stepper's kind names, and the stepper moves to that annotation. Otherwise it
takes the item's kind, and ‹ and › step through the decoded items of that kind.

### The Annotations panel

Open Annotations to search by label or ID, or to list one kind. Select a row to show it. Beside
the list, the panel gives the selected annotation's text, and its measure with the reading, such
as the rate of a clock over the annotation's span. Enter an exact annotation ID or decoded citation
and choose Go to open it. Anything reading the annotations leaves out, such as an annotation past
the end of the recording, one on a channel this version can't read, or a table from a newer version
of the format, is listed at the top of the panel. The toolbar counts it at its end too, when
nothing else shows there, as "3 left out of the annotations".

## Editing annotations

Choose Edit to open the editor beside the plot, where you add, change, move or delete
hand-written notes; Edit again closes it, and the plot stays in use meanwhile. Its head names the
file the notes are kept in and says "Changes not saved", or "Saved" and the file's name. Under the form, a list holds every annotation in the sidecar's order,
the hand-written ones first. Each row gives what an alias names, and the annotation's times unless
it is an alias of a decoded item; a generated annotation's says where it comes from and the alias
that names it. Click a row, or a note in the lane, to show it in the form; a row's click shows it in
the plot too. ↑ and ↓ beside a hand-written row move it in the file. Generated annotations are
read-only there: ⋯ → Name it starts an alias of one, its label, kind and text shown faintly in the
empty fields until you write your own. If the form has changes you haven't applied when you pick
another annotation, the editor asks whether to apply them, discard them or keep editing.

New annotation takes the span you selected on the waveform, or the one between cursors A and B, or a
point at cursor A alone, so select a span or place A first. ⋯ → Take the selection does the same for
the annotation in the form. Use Reference to name a generated annotation or a decoded citation. An
alias takes its span and channels from what it names, so those fields are off. If the file gives an
alias channels of its own, the form shows those. Channels lists the recording's channels, filtered
as you type, and says "Every channel", the channel's name or how many. Kind offers the kinds the
sidecar already uses that match what you type. An edit changes only the fields you change, and the
rest stay as the file has them. Each edit you apply shows at once in the plot, the stepper and the
Annotations panel, before any save. While the editor is open the lane stays over the first row, and
where no annotation lies on the channels shown anywhere in the recording it says "No annotations on
the channels shown".

### Saving the notes

Save puts the notes in the recording's own file, so whoever you send it to has them, and it opens
the way the plot stands, as [one you save from a capture](#saving-it) does. What was recorded stays
as it was, and so does the file until the new one is whole. If you opened the notes
from a sidecar's file, or one stands beside the recording, Save writes that file instead. A recording
read by its address has no file on disk, so its first Save asks where, and offers your Downloads
folder. If another program has changed the notes on disk since you opened them, Save leaves them as
they are and says so.

The menu beside Save has Sidecar on its own, which writes `<name>.annotations.toml` and any files it
includes, for a page that keeps them beside the recording. Save goes on in that file from then on. It
also has Copy of the recording with the notes, which leaves the recording you opened as it is.

Discard changes… puts the notes back as they were last saved, their decoders too. With the editor
closed, the toolbar gives the editor's words while there are changes not saved. Closing the window,
or opening anything else, asks first while there are changes not saved.

## Decoding

Decoder settings from the active sidecar open with the recording. To add an analysis, choose
Decoders, then Add decoder…; with nothing decoded yet, the same press starts decoding. A decoder you
add, change, move or remove goes into the sidecar's `[[decode]]` tables as a change not saved, the
sidecar read first if the editor hasn't read it. Where the sidecar can't take it, as with a
`decode = [...]` array written inline, the editor's head says why, and so does the toolbar with the
editor closed, and the change stays in the view only. Where the recording's decode record doesn't
give an analysis, a line above the plot says which one decodes from the start, how far it has come
and why; point at it for the record's own words.

The list, the forms and the tracks work as they do in the browser, so [the viewer's
page](viewer.md#decoding) covers them. [Reading a UART](viewer.md#reading-a-uart) takes you through a
serial line, [Reading an I2C bus](viewer.md#reading-an-i2c-bus) through a bus,
and [Reading an SPI bus](viewer.md#reading-an-spi-bus) through a flash's.

Select a decoded item in its track to inspect it in the Selected, List and Text panel, and
double-click it to zoom to it. Choose A to B in List to see decoded items between the cursors. Each
tab's ⋯ menu can save what it copies, in a file named after the analysis: the List's rows as TSV,
such as `swd.tsv`, the Text's lines as `mem.txt`, and the selected item's details and citation as
`swd-item.txt`.

## Persistence views

A sidecar can declare persistence views ([Persistence](../../ANNOTATIONS.md#persistence) in the
sidecar's doc): a window around every occurrence of an anchor, laid over the others. Where the
sidecar declares any, a Persistence dropdown comes last on the toolbar. It lists None, then each
view by its label, or by its traces' channel names joined by " / " where it has none. Choose one,
and it takes the plot's place at the plot's height. A view that needs more room takes it, and the
plot scrolls. Choose None to go back to the plot as you left it, with its window, cursors and
selection.

[Persistence views](viewer.md#persistence-views) in the browser viewer's guide says how to read a
view, and how to move and measure in it. The native viewer differs in these:

- The key is under the time axis.
- Fit the window around each occurrence is in the View menu.
- Measurements gives a selection's start and end from the anchor, and its duration.
- The stepper, the overview strip and the decoded tracks keep their room and draw nothing while a
  view shows.
- A view shows its own traces, whichever channels Channels shows, even none.

## Shaping and saving a capture

Once a capture has converted ([A capture](#a-capture)), you can name, move and trim its channels
before you save it as a recording.

The plot and the list shape the capture together. Drag the grip at the left of a row's name sideways
to move its channel in time, or up and down to move its row. Zoomed in far enough to show edges, an
edge of it lands on another row's edge within a few pixels, unless you hold Alt. Drag the bar
outside either end of a channel's data to trim it, and the part left out fades. Escape, or Clear
under the plot, takes back the trim you just made. A focused grip takes ← and → to move its channel,
Shift for ten times as far, and ↑ and ↓ to move its row. A focused bar takes ← and →, and Home on
the start bar or End on the end bar keeps the channel's data from its start or to its end again.
Time, at the end of a row, opens the channel's move and the span it keeps as fields, in ticks or as
times such as `-40 ns`. They follow the grips and bars, and a time typed into one moves or trims the
channel. Trim to the selection, on the bar under the toolbar, trims every channel to the span
selected, and the bar says how much of the capture that leaves. A name typed for a channel shows in the plot, in the decoder dialog's channel choosers and
in its words as you type it, and a channel you don't take leaves the plot. Take none, over the list,
unticks every channel, and Take all ticks them again.

To see a sensor's volts as what it measures, press Add a channel worked out from these, under the
list. Choose the channel, say what its output stands for, such as 100 mV for 1 mA, and give the new
channel a name. It shows in the plot right under the one it's from. The same form adds a power or
[a difference](converter.md#a-current-a-power-or-a-difference). The viewer converts the capture again
to add the channel, so on a large capture that takes as long as opening it did, and Cancel, on the
toolbar, stops it. Remove, in the channel's row, takes it off again.

### Setting up the next capture

You don't have to name everything again for the next capture of the same board. While it's shaped,
open the ▾ beside Open…, choose Use the setup of a recording…, and pick a recording you saved. The
capture takes the names, units and order of its channels, hides the ones it hides, and takes its
decoders in place of any the capture has. It goes by the instrument's own name for each channel, such
as `digital_3`. The line over the list says how many channels it knew, and one it didn't know keeps
its name and comes last. Moves, trims and notes stay behind, since they belong to one capture.

### Saving it

Save, at the start of the bar, asks where to write the recording. It offers `<stem>.tickwave` beside
the capture first, then wherever the last Save wrote. With the list and the plot as the capture
opened, Save writes the recording it converted to. Otherwise it converts the capture again with the
list's channels, names, units, rate, title, metadata and encoding, and the plot's moves and trims.
While it converts, Cancel stands in Save's place and the bar says each pass. Cancel leaves the
capture as it was, and nothing at the destination. The recording saved then opens, and Shape again,
in Save's place, goes back to the capture with the list and the plot as you left them. Once you've
changed the list or the plot, or put notes or decoders on the capture, closing the window or opening
another file asks first.

The recording opens the way the plot stood when you saved it: on the same stretch of time, and
without the channels you'd hidden in Channels. They're still in the file, and Channels shows them
again. Any tickwave viewer opens it so, on whatever machine. To have it open on the whole capture,
press Home before you save.

### Notes and decoders on a capture

Notes and decoders you add to a shaped capture go into the recording Save writes. The editor says so
where it would name its sidecar file, and has no save of its own. A capture takes no sidecar: Open
annotations… is off while it is shaped, and a sidecar dropped on it is refused. A note on one
channel moves with that channel, in the plot and in the editor's list and form, while the capture
keeps it where it was written. Save puts the notes and decoders in the recording it writes, each
channel under its new name, so one file opens with them anywhere. The bar says what the recording
holds and what was left out: notes outside it or on channels you didn't take, names of decoded
items, and decoders reading a channel you didn't take. On the recording saved, the editor's Save
writes a sidecar beside it, asking first where a file is already there. Shape again asks before it
leaves notes made on the saved recording since, saved in a sidecar or not. Saved again, the recording
is another one than that sidecar's. It opens with the notes it holds, and a box says what's wrong
with the sidecar.

Decoders on a shaped capture read its channels moved, as they do [in a
browser](converter.md#converting-in-a-browser).

## Merging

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
the merge. Remove merges the rest again, or shows the one left on its own. Each new merge keeps the
list's fields as you left them. Edit is off while you shape a merge.

### Saving a merge

Save on a merge asks where, offering the recordings' names joined by `+`, as
`identify-swd+energy.tickwave`, beside the first. It merges the recordings again with the list's
channels, names, units, title, metadata and encoding, and the plot's moves, trims and alignments.
Each recording's generated annotations go into the merged recording, and those written by hand stay
out, as their times are their own recording's. The decoders you added to the merge go in too. While it merges, Cancel stands in Save's place. The
merged recording then opens, and the bar says its size, how long the merge took, and what the merge
carried, left out or renamed. Shape again goes back to the merge as you left it.

## The command line

On the command line, the recording and `--sidecar` each take a path or an address:

```sh
tickwave-viewer https://example.org/capture.tickwave
tickwave-viewer --sidecar notes.toml capture.tickwave
tickwave-viewer --at first-read capture.tickwave
tickwave-viewer --window '377.09 ms..377.25 ms' capture.tickwave
tickwave-viewer --persistence rises capture.tickwave
```

`--at` opens at an annotation's ID or a decoded citation, and `--window` at a span, both ends in
ticks or both with units. Give both to open the target in that window. `--persistence` opens on the
sidecar's persistence view with that ID, in the plot's place ([Persistence
views](#persistence-views)). Where the sidecar declares no view of that ID, the plot shows and the
toolbar says so. Given on its own, a capture converts, and a folder or a zip opens as its files
would, as Open… takes them. Any other file opens as a recording, whatever its name.

With the CLI installed, `tickwave open --native capture.tickwave` starts the viewer and hands it
`--sidecar`, `--persistence`, `--at` and `--window`. Place `tickwave-viewer` beside `tickwave`
or on PATH. `--native` works with any build of `tickwave`, one without the browser viewer included.

## Installing the Linux launcher

On Linux, install the launcher and register `.tickwave` for your account. These commands use
`desktop-file-utils`, `shared-mime-info` and `xdg-utils`. The file picker uses the desktop portal
or Zenity.

First say where the program and the launcher's files are. In the folder the archive unpacks to:

```sh
program=tickwave-viewer
files=.
```

Or in the repository, once you've built the program:

```sh
program=target/release/tickwave-viewer
files=crates/viewer
```

Then, in the same shell:

```sh
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
app_id=io.github.escapement_project.Tickwave
binary="$HOME/.local/bin/tickwave-viewer"
launcher="$data_dir/applications/$app_id.desktop"
install -Dm755 "$program" "$binary"
install -Dm644 "$files/linux/$app_id.desktop" "$launcher"
desktop-file-edit --set-exec="\"$binary\" -- %f" --set-key=TryExec --set-value="$binary" "$launcher"
install -Dm644 "$files/linux/tickwave.xml" "$data_dir/mime/packages/tickwave.xml"
install -Dm644 "$files/icons/tickwave-128.png" "$data_dir/icons/hicolor/128x128/apps/$app_id.png"
update-mime-database "$data_dir/mime"
update-desktop-database "$data_dir/applications"
xdg-mime default "$app_id.desktop" application/x-tickwave
```

## When something won't open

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

[When a recording won't open or convert](viewer.md#when-a-recording-wont-open-or-convert), in the
viewer's doc, goes through the Open page's words, with what to do about each.

## Where next

- [The viewer](viewer.md): the same view in a browser, and what a reading can be trusted to.
- [The converter](converter.md): converting, merging and checking on the command line.
- [Sidecar](../../ANNOTATIONS.md): the annotations, decoders and persistence views beside a
  recording.
