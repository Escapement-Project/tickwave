# The viewer

The viewer shows a tickwave recording. Each channel has a row, all on one time axis. A digital
channel is drawn from its edges, and an analog channel from its samples. Decoders draw what the
channels carried, such as SWD transfers, as tracks under them. The same view opens on
[the Open page](../open.html) and wherever a page cites a recording, as
[tickwave's main page](../index.html#page) does. [Getting started](getting-started.md) takes you
from a recording to a decoded item in one sitting.

## Opening a recording

On [the Open page](../open.html):

- **By its address.** Give the recording's address, and its sidecar's if it has one, and press
  Open. The page's address then names both, so a link to it opens the same recording.
- **From this computer.** Press Choose files, or drop the files on the page: a `.tickwave`
  recording, with its sidecar's `.toml` and `.jsonl` files if it has them. They stay in your
  browser, and nothing is uploaded, so a link can't share them.
- **A capture.** A Saleae export's folder, from the menu beside Choose files, or a sigrok `.sr` or a
  `.vcd` file converts first, and opens once converted. There its channels can be moved and
  trimmed: [Converting in a browser](converter.html#converting-in-a-browser) says how.
- **A zip.** A `.zip` of any of these opens as the files would.

Under the view, Recording details gives the recording's title, length and channels, the time one
tick stands for, its size, what it was converted from, and its content id.

On the Open page, another capture or recording can join the one shown, to merge them on one time
axis. You line each recording up with the others by hand
([Converting in a browser](converter.html#converting-in-a-browser)).

Where a recording won't open, the page says why:
[When a recording won't open or convert](#when-a-recording-wont-open-or-convert) lists each case.

### The Open page's address

The page's address names the recording as `?src=` and its sidecar as `?annotations=`. With
`?annotation=` as well, it opens at that annotation, or at the decoded item a citation names
([Citing a decoded item](#citing-a-decoded-item)). `?window=` gives a span to show, as two tick
counts, such as `?window=377113809+377124212`. A zoomed-in figure links to the span it shows this
way.

A recording on another site opens only if that site lets other sites read its files: its server has
to answer with an `Access-Control-Allow-Origin` header (CORS).

### A zip

The folders inside a zip don't matter, but two files with one name do: the page refuses those,
since either could be the one meant. With several recordings in it, the page lists them to open one
at a time, each with the sidecar named after it. The page reads files a zip stores as they are or
deflated, as common zip tools write them.

### How a view starts

A recording's sidecar can store how a view of it starts: which channels it shows, in what order,
the span it opens at, and the trace's colour. The view starts that way wherever the page says
nothing else. Bundled into the recording, the sidecar goes with it, so a recording downloaded from
a page opens here as the page showed it.

### Download

A view on a page may offer Download beside Open. It saves the recording as the page serves it, its
bundled sidecar with it. Where the page names a sidecar of its own, Download opens a list instead:
the recording, then the sidecar's files, the hand-written file first, then each file it includes.
Each link saves one file under its own name.

## Sharing a capture on GitHub

A capture attached to a GitHub issue or discussion opens in any browser, a phone's included, with
nothing to install.

1. Zip the recording, with its sidecar's files if it has them. A capture to convert can go in the
   zip instead: a Saleae export's folder, or a `.sr` or `.vcd` file.
2. Attach the zip to the issue or discussion.
3. Give the attachment's address to [the Open page](../open.html) as a recording's address. The
   page shows two steps: download the zip, then choose it.
4. Post the page's address beside the attachment. It is the Open page with `?src=` and the
   attachment's address, such as
   `open.html?src=https://github.com/user-attachments/files/123/capture.zip`.

A reader who follows the link downloads the zip and chooses it on the page; on a phone, from its
downloads. If the browser unzips the download itself, choose the `.tickwave` file inside.

### Why it takes two steps

GitHub takes attachments of up to 25 MB, in a list of formats that leaves out `.tickwave`, so a
recording goes in a zip. GitHub doesn't let other sites read its attachments, so the Open page can't
fetch one, and the reader downloads it instead. The page takes only GitHub's own attachment
addresses this way. An attachment in a private repository needs a GitHub sign-in to download, so
share captures in a public one.

## Moving and zooming

- **Zoom.** Hold Ctrl (Cmd on a Mac) and turn the wheel to zoom about the pointer, or pinch on a
  trackpad or a touch screen. Once you have clicked in the plot, the plain wheel zooms too, until
  the pointer leaves it. Before that, the plain wheel scrolls the page.
- **Move.** Drag, swipe sideways, or hold Shift with the wheel to move along the capture.
- **Keys.** With the view focused, the left and right arrows move it, an eighth of the span shown at
  a time, or half with Shift. The up and down arrows, or plus and minus, zoom in and out. Home shows
  the whole capture, and every analog channel's whole range.
- **The menu.** The ⋯ menu beside the Panel button does these too: Fit the whole capture, Zoom in
  and Zoom out, each with its key beside it.

Tab to the view, and it shows its keys for a few seconds. [Keys](#keys) lists every key the view
takes.

### How the view moves

A zoom step eases into place over about 150 ms. An arrow key's move glides into place the same way,
and a key held down glides on. Where the system is set to reduce motion, each step jumps there
instead, and so it does where the view takes longer to draw than a frame at 60 Hz. A drag, a swipe
and the wheel move the view at once.

A key held with Alt, Ctrl or Cmd is left to the browser, so Alt with an arrow still goes back or
forward.

The toolbar, with the Panel button, its ⋯ menu and the stepper, stays at the top of the window while
any of the plot is on screen.

## Reading a channel

Point at a row to read it there.

- **An analog channel** gives the sample's value, or the smallest and largest value where one pixel
  covers several samples. Where those two read the same to the channel's digits, it gives the one
  value. The point read is marked on the trace: a dot on the sample, or a bar from the smallest
  value to the largest.
- **A digital channel** marks the pulse under the pointer with two spans: its width, between its
  edges, and its period, to the next edge the same way. A label gives the pulse's duty, its
  frequency and 1/width. That is the width as a rate: one UART bit's gives the baud rate. Once the
  row is tall enough, the width and the period sit on their spans; until then the label gives them
  too.
- **Several edges in one pixel** read as how many there are in the time the pixel covers, and how
  much of that time the channel was high. The label asks you to zoom in. Zoomed far out, these are
  estimates, and the label gives their range
  ([What a reading can be trusted to](#what-a-reading-can-be-trusted-to)).
- **A long pulse** can end far past what the view has read, as on a quiet line seen close up. The
  label then says it is measuring. Keep the pointer within the pulse and it goes on; once measured,
  the pulse reads at once anywhere along it. If the measurement fails, the label gives the level
  alone. Move off the pulse and back to try again.

Where the instrument lost data, the row is shaded: where a digital channel's level was not known,
and where an analog channel lost samples, between two runs of samples, before its first or after
its last. The trace breaks there. Where the instrument only paused, the trace breaks and nothing
is shaded. Over lost samples the label says "unmeasured", and where a digital channel's edges were
lost it says "edges lost". A pulse that runs into such a gap reads "at least" its width, and the
label adds "edges lost before" or "edges lost after".

### Where the label sits

The label sits next to the row you point at, on the side toward the middle of the rows. A measured
pulse's label is centred under the pulse. Any other label sits beside the pointer, to its left
where there is room, so the row next to it stays in view where you point. It never covers the row
you point at, though it can cover the one next to it. The row you point at is shaded, and its name
is drawn darker.

A row at least three times as tall as the longest label it can show isn't shaded. For a digital
channel that label has six lines; for an analog one, a single line. The label sits inside such a
row instead, beside the pointer, clear of the trace and the pulse's marks. Where the trace leaves no
room inside the row on either side of the pointer, the label sits next to the row as it does for a
short one.

Where there is no room for its lines, the label goes on one line, or over the time axis. It always
stays on the part of the view you can see. It hides when the page scrolls, or a box the view sits
in, until you move the pointer again.

## Where edges crowd

Zoomed out, a digital channel's edges come closer together than a pixel. There the row shades the
band between its two levels instead of drawing each edge. The darker the shade, the faster the
channel switches. An edge, a short pulse or a short burst that stands apart stays a line across the
band, so a flag raised once in an hour shows at every zoom.

### How the shade is set

The shade gives the rate in edges a second, on a scale that is the same at every zoom and in every
recording: faint at one edge a second or fewer, 60 % of the line's ink at 100 million and above,
and darker by the same step for every tenfold rise between. Two captures of the same activity look
alike side by side. Even the busiest band stays lighter than the line, so a crowded stretch reads
as a fill.

Each level's line shades with the band, by the share of the time the channel spent at that level
over the few pixels around it. The level it spent most time at takes the band's shade; the other
takes a part of it, in proportion. An even clock's two lines both take the band's shade; a line
high three quarters of the time has its high line at the band's shade and its low line at a third
of it. Wherever the stretch holds an edge, the fainter line shows at least a fifth of the band's
shade, so a rare excursion stays visible. Outside a busy stretch a held level's line is solid, so
it steps from solid to the band's shade where a stretch begins. A short pause between two busy
stretches keeps its gap, and its line takes the band's shade.

An edge that stands apart is a line across the band. So is a short pulse or burst that stands
apart: edges too close together to show apart, spanning too little to fill a stretch, draw as one
line at their middle, whatever pixel they fall in. A flag raised for a few microseconds in an
hour reads as a solid line at every zoom, and so does each of several flags raised close
together. Where other edges come near each other without crowding into one pixel, each line fades
towards the shade a stretch of them would take, so neighbouring edges and a crowded stretch read
alike.

Zoomed in on a burst far busier than the rest of a long capture, the row goes on shading it until
the view is narrow enough to hold its edges.

## Row heights

Drag a row's lower edge in the names column to make the row taller or shorter. With that edge
focused, the up and down arrows do it too, with Shift for bigger steps. Home and End give the row
its least and greatest height, and Enter or a double click its default.

## An analog channel's scale

An analog row's scale, the values at its left, zooms and moves on its own.

- **Zoom.** Hold Ctrl (Cmd on a Mac) and turn the wheel over the scale to zoom its values about the
  pointer, or pinch it with two fingers on a touch screen.
- **Move.** Drag the scale up or down. Once the values are zoomed in, a drag over the row's traces
  with a mouse or a pen moves them up and down as well as along the capture. On a touch screen, a
  finger moving up or down there scrolls the page, so move the values with a finger on the scale.
- **Fit.** A double click fits the scale to the values in view.
- **Keys.** With the scale focused, the up and down arrows move it, with Shift for bigger steps, and
  plus and minus zoom it. Enter fits it to the values in view, and Home shows its whole range.

### How the scale starts

A scale zooms in no further than four steps of the instrument's resolution.

The view waits for every analog channel's overall range before it draws, so the scales and the
channel names beside them are in place from the first frame. A recording gives the range with the
first data the view loads. In a merge preview at the fastest recording's rate, a channel whose ticks
don't fall on whole ticks of that rate has no range at first: its row shows the channel's name
alone until the view has shown all of the channel, and then its scale.

## Cursors and spans

- **Cursors.** A click places cursor A, and the next click cursor B. A tap does the same, and the
  readout under the view says so after the first. A cursor snaps to an edge within a few pixels on
  the row clicked. A click on the annotation lane at the top, between its notes, places one too.
  With the view focused, Enter places them at the middle of the view, and Shift+Enter places cursor
  B there, or A where none is placed. On a view with decoded tracks, Enter selects a decoded item
  instead ([Selecting an item](#selecting-an-item)).
- **A span.** Drag along the time axis to select a span, or hold Shift and drag anywhere on the
  plot. The plot says so as the pointer comes onto the axis, until you have done it once.
- **Clear.** Clear, at the end of the readout's first line, removes the cursors and the selection,
  and so does Escape.

The readout under the view gives both cursors' times and the interval between them. It gives each
analog channel's value at each cursor, with "no unit" where the recording gives it none, and each
digital channel's pulse at cursor A. With both placed, it gives each digital channel's periods
between them, as a selection gives them for one channel.

For a span, the readout gives its length and counts each channel's edges in it. For one channel it
measures the clock: how many periods there are, their least, median and greatest, and the running
clock. That is the clock's rate and period with the pauses left out.

The panel's List can list a decoder's items in the selection, or between cursors A and B
([The panel](#the-panel)).

### What the readout keeps

The readout keeps the room it has taken, so once a selection has shown its lines, a new one, Clear
or a cursor moves nothing on the page.

A span with more than 2,097,152 different periods, far more than a clock has, gets no median, and
its running clock is the mean of every period, the pauses with them. The readout says so.

## Annotations

A recording can come with annotations, from its sidecar: named spans and points, shown above the
channels.

- **Show one.** Click an annotation's label to show its span.
- **Step through them.** The stepper at the toolbar's end steps through one kind of annotation, such
  as every WAIT a target answered: › to the next, ‹ to the one before. Its dropdown chooses the
  kind.
- **Read who drives a line.** An annotation can paint its channels in a role, such as who drives a
  line: the probe, the target, or neither. The line takes the role's colour, weight and dash over
  the annotation's span. A key on the toolbar lists every role, as its lines are drawn.

### How the stepper steps

The stepper starts at the kind of the annotation the view opened at, or else the kind of the
sidecar's first one. From the whole recording, › goes to the first and ‹ to the last. Zoomed in, ›
goes to the first that starts in view or after it, and ‹ to the last that starts in view or before
it. With a decoded item selected that one of them names, such as a session, the steps go on from
it. With one selected that none names, the stepper steps through decoded items instead
([Stepping through items](#stepping-through-items)).

The sidecar declares its roles, each with a label and a look of its own, which a page can restyle.

## Decoding

A view decodes the protocols on a recording's channels, such as SWD, JTAG and cJTAG, and draws what
they carried as tracks under the channels. Each decoder the view runs is an analysis. One that reads
the wire, such as SWD, reads channels. One stacked on another, such as ADIv5 on SWD, reads what that
one decodes. Where the recording's sidecar has `[[decode]]` tables
([Decoding](annotations.html#decoding) in the sidecar's doc), the view decodes as they say from the
start. Otherwise it decodes nothing until you add a decoder, and nothing of decoding loads before
then. Selected, in the panel, then says to add one with Add decoder… in the ⋯ menu beside Panel.

### Adding a decoder

1. Press ⋯ beside Panel and choose Add decoder… from its menu. A dialog opens on a list of what can
   be added: a decoder that reads the recording's channels, a decoder that reads an analysis already
   in the view, and a preset stack, such as SWD, ADIv5, MEM-AP.
2. Type part of a name. The list narrows as you type, and marks the letters that matched. With
   nothing typed, the ones you picked before on the page come first. Choose one with a click, or
   with the arrow keys and Enter.
3. The form has a dropdown for each input, listing the recording's channels, each with how many
   edges it has. Each input starts on the channel of its name. A decoder's clock with no channel of
   its name starts on the channel with clearly the most edges: at least twice any other's. Each
   setting is named in words, with its default and what it does beside it. Hover over a setting's
   name to see the key a recipe gives it. A stack's form has a section for each decoder.
4. Press Save, or Enter in a field. Save waits until every input that needs a channel has one.

The new track lies right under the one it reads. Its analysis takes an id, such as `swd`, which its
items' citations begin with. Where the view has an analysis of that id already, or the sidecar has a
[generator](annotations.html#a-generators-file) of that name, it takes `swd-2`, or the next number
that is free. A decoder the view runs already, on the same inputs, is refused, and the form says so.
A stack's analyses that are there already are the ones the rest of it reads. Under the list, the
dialog names the sidecar's aliases of items that no analysis in the view decodes, and where each
stands.

Where a decoder finds nothing, its dialog says why where the channels tell: two of its inputs on one
channel, or an input's channel with no edges in the recording.

### Reading the tracks

A track has its decoder's name and its rows' names in the names column. A row holds one or more
kinds of item. A track that reads the wire has a last row, bits, which holds its items' parts. A row
whose items can overlap lays them out in lanes, with a bracket down its lanes beside the plot. An
item keeps its lane while it stays in view, and one coming into view takes the first lane free.

Zoomed out, a row shades each column where its items start, as a crowded channel shades its edges:
the faster they start, the darker. A mark along the row's top shows where any of them is marked
(below). Point at a shaded column, and its tip says a click zooms in. Click or tap it, and the view
zooms in until the track draws those items as boxes. A row of summaries, such as SWD's sessions and
groups, keeps its boxes at every zoom, wherever few enough of them meet the view to stand apart.

Zoomed in, each item is a box with its fullest label that fits. The bits row shows each part, in
the colour of the role that drives it, with its value, or its bits once each of them has room. A
channel that drivers take turns on, such as SWD's SWDIO, is drawn in the look of whoever drives
each part. The key on the toolbar names the roles.

A track outlines an item in the attention ink where decoding cut it short, or where it holds a value
the decoder couldn't know. Input not decoded yet is hatched. Input the instrument lost is shaded,
as it is on the channels.

### Selecting an item

Point at a box to see its label and its time. Click or tap it to select its item: the box is
outlined in ink, and the panel opens on the tab it was on. Where the panel lies under the foot of
the screen, as it can on a phone, the plot says the item's details are below. Double-click the box,
or choose Zoom to it from the ⋯ menu in the panel, to zoom in until the item fills most of the view
and its label shows.

With the view focused, Enter selects the item under cursor A, the highest track's first, placing A
at the middle of the view first if it isn't placed, and opens the panel. Where a track counts its
items there, Enter zooms in on them first, as a click on the column does.

### The panel

The panel holds the decode's results, on three tabs: Selected, List and Text. The Panel button
opens it at any time, and puts it away again, the selection kept. It opens under the plot, or
beside it in a view at least 1200 px wide. Beside it, the plot keeps its scale, and its right end
comes in. Each tab's own actions are in its ⋯ menu.

Selected shows the selected item in full: its heading, its time and length, its status and its
citation. Then come its fields, and its parts, each of which opens to its bits. Then the values it
couldn't know and why, its links to other items, each named by its analysis, kind and label, and the
items that read it, such as ADIv5's register access for an SWD transfer. A link selects its item.
For an item its track marks, Selected says why, in the ink the track marks it with. Its ⋯ menu has
Copy the citation, Copy as text, which copies the whole tab, and Zoom to it.

List shows an analysis's items as rows in time order: each item's start, its kind and its label,
with ! where its track marks it. The first dropdown chooses the analysis. The second chooses what it
lists:

- the window: the items the decode holds where the view is;
- the selection, or the span from cursor A to cursor B, while one is placed;
- the selected session, or another item of a summary kind, while one is selected.

For a span, the decoder decodes that span for the List alone, exactly, wherever the view is. The
List says how far it has come. It decodes at most 150,000 items, those of every analysis in the
chain counted: for a span that holds more, it says about how many. Going back to the window,
choosing another span or putting the panel away stops the span's decode. Zoomed out, where the
tracks count their items rather than keep them, the List of the window says to zoom in.

Kinds opens a list of the analysis's kinds, each ticked while the List shows it. Type to filter it.
Its first entry, marked only, shows only the items their tracks mark. The button says how many kinds
show, as "Kinds: 3 of 12". A protocol's own errors, such as SWD's WAIT, are kinds of their own.

Click a row, or move to it with the arrow keys and press Enter, to select its item. Where the view
doesn't show the item whole, it moves to it. The List's ⋯ menu has Copy the rows, and Download as
`swd.tsv`, named after the analysis. Both give the rows the List shows as text: a line naming each
column, then a row a line, tab-separated: the item's start in milliseconds as a plain number, its
kind, its label, and ! where its track marks it.

Text shows the bytes of an analysis that gives text, joined into lines. MEM-AP gives each read's
bytes in memory order, so a string or a log read from the target reads as it is. A line longer than
the panel goes on in the rows under it. Its ⋯ menu copies the text, a line a line, its start's
time then its text, tab-separated, or downloads the same as `mem.txt`.

### Stepping through items

While an item is selected, the stepper at the toolbar's end shows its kind, last among the kinds. ›
selects the next item of that kind and ‹ the one before. Where the window holds no other, they look
past it: the view jumps to the nearest stretch where items of that kind start, and selects the one
it finds there. Where the decode's counts say none lies that way, the step is disabled. Where a step
finds none, the plot says so and the view goes back. The stepper counts annotations but not decoded
items, so for a decoded kind it shows a dash in place of the count.

### Changing a decoder's settings

A track's name opens its analysis's dialog, on its form. The form says the decoder and what it
reads, what the analysis takes from the recording's decode record, and what it has decoded. Then
come its inputs and its settings. Where a setting differs from the recording's `[[decode]]` tables,
their value shows beside it. Change what you need and press Save, which makes the changes as one.
With nothing changed, Save closes the dialog and decodes nothing again. A value the decoder doesn't
take is refused: the setting is marked with what it takes, and the dialog stays open. Reset puts
every setting at its default. Cancel or Escape closes the dialog unchanged.

A change decodes the analysis's chain again from the start. The window on screen decodes at once,
ahead of that pass, and draws pale and dashed until the pass reaches it. The selection stays, and
is read again once the change has decoded over it.

The ⋯ beside Panel has Use the recording's settings, which puts the decoders back as the recording's
sidecar has them, in its order. It then reads Use my settings, which puts yours back. Any other
change lets yours go. An analysis set back to what the decode record holds takes the record again,
with no pass. A recording without `[[decode]]` tables has no settings of its own, so the menu offers
it disabled. There a setting changed from its default is marked in the form as one that differs.

Changes stay until the page reloads. On the Open page, a change goes into the sidecar's `[[decode]]`
tables too, in the tracks' order, so saving the sidecar keeps it.

### Moving and removing a track

Point at a track's name, or tab to it, and a grip (⠿) and a ⋯ show after it. Drag the grip up or
down to move the track among its siblings: those reading the same analysis, or the wire analyses
among themselves. With the grip focused, the up and down arrows move it too. The ⋯ menu has Move up,
Move down, and Remove, which removes the track with every analysis that reads it. A track moves with
every track stacked on it, and a move decodes nothing again. On a touch screen, tap a name once to
show its grip and ⋯, and again to open its dialog.

### Citing a decoded item

Each decoded item has a citation: `<analysis>/<kind>/<anchor>`, such as `swd/transfer/377095057`.
The anchor is the tick of the clock edge the decoder read the item's first bit on. Decoding the
recording again gives the same item the same citation. Selected shows an item's citation, and Copy
the citation, in its ⋯ menu, copies it.

A page cites the item by its citation, as it cites an annotation by its id: in a view's `window`,
an inset's `annotation` or a reference's ([Elements](elements.html)). The recording's sidecar has to
hold the `[[decode]]` tables that decode it. The inset shows the item under its own label, decoded
with the sidecar's settings, whatever a reader has changed in a view.

To give an item a label of your own, add an alias to the sidecar's hand-written file: an annotation
whose `ref` is the citation ([Decoded items](annotations.html#decoded-items)). It takes the item's
span, channels and values. It joins the annotation lane and the stepper, and a page can cite it by
its id. Its note shows where it stands: solid while it is current, pale and dashed while the pass
hasn't reached it, and dashed in the attention ink where the decode holds no item at its anchor.

`tickwave annotations check --cite` checks a page's citations from the command line
([Checking what a sidecar decodes](converter.html#checking-what-a-sidecar-decodes)).

### How a view decodes

A view decodes in a worker beside the page, from the recording's decode record where it holds a
current one, and otherwise from the recording's start, decoding the window on screen ahead of that
pass. A line over the plot says where the record doesn't give an analysis, and
[how decoding works](../../DECODING.md#checkpoints-and-windows) says the rest.

## Editing annotations

On the Open page, Edit annotations opens the sidecar's hand-written file for editing: the file
beside the recording, or the one the recording carries in it. A recording without a sidecar starts
one. On a capture you have just converted, the notes go into the sidecar of the recording Save
writes ([Converting in a browser](converter.html#converting-in-a-browser)).

To add an annotation, drag along the time axis to select a span, or click to place cursor A, and
press New annotation. It covers the selection, or it is a point at cursor A. Give it a label, and
its id follows the label until you type one of your own. A page cites it by its id.

Choose an annotation from the list under the form, or click its label in the view, to change it.
The form's ⋯ menu deletes it, or takes the selection for its span. The arrows beside it move it up
or down the list. Order matters: the view steps through the kind of the first annotation. Channels
opens a list of the recording's channels, which you filter by typing: choose the ones the note is
on, or none for every channel. Measure has one choice for each digital channel's rate, period and
duration.

A program can write annotations of its own, into a generator's file beside the sidecar
([A generator's file](annotations.html#a-generators-file)). It writes the file again each time it
runs, so its annotations can be read here but not changed. Name it, in the form's ⋯ menu, adds a
hand-written annotation that refers to one, for a page to cite by a name of your own. It takes the
generated annotation's span and channels, and any field you leave empty. A decoded item takes a name
of your own the same way, in the sidecar's file ([Citing a decoded item](#citing-a-decoded-item)).

Paint offers the roles the sidecar declares. A paint must name one of them: declare a new role in
the sidecar's file first.

A change that would break one of the sidecar's checks is refused, and the form says why. The editor
changes only what you change: the file keeps its comments, its order and its layout.

On this site, Download the sidecar saves the file to your downloads. When
[`tickwave open`](converter.html#opening-a-recording) shows the recording, Save the sidecar writes
it back beside the recording instead. Either says it is done beside Edit annotations, as "Saved"
and the file's name, until the next change. For a recording you opened from this computer, the
menu beside Download the sidecar has Save with its sidecar, which saves one file holding the
recording and its sidecar. For a capture you converted here, both are in Save's menu.

## Keys

A key held with Alt, Ctrl or Cmd is left to the browser. Tab to the view, and it shows the plot's
keys for a few seconds.

| Where the focus is | Key | Does |
|---|---|---|
| The plot | ← → | move along the capture an eighth of the span shown; with Shift, half |
| The plot | ↑ ↓, + − | zoom in, zoom out |
| The plot | Home | show the whole capture, and every analog channel's whole range |
| The plot | Enter | place cursors A and B at the middle of the view; on a view with decoded tracks, select the item under cursor A |
| The plot | Shift+Enter | place cursor B at the middle of the view, or A where none is placed |
| The plot | Escape | clear the cursors and the selection |
| A row's lower edge | ↑ ↓ | make the row shorter or taller; with Shift, by bigger steps |
| A row's lower edge | Home, End | give the row its least or its greatest height |
| A row's lower edge | Enter | give the row its default height |
| An analog scale | ↑ ↓ | move the values; with Shift, by bigger steps |
| An analog scale | + − | zoom the values in or out |
| An analog scale | Enter | fit the values in view |
| An analog scale | Home | show the channel's whole range |
| A decoded track's name | Enter | open its decoder's dialog |
| A decoded track's grip | ↑ ↓ | move the track up or down among its siblings |
| The panel's tabs | ← → | go to the tab before or after |
| The List's rows | ↑ ↓, Enter | move along the rows; select the row's item |
| A ⋯ menu's button | Enter, ↓ ↑ | open the menu, at its first or its last item |
| An open menu | ↑ ↓, Home, End, Enter | move along it; take the item lit |
| A filtered list | typing, ↑ ↓, Enter | filter it; move along it; take the choice lit |
| A menu, a list or the panel | Escape | close the menu or the list, or give the focus back to the plot |
| The decoder dialog | Enter in a field | save |
| The decoder dialog | Escape | close an open dropdown, else the dialog, as Cancel does |

Tab reaches the panel's tabs after the plot, and the readout comes between them where the panel is
beside the plot. Tab reaches each decoded track's name after the rows' lower edges, then its grip,
then its ⋯.

## What a reading can be trusted to

- **A time** is never finer than the recording's tick, the time its source resolved. A readout
  shows no more digits than the tick carries.
- **An analog value** stored as the instrument's integer codes reads to the digit one code step
  carries. One stored as a 32-bit float has no step, and reads to four significant figures
  ([Analog channels](converter.html#analog-channels)).
- **Several edges in one pixel, zoomed far out,** read from the recording's overview, which keeps
  each stretch's edge count to within about 19 %, and its time high to the nearest fourteenth.
  There the label gives the range those allow, such as "1,024 to 1,217 edges" and "high 32.1 to
  39.3 %". A stretch with edges and almost no time high reads "high under 3.6 %": the edges show
  the channel did go high. Closer in, the view reads the edges themselves, and the figures are
  exact.
- **A clock measure** over a span, the running clock, is the mean of the periods with the pauses
  left out. Past 2,097,152 different periods it takes every period, the pauses with them, and the
  readout says so.
- **A pulse at a gap,** where the instrument lost edges, reads "at least" its width.
- **A merged recording's reading** keeps to the tick of the recording its channel came from, and a
  span between two recordings' channels to the coarser of their ticks. Instruments' clocks drift
  apart, so channels from two instruments line up only as well as the merge's alignment and
  stretch make them ([Merging recordings](converter.html#merging-recordings)).
- **A rate the converter inferred** for a Saleae export of version 0 can come out lower than the
  capture's. The recording then claims coarser timing than the capture had, never finer. The
  recording says whether its rate was inferred or given
  ([From a Saleae export](converter.html#from-a-saleae-export)).
- **A decoded item** from a window the decoder's pass hasn't reached is provisional: it says what
  it couldn't know, and draws pale and dashed until the pass makes it exact. A decoded item's or an
  annotation's measure keeps to the digits the recording supports.

## When a recording won't open or convert

Each case gives what you see, why, and what to do.

- **"… didn't send the recording. Its server may not let other sites read its files"** The
  recording is on another site, whose server doesn't let other sites read its files (CORS), or is
  out of reach. Ask the site to send `Access-Control-Allow-Origin`, or download the file and open
  it from this computer ([The Open page's address](#the-open-pages-address)).
- **"There's no file at …: the server answered 404."** Nothing is at that address. Check it.
- **"… doesn't end in .tickwave."** The address names another file, such as a sidecar. Give the
  recording's own address, with the sidecar's beside it.
- **Two steps: download it, then choose it.** The address is a GitHub attachment, which GitHub
  doesn't let other sites read ([Sharing a capture on GitHub](#sharing-a-capture-on-github)).
- **"… isn't a tickwave recording."** The file isn't a recording: convert the capture first.
- **"… is a tickwave recording cut off before its end, or still being written."** A crash, a power
  cut or a full disk stopped its writer before the index at its end.
  [`tickwave repair`](converter.html#repairing-a-recording) finishes it, and `tickwave info` names
  `repair` for it. A recording still being written opens once its writer has finished it.
- **"There's nothing here to open or convert."** The files are neither a recording nor a capture the
  page reads. Logic 2's own `.sal` files are one of these: export the capture from Logic 2 as binary
  raw data first ([Converting a capture](converter.html#converting-a-capture)).
- **"… couldn't be unzipped"** The zip holds two files of one name, a file that is encrypted, or one
  compressed some other way than stored or deflated. The page says which. Zip the files again, with
  no password and no two files of one name, as common zip tools write them.
- **"… holds nothing to open or convert"** The zip holds no recording and no capture.
- **"The sidecar has problems, so the recording shows without its annotations:"** and a list. Mend
  each problem the list names. [`tickwave annotations check`](converter.html#checking-a-sidecar)
  lists the same problems.
- **A row that says it is unavailable.** The recording holds a channel this viewer can't read, such
  as one a newer tool wrote in a way this version doesn't know. Its row keeps its place, and nothing
  of it is drawn. Annotations that name it are left out, and a note under the view says which. Open
  it in a newer tickwave.
- **A Saleae export with an unexpected sample rate.** Version 0 exports don't record their digital
  channels' rate, so the converter infers it from the edges, and with few edges it can come out
  low. Give the rate the capture ran at, under Sample rate on the Open page, or with `--rate`
  ([From a Saleae export](converter.html#from-a-saleae-export)).
- **A decoder's track with nothing in it.** Its dialog says why where the channels tell: two of its
  inputs on one channel, or an input's channel with no edges. Choose the right channels in its form.
- **"The decoders' change can't go into the sidecar: …"** On the Open page, beside Edit
  annotations. The view decodes as you changed it, but the sidecar's file can't take the tables. The
  rest of the line says why, as where the file writes its `decode` tables as an inline array. Edit
  the file's `[[decode]]` tables by hand ([Decoding](annotations.html#decoding)).

## Where next

- [Getting started](getting-started.md): a recording, decoded, read and cited, in one sitting.
- [A worked example](worked-example.md): a long capture's citations, checked from the command
  line and in the viewer.
- [The converter](converter.html): converting captures, and every command of `tickwave`.
- [Elements](elements.html): putting a view, an inset or a reference in your own page.
- [Sidecar](annotations.html): annotations, roles and decoders beside a recording.
