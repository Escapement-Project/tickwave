# Changelog

## Unreleased

`tickwave render` draws what a view shows. The time axis is over the rows, and a decoder has one row
under its wires, where every row of every decoder stood at the figure's foot. What went wrong is red,
in words where they fit. `--unfold i2c` draws all of a decoder's rows and its bits, and `--unfold all`
those of every one. `--cursor 377.2ms` marks a time, and given twice, how long it is from one to the
other. A picture of one decoded item has that item's row and bits, and leaves the other decoders on
its wires out. A wire is drawn in the look your notes give whoever drives it, with a key under its
name. For Rust hosts, `Ask::unfold` and `Ask::cursors` are new, and so are `Ask::wires`, `Ask::names`,
`Ask::heights`, `Ask::ranges`, `Ask::says` and `Decode::expect`, for a viewer that draws its own rows with it.

In the native viewer, a decoder's wires stand in the decoder's own order, such as SCK, CS, MOSI and MISO,
as they do in the web viewer. They were in the order of their names.

In an article, an open view is for reading. It has the rows of what the page cites on a time axis, and
when you press an item or a note, a card under them says what it was. The view is as tall as those two,
where it was up to 540 px. If a decoder found errors, their count stands at the left of the axis, and a
press on it goes to the first. The lists, the find, Measure, notes of your own and the settings are on
the Open page: press **Open in tickwave** beside the recording's name, and the same stretch opens there
in a new tab, with the same item selected.

For pages that embed a view, `shaping` brings all of the Open page's tools. `errors-button` and
`open-page-button` are new parts, and a view without `shaping` has no `strip`, `foot`, `list`, `add-row`,
`row-grip` or `row-handle`. `wheel="zoom"` only says what the wheel does now, and `download` only adds
Download. A cited note opens its card, as an item does. What a citation shows comes into sight with its
whole card, clear of a header of the page's own that `--tickwave-toolbar-top` leaves room for. Decoders
that a page gives a recording with none as it opens the view stay when the notes are read again. They
were lost then.

For Rust hosts, an egui app can put a recording into its own text, as a web page does. With the
`article` feature of `escapement-tickwave-egui`, `Article::open` takes a finished recording, `Article::show`
draws the view for reading, `Article::link` has a phrase of the text lead to a note or a decoded item, with
a small figure of it when you point at it, and `Article::figure` puts that figure in the text.

A citation opens its preview when you point at it, and not when the page scrolls it under a mouse at
rest, as it does when another citation has just opened a view.

A link to the Open page with both `window` and `annotation` opens on that window. It went to the item's
own.

In the web viewer, press a part on an item's card, and its bits hang from that part. On a phone, the
last part goes with the others as you scroll them, and an edge that has more behind it fades. So does
Measure's table. At the foot, names that don't fit beside their counts stand under them, where all of
them went at once.

Send on the Open page gives a link to the stretch on screen, or the file to download, and says what
goes along with each. Share gave the address the page was opened with.

`tickwave convert csv` converts a table of text with a column of times, as oscilloscopes, Logic 2
and many other tools export. A column of 0s, 1s and Xs is a digital channel, and one of other
numbers at even times an analog channel, with its values as they're written. A table that can't be
read is refused with the row and column that stopped it, and a column that can't be a channel, such
as one with uneven times, is left out by its name. A column that leaves a cell empty where its level
didn't change holds its last one to the end of the table. One that has every cell up to some row and
none after it ends there, and a warning says when. `tickwave verify --against` checks a recording
against the table. For Rust hosts, `import::csv` reads one, and `capture::Capture` has a variant for
it.

Both viewers open CSV files. Choose or drop one, and it converts first, as a VCD file does. A table
that can't be read says which row and column stopped it, and each column left out is named, with why.

A time before the start can be written as `--from -1ms` in every command. `decode`, `open`, and the
`--keep` of `convert` and `merge` took it with an equals sign only.

Every command exits with status 5 if the recording has no channel by a name you gave, so a script can
tell a wrong name from a broken file. `render`, `decode`, `convert` and `merge` exited with 1. For
Rust hosts, `no_channel` on the errors of `import::convert` and `import::merge` says the same.

`tickwave export` writes a recording as a VCD, for a simulator or another tool that reads one. Wires
are `x` and reals `nan` where samples were lost. `--channel` and `--window` pick a part, which keeps
the recording's times. For Rust hosts, `import::export_vcd` writes one.

`tickwave export` writes a sigrok session file too, for PulseView and sigrok-cli. It takes the lowest
rate that has a sample at every edge, or the one you give with `--rate`, and says what fell between
two samples. For Rust hosts, `import::export_sr` writes one.

Both viewers export too: Export… in the web view's ⋯ menu, or Export as VCD or sigrok… under the
recording's name in the native viewer. Choose the format, and the whole recording, what's on screen or what's from A to B.

The web viewer saves a part of a recording as a recording of its own, as `tickwave trim` does. Put
cursors A and B on its ends and press the scissors between their flags. It has the notes and decoders
from A to B, even those you haven't saved, and the form says how many notes came along.

What was left out of a capture shows under its rows in both viewers. A capture you add to a merge says
what was left out of it too.

On the Open page, the notes, decoders, overlays and persistence views on a recording go along when you
add another to it, even those you haven't saved, and are in the merged recording that Save writes. The
page used to ask whether to lose them.

For Rust hosts, `repair::mend` in `escapement-tickwave-import` finishes a cut-off recording from anything
that reads and seeks, and leaves writing the copy to you. What `Repaired` and `Recut` said of the
annotations and the operands is in their `rewritten`, and its `lines` says it in words.

Drop a DSView `.dsl` file on either viewer, or give it to a command, and it says how to export one
that tickwave reads, or what to ask whoever sent it for.

The Open page has one place to drop a capture or choose it, with an address and two examples under it,
each drawn small with its length and channels. Open another… under a recording's name shows the same
place over the recording, which stays as it is, with your notes and your place in it, until the next one
opens. Escape goes back to it.

What can't be opened says why in that place, and for Logic 2's own `.sal` file the clicks that export it
are drawn, with a button for the folder they write. A large file says that it's being read, and Cancel
stops that.

The Open page draws what is left of a recording that was cut off, and says how far it goes. Press Repair a
copy, and you download the copy that `tickwave repair` makes, which also opens. One at an address is
downloaded whole only then. If it can't be repaired, the page says why.

A folder or a `.zip` with several recordings lists them, each with a small trace, its length and how many
channels it has. Open another… shows the list again.

The Open page lists the last few recordings you opened from an address, each with a small trace. Only your
browser keeps that list, and Clear the list forgets it.

A file dropped on a recording that you opened from an address opens. Nothing happened before.

On the Open page, a recording takes the whole window once it's open. The corner at the upper left has
its name, which drops down what the recording is and what you can do with it, Save while something
isn't saved, and Send. The notes' editor opens beside the plot, under it on a phone, and rows that
don't fit scroll.

On the Open page, you set up a capture in its rows. Each has a box to take the channel or leave it
out, the name it gets, its unit and how many edges it has, and a channel you leave out goes pale.
The list of channels beside the plot is gone. Press a channel's own name to move it or cut it to an
exact time.

Cut a capture by the bars at the two ends of the strip, or type a time over the one that stands
there. What goes is hatched. They catch on edges, and Escape takes the last cut back.

Type the name to save under beside Save. The title, the block size and facts of your own are under
the ▾ there. If Save refuses one of those, it opens at the field.

On a phone, a page with an unsaved capture no longer slides sideways: the bar that trims a channel's
end stays on the screen.

In the web viewer, a decoder's track stands among the channels and takes its wires in, where it was
under all of them. It starts as one row, and the chevron before its name opens its other rows and its
wires. The first one starts open if the decoders read every channel, as you'd see no trace otherwise.
Drag any row by the dots before its name, or press the arrow keys on them, to put it elsewhere.
Each row says at the right of its name what it reads at the pointer, or at the item you've selected.
The time axis and the notes are over the rows, and stay in sight while the rows scroll.

In the web viewer, a strip over the time axis has the whole recording, with what's on screen as a
raised piece of it. Drag that piece to move, drag an end of it to zoom, or press elsewhere on the strip
to go there. It shows how much happens on the digital channels, with the first analog channel above
them, and marks your cursors and the item selected.

An empty tab of the native viewer has one place to drop a capture or choose it, with an address and two
examples under it, as on the Open page. What you opened last is there with its channels drawn small, its
length and how many it has. For Rust hosts, `SmallRecording` draws a whole recording so, for a list of
them, and can be kept as bytes.

A file that the native viewer can't open gets a tab that says why, with a way back to the recording you had
open. For Logic 2's own `.sal` file, it draws the clicks that export it, as the Open page does. If a
recording was cut off before anything in it was whole, it says that it can't be repaired. For one at an
address or in a zip, it says to download or unzip it first, and then press Repair a copy.

In the native viewer, a folder or a `.zip` with several recordings gives you a list with each one's channels
drawn small, its length and how many it has. The one you choose opens in the same tab, and the bar over it
is gone. Under its name is the way back to the list.

Beside the strip, two arrows go back to what was on screen before and forward again, as Backspace and
Shift+Backspace do. The button after them shows the whole capture, and Fit the whole capture is gone
from the ⋯ menu.

In the web viewer, the flags of cursors A and B have their times on them, and the time between them
stands between the two. Press a flag and type another time, such as "5.2 ms", where the readout under
the plot took it before. A cursor that's out of sight leaves its flag at that edge, and a press on it
brings the cursor into view.

In the web viewer, a drag along the time axis sets cursors A and B, where it made a selection beside
them. What took the selection takes A to B: a note, an export, a trim. Beside the flags is what
you can do with it: measure it, find every pair of edges like its two, keep only that much of a
capture, or take A and B away. M and E do the first two. A right click there zooms to it, starts a
note, or copies it for a page. "Trim every channel to the selection" is gone from the menu beside Save,
as the scissors between the flags do it, and put it back when pressed again.

In the web viewer, Every pair lists the pairs of edges like A and B's, each with how long it lasts and
a small trace of both wires, and bars over them show how those times spread. Drag a line over the bars
to set a limit: how many are under it and how many over it stand beside the line. Press either to list
those, and they turn red. A press on a bar, a row, or the shortest, the median or the longest goes to
that pair, and the cursors stay where they are. "Time between two wires" at the foot opens the same
list without cursors, on any two wires or on one, for a clock's periods. Copy and Download take the
table.

An open view has no toolbar. The corner at its upper left has the way back and the whole recording, and
on the Open page Note. What the decode record gives of a decoder shows as you point at the decoder's
name.

For pages that style the element, the parts `toolbar`, `toolbar-menu-button`, `toolbar-menu` and
`record-line` are gone, and `corner`, `corner-menu-button`, `corner-menu`, `note-button` and
`keys-dialog` are new. `--tickwave-toolbar-top` says how far under the window's top the strip stops.

The stepper is gone from the web viewer's toolbar, with its dropdown of kinds. N and P, and the arrows
on the card of what's selected, go to the one before and the one after.

In the web viewer, Measure lists what every channel does from A to B, with its trace there at the end
of its row. The figures are those the readout under the plot had, and a digital channel's rises too.
Press the least, the greatest, the shortest or the longest to see where it is, and "rises" to count
from fall to fall instead. Copy and Download take the table with its units in the heads. With one
cursor, the list has every channel's value there and the pulse it's in.

While you trim a channel in the web viewer, the end you drag says what the channel keeps, as "1.200 ms
to 3.400 ms".

For pages that embed a view, `selection` is what's from A to B, and can be set. `tickwave-select` fires
where a drag or `selection` sets both. A drag along the time axis moves cursors that were there, and
fires `tickwave-cursor` as it goes. The `channel` of a `tickwave-shape` is null where every channel was
trimmed at once. `cursor-tools`, `cursor-tool`, `measure`, `spread`, `limit` and `trim-dialog` are new
parts, and `steps` and `pairs-button` are gone, as are `readout` and `clear-button` but in a
persistence view.

