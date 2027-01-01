# The native viewer

tickwave's app, `tickwave-viewer`, is [the viewer](viewer.md) as a program of its own. It opens a
capture, the file your logic analyser saved, or a recording, tickwave's own copy of one in a
`.tickwave` file. You move, measure and read a bus as you do in the browser, so this page only has
how to get the app running, and what's different in it.

![The app's window with the example it starts with, identify-swd.tickwave, in a tab. The view is on a debug probe's first read: over the wires SWCLK and SWDIO is the decoder's row, SWD, which says "Read DP 0x00: OK, 0x6BA02477". Under them is that read's card, with its parts from the request 0xA5 to the data 0x6BA02477, and the two wires at the same moment. The foot counts 0 errors, 175 SWD transfers and 5 notes](img/native-viewer/window-day.webp)

To look at one capture, use [the Open
page](https://escapement-project.github.io/tickwave/open.html). There's nothing to install, for you
or for whoever you send it to. The app is worth having if you look at captures often:

- **It saves to your own files.** Press Save, and your notes are in the file you opened. The Open
  page can only give you a new file to download.
- **It works offline, and has no browser around it.** A large capture is converted on all of your
  processor's cores, and doesn't have to fit in a tab's memory.
- **It opens a recording from any address.** The page can only do that if the site lets other sites
  read its files.
- **It does a few things [the page doesn't](#what-the-page-doesnt-have),** such as following a recording
  while it's still being written, or searching your notes.

## Getting it

Each [release](https://github.com/Escapement-Project/tickwave/releases) has the app for three
systems:

| Your computer | The file to get |
|---|---|
| Linux on x86-64 | `tickwave-viewer-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` |
| A Mac with Apple silicon | `tickwave-viewer-vX.Y.Z-aarch64-apple-darwin.tar.gz` |
| Windows on x86-64 | `tickwave-viewer-vX.Y.Z-x86_64-pc-windows-msvc.zip` |

Unpack it, and run `tickwave-viewer` (`tickwave-viewer.exe` on Windows) in the folder you get.
There's no installer. On Linux it needs glibc 2.35, which Ubuntu has from 22.04 on.

You can [check the download](converter.md#getting-it) first, or [build the app
yourself](../../README.md#native-viewer).

On macOS and Windows it passes its tests, but nobody has used it there by hand yet. If something's
wrong, please [say so](https://github.com/Escapement-Project/tickwave/issues).

### If macOS or Windows stops it

The macOS and Windows programs aren't signed, so your system stops them the first time.

**On a Mac**, open Terminal in the folder you unpacked, and take off the mark that macOS puts on a
download:

```sh
xattr -d com.apple.quarantine tickwave-viewer
```

Or try to open the program, then go to Privacy & Security in System Settings, and press Open Anyway.
The button is there [for about an
hour](https://support.apple.com/guide/mac-help/open-a-mac-app-from-an-unknown-developer-mh40616/mac)
after you tried.

**On Windows**, it says "Windows protected your PC". Press More info, then Run anyway. If Smart App
Control is on, that can block the app altogether. Use the Open page then.

### Double-clicking a recording on Linux

The Linux archive also has a launcher. It puts tickwave in your desktop's menu, opens a `.tickwave`
file in it when you double-click one, and gives those files its icon. In the folder you unpacked:

```sh
app=io.github.escapement_project.Tickwave
bin="$HOME/.local/bin/tickwave-viewer"
share="${XDG_DATA_HOME:-$HOME/.local/share}"

install -Dm755 tickwave-viewer "$bin"
install -Dm644 linux/$app.desktop -t "$share/applications"
install -Dm644 linux/tickwave.xml -t "$share/mime/packages"
install -Dm644 icons/tickwave-128.png \
    "$share/icons/hicolor/128x128/apps/$app.png"
install -Dm644 icons/tickwave-128.png \
    "$share/icons/hicolor/128x128/mimetypes/application-x-tickwave.png"
desktop-file-edit --set-exec="\"$bin\" -- %f" \
    --set-key=TryExec --set-value="$bin" \
    "$share/applications/$app.desktop"
update-mime-database "$share/mime"
update-desktop-database "$share/applications"
xdg-mime default $app.desktop application/x-tickwave
```

That's for your account only. The commands come from the packages `desktop-file-utils`,
`shared-mime-info` and `xdg-utils`, if you don't have them. If you built the app yourself, it's in
`target/release`, and `linux` and `icons` are in `crates/viewer`.

## Opening something

Press Ctrl+O (Cmd+O on a Mac), or drop a file on the window. Open another…, under the name of a recording
you have open, does the same. For a Logic 2 export, press the arrow beside Choose files in an empty tab,
and Choose a folder. The app takes [what the Open page takes](viewer.md#opening-a-recording), and converts
a capture first. If you have nothing to open yet, there are two examples in an empty tab. A few things are
different:

- **What you opened last** is listed in an empty tab, which Ctrl+T gives you. It has the last ten, each
  with its first six channels drawn small. An address with a `?` in it isn't kept, because that part can
  hold a password.
- **A recording you've had open before opens as you left it:** the stretch, the channels you hid, moved or
  put in one row, the cursors, and your decoders and persistence views. Reset the view to how it was saved,
  under the recording's name, undoes all that but for the channels in one row, and the same entry then
  brings it back.
- **Notes beside a recording open with it.** You only choose `capture.tickwave`, and the app finds
  `capture.annotations.toml` next to it. That's its sidecar, a text file of notes and decoders. Open
  annotations from a file…, under the recording's name, takes another one.
- **A recording you drop opens in a tab.** On the page, dropping it on the recording you have adds it to
  that one. Here [Add a recording to this one…](#merging-recordings) does that. Drop a sidecar, and it
  opens on the recording in front.
- **Several recordings in a folder or a zip** get a list, and the one you choose opens in its tab. For
  another one, press the recording's name, and Back to the list of 4 recordings, or however many there are.
- **An address** goes in the field in an empty tab, or in the one that Ctrl+L gives you over a recording.
  It has to be a recording's. If there's a sidecar, give its address too, because the app doesn't look for
  one. You only download the parts you look at, if the server can send parts of a file.

### Tabs and windows

Each recording you open gets a tab. Open one that you have already, and its tab comes to the front. Drag
a tab to move it along the row. An orange dot means there's something in it you haven't saved.

| Key | What it does |
|---|---|
| Ctrl+T | opens an empty tab |
| Ctrl+W, or a middle click on a tab | closes the tab |
| Ctrl+Tab and Ctrl+Shift+Tab | go to the next tab and the one before |
| Ctrl+1 to Ctrl+9 | go to a tab by its place |
| Ctrl+N | opens another window |
| Ctrl+Q | closes the window and all its tabs |

On a Mac, press Control for the two with Tab, and Cmd for the others.

Start the app again without a file, and your tabs are back. Each one behind opens when you go to it. With
several windows, you get the tabs of the one you closed last.

For two recordings side by side, press Ctrl+N and open the other one there.

Open a recording from your file manager or a terminal, and it goes to the window that has it open
already. If none has, an empty window takes it, or else it gets a tab in the window you used last. It also
gets a tab of its own if the file or its notes have changed on your disk since you opened it.

### A recording that's still being written

Open a `.tickwave` file while a program is still recording into it. You see what there is so far, and the
end moves along as more comes. A dot at the end of the strip over the plot breathes for as long as it does.

- **Move or zoom, and the view stays where you put it.** Press End, or Follow at the right end of the
  strip, to go along with the end again. Press Follow once more to stay where you are.
- **You can write notes and add decoders,** and save them once the recording is finished. What the
  recording program noted can be edited then too.
- **Decoded rows lag behind,** and more so the longer the recording gets, because the decoders read it
  from the start each time. What they haven't read yet is hatched.
- **When it's finished, you have the finished recording.** It opens in place of the one you were
  following, on the same stretch, with your cursors, notes and decoders.

If nothing comes for ten seconds, the end of the strip counts how long it's been. Whatever was writing it
may have crashed. Press Repair a copy under the count, and you get a finished recording of what there is,
such as `capture-repaired.tickwave`. Yours stays as it is.

The app only follows a file on your disk, not one at an address or in a zip.

### From the command line

```sh
tickwave-viewer capture.sr
tickwave-viewer https://example.org/capture.tickwave
tickwave-viewer --at first-read capture.tickwave
```

It takes a capture, a folder, a zip, a recording or a recording's address. You can also say what to open
on:

| Option | What it does |
|---|---|
| `--at first-read` | opens at a note, by its id, or at a [decoded item](viewer.md#citing-a-decoded-item) |
| `--window '377.09 ms..377.25 ms'` | opens on that stretch |
| `--cursor 377.2ms` | puts a cursor there. Give it twice for A and B |
| `--persistence rises` | opens on that [persistence view](viewer.md#persistence-views) |
| `--sidecar notes.toml` | takes that sidecar for a recording, a file or an address, and not the one beside it |
| `--module one_wire.wasm` | loads [somebody else's decoders](decoders.md#a-decoder-somebody-else-built). Give it again for another file |
| `--new-window` | opens a new window, not a tab |

If you have the `tickwave` command too, `tickwave open` starts the app and takes the same options. The
app has to be beside `tickwave`, or on your `PATH`.

## Where things are

The recording's name is at the top left, beside the drawing of the whole recording. Press it for how long
that is, which program made the file, and what it was made from. All details has the rest of what the file says.

Under that is what you can do with the recording, as on the Open page: open another, export it, take a
picture of it, or change the [settings](#settings). What you can't do right now is there too,
with why. In a small window, scroll for the rest.

Under the name, Note [writes a note](#saving-your-notes), and Send it, the arrow out of a box beside it,
[sends the recording](#sending-a-recording).

+ Row, under the last row's name, has every row you can add: a hidden channel or decoder, [a new
decoder](viewer.md#adding-a-decoder), or [another recording's](#merging-recordings). A decoder's name opens its
settings over the plot, and what you change there shows at once. If you've changed several and want them all
back as the recording has them, Use the recording's settings is under the recording's name. Use my settings, in
the same place, then brings yours back.

Press a channel's name for what you can do with its row. All of the channel is drawn small there, with how
far its values go or how many edges it has. Keep it at the top, there or under a decoder's settings, holds
the row in sight while the others scroll. The rows you keep are still there the next time you open the
recording. They aren't saved in it.

Hide it, in the same places, takes a channel or a decoder out of the way until you bring it back with + Row.
A decoder goes on decoding while it's hidden, so you still have its list, its errors and your notes on what
it found.

To see several analog channels against each other, [put them in one row](viewer.md#channels-in-one-row):
take a row by its grip and let it go over the middle of another, which has a dashed line round it while
you're there. Each has its name on a line of its own, with a × after it that gives the channel its row back.
A channel's name and its menu have both as well. If it wasn't what you wanted, press Undo over the foot, or
Ctrl+Z. In a merge, or a capture you haven't saved yet, save it first.

The decoders and your notes are at the foot, under the plot. Press one for its list. What you click there,
or on the plot, shows on a card beside the list. If the window is too narrow for both, the card takes the
list's place, and the arrow at its top brings the list back. Drag the bar over them to give them more room.

[Undo and redo](viewer.md#undo-and-redo) are as on the page, with the same keys, and each tab has its own.
On a recording that's still being written, you can take back what you did to it too. Once it's finished,
the notes and decoders you added stay, and Undo goes on with your rows and persistence views.

What the app has to say stands in a box beside the name, over the plot: what's still loading, what went
wrong, where a copy went. If there's something you can do about it, the button for that is in the box.
The × puts the box away.

Save a picture of this window… gives you a PNG of the rows that the window shows, so make the window taller
for more. Name it `.svg` for an SVG, which has them all. While you set a capture up, both have the channels
you keep, under the names you gave them. In a persistence view, they say over the plot what it's of.

If you know the Open page, its day and night switch is in the [settings](#settings) here. The app follows
your desktop until you choose Day or Night.

[The keys](viewer.md#keys) are the same, except that Decoders has no tabs to go through, and that End
follows a recording that's being written. Home and End also work if you haven't clicked in the plot. Press
F1, and the app lists every key it has.

## Right-clicking

| What you right-click | What you can do |
|---|---|
| something decoded, on its row or in its list | Copy its value, Copy its citation, Note this…, Copy for a page, Lay every … over the others |
| a note, over the plot or in the list of notes | Edit…, Copy its id, Move up in the file, Move down in the file, Copy for a page, Lay every … over the others |
| what's from A to B | Zoom to it, Note this…, Save A to B as a recording…, Copy for a page, Open in the browser |
| a channel, on its row or its name | Move up, Move down, Keep it at the top and Hide it, for an analog one Fit its values to the window, Put it in one row with the one over or under it, Give … a row of its own and Digital from …, and for a digital one A row of how long each pulse lasts and Lay every … over the others. One that was worked out from others has Take it out, and a digital one made from an analog one also Change its levels…. Its name opens the same entries. A capture you haven't saved yet has more, such as Rename… |
| a decoder, on its name or on its row where nothing is decoded | Settings…, Show its wires and rows, List what it found, Move up, Move down, Keep it at the top, Hide it and Take it off, which takes off every decoder that reads it too |

In the lists and at a decoder's name, the Menu key and Shift+F10 open it too.

- **Lay every rise of SCL over the others** opens [a persistence view](#setting-up-a-persistence-view)
  of the edge nearest the pointer, and has a small picture of it. On something decoded it's every one of
  that kind, such as every I2C transfer, and with cursors A and B set, only those between them.
- **A row of how long each pulse lasts** goes under the channel, with [a dot for each
  pulse](render.md#how-long-the-pulses-last). One bad pulse in a long capture stands out there in orange.
  Point at a dot to read how long its pulse is, and click it to put A and B on the pulse's two ends. The ×
  beside the row's name takes the row away.
- **Note this…** starts a note on that stretch. For something decoded, it also fills in the channels it
  was read from.
- **Save A to B as a recording…** writes that stretch to a file of its own, [with its notes and
  decoders](converter.md#cutting-a-part-out-of-a-recording). The recording you have open stays as it
  is.
- **Copy for a page** gives you the HTML that shows it on [a page of your own](../../web/README.md#the-elements).
  Put the recording beside the page, and the sidecar if yours is a separate file. A page shows what's in
  those files, so save your notes and decoders first.
- **Open in the browser** shows the same stretch in the web viewer. A recording you opened from an
  address opens on the Open page, with A and B where they are. For a file, you need the `tickwave`
  command, beside the app or on your `PATH`. Your recording doesn't leave the computer, and the page
  can read it until you close the app.

## Settings

Press Ctrl+, or choose Settings… under the recording's name. What you change there takes effect as you
press it, in every tab, and it's still so the next time you start the app. They stay open while you use
the plot, so you can try one. Press Ctrl+, again to close them.

| Setting | What you can choose |
|---|---|
| The wheel | whether it zooms in time over the rows, or scrolls them. If it scrolls them, hold Ctrl to zoom |
| Decoded values | hex, decimal or binary. An error keeps the words its decoder has for it, the bytes at the end of a transfer's line stay hex, and a count or a length is always decimal |
| Analog rows | whether each has its whole scale at first, or always fits what's in view. If it always fits, you can't move its scale by hand |
| Memory for decoded items | how much of a long list stays decoded |
| Day and night | it follows your desktop until you choose one |
| Size of text and controls | from 85 % to 150 %. Ctrl++ and Ctrl+− change it too, and Ctrl+0 puts it back |
| Open a recording where I left it | turn it off, and a recording opens as it was saved. The decoders and persistence views you've added and not saved, and the channels you've put in one row, are there all the same |

A list with more in it than the memory holds keeps what's around the part on the screen. If you go far
from there, you wait a moment while the rest is decoded. The drawing under the slider shows which part of
the list stays decoded, and the line under that says how much of it.

## What the page doesn't have

- **Follow a recording** [that's still being written](#a-recording-thats-still-being-written).
- **Search the notes.** Press notes at the foot for a list of them all. Type part of a label or an id, or
  choose a kind, and click a note to go to it. If any couldn't be shown, it says which and why, and
  Edit one… opens them all the same.
- **Measure between two recordings before you've merged them.** [Every
  pair](viewer.md#from-one-channels-edge-to-anothers) works while you're still lining them up, and so
  does a decoder over wires of both.

## Setting up a persistence view

A [persistence view](viewer.md#persistence-views) lays every rise of a clock, say, or every transfer over
the others, so the one that's late or different stands out. Press persistence at the foot, and you have
one of the clock's rises. If no channel looks like a clock, it takes the one with the most edges. Press
the same entry again, and the plot is back as you left it.

- **What is laid over the others** is in the sentence on the plot: At every rise of SCL. Choose falls, or
  another channel, or something decoded or a kind of note. The bin beside it takes the view away, and Undo
  brings it back.
- **The rows are the view's own.** + Row adds one, and the × beside a name takes that row out.
- **How much shows around each one** is yours to zoom and drag, as in the plot. Home goes back to what it
  opened with.
- **Where in the recording to look** is up to the window in the strip. The strip has a mark at each place
  that's laid over the others. Drag an end of the window, and only those inside it count.

To have a second view beside the first, go back to the plot and [right-click](#right-clicking) what you
want it of. A dropdown before the sentence then has both.

Save puts the views you've changed with your notes, as [`[[persistence]]`
tables](../../ANNOTATIONS.md#persistence), and they show on the Open page and in `tickwave render` too. If
you don't save, they're still there next time, on this computer. One you've only looked at isn't kept.

## Saving your notes

Press Note, under the recording's name or on the card of what you've selected, and you write one [as on the
page](viewer.md#editing-annotations): cursors A and B are its two ends. Press it again to let the note go. On
a note's own card, the pencil changes it and the bin takes it out. A note that [an agent
wrote](converter.md#letting-an-agent-write-notes) has the bin too, and leaves the agent's file when you next
save. Once you've changed something, there's a Save button beside the recording's name, and Ctrl+S does the
same. It writes to your disk. Where depends on where the notes are:

| Your notes are | Save writes |
|---|---|
| in the recording, or you've just started | the recording's own file |
| in a sidecar | that sidecar |
| on a recording from an address or a zip | a file you choose, the first time |
| on a recording you've [added a channel to](#naming-and-trimming-a-capture) | a new recording you choose a name for, the first time |

The channels in your file stay as they were captured. Save also keeps the stretch you have on the
screen, the order of the rows, and which channels and decoders are hidden, and the recording opens that
way for whoever you send it to. For the whole of it, press Home before you save. You can save those without
writing a note, by Ctrl+S or Save how it opens, under the recording's name. The app doesn't ask about them
when you close it.

If you close a tab or the window before you've saved, the app asks. To go back to the last save, press the
arrow on Save and choose Discard the changes. That puts back the decoders, the persistence views and which
channels share a row too.

The list goes by time, and the file keeps an order of its own. To move a note in the file, click it and
press Alt+↑ or Alt+↓.

A decoder you add or change is saved with the notes, and so is which errors you expect and which channels
share a row. The app doesn't ask about those, because the recording opens with them next time, on this
computer. Anybody you send the file to only has them if you save.

If another program changed the notes on your disk in the meantime, Save says they "changed on disk",
and doesn't write over them. Save yours as a copy, as below, and open the file again.

There are more ways to save:

- **Save the notes and decoders on their own…** puts them in a sidecar, for a page that keeps the two
  apart. Save writes that file from then on. It's behind the arrow on Save, or under the recording's name
  while there's nothing to save.
- **Save a copy of the recording with the notes…**, behind the arrow on Save, leaves the file you opened as
  it is. [Send](#sending-a-recording) makes the same copy.
- **Save A to B as a recording…** does too, and the new file only has the stretch. It's the scissors between
  the flags of A and B, and in what a right-click there gives you.

If agents wrote some of the notes, Agents' notes too is behind the arrow as well. Without its tick, the first
two leave those notes out. They stay in your own recording, and Save keeps them there.

Tick What was decoded too in the same place for a long capture. The recording then has [its decode
record](converter.md#writing-the-decode-into-the-recording), and opens with the decoding done. The app
decodes all of it as you tick it, and then says how much that adds to the file. The tick is for the recording
that Save writes as well as for a copy. If the notes are in a sidecar, Save leaves the recording alone, so
there it's only for the copy.

A recording that has a decode record already keeps it, and the tick is on. If you change the decoders, Save
decodes it again first. You can go on working meanwhile, or press Cancel beside the recording's name, which
leaves your changes unsaved.

## Sending a recording

Press Send it, under the recording's name:

- **The file** has your notes and decoders in it, whether you've saved them or not. The recording you have
  open stays as it is. If you've added nothing, the new file is the one you opened, byte for byte. To send it
  without the notes that agents wrote, take the tick off Agents' notes too. With [What was decoded
  too](#saving-your-notes) it opens with its decoding done.
- **A link to this window** opens the recording on the Open page, at the stretch you have on screen. It only
  works for a recording you opened from an address. What you haven't put at that address doesn't go along.
- **Copy for a page and Open in the browser** are the two [a right-click has](#right-clicking), for all that's
  on screen.

## Naming and trimming a capture

You set a capture up in its own rows, [as on the page](converter.md#converting-in-a-browser). Each has
a tick to leave the channel out and a field for its name, and an analog one has a field for its unit.
Enter goes on to the next name. Press the name the channel has in the capture for the rest of it: how
far it's moved, and what's kept of it.

The name at the top left is what the file will be called, and you can type another. The arrow beside it
has the title, the sample rate and how hard the file is packed. What the app left out of the capture, or
worked out for itself, is said under the rows.

For a current from a shunt, a power or a difference, press + Row and choose A channel worked out from
others…. You fill it in [as on the page](converter.md#working-out-a-current-in-the-view), and see the
result over the whole capture before you add it.

If you recorded a UART line, or any other digital one, as an analog channel V, right-click its trace and
choose Digital from V…. Two levels then lie on the trace. Drag them to where the line should turn [high
and low](converter.md#a-digital-channel-from-an-analog-one), and the new row under it follows. Point at
one of its edges to see the sample that made it. Once they're right, press Add the row. For other levels
later, press the new channel's name and choose Change its levels….

A recording you've already saved can have one too, if there's an analog channel in it. No file has the
new channel until you press Save, which asks for a name and leaves the recording you opened as it is. Your
notes and decoders are in the new file as well, and Save writes that one from then on. To go back instead,
press the arrow on Save and choose Discard the changes. For a recording at an address, the app first
downloads all of it, and the form shows how much has come. One over 1 GiB you have to download yourself.

To get rid of one, press its name and choose Take it out. The channels it came from stay. This also makes a
recording that Save asks a name for, and Discard the changes brings the channel back. A channel that one of
your notes is on can't go, so change the note first.

A right-click on a row has Rename…, which takes you to its name. On a voltage it also has Work out a
current from it…, for a sensor's output.

Save asks where the recording should go, and offers the capture's own folder. The recording then
opens in place of the capture. Shape again, under its name, takes you back to the capture as you set it
up. If you've added notes to the recording since, they aren't on the capture, so the app asks first.

## Merging recordings

Press + Row and choose Add a recording to this one… to put another recording or another capture on the same
time axis. For a Logic 2 export, choose Add a Logic 2 export to this one…. You line them up [as on the
page](converter.md#adding-another-capture), and Save asks where the merged recording should go. [The same
things come along](converter.md#what-comes-along) as with the command, even changes you haven't saved. The
line under the rows says how many there are of each.

- **The decoders go on decoding** while you line things up, and you can add one, or a persistence view. It
  goes into the merged recording. On the page you'd save first.
- **The notes move with their recording.** You can't change one, or write a new one, until you've saved.
  Overlays show once you've saved.
- **A recording you opened by its address** can't be added to. Download it first.

## When something won't open

A file that won't open gets a tab of its own, which says why. The recording you had open stays as it was,
and Back to it, under the reason, closes that tab. For one of Logic 2's own `.sal` files, the tab shows
where to click in Logic 2, and Choose the folder it wrote opens what you exported. If it's a sidecar that
won't go with your recording, the reason is in a box beside the recording's name.

[When a recording won't open or convert](viewer.md#when-a-recording-wont-open-or-convert) says what to do
about each reason. These are the app's own:

- **"… is a tickwave recording cut off before its end, or still being written."** If it's at an address
  or in a zip, get it onto your disk and open it there. The app then shows what there is, and
  [follows it](#a-recording-thats-still-being-written) if there's more to come. If it's on your disk
  already and it "can't be repaired", there's nothing in it yet that the app could show.
- **"Data did not load: …"** The app couldn't read a part of the recording, for example because it
  lost the server. It tries again every three seconds. If somebody has put another recording at that
  address, open it again.
- **Choose files does nothing,** on Linux. The app asks your desktop for its file dialog. Install the
  `xdg-desktop-portal` package for your desktop, or Zenity.
- **Dropping a file does nothing,** on Linux. In a Wayland session the window can't take one. Choose
  files does the same.

## Asking an agent about what you see

`tickwave viewing` tells a program on your computer, such as a coding agent, what you have open in
the app and what you've selected. So you can select something and ask what it is. [The viewer's
page](viewer.md#asking-an-agent-about-what-you-see) says more about it, and [the converter's
page](converter.md#reading-what-a-viewer-shows) has the command.

It can only look, and another user of the computer gets no answer. From the first time a program asks,
an eye stays beside the recording's name until you close the app. Press it for when one last did.

## What it keeps on your disk

| System | Your settings | Temporary files |
|---|---|---|
| Linux | `~/.config/tickwave` | `~/.cache/tickwave` |
| macOS | `~/Library/Application Support/tickwave` | `~/Library/Caches/tickwave` |
| Windows | `%APPDATA%\tickwave` | `%LOCALAPPDATA%\tickwave` |

Your settings are what you chose [there](#settings), the list of what you opened last and what each looks
like in small, the tabs you have open, and how you left the last hundred recordings. Clear the list, over
what you opened last in an empty tab, empties the list and forgets how you left them. What the app keeps of
how you left a recording has no file name in it. It knows a recording by what's in it, so a copy opens as
you left the first one.

The temporary files are a capture's recording until you save it, what the app unzipped, a recording from a
server that only sends it whole, which can be up to 1 GiB, and a copy of a recording that's still being
written, which takes as much room as the recording. They go when you close their tab or the app. If it
crashed, a later start removes them once they're a day old.

## Where next

- [The viewer](viewer.md): moving, measuring, reading a bus, and the keys.
- [The decoders](decoders.md): what each one needs, and what it shows.
- [The converter](converter.md): the same from a script, and more ways to line up two captures.
- [Sidecar](../../ANNOTATIONS.md): what goes in one, if you write it by hand.
