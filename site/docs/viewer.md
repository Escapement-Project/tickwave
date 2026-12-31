# The viewer

Somebody sent you a link to a capture, or you've opened one of your own. A capture is what a logic
analyser saved from the wires it was on. In the viewer you can look around in it, measure it, and
read what the bus was saying. Nothing you do here changes the file you were sent.

This page is about the viewer on [the Open
page](https://escapement-project.github.io/tickwave/open.html). A recording in an article has [a
part of it](#in-an-article), and a link to the rest. What the viewer shows is a recording,
tickwave's own copy of a capture, in a file that ends in `.tickwave`. If you only want a key,
they're [all in one table](#keys). If a file won't open, [see
why](#when-a-recording-wont-open-or-convert).

## What's on the screen

This is a debug probe connecting to a chip:

![identify-swd.tickwave with its sidecar, zoomed in on the probe attaching. Over SWCLK and SWDIO are two lines of notes, "Attaching: line reset, select, line reset, then the first read" across all of it and under that one for each step. Beside SWDIO's name is its key, probe drives and target drives](img/viewer/annotations-day.webp)

- **The strip** at the top is the whole capture, always. The raised piece of it is what you see
  under it. [Drag it](#moving-and-zooming) to look elsewhere.
- **The rows** are the channels, one for each wire, with their names at the left. They share one
  time axis, over them, which stays in sight while they scroll.
- **The notes** are over the rows, each with a bracket over the stretch it's about. tickwave calls
  them annotations. Click a note's label to go to its stretch.
- **The corner** at the upper left, beside the strip, takes you back to what you saw before, and out
  to the whole capture.
- **Tracks** are the rows of a decoder, if there is one. They have [what the bus
  carried](#reading-the-tracks), in boxes, and the decoder's wires are in with them.
- **The foot** is the line at the bottom. It says what the recording holds: how many errors, what
  each decoder found, and how many notes. [Press one](#the-lists) and its list opens over it. Press
  it again and the list shuts.

If your capture comes from a simulator, each wire is named by its whole path, and most of that says the
same for all of them. tickwave leaves out the scopes that every channel is in, so
`testbench.board.i2c.scl` can be just `i2c.scl`. The whole path is over the name when you point at it.
You can find a wire by either. What you copy has the whole one, and so does a recording you save, but a
[picture](#saving-a-picture) has the names as you see them. A name you typed stays as you typed it.

On the Open page, the corner has the recording's name as well. Press it to see how long the
recording is, what it was converted from and how finely it tells time apart, and for everything else
you can do with it: open another, save a picture, print it, see the keys, or change [how the page
works](#settings). Under the name, Note
[writes a note](#editing-annotations), and Send it, the arrow out of a box beside it, [sends the
recording](#sending-a-recording-to-somebody).

A recording takes the whole window. If its rows don't fit, they scroll, and everything else stays
where it is.

### On a phone

There's no room beside the rows on a phone, so each name stands over its row, with what the row reads
and an analog row's scale at the end of the same line.

A list or a card opens as a sheet over the lower half, one at a time. If you came to a card from a
list, the arrow before its title takes you back there. Drag the sheet by the bar at its top: up, and
it takes the whole window, down, and it's gone. The rows are where you left them. With the phone on
its side, the sheet stands beside the rows instead.

A finger moves the rows, two zoom, and one that rests on the rows [reads them](#reading-a-channel).
Leave it there without moving it, and you get the menu that a right click opens.

### In an article

An article shows you a recording to read. Press Open, and you get its rows on a time axis. You can
[move along and zoom](#moving-and-zooming), [point at a row](#reading-a-channel), and [set A and
B](#between-two-points) for the time between two points. Press a box or a note, and a card says what
it was. If the article links to something in the recording, the link opens its card too.

If a decoder found errors, the axis has how many at its left. Press that to go to the first one.

For everything else, press **Open in tickwave**, beside the recording's name. It's there before you
open the view, too. The same stretch opens in a new tab on the Open page, with A and B where you put
them and the same item selected, and there you have the lists, the find, Measure, notes and the rest of
this page. If the link isn't there, the recording is somewhere the Open page can't read it from. Look
for Download instead, and open the file.

## Moving and zooming

| | Mouse or trackpad | Touch screen | Keys |
|---|---|---|---|
| Zoom | turn the wheel, or pinch | pinch | ↑ ↓ |
| Move along | drag, swipe sideways, or hold Shift and turn the wheel | swipe sideways | ← →, with Shift for bigger steps |
| Go somewhere else | drag the raised piece of the strip, or press beside it | the same | |
| Go back to what you saw before | the arrow back, beside the strip | the same | Backspace |
| See the whole capture | the last button beside the strip | the same | Home |

In an article the wheel scrolls the page, so that you don't get stuck in a capture on your way past.
Click in the plot first, or hold Ctrl (Cmd on a Mac), and it zooms.

The strip shows where things happen: its columns are taller the more goes on in the digital channels,
and the line over them is the first analog channel. Drag an end of the raised piece to see more or
less of the capture. If you went too far, the arrow beside the strip takes you back, a place at a time,
and the one after it forward again.

To scroll the rows on the Open page, turn the wheel over a digital channel's name. If you'd rather
have it scroll them wherever the pointer is, say so in the [settings](#settings), and hold Ctrl (Cmd on
a Mac) to zoom. On a touch screen, move a finger up or down.

To put a row somewhere else, drag it by the dots before its name. On a touch screen, press the name and
choose Move up or Move down.

A row's name opens what you can do with it. Keep it at the top holds it there while the others scroll,
so you can keep a chip select or a clock in sight. Hide it takes a channel or a decoder out of the way.
A right click on the name, or on an empty part of the row, has all of that too. On a touch screen, hold
your finger there.

A decoder you hide goes on decoding. You still have its list, its errors and your notes on what it found,
and its lines keep their rows.

A recording can open on one stretch, or with some of its rows hidden, because [whoever made it set it up
that way](../../ANNOTATIONS.md#the-stored-view). Home shows the rest of the time. For the rest of the
rows, press + Row, under the last row's name. Those that are hidden are at the top of its list, and with
several channels hidden, there's an entry that brings back all of them.

## Reading a channel

Point at a row to read it. On a touch screen, rest a finger on it for a moment, and once the figures
come, move it to wherever you want to read. They stand by the rows' names, where your finger doesn't
cover them. Here the pointer is on a pulse of SWCLK:

![The pointer on a high pulse of SWCLK. Two spans mark the pulse's width and its period, and the box at the pointer reads "high 500 ns, period 1.000 µs, duty 50.0 %, 1.000 MHz, 1/width 2.000 MHz". Beside their names, SWCLK and SWDIO read "high"](img/viewer/pulse-day.webp)

- **A digital channel** gives the pulse's width, its period, its duty and its frequency. 1/width is
  the width as a rate. On a UART's line, point at a single bit, and that's the baud rate.
- **An analog channel** gives the sample's value. Where a pixel covers several samples, you get the
  smallest and the largest.
- **Zoomed out**, a pixel can cover several edges. You then get how many there are, and how much of
  the time the channel was high. Far out those are a range, such as "1,024 to 1,217 edges". Zoom in
  for the exact figure.

![session50-cut.tickwave zoomed in to 4 µs of its analog SWCLK and SWDIO. The pointer is on one of SWCLK's edges, with a bar on the trace from the least value in that pixel to the greatest. The box at the pointer gives both, from below zero to over 4 V, and so does SWCLK's row beside its name](img/viewer/analog-day.webp)

A pulse can end far off the screen, as on a line that's quiet for seconds. The label then says it's
measuring. Keep the pointer on the pulse until it's done.

If the instrument lost data, the row is shaded there and the label says "edges lost" or
"unmeasured". A pulse that runs into such a gap reads "at least" its width. Where the instrument
only paused, the trace breaks with no shade.

### Where edges crowd

Zoomed out, the edges come closer together than the screen can show, so the row is shaded there
instead. The darker it is, the faster the channel switches. The same shade means the same rate at
every zoom and in every recording, so you can compare two captures by eye.

A pulse that stands alone stays a line, however short it is. So a flag raised once in an hour shows
even with the whole hour on the screen.

### The one pulse that's wrong

One short pulse among millions is hard to find by zooming. Press a digital channel's name, or right-click
its row, and choose A row of how long each pulse lasts. You get [a dot for each
pulse](render.md#how-long-the-pulses-last), the longer ones higher up, and those unlike the rest are orange,
with how long they are beside them. Point at a dot to read its pulse, and click it to put cursors A and B on
the pulse's two ends. The × before the row's name takes the row away.

## Measuring

### Between two points

Click where you want to measure from, and again where you want to measure to. The first click places
cursor A and the second cursor B, each on an edge if there's one near. A third click starts again.
Each has a flag over the plot with its time. Between the flags stands the time from one to the other,
and what you can do with it:

- **Measure** opens a list of what every channel does from A to B.
- **Every pair** lists all the pairs of edges like the two you're on, and how long each one lasts.
- **The scissors** save what's from A to B [as a recording of its own](#sending-only-a-part-of-it). On
  a capture you haven't saved yet, they trim every channel to it instead.
- **The ×** takes both cursors away.

Where the flags are close together, you get the marks without their names, or a ⋯ that has them all.
Press Measure or Every pair again, and its list goes. Press the scissors on a capture again, and
every channel has back what it kept.

Measure's list has a row for each channel, with its trace from A to B at the end:

- an analog channel has its value at A and at B, the least, greatest and mean between them, and the
  charge of a current or the energy of a power;
- a digital channel has its edges, how many of those are rises, its shortest, median and longest
  period, and the clock they make. The clock leaves out the pauses, so a bus that stops between
  transfers still reads as fast as it ran. A line that doesn't change says "stays high" or "stays
  low".

You can do more with the list:

- **Go to a figure.** Press the least, the greatest, the shortest or the longest, and the plot shows
  where that is. Press it again to go back.
- **Time the slopes.** Press an analog channel's name to see how fast it rises and falls: how often,
  and the shortest, median and longest time. They're taken from 10 % to 90 % of its range there.
  Type other levels in the two fields, such as `20 %` or `0.8 V`, and press Enter. The dashed lines
  on its trace are those levels. Press a time to see the slope it's of, and the name again to put it
  all away.
- **Count from fall to fall.** Periods run from one rise to the next. Press "rises" over them for a
  signal whose falls are the ones to time.
- **Take it with you.** Copy puts the table on the clipboard, with its units in the heads, so a
  spreadsheet takes the numbers as they are. Download saves the same as a `.tsv` file.

With only cursor A placed, Measure gives every channel's value there, and the pulse it's in.

If the instrument lost edges in there, the list says so, as in "1 gap in span", because the counts
leave them out. A capture from Logic 2 with more than 4,000,000 analog samples from A to B asks you to
select fewer, and so do the slopes of a channel with more, whatever it's from.

You don't have to hit the right place at once:

- **Move one.** Drag its line or its flag. On a touch screen, drag the flag. If it's out of sight, its
  flag waits at that edge, and a press on it takes you there.
- **Go from edge to edge.** Full stop takes A to the next edge and comma to the one before, however
  far away that is. `>` and `<` do the same for B. They follow the channel you last put a cursor on,
  and the plot says which. For another channel, press Tab until you reach the lower edge of its row,
  then press them there.
- **Type a time.** Click a cursor's flag, type another time such as `12.4 ms`, and press Enter. A
  number alone is in the unit you see there.

Escape takes them away, as the × does.

### Over a stretch

To set both at once, drag along the time axis, or hold Shift and drag anywhere in the plot. A stands
where you began and B goes with the pointer, each on an edge if there's one near:

[![The pointer coming onto the time axis, the plot saying "Drag along the time axis, or Shift-drag on the plot, to set A and B", and a drag along the axis with A where it began and B at the pointer, 30 µs apart. Between their flags stand the time from one to the other, Measure, Every pair, the scissors and the ×](img/viewer/span-day.webp)](img/viewer/span-day.mp4)

If you didn't mean to, press Escape before you let go, and the cursors are back where they were.

Right-click between the flags for more: zoom to the stretch, write a note on it if the page takes
notes, or copy a line for a page that shows just that part of your recording.

### From one channel's edge to another's

To see how long a chip takes to answer, or how long a data line is steady before each clock edge,
put cursor A on one edge and B on the other. Press Every pair between their flags, and a list opens
with every such pair in the recording.

You don't need the cursors for it. "Time between two wires" at the foot opens the same list on the row
you pressed last. It starts with the time from one rise to the next, which for a clock is its periods.

The sentence at the top says which edges it times, such as "From REQ ↑ rises to the next ACK ↑
rises". Change any part of it there. A data line can change either way before a clock edge, so choose
"↕ edges" for that one. For the width of a pulse, choose the same wire twice, from its rises to its
falls.

Under it, bars show how the times spread, from the shortest at the left to the longest at the right.
The taller a bar, the more pairs are in it. One pair on its own still has a bar you can see beside
thousands, so the odd one out is easy to spot.

- **Go to one.** Press the shortest, the median, the longest, a bar or a row, and the plot shows that
  pair. The first four go back when you press them again. N and P go through the rows.
- **Set a limit.** Drag the line at the right end over the bars, or type a time on it, such as `10 us`.
  Pairs that last longer turn red. Beside the line stands how many are under it and how many over it.
  Press one of the two to list only those, and that's the red side from then on. So for a setup time,
  which must not be too short, press "3 under". Press it again to list them all. To take the limit
  away, drag it off the right end, or empty it.
- **Put the longest first.** The list is in order of time. The mark beside Copy sorts it by length.
- **Add up what each took.** To see what a chip draws each time it wakes, choose the current as the
  channel beside the pairs, and charge where it says "as it starts". Each pair has its charge, and
  beside their number stands what they come to together. With a limit pressed, that's of those pairs
  alone. The mark beside Copy then also puts the most or the least charge first.
- **Take them with you.** Copy and Download give the pairs listed as a table, with the units in its
  heads.

A pair is an edge of the first kind and the next one of the second, with no other of either in
between. A request that nobody answers before the next request is in no pair, and neither is a
second answer. A line under the figures counts those, and the edges whose partner may be lost in a
gap. Press one of them, and the list has only those edges.

In a long capture, the list has the first 10,000 pairs, the 1,000 longest or shortest, or the 10,000
with the most or the least charge, and says so. The bars, the figures, the limit and the charge beside
the count are of every pair.

Press Every pair again to close the list. If you're merging captures, save the merge first.

### Saving a picture

To show somebody what you see, for example in a forum post, press the recording's name and choose
Save a picture of this window. You get a PNG of the plot with your cursors, the notes and every
track. A [persistence view](#persistence-views) has over it what it's of, how many occurrences it counts
and what its shades stand for. For a picture of another width, use [`tickwave render`](render.md).

To have the window on paper, choose Print there. The sheet has the recording's name, the stretch you see
and the plot, dark on white. With a persistence view open, the stretch is the part of the recording it
looks at, and over the plot you get what it's of, how many occurrences it counts and what its shades
stand for.

In the native viewer, it's under the recording's name too. If the name you give ends in `.svg`, you get an
SVG, which stays sharp at any size. It has all your rows, those you'd have to scroll to as well, folded,
ordered and scaled as you have them. On the page, `tickwave render` is the way to one.

### Sending only a part of it

If one bit of a long recording matters, put cursors A and B on its ends and press the scissors between
their flags. Or right-click between the cursors and choose Save A to B as a recording…. Type a name if
you want another, and Save.

You get a recording of its own, from A to B, with the notes and decoders you have on the screen, even
the ones you haven't saved. A note you're still writing stays out until you add it. When it's done, the
form says how many notes came along and how many lie outside. The recording you have open stays as it
is, and so do the cursors.

[Cutting a part out of a recording](converter.md#cutting-a-part-out-of-a-recording) says what the new
one keeps of the old, and how to do it from the command line.

### Taking it into another program

If you want the capture in another waveform viewer, a simulator or PulseView, choose Export… from the
same menu. It writes a VCD file or a sigrok session, of the whole recording, of what's on screen, or
of what's from A to B. Channels you've hidden stay out, so hide what you don't need first.

Neither format holds all that a recording does. When it's done, the form lists what was left out, and
[Exporting a recording](converter.md#exporting-a-recording) says why.

If the entry is grey, save your capture as a recording first.

## Reading a bus

tickwave reads SWD, JTAG, cJTAG, UART, I2C, SMBus, SPI, serial flash and CAN. [The
decoders](decoders.md) says what each one needs and what it shows. If whoever made the recording added a decoder, its track is
there from the start.

### Adding a decoder

1. Press + Row, under the last row's name, and type part of your bus's name. The list has decoders,
   and stacks of several that build on each other, such as "SWD, ADIv5, MEM-AP". Those that fit your
   channels come first.
2. Choose one, and check that each input is on the right channel. The form starts on the channels
   with matching names. It draws a small trace of each, and its list says how many edges they have.
3. If you have several of the same kind, give it a Name of its own at the top of the form, such as
   Debug console.
4. Press Put it on.

[Getting started](getting-started.md#read-the-bus) has pictures of each step.

To put another decoder on top of one that's there, do the same again. The list then has the ones
that fit, such as "ADIv5 on SWD". If nothing shows, see [My decoder shows
nothing](decoders.md#my-decoder-shows-nothing).

If your bus isn't in the list, you can [load a decoder somebody else
built](decoders.md#a-decoder-somebody-else-built).

### Reading the tracks

Each decoder has a track among the channels, where its wires would be. It starts as one row, which
shows the items that sum up the rest. Press the chevron before its name to open its other rows and
its wires, and press it again to shut them. If your decoders read every channel, the first one is
open from the start, so you still see its wires. This is SWD's open, on the same recording:

![SWD open, zoomed in on the debug port's first read. Its row says "Read DP 0x00: OK, 0x6BA02477". Under it are its wires SWCLK and SWDIO, then the parts, Request, OK and "Data and parity", and the bits, the request as 0xA5 and then the data's. SWDIO is drawn thin where the probe drives it and heavier where the target does, as the key by its name shows](img/viewer/tracks-day.webp)

The rows go from the whole to its parts. A transfer is at the top, what it's made of is under it,
and the bits come last. Each box is an item, with as much of its label as fits.

When a UART's bytes get too narrow for their letters, its row says the lines of text that they spell,
each in one box. Point at the box or click it, and you still get the byte under the pointer. Where the
box is red or orange, as in the table below, it's about the bytes right there.

From far out there's no room for boxes, so a row is shaded where its items are. The darker it is,
the more there are. Click the shading, and the view goes in until you see the boxes.

A box or a stretch can look different from the rest:

| It looks | It means |
|---|---|
| red along its foot, on tickwave's own pages | something went wrong there, and its words say what, such as "No answer from 0x48" |
| outlined in orange, on tickwave's own pages | the item was cut short, or holds something the decoder couldn't know. Select it to see which |
| pale and dashed | the decoder hasn't come this far yet, so the item may still change |
| hatched | nothing is decoded here yet |
| shaded, as the channels are | the recording lost data here |
| shaded from here to the end | the decoder stopped. Point at it to see why |

A line can also be thinner or heavier along the way, by who's driving it. The key by the wire's name
says which is which. That comes from [the sidecar](../../ANNOTATIONS.md#roles), the text file of
notes and decoders beside a recording.

### What an item was

Click a box to select its item, and a card with what it was opens under the rows. Double-click, and
the view zooms to it as well. The item's parts are laid out along the card, each with its value and
its name, and a click on one goes there. Under them are the item's figures, and the items of other
decoders that read it. For an SWD transfer that's ADIv5's register access.

**At the same moment** shows what else went on just then: what each wire did, the analog channels'
values, and what your other decoders found. That's often where the cause of an error is.

Measure puts the cursors on the item's ends. To compare two items, press the pin and select the
second one: the first card stays beside it.

### The lists

The foot has an entry for each decoder, one for all their errors and one for the notes. Two decoders
of one kind each have their first wire's name after it, unless you gave them names of your own. Press
an entry, and its list opens at the time you're looking at:

![The list of what SWD found: 175 transfers, each with its time, such as 377.094557 ms, what it is, such as "Read DP 0x00: OK, 0x6BA02477", and what SWDIO did around it. Over them are the kind to list, all of them or this window's, Set up, Copy and Save](img/viewer/list-day.webp)

Press a row, and the plot goes there. The arrow keys go from row to row, and N and P to the next one
and the one before from anywhere in the view. Each row has a small trace of what one channel did
just then, and what that channel read as the row's item starts. Choose the channel in the list's head.

If that channel is analog, "as it starts" over the figures is a dropdown too. Choose the least, the
most or the mean over each row's own time, or the charge of a current, the energy of a power or the
integral of anything else. That shows you the current during each I2C transfer, say, or the least supply
voltage during each error. What you choose stays as you go from list to list, and Copy and Download give
it as a column.

The last three also have their sum over all the rows, beside their number. Rows that overlap each count
in full. A list of so many items that only the ones in sight are decoded has no sum.

**This window** keeps the list to what you see in the plot, and it follows as you move. A decoder's
list has a dropdown with the kinds of items it finds. An ! marks an item that's outlined in orange.
The errors stand in groups, by what went wrong. Press a group to see only its own.

Some errors aren't: many buses end a read with a NAK, and a probe may ask for chips that aren't
there. Press the crossed-out cross at such a group's end, and you won't be shown those as errors
again until you press it once more. What's left is what you want to look at. Save writes which errors
you expect along with your notes, and the recording opens with them.

The two sheets in the head copy the rows. The arrow into a tray downloads them as tab-separated
text, for a spreadsheet or a script.

A list goes from the first item to the last, even where there are millions. tickwave decodes the ones
around those you see, so if you jump somewhere else, a row may only say about when it is for a moment.
How many stay decoded is one of the [settings](#settings). Copying or downloading a long list takes
longer, and you can press the button again to stop it.

**As text**, in the list of a decoder that reads bytes, joins them into lines. You can read a UART's
console there, or a string that a debugger read from the chip's memory. A byte that doesn't print
shows as in `\x1b`, and one you shouldn't trust is underlined.

Drag the shelf's upper edge to make it taller or shorter. Double-click the edge for its usual
height.

### Finding something

Press / and type. It looks through everything in the capture at once: what each decoder found, the
notes' words and the channels' names. Under the box you see how many of each it found, and you can
press one to see only those. It stops at 10,000.

| Type | To find |
|---|---|
| `0x1A` | that value. If you have values in decimal or binary, type it as you see it |
| `0x1A 0x20` | one right after the other, on the same row of the track |
| `"login"` | the bytes that spell it |
| `Write 0x1A, 3 bytes` | items with that label. The start of a word is enough |
| `dp 0x2BA01477` | an item that says one and then the other |
| `command 0x20:` | 0x20 only right after that word. A comma or a colon anywhere in what you type does this |
| `260.3 ms` | that time. Press Enter to go there |

### Stepping through items

Select an item, and ‹ and › on its card go to the one before and the next one of the same kind,
however far away it is. That's how you get from one error to the next. While it looks, Escape stops
it.

### Changing a decoder's settings

Click the decoder's name, at the left of its track, to open its form:

![SWD's sheet: a field for a name of your own, 191 items decoded, SWCLK and SWDIO each on its channel with a small trace, and its settings with their defaults. Under them are Move up, Move down, Keep it at the top, Hide it and Take it off](img/viewer/dialog-day.webp)

Each setting has its default under it. What they do is under More, with where the decoder's items come
from. A change counts as soon as you make it, and for one you type, once you press Enter or leave the
field. The capture is then decoded again. If the decoder can't take what you typed, the form says why.

The Name at the top is what its row, its count at the foot and its lists call it. Type another at any
time, or empty the field to go back to the decoder's own. The citations of its items stay as they are.

Take it off, in the same form, takes the decoder away, with any that read it.

Your changes last until you reload the page. To keep them, [save the recording or its
sidecar](#keeping-your-notes). If the decoder came with the recording, press "the recording's" at the
top of its form to see what it finds with the settings it came with, and "yours" to go back to your
own. Use the recording's settings, under the recording's name, does that for all of them at once, and
Use my settings brings yours back after that.

### Citing a decoded item

Each item has a citation, such as `swd/transfer/377095057`: the decoder, the kind of item, and the
tick its first bit was read at. A tick is the recording's own unit of time, here 1 ns. To copy
it, right-click the item, on its track, in a list or on its card. The same capture always gives the
same one, so you can use it in a page or a script:

- **In a page**, write it where you'd write a note's id
  ([Elements](../../web/README.md#the-elements)), or take Copy for a page from the same menu. The recording has to come with the decoder in it,
  which it does if you save it with one added.
- **In a link** to the Open page, give it as [`annotation`](#the-open-pages-address).
- **For a name of your own**, [write a note on it](#editing-annotations) and press what it names, under
  More. In a sidecar that's an alias ([Decoded items](../../ANNOTATIONS.md#decoded-items)). It shows with
  the notes, and follows the item.

[`tickwave annotations check --cite`](converter.md#checking-what-a-sidecar-decodes) says whether a
page's citations still hold.

A second decoder of the same sort has a number in its citations, as in `swd-2/transfer/…`.

## Notes

### Reading them

Point at a note for its time and its text, or click its label to go to it and open its card. A short
one also has what its wires and the decoders did at the same moment. For all the notes, press notes
at the foot.

A note can state figures of its own, such as the clock you asked for and the one you got. Its card has
them by name, and you [write them](#editing-annotations) with the note.

‹ and › on a note's card go through the notes of its kind, such as every time the chip said WAIT.

### Editing annotations

On the Open page, you write a note right under the plot, on the card that shows what you select.

1. Select what the note is about: one of the boxes on a decoder's row, and press Note on its card.
   For a stretch of your own, drag along the time axis over it, or click to put cursor A on a single
   point. Then press Note, in the corner. On a phone it's under the recording's name, as Write a
   note.
2. Say what happens there.
3. Press Add the note.

![The Open page while a note is written: cursors A and B are on the two ends of the stretch, "The first read" stands over the plot between them, and on the card under it are the same words, a field for more, the channels it's on, its kind, More, Add the note and Cancel](img/viewer/editor-day.webp)

Cursors A and B are the note's two ends while you write it. Drag them, or type a time on their flags,
and the note goes with them. With B on A it's a single point.

You can also press Note first, with nothing selected and no cursor on the plot. The note has no place
then, so you can write it, but not add it yet. Click the plot where it happens. For a stretch, click
again where it ends, or drag along the time axis.

The other fields are optional. You can say more about it, choose the channels it's on, and give it a
kind, such as fault, so that ‹ and › go from it to the next of its kind. More has the rest:

- **its id** is what a page calls the note by. It follows your words, unless you type one;
- **what it names** is there if you started from a decoder's item. Press it, and the note is a name for
  that item: it has the item's stretch and wires, and its words where you leave yours out;
- **who drives the wires** draws them there in that one's look, from the
  [roles](../../ANNOTATIONS.md#roles) the sidecar has. If the one you mean isn't there, press name one,
  say who it is, and choose how its line is drawn. It goes into the sidecar with the note, and your next
  note has it to choose. To give it another look later, change its `[[role]]` in the sidecar;
- **a figure it measures**, such as a clock's rate, stands under the note where a page shows it;
- **figures of its own** are ones you know, a line each: a name, such as `asked` or `read_data`, and
  what it is, such as 50 MHz. The [sidecar's rules](../../ANNOTATIONS.md#values) say how both are
  written, and a page can draw them in a chart.

Cancel leaves everything as it was. So does Escape, but if you've written something, it asks first.
If you pressed Note first, Escape takes the cursors away and keeps what you wrote. Press it again to
drop the note.

To change a note, click it in the plot, or find it in the notes at the foot, and press the pencil on
its card. The bin beside that takes the note out. A right click on a note has Edit… too, and copies its
id or a phrase that shows it in a page. To change the order they have in the file, choose
Order the notes in the file under the recording's name, and press the arrows beside a note.

Notes that a program wrote can't be changed here, because it would write over them the next time it
runs. Press Note on the card of one, and you write your own beside it.

An agent writes [its notes](converter.md#letting-an-agent-write-notes) once, so the bin on the card
takes one of those out too, from the next recording you save. In a recording you opened from a link, or
with `tickwave open`, it has no bin, because Save writes only your own file there. `tickwave annotations
remove` takes it out of the files.

If a note would break a rule of the sidecar's, the card says which and doesn't take it. The rest of the
file stays as it was, comments and all.

### Keeping your notes

Nothing is kept until you save it, and a reload loses it. While something isn't saved, Save stands
beside the recording's name. What it gives you depends on where the recording came from:

| You opened | Save gives you |
|---|---|
| a capture, or a recording from this computer | one `.tickwave` file with everything in it |
| a link | your notes and decoders in a sidecar, a file of their own |
| [`tickwave open`](converter.md#opening-a-recording) | the sidecar, written beside the recording |

Save also keeps the stretch you have on the screen, the order of the rows and which of them are
hidden, and the recording opens that way for whoever you send it to. For the whole of it, press Home
before you save. To save only those, choose Save how it opens under the recording's name. The page
doesn't ask about them when you leave.

The ▾ beside it has Discard the changes, which puts back what you last saved. For a recording from
this computer it can also save the notes and decoders on their own, for a page that keeps the two
apart. Somebody you send a sidecar to has to open it together with its recording: both files at
once. Notes that programs wrote are in files of their own, which come with the sidecar and go wherever
it does. If agents wrote some of the notes, Save agents' notes too is there as well. Without its tick,
Save leaves them out of the file, and they stay on the page. With Save what was decoded too, the file
also has [its decode record](converter.md#writing-the-decode-into-the-recording), and opens with the
decoding done.

To have one file from a link too, press Send it and Download the file.

## Undo and redo

On the Open page and in the [native viewer](native-viewer.md), Ctrl+Z takes back the last change you made,
and Ctrl+Shift+Z makes it again. On a Mac, it's Cmd. Both are under the recording's name too, where Undo
says what it would take back. That's the way to them on a phone.

When you take a note, a decoder, a row or a channel away, or trim a channel, a line says so for 8
seconds, with Undo beside it. If what comes back lies outside the window, the view goes there.

Undo covers what Save would write: your notes, the decoders and their settings, the errors you expect,
the rows and the persistence views. On a capture, that's also the channels' names and units, which of them
you keep, and how they're moved and trimmed. It leaves alone where you look, the cursors and the
[settings](#settings).

- **One drag is one step**, and so is a run of presses on an arrow key.
- **You can go back past a Save**, to how the recording was when you opened it. When you save a capture
  or a merge, you go on with the recording that Save made, and Undo starts over. It also does when you add
  a recording, and when you add or change a channel worked out from others.
- **In a field, the keys take back what you typed there.** A note you're writing counts once you add it.

## Opening a recording

[The Open page](https://escapement-project.github.io/tickwave/open.html) takes an address, or files
from your computer. Those stay in your browser, and nothing is uploaded.

![The Open page with nothing open. One box, "Drop a capture here", says what it takes, with Choose files and a ▾ beside it. Under it is a field for an address, with one for its sidecar's folded away](img/viewer/open-day.webp)

- **A recording** is tickwave's own file, which ends in `.tickwave`. If it has a sidecar, choose the
  sidecar's `.toml` and `.jsonl` files with it.
- **A capture** is converted into one first: the folder of a Logic 2 export, a sigrok `.sr`, a
  `.vcd` or a `.csv` file. For a folder, use the menu beside Choose files, or drop it on the page.
  You can name its channels, move them and trim them in their rows before you save ([Converting in a
  browser](converter.md#converting-in-a-browser)).
- **A zip** of any of these opens as the files would. The folders in it don't matter, but no two
  files can have the same name. If it holds several recordings, you get a list of them to choose
  from, each with its length and how many channels it has.
- **An address** has to be on a site that lets other sites read its files. GitHub Pages does. The last
  few you opened are under Opened before, which only your browser keeps. Clear the list there forgets
  them.

To open another, press the recording's name and choose Open another…. The one you have stays until
the next one opens. If it came from a list, you get the list again.

To put a second capture on the same time axis as one from your computer, drop it on the view, or
choose Add a recording to this one… at the name. Its notes and decoders come with it. Then [line them
up by hand](converter.md#adding-another-capture). If you opened a recording without its sidecar, choose
Open annotations from a file… there.

## Sending a recording to somebody

Press Send it in the corner, the arrow out of a box. There are two ways:

- **A link to this window** opens the recording at the stretch you have on screen, with A and B where
  you put them. It only works for a recording you opened from an address. Your own notes aren't at
  that address, so they don't go along.
- **The file** has your notes and decoders in it. Whoever you send it to drops it on the Open page.
  It says how many notes go along. To send it without those that agents wrote, take the tick off
  Agents' notes too. Tick What was decoded too for a long capture, and it opens with [the decoding
  done](converter.md#writing-the-decode-into-the-recording). The page decodes all of it first, and then
  says how much that adds to the file.

If you found it in an article, press Open in tickwave there first, or look for Download beside it.

### Sharing a capture on GitHub

GitHub doesn't take `.tickwave` files in an issue or a discussion, but it does take zips of up to 25
MB.

1. Zip the recording, or the capture itself.
2. Attach the zip to the issue.
3. Copy the attachment's address, and post a link to the Open page with that address in it, such as
   `https://escapement-project.github.io/tickwave/open.html?src=https://github.com/user-attachments/files/123/capture.zip`.

Whoever follows the link sees two steps, because GitHub doesn't let another site fetch the file:

![The Open page on a GitHub attachment's address: "Open capture.zip", why it opens in two steps, and the two buttons, Download it from GitHub and Choose the file you downloaded](img/viewer/github-day.webp)

They download the zip and choose it on the page, on a phone too. If the repository is private, they
have to be signed in to GitHub to download it.

### The Open page's address

You can write a link to the Open page by hand. Each part after the first is optional:

| Part | What it gives |
|---|---|
| `?src=` | the recording's address |
| `&annotations=` | its sidecar's address, if that's a file of its own |
| `&annotation=` | the note to open at, by its id, or a decoded item by its [citation](#citing-a-decoded-item) |
| `&window=` | the stretch to open at, as two times: `377.09ms+377.15ms`. Whole numbers without a unit are ticks |
| `&cursors=` | where to put [A, or A and B](#between-two-points), as one or two such times: `377.1ms+377.13ms` |
| `&persistence=` | a [persistence view](#persistence-views) to show, by its id |

If an address in it has an `&`, a `+` or a `#` of its own, encode it (`%26`, `%2B`, `%23`).

## Asking an agent about what you see

Open the recording with [`tickwave open`](converter.md#opening-a-recording), or in [the native
viewer](native-viewer.md). Then an agent on your computer can run `tickwave viewing` to see which
recording you have open, the stretch you selected and what your decoders are set to. So you can
select something and ask "what's happening here?".

It can only look. From the first time a program asks, an eye stays beside the recording's name until
you close the page. Press it, and it says when it was last read. A page on a website tells no
program anything. [Reading what a viewer shows](converter.md#reading-what-a-viewer-shows) has the
command.

It can answer with [a note in the recording](converter.md#letting-an-agent-write-notes), at the place
it's about. Reload the page to see it.

## Persistence views

An oscilloscope's persistence display draws each sweep over the ones before it, so what happens
often is dark and what happens rarely is faint. A persistence view does that with a recording. It
takes every rise of a clock, say, or every transfer, and lays them all over each other. Jitter, a
level that sags now and then, or one late edge in thousands shows at a glance.

### Setting one up

On the Open page, press persistence at the foot, and you have one of the clock's rises. If no channel
looks like a clock, it takes the one with the most edges. The persistence view stands in the plot's
place. Press the same entry again, and the plot is back as you left it.

[![The Open page on the SWD example. A press on persistence at the foot, and SWCLK lies over itself at each of its 7,643 rises, from −0.4 µs to 1.6 µs around them. + Row lays SWDIO under it. Ctrl and the wheel then zoom in about the rise at 0, and SWDIO's changes just after it stand apart. Last, the end of the strip's window comes in to between the two bursts, and the count falls to 3,031](img/viewer/persistence-open-day.webp)](img/viewer/persistence-open-day.mp4)

You choose the rest over the plot:

- **What's laid over the others** is in the sentence at the top left: At every rise of SWCLK. Choose
  its falls or every change, or take another channel, something decoded or a kind of note. The bin
  beside it takes the view away, and Undo brings it back.
- **The rows are the view's own.** + Row under them adds one, and the × beside a name takes that row
  out. Each channel in the list has a small picture of how it looks laid over itself.
- **How much shows around each one** is up to you. Zoom and drag as in the plot, and Home goes back to
  what the view opened with.
- **Where in the recording to look** is the window in the strip. The strip has a mark at each place
  that's laid over the others. Drag an end of the window, and only those inside it count. If A and B are
  set when you open the view, it looks from A to B.

You can also right-click a trace, and choose Lay every rise of SCL over the others. It takes the edge
nearest the pointer, so point at a fall for the falls. On something decoded or on a note, it takes every
one of that kind. On a touch screen, a channel's own menu has the same.

That's how you have a second view beside the first, too. A dropdown before the sentence then chooses which
one shows.

Save puts the views you've changed in the sidecar, with your notes. A view you've only looked at isn't
kept.

### Writing one by hand

A saved persistence view is a table in the recording's [sidecar](../../ANNOTATIONS.md#persistence). You can
write it yourself, and that's the way to have one on a page of your own. This one lays both lines of the
SWD example over each other at every rise of SWCLK:

```toml
[[persistence]]
id = "rises"
label = "SWCLK and SWDIO at each SWCLK rise"
anchor = "SWCLK:rise"
around = "-500ns..1.5us"
traces = [{ channel = "SWCLK" }, { channel = "SWDIO" }]
```

`anchor` is what to line up by, and `around` how much to show before and after it. The anchor can
also be a kind of decoded item, such as `swd/transfer`, or a kind of note. [The sidecar's
doc](../../ANNOTATIONS.md#persistence) has the rest, such as leaving some of them out. Some of that has no
control on the Open page. The sentence then says what else the table does, and it stays as it is while you
change the rest.

A link opens on it with `?persistence=rises`, and a page shows it with the view's
[`persistence`](../../web/README.md#the-elements) attribute. In an article there's nothing to set up: over the
plot are the view's label and its key, and if the sidecar has several, a dropdown to choose which.

### Reading one

![The persistence view of every SWCLK rise in the SWD example, from −0.5 µs to 1.5 µs. SWCLK is low before 0 and high from 0 in every occurrence, and most fall at 0.5 µs. Past that its strokes spread out to 1.4 µs, with a darker one at 1.0 µs, where most rise again. SWDIO holds its two levels, with bands of strokes where it changes, just after 0, 0.5 µs and 1.0 µs. The key over it goes from 1 to 7,643, and the pointer on SWCLK's high level just past 0.5 µs reads "+509 ns from the anchor · 296 of 7,643 occurrences, 3.9 %"](img/viewer/persistence-day.webp)

Each thing that's laid over the others is an occurrence, here one of 7,643 rises. Time counts from
the anchor, at 0. The darker a trace is, the more of the occurrences pass there. Point at it for how
many: here 296 of them were still high 509 ns after the rise. The shade is on a log scale, so a
single one still shows.

It fills in from the start of the recording, and the key over the plot counts up as it goes. If it
lines up by decoded items, it waits for the decoder first. If a trace shares a row with others, the
key says which is which.

You move, zoom and measure as in the plot, with times from the anchor. Drag along the axis, or hold Shift
and drag over the rows, and A and B are its two ends. Cursors stay where you put them and don't go to an
edge.

## Rows and their scales

### Row heights

Drag a row's lower edge, at the names, to make it taller or shorter. Double-click the edge for its
usual height. On a touch screen, press the row's name and choose Taller or Shorter. The rows share the
height there is until you do, a digital row up to 84 pixels.

### An analog channel's scale

You can zoom and move an analog row's values by the scale at its left:

- **Zoom the values.** Turn the wheel over the scale. In an article, hold Ctrl (Cmd on a Mac) as
  well. On a touch screen, put two fingers on the row, one above the other, and spread them.
- **Move them.** Drag the scale up or down. Once you've zoomed in, dragging the trace moves them
  too. On a touch screen, move two fingers up or down the row.
- **Fit them.** Double-click the scale to fit it to what's in view. On a phone, tap the figures at the
  end of the name's line, and tap them again to go back.

You can have them always fitted to what's in view, in the [settings](#settings), and so can a page that
shows a recording. Then you can't move them.

### Channels in one row

Several analog channels can share a row, as on an oscilloscope. On the Open page and in the [native
viewer](native-viewer.md), take a row by the grip before its name and let it go over the middle of
another. Channels in the same unit share a scale, and others keep their own. Press × after a name to give
that channel its row back. A right click on a row does both too, and so does the sheet that its name
opens. On a touch screen, that sheet is the way to do it.

Here three supply rails share a scale, and a load's current and power share a row, each with a scale
of its own:

![overlaid.tickwave on the Open page with its sidecar. The Rails row has V5 solid, V3 and V1 dashed, on one scale from 1 V to 6 V, and beside it each one's name after its line. The row under it has I, whose scale to 150 mA is at its left, and P, whose scale to 400 mW is at its right. EN has a row of its own. The pointer is on the rails while the load is on, and the box there gives V5, V3 and V1, a line each](img/viewer/overlaid-day.webp)

The names at the left say which line is which. Point at the row, and you get every channel's value
there. If each has a scale of its own, the first one's is beside the row and the second one's at its
right end. In a row of three or more, press a name to see that one's scale there. One gesture on the
scale moves them all, and a double click fits each to what's in view.

Save keeps your rows in the sidecar. [Overlays](../../ANNOTATIONS.md#overlays) says how to write one
by hand, with a name for the row and a look for each line.

### A digital channel from an analog one

A decoder takes digital channels, and so does a list of edges. If you recorded a line as an analog
channel only, you can make a digital one from it. You set two levels: the new channel goes high when the
trace gets up to one, and low when it gets down to the other. Noise between the two changes nothing. On
the Open page and in the [native viewer](native-viewer.md):

1. Right-click the trace, and choose Digital from V…, where V is your channel. On a touch screen it's in
   the sheet that the row's name opens. You can also press + Row, then A channel worked out from others…,
   and choose Digital.
2. The two levels are now on the trace, a third and two thirds of the way between its low voltage and its
   high one. Drag them, or type them in the fields under the trace. The row there is what you get, and it
   says how many edges that makes in the whole recording. If noise or a small pulse gives you edges you
   don't want, move the levels further apart.
3. Point at an edge for the sample that made it, with its time and its value.
4. Type a name over the one that's there, and press Add the row. To leave it all as it was, press Escape.

If you want one level alone, drag the two together. Drag up from there to take the high one away again,
or down for the low one.

The new channel is one like any other: put a decoder on it, measure it, list its pulses. Your analog
channel stays as it was recorded. Press the new one's name to see the levels it was made at. There, Change
its levels… brings them back on the trace, and Take it out removes the channel. In a capture that you
haven't saved yet, that's Remove. The converter can [make one too](converter.md#a-digital-channel-from-an-analog-one),
and its docs say how exact the edges are.

## Settings

On the Open page, press Ctrl+, or choose Settings… under the recording's name. What you change there
takes effect as you press it, and your browser remembers it for the next recording you open.

| Setting | What you can choose |
|---|---|
| The wheel | whether it zooms in time over the rows, or scrolls them. A phone doesn't have this one |
| Decoded values | hex, decimal or binary. An error keeps the words its decoder has for it, the bytes at the end of a transfer's line stay hex, and a count or a length is always decimal |
| Analog rows | whether each has its whole scale at first, or always fits what's in view |
| Memory for decoded items | how much of a long list stays decoded, from 40 MB to 2.4 GB. A megabyte is about 1,000 items |

A list with more in it than the memory holds keeps what's around the part on the screen. If you go far
from there, you wait a moment while the rest is decoded. The drawing over the slider shows which part of
the list stays decoded, and the line under it says how much of it.

## Keys

For the plot's keys, click in the plot first, or press Tab until you get to it. With Tab, it shows
the main ones for a few seconds. The browser keeps any key you press with Alt, Ctrl or Cmd, except
Ctrl+, and the two for [undo and redo](#undo-and-redo) on the Open page.

| In | Key | What it does |
|---|---|---|
| The plot | ← → | move by an eighth of what's shown, or by half with Shift |
| The plot | ↑ ↓, + − | zoom in, zoom out |
| The plot | Home | show the whole capture, and all of every scale |
| The plot | Backspace | go back to what you saw before, or forward again with Shift |
| The plot | Enter | place cursors A and B in the middle. If there's a decoder, select the item at cursor A |
| The plot | Shift+Enter | place cursor B in the middle, or A if there's none |
| The plot | . , | take cursor A to the next edge, or the one before |
| The plot | > < | take cursor B to the next edge, or the one before |
| The plot | Escape | take the cursors away |
| The strip | ← → | move by a tenth of what's shown, or by all of it with Shift |
| The strip | Home, End | go to the start of the capture, the end |
| The strip | + − | zoom in, zoom out |
| An end of what's kept of a capture | ← → | cut more off, or less, faster with Shift |
| An end of what's kept of a capture | Home, End | cut nothing off at that end |
| An end of what's kept of a capture | Escape | take back the last trim |
| A cursor's flag | Enter, Escape | go to the time typed; put the old one back |
| A row's lower edge | ↑ ↓ | make the row shorter or taller, faster with Shift |
| A row's lower edge | Home, End | the least height, the greatest |
| A row's lower edge | Enter | the usual height |
| A row's lower edge | . , > < | take a cursor along that row's edges |
| A level of a new digital channel | ↑ ↓, Page Up, Page Down | move the level, ten times as far with Page Up and Page Down |
| A level of a new digital channel | Escape | put the levels away, and add nothing |
| An analog scale | ↑ ↓, + − | move the values, faster with Shift; zoom them |
| An analog scale | Enter, Home | fit what's in view; show the whole range |
| A decoder's name | Enter | open its settings |
| The dots before a row's name | ↑ ↓ | move the row |
| Anywhere in the view | M | show what each channel does from A to B, or reads at A alone, or put the list away |
| Anywhere in the view | E | show every pair of edges like A and B's, or put them away |
| Anywhere in the view | / | open the find |
| Anywhere on the Open page but a field | Ctrl+Z, Ctrl+Shift+Z | take back the last change, or make it again |
| Anywhere on the Open page | Ctrl+, | open the [settings](#settings), or shut them |
| Anywhere in the view | N, P | go to the next row of the open list, or the one before. Without a list, to the item, note or pair after the one selected |
| A list | ↑ ↓, Page Up, Page Down, Home, End | go through the rows |
| A list | Enter | go to the row in the plot |
| An item's card | ← →, Home, End | go through its parts |
| The find's box | Escape | empty it, then go back to the plot |
| The limit | ↑ ↓ | make it a little longer or shorter |
| The limit | Enter, Escape | take the time typed; put the old one back |
| The shelf's upper edge | ↑ ↓, Enter | make it taller or shorter; its usual height |
| A menu | ↑ ↓, Home, End, Enter | go through it; choose |
| A menu, a list or an item's details | Escape | close it, or go back to the plot |
| A decoder's form | Enter in a field | save |
| A decoder's form | Escape | cancel |

A persistence view takes the plot's keys too, but no key takes its cursors along edges.

## How exact a reading is

tickwave shows no more digits than the recording has. These are the cases where a figure is less
exact than it looks, or comes with a condition:

- **Several edges in a pixel, zoomed far out.** The count and the time high come as a range, because
  they come from a summary of the recording. That has the count to within about 19%, and the time
  high to a fourteenth. Zoom in, and both are exact.
- **A clock's rate over a stretch** is the mean of its periods, with the pauses left out. If a
  stretch has more than 2,097,152 different periods, the pauses count too, and the clock's tip says
  so.
- **An analog value** reads to one step of the instrument that measured it. If the capture doesn't
  say what a step is, it reads to four figures ([Analog channels](converter.md#analog-channels)).
- **A merged recording.** Two instruments' clocks drift apart, so their channels only line up as
  well as you lined them up ([Merging recordings](converter.md#merging-recordings)). In the list of
  pairs, a time between the two reads to the coarser one's tick. A cursor belongs to no channel, so
  its flag reads to the finer one's, and the last digits can be more than the coarser one knew.
- **A Logic 2 export of version 0** doesn't say how fast its digital channels were sampled, so
  tickwave works it out from the edges. With few edges that can come out too slow. If you know the
  rate, type it under Sample rate when you open the export ([The sample
  rate](converter.md#the-sample-rate)).
- **A decoded item that's pale and dashed** isn't final. The decoder started in the middle to show
  you something, and hasn't come this far from the start.
- **A persistence view, zoomed out.** Once an occurrence has more than 64 edges or samples in a
  pixel's width, it's drawn from the summary too, and the count at a pixel is approximate.

## When a recording won't open or convert

If it opened, but a decoder has nothing to show, see [My decoder shows
nothing](decoders.md#my-decoder-shows-nothing).

From an address:

- **"… didn't send the recording. Its server may not let other sites read its files"** Download the
  file and open it from your computer. If the site is yours, have it send the header
  `Access-Control-Allow-Origin`, as GitHub Pages does.
- **"There's no file at …: the server answered 404."** Check the address.
- **"… doesn't end in .tickwave."** Give the recording's own address, not its sidecar's or a page's.
  A capture has to be on your computer to be converted.
- **"… changed on the server while it was read: reload the page"** Somebody put another recording in
  its place. Reload the page.

From your computer:

- **"tickwave doesn't read Logic 2's own .sal files."** Export the raw data from Logic 2, in the
  binary format, and open the folder it writes. The page shows where to click.
- **"tickwave doesn't read DSView's own .dsl files."** Open it in DSView, choose File, then Export,
  and open the CSV or VCD file it writes.
- **"There's nothing here to open or convert."** It isn't a kind of file tickwave reads. [Opening a
  recording](#opening-a-recording) has the list.
- **"… isn't a tickwave recording."** The name ends in `.tickwave`, but the file is something else.
  If it came from a link, you may have saved the web page in place of the file.
- **"… is a tickwave recording cut off before its end, or still being written."** If it's still
  being written, wait, or open it in the [native
  viewer](native-viewer.md#a-recording-thats-still-being-written), which shows it as it grows. Otherwise
  the program that wrote it stopped early. Press Repair a copy, and you download a finished recording
  of what there is, such as `capture-repaired.tickwave`, which also opens. Yours stays as it is. The
  command [`tickwave repair`](converter.md#repairing-a-recording) makes the same copy.
- **"… It can't be repaired: …"** The page then says why. Often the file stops before the first of
  its data was written, so there's nothing to save. If the recording was cut, moved or merged, make
  it again from its captures.
- **"… couldn't be unzipped"** Two files in the zip have the same name, or it has a password, or
  it's compressed in an unusual way. The page says which. Zip the files again.

When some of it is missing:

- **"Left out: …: its samples do not lie evenly in time"** A column of the CSV file only has a row
  where its value changed, or has rows missing. Export it with every sample.
- **"Left out: …"** or **"… couldn't be read"**, with a row and a column. The CSV file has something
  there that isn't a time, a level or a number. [From a CSV file](converter.md#from-a-csv-file) says
  how a table has to look.
- **"Left out: …: a sidecar opens only with the recording it names"** You chose a sidecar with a
  capture. Open it with the recording it was made for.
- **"In …-repaired.tickwave: left out what the bundled hand-written file holds: …"** The recording you
  repaired had notes of yours saved in it, and the copy doesn't have them. The line lists them, so you
  can write them again.
- **"The sidecar has problems, so the recording shows without what breaks a rule:"** The list under
  it says what to mend. If it says the sidecar is for another recording, you have the wrong one of
  the two. If you're writing the sidecar yourself, its `recording_id` is the Content id, which the
  recording's name has under All details.
- **"decode … does not bind: …"** The sidecar asks for a decoder that this tickwave doesn't have, or
  gives it a setting it doesn't take. A newer tickwave may have it. The other decoders carry on.
- **A row says "unavailable to this version".** A newer tool wrote that channel. Open it in a newer
  tickwave.
- **"persistence "…": the sidecar has no [[persistence]] table "…""** The link names a persistence
  view that the sidecar doesn't have. The entry at the foot goes to those it does.
- **"The decoders' change can't go into the sidecar: …"** You see the change, but it won't be saved.
  The rest of the line says why. Change the sidecar's `[[decode]]` tables by hand
  ([Decoding](../../ANNOTATIONS.md#decoding)).

## How it works inside

You don't need any of this to use the viewer.

**The shade of a crowded row** gives the rate in edges a second. It's faintest at one a second or
fewer, darkest at 100 million, and goes up by the same step for every tenfold in between. The lines
at the top and the bottom of the shade say where the channel spent its time: the darker of the two
is the level it was at for longer.

**How a scale starts.** An analog row starts with its channel's least value at the bottom and its
greatest at the top, rounded out to the instrument's steps. You can zoom in as far as four of those
steps.

**How a view decodes.** A decoder has to start at the beginning, because what a bit means can depend
on one long before it. So a view decodes the whole recording from its start, and draws the part on
your screen ahead of that, pale and dashed. If the recording has a decode record, a copy of what the
decoders found, there's nothing to wait for. A decoder's name says when it hasn't, as you point at
it, and how far the decoder has come. For a long capture, write one [with the
command](converter.md#writing-the-decode-into-the-recording), or tick What was decoded too in [Send
it](#sending-a-recording-to-somebody).

## Where next

- [The decoders](decoders.md): what each one needs, and what it shows.
- [The native viewer](native-viewer.md): the same viewer as a program of its own.
- [The converter](converter.md): converting captures, and everything the command does.
- [Rendering a figure](render.md): a part of a recording as an SVG or a PNG.
- [Elements](../../web/README.md#the-elements): a recording in your own page.
- [A worked example](worked-example.md): a measurement from a published recording, put in a page's
  text.