In the web viewer, a decoder's row shows its errors, whose own rows are shut away at first. The transfer
that nobody answered is marked in red and says "No answer from 0x48". The strip marks every error of
the capture along its foot, wherever you are in it.

For pages that style the parts, `strip` and `cursor-flag` are new, and `cursor-time` is the time on a
flag. `--fault-ink` and `--fault-fill` colour an error's words and its marks, `--attention-ink` unless
a page sets them.

An analog row's scale in the web viewer holds still, with the greatest and the least of the whole
recording at the row's edge. Press it to fit the row to what's on screen, and again to go back.

A view that a page opens on a decoded item shows that item's row, its bits and the wires its decoder
reads, with one line that opens the rest.

In the web viewer, a line at the foot says what the recording holds: how many errors, what each
decoder found, and how many notes. Press one, and its list opens over the foot at the time you're
looking at, with a small trace beside each row of what a channel did just then. Press it again and the
list shuts. These lists take the place of the panel and its button. Errors stand in groups by what
went wrong, a UART's list has its text, and any list can keep to what's on screen. A list has all
a decoder found, however much that is: of a long one only the rows around those you see are decoded.
Copy and Download still give every row.

In the web viewer, press `/` to find something. It looks through every decoder's items, the notes and
the channels' names at once, and takes a time such as "260.3 ms". N and P go to the next row of the open
list and the one before.

What the web viewer measured under the rows opens over the foot too, so the rows have that room. What
you select opens beside the list, or in its place on a phone.

On the Open page, + Row has every row you can add: hidden channels, decoders, with those that fit your
channels first, a channel worked out from others, another capture, and a decoder from a module. A
decoder's form drops down at its name. It draws a small trace beside each wire, and a change counts as
soon as you make it, so Save, Cancel and Reset are gone from it. Switch between the recording's settings
and yours at its top. Give a decoder a name of its own there too, such as Debug console, as you add it or
at any time after.

Work out a current, a power or a difference with the result drawn as you type, over the whole capture and
with its smallest and largest value, before you add it. You can add one to a recording you've already
saved, too, and take it out again. The view and your notes stay as they were, and Save writes the
recording with the new channel in it. One at an address is downloaded for that, all of it.

A second capture comes in under a line with its name. Drag the line to line it up, type the time in it,
fold its rows away, or take it out there. When it catches on an edge, it says which two met, such as
PGOOD ↑ on nRESET ↑. Shape again keeps each capture's alignment, where all but the first one's were
lost.

Keep a channel or a decoder at the top, and it stays in sight while the other rows scroll. Hide one you
don't need. A decoder goes on decoding while it's hidden, and Save keeps it that way. Both are at the
row's name and on a right click, with Move up and Move down. A right click on a decoder also has its
settings, its list and Take it off. On a channel it fits its values to the window or renames it, and on a
note it copies its id or a phrase that shows it in a page.

For a recording from your computer, Open annotations from a file… under its name takes a sidecar you left
out.

In the web viewer, what you select opens as a card. Its parts are laid out in order, joined to their
place on the plot. On the Open page, what the wires, the analog channels and the other decoders did at
the same moment is under them, and from the card you step to the next item, put A and B on its ends, or
pin it beside the one you select next. A right click on an item copies its value, its citation or a phrase
for a page, and on the Open page starts a note on it.

On the Open page, you write a note on that card, under the plot. Press Note on what you've selected, and
the note starts with its stretch and its wires. Cursors A and B are the note's ends while you write, so
you drag them to move it, and it shows over the plot as you type. The pencil on a note's card changes it
and the bin takes it out. The form beside the plot is gone, and its list of the notes stays under Edit
annotations.

On the Open page, a short note's card shows what its wires, the analog channels and the decoders did at
the same moment, as an item's does.

A note's card lists the figures the note states in its `values`, by name. You write them with the note, under
More: a name and what it is, such as the clock you asked for.

If none of the sidecar's roles drives the wires where your note is, add one there. Press name one, say who
it is, and choose how its line is drawn. The wire is drawn that way at once, and the role goes into the
sidecar with the note.

In the web viewer, say which errors you expect, such as the NAKs of a bus scan, with the crossed-out
cross at their group's end or with a right click on one. They don't count as errors then, so the ones
that matter stand out. Save keeps them in the recording, and every page that shows it counts them apart
as it opens.

For pages that style the parts, `foot`, `foot-button`, `shelf`, `list`, `list-kinds`, `list-rows`,
`details`, `kept`, `context-menu`, `add-row`, `rows-below` and `channel-dialog` are new, and
`decoder-dialog` drops down at what opened it, where it was a `<dialog>` over the page. `panel`,
`panel-bar`, `panel-body`, `list-picker-button`, `list-picker`, `picker-button`, `picker`, and the
`list-`, `text-` and `selected-` menus with their buttons are gone, and so are `--tickwave-panel-lines`
and `--tickwave-panel-beside`.

A decoder is removed in its own dialog, where its track's ⋯ menu did it. For pages that style the
parts, `track-menu-button` and `track-menu` are gone, and `row-name`, `row-grip`, `fold-button` and
`row-reading` are new.

In a page that gives a view a height, digital rows share what is left over, up to 84 px each, and
analog rows up to 320 px. Drag a row's edge, and the rows over it stay as they are. A persistence
view fills the height too. Under the rows, a click places a cursor and a drag moves along time, as
on them.

In the native viewer, the empty part of the plot under the rows works as the rows do: the wheel zooms,
a drag moves along time, and a click places a cursor. For Rust hosts, `Graph::reaches` says how much
room there is.

In the native viewer, digital rows share the height that's left over, up to 84 px each, and a row's
wave grows with it, where it stayed small in a tall row. For Rust hosts, `Graph::lanes_fill` gives
the lanes a height to grow into.

`tickwave viewing` tells a program on your computer, such as a coding agent, what the viewer you
have open shows, in the native viewer and on the pages of `tickwave open`. It gives the recording,
the window, what you selected, the cursors, the channels, and the decoders with the settings they
run with, saved or not, as tables that `tickwave decode --recipe` takes. It only reads. Once a
program has asked, an eye beside the recording's name says so.

`tickwave look` says what each channel of a capture does and what stands out, for a first look at one
you don't know: its edges, the lengths of its pulses, its bursts or levels, which channel follows
which, and what's unlike the rest, with the channels whose edges are beside it. Where a line reads as
UART, SWD, I2C or CAN, it gives the command that decodes it. `--json` gives the same to a script, and
ANSWERS.md says what each key is, for `edges` and `measure` too.

`tickwave look works.vcd --against fails.vcd` says what differs between two captures, such as those of a
board that works and one that doesn't: how long one edge comes after another, what a bus answers, how
fast a clock runs, and what one channel does in only one of them. On I2C it says whether a repeated START
or a STOP ends a transfer, and of a clock how long it waits between two bytes. The bytes themselves
aren't compared, and it gives the commands that read them.

`tickwave edges` lists the edges of the channels you name, each with its time and how long the channel
had been still before it. Lost samples are in the list too, and no time is given across them. It lists
the first 40 rows and says how many there are, and `--json` has them all. `--level-of` adds what other
channels had just before each edge: a digital one its level, an analog one its value.

Captures convert faster: a CSV of 16 digital channels in a sixth of the time. `tickwave look` takes about
a third of the time it did, `--against` a fifth, and a question about a raw capture converts it at zstd's
fastest level, as the result is thrown away. An analog channel you didn't ask `look` about isn't read.

In the web viewer, moving the pointer or a cursor over a capture of many channels takes a quarter of the
time, so the plot keeps up on a slow computer.

In a table with tabs between its cells, an empty cell before one in quotes keeps its column. The columns
after it were read one to the left.

`tickwave measure` times a clock's periods, how long after one channel's edges another's come, and how
long an analog channel takes from one value to another. It gives the shortest, the median, the longest
and the mean, says so where no one of them stands for the rest, and lists each length with where it first
comes. `--level-of BUSY` has them in two rows, those that begin with BUSY low and those with it high.
`tickwave viewing` ends with the commands that ask more of what you've selected.

`tickwave render --lengths LOG` draws a row under a channel with a dot for each of its pulses: where it
starts, and how long it lasts. In a long capture of a busy line, a single bad pulse stands out in
orange, with how long it is beside it. `tickwave look` suggests that picture where a channel's pulses
stand out. In both viewers, right-click a channel to give it such a row. Point at a dot to read how long
its pulse is, and click it to put A and B on the pulse's two ends. For Rust hosts, `Graph::lengths` draws the
rows that a `Lengths` holds, and `look::DotRow` is what both viewers draw them by.

On the Open page, put several analog channels in one row: take a row by its grip and let it go over the
middle of another. Channels in the same unit share a scale, and the others keep their own, the second
one's at the row's right. Each has its name on a line of its own, with a × that gives it its row back. Save
keeps the rows in the sidecar, where you had to write them by hand. A row like that is a little taller
than it was where its names need the room.

`tickwave annotations add` lets a program, such as a coding agent, put a note in a recording's sidecar,
where you see it in the viewer. `change` and `remove` do the same for a note it wrote. An agent's notes
have a file of their own, and what you wrote stays as it was.
`tickwave bundle` leaves an agent's notes out unless you give `--agent-notes`.

On the Open page, the bin on an agent's note takes it out of the next recording you save. Save's menu
and Send have a tick for agents' notes: without it, the file is written without them, and they stay on
the page. Send says how many notes go along.

In the native viewer, the bin on an agent's note takes it out of the agent's file when you save. Save's menu
and Send have a tick for agents' notes. Without it, the copy they write goes without them, and they stay in
yours.

Save's menu and Send on the Open page have a tick for what was decoded too. With it, the file has the
decode record that `tickwave decode --record` writes, and opens with its decoding done. The page says how
much that adds before you save. A recording that has a decode record keeps it as the page saves it, and
gets a new one where you changed the decoders. It lost it before. For pages that embed a view,
`RecordingInfo`'s `decodeRecorded` is how many bytes that record is, where it was `true`.

In the native viewer, Save's menu and Send have a tick for what was decoded too. With it, the recording they
write has the decode record that `tickwave decode --record` writes, and opens with its decoding done. The app
says how much that adds before you save. Save keeps the record that a recording has, and writes a new one
where you changed the decoders. It lost it before.

`tickwave skill --install` puts three skills where a coding agent looks for them: one on putting a
recording on a web page, one on getting a recording from a Saleae analyser, and a short one that has it
begin with `tickwave look` when it's given a capture. The commands' own `--help` does for the rest.

`look`, `edges`, `measure`, `render` and `export` take a place in a recording in more ways: `--at 8.6ms
--around -1us..1us` for what's either side of it, `--window 8ms..` with an end left out, and `@reset`
for where a note is, from the sidecar beside the recording or the one inside it. `tickwave info` says
where a channel's gaps are, and `--json` has the place of each.

`look`, `edges`, `measure` and `render` take a channel by the last part of its name, such as `TXD` for
`capture.TXD`, if no other channel has the same there. `decode` already did.

The `tickwave` Python package opens a recording as numpy arrays: a channel's edges or samples by its name,
the items a decoder finds, and the notes, with what wasn't recorded said beside each. `convert` makes a
recording of a capture, and `saleae.record` one of a capture that Saleae's automation API holds, with the
channels' names. `saleae.convert` makes one of a `.sal`, and `saleae.channels` says what's in it. The
release has a wheel for Linux, macOS on Apple silicon and Windows, for Python 3.11 and later.

A folder of a Logic 2 export can hold digital files that start at different times, as those of a Logic
MSO's two ports do when they're exported one by one. They're lined up, the later one has nothing
recorded until it starts, and a warning says so. They were refused.

