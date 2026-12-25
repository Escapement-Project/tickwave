# The viewer

The viewer shows a tickwave recording, with a row for each channel and every row on one time axis. A
digital channel is drawn from its edges and an analog channel from its samples. Decoders show what
the channels carried, such as SWD transfers, as tracks under them. You get the same view on [the
Open page](https://escapement-project.github.io/tickwave/open.html) and wherever a page cites a
recording, as [tickwave's main page](https://escapement-project.github.io/tickwave/index.html#page)
does. [Getting started](getting-started.md) takes you from a recording to a decoded item.

## Opening a recording

[The Open page](https://escapement-project.github.io/tickwave/open.html) takes a recording in four
ways:

![The Open page's two ways in: on the left, fields for the recording's address and its sidecar's, and the Open button; on the right, the Choose files button with a ▾ menu beside it](img/viewer/open-day.webp)

- **By its address.** Give the recording's address, and its sidecar's if it has one, then press
  Open. The page's own address then names both, so a link to it opens the same recording.
- **From this computer.** Press Choose files, or drop the files on the page: a `.tickwave`
  recording, with its sidecar's `.toml` and `.jsonl` files if it has them. They stay in your
  browser and nothing is uploaded, so a link can't share them.
- **A capture.** A Saleae export's folder, which you choose from the menu beside Choose files, or a
  sigrok `.sr`, a `.vcd` or a `.csv` file is converted first, and opens once it's converted. You
  can move and trim its channels there, as [Converting in a
  browser](converter.md#converting-in-a-browser) shows.
- **A zip.** A `.zip` of any of these opens just as the files would.

Once a recording is open it takes the whole window, under a bar with what you can do with it.
Channels share the height there is, and rows that don't fit scroll. On a phone the page scrolls
instead. Open… in the bar brings back the ways in above, and you can always drop files on the page.

Details in the bar gives the recording's title, its length and channels, the time one tick stands
for, its size, what it was converted from and its content id. Where a capture was trimmed before it
was saved, they say how far into it the recording starts. Share gives a link to what you see, where
the recording came from an address.

Add… takes another capture or recording from this computer, to merge with one you opened from it on
one time axis. You line them up with each other by hand
([Converting in a browser](converter.md#converting-in-a-browser)).

On a page that `tickwave open` serves, a program on your computer, such as a coding agent, can ask
what the view shows with `tickwave viewing` ([Reading what a viewer
shows](converter.md#reading-what-a-viewer-shows)). It can't change anything here. From the first time
one asks, an eye stays beside Edit annotations until you close the page, and Details says
when it was last read. A page on a website tells no program anything.

If a recording won't open, the page says why, and
[When a recording won't open or convert](#when-a-recording-wont-open-or-convert) goes through each
case.

### The Open page's address

The page's address names the recording as `?src=` and its sidecar as `?annotations=`. Add
`?annotation=` too, and it opens at that annotation, or at the decoded item a citation names
([Citing a decoded item](#citing-a-decoded-item)). `?window=` gives a span to show as two tick
counts, such as `?window=377113809+377124212`, and that's how a zoomed-in figure links to the span
it shows. `?persistence=` names one of the sidecar's persistence views to show in place of the
timeline ([Persistence views](#persistence-views)).

A recording on another site only opens if that site lets other sites read its files, so its server
has to answer with an `Access-Control-Allow-Origin` header (CORS).

### A zip

The folders inside a zip don't matter, but two files with the same name do: the page refuses
those, since either could be the one you meant. If the zip holds several recordings, the page lists
them for you to open one at a time, each with the sidecar named after it. The page reads files that
a zip stores as they are or deflated, which is how common zip tools write them.

### How a view starts

A recording's sidecar can store how a view of it starts: which channels it shows and in what order,
the span it opens at, and the trace's colour. Wherever the page says nothing else, the view starts
that way. A sidecar bundled into the recording goes wherever the recording goes, so a recording
downloaded from a page opens here just as the page showed it.

### Download

A view on a page may offer Download beside Open, which saves the recording as the page serves it,
with its bundled sidecar. If the page names a sidecar of its own, Download opens a list instead:
the recording, then the sidecar's files, with the hand-written file first and then each file it
includes. Each link saves one file under its own name.

## Sharing a capture on GitHub

A capture attached to a GitHub issue or discussion opens in any browser, a phone's included, with
nothing to install.

1. Zip the recording, with its sidecar's files if it has them. You can put a capture to convert in
   the zip instead: a Saleae export's folder, or a `.sr`, `.vcd` or `.csv` file.
2. Attach the zip to the issue or discussion.
3. Give the attachment's address to [the Open
   page](https://escapement-project.github.io/tickwave/open.html) as a recording's address. The page
   then shows two steps: download the zip, then choose it.
4. Post the page's address beside the attachment. That's the Open page with `?src=` and the
   attachment's address, such as
   `open.html?src=https://github.com/user-attachments/files/123/capture.zip`.

A reader who follows the link sees the same two steps:

![The Open page on a GitHub attachment's address: "Open capture.zip", why it opens in two steps, then 1. Download it from GitHub and 2. Choose the file you downloaded](img/viewer/github-day.webp)

They download the zip and choose it on the page, or on a phone, from its downloads. If the browser
unzips the download itself, they choose the `.tickwave` file inside.

### Why it takes two steps

GitHub takes attachments of up to 25 MB, in a list of formats that leaves out `.tickwave`, so a
recording has to go in a zip. And GitHub doesn't let other sites read its attachments, so the Open
page can't fetch one, and the reader downloads it instead. The page only does this for GitHub's own
attachment addresses. An attachment in a private repository needs a GitHub sign-in to download, so
share captures in a public one.

## Moving and zooming

- **Zoom.** On the Open page, turn the wheel over the plot to zoom about the pointer. Over a
  digital channel's name it scrolls the page. Pinch on a trackpad or a touch screen to zoom too. In an
  article, hold Ctrl (Cmd on a Mac) and turn the wheel, or click in the plot first, and the plain
  wheel zooms until the pointer leaves it. Before that, it scrolls the page.
- **Move.** Drag, swipe sideways, or hold Shift and turn the wheel to move along the capture.
- **Keys.** With the view focused, the left and right arrows move it by an eighth of the span shown,
  or by half with Shift. The up and down arrows, or plus and minus, zoom in and out. Home shows the
  whole capture, and every analog channel's whole range.
- **The menu.** The ⋯ menu beside the Panel button does these too, with Fit the whole capture, Zoom
  in and Zoom out, each with its key beside it.

A recording can open with some of its channels hidden. The ⋯ menu then has Show 2 hidden channels,
with however many there are, which puts them under the others, and Hide them again. The next time,
it opens with them hidden as before.

Tab to the view and it shows its keys for a few seconds. [Keys](#keys) lists every key the view
takes.

### How the view moves

A zoom step eases into place over about 150 ms. An arrow key's move glides into place the same way,
and a key held down keeps it gliding. If the system is set to reduce motion, each step jumps there
instead, and so it does where the view takes longer to draw than a frame at 60 Hz. A drag, a swipe
and the wheel move the view at once.

A key held with Alt, Ctrl or Cmd is left to the browser, so Alt with an arrow still goes back or
forward.

The toolbar, with the Panel button, its ⋯ menu and the stepper, stays at the top of the window,
under the page's header, as long as any of the plot is on screen. Where the header scrolls away with
the page, as it does on a phone, the toolbar stays in its place in the page.

## Reading a channel

Point at a row to read it there. Here the pointer is on a pulse of SWCLK:

![12 µs of identify-swd.tickwave with the pointer on a high pulse of SWCLK: two spans mark the pulse's width and its period, and the label under the rows reads "high 500 ns, period 1.000 µs, duty 50.0 %, 1.000 MHz, 1/width 2.000 MHz"](img/viewer/pulse-day.webp)

- **A digital channel** marks the pulse under the pointer with two spans: its width, between its
  edges, and its period, to the next edge the same way. A label gives the pulse's duty, its
  frequency and 1/width, which is the width as a rate, so one UART bit's 1/width is the baud rate.
  Once the row is tall enough, the width and the period sit on their spans; until then the label
  gives them too.
- **An analog channel** gives the sample's value, or, where one pixel covers several samples, the
  smallest and the largest value. If those two read the same to the channel's digits, it gives the
  one value. The point read is marked on the trace, with a dot on the sample or a bar from the
  smallest value to the largest.
- **Several edges in one pixel** read as how many there are in the time the pixel covers, and how
  much of that time the channel was high, and the label asks you to zoom in. Zoomed far out, these
  are estimates, so the label gives their range
  ([What a reading can be trusted to](#what-a-reading-can-be-trusted-to)).
- **A long pulse** can end far past what the view has read, as on a quiet line seen close up. The
  label then says it's measuring. Keep the pointer within the pulse and it carries on, and once the
  pulse is measured, it reads at once anywhere along it. If the measurement fails, the label gives
  the level alone. Move off the pulse and back to try again.

![session50-cut.tickwave zoomed in to 4 µs of its analog SWCLK and SWDIO: the pointer on one of SWCLK's edges, a bar on the trace there from the smallest value under the pointer to the largest, and the label giving both, from millivolts below zero to over 4 V](img/viewer/analog-day.webp)

Where the instrument lost data, the row is shaded and the trace breaks. That's where a digital
channel's level wasn't known, and where an analog channel lost samples: between two runs of
samples, before its first or after its last. Where the instrument only paused, the trace breaks,
nothing is shaded, and there's no value to read. Over lost samples the label says "unmeasured", and
where a digital channel's edges were lost it says "edges lost". A pulse that runs into such a gap
reads "at least" its width, and the label adds "edges lost before" or "edges lost after".

### Where the label sits

The label sits next to the row you point at, on the side towards the middle of the rows. A
measured pulse's label is centred under the pulse. Any other label sits beside the pointer, to its
left where there's room, so the row next to it stays in view where you point. It never covers the
row you point at, though it can cover the one next to it. The row you point at is shaded, and its
name is drawn darker.

A row at least three times as tall as the longest label it can show isn't shaded. That label has
six lines for a digital channel and a single line for an analog one. In such a row the label sits
inside, beside the pointer, clear of the trace and the pulse's marks. If the trace leaves no room
inside the row on either side of the pointer, the label sits next to the row, as it does for a
short one.

When there's no room for its lines, the label goes on one line over the time axis, clear of the
other rows. With the axis off screen, it goes next to the row. It always stays on the part of the
view you can see. It hides when the page scrolls, or a box the view sits in, until you move the
pointer again.

## Where edges crowd

Zoomed out, a digital channel's edges come closer together than a pixel, so the row shades the band
between its two levels instead of drawing each edge. The darker the shade, the faster the channel
switches. An edge, a short pulse or a short burst that stands apart stays a line across the band,
so a flag raised once in an hour shows at every zoom.

### How the shade is set

The shade gives the rate in edges a second, on a scale that's the same at every zoom and in every
recording. It's faint at one edge a second or fewer, 60 % of the line's ink at 100 million and
above, and darker by the same step for every tenfold rise in between. So two captures of the same
activity look alike side by side. Even the busiest band stays lighter than the line, so a crowded
stretch reads as a fill.

Each level's line shades with the band, by the share of the time the channel spent at that level
over the few pixels around it. The level it spent most time at takes the band's shade, and the
other takes a part of it, in proportion. So an even clock's two lines both take the band's shade,
and a line high three quarters of the time has its high line at the band's shade and its low line
at a third of it. Wherever the stretch holds an edge, the fainter line shows at least a fifth of
the band's shade, so a rare excursion stays visible. Outside a busy stretch a held level's line is
solid, so it steps from solid to the band's shade where a stretch begins. A short pause between
two busy stretches keeps its gap, and its line takes the band's shade.

An edge that stands apart is a line across the band, and so is a short pulse or burst that stands
apart. Its edges, too close together to show apart and spanning too little to fill a stretch, draw
as one line at their middle, whatever pixel they fall in. So a flag raised for a few microseconds
in an hour reads as a solid line at every zoom, and so does each of several flags raised close
together. Where other edges come near each other without crowding into one pixel, each line fades
towards the shade a stretch of them would take, so neighbouring edges and a crowded stretch read
alike.

Zoomed in on a burst far busier than the rest of a long capture, the row goes on shading it until
the view is narrow enough to hold its edges.

## Row heights

Drag a row's lower edge in the names column to make the row taller or shorter. With that edge
focused, the up and down arrows do it too, with Shift for bigger steps. Home and End give the row
its least and greatest height, and Enter or a double click gives it its default.

## An analog channel's scale

An analog row's scale, the values at its left, zooms and moves on its own.

- **Zoom.** Turn the wheel over the scale on the Open page, or hold Ctrl (Cmd on a Mac) as you do in
  an article, to zoom its values about the pointer. Or pinch it with two fingers on a touch screen.
- **Move.** Drag the scale up or down. Once the values are zoomed in, a drag over the row's traces
  with a mouse or a pen moves them up and down as well as along the capture. On a touch screen, a
  finger moving up or down there scrolls the page, so move the values with a finger on the scale.
- **Fit.** A double click fits the scale to the values in view.
- **Keys.** With the scale focused, the up and down arrows move it, with Shift for bigger steps,
  and plus and minus zoom it. Enter fits it to the values in view, and Home shows its whole range.

A page can keep its values fitted instead. Then each scale fits the values in view and follows them
as you move along the capture, and none of the above moves it. A drag over the traces moves along
the capture only, and Fit shows the whole capture with the values still fitted.

### How the scale starts

A scale zooms in no further than four steps of the instrument's resolution.

Its marks never carry a digit the channel doesn't. At the channel's whole range, they sit at its
two ends: its least and greatest values, rounded out to a step no finer than one code step. So a
channel that holds 100 mV all through, at a 1 mV step, reads 100 mV to 101 mV. Zoomed in or fitted,
the marks sit at round values inside the range, on a step no finer than a code step either. Where
only one such value falls inside the range, the scale marks it once, and where none does, it has no
marks.

The view waits for every analog channel's overall range before it draws, so the scales, and the
channel names beside them, are in place from the first frame. A recording gives the range with the
first data the view loads. But in a merge preview at the fastest recording's rate, a channel whose
ticks don't fall on whole ticks of that rate has no range at first. Its row shows the channel's
name alone until the view has shown all of the channel, and then its scale.

## Channels in one row

A recording's sidecar can draw several analog channels in one row, as a scope overlays its traces
([Overlays](../../ANNOTATIONS.md#overlays) in the sidecar's doc). Here three supply rails share a
row and one scale, and a load's current and power share another, each on a scale of its own:

![overlaid.tickwave on the Open page with its sidecar: the Rails row, its key V5 solid and V3 and V1 dashed, on one scale from 1 V to 6 V; the I / P row, its key I and P, and each trace's own marks stacked beside its line, 150 mA and 400 mW over 0 mW and 0 mA; EN in a row of its own; and the pointer on the rails while the load is on, the label reading V5, V3 and V1, each on a line of its own after its key](img/viewer/overlaid-day.webp)

- **The key.** The names column gives the row's name, then its key: a short stretch of each
  trace's line, and its channel's name. The first trace draws solid in the trace's colour, and each
  one after it in the second ink, dashed in a pattern of its place in the list, unless the sidecar
  or the page gives it a colour or a dash of its own. A trace draws over the ones before it.
- **The scale.** Traces on one scale share one set of marks. Traces on scales of their own each
  mark the two ends of their range, stacked in the names column beside the trace's line.
- **Reading it.** Point at the row and the label reads every trace there, each on a line of its own
  after its key, and marks the point read on each trace.
- **Moving the values.** A scale the traces share zooms and moves as one channel's does. Scales of
  their own move together: one gesture moves each trace by the same share of its own range. A double
  click fits each trace to the values in view, and Home shows each one's whole range. On a page
  that keeps its values fitted, each trace fits its own.
- **Which channels.** The row stands where the first of its channels the view shows would stand. A
  channel the view doesn't show is left out of it, and an overlay with one channel left draws it in
  a row of its own. The row keeps its height and its range when the page shows another set of its
  channels, and it's never shorter than its names column needs.

The readout under the view gives each channel of the row as its own, as it does any channel.

## Cursors and spans

- **Cursors.** A click places cursor A, and the next click cursor B. A tap does the same, and after
  the first, the readout under the view says so. A cursor snaps to an edge within a few pixels on
  the row you clicked. A click on the annotation lane at the top, between its notes, places one
  too. With the view focused, Enter places them at the middle of the view, and Shift+Enter places
  cursor B there, or A if none is placed. On a view with decoded tracks, Enter selects a decoded
  item instead ([Selecting an item](#selecting-an-item)).
- **Moving a cursor.** Drag it by its line, or by its flag on the time axis. It snaps to the edges
  of the row the pointer is on, or of any row when you hold it by the flag. Escape puts it back. On
  a touch screen, drag the flag.
- **From edge to edge.** With the view focused, full stop takes cursor A to the next edge, and comma
  to the one before. `>` and `<` do the same for cursor B, which starts from A if it isn't placed.
  They follow the channel you last placed or dragged a cursor on, or the first digital one, and the
  plot names it. To follow another one by keyboard, press Tab until you reach that row's lower edge,
  then press them there. The view moves along when the next edge is off screen, however far away it
  is.
- **Going to a time.** Click a cursor's time in the readout and type another, such as `12.4 ms`, then
  press Enter. The cursor goes there and the view follows. A number alone is in the unit the time
  had.
- **A span.** Drag along the time axis, beside a cursor's flag, to select a span, or hold Shift and
  drag anywhere on the plot. Each end goes to an edge near it, of the row it's on or, along the axis,
  of any, or to a cursor. The plot tells you how to select as the pointer comes onto the axis, until
  you've done it once.
- **Clear.** Clear, at the end of the readout's first line, removes the cursors and the selection,
  and so does Escape.

[![The pointer coming onto the time axis, the plot saying "Drag along the time axis, or Shift-drag on the plot, to select a span", and a drag along the axis selecting 30 µs. The readout under the view gives the selection and its length, SWCLK's 60 edges and SWDIO's 14, then SWCLK's periods: count 29, min, median and max, and its clock, 999.97 kHz, the mean of 29 periods](img/viewer/span-day.webp)](img/viewer/span-day.mp4)

The readout under the view gives both cursors' times and the interval between them. It gives each
analog channel's value at each cursor, with "no unit" where the recording gives it none. A channel
in amps also gets the charge between them, and one in watts the energy. Where samples were lost or
the instrument paused, it gives a dash. It gives each digital channel's pulse at cursor A. With both
cursors placed, it gives each digital channel's periods between them, the way a selection gives them
for one channel. A period that ends on the later cursor counts, so two cursors on rising edges ten
periods apart give ten.

For a span, the readout gives its length and counts each channel's edges in it, without one right at
its end. For one channel it measures the clock: how many periods there are, their least, median and
greatest, and the running clock, which is the clock's rate and period with the pauses left out. Each
analog channel gets its least, mean and greatest value in the span, and its integral over time: the
charge of a current, the energy of a power. Lost time counts in none of them. A channel converted
from Logic 2 takes every sample of the span, so past 4,000,000 of them the readout asks you to
select fewer.

The panel's List can list a decoder's items in the selection, or between cursors A and B
([The panel](#the-panel)).

### From one channel's edge to another's

To see how long a chip takes to answer, or how long a data line is steady before each clock edge, put
cursor A on one edge and B on the other. Then press "Every pair like this" in the readout. The viewer
finds every such pair in the recording. It gives how many there are, and the shortest, the median and
the longest time from one edge to the other.

A pair is an edge of the first kind and the next one of the second, with no other edge of either kind
between them. A request nobody answers before the next request is left out, and so is a second answer
to the same request. The line that starts "Left out" counts both. It counts apart the edges whose
partner may be lost in a gap, or lie outside what was read.

- **Which edges count.** The earlier cursor gives the first kind of edge and the later one the second.
  Each has a dropdown: rise, fall, or edge for either. A data line can change either way before a
  clock edge, so choose edge for it. Where counting both ways would find more pairs, a line says how
  many and the shortest, such as "With each edge of MOSI: count 10,034, min 61 ns".
- **A limit.** Type a time beside Limit, such as `10 us`, and the readout counts the pairs under it and
  over it. A number alone is in the unit shown.
- **Seeing one.** Press an underlined figure, and the cursors go to that pair and the view with them.
  "5 over" starts with the longest and "3 under" with the shortest, and the stepper in the toolbar
  goes through the rest, up to 1,000 of them. The edges left out work the same way.
- **Part of the recording.** While a span is selected, only the pairs in it count.

Press the button again to close the answer. On a merge you haven't saved, save it first.

### What the readout keeps

The readout keeps the room it has taken, so once a selection has shown its lines, a new one, Clear
or a cursor moves nothing on the page.

A span with more than 2,097,152 different periods, far more than a clock has, gets no median, and
its running clock is the mean of every period, pauses included. The readout says so.

A span can hold a gap, where the instrument lost edges. The readout then says so beside the
channel's edge count and its periods, such as "1 gap in span", since neither counts the edges it
lost. No period runs across a gap.

### Saving a picture

To show somebody the plot, for example in a forum post, choose Save a picture from the ⋯ menu beside
Panel. You get a PNG of the plot as it stands: every row and decoded track, the notes, your cursors
and the selection, on the page's own background. What the pointer adds is left out, and so are the
grips of a capture that isn't saved yet. For an SVG, or a
picture at another width, use [`tickwave render`](render.md).

## Annotations

A recording can come with annotations from its sidecar: named spans and points, shown above the
channels.

![identify-swd.tickwave with its sidecar, zoomed in on the probe attaching: the annotations' labels and spans above SWCLK and SWDIO, from "Attaching: line reset, select, line reset, then the first read" down to "request 0xA5" and "data", and on the toolbar the key, "probe drives" and "target drives", and the stepper on wait, "of 16"](img/viewer/annotations-day.webp)

- **Read one.** Point at an annotation for its time, its label and its text.
- **Show one.** Click its label to show its span. Where it has a text, the panel opens on it, under
  Selected, and follows as you step through the others.
- **Step through them.** The stepper at the toolbar's end steps through one kind of annotation,
  such as every WAIT a target answered. › goes to the next and ‹ to the one before, and its
  dropdown chooses the kind.
- **Read who drives a line.** An annotation can paint its channels in a role, such as who drives a
  line: the probe, the target, or neither. Over the annotation's span, the line takes the role's
  colour, weight and dash, and a key on the toolbar lists every role, drawn as its lines are.

### How the stepper steps

The stepper starts at the kind of the annotation the view opened at, or else the kind of the
sidecar's first one. From the whole recording, › goes to the first and ‹ to the last. Zoomed in, ›
goes to the first that starts in view or after it, and ‹ to the last that starts in view or before
it. If you've selected a decoded item that one of them names, such as a session, the steps go on
from it. If you've selected one that none names, the stepper steps through decoded items instead
([Stepping through items](#stepping-through-items)).

The sidecar declares its roles, each with a label and a look of its own, which a page can restyle.

## Decoding

A view decodes the protocols on a recording's channels, such as SWD, JTAG, cJTAG, UART, I2C and SPI, and
draws what they carried as tracks under the channels. Each decoder the view runs is an analysis. One
that reads the wire, such as SWD, reads channels, and one stacked on another, such as ADIv5 on SWD,
reads what that one decodes. If the recording's sidecar has `[[decode]]` tables
([Decoding](../../ANNOTATIONS.md#decoding) in the sidecar's doc), the view decodes as they say from
the start. Otherwise it decodes nothing until you add a decoder, and nothing of decoding loads
before then. Selected, in the panel, then tells you to add one with Add decoder… in the ⋯ menu
beside Panel. If you have a serial line to read, [Reading a UART](#reading-a-uart) takes you through
it, [Reading an I2C bus](#reading-an-i2c-bus) and [Reading an SPI bus](#reading-an-spi-bus) do the
same for a bus, and [Reading an SMBus](#reading-an-smbus) for the messages on one.

### Adding a decoder

1. Press ⋯ beside Panel and choose Add decoder… from its menu. A dialog opens on a list of what you
   can add: a decoder that reads the recording's channels, a decoder that reads an analysis already
   in the view, and a preset, which adds several decoders at once. The list says beside each preset
   what it is: "a stack", such as SWD, ADIv5, MEM-AP, or "2 decoders", for a UART's two directions.
2. Type part of a name. The list narrows as you type, and marks the letters that matched. With
   nothing typed, the ones you picked before on the page come first. Choose one with a click, or
   with the arrow keys and Enter.
3. The form has a dropdown for each input, listing the recording's channels, each with how many
   edges it has. Each input starts on the channel the view shows under its name, or under a longer
   name that ends in it, such as `top.SDA` for SDA. A decoder's clock with no such channel starts on
   the channel with clearly the most edges, at least twice any other's. If one input then still needs
   a channel and only one channel is left, it starts there. Each setting is named in words, with its
   default and what it does beside it, and hovering over a setting's name shows the key a recipe
   gives it. A preset's form has a section for each decoder.
4. Press Save, or Enter in a field. Save waits until every input that needs a channel has one. If a
   bus comes with several numbers of data lines, a dropdown chooses how many, and a line under their
   channels says which still needs one.

The new track goes right under the one it reads. Its analysis takes an id, such as `swd`, which its
items' citations begin with. If the view already has an analysis with that id, or the sidecar has a
[generator](../../ANNOTATIONS.md#a-generators-file) of that name, it takes `swd-2`, or the next
number that's free. A decoder the view already runs on the same inputs is refused, and the form says
so. If some of a preset's analyses are in the view already, it adds the rest, and in a stack those
read the ones already there. Under the list, the dialog names the sidecar's aliases of items that no
analysis in the view decodes, and where each stands.

A decoder somebody else built comes in a [WASM
module](../../DECODING.md#decoders-from-wasm-modules). Press Load a module… under the list and choose
its `.wasm` file. Its decoders then lead the list, each under a name that says whose it is, such as
`example/one-wire`. The page keeps them for every recording it shows, until you close or reload it.
If a module can't be loaded, the dialog says why. A recording whose sidecar names a decoder you don't
have decodes with the rest, and a line under the plot says which it lacks. Load the module that has
it, and that decodes too.

If a decoder finds nothing, its dialog says why, where the channels tell: two of its inputs are on
one channel, or an input's channel has no edges in the recording.

### Reading the tracks

A track has its decoder's name and its rows' names in the names column. Each row holds one or more
kinds of item, and a track that reads the wire has a last row, bits, which holds its items' parts. A
row whose items can overlap lays them out in lanes, with a bracket down its lanes beside the plot.
An item keeps its lane while it stays in view, and one coming into view takes the first lane free.

Even a track with few items can show counts if it would need to read too much of the recording.
Zoom in to see the items.

Zoomed out, a row shades each column where its items start, as a crowded channel shades its edges:
the faster they start, the darker. A mark along the row's top shows where any of them is marked
(below). Point at a shaded column and its tip says a click zooms in, so click or tap it, and the
view zooms in until the track draws those items as boxes. A row of summaries, such as SWD's
sessions and groups, keeps its boxes at every zoom, wherever few enough of them meet the view to
stand apart.

Zoomed in, each item is a box with the fullest label that fits. The bits row shows each part in the
colour of the role that drives it, with its value, or with its bits once each of them has room. A
channel that drivers take turns on, such as SWD's SWDIO, is drawn in the look of whoever drives
each part. The key on the toolbar names the roles the sidecar declares:

![The SWD track under SWCLK and SWDIO, zoomed in on the debug port's first read. The transfers row holds "Read DP 0x00: OK, 0x6BA02477", the parts row Request, OK and "Data and parity", and the bits row the request as 0xA5, then the data's bits. SWDIO is drawn thin where the probe drives it and heavier where the target does, as the key on the toolbar shows](img/viewer/tracks-day.webp)

A track outlines an item in the attention ink where decoding cut it short, or where it holds a
value the decoder couldn't know. Input that isn't decoded yet is hatched, and input the instrument
lost is shaded, as it is on the channels.

A track is also shaded from where its decoder stopped. Nothing more is decoded there. Point at the
shading to see when it stopped and why. The line above the plot says so too, and so does the
decoder's dialog. A decoder stops where the recording starts if it can't read the line with the
settings you gave, as a UART can't at a baud rate too fast for the recording's ticks. The decoders
that come with tickwave shouldn't stop for any other reason, so if one does,
[report it](https://github.com/Escapement-Project/tickwave/issues) with the recording.

### Selecting an item

Point at a box to see its label and its time. Click or tap it to select its item: the box is
outlined in ink, and the panel opens on the tab it was on. If the panel lies under the foot of the
screen, as it can on a phone, the plot says the item's details are below. Double-click the box, or
choose Zoom to it from the ⋯ menu in the panel, to zoom in until the item fills most of the view
and its label shows.

With the view focused, Enter selects the item under cursor A, the highest track's first, and opens
the panel. If A isn't placed, Enter places it at the middle of the view first. Where a track counts
its items there, Enter zooms in on them first, as a click on the column does.

### The panel

The panel holds the decode's results on three tabs: Selected, List and Text. The Panel button opens
it at any time and puts it away again, keeping the selection. It opens under the plot, or beside it
in a view at least 1200 px wide. Beside it, the plot keeps its scale, and its right end comes in.
Each tab's own actions are in its ⋯ menu.

Selected shows the selected item, or the annotation you last showed. An annotation has its label,
its time, its text and its id. An item is there in full: its heading, its time and length, its
status and its citation. Then come its fields, and its parts, each of which opens to its bits. After
those come the values it couldn't know and why, its links to other items, each named by its
analysis, kind and label, and the items that read it, such as ADIv5's register access for an SWD
transfer. A link selects its item. For an item its track marks, Selected says why, in the ink the
track marks it with. Its ⋯ menu has Copy the citation, Copy as text, which copies the whole tab, and
Zoom to it.

List shows an analysis's items as rows in time order: each item's start, its kind and its label,
with ! where its track marks it. Where the view runs more than one analysis, the first dropdown
chooses the analysis. The next chooses what it lists:

- the window: the items on screen, those the view's edges cut included;
- the selection, or the span from cursor A to cursor B, while one is placed;
- the selected session, or another item of a summary kind, while one is selected.

![The panel's List tab on a view decoding SWD and ADIv5: the dropdowns SWD and "the window", the button "Kinds: all 12", the empty Find box, and the first transfer's rows, each with its start, kind and label, from "377.094557 ms transfer Read DP 0x00: OK, 0x6BA02477" on](img/viewer/list-day.webp)

For a span, the decoder decodes that span for the List alone, exactly, wherever the view is, and
the List says how far it has got. It decodes at most 150,000 items, counting those of every
analysis in the chain, and for a span that holds more it says about how many. Going back to the
window, choosing another span or putting the panel away stops the span's decode. Zoomed out, where
the tracks count their items rather than keep them, the List of the window tells you to zoom in.

Kinds opens a list of the analysis's kinds, each ticked while the List shows it, and you can type to
filter it. Its first entry, marked only, shows only the items their tracks mark. The button says how
many kinds show, as "Kinds: 3 of 12". A protocol's own errors, such as SWD's WAIT, are kinds of
their own.

To find something in the capture, type what its items say in the Find box. The List then shows each
place that says so, wherever the view is, and the line over the rows counts them as the decoder reads
on. You can type the start of a word, or a value: `0x1A 0x20` finds a 0x1A with a 0x20 right after it
on the same row of the track, and `"login"`, in quotes, finds the five bytes that spell it. A label
copied from the List, such as `Write 0x1A, 3 bytes`, finds the rows that say just that. If the List
shows a span, it looks in that span alone, and Kinds narrows what it found. It stops at the first
10,000. Escape empties the box, and the List goes back to what it showed.

Click a row, or move to it with the arrow keys and press Enter, to select its item, and if the view
doesn't show the item whole, it moves to it. Zoomed out, where the tracks only count their items, it
zooms in to the item as well. The List's ⋯ menu has Copy the rows, and Download as
`swd.tsv`, named after the analysis. Both give the rows the List shows as text: a line naming each
column, then a row a line, tab-separated, with the item's start in milliseconds as a plain number,
its kind, its label, and ! where its track marks it.

Text shows the bytes of an analysis that gives text, joined into lines. MEM-AP gives each read's
bytes in memory order, so a string or a log read from the target reads as it is. A UART gives the
bytes its line carried, so a console reads as text, an I2C bus gives its data bytes, written and read alike, and an SPI bus gives MOSI's, MISO's and
those that came on several lines, each apart. If the view has several such analyses, a
dropdown chooses one. A line ends at a newline, shown as `\n`, and one longer than the panel goes on
in the rows under it. Any other byte that doesn't print shows as an escape, such as `\t` for a tab
or `\x1b`, and one the decoder couldn't know as ·. Text you shouldn't trust, such as a byte with
wrong parity, is underlined, and its row ends in !. The tab holds the text around the stretch on
screen. Zoomed out, where the track only counts its items, the decoder decodes that stretch for the
Text once the view stands still, and the tab says how far it has got. It decodes at most 150,000
items, as for the List, and says to zoom in where there are more. Text's ⋯ menu copies the text,
each line with its start's time, its text, and ! where any of it is underlined, tab-separated, or
downloads the same as `mem.txt`, named after the analysis.

### Stepping through items

While an item is selected, the stepper at the toolbar's end shows its kind, last among the kinds. ›
selects the next item of that kind and ‹ the one before. If the window holds no other, they look
past it: the view jumps to the nearest stretch where items of that kind start, and selects the one
it finds there. If the decode's counts say there's none that way, the step is disabled, and if a
step finds none, the plot says so and the view goes back. Drag, zoom or press Escape on the plot
while it looks, and the view stays where you have it. The stepper counts annotations but not decoded
items, so for a decoded kind it shows a dash in place of the count.

### Changing a decoder's settings

A track's name opens its analysis's dialog, on its form. The form says which decoder it is and what
it reads, what the analysis takes from the recording's decode record, and what it has decoded. Then
come its inputs and its settings. Where a setting differs from the recording's `[[decode]]` tables,
their value shows beside it.

![The SWD track's dialog: "swd decoder, version 1", "From the pass, as the recording has no decode record.", the items decoded, the inputs SWCLK and SWDIO each on its channel with its edges, and two settings, Turnaround cycles and Overrun detection, each with its default and what it does, over Reset, Cancel and Save](img/viewer/dialog-day.webp)

Change what you need and press Save, which makes the changes as one. With nothing changed, Save
closes the dialog and decodes nothing again. A value the decoder doesn't take is refused: the
setting is marked with what it takes, and the dialog stays open. Reset puts every setting back at
its default, and Cancel or Escape closes the dialog unchanged.

Every decoder that reads the wire has the setting "Ignore pulses under", but for I2C, which has
[one of its own](#short-pulses-and-the-settings). Where a capture has glitches, set it longer than
they last and shorter than half a clock period or a bit: "50 ns" drops glitches of one sample from a
capture at 32 MHz. The trace still shows them. A frequency beside an item is still taken from every
edge of the trace.

A change decodes the analysis's chain again from the start. The window on screen decodes at once,
ahead of that pass, and draws pale and dashed until the pass reaches it. Some settings only change
who the decoder says drives a line, such as cJTAG's Least TDO element. Where the recording has a
decode record, a change to those alone keeps the record's checkpoints, the places a view decodes
any stretch from, so the window draws its final items at once. The selection stays, and it's read
again once the change has decoded over it.

The ⋯ beside Panel has Use the recording's settings, which puts the decoders back as the
recording's sidecar has them, in its order. It then reads Use my settings, which puts yours back,
and any other change lets yours go. An analysis set back to what the decode record holds takes the
record again, with no pass. A recording without `[[decode]]` tables has no settings of its own, so
the menu offers the entry disabled, and the form marks a setting changed from its default as one
that differs.

Changes stay until the page reloads. On the Open page, a change goes into the sidecar's
`[[decode]]` tables too, in the tracks' order, so saving the sidecar keeps it.

### Moving and removing a track

Point at a track's name, or tab to it, and a grip (⠿) and a ⋯ show after it. Drag the grip up or
down to move the track among its siblings: the tracks reading the same analysis, or the wire
analyses among themselves. While you drag, the track shows faded where it will land, and the
tracks around it slide aside. Let go and it lands there. Press Escape before you let go and it goes
back. If the system is set to reduce motion, the tracks move without sliding. With the grip
focused, the up and down arrows move it too. A track with no siblings has nothing to move among, so
its grip is dimmed. The ⋯ menu has Move up, Move down, and Remove, which removes the track with
every analysis that reads it. A track moves with every track stacked on it, and a move decodes
nothing again. On a touch screen, tap a name once to show its grip and ⋯, and again to open its
dialog.

### Citing a decoded item

Each decoded item has a citation, `<analysis>/<kind>/<anchor>`, such as `swd/transfer/377095057`.
The anchor is the tick of the clock edge the decoder read the item's first bit on. A UART has no
clock, so its byte's anchor is the edge its start bit begins at. An item with no bits of its own is
anchored at the edge it starts at, as an I2C transfer is at its START. Decode the recording again
and the same item gets the same citation. Selected shows an item's citation, and Copy the citation,
in its ⋯ menu, copies it.

A page cites the item by its citation, as it cites an annotation by its id: in a view's `window`,
an inset's `annotation` or a reference's ([Elements](../../web/README.md#the-elements)). For that,
the recording's sidecar has to hold the `[[decode]]` tables that decode it. The inset shows the item
under its own label, decoded with the sidecar's settings, whatever a reader has changed in a view.

To give an item a label of your own, add an alias to the sidecar's hand-written file: an annotation
whose `ref` is the citation ([Decoded items](../../ANNOTATIONS.md#decoded-items)). The alias takes
the item's span, channels and values. It joins the annotation lane and the stepper, and a page can
cite it by its id. Its note shows where it stands: solid while it's current, pale and dashed while
the pass hasn't reached it, and dashed in the attention ink where the decode holds no item at its
anchor.

`tickwave annotations check --cite` checks a page's citations from the command line
([Checking what a sidecar decodes](converter.md#checking-what-a-sidecar-decodes)).

### Reading a UART

A UART's line has no clock beside it, so you tell the decoder how fast the line runs, or have it
measure that from the bytes. One UART decoder reads one line. For both directions you add two, each
with its own track and settings.

1. Choose Add decoder… and type `uart`. "UART, both directions" adds the two, and starts them on the
   channels named TX and RX. If yours have other names, choose them in the form. "UART" adds one for
   a line on its own, and you choose its channel.
2. Type the line's Baud rate, which starts at 115,200, or tick Measure the baud rate if you don't
   know it. The format starts at 8 data bits, no parity and 1 stop bit, so change whatever your line
   does differently. If the line idles low, as it does at an RS-232 connector, tick Inverted line.
3. Press Save.

Here TX is partway through a line of text, and RX answers "ok?", then "go on":

![Two UART tracks under TX and RX, each with its rows rate, bytes, errors and bits, and "115,200 baud, given" in both rate rows. TX's bytes spell "and a tab", from 0x61 'a' to 0x62 'b'. RX's are 0x6F 'o', 0x6B 'k' and 0x3F '?', then an idle, then "go on". Under the "?", whose stop bit is low, the errors row says Framing](img/viewer/uart-day.webp)

- **rate** says what the bytes are read at. Its box covers the first 32 bytes, breaks and glitches,
  so look for it where the line starts talking, and again after each gap. If the line runs a little
  off the rate you typed, the box gives the line's own rate too: "112,500 baud, given; line runs at
  115,200". If you're more than a few percent off, the bytes don't read, and you get framing errors,
  breaks and glitches in place of text.
- **bytes** gives each byte in hex, with its character if it's ASCII. Where there isn't room for
  both, it gives the character.
- **errors** says "Framing error" for a byte whose stop bit is low, and "Parity wrong" for one whose
  parity bit doesn't fit its data. A break is the line held low through a whole byte, its stop bit
  too, and its box says how long it lasted. A glitch is a low of under half a bit, too short to
  start a byte.
- **bits** takes each byte apart: its start bit, data, parity and stop bits.

A break can start inside a byte. You then get both: the byte, its stop bit wrong, and the break from
where the line went low. The break stands for the byte's framing error, so that isn't shown as well.

The first bytes of a capture are often marked, their boxes outlined in the attention ink, and some
of them can be plain wrong. You get that when the capture starts while the line is already talking:

![A UART track at the start of a capture. The first seven bytes, 0xB1 to 0x81, and the eight after them, "sending" and a space, are outlined in the attention ink, with an error under the seventh. The line then idles, and the bytes after the idle, "boot", have a plain outline](img/viewer/uart-marked-day.webp)

The decoder takes the first fall it sees for a start bit. Here the capture started inside a byte, so
that fall was a data bit, and seven bytes came out wrong before the decoder fell into step.
"sending" is right. But the wire doesn't show where the one turns into the other, so every byte is
marked until the line has been high for longer than it can be inside a byte. With 8 data bits and no
parity, that's the time of 7½ bits. The next fall can only be a start bit, and the marks end there.
Select a marked byte, and Selected says that its start "may be a data bit".

A gap in the recording, a break and a framing error each bring the marks back until the next such
idle. A line that sends without a pause can stay marked throughout, though its text may well be
right. To avoid the marks, start the capture before the line starts talking.

#### Measuring the baud rate

With Measure the baud rate ticked, the decoder works the rate out from the line's first bytes, and
then reads those by it too. The rate you typed isn't used. The rate row says "115,200 baud,
measured", rounded to what the recording's timing can tell.

Set the format first, because the rate has to fit it. Then it takes at least eight good bytes in a
row, and ordinary text will do. The same byte over and over can fit several rates, so type the rate
for a line like that.

The rate is measured once, from the start of the recording. If the line changes its rate later on,
the bytes after the change are read at the old one. And if you're looking far into a long recording,
no bytes show there until the decode has come that far.

If the rate can't be measured, the rate row says "No usable baud rate: bytes not decoded". Select
its box, and Selected says why:

- **"too little of the line comes before a gap or the recording's end to measure it"** Type the
  rate.
- **"no one rate fits the line in this format"** Check the data bits, the parity and the stop bits,
  or type the rate.
- **"the line has fewer than 4 ticks a bit"** The recording's ticks are too coarse for a line this
  fast. Capture it at a higher sample rate, or type the rate: a rate you type reads down to 2 ticks
  a bit. At a faster one the decoder stops where the recording starts, and says how many ticks a bit
  has.

To find the rate by hand, point at the shortest pulse on the line. If that's a single bit, its
1/width is the baud rate ([Reading a channel](#reading-a-channel)).

#### Reading the text

The panel's Text tab joins the bytes into lines of text, each with the time it starts at. It shows
one direction at a time, so choose UART TX or UART RX from its dropdown. Click a character to select
its byte. Bytes marked on the track are underlined here, and so are those with a framing error or
wrong parity. A carriage return that is underlined shows as `\r`, where one before a newline is
otherwise left out.

### Reading an I2C bus

One I2C decoder reads the whole bus. SCL is its clock, so there's no rate to set.

1. Choose Add decoder… and type `i2c`.
2. SCL and SDA start on the channels of those names. If yours have other names, SCL starts on the
   channel with clearly the most edges, and you choose SDA's.
3. Press Save. Leave the two settings as they are to begin with ([Short pulses and the
   settings](#short-pulses-and-the-settings)).

If the transfers row fills with short boxes that say "?", check that SCL and SDA aren't the wrong
way round in the form. If the capture starts partway through a transfer, nothing shows until the
next START, because only a START says where a byte begins.

Here, on a made-up bus, a controller reads two bytes from a sensor's register, and the sensor keeps
it waiting for the first:

![The I2C track under SCL and SDA. The transfers row holds "Write 0x48, 1 byte" and, right after it, "Read 0x48, 2 bytes". Under the first, the bytes row has the address and 0x00, and under the second the address, then "0x19, ACK" and "0x80, NACK". SCL stays low through most of the 0x19, and the notes row says "SCL held low" there](img/viewer/i2c-day.webp)

- **transfers** has a box from each START to its STOP or the next START, so reading a register takes
  two. The controller writes the register's number, here 0x00, then sends another START with no STOP
  before it, and reads. Select the first box, and Selected says "ended by repeated START".
- **bytes** gives the address, then each data byte, with its acknowledge: ACK or NACK. The address
  leaves out the direction bit, so a datasheet that counts it in would give this sensor's as 0x90 to
  write and 0x91 to read.
- **notes** says where something went wrong, or may have ([What the notes
  say](#what-the-notes-say)).
- **bits** takes each byte apart.

The last byte of a read says NACK, as 0x80 does here, and nothing is wrong with it. That's how the
controller tells the device to stop sending (UM10204, the I2C specification, section 3.1.6), so it
gets no note.

The Text tab joins the data bytes into lines. The ones written are in there with the ones read, so
text read from a memory comes after the place it was read from: `\x00hello from 0x50\n`.

If the sidecar declares the roles `controller` and `device` ([Roles](../../ANNOTATIONS.md#roles)),
SDA is drawn in the look of whichever should be driving it by the protocol. The lines don't show who
does, so an acknowledge that nobody gave is drawn as the device's all the same.

#### What the notes say

A little later on the same bus, one address gets no answer, and then a device turns down a byte:

![The I2C track over two writes. Under "Write 0x2C, 0 bytes", the notes row says "No answer from 0x2C". Under "Write 0x50, 2 bytes", the last byte is "0xEE, NACK", and the notes row says "Byte refused". In the lane above it, a thin line stands under a pulse on SCL too short to have a width here](img/viewer/i2c-notes-day.webp)

- **"No answer from 0x2C"** Nobody pulled SDA low to acknowledge the address. Check it against the
  datasheet, and whether that one counts the direction bit. Then check that the device has power and
  is out of reset. If the same address answers elsewhere in the capture, the device is there, and
  may just have been busy. A controller that scans the bus for devices gets this note at every
  address nobody has.
- **"Byte refused"** The device answered to its address, then didn't acknowledge a byte written to
  it. Either it doesn't know what to do with that byte, or it can't take any more. Select the byte,
  and Selected gives its place in the transfer. The first is often a register's number, so the
  device may have no such register. If it's a later one, count how many the device takes in one
  write.
- **"SCL held low"** The clock stayed low inside a transfer for 50 µs or longer. A device can do
  that while it gets its answer ready (clock stretching: UM10204, section 3.1.9), but a controller
  that pauses looks the same. Most devices can't hold the clock at all, so if the datasheet doesn't
  mention stretching, look at the controller first. If the note runs to the recording's end, SCL was
  still low there, as it is on a bus that hangs.
- **"Short pulses ignored"** A line changed and changed back too fast to count, so the decoder read
  the bus as if it hadn't. Often all you see is a thin line, so double-click it to go to the pulses,
  then zoom out to see what's around them. If they're right at an edge, the line is slow enough to
  cross the threshold more than once, so look at its pull-up (UM10204, section 7.1). If they're
  anywhere else, look for another channel that switches at the same moment.

To go through a long capture, select a note and step to the next of its kind ([Stepping through
items](#stepping-through-items)). The notes aren't outlined in the attention ink, so marked only in
the List leaves them out.

#### Short pulses and the settings

A level has to last 50 ns to count, because Fast-mode devices filter out anything shorter (UM10204,
section 6.1). The pulse in the figure lasts 20 ns. If it counted, it would be a clock too many, and
the byte the device refused, 0xEE, would read as 0xF7, acknowledged, with a stray bit after it.

That time is the setting Ignore pulses shorter than. If a line chatters for longer as it changes,
raise the time, but keep it under the bus's shortest clock pulse, or real clocks go too. A
Standard-mode device needn't have the filter, so it may see pulses that the decoder passes over.
Type `0 ns` to have every edge count. In a recording whose ticks are 50 ns or longer, such as a
capture at 20 MS/s or slower, every edge counts already.

The other setting, Clock held for, is how long SCL stays low before a note says so. If your devices
are meant to stretch the clock, set it to the longest they should take, and only a longer wait gets
a note.

### Reading an SMBus

SMBus is I2C with rules on top, and batteries, power supplies and board sensors often speak it. The
SMBus decoder reads the I2C decoder's transfers, so a register read shows as one message in place of
two transfers.

1. Choose Add decoder… and type `smbus`.
2. Choose the preset "I2C, SMBus". If the view decodes I2C already, choose SMBus on it instead.
3. Press Save, with every setting as it is.

- **messages** names each message's protocol, its device and its command, then what it moves: "Read
  Word 0x0B, command 0x0D: 0x005F".
- **parts** takes the message apart: the command, a block's count, the data and the packet error
  code (PEC). A block that's text shows as text.
- **notes** says where a code is wrong and where the clock is low for too long.

A message that says "Not SMBus" fits no protocol. If most do, the bus is likely plain I2C, so read
the transfers.

#### When a message could be two things

Nothing on the wire names a protocol. A device's address, a command and two more bytes can be a
Write Word, or a Write Byte with a PEC, so the message says both: "0x48, command 0x01: Write Word or
Write Byte with PEC". Two settings tell the decoder which it is:

- **Packet error codes** says whose messages end in a PEC: none, all, or those of the devices you
  list. Look for "PEC" or "packet error checking" in the device's datasheet. Select a message, and
  Selected says whether its last byte would be right as a PEC. If it's right in message after
  message from a device, that device sends them.
- **Block commands** says which commands move a block, whose first byte is its count. List each as
  the device's address and the command: `0x0B20` is command 0x20 of device 0x0B.

A setting chooses only where a message could be either, so none can hide what the wire does show.

Some messages stay open whatever you set. If a device refuses a byte, the controller stops there, and
what it meant to send doesn't show: "0x48, command 0x99: Send Byte or a longer message cut short". If
the capture starts with a read, that may be the end of a message that began before it.

#### What an SMBus's notes say

- **"Wrong PEC"** The code doesn't match the bytes before it. Select the code, and Selected gives
  what it should be. If every message of a device has the note, it may send no codes at all, so check
  the setting. If a few do, look for a glitch in those messages.
- **"Clock low past the time-out"** SCL stayed low for over 25 ms, after which devices may let go of
  the bus and wait for a new START (SMBus 3.3.1, section 4.2.2).
- **"Clock stretched by …"** The clock's long lows add up to over 10 ms in one byte, the most a
  controller may add, or over 25 ms in one message, the most a device may (sections 4.2.3 and
  4.2.4). The lines don't show who holds the clock, so the note names the limit and nobody.

These come from the I2C decoder's "SCL held low" notes. If you raise its setting Clock held for, the
shorter lows no longer count.

The decoder follows the specification, and has been tested on made-up buses only. If it reads your
bus wrong, a capture of it would help.

### Reading an SPI bus

One SPI decoder reads the whole bus, both directions at once. It reads flash on 4 or 8 data lines
too.

1. Choose Add decoder… and type `spi`.
2. SCK, CS, MOSI and MISO start on the channels of those names, and MOSI and MISO on IO0 and IO1
   where yours are named that way. If you captured one direction only, leave the other at none.
3. Data lines starts at 2, 4 or 8, as many as the recording has channels for. Each of 4 or 8 needs
   one, and Save waits until it does.
4. Press Save. Leave the settings as they are to begin with.

![SPI's form. SCK and CS are on their channels, Data lines is at 4, and "MOSI, IO0", "MISO, IO1", IO2 and IO3 are on IO0 to IO3. Under them are the settings Mode, Lines used together, Bits in a word, Least significant bit first and Select is active high, each at its default](img/viewer/spi-form-day.webp)

Here, on a made-up bus, a controller reads a flash's ID, then text from it:

![The SPI track under SCK, CS and four data lines. The transactions row holds "0x9F, 4 bytes" and the start of "0x03, 22 bytes". Under the first, the MOSI row has 0x9F and three times 0x00, and the MISO row 0x00, 0xEF, 0x40 and 0x18. The mode row says "Mode 0, measured", and each line's bits have a row of their own at the bottom](img/viewer/spi-day.webp)

- **transactions** has a box for each time the select is on. It gives the first byte sent, which on
  most devices is the command or the register, and how many bytes went by.
- **MOSI** and **MISO** give each line's bytes. SPI always sends on both, so while the controller
  sends its command, MISO's byte means nothing, and while the device answers, MOSI's doesn't.
- **notes** marks bits left over where the select ends inside a byte, and the first clock in a
  transaction that's too short or that pauses inside a byte.
- **mode** says which clock mode the bus is read in, over the first transaction.
- **MOSI bits** and **MISO bits** take each byte apart.

Nothing shows until the select turns on, because only that says where a byte begins. If the select
is high while the device is selected, check Select is active high. If you have no channel for it,
leave CS at none: a pause of 8 clocks then ends one run of bytes and begins the next. If such a
capture starts partway through a run, its bytes are marked up to the first pause, as they may begin
in the middle of one.

#### The mode

You needn't know the clock mode. The decoder sees where the data changes, and reads it at the other
edge of the clock. The mode row says "Mode 0, measured", or "assumed" where the data changed too
little to tell. If you choose a mode yourself and the data fits another, the row says so: "Mode 1,
given; the data fits mode 0".

#### Several data lines

A flash that uses 4 or 8 lines still takes its command on one, and nothing on the bus says where it
changes over. The decoder goes by IO2 and the lines after it: a controller holds them still until it
uses them. From the byte in which one moves, bytes are read on all the lines:

![The SPI track over a read on four lines. The transaction says "0xEB, 23 bytes". Its MOSI row has 0xEB alone over eight clocks, then bytes a quarter as long, each on 4 lines. In the bits row, those show one hex digit a clock, and the MISO row is empty under them](img/viewer/spi-wide-day.webp)

The setting Lines used together changes that:

- **measured** is as above. It misses two cases. A dual read uses MOSI and MISO alone, so it looks
  like ordinary SPI. And if the lines are pulled up, blank data (0xFF) moves none of them.
- **flash commands** goes by the first byte as well, so it reads both of those right. It knows the
  usual commands of serial flash, with addresses of 3 bytes, or of 4 where the command has its own
  number for that. Choose it for flash only, as another device's first byte may happen to be one of
  them.
- **always** reads every byte on all the lines, for a device that never sends on one.

A command's dummy clocks show as bytes, because the lines don't say which clocks those are.

#### Reading the bus as text

The Text tab has MOSI's bytes, MISO's and those on several lines apart. Choose one in its dropdown,
such as "SPI, miso". Bytes that a device sends while nobody listens are in there too. If your words
have another size than 8 bits, there's no text.

### How a view decodes

A view decodes in a worker beside the page. Where the recording holds a current decode record, it
decodes from that. Otherwise it decodes from the recording's start, and decodes the window on
screen ahead of that pass. A line over the plot says where the record doesn't give an analysis, and
[how decoding works](../../DECODING.md#checkpoints-and-windows) says the rest.

## Persistence views

A scope's persistence display draws each sweep over the ones before it. Where most sweeps pass, the
trace is dark, and where few pass, it's faint. A persistence view does the same with a recording. It
takes a window around each occurrence of an anchor, such as each rise of SWCLK, and lays every
window over the others. So a clock's jitter, a level that sags now and then, or a rare glitch shows
at a glance.

A recording's sidecar declares each persistence view in a `[[persistence]]` table
([Persistence](../../ANNOTATIONS.md#persistence) in the sidecar's doc). This one lays both lines of
the SWD example over each other at every rise of SWCLK:

```toml
[[persistence]]
id = "rises"
label = "SWCLK and SWDIO at each SWCLK rise"
anchor = "SWCLK:rise"
around = "-500ns..1.5us"
traces = [{ channel = "SWCLK" }, { channel = "SWDIO" }]
```

An anchor can also be the start of each decoded item of a kind, such as `swd/transfer`, or of each
annotation of a kind. `span` takes the occurrences from one stretch of the recording, and `paint`
keeps only those where a channel is painted a role, such as the bits the target drives.

### Opening one

On the Open page, a recording whose sidecar declares persistence views gets a Persistence view
dropdown in its bar. Choose one, and it takes the timeline's place, at the timeline's height,
so nothing under the view moves. Where a persistence view needs more room than that, the view grows
to fit it and keeps that height. Choose None to go back to the timeline as you left it.

[![The Open page on the SWD example, its sidecar declaring the table above. The Persistence view dropdown in the bar goes from None to "SWCLK and SWDIO at each SWCLK rise", and the timeline gives way to the persistence view at the same height: SWCLK and SWDIO from −0.5 µs to 1.5 µs around each rise, a row each, and the key "share of 7,643 occurrences". Ctrl and the wheel then zoom in about the rise at 0, and SWDIO's changes just after it stand apart](img/viewer/persistence-open-day.webp)](img/viewer/persistence-open-day.mp4)

The page's address, and its link to share, name the view you chose, as `?persistence=rises`, so the
link opens on it. A page shows one with the view's `persistence` attribute
([Elements](../../web/README.md#the-elements)). The native viewer, `tickwave-viewer`, shows them
too, from a Persistence dropdown on its toolbar or `--persistence <id>` on its command line ([The
native viewer](native-viewer.md#persistence-views)).

### Reading one

- **The rows.** The time axis gives the time from the anchor, and a rule across the rows marks 0,
  where each occurrence lies. Each digital trace has a row of its own. The analog and derived
  traces share one row, with a key and a scale, as [channels in one row](#channels-in-one-row) do.
  A trace on a channel the viewer can't read takes no row, and the key says it's unavailable.
- **The shade.** A pixel's shade is the share of the occurrences whose trace passes through it. One
  occurrence gives the faintest shade and all of them the trace's full colour, on a log scale in
  between. An occurrence counts once in a pixel, however often it crosses it.
- **The key.** On the toolbar, where the roles' key sits, each trace's swatch shades from one
  occurrence to all of them, and the words say how many occurrences are in. The view folds them in
  from the recording's start, each over the ones before, and grows denser as the key counts up, from
  "share of 1,024 so far, of 7,643" to "share of 7,643 occurrences". A view with none says so.
- **The pointer.** Point at a trace, and the label gives the time from the anchor and how many of
  the occurrences passed through that pixel, with their share.

![The persistence view of every SWCLK rise in the SWD example, from −0.5 µs to 1.5 µs. SWCLK is low before 0 and high from 0 in every occurrence, and most fall at 0.5 µs. Past that its strokes spread out to 1.4 µs, with a darker one at 1.0 µs, where most rise again. SWDIO holds its two levels, with bands of strokes where it changes, just after 0, 0.5 µs and 1.0 µs. The key on the toolbar reads "share of 7,643 occurrences", and the pointer on SWCLK's high level just past 0.5 µs reads "+554 ns from the anchor · 296 of 7,643 occurrences, 3.9 %"](img/viewer/persistence-day.webp)

A view whose anchor, `paint` or `span` needs decoded items waits for the decode, and its key says
so.

### Moving and measuring

A persistence view takes the timeline's gestures and keys, inside the window around each
occurrence.

- **Zoom and move** as on the timeline. The view stretches what it shows at once, then folds again
  at the new zoom once you stop.
- **Home**, or Fit the window around each occurrence in the ⋯ menu, shows the whole window again,
  and each analog trace's whole range.
- **Cursors and spans** are placed as on the timeline, but a cursor doesn't snap to an edge, and stays where you put it. They
  measure time from the anchor: the readout gives cursors A and B from the anchor and B − A, and a
  span's start and end from the anchor and its duration.
- **The analog row's scale** zooms and moves as an overlaid row's does. Enter or a double click
  fits it to the values the fold has met in the window.

The stepper and the Panel button hide while a persistence view shows. Back on the timeline, its
window, cursors and selection are as you left them.

## Editing annotations

On the Open page, Edit annotations opens the sidecar's hand-written file for editing, beside the
plot: the file next to the recording, or the one the recording carries in it. A recording without a sidecar starts
one. On a capture you've just converted, the notes go into the recording that Save writes
([Converting in a browser](converter.md#converting-in-a-browser)).

To add an annotation, drag along the time axis to select a span, or place cursors A and B at its
ends, and press New annotation. It covers the selection, or the span between the cursors. With
cursor A alone it's a point there. Give it a label, and its id follows the label until you type one
of your own. A page cites it by its id.

![The editor's head, Download the sidecar and New annotation, over the form of a new annotation: the label "The first read" and the id "the-first-read" that follows it, the start and end of the span selected, Channels, Text, Paint and Measure, and Add](img/viewer/editor-day.webp)

To change an annotation, choose it from the list under the form, or click its label in the view.
The form's ⋯ menu deletes it, or takes the selection for its span, and the arrows beside it move it
up or down the list. Order matters, because the view steps through the kind of the first
annotation. Channels opens a list of the recording's channels, which you filter by typing: choose
the ones the note is on, or none for every channel. Measure has one choice for each digital
channel's rate, period and duration. A measure it doesn't offer, such as one from a later version of
tickwave, is listed while its note is chosen, and stays in the file until you choose another.

A program can write annotations of its own into a generator's file beside the sidecar
([A generator's file](../../ANNOTATIONS.md#a-generators-file)). It writes the file again each time
it runs, so you can read its annotations here but not change them. Name it, in the form's ⋯ menu,
adds a hand-written annotation that refers to a generated one, so a page can cite it by a name of
your own. It takes the generated annotation's span and channels, and any field you leave empty. A
decoded item takes a name of your own the same way, in the sidecar's file ([Citing a decoded
item](#citing-a-decoded-item)).

Paint offers the roles the sidecar declares. A paint has to name one of them, so declare a new role
in the sidecar's file first.

A change that would break one of the sidecar's checks is refused, and the form says why. The
editor changes only what you change, so the file keeps its comments, its order and its layout.

For a recording you opened from this computer, or a capture you converted here, Save gives you the
recording with your notes in it, one file that opens with them anywhere, on the stretch of time the
view shows. The menu beside it has
Download the sidecar, for a page that keeps the sidecar beside the recording. For a recording the
page opened by its link, Download the sidecar is the button. When
[`tickwave open`](converter.md#opening-a-recording) shows the recording, Save the sidecar writes the
sidecar back beside the recording instead. Each says it's done beside Edit annotations, with the
file's name, until the next change.

## Keys

A key held with Alt, Ctrl or Cmd is left to the browser. Tab to the view and it shows the plot's
keys for a few seconds.

| Where the focus is | Key | Does |
|---|---|---|
| The plot | ← → | move along the capture an eighth of the span shown; with Shift, half |
| The plot | ↑ ↓, + − | zoom in, zoom out |
| The plot | Home | show the whole capture, and every analog channel's whole range |
| The plot | Enter | place cursors A and B at the middle of the view; on a view with decoded tracks, select the item under cursor A |
| The plot | Shift+Enter | place cursor B at the middle of the view, or A where none is placed |
| The plot | . , | take cursor A to the next edge, or the one before |
| The plot | > < | take cursor B to the next edge, or the one before |
| The plot | Escape | clear the cursors and the selection |
| A row's lower edge | ↑ ↓ | make the row shorter or taller; with Shift, by bigger steps |
| A row's lower edge | Home, End | give the row its least or its greatest height |
| A row's lower edge | Enter | give the row its default height |
| A row's lower edge | . , > < | take a cursor along that row's edges |
| An analog scale | ↑ ↓ | move the values; with Shift, by bigger steps |
| An analog scale | + − | zoom the values in or out |
| An analog scale | Enter | fit the values in view |
| An analog scale | Home | show the channel's whole range |
| A decoded track's name | Enter | open its decoder's dialog |
| A decoded track's grip | ↑ ↓ | move the track up or down among its siblings |
| The panel's tabs | ← → | go to the tab before or after |
| The List's rows | ↑ ↓, Enter | move along the rows; select the row's item |
| The List's Find box | Escape | empty it; when it's empty, give the focus back to the plot |
| A ⋯ menu's button | Enter, ↓ ↑ | open the menu, at its first or its last item |
| An open menu | ↑ ↓, Home, End, Enter | move along it; take the item lit |
| A filtered list | typing, ↑ ↓, Enter | filter it; move along it; take the choice lit |
| A menu, a list or the panel | Escape | close the menu or the list, or give the focus back to the plot |
| The decoder dialog | Enter in a field | save |
| The decoder dialog | Escape | close an open dropdown, else the dialog, as Cancel does |

Tab reaches the panel's tabs after the plot, with the readout between them where the panel is
beside the plot. It reaches each decoded track's name after the rows' lower edges, then its grip,
then its ⋯.

A persistence view's plot takes the same keys, inside the window around each occurrence. There,
Home shows that whole window, with each analog trace's whole range, Enter only places cursors, and
no key steps them along edges.

## What a reading can be trusted to

- **A time** is never finer than the recording's tick, the time its source resolved, and a readout
  shows no more digits than the tick carries.
- **An analog value** stored as the instrument's integer codes reads to the digit one code step
  carries, and so do a scale's marks ([How the scale starts](#how-the-scale-starts)). One stored as
  a 32-bit float has no step, and reads to four significant figures
  ([Analog channels](converter.md#analog-channels)).
- **Several edges in one pixel, zoomed far out,** read from the recording's overview, which keeps
  each stretch's edge count to within about 19 %, and its time high to the nearest fourteenth.
  There the label gives the range those allow, such as "1,024 to 1,217 edges" and "high 32.1 to
  39.3 %". A stretch with edges and almost no time high reads "high under 3.6 %", because the edges
  show the channel did go high. Beside lost edges, or where the channel's data starts or ends, the
  label gives the edge count alone, as the overview can't say how long the channel was high there.
  On a stretched or merged recording the range of time high is a little wider, because an edge can
  lie between two of the recording's ticks and the overview has it at the first. Closer in, the view
  reads the edges themselves, and the figures are exact.
- **A clock measure** over a span, the running clock, is the mean of the periods with the pauses
  left out. Past 2,097,152 different periods it takes every period, pauses included, and the
  readout says so.
- **A pulse at a gap,** where the instrument lost edges, reads "at least" its width.
- **A merged recording's reading** keeps to the tick of the recording its channel came from, and a
  span between two recordings' channels to the coarser of their ticks. Instruments' clocks drift
  apart, so channels from two instruments only line up as well as the merge's alignment and stretch
  make them ([Merging recordings](converter.md#merging-recordings)).
- **A rate the converter inferred** for a Saleae export of version 0 can come out lower than the
  capture's. The recording then claims coarser timing than the capture had, never finer, and it
  says whether its rate was inferred or given
  ([From a Saleae export](converter.md#from-a-saleae-export)).
- **A decoded item** from a window the decoder's pass hasn't reached is provisional: it says what it
  couldn't know, and draws pale and dashed until the pass makes it exact. A decoded item's or an
  annotation's measure keeps to the digits the recording supports.
- **A persistence view's count** is exact while each occurrence's window holds at most 64 edges or
  samples a pixel column. Zoomed out past that, an occurrence draws from the recording's overview,
  whose stretches lie where the recording puts them, not where the occurrence does. A pixel there
  counts the occurrences whose overview reaches it.

## When a recording won't open or convert

Each case gives what you see, why it happens, and what to do.

- **"… didn't send the recording. Its server may not let other sites read its files"** The
  recording is on another site, whose server doesn't let other sites read its files (CORS), or is
  out of reach. Ask the site to send `Access-Control-Allow-Origin`, or download the file and open
  it from this computer ([The Open page's address](#the-open-pages-address)).
- **"There's no file at …: the server answered 404."** Nothing is at that address, so check it.
- **"… doesn't end in .tickwave."** The address names another file, such as a sidecar. Give the
  recording's own address, with the sidecar's beside it.
- **Two steps: download it, then choose it.** The address is a GitHub attachment, and GitHub
  doesn't let other sites read those ([Sharing a capture on GitHub](#sharing-a-capture-on-github)).
- **"… isn't a tickwave recording."** The file isn't a recording, so convert the capture first.
- **"… is a tickwave recording cut off before its end, or still being written."** A crash, a power
  cut or a full disk stopped its writer before the index at its end.
  [`tickwave repair`](converter.md#repairing-a-recording) finishes it, and `tickwave info` names
  `repair` for it. A recording still being written opens once its writer has finished it.
- **"… changed on the server while it was read: reload the page."** Another recording took its place
  on the server after the page opened it. Reload the page to read the new one.
- **"There's nothing here to open or convert."** The files are neither a recording nor a capture
  the page reads.
- **"tickwave doesn't read Logic 2's own .sal files."** Export the capture from Logic 2 as binary
  raw data, as the message says ([Converting a capture](converter.md#converting-a-capture)).
- **"tickwave doesn't read DSView's own .dsl files."** Ask whoever sent you the file to open it in
  DSView, choose File, then Export, and send the CSV or VCD file it writes.
- **"… couldn't be read: row 7, column 1: …"** The CSV file has a cell there that a table of times
  and values can't hold, and the page says what's wrong with it. [From a CSV
  file](converter.md#from-a-csv-file) says how such a table is laid out.
- **"Left out: …: its samples do not lie evenly in time"** A column of the CSV file has a row where
  its value changed rather than one for each sample, or rows are missing. The other columns open
  without it. Export it again with every sample.
- **"Left out: …: a sidecar opens only with the recording it names."** You opened a sidecar with a
  capture. The capture converts without it, as a sidecar gives the id of the recording it's for. Add
  its notes and decoders in the viewer, and Save puts them in the recording.
- **"… couldn't be unzipped"** The zip holds two files with the same name, a file that's encrypted,
  or one compressed some other way than stored or deflated, and the page says which. Zip the files
  again with no password and no two files of one name, as common zip tools write them.
- **"… holds nothing to open or convert"** The zip holds no recording and no capture.
- **"The sidecar has problems, so the recording shows without what breaks a rule:"** and a list. The
  rest of the sidecar shows, unless the list says the file doesn't parse, is of another format or is
  for another recording. Then none of it does. Mend each problem the list names. [`tickwave
  annotations check`](converter.md#checking-a-sidecar) lists the same problems. A sidecar you write
  by hand needs the recording's id as `recording_id`, which Details and `tickwave info`
  give.
- **"decode … does not bind: …"** The sidecar asks for a decoder this viewer doesn't have, such as
  one a newer version added, or gives one a setting it doesn't take. That decoder has no track, and
  neither does one that reads it. The others decode as usual, and a change you make to them keeps
  its table in the sidecar. Open the recording in a newer tickwave to see it.
- **A row that says it's unavailable.** The recording holds a channel this viewer can't read, such
  as one a newer tool wrote in a way this version doesn't know. Its row keeps its place, but
  nothing of it is drawn. Annotations that name it are left out, and a note under the view says
  which. Open it in a newer tickwave.
- **A Saleae export with an unexpected sample rate.** Version 0 exports don't record their digital
  channels' rate, so the converter infers it from the edges, and with few edges it can come out
  low. Give the rate the capture ran at, under Sample rate on the Open page, or with `--rate`
  ([From a Saleae export](converter.md#from-a-saleae-export)).
- **A decoder's track with nothing in it.** Its dialog says why, where the channels tell: two of its
  inputs on one channel, or an input's channel with no edges. Choose the right channels in its form.
  A UART that reads no bytes at all says why in its rate row ([Measuring the baud
  rate](#measuring-the-baud-rate)). An I2C bus shows nothing before its first START, and an SPI bus nothing until its select turns on.
- **"The decoders' change can't go into the sidecar: …"** This shows on the Open page, beside Edit
  annotations. The view decodes as you changed it, but the sidecar's file can't take the tables,
  and the rest of the line says why, such as where the file writes its `decode` tables as an inline
  array, or where a persistence view's anchor needs an analysis the change removes. Edit the file's
  `[[decode]]` tables by hand ([Decoding](../../ANNOTATIONS.md#decoding)).
- **"persistence "…": the sidecar has no [[persistence]] table "…""** The page's address, or the
  link you followed, names a persistence view the sidecar doesn't declare. The view shows the
  timeline instead, and the Persistence view dropdown lists the views the sidecar has
  ([Persistence views](#persistence-views)).

## Where next

- [Getting started](getting-started.md): a recording, decoded, read and cited.
- [A worked example](worked-example.md): a long capture's citations, checked from the command
  line and in the viewer.
- [The native viewer](native-viewer.md): the same view in a desktop app.
- [The converter](converter.md): converting captures, and every command of `tickwave`.
- [Rendering a figure](render.md): a window of a recording drawn as an SVG or a PNG, as the viewer
  draws it.
- [Elements](../../web/README.md#the-elements): putting a view, an inset or a reference in your own
  page.
- [Sidecar](../../ANNOTATIONS.md): annotations, roles and decoders beside a recording.