An export from a Logic 8 or a Logic Pro with only an edge or two could convert at far too low a sample
rate, and its edges move by up to milliseconds. Each now keeps the time the export has. A recording this
could have happened to has `"rate": "inferred"` in what `tickwave info --json` prints: convert its
capture again, with `--rate` if you know the rate.

`tickwave decode` no longer says that a `clock` decoder found nothing when it found its sessions.

In the native viewer, a file that a sidecar includes and that can't be read costs its own notes alone. The
rest of the sidecar shows, and the list of problems says why.

tickwave decodes UART, in both viewers and in `tickwave decode`. Each UART decoder reads one line,
and gives its bytes, framing errors, wrong parity, breaks and glitches. You give it the baud rate,
or have it measure the rate from the line. It marks the bytes that may not begin at a start bit,
such as the first ones of a capture that starts inside a byte. The panel's Text tab shows the bytes
as text, with a tab character as `\t`. The preset "UART, both directions" adds one for TX and one
for RX. In the list of decoders to add, each preset says what it is: "a stack", or "2 decoders".

The list of decoders to add starts with those that your channels are named for, with the channels beside
them: I2C where two of them are called SCL and SDA. Decoders that read one you have already come next.

`tickwave decode --module FILE` runs decoders that somebody else built, from a WASM module. `-d` or a
recipe names each as `<whose>/<decoder>`. A module's code reaches nothing but the edges and items
it's given, and one that never comes back is stopped (DECODING.md, "Decoders from WASM modules").
`render`, `chart`, `annotations check` and `merge --anchor` take the flag too, and `tickwave decoders
--module FILE` lists what a module has.

`escapement-tickwave-kit` is a shorter way to write a decoder: one function reads a frame and says
what it means (DECODING.md, "A decoder as one function").

Both viewers load decoders from a WASM module too. Press + Row and A decoder from a module…, and choose
the file. The decoders lead the list, and stay for every recording you open until you close the viewer. A
recording that names a decoder you don't have decodes the rest, and that one too once you load its module.
For page authors, `loadDecoders` loads a module. For Rust hosts, `DecodeState::enable_modules` has the
list offer one and `Decode::set_registry` takes the decoders.

In both viewers, cursors move. Drag one by its line or its flag, and it snaps to edges as it goes.
With the plot focused, full stop and comma take cursor A to the next edge and the one before, and
`>` and `<` do it for cursor B, however far away the edge is. Click a cursor's time in the readout
to type another, and the view goes there. On a page, a drag along the time axis that starts on a
cursor's flag moves the cursor, where it selected a span. For Rust hosts, `Graph::cursors` brings
the drags and the keys, `Cursors` has `place_a_at`, `place_b_at`, `bring_into_view` and `moving`,
and `Graph::say` shows a line over the plot.

A span you drag starts and ends on the edges near where you press and let go, or, in the native
viewer, on a cursor there. A period that ends just as the span does is counted, so a span from one
rising edge to the tenth after it gives ten periods, as two cursors do.

With both cursors placed, a channel in amps gives the charge between them, and one in watts the
energy. For Rust hosts, the view crate's `total_name` says which units have such a total. `PeriodStats` says
where the shortest and the longest period start, in `source_min_at` and `source_max_at`.

In the native viewer, a right click opens a menu for what's under the pointer. Something decoded can
be copied, by what it says or by its citation. That and what's from A to B can start a note, and a note can be
edited. A channel can be renamed, fitted or hidden, and a current worked out from it. In the lists,
the Menu key and Shift+F10 open it.

Copy for a page, in the same menu, gives the HTML that shows a decoded item, a note or what's from A to B on a
page of your own. Open in the browser shows what's from A to B in the web viewer: on the Open page for a
recording from an address, and through `tickwave open` for a file, until you close the app.

For Rust hosts, `Shown::menu_row`, `Shown::menu_note` and `DecodeState::take_menu` say what a right
click was on. `Decode::set_recorded` says which decoders the recording has, where a decode started with
others.

In the native viewer, the capture stands apart from what's round it, and a button looks like one. What
you can drag has a grip you can see: a row's height, a decoder's place, and each end of the stretch
shown in the overview. The cursors' flags have a strip over the rows, clear of every label. Where the
rows don't all fit, the time axis stays in sight as they scroll.

For Rust hosts, the graph draws the grips, and `Graph::grips(false)` leaves them out. `Palette` has
`grip` and `raised`, `Shown::ground` is where the capture is drawn, and the `grip` module draws one on an
edge of your own.

In the native viewer, a decoder has one row among the channels, where the wires it reads were, with
their names after its own. The arrow before its name opens its wires and its other rows. The first one
starts open if the decoders read every channel, as you'd see no trace otherwise. Decoders on
the same wires stand under them as a tree. Every row has a grip: drag it, or press the up or down
arrow on it, and the row moves, a decoder with everything on it. A decoder's name opens its settings,
which can remove it too.

The names have a column of their own there, where each row says what its channel or decoder reads
under the pointer. The time axis and the lane of notes are over the rows and stay in sight. A recording
without a note has no lane for them, where one with a sidecar kept an empty one. An
analog row keeps the scale of the whole recording while you zoom. Press its scale to fit what's in
view, and again to go back.

For Rust hosts, `Graph::names_column` arranges a graph like that, and `Graph::decoded` always does.
`Shown::rows_moved` says which rows moved, `DecodeState::opened` which decoders are open, and
`DecodeState::left_open` which to open again next time. `Y::Whole` keeps a trace on its whole range.
`Decode::tracks_height` and `keys::TRACK` are gone.

In the native viewer, the whole recording has a strip over the time axis, with what's on screen as a
raised piece of it. Drag that piece to move, drag an end of it to zoom, or press elsewhere on the
strip to go there. It shows how much happens on the digital channels, which it left out before, with
the first analog channel above them, and marks your cursors and the item selected.

While a recording is being written, that strip has room ahead of it: a dot breathes where the recording has
got to, and Follow keeps you at its end or lets you stay where you are. After ten seconds without anything
new, it counts the seconds there instead, over Repair a copy. For Rust hosts, that's `Overview::quiet`, with
`Corner::quiet` for what you can do about it.

Beside the strip, two arrows go back to what was on screen before and forward again, as Backspace and
Shift+Backspace do.

The recording's name stands at that strip's left end in the native viewer. Press it for what the recording
is: how long, its channels and notes, what made it and from what, with all its details under that. It says
there too where the decode record leaves decoders to start from the beginning, which had a line over the plot. The
strip of tabs at the window's right edge is gone, so the plot is wider. How many channels are hidden stands
beside + Row.

Save stands beside that name while something isn't saved, with a dot on the name, and nothing moves as it
comes and goes. The arrow on it discards the changes, or saves the notes somewhere else. What went wrong,
what is under way and what was written are said beside the name, in full, and the bar at the bottom of the
window is gone.

Under the name are Note, which writes one from cursor A to B, and Send. Send saves the recording as a file,
and says what goes along with it, or copies a link to the stretch on screen if you opened the recording from
an address. A copy of a recording that you've added nothing to is the same file, byte for byte, where it had
an empty sidecar put in it.

What you can do with a recording is under its name too, in the native viewer as on the Open page: open
another, export it, take a picture, or change the settings. What you can't do now says why. The File, View
and Help menus are gone, and with them Alt+F, Alt+V and Alt+H. Every other key is as it was. An empty tab
has the settings, the keys and About tickwave at its foot.

You set a capture up in its rows in the native viewer too, as on the Open page. Each has a tick to leave
the channel out, its name and its unit, and says how many edges it has. Press the name a channel has in
the capture to move it or trim it to a time you type. The strip has a bar at each end that trims the
whole capture. The recordings of a merge each have a band over their rows, which lines them up when you
drag it. What the file will be called is a field at the upper left, and the title, the sample rate and
the encoding are behind the arrow there. The panel beside the plot is gone, with its lists of channels,
and the plot has its room.

+ Row has every row you can add in the native viewer too: hidden channels, decoders, with those that fit
your channels first, another recording, and a decoder from a module. A decoder's settings drop down at its
name, over the plot, which you can still use. There's a small trace beside each wire, and a change counts as
soon as you make it, so Save, Cancel and Reset are gone. Switch between the recording's settings and yours at
the top, and give the decoder a name of its own.

In the native viewer too, a current, a power or a difference is drawn as you type, over the whole capture and
with its smallest and largest value, before you add it. For Rust hosts, `Viewer::valued` words a value
of a channel with its unit, to the digits its samples carry.

Press a channel's name in the native viewer for what you can do with its row: fit its scale to what the
window shows, see how long each pulse lasts, lay its edges over one another, move it or hide it. All of
the channel is drawn small there, with how far its values go or how many edges it has. A right-click on
the row has the same, in the same words.

With many rows, keep a channel or a decoder at the top in the native viewer, and it stays in sight as you
scroll the others. That's at its name, with Move up and Move down. For Rust hosts, `Graph::kept` keeps rows and
`Shown::place_of` says where one can go. What `Shown::rows` and `Shown::row_of` give is a `RowAt` now.

A right click on a decoder in the native viewer has its settings, its wires and rows, its list, its place
and Take it off. It opens on the decoder's name, or on its row where nothing is decoded, and the Menu key and
Shift+F10 open it at the name. For Rust hosts, `DecodeState::take_row_menu` says that one was asked for, and
`Decode::decoder_row` has its entries.

In the native viewer you can hide a decoder too, there or in its settings. It goes on decoding, + Row brings it
back, and Save keeps it that way. A recording saved with a decoder hidden opens so, where the app showed all of
them, and so does a capture that takes its setup. For Rust hosts, `DecodeState::hide` hides decoders, and
`OtherRows::hides` lets the reader do it.

In the native viewer you can put several analog channels in one row too, by a row's grip, by its name or by a
right click. Undo takes it back, and Save keeps the rows in the sidecar. Channels that share a row each have
their name and value on a line of their own beside it. If each has a scale of its own, the second one's is at
the row's right, and in a row of three or more that's the scale of the name you press. For Rust hosts,
`Graph::shares` lets the reader put channels in one row and take them out, and `Shown::share` says what they
asked for.

For Rust hosts, `Graph::name_buttons` makes the names of a graph's rows buttons, and `ChannelSheet` is a sheet
to drop down there, with the channel drawn small and what can be done with its row.

When you change a decoder in the native viewer, its rows, the item on the card and the marks of its errors
stay on screen until the new ones are there. They were gone for a moment. For Rust hosts, that's
`DecodeOptions::keeps_drawn`.

For Rust hosts, `Graph::taking` makes the rows such a table, with room for fields of your own. `sheet` has
`Sheet::keeps`, for one that stays open while what it's about is dragged. `Pictures` draws small traces
of channels beside the fields of a form.

The dialog of a decoder is such a sheet for Rust hosts too. `DecodeState::add_row` opens it at a control of
yours, where `add_decoder` did, and `Decode::sheet` adds rows of your own to its list. `Decode::menu` is gone:
`Decode::switch_settings` puts the recording's settings back. `DecodeState::carry_sheet` keeps it open, with
what is typed in it, where you put another decode in the place of its own.

The flags of cursors A and B have their times on them there. Press one and type another time, such as
"5.2 ms". A cursor that's out of sight leaves its flag at that end, and a press on it brings the cursor
into view.

In the native viewer too, a drag along the time axis, or with Shift on the plot, sets cursors A and B,
where it made a selection beside them. What took the selection takes A to B. Beside the flags you can
measure it, find every pair of edges like its two, save it as a recording, or take A and B away. M and E
do the first two, and the button "Every pair like this" is gone. In a capture you haven't saved yet, the
scissors there trim every channel to A to B, and put it back when pressed again, so "Trim to the
selection" is gone. Move and Select are gone from the toolbar. While you trim one channel, the end you
drag says what it keeps.

In a persistence view too, in both viewers, a drag sets cursors A and B at its two ends. It selected a span
of its own beside them.

Measure there, or M, lists what every channel does from A to B over the foot, so the rows keep their width.
It has the figures of the Measure tab, which is gone, and those of the web viewer's list: how many rises a
digital channel has, and a trace of each channel at the end of its row. Press the least, the greatest, the
shortest or the longest to see where it is, and press it again to go back. Press "rises" to count from fall to
fall. Copy and Save take the table with its units in the heads. With one cursor, the list has every channel's
value there and the pulse it's in. The cursors' times and the time between them have gone from the row at the
bottom, as the flags have them, and so have Clear and Copy.

A decoder's row there shows its errors, whose own rows are shut away at first. The transfer that nobody
answered is marked in red and says "No answer from 0x48".

For Rust hosts, a `Shelf` opens and shuts that list itself when Measure is pressed, as `List::Cursors`.
`Asks::window` and `Asks::rows_back` are for you to do then: show a window, and scroll the rows back.

In the native viewer, Every pair, or E, opens a list of the pairs of edges like A and B's, where a panel beside
the plot had their figures. It has what the web viewer's list has: how long each pair lasts, a small trace of
both wires, and bars that show how those times spread, with a line you drag over them for a limit. How many
are under the limit and how many over it stand beside the line. Press either to list those, and they turn red.
Press a pair and it's lit on the plot and has a card, which can start a note on it or put A and B there. "Time
between two wires" at the foot opens the list without cursors, on any two wires or on one, for a clock's periods.

For Rust hosts, the shelf has that list as `List::Pairs` and opens it itself. `ShelfState::every_pair` is for
`CursorTools::pairs`, `ShelfState::pair` says which pair is on the card, and `Shelf::shaped` takes the moves and
trims you draw the channels with. `Asks::channels` has every row to show, where `Asks::channel` had one.
`Writes::AboutPair` asks for a note on a pair, and `Cursors::place_on` puts the cursors on its edges. The present
crate's `pairs` and `spread` have the words and the bars for a list of your own.

In the native viewer, press an analog channel's name in the list from A to B to see how fast it rises and
falls: how often, and the shortest, median and longest time. They're taken from 10 % to 90 % of its range there,
or between two levels you type, such as "20 %" or "0.8 V", and counted as `tickwave measure --between` counts
them. Press a time to see the slope it's of. Nothing is read for them until you ask, and Copy and Save take them
too. The Open page's list has them too, over at most 4,000,000 samples from A to B.

For Rust hosts, the present crate's `levels` reads such a level and says which value it is on a channel, and
`Lengths::first_of` in the look crate says where a time was first measured.

For Rust hosts, `ViewState` has no `selection` or `select_mode` any more: `Cursors::stretch` is what's from
A to B, `Cursors::place_a_at` and `place_b_at` set it, and a graph without `Graph::cursors` pans on a drag
along its axis. `Graph::cursor_statistics` asks for the statistics that a selection had, `Graph::cursor_tools`
puts what your reader can do beside the flags, and `Shown::tool` says what was pressed. With
`Graph::cursor_clicks(false)` a click places no cursor, so a stretch that somebody typed isn't lost to a
stray one, and with `Graph::drag_sets_cursors(true)` any drag on the plot sets both, as `select_mode` had it
select. `Shown::last_trim` is a `ShapeChange`, which has a `TrimmedAll`. `Shelf::marked` takes the cursors'
stretch alone, and `controls::either` is gone. So is `Folded::selection`, as `Folded::cursors` has both ends
of a drag in a persistence view.

For Rust hosts, `Graph::overview` draws that strip, `Shown::goes` says when the reader asks to go back or
forward, and `typed_tick` reads a time as a flag does. `Shown::corner` is the room beside the strip, for
what you say of the recording. `sheet` drops one down from a control of yours, with facts and what can be done,
and `icons` has the drawings beside its words. `Track::wrong` and `Track::errors` mark errors on a track, in the
`Palette`'s new `fault_fill` and `fault_ink`. A decoder's name says on hover what the decode record gives of the
decoder, and how far its pass is, where the record doesn't give it whole.

In the native viewer, a line at the foot says what the recording holds: how many items each decoder found,
how many errors, and your notes. Press one and a list of them opens over it, under the rows. Press it again
and it shuts. Each row has a small trace of what a channel did there, with its value, on the scale that the
channel's own row has. Chips narrow the list by kind, or errors by what they say, and "this window" keeps
it to what's on screen. What you select shows beside the list. What a UART or a memory read says is there
as lines, or as one text.

Both viewers set up persistence views, where you had to write one in a sidecar. Press persistence at the
foot, and every rise of the clock lies over the others. A sentence on the plot says what's laid over the
others, and its dropdowns take another edge, another channel, or a kind of decoded item or note. Or
right-click an edge, an item or a note, and choose Lay every … over the others; on a touch screen, a row's
own sheet has it. The view has rows of its own, the strip's window says which part of the recording it looks
at, and Save puts it in with your notes. Persistence has gone from the end of the native viewer's toolbar.

On your own pages, a persistence view has its label over the plot, or else what is laid over itself, as
"Every rise of SCL". While there is nothing to draw yet, the plot says why. Cursors A and B have the plot's
flags in it, so its parts `readout` and `clear-button` are gone.

For hosts of the egui renderer, `Lays` holds the persistence views that a reader sets up. `Graph::lays`
draws the one that shows, `Shelf::lays` puts their entry at the foot, and `Lays::entry` offers one in a
menu of yours.

What you select in the native viewer opens as a card too. Its parts are laid out in order, joined to their
place on the plot. Under them is what the wires, the analog channels and the other decoders did at the same
moment. From the card you step to the next item in its row, put A and B on its ends, or pin it beside the
one you select next. Right-click its heading to copy it, save it as text or note it. The notes on it are
there too, with what they measure.

You write a note on that card in the native viewer too. Press Note on what you've selected, and the note
starts with its stretch and its wires. Cursors A and B are its ends while you write, and it shows over the
plot as you type. A note's own card has a pencil to change it and a bin to take it out. The window that
edited notes is gone. Close the viewer or open something else while you're writing, and it asks first. It
used to lose what you hadn't applied.

There too, you say which errors you expect, with the crossed-out cross at the end of their chip or with a
right click on one. They stay expected when you open the recording again. Save them, and they are for
whoever you send it to.

Save is there once you've moved to another stretch, moved a row or hidden a channel, too, and has the
recording open that way. It used to need a change to the notes, and left a sidecar as it was.

`/` finds anything: something decoded, a note or a channel, or a time you type, such as `260.3 ms`. N and P
go to the next row of the open list and the one before. The rows of the list are marked on the strip
over the time axis.

A decoder's list has all it found, however much that is, and opens at the time on screen. It used to list
what's on screen, and say to zoom in where that was too much. In a long one only the rows around those you
see are decoded, so a list of a million takes no more memory than one of a hundred thousand. Copy and Save still give
every row.

New… over the list of notes writes one, and Alt+↑ and Alt+↓ move one in its file. The list is in order of
time, where it followed the file.

The dialogs have room round what they hold, their fields in line, and at night a darker window behind
them, not a brighter one.

For Rust hosts, the `panel` module, `Place` and `DecodedGraph::panel` are gone. `DecodedGraph::shelf` draws
the foot and the lists, and the `shelf` module's `Shelf` does for a host with notes of its own, or with
nothing to decode. The buttons and the filtered list that were in `panel` are in `controls` and `pick`, `modal`
draws a dialog, and `Palette` has a `backdrop` and a `title`. `Decode::analyses`, `Decode::settings`,
`DecodeState::edit_decoder` and `DecodeState::take_picked` are for a list of decoders of a host's own.
`Shown::rows` says where each row is. `Graph::row_handles`, `Decode::can_step`, `Decode::checkpoint_bytes`
and `Viewer::open_annotated` are gone, and `Viewer::open_bytes` takes a sidecar of yours.
The menu of the selected item is yours to open from `DecodeState::take_menu`, with `DecodeState::item_text`
and `DecodeState::frame_item` for its entries, and `Asks::measure` and `Asks::writes` are what its card asks.
`Notes::card` is the card of a note, `NoteForm` with `Shelf::writing` a note being written, and
`Graph::writing` draws that one. `Decode::step` goes through an item's row, where it went through its kind.
`DecodeState::expected` has the errors the reader expects, `DecodeState::expect` sets them, and the menu's
`ItemMenu::error` is the one to add on an error.

For Rust hosts, `edit::Fields` has a note's `values`, so an edit sets and removes the figures a note
states. `Op::Replace` takes them out where it isn't given them, as it does any other field.
`Op::Overlay` sets one `[[overlay]]` table, and `Op::Role` one `[[role]]` table. Every other table stays
as it's written.

In the native viewer, a scale's label no longer covers its channel's name, and a selected item's long
value wraps inside the shelf.

A decoded item's bits are outlined as strongly as the item, in both viewers and in `tickwave render`'s
figures. At night, the row all but vanished as you zoomed in.

A recording can open with some of its decoders hidden. `hidden_decoders` in the sidecar's `[view]` lists
them, and `tickwave render` doesn't draw them unless you name them with `--unfold`. A hidden decoder still
decodes. For Rust hosts, `Op::View` sets the list and `annotations::View` has it, `render::Decode::hide`
sets it for a figure, and `rows::without` in the present crate lays out the rows that are left.

The native viewer draws a dense analog trace with about 40% less work, so it keeps up better on a
large screen. Two marks in one place no longer add up: a flat stretch is as dark zoomed out as it is
zoomed in, and a gap one pixel wide shows in it.

A decoded row no longer goes empty for a moment in the native viewer while you zoom. Until the items of
the new stretch are decoded, it shows how many there are.

A note's text shows to whoever opens the recording. In both viewers it's there when you point at the
note, and on a page a click also opens the panel on it. New annotation covers the span between
cursors A and B where nothing is selected, and in the native viewer it writes times, not ticks. A
page that shows notes itself can cancel `tickwave-annotation`, and the panel stays closed.

The web viewer keeps up with your hand as you pan over decoded tracks, or over an analog trace with many
samples to a pixel. On a slow computer it could be a second behind.

In the web viewer, decoded boxes only a pixel or two wide are no longer darker than wider ones, and the
gaps between them show.

The Open page asks before you leave a capture whose names, moves or other settings aren't saved. It
used to ask only about notes.

Save puts your notes in the recording, in both viewers, so the file you send has them. The page's
button beside "Edit annotations" used to give the sidecar alone, and the native viewer wrote it
beside the recording. The sidecar on its own is in the menu beside Save, or under the recording's name in
the native viewer. There, notes you opened from a sidecar's file still go back to that file.

On the Open page, Save also keeps the stretch on screen, the order of the rows and which channels are
hidden, and the recording opens that way for whoever you send it to. Save how it opens, under the
recording's name, saves only those. The page doesn't ask about them when you leave.

On the Open page, the wheel over the plot zooms without a click first, and over a channel's value
scale it zooms the values. Over a digital channel's name it scrolls the page. For page authors,
`wheel="zoom"` on a view does the same. Without it, a view in an article leaves the wheel to the
page until the reader clicks in the plot, as before.

The native viewer measures from one channel's edge to another's over a whole recording. Put cursor A
on one edge and B on the other, and press Every pair beside their flags. You get how many such pairs
there are, the shortest, median and longest time between them, how many are over a limit you set, and
the edges in no pair. Press a figure to go to that pair, and step through the rest from there. For Rust
hosts, `Recording::pairs` and the view crate's `pairs` module read them, and `Cursors::channels` gives the
channel each cursor was put on an edge of.

Volts from a sensor can show as what the sensor measures. Say that 100 mV stands for 1 mA, and the
recording has the current as a channel of its own, in amps, beside the volts as captured. On the Open
page and in the native viewer it's A channel worked out from others…, under + Row, and in `tickwave
convert` it's `--sensor`. `--power` and `--difference`, and the same form, multiply a voltage by a current
and take one channel from another. A recording with a sensor's reading states format 1.1: tickwave 0.3
opens it and shows its other channels, but not that one. For Rust hosts, `import::derive` has the rules, `import`'s `Settings`
takes `derived`, `merge::worked` adds such channels to a finished recording, `header::Derived` has `scale` and `multiply_scaled`, `Reader::version` gives a file's
version, `Op` has `Scale`, and `Product` has variants for a scaled channel.

A product, such as power from a voltage and a current, reads to as many digits as they carry: 3.301 mW
where it read 3.300610500 mW.

A channel whose own unit has a prefix, such as mA, reads as 5 µA or 5 A where it read as 5 mmA or
5 kmA.

Open a recording that another program is still writing, and the native viewer follows it: the end moves
along as more comes, and once it's finished, the finished recording opens in its place with your view, notes
and decoders. It used to say that the file was cut off. Move or zoom to stay where you are, and press End to
follow again. For ten seconds without anything new, it says so and offers Repair a copy.

For Rust hosts, a graph that follows a recording being written asks for every frame only where it's given a
`Graph::now`. With `Graph::follow_zoomed(false)`, a zoom stops following. `Viewer::take_place_of`,
`Viewer::annotate_from`, and `Decode::again`, `matched_by` and `take_over` are for a host that follows a file
as the native viewer does.

In a live recording, a digital channel is known to its own promise or its last edge, where it was drawn at its
last level up to the end of the channel that had got furthest.

A tab of the native viewer with nothing open has the last ten things you opened, to open again. Ctrl+N
opens another window beside the one you have. Ctrl+S saves at any time. F1 lists every key, and About
tickwave has the version and the licences.

The native viewer opens a recording as you left it: the stretch, the channels, the cursors, and the
decoders you added, saved or not. Reset the view to how it was saved, under the recording's name, goes
back to how its author left it. It no longer asks about a decoder when you close the window, only about
notes.

In the native viewer, Add an export's folder… is now Add a Logic 2 export to this one…, and other entries
say more of what they do too.

The native viewer has settings: press Ctrl+, or choose Settings… under the recording's name. The wheel
zooms or scrolls the rows, and decoded values are in hex, decimal or binary. You choose how much memory
decoded items may take, how large text and controls are, and whether a recording opens as you left it.
Whether analog rows always fit the window, and day or night, are there too. The size you give text with
Ctrl++ and Ctrl+− stays from one start to the next.

The Open page has settings too: press Ctrl+, or choose Settings… under the recording's name. The wheel
zooms or scrolls the rows, decoded values are in hex, decimal or binary, and analog rows have their
whole scale or always fit the window. You choose how much memory decoded items may take, up to 2.4 GB,
and see which part of a long list stays decoded. Your browser keeps what you choose for the next
recording.

For hosts of the egui renderer, `Decode::write_values` has values written in hex, decimal or binary where
their decoder doesn't say how. `Decode::list_at_most` changes how much of a long list stays decoded, and
`Decode::list_keeps` says how much that is. `Graph::wheel` takes a `Wheel` in place of
`Graph::wheel_after_press`, and with `Wheel::Scrolls` the wheel over the plot is yours.

The native viewer opens each recording in a tab, where another used to take the first one's place. It
asks about what you haven't saved as you close a tab or the window, and no longer as you open something.
The tabs are back when you start it again. Ctrl+W closes a tab now, and Ctrl+Q the window. `tickwave
viewing` gives the tab in front and names the others, and `--json` has them all.

For Rust hosts, `Viewer::resize_cache` changes how much decoded data a viewer keeps while it's open, for
one that is out of sight, say.

Open a recording from your file manager or a terminal, and the native viewer's window that has it open
comes to the front, or it opens in a tab there, where each used to get a window of its own. With
`--new-window`, it still does, and `tickwave open --native` takes that option too.

`tickwave open` opens the native viewer where it's installed, and your browser where it isn't, or over
SSH. It always opened the browser unless you gave it `--native`. `--browser` still does, and so do
`--port` and `--no-browser`. `--open`, after a conversion or a merge, goes the same way.

`tickwave open` and `tickwave-viewer` take `--cursor 377.2ms`, twice for A and B. Open in the browser brings
the cursors along for a file too, where only a recording from an address had them. The native viewer opens a
capture it converts at `--window`, too, which it refused.

Both viewers save a picture of the plot as it stands, cursors included, as a PNG:
"Save a picture" in the page's ⋯ menu, and Save a picture of this window… under the recording's name in the
native viewer. There, give it a name ending in `.svg` for an SVG, with all your rows as you've folded, ordered and scaled them.

On a page, a click or a drag on the plot puts away the line of keys it shows when it takes the focus.

On a dark page, what's behind the decoder dialog and the export form is dimmed, where it was brightened. The
field over the list of decoders to add says what it finds.

On paper, an open view is its plot on white, laid out for the paper's width, from a dark page too. The Open
page prints the recording's name and the stretch over it, and nothing else of the page. An inset has the
colours the browser prints the page in. From a dark page the traces printed white on white, and the right
of a wide plot was cut off.

A persistence view prints the same way. Over its plot stand what it's of, how many occurrences it counts
and what its shades stand for, and the Open page adds the part of the recording it looks at. If you
print before its picture is there, the sheet says why. In an inset its shades take the paper's colours too.

Once you trim a capture, both viewers say how much of it Save writes. Recording details say
where in its capture a trimmed recording starts, as its own times start at 0.

In both viewers, Enter in the panel's List takes its first row where none is marked. In the native
viewer, a menu closes when you pick something in it with the keyboard. For Rust hosts,
`panel::menu_item` does the same in a menu of theirs.

On the Open page, a click on a note while you edit leaves the page where it is, where it scrolled
down to the form.

A selection on a page gives each analog channel's least, mean and greatest value, and its charge,
energy or integral, as the native viewer does. A span that needs more than 4,000,000 samples read
says so and fetches none of them. `tickwave-select` carries the figures as `statistics`, and fires
once they're in.

The native viewer read every analog sample of a recording converted from Logic 2, and of some others,
as it opened, which over http fetched the whole file. It reads what it draws. For Rust hosts,
`Graph::window_statistics(false)` does the same for a host whose panel doesn't show the window's
statistics.

For Rust hosts, each trace of a `Graph` can have a flag of its own: `Graph::flags` takes a `Flag` a
trace, with the digital channel that marks its samples and the word the pointer gives over them. It
takes the place of `Graph::flag` and `Graph::flag_word`, which marked every trace alike.

In both viewers, the List finds decoded items. Type what they say in its Find box, and it shows each
place that says so in the whole capture, or in the span it lists, while the decoder reads on.
`0x1A 0x20` finds a 0x1A with a 0x20 right after it on the same row, and `"login"` the five bytes
that spell it. Where the kinds you left out, or "marked only", hide some of them, the line over the
rows says how many. A click on a row goes there, and zooms in where the view only counted its items.
A row you click in a find or a span stays where it is, where the native viewer moved it to the
middle of the List. For Rust hosts, `present::find` has the rule, and `Running::find_matches` looks
through one lane or the whole decode with it.

`tickwave info`, `decode` and `render` take a capture without converting it first: a sigrok session, a
VCD file, a CSV table or the folder of a Saleae export. They write nothing, and give the `convert` line that keeps
the recording. The commands that work on recordings alone, such as `verify`, `merge` and `open`, say
what a capture is and give that line too, where they called it a recording cut off. For Rust hosts,
`Capture::at` in the import crate tells what a file or folder holds.

A sigrok session that gives two sizes for one of its files is refused when it's opened. It ended the
command, or every recording on the page, with a crash.

`tickwave decode` and `render` take a decoder on the command line, with no recipe file:
`tickwave decode x.sr -d uart:line=D5,baud=115200`. Give `-d` once for each decoder; one that reads
another's output reads the one before it. `tickwave decoders` lists them, and `tickwave decoders
uart` says what one takes and what it finds, and gives a line to copy, and the `[[decode]]` table for a
sidecar. For Rust hosts, `Recording::with_analyses` puts analyses in place of the bundled sidecar's.

`tickwave decode --list` writes what a decoder reads: a line of text at a time for a UART, a transfer
at a time with its bytes for a bus such as I2C or SPI, and for the others an item a line, with its
start, its kind and its label. Several decoders share one list, in the order of time. Lines that
repeat, one or several together, are written once, with how often they came and when the last began:
a debug probe that asks a chip that isn't there takes five lines, not thousands. `--kinds 'swd/*'`
lists every kind of one decoder. `--gaps` says how long the bus was idle before each line, and an I2C
transfer says where a repeated START ends it. For Rust hosts, `present::Lines` joins items' text into
lines without a store.

`tickwave decode` says which items it missed when a decoder finds none, such as "found no byte in the
1,256 edges it read". It said that it found nothing, though it may have found transfers. On an I2C bus
where nobody answers, it doesn't ask you to check the channels.

`--keep` without a channel's name keeps that part of the whole capture, on `tickwave convert` and
`merge`: `--keep ..2.6s`. A channel you also name keeps its own part. `tickwave info` says in seconds
which part of the original a cut recording holds. For Rust hosts, both `Settings` have a `keep_all`,
and `Plan::new` takes it.

`tickwave trim` writes a stretch of a recording as a recording of its own, with the notes there and
the decoders in it. In the native viewer, set A and B on its ends and press the scissors beside them,
or choose Save A to B as a recording… from a right click. For Rust hosts, the import crate has
`merge::trim`.

`tickwave bundle`, `annotations check` and `open` take the sidecar as `--sidecar FILE`, as `decode`
and `render` do, and so does `tickwave-viewer`. The first two took it as a second path, and the
others as `--annotations`. `tickwave` refuses the old way with the option to type. Without
`--sidecar`, `bundle` and `annotations check` take `<name>.annotations.toml` beside the recording, as
`open` does. `decode` looks for it there too, before the one inside the recording.

`tickwave decode` says when its channel or settings look wrong: where a decoder finds nothing on a
line with edges, and where a quarter or more of a UART's bytes have framing errors. It names the
settings it read the line with. Its exit status stays 0.

tickwave decodes I2C, in both viewers and in `tickwave decode`. It gives each transfer with its
address, of 7 or 10 bits, its direction and its bytes, each with its acknowledge. Notes mark an
address nobody answers, a written byte the device refuses and a clock held low for 50 µs. Pulses
under 50 ns don't count, and a note says where they were. Two settings change those times. The Text
tab shows the data bytes as text.

tickwave decodes SPI, in both viewers and in `tickwave decode`, on one data line, two, four or eight.
It gives each transaction with its words on MOSI and MISO, or on all the lines at once, as serial
flash sends them. It measures the clock mode from the data, or takes the one you give. Notes mark bits
left over, a clock too short and one that pauses inside a word. Without a select, a pause of 8 clocks
ends a run. In its form, Data lines chooses how many there are, and Save waits until each has a
channel.

For Rust hosts, `LinesDecl::covering` and `check` say how many of a run of lines a form starts with
and what the count chosen lacks, and `PortDecl::called` gives both of a port's names.

tickwave decodes SMBus on an I2C bus. It names each message's protocol, such as Read Word, with its
command and what it moves, and checks its packet error code. Notes mark a wrong code, a clock held
low past the 25 ms time-out and a clock stretched for too long. The wire doesn't always say whether
a last byte is a code or data, or a first one a block's count. A message says each thing it could be
until you say which devices send codes and which commands move blocks. The preset "I2C, SMBus" adds
both decoders. No recording of a real SMBus has tested it yet.

In a decoder's form, a time left at its default reads as that default. It could read as the ticks it
rounds to, such as "52083 ps" for 50 ns.

For Rust hosts, a decoder's time setting declared with `SettingDecl::at_least` binds to the fewest
ticks that last as long as the time.

The docs have a new page, [How tickwave works](site/docs/how-it-works.md). Four interactive figures,
drawn from real recordings, show how a view stays quick to draw at any zoom, which bytes of the file
it asks for, how stacked decoders build a memory read, and how decoding starts from the middle.

tickwave decodes CAN and CAN FD, from one line as a transceiver gives it to its controller. You give
it the bus's bit rate, and the data rate for CAN FD. It gives each frame with its identifier, length,
data, CRC and acknowledge, and the errors, error flags and overload flags between them.

A decoder can ignore glitches. Each one that reads the wire has the setting "Ignore pulses under",
`pulse_at_least` in a recipe, and I2C has its own. At "50 ns", a pulse of less than 50 ns on any of
its lines doesn't reach it. It's off until you set it, and the trace shows every pulse as before.

For Rust hosts whose decoders read several lines at once, `Schema::with_bits_row` declares a bits row
for each, so one line's bits don't draw over another's.

The Text tab offers each kind of text a decoder gives apart, in both viewers, where it ran them
together. For Rust hosts, `Index::lines` takes the kind, and `PanelState::texted` holds it.

`settled()` waits for the tracks of a `recipe` you set on an open view. It could resolve before the
decoder had started.

`show()` and `reveal()` find an item of a decoder that your page gives with `recipe`. They said that there was
no such annotation.

A page reads a recording and its bundled annotations through the view crate, as the native viewer
does, in place of TypeScript of its own. What a view shows is the same, except that a page refuses
to read a recording's annotations past 256 MiB of them. Where a channel's gaps or breaks are in
pages, a span of it often takes one round trip fewer. `cacheBytes` now bounds the bytes a page's
recordings keep as well as what they decoded. `tickwave.wasm` is larger and `tickwave-worker.js`
smaller.

Inkscape draws the SVG of `tickwave render` in its colours. It drew all of it black. An SVG of a persistence
view has all its lines in every program. Some left out most of them where it wasn't enlarged.

`tickwave render` draws figures for paper. `--width 85mm` gives the width in millimetres, and `--dpi`
how finely it's drawn, 300 unless you give it. Names then print at 9.75 pt, axis labels at 8.25 pt,
and the file carries its size. `--background white`, or a colour as `'#rrggbb'`, draws on that in
place of the page's colour, in the ink that stands out on it. `--background none` lets what the
figure lies on show through, and `--face` gives a PNG its ink. An image more than 65,536 pixels wide
is refused, and so is a PNG of more than 536,870,912 pixels in all.

In a narrow figure from `tickwave render`, the names have more room, up to two fifths of the width, so
an overlaid row's key keeps its names.
`tickwave render --annotation` draws the annotation's own label over its span. For Rust hosts,
`Ask::annotation` takes the place of `Ask::inset`, and `Ask::paper` and `Ask::background` are new.

A page said that a persistence view's `span` names no annotation where it named a generated one of a
bundled sidecar that no `ref` names too. The view is no longer called a problem.

On a phone, a note's name in the Open page's list of notes keeps room for its words, and its times go
under it. The names ran one letter to a line.

Pages built with React, Vue or Solid can write every attribute the documentation lists. In React, a
page with an inset came out blank. A script can set a view's properties before `tickwave.js` has
loaded, and they hold. It can give a view another recording with its `shape`, `recipe` or
`selectedItem`, in any order.

On a page that LiveView, Turbo or htmx updates in place, the Tab key still reaches every reference
and chart after an update, and a screen reader still says what they are. A chart or phrase that had
the focus keeps it, and a chart keeps its caption as its name. A phrase whose view comes later is
described once it does.

A view stays where the page or the reader has put it. It went back to the sidecar's span as a slow
sidecar arrived, and to the whole recording when the page showed other channels. A view that shows
another recording and comes back opens at the sidecar's span again. A window asked of one recording is
never shown on the next.

In a view that shapes its recording, a note on a moved channel stays with it when the sidecar arrives
later, and when the view goes elsewhere and comes back.

A reference, an inset and a chart work in a shadow root. A chart on a page that the server rendered
draws again if the page's framework takes the drawing out, and an inset's `settled()` waits for the
recording just set. A persistence view that had waited for its decoder no longer keeps an empty line
in the toolbar.

A page with a view on it starts a little sooner. A chart whose file can't be read names the file, as a
view does, and on a page that sets no `--font-text` its axes take the page's font.

On the command line, `-d cjtag -d jtag` decodes JTAG over cJTAG. It was refused, as JTAG was given a
clock channel of its own.

`tickwave render` draws a recording with the sidecar beside it, as `tickwave open` shows it, and says
so. It left the sidecar out unless you gave `--sidecar`.

In both viewers, two captures whose clocks drift apart can be lined up at both ends. Line one up at an
event that both have, press Hold it here, and drag it at another event: it stretches from where you held
it, and says how far its clock is off. Save writes that into the recording, as `tickwave merge --stretch`
does. On your own pages, a view's `clocks` and `hold(name)` do the same for a group of channels. For Rust
hosts, `ShapeState::hold` and `Taking::hold` do.

On the Open page, a press on a capture's line could move the capture onto an edge near it, though you
hadn't dragged it. It stays where it is now.

`tickwave merge` and both viewers say how many decoders, overlays and persistence views of each
recording a merge leaves out.

`tickwave render` refuses a `--window` that holds none of the recording, where it drew an empty
picture. A channel name that a VCD or CSV file doesn't have is refused with the names it has. Give a
command a Logic 2 `.sal` file, and it says how to export one that tickwave reads. `--level` takes 1
to 22.

In the native viewer, the decoders you add to a merge before you save it go into the recording Save
writes. They were lost, and nothing said so.

In the native viewer, a recording whose digital channels go on after its analog samples ended where the
samples did, and nothing after that could be reached. It goes on to the end now, as on the web. For Rust
hosts, `Recording::extent` reaches there too, in a finished recording.

A wire with no edge between two gaps, or up to the end, reads "high at least 4.000 ms". It read "high the
whole capture, 4.000 ms", also where the capture was longer.

In the native viewer and in `tickwave render`, a recording whose bundled annotations are empty keeps
no empty strip over its rows, as on a page.

A decode goes on by itself after a read fails, in both viewers. It tries again every three seconds
and says why until then. Before, one failed read stopped it until you changed something. In the
native viewer, a slow server no longer holds up the window while it decodes.

With several decoders, both viewers fill in what they decode from the left for all of them together, where
one decoder finished before the next began. So the first errors and what you search for show sooner.

In the native viewer, a problem that doesn't fit its row shows whole in a box over it, with
Repair a copy… where that helps, until you press Dismiss. It was cut to "…", and the button could lie
past the window's edge. The count of notes that have no room keeps all its digits.

In the native viewer, a channel that doesn't read no longer stops the decoders on other channels, and
the message names the decoder. A read that fails as a recording opens no longer loses its decode
record or its references to decoded items, and a persistence view starts again by itself.

On a page, a decoder whose channel can't be read for a while no longer holds up the others, or other
views of the recording, and the decode record stays in use. Remove that decoder, and its reads stop.
A view taken off the page frees its decode after ten seconds, and shows what it did when it comes
back.

On the Open page, Save has every change you made before pressing it, and quick changes to notes are
all kept. A List filled while its view was hidden shows all its rows.

Pressing Remove twice in a row removes that decoder alone. It could remove the next one too, or stop
decoding on the page. A stretch ahead of the decode fills in once the decode reaches it, and the List
and the Text follow a changed decoder or a moved channel. A panel opened before the decode is ready
stays open. While › looks for the next item, a drag, a zoom or Escape ends the look where it is.

The List's limit of 150,000 items counts the parts of items too, and a persistence view over a long
span starts sooner and takes less memory.

For page authors, `settled()` waits for the `src`, `annotations` or `annotationsText` you just set,
and a sidecar's text set during a load, or together with a shape, takes effect whole. For Rust hosts,
dropping a `Decode` or a `Viewer` waits for no read, and `release` does. `Host::next_read` and
`Host::take` split a step around its read.

The Open page's editor changes only the fields you change. Applying a change to an annotation could
delete or rewrite its other fields. An annotation that names a generated one lost its own channels
and an empty text. A measure from a later version was deleted, and so was one of a channel the page
can't read. Channels were put in the recording's order, a label's lines were joined, and spaces
around a text were dropped. If you've saved a sidecar from that page, check the annotations you
changed.

A rate, a period, a pulse's width or duty, a decoded item's length or a duration can change on a
merged or stretched recording. Each now counts the ticks the channel's source recorded. Before, it
counted the recording's ticks that those land on, which moved each edge by up to a tick, so a steady
clock from a stretched source could read as one whose periods vary. A clock from a merged recording
can also keep periods it set aside as pauses, since the least jitter a measure allows is now one of
the source's ticks. If a page quotes a figure from such a recording, read it again. A recording of
one source with no stretch reads as it did.

`tickwave-select`'s `periods` keep their names and stay in the recording's ticks, which need not be
whole on a merged or stretched recording. A source a page's script writes gives `periods` in the
channel's source's ticks, as `sourceMin`, `sourceMedian`, `sourceMax` and `sourceSpan`, and a channel
its `map`.

For Rust hosts, a time within one channel is in its source's ticks, under a new name: the fields of
`PeriodStats`, `Recording::source_edges`, which `period_stats` and `measure_reading` take, and
`Recording::source_gap_ends` in place of `gap_ends`. An edge of a probe's `Pulse` is a `Tick`, on
the axis and in its source.

For Rust hosts that fetch a recording's bytes, the view crate has `Held`, which keeps fetched ranges
and says which a read lacks, and `Recording::from_footer`, which opens a recording from a footer
already read. `Recording::samples`, `Recording::overview` and `Recording::listed` give a span's
samples, its buckets at a level, and the gaps or breaks it needs of a list in pages.
`Recording::annotations` gives a bundled sidecar's annotations as far as a host has read them, a span
at a time, into a `PartsRead` the host keeps.
`Cache::another_file` lets recordings share one cache, and `Cache::resize` changes its size.

Decoding a slow or mostly silent line takes a fraction of the time it did, in the viewers and in
`tickwave decode`. With `--json`, the items of several analyses may interleave in another order; each
analysis's own keep theirs.

A finished recording whose lines change often decodes faster too. SWD takes about 60% less time than
it did, and cJTAG about a third less.

A decoder takes at most 65,536 edges as one frame. A longer frame is cut there, and the decoder starts
again. An item cut so says "end not decoded (too many edges)" in the viewers, and `too-dense` as its
`cut` in `tickwave decode --json`.

Around lost data, several readings change. In the native viewer, a pixel that holds many edges and
several gaps no longer counts the same edges once for each gap. In both viewers, a pixel read from
the overview leaves out its time high where it meets a gap, or where the channel's data starts or
ends, since the time lost was counted in it. On a page, a cursor where samples were lost or the
instrument paused shows a dash, as in the native viewer, where it gave the last sample before. The
label at the pointer gives no value in a pause either.

Between two cursors, a period that ends on the later one counts. Where a channel starts on an edge,
a cursor in its first pulse gives the pulse's width and period, not "at least" its width. A decoded
item's measure keeps its last edge on a source that a merge's stretch shortens.

Several figures give fewer digits, or a digit more, so that each says what its source supports. The
difference between two cursors' values stops at the coarser reading's last digit. A value just under
a power of ten reads to four figures, as 1.000 V. The time high of a pixel with few ticks reads as a
duty does. A recording's details give one tick of 400 MHz as 2.5 ns. The times in `tickwave info`,
in an editor's list and in a note's tooltip stop at the finest source's tick.

On a page, a label reads "unmeasured" over the samples lost before a channel's first and after its
last, and a cursor on a tick that two samples share reads the last of them. In the native viewer, a
charge, an energy or an integral over a span where nothing was measured is a dash, and a pointer in
a column where a channel's data starts no longer reads a pulse across a later gap.

On a page, a channel moved while a capture is shaped takes its lost spans with it, where a long list
of them stayed behind, and a pulse of a stretched channel keeps its width.

For Rust hosts, `probe::dense_from_overview` takes the channel's known span around the pixel and its
`m`, and `runs::sample_holding` gives the sample whose time holds a tick. `readouts` has
`format_difference`, `format_tick` and `finest_step`, and `Recording::source_edges_along` reads the
edges of a span of a source's own timeline.

In the native viewer, a decoder's changed setting could clear the selected item and say "The change
leaves no such item here" where the item was still there.

On a page, Enter in the list of decoders to add, or in the panel's Kinds list, takes the first choice
for what you typed. Typed quickly, it could take one from the list as it stood before.

In the native viewer, an input's list of channels could open behind the decoder dialog when the dialog
was opened a second time.

A decoder's inputs start on the channels you see under their names. That is the name you gave a
channel in a capture's list, or the one a page's `names` gives it, and the last part of a longer name
counts: `top.SDA` is SDA. Where one input still needs a channel and one channel is left, it starts
there. For Rust hosts, `Recipe::on_channels` takes the name each channel shows under.

In the native viewer, "Add decoder…" puts the keyboard in its find field, so you can type a decoder's
name at once, and its box is as tall as its list, where Cancel stood far below it.

In the native viewer, the panel's List and Text stay inside the panel. A label too long for its row
ends in "…", and a long line of text goes on in the rows under it. Beside the plot, the panel takes a
third of the window, from 360 to 480 points, as a page's does. For Rust hosts, `Panel::width_beside`
gives that width.

The panel's Text tab underlines text you shouldn't trust, and marks its row with !, in both viewers.
That is a byte with wrong parity or a framing error, and any other its track marks. The text you copy
or download has the ! too. For Rust hosts, `FieldDecl::with_wrong` says which of a field's names
means something is wrong.

Over "the window", the panel's List lists the items on screen, in both viewers. It could list others
to either side, as far as the decode had read.

An item you select on a page before the decode has reached it shows the rest of what is known about
it, such as the write that chose its register bank, once the decode gets there. The panel could leave
that out until the whole capture was decoded, or for good.

An item you selected stays in the panel's Selected tab when you move the view away from it, in the
native viewer as in a page, where it said the item wasn't decoded. In both, previous and next go on
from the item, not from the view, and a link brings the item it names into view, however far away.

The Text tab reads the stretch on screen when you are zoomed out too, in both viewers, where it said
"No text decoded here yet." until you zoomed in. The decoder decodes that stretch for the tab once
the view stands still, up to 150,000 items. An item you choose there, or in the List of a span, shows
in Selected without zooming in.

In a page, a span too long for the panel's List to decode kept a core busy while it was chosen, and
clicks on items did nothing until you chose another.

The lengths in the labels of the clock's and the sessions' items stop at the last digit their source's
tick supports: 7 ticks of 96 MHz read "70 ns", where they read "72.917 ns".

A cJTAG Check Packet that resets the controller ends its control level and its scan format on the
tracks, as a reset escape does. JTAG on cJTAG takes the reset too. It goes to Test-Logic-Reset, or
to Run-Test/Idle where the controller comes up offline, and a scan the reset interrupts says so. It
went on from the state before the reset. Test-Logic-Reset starts where the reset ends, so its id can
differ from 0.3.0's. If an annotation cites a TAP state over cJTAG, check it. Each of its bits shows
the time it was read at, where it said "from upstream".

A window over JTAG stops once nothing more starts in it, whatever is stacked on JTAG. A TAP state
that runs on past the window shows no end until a window reads as far as its end. An exact window
read on for that end where JTAG-DP was stacked on JTAG.

Where a recording ends or a gap begins inside an SWD transfer, tickwave gives no transfer there. It
could read one in the bits of the transfer cut short, always with an acknowledge other than OK, so
the WAITs, FAULTs and other errors it listed near the end of a recording or before a gap may not have
been there, nor in the counts of SWD's sessions. A selection sequence cut short could read as a
transfer too. A line reset of little more than 50 clocks that a gap follows at once now sets the
turnaround back to one cycle.

A recording still being written shows each SWD transfer as soon as it is over. The last four or more
stayed hidden until 212 more clocks came or the recording ended. Where a recording starts or a gap
ends inside a transfer, the bits of its rest are now seldom taken for transfers of their own, which
also hid some of the real ones after it.

The decode records that 0.3.0 wrote are stale, and a view decodes those recordings from the start.
`tickwave decode --record` writes them anew, as version 3 of the record. For an older one,
`tickwave decode --check` exits with status 3. The new ones are smaller for JTAG and cJTAG, and
about as long as before for SWD.

If a decoder breaks a rule of how decoders work, tickwave stops it there and says so.
`tickwave decode` writes the items that came before, says which decoder stopped, when and why, and
exits with status 1. Its `--json` ends with a line whose one key is `stopped`. Items a decoder leaves
open where its input ends are a warning, and a line of `left_open`. `annotations check --decode`
lists a stop as a problem, and `decode --check --full` exits with status 4. Both viewers and
`tickwave render` shade a track from where its decoder stopped, and in the viewers the pointer over
the shading says why.

For decoder authors, the contract is a new one, and a decoder written for 0.3.0 has to be written
again. A decoder reads its input a frame, an edge or an upstream item at a time, as a `WireDecoder`,
an `EdgeDecoder` or a `StackedDecoder`. It takes no turns, asks for no windows, and gives the same
items however the host reads. DECODING.md, "Writing a decoder", says where to begin. The contract's
version is one number, `CONTRACT`, and a host takes only decoders built for its own.

For decoder authors, a decoder can read a bus that comes in several widths. `Definition::with_lines`
declares its data lines with the counts it takes, such as 2, 4 or 8, and `Bound::lines` gives the
lines that have a channel, which `Edge::all_before` and `Edge::all_after` read as one number. A
recipe names a channel for each line, and how many it names is the width. Channels that make no
width of the bus are refused with what they lack, in both viewers and in `tickwave decode`. A
sequence of `ElementType::Lines` holds what up to 8 lines were at each clock, and a view writes them
in hex in the item's cells. `PortDecl::also` gives a port a second name, such as IO0 for SPI's MOSI,
and a form starts the port on a channel of either name.

For Rust hosts that run decoders:

- `Host::add` takes a `Factory` in place of a definition and a factory, and `Entry::new` a label and
  a `Factory`. A reference decoder's module gives its own: `swd::factory()`, or
  `adiv5::adi_factory()` and `adiv5::mem_factory()`. `Factory::frames`, `Factory::edges` and
  `Factory::items` make one of a decoder of yours, and `Factory::definition` gives back its
  definition.
- `Host::stopped` says where and why the host stopped a decoder that broke a rule, and
  `Host::left_open` which items it closed for one. `Got::heading` gives the label of an item a
  decoder reads.
- A decoder's `bind` gives a `Result`. Where the decoder can't read its input as it's bound, it gives a
  `Refusal`, made of a sentence, and the host stops that decoder where the input begins and shows the
  sentence as the reason. `Bound`'s settings each give a `Result` too, for `?`. One read as another
  type than it's declared stops the decoder, where it gave None, and so does a run of lines it doesn't
  declare. `Breach` has three more variants for these, and isn't `Copy`.
- The host stops a decoder that waits for a line it doesn't declare to change, where it read to the
  input's end and gave nothing.
- The decode crate's feature `testing` has checks for a decoder of yours that need no expected answers,
  over lines written in memory. They find what the host can't, such as something kept outside the
  state, or a frame given as whole where the input only ended.
- `Host::over` says whether an analysis gives nothing more: it has finished, or the host stopped it.
  Wait for a pass to end by that, as one that was stopped never finishes.
- The host's calls for turns, requests and replies are gone, and so is `interrupt`. `Host::step`
  reads and decodes. `Source::window` takes no flag to cancel it.
- The host lends `Source::window` a `Window` to fill, where the source made one. `Window::begin`
  gives it each port's level at its start, and `change`, `found` and `lost` tell it what comes
  after. `Window::new`, `Observed`, `Window::events` and `Window::from` are gone.
- A decoder sees nothing of a port that `Source::ports` says the source has no channel for, whatever
  the source tells of it.
- `Host::observed` is `edges_taken`, and counts edges. `Keeping::with_events` and `events` are
  `with_edges` and `edges`, `Checkpoint::observed` is `edges`, and `Kept::widest_observed` is
  `widest_edges`. `Host::stats` and `Stats` are gone.
- The decoders 0.3.0 had have new state versions: SWD's is 6, the clock's 3 and the others' 2.
- `HostOptions` holds `recent_at_most`, `open_at_most` and `window_steps`.
- An analysis you add to a chain that you have just restored to a checkpoint gets the chain's items
  from the start. It got only those past the checkpoint.
- An item's `cut` is an `Option<CutBy>`, which has a third value, `TooDense`. An element's `at` is
  the wire's tick it was sampled at. `Mode::Completed` and `Mode::Pieces` are `Mode::Whole` and
  `Mode::Parts`.
- A program that fills a `Store` itself calls `Store::fill`, and `Op` is gone.
- `Recipe::bind` takes no window. `Host::reads_past` says how far past its end a window's chain is
  read at first.
- What each reference decoder was built from is gone from its module: SWD's `Recogniser`, `Track`,
  `Transfer`, `Rise` and `BadSetting`, JTAG's `Tap`, `Clocked` and `Inputs`, and cJTAG's `Oscan`,
  `Lines`, `Change`, `Feed` and `JtagOnCjtag`.

A page that shows a recording while it's replaced on its server says so and asks for a reload, where
it could draw parts of both versions.

The native viewer says so too on a server that ignores `If-Range` or sends weak ETags, where it drew
the new recording's samples in the old one's place.

The native viewer reads on when a site publishes a recording again without changing it, or when
several servers behind one address each date their own copy, where it said that the recording had
changed on the server.

In Chromium, a recording opens on the next visit after a longer one took its place, where the page
said it was cut off, or drew nothing. And a view there reads on after a site is published again,
where it could download the whole recording.

A recording longer than 32 KiB opens from a server that takes a read of the file's end for one of
its start, as sirv does.

A sidecar with thousands of problems could freeze a page for most of a minute, and with more of them
the view showed none of its annotations. The problems now cost a moment, and the annotations without
one show. The Open page lists the first 100 problems and says how many more there are.

On a page, a recording with thousands of gaps or breaks took seconds to draw each frame. It draws in
a small part of that. Losses less than a pixel apart shade as one, as in the native viewer.

A recording whose overview is too coarse for its samples could use up a browser tab's memory. An
analog row on a page now reads at most 2,097,152 samples, and a view's rows hold at most 33,554,432
edges and samples between them. Past that a row draws its overview until you zoom in.

A view of more rows than a browser's canvas holds was blank. It now draws at a lower resolution. If
they still don't fit, it draws the first that do, some 800 analog rows or 2,300 digital ones, and
says how many it shows.

A page waited for ever on a request its server never answered: an open showed an empty view, and
that stretch couldn't be read again until a reload. It now asks a second time after 5 s and gives up
after 30, and an open says that it is still loading.

A recording whose address on a page's own site leads to another site opens, where the page said that
no answer came.

The native viewer stops asking for a recording that was replaced on its server. It asked every 3 s
for as long as it was open.

On a page, 150,000 annotations painting over one another left the plot blank, and a title of
megabytes took hundreds of megabytes to show. Both show now, a long title by its first 1,000
characters.

A click on a chart's point opens the page's view even before the view's script has loaded, where it
closed the popover and opened nothing. A drag that begins on an inset's plot no longer selects the
text around it.

A page lets go of a recording 10 s after the last element showing it is gone, so the browser can take
back the memory it took. A recording that the decoder stops on no longer keeps the page's others from
reading, and can be read again.

On a page, the views, insets and references of a recording share one list of the annotations it
bundles, where each kept a copy of its own. Many references to a large recording could use up a
browser tab's memory. A bundled hand-written sidecar is worked through once at the first read, not
twice.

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

A merge keeps generated annotations on the edges they mark. Where a merge was stretched, or ticked
at its fastest recording's rate, an annotation could lie a tick off and lose its first or last edge,
and its measure then read short. `tickwave annotations check` passes those files, so check the
measures in a merge you made that way against the recordings it came from, or merge them again. An
annotation also goes along where `--offset` moves the channel it measures, or all its channels alike
where one instrument recorded them.

A steady analog channel reads to four significant figures, where a 3.3 V rail read "3 V". A capture
trimmed as it's converted reads as finely as the whole one, where a few kept samples could read
coarser or as 0 V. The values stored were right, and content ids don't change. Convert the capture
again to correct its recording.

Save on a capture, in both viewers, writes one file with everything you made on it: the notes and
decoders are in the recording. Save left them in a sidecar you had to save too. On the Open page,
Save on a recording you've just saved takes in what you've added since. Save with its sidecar is
gone from Save's menu, as Save does it.

A recording you save on the Open page or in the native viewer opens on the stretch of time you were
looking at, in any viewer and in `tickwave render`. One saved in the native viewer also opens without
the channels you'd hidden, and so does the capture that Save a copy writes. They opened on the whole
capture with every channel shown. A sidecar you save in its place keeps the `[view]` table it has.
Where a recording opens with channels hidden, + Row under the rows brings one back. For Rust hosts,
`edit::Op::View` sets that table.

A capture can take the setup of a recording you've saved: its channels' names, units and order, the
ones it hides, and its decoders. In both viewers, choose Take names and decoders from a recording… under
the capture's name. It goes by the instrument's own name for each channel, and leaves out channels that
the recording doesn't have.

A drag that starts at the very end of a row no longer trims the channel, and a click there places a
cursor. The bars that trim lie just outside the data, and Escape takes back the trim you just
made.

Dragging a recording's grip left, in a merge, moves it by the distance you drag. Both viewers
scrolled the window for as long as you held the grip there, and the recording went with it.

In a capture you haven't saved yet, a drag by a row's grip moves the row or moves its channel in time,
whichever way it sets off. It did both at once: a row you put elsewhere could end up later or earlier by
as far as your hand went sideways, or by a nanosecond to meet an edge nearby, and Save wrote it so.

On the Open page, a row dragged by its grip goes as far as you drag it. It stopped after one place.

In a view of a few rows, the label at the pointer goes over the time axis when its lines don't fit
beside the row. It went on one line over the next row, where the edge you want next can be.

Three refusals say what to do. A Logic 2 `.sal` file gets the steps to export one tickwave reads. A
sidecar opened with a capture is listed as left out, where it was ignored. And a sidecar's TOML that
doesn't read gives the reason on one line: the native viewer's list ended before it.

The native viewer's Channels menu lists a capture's channels under the names you gave them, stays
open as you tick, and shows as many as the window has room for. A menu over the plot keeps the
pointer from reading the row under it. Measure calls a capture's channels by the names you've typed,
before Save writes them too.

While the Open page previews a merge, "Add decoder…" and the panel say to save the merge first. The
menu's entry did nothing.

Save in the native viewer and on the Open page cuts a capture, and places its notes, where the view
shows them. Where you left out the channel that began first, as an analog channel of a Saleae export
can, both landed later than shown by the time between the starts, and a trim could lose the edges it
held.

A VCD from a simulator converts whole, in `tickwave convert`, on the Open page and in the native
viewer. A bus comes as a channel for each bit, `data[7]` to `data[0]`, and a signal has a gap for as
long as its level is unknown. A signal that was unknown at any time was left out before, and so was
every bus, which often left nothing to convert. Files from GHDL and from `fst2vcd` convert too, and
so do sigrok's with a space in a channel's name.

A Saleae export converts where a digital channel paused, with a gap there, and where an analog
channel was downsampled. sigrok sessions and VCD files convert faster, and a sigrok session takes
less memory by more than the size of its file. For Rust hosts, `sigrok::Session` and `vcd::Dump`
read a file once for all of a conversion's passes, and `vcd::read_from` takes any `Read`.
`input::read_all` is gone.

The native viewer's editor opens a sidecar from a later version whose `measure` holds a key it
doesn't know, and keeps the key when you save. It changes only the fields you change too. An
annotation that names a generated one used to lose an empty `kind` when you changed another field.
Where such an annotation has channels of its own, the form shows those.

A note's text over several lines, written into a sidecar with Windows line ends, reads as you typed
it, with no carriage returns in it. The rest of such a file keeps its line ends.

Saving the view in a sidecar that has a table under `[view]`, as a later version may write, wrote
that table twice. The file couldn't be read after that. The table stays as it is.

A page reads a sidecar's included files whatever their names hold. One with `#`, `?`, `%` or `:` in
its name was looked for elsewhere, and the page showed no annotations. A name with a folder in it is
refused, as `tickwave annotations check` refuses it, and nothing is fetched for it.

A page shows channels whose names hold a space, such as those of a recording called
`capture (1).tickwave` in a merge. On your own pages, `channels` takes a JSON list for them:
`channels='["CLK", "I (verge)"]'`.

A `window` or an inset's `pad` that doesn't read is said in the element's notice, and so is a window
that starts past the recording's end.

A series name takes lower-case letters, digits, `_` and `-` everywhere: in a page's `series`, a
chart's `colour` and a sidecar's `series`. In a sidecar, tickwave 0.3.0 calls a `-` there a problem.
`tickwave chart` doesn't write a chart file that a page would refuse.

`tickwave info --drift` and `tickwave verify` name each recording by its file, and give the
`--stretch` to merge again with where it's certain which recording that is. They counted instruments
from 0 where `--stretch` counts recordings from 1, so on a merge of three or more the option typed
from them could stretch the wrong recording. If you merged with a `--stretch` taken from them, check
which recording it went to.

Some arguments that read as another time than meant are refused:

- `--align` with two marks takes a unit on each number, as its guide says. One without was seconds,
  where a number without a unit is ticks everywhere else.
- `--window` and `--keep` take a unit on both ends or on neither, 0 aside. `1..2ms` was tick 1 to
  2 ms.
- `--keep` refuses three dots. `0...5ms` kept 0 to 0.5 ms.

`--channel`, `--offset`, `--keep` and `--unit` split at the last `=`, so they take a channel whose
name holds one. A new name can't hold one any more. `tickwave open --native` passes on a `--window`
that starts before 0.

A merge keeps two things it could drop without a word: a sample the instrument lost at the very end
of a recording, also where you trim only its start, and a gap that ends on the last tick of a
recording stretched by less than 1, whose level then read as known. `tickwave verify --against`
refuses a merge that lacks one, so merge those recordings again.

A merge, and Save on one, takes more of what it's given:

- an alignment given as a time, where the merge ticks at its fastest recording's rate, or over 100
  times as fast
- a recording with an analog channel trimmed to no sample
- a recording stretched by less than 1 whose last edge or sample met the merge's end
- a channel cut before a stretch of samples on a finer grid than the part it keeps, in a conversion
  too
- a channel whose file holds an empty block outside the merge's span

A merge of a merge leaves its title and metadata off the recordings in it that had none.

A merge leaves out a sidecar made for another recording, and says so with both ids. If you converted
a capture again and left its old sidecar beside it, a merge carried the annotations at their old
times, and the merged recording passed its check. Check the annotations of a merge you made that
way.

Declare a role with a colour of its own, and the others keep theirs. The trace's colour goes to the first
role that declares none, where it went to the first in the list alone, and a decoder's `probe` turned to
ink behind a role that you had added.

A merge carries the roles that a hand-written sidecar declares where a generated annotation paints
with one, and keeps the order the sidecar includes its files in. It leaves out a generated
annotation that breaks a rule in its own recording, and names it with the reason, where it dropped a
channel that doesn't exist or carried an annotation from past the recording's end. Two recordings
whose sidecars declare such a role differently stop a merge, which names the role and both files.

For Rust hosts, the import crate's `merge::Note` gains `LinesLeftOut` and `OtherRecording`, which a
full match has to take, and `recording::Opened` has a `left_out` field.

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

Each release comes with `tickwave-web-vX.Y.Z.zip`, the files a page needs to show recordings, for
serving them from a site of your own.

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

`tickwave convert` and `tickwave verify --against` name the `.sr` or `.vcd` file they can't read.

`tickwave render --channel`, given a name the recording has no channel by, lists the channels it
has.

`-o -` no longer writes a file called `-`. `tickwave render` takes it as standard output, and keeps
a PNG off a terminal. The other commands refuse it.

A command whose output replaces a file says so on standard error. `tickwave repair` says it of each
generator's file it writes beside its output too.

Ctrl-C, or closing the terminal, during a conversion or any other command that writes a file no
longer leaves a `tickwave-….partial` beside its output.

`tickwave --help` is one short page: a line on each command, and an example of each. `tickwave
<command> --help` has the rest, wrapped to the terminal, and no longer leaves options such as `-o`
and `--title` unexplained. `-h` after a command gives a summary.

A conversion, a merge, a `repair` or a `recut` says in one line what it made: how many channels, how
long, and the file's size. No command's lines have the time, `INFO` and the program's name in front,
and a line that warns starts with "Warning:". `-v` or `--verbose` puts them back, and adds the
blocks, the content id and how long it took. Standard output is as it was.

For Rust hosts, `Writer::edges` takes many of a channel's edges in one call and writes the file that
`edge` writes for each of them. A recorder of fast wires keeps up on one thread where single calls
fell behind: it takes about a quarter of their time. `Writer::channels` lends out the digital
channels, to fill from several threads at once, and the file stays the same. With `Threads::Pool`, a
block's edges are coded on the other threads too, so closing one no longer holds up its caller.
`Writer::samples` takes many of an analog channel's samples in one call, in the type it stores them
in. `Writer::edges_all` takes the edges of all digital channels at once and shares them out over
threads by itself, and `cut::Cutter` makes them of a logic analyzer's samples. The option
`Compression` is called `Threads` now, as it decides about more: `Spread` is `Caller`, and `Offload`
is `Pool`.

Recordings of digital channels are smaller: at level 3 by about a third for two debug probes' traffic,
and at level 19, the default, by 5 to 6 %. At that level they also take under half the work to
compress. A sigrok session of 16 digital channels converts in 0.7 s where it took 1.8, and one of
three analog channels in 1.6 s where it took 2.8. Merging two recordings takes about a third of the
time it did, and repairing one a third to a half.

A recorder in Rust that sets no overview shift gets one that suits its channels. Its files were many
times as large without one, and took far longer to write.

Long digital channels read faster, in both viewers and on the command line. In the native viewer and
on the command line, so do the samples a scope stored as whole numbers, and a persistence view of an
analog channel drawn as a line.

The native viewer turns between day and night as the web page does: it dips to the new face's page
colour and comes back up in it. For Rust hosts, `KeptFace::wear` of the desktop crate does so in any
window that calls the crate's `install`, and `KeptFace::switch` draws the pages' day and night switch in a
bar of the app's.

A decoder says which of its kinds are errors, with `KindDecl::error`: SWD's FAULT, missing or
invalid acknowledge and wrong parity, JTAG-DP's invalid acknowledge, I2C's address without an answer
and refused byte, SMBus's wrong PEC and time-out, a UART's framing and parity errors, and CAN's
faults. Nothing a healthy bus does is one, such as an SWD WAIT. JTAG-DP gave such an acknowledge no
item of its own before; decode records that hold its items have to be written again.

A decoder also says which row stands for it where a view has room for one, with `Schema::with_lead`,
and what each element of a sequence is, with `SeqDecl::with_names`: the eight bits of an SWD request
are `start`, `APnDP` and so on.

A kind whose items another item says more of names that one's kind with `KindDecl::with_read_as`: an
SWD FAULT is read as its transfer, and a cJTAG frame as its packet.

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
