# Changelog

## Unreleased

- **A part cut from a recording opens where the recording did,** from `tickwave trim`, from both viewers and
  from `rec.trim`. If that place isn't in the part, the command and the viewers say so.
- `tickwave annotations add` says how to send a recording with its notes as one file, the first time it
  writes one.

## v0.6.0

### Both viewers

- **Open with somebody else's decoders.** `tickwave open capture.tickwave --module one_wire.wasm` loads them
  with the recording, in the app or the browser. Give `--module` again for another file. `tickwave-viewer`
  takes it too.
- A UART's row says its lines of text where the bytes are too narrow to read.

### The native viewer

- The arrows beside "2 of 175" on a card stay where they are when the count comes in.
- The recordings you opened before are listed without their pictures until you open each one again.

### On the web

- A find that you type while the recording is still loading says "all" only once it has looked everywhere. It
  said "all 0" for a moment.
- In Firefox, a turn of the wheel over the rows no longer gets lost when the view is laid out at the same
  moment.
- The Open page's list of recordings you opened before starts empty once.

### The command line

- **A question about one wire of a large capture is answered sooner.** `edges`, `measure`, `decode` with `-d`
  or `--recipe`, and `render --channel` convert only the channels they need. On a session of 16 wires that
  takes about an eighth of the time and a third of the memory.
- A figure from `render` says a UART's lines of text too, where the bytes are too narrow to read.
- A name that the capture doesn't have is refused before anything is converted.
- In the JSON of `edges` and `measure`, `recording.content_id` is `null` for a capture with channels that you
  didn't name.

### Python

- `rec.trim` writes part of a recording to a new one, and `tickwave.merge` puts several on one time axis.
  Notes and decoders come along.

### The Rust crates

- **New: `words`.** The viewers' texts can be said in another language. A program that shows `egui`'s
  widgets hands a language to `escapement_tickwave_words::speak`. There is none beside English yet.
- **English that's still to be said is a `words::Marked`,** no longer a string. `words::of` says it, and
  `english()` gives the string. In `egui` that's `keys::Place` and `Keys::does`, in `desktop`
  `FaceChoice::ALL`, in `present` `STARTS`, `NO_LEVEL`, `NO_TIME` and `END_UNKNOWN`, and in `view`
  `persistence::SHAPED` and `NO_DECODE`.
- **`view`.** `PulseFigures::width` is the time alone. `at_least` says whether the pulse may last longer,
  and `width_said` gives both in words.
- **`decode`.** `KindDecl::with_text_in_row` has a row say its items' text where they're too narrow for
  their own words, as a UART's now does.
- **`egui`.** `Pictures` doesn't need the `decode` feature. Its `draw` takes a scale, so that two traces can
  be compared, and one `Pictures` can draw from several viewers. `Reading::level` says which level the
  reading begins with.
- **`present`.** An `Entry` of the foot has `forms`, each word that its count may take, in place of `one`.
  A figure beside a list is asked for by its place, not by its word, so `Figure::of` is gone. A card's
  `Selected` has its time in two parts, and no `status` where there's nothing to say.
- **`import`.** What a merge's `Note` counts is a `Held`, not a word.

## v0.5.0

### Both viewers

- **A new note waits for its place.** Press Note with nothing selected and no cursor on the plot, and write
  it. Then click the plot where it happens. For a stretch, click again where it ends, or drag along the
  time axis.
- **A simulator's wires go by short names.** A channel shows without the scopes that all of the recording's
  channels are in, so `testbench.board.i2c.scl` reads `i2c.scl`. The whole path is over the name when you
  point at it, and in the channel's sheet. It's what you copy, and what a recording keeps. You can find a
  wire by either.
- A long path chosen in a form is cut at its start, so you can tell which wire it is.
- **What each row took of a current.** Over the figures beside a list, choose the least, the most or the
  mean over each row's own time, or its charge. For a power that's its energy, and for anything else its
  integral. A charge, an energy or an integral also has its sum over all the rows, and the time between two
  wires can be sorted by it. What you copy or save has the figure as a column.
- **Undo and redo.** Ctrl+Z takes back your last change to what Save would write, and Ctrl+Shift+Z makes it
  again (Cmd on a Mac). Both are under the recording's name.
- Take a note, a decoder or a row away, or trim a channel, and a line says so for 8 seconds with Undo beside
  it.
- **A digital channel from an analog one.** Right-click the trace, or press + Row, and set two levels on it.
  The row under it shows the edges they give as you drag. Point at an edge, and you see the sample that
  made it. **Change its levels…** in the channel's menu opens the levels again.
- **A note goes with its channels.** While you're shaping a capture, a note on several channels moves once
  you've moved them all by the same time.
- **A recording you add brings its notes, decoders and persistence views along,** as `merge` does, with the
  changes you haven't saved. You see them while you line the recordings up. Once you've saved, a line says
  what came from which file.
- A unit you type later shows at once in the currents, powers and differences worked out from that channel.
- A worked-out channel that you removed from a capture doesn't come back through a merge.
- The list A to B counts only what a trim keeps, as the saved recording will.
- Save says which channel is missing for one that's worked out from it.

### On the web

- N and P pass over an error you've just said to expect.
- A view in an article has Open in tickwave before it's opened, too, beside Open.
- Dragging and zooming a recording with a hundred channels or more goes smoother, and the line over a view
  counts them where it named every one.
- The Open page doesn't hang on a recording with hundreds of thousands of notes.
- Leaving the page while a change is still going into the sidecar asks first.
- Taking a merge apart keeps Save for a channel that you worked out on a finished recording.
- A recording's only note stays out of a merge once you've taken it out.
- Pressing a moved channel's shortest or longest period goes to where it is.
- The time axis over scrolled rows turns dark with the rest of the view.
- While a recording's notes are still being read, **time between two wires** waits for them. It moved aside
  as their count came in.
- In Firefox, Ctrl+Z in a note you're writing also takes back what you typed before you gave the note its
  place.

### The native viewer

- **Names, notes and lists are in the text font,** as on the page. Times, levels, counts and addresses keep
  the font whose digits are all as wide.
- A click or a zoom in the first moment of a recording lands where you made it.
- A double click on an example or a recent recording opens it, and doesn't leave a cursor on it.
- Close the window right after you remove or move a note, and it asks before the change is lost.
- What you select opens at its full height, and so does the list of the time between two wires. What you're
  about to press stays where it is while they are read.
- A note on a decoded item doesn't lose its place while the notes are read again.
- The strip over a recording that's still being written no longer jumps as it fills up.
- A merge that is made again keeps the rows of channels worked out from others.
- A channel worked out from others moves with the first of them, and so does a note on it.
- Saving a merge or a stretch shows how far it is, and Cancel stops it.
- Save a merge while it's being made again with another stretch, and Shape again has that stretch.
- An option in a list of choices can be pressed anywhere on its row.
- The small traces beside your notes reach as far as the notes are long, as on the page.

### Decoders

- **Serial flash,** on top of SPI, names each command and gives its address and its data. It measures how
  long the flash is busy, and marks the commands that it ignored. No recording of a real flash has been read
  with it yet.

### The command line

- **`--digital RX=V:0.8V..2V` makes a digital channel from an analog one,** high from 2 V until it's down
  to 0.8 V. So you can decode a line that you recorded with an analog channel, list its edges and time
  them. It takes a `--sensor`'s channel too, a `--power`'s or a `--difference`'s.
- **`merge` takes your notes along,** and each recording's decoders, overlays and persistence views. Where
  two recordings use one name, the later one's gets its file's name in front. What has no place in the
  merged recording stays behind, and `merge` says how much that was and why.
- `merge` takes the sidecar beside a recording before the one inside it, as opening the recording does.
- `bundle` with very many notes is several times faster on a processor with several cores.

### Recordings and sidecars

- A recording with a digital channel made from an analog one states format 1.2, and says which channel that
  was and at which levels. tickwave 0.4 or older opens it and shows the channel, but doesn't say where it's
  from, and won't re-cut or bundle the recording.

### The Rust crates

- **`egui`.** A note can begin with no place, so `Written::start` and `WrittenNote::annotation` are options.
  `FormAsk` has `Unplace`, which asks you to take your cursors away. `Palette::from(&Face)` gives the face's
  text font for `labels`, so your rows' names take another width, and a line of notes is 18 px high.
  A graph shows a simulator's wires by short names where `Graph::names` gives none. `Viewer::names` has them
  for words of your own, and `ChannelRow::of` takes them. `SmallRecording::of` draws the channels you name.
  For an Undo of your own, `Lays` has `kept` and `put_back` in place of `undo`, and `Decode` has
  `take_recipe` and `row_of`.
  `Graph::two_levels` shows the form for a digital channel, and `TwoLevels` holds it. `RowWay` has `Digital`
  and `Levels`, and `ShapeState::set_follows` has one channel move with another.
- **`desktop`.** With the `buttons` feature, `raise_buttons` gives a window the buttons that tickwave's own
  viewer has.
- **`format`.** `Shaping` has `levels`, and `Preamble::stating` takes the channels besides the derived ones.
  `bundle::bundled_tail_on` takes the threads to compress on, and says after each part of the annotations
  how many are done.
- **`import`.** `derive::Rule` has `Levels`, which `convert` and `merge::worked` add as a digital channel.
  `derive::resolve` leaves those out, and `derive::levels` checks them. `merge::worked` can make one again at
  other levels while a note or a decoder names it. `merge` takes an `Output`, which it can read back.
  `Input` has the sidecar `beside` a recording. `Settings::preview` gives a merge's notes before there is
  one, and `came_along` says what came. `Note` has other variants.
- **`look`.** `Crossings` reads what a digital channel made from an analog one would show, without making
  it: its trace over some columns, its edges, and how many it has. `rests` gives the two values that the
  analog channel rests at, for the levels to lie between. `names` says what the channels of a recording
  show under.
- **`present`.** What a persistence view is called takes a `By`, for the name shown or the whole one.
- **`view`.** `moved_with` and `alike` say how far a note goes where its channels are moved. With
  `Recording::with_annotations_moved` you say it yourself.

## v0.4.0

Both viewers have a new interface. The whole capture is a strip over the rows, each decoder is one row
among the channels, and the foot says what the recording holds: press the errors, a decoder or the notes
for a list. What you select opens as a card, with what every wire did at that moment.

tickwave decodes UART, I2C, SMBus, SPI and CAN now, besides SWD, JTAG and cJTAG, and takes decoders that
somebody else built. It reads CSV files, and writes VCD files and sigrok sessions. New commands answer
questions about a capture you don't know, for you, a script or a coding agent, and there's a Python
package.

### What to change when you update

**Files to look at again.** These versions fixed something that may have gone into a file you have:

- **Decode records.** Run `tickwave decode --record` again on every recording that has one. Until then a
  view decodes the recording from its start, and `tickwave decode --check` exits with status 3.
- **Exports of a Logic 8 or a Logic Pro with only an edge or two.** They could convert at far too low a
  sample rate, with edges off by up to milliseconds. If `tickwave info --json` says `"rate": "inferred"`,
  convert the capture again, with `--rate` if you know the rate.
- **Merges with a `--stretch` that `tickwave info --drift` or `tickwave verify` gave you.** On a merge of
  three or more it could name the wrong recording. Check which one you stretched.
- **Merges of a capture you had converted again,** with its old sidecar still beside it. They carried the
  notes at their old times. A merge leaves such a sidecar out now, and says so.
- **Merges with generated notes, where a recording was stretched or the merge ticks at its fastest one's
  rate.** A note could lie a tick off and lose its first or last edge, so its measure read short. Merge them
  again.
- **Merges of a recording that lost samples at its very end.** They could drop that loss, and in a recording
  stretched by less than 1, a gap on its last tick. `tickwave verify --against` refuses such a merge now, so
  merge those again.
- **Figures you quote from a merged or stretched recording.** Rates, periods and widths count in the ticks of
  the channel's own instrument now. Each edge could be off by up to a tick before, so read them again.
- **Periods you counted over a span or between two cursors.** One that ends just where the span does counts
  now, so ten clock periods read as ten, not nine.
- **Captures whose rows you dragged by their dots before you saved them.** A drag that strayed sideways also
  moved the channel in time, by as far as your hand went or by a nanosecond to meet an edge nearby. Compare
  the recording with its capture, or convert it again.
- **Notes you changed on the Open page.** Its editor could drop or rewrite fields you hadn't touched.
- **Captures you saved on the Open page while you went on writing.** A note written as Save converted the
  capture isn't in the file.
- **WAITs, FAULTs and other SWD errors just before a gap or a recording's end.** They could be read out of
  a transfer that was cut short. Check a citation of one, and one of a TAP state over cJTAG.
- **Recordings that only you could read.** `tickwave decode --record` could make them readable to others.
  Check their permissions.
- **Cut-off recordings you repaired** that held more than 64 KiB of one generator's notes after the last
  flush. Run `tickwave verify` on them, and repair the original again if it refuses one.
- **Captures you saved without the channel that began first,** such as the analog one of a Saleae export. The
  trims and the notes landed later than the view showed, by as long as it began before the others. Save the
  capture again.
- **Captures you trimmed as you converted them.** An analog channel could read coarser than it was
  recorded, or as 0 V. The values are right. Convert the capture again to correct what's shown.

**Scripts:**

- `tickwave open` starts the native viewer where it's installed. Give `--browser` for the page. `--port`
  and `--no-browser` ask for the page too.
- `bundle`, `annotations check`, `open` and `tickwave-viewer` take a sidecar as `--sidecar FILE`, as every
  other command.
- `tickwave decode` takes its decoders from the sidecar beside a recording, before the one inside it. So do
  its `--record` and `--check`.
- A channel name that isn't in the recording gives exit status 5 from every command.
- A number without a unit is a tick. The two marks of `--align 2=1ms@2ms,3ms@4ms` need a unit on each time,
  and so do the two ends of `--window` and `--keep`, unless one is 0. `--keep 0...5ms`, with three dots, is
  refused. It kept 0 to 0.5 ms.
- No command writes to a stream such as `/dev/stdout`, to a file it also reads, or to one you may not write.
  `tickwave render` writes to standard output without `-o`.
- Notices on standard error have no time and no `INFO` in front. `-v` puts them back.
- In `tickwave decode --json`, items of several analyses may come in another order, an item's `cut` can be
  `too-dense`, and a last line `stopped` says that a decoder broke a rule. The exit status is 1 then.
- `tickwave render` draws a new layout, with one row a decoder. `--unfold all` has all their rows. It
  takes the sidecar beside a recording without being told.

**Pages of your own:**

- A view is for reading: the rows, cursors and a card. It's as tall as those, and one that opens on a note
  or a decoded item has the rows of that alone, so look at the room your page leaves it. `shaping` gives a
  view the lists, Measure and the decoders' settings, which it had before, and the find.
- The parts of the toolbar and the panel are gone: `toolbar`, `toolbar-menu-button`, `toolbar-menu`,
  `record-line`, `panel`, `panel-bar`, `panel-body`, `steps`, `pairs-button`, `track-menu`,
  `track-menu-button`, `readout`, `clear-button`, `picker`, `picker-button`, `list-picker`,
  `list-picker-button`, and the `list-`, `text-` and `selected-` menus. So are `--tickwave-panel-lines` and
  `--tickwave-panel-beside`. [The parts there are
  now](https://escapement-project.github.io/tickwave/docs/elements.html#parts) are in the docs.
- `tickwave-select` fires for the stretch from cursor A to B, where a drag along the time axis or `selection`
  sets both. Its `periods` are in the recording's ticks, which needn't be whole on a merged recording.
- `tickwave-cursor` fires all through a drag. The `channel` of a `tickwave-shape` is null where every channel
  was trimmed at once. A click on a note opens its card, unless your page cancels `tickwave-annotation`.
- `--tickwave-toolbar-top` is for the time axis, which stays in sight as the page scrolls. `none` is 0 now,
  where it kept the toolbar in its place.
- `RecordingInfo.decodeRecorded` is the record's size in bytes, where it was `true`.

**Rust:** see The Rust crates, further down. Decoders written for 0.3.0 have to be written again.

### Both viewers

- **Where you are.** A strip over the time axis has the whole capture. Drag the raised piece of it to move
  and its ends to zoom. It marks every error, your cursors and what you've selected. Two arrows beside it go
  back to what was on screen before, and forward again.
- **Rows.** A decoder is one row where its wires were. The chevron before its name opens its other rows and
  its wires, and the first one starts open if you'd see no trace otherwise. Drag any row by its dots. Press
  a row's name, or right-click it, to keep it at the top, move it or hide it, a decoder too. Each name has
  what its row reads at the pointer beside it.
- **Several analog channels in one row:** let one go over the middle of another.
- **Lists.** Press an entry at the foot for all that a decoder found, all errors in groups, or the notes.
  A list has everything, however long the capture, and a small trace beside each row.
- **Find.** Press `/` and type. It looks through everything that was decoded, the notes and the channels'
  names: `0x1A 0x20` for two bytes in a row, `command 0x20` for a command, `"login"` for text, or a time to go
  to.
- **Cards.** What you select has its parts laid out under the plot, joined to their place on it, with what
  each wire, analog channel and other decoder did just then. Pin one beside the next to compare them.
- **Measuring.** Drag along the time axis, or click twice, and cursors A and B have the time between them.
  Measure lists what every channel did there, a current's charge and a power's energy too. For an analog
  channel you can time how fast it rises and falls.
- **Every pair.** Press it beside the cursors for every pair of edges like those two in the whole capture:
  how the times spread, the shortest and the longest, and which are under or over a limit you drag.
- **The pulse that's unlike the rest.** A channel can have a row with a dot for each of its pulses, as high
  as the pulse is long. The odd ones are orange.
- **Persistence views** can be set up in the viewer: press persistence at the foot, or right-click an edge,
  an item or a note, and lay every one like it over the others.
- **Errors you expect,** such as the NAKs of a bus scan, can be set aside, so that the others stand out.
- **Notes.** Right-click an item for a note about it. A note can have figures of its own and say who drove
  the wire, in a colour and a line you choose.
- **+ Row** has everything you can add, decoders that fit your channels first. A decoder's settings drop
  down at its name, draw a trace beside each wire, and take effect as you change them.
- **A current, a power or a difference** can be worked out from the channels you have. You see the result
  before you add it.
- **Captures.** You name, trim and leave out channels in their own rows. Two captures go on one time axis,
  and your notes and decoders with them. As you drag one, it says which edge met which, and if their clocks
  drift apart, you line them up at both ends. A capture can take the names, units and decoders of a
  recording you saved before.
- **Saving.** Save writes one file with your notes, your decoders and how the view stands. A tick adds the
  decode record, so that a long recording opens decoded. The scissors save what's from A to B alone, and
  Export… writes a VCD or a sigrok session.
- **Wires from a simulator.** Where the path of a wire such as `testbench.board.i2c.scl` has no room, its
  end stays.
- **CSV files** open, and a Logic 2 `.sal` or a DSView `.dsl` says how to export one that does.
- **Pictures.** Save a picture of the window as a PNG, or as an SVG in the native viewer.
- **Settings.** The wheel can scroll the rows, decoded values can be in decimal or binary, and you choose how
  much memory decoded items may take.
- **When something can't be read,** the rest goes on. A read that failed is tried again, and so is a part
  of tickwave that a page couldn't load. A decoder that can't run doesn't stop the others, and a problem
  in a sidecar costs that note alone.
- **Between two gaps,** or up to the end, a wire with no edge reads "high at least 4.000 ms". It read as
  though that were the whole capture.

### On the web

- **The Open page** gives a recording the whole window. Its start has one place to drop a capture, says why
  one can't be opened, and lists the recordings you opened from an address before. A recording that was cut
  off shows what's left of it, and Repair a copy finishes it.
- **On a phone,** names stand over their rows, a list or a card opens as a sheet, and a finger that rests on
  a row reads it.
- **In an article,** a citation brings its row into sight with its card, however small the window. Open in
  tickwave takes the same stretch, the cursors and the selected item to the Open page.
- **On paper,** a view is its plot in black on white, from a dark page too.
- **Send** gives a link to what's on screen, or the file, and says what goes along.
- **For page authors:** `cursors` and `selection` can be set, `loadDecoders` takes a WASM module of
  decoders, `channels` takes names with spaces as a JSON list, `clocks` stretches a group, and `settled()`
  waits for what you just set. `show()` and `reveal()` find items of a decoder you give with `recipe`.
  Elements work in shadow roots, and with React, Vue, Solid, LiveView, Turbo and htmx. Each release has
  `tickwave-web-vX.Y.Z.zip`, with the files to serve yourself.
- **Merges:** a long capture merged with a simulator's dump in femtoseconds could leave the page blank.
- **Notes on decoded items** could stay pending on a slow or busy computer.
- **Recordings with their notes inside:** a sidecar saved from one comes with the files programs wrote,
  which it names. With `tickwave open`, a note on one couldn't be saved at all.
- **Large recordings:** many channels, thousands of gaps, or a sidecar with thousands of problems don't hold
  up the page. A page lets go of a recording's memory once nothing shows it.
- **Servers:** a recording that's replaced while you look at it says so, a request that gets no answer is
  asked again, and an address that leads to another site works.

### The native viewer

- **Tabs.** Each recording opens in one, and they're back when you start the app again, each as you left it.
  A file you open from elsewhere goes to the window you have.
- **An empty tab** has one place to drop a capture, an address to type, the recordings you had open before
  with their channels drawn small, and two examples. A folder or a zip with several recordings lists them
  the same way.
- **A file that doesn't open** gets a tab that says why and what to do. For a Logic 2 `.sal`, it draws the
  clicks that export it.
- **A recording that's still being written** is followed as it grows, and opens finished once it's done. When
  nothing comes for a while, it counts how long, and Repair a copy finishes what there is.
- **No menu bar and no toolbar.** What you can do with a recording is under its name, and a right click has
  the rest. F1 lists the keys.
- **Day and night** follow your desktop, or what you choose in the settings.
- **Save and Send** have a tick for the decode record, as on the page, and keep the one a recording has. Save
  lost it before.
- **Copy for a page** gives the HTML that shows an item, a note or a stretch, and Open in the browser shows it
  there.
- A recording whose digital channels go on after its last analog sample is shown to its end.
- It reads only the analog samples it draws, where it read all of them as a recording opened, and draws a
  dense trace with about 40 % less work.

### Decoders

- **UART,** with the baud rate you give or the one it measures. The bytes read as text, and those you
  shouldn't trust are marked.
- **I2C,** with each transfer's address and bytes on its row, their acknowledges, and clocks held low.
  **SMBus** on top of it names each message and checks its packet error code. No recording of a real SMBus
  has tested that yet.
- **SPI** on one, two, four or eight data lines. It measures the clock mode.
- **CAN and CAN FD,** from the line between a transceiver and its controller.
- **SWD** decodes in about 60 % less time and **cJTAG** in about a third less, and a line that's mostly still
  in a fraction of it. JTAG over cJTAG follows a reset of the controller.
- Every decoder can ignore pulses shorter than you say.
- **Decoders from a WASM module:** give `--module FILE` on the command line, or choose A decoder from a
  module… under + Row. It reaches nothing but the edges and items it's given.
- **Writing one** takes a function that reads a frame and says what it means, with the new
  `escapement-tickwave-kit`. A decoder that breaks a rule is stopped there, and the viewers say why.

### The command line

- `tickwave look` says what each channel does and what stands out, and gives the command that decodes a line
  it recognises. `--against` says what differs between a capture that works and one that doesn't.
- `tickwave edges` lists edges, and `tickwave measure` times periods, delays, rises and falls. All three take
  `--json`, and a place such as `--at 8.6ms --around -1us..1us` or `@reset`, a note's id.
- `tickwave decode capture.sr -d uart:line=TX` needs no recipe and no conversion first. `--list` writes what
  was said, a line of text or a transfer at a time, and lines that repeat are written once.
- `tickwave trim` cuts a stretch out of a recording, with its notes and decoders. `tickwave export` writes a
  VCD or a sigrok session.
- `tickwave convert` reads CSV files, VCD files from simulators with their buses and unknown levels, and
  Saleae exports that paused or whose files start at different times. `--sensor`, `--power` and
  `--difference` add worked-out channels, and `--keep 1ms..2ms` keeps a part of the whole capture.
- `tickwave render` draws figures for paper: `--width 85mm`, `--dpi`, `--background white`. `--cursor` marks
  a time, and `--lengths` draws the row of dots. The SVG of a persistence view has all its lines in every
  program.
- `tickwave open` takes `--cursor 377.2ms`, twice for A and B.
- `tickwave info` says where samples were lost, on every channel.
- `tickwave repair` finishes more of the recordings that a crash cut off, and says what it leaves out.
- Recordings of digital channels are smaller, by 5 to 6 % at the default level and by about a third at level
  3. A sigrok session converts in about half the time, and a merge takes a third.
- `--help` is one page, a command's own `--help` has the rest, and Ctrl-C leaves no partial file.

### Python and coding agents

- The `tickwave` Python package gives a recording's edges and samples as numpy arrays, decodes, and converts
  captures, also straight from Saleae's automation API. The release has wheels for Linux, Windows and macOS
  on Apple silicon, for Python 3.11 and later.
- `tickwave viewing` tells a program on your computer what the viewer you have open shows, and what you
  selected there. It only reads, and an eye beside the recording's name says that something asked.
- `tickwave annotations add` puts a program's notes in a file of their own, so yours stay as they are. The
  viewers can take one out, and leave them all out of what you send.
- `tickwave skill --install` gives a coding agent a short guide to reading a capture. There's one for
  embedding a recording, and one for getting captures from a Saleae logic analyser.

### Recordings and sidecars

- A recording with a sensor's reading states format 1.1. tickwave 0.3 opens it and shows its other channels.
- A sidecar's `[view]` keeps the stretch, the order of the rows and what's hidden, decoders too. It can also
  list the errors you expect.
- A role can have a colour of its own and the others keep theirs: the trace's colour goes to the first role
  that states none.
- A steady 3.3 V rail reads "3.300 V", where it read "3 V". A product reads to as many digits as its factors
  carry.
- A merge says which notes, decoders and persistence views it leaves out, carries more roles and alignments,
  and keeps a loss at the very end of a recording.
- FORMAT.md asks a live recorder to report a loss that goes on at each flush.
- The docs have a new page, [How tickwave
  works](https://escapement-project.github.io/tickwave/docs/how-it-works.html), with figures you can try.

### The Rust crates

- **An article in an egui app.** With the `article` feature of `egui`, `Article::open` takes a finished
  recording and `Article::show` draws it for reading. `Article::link` has a phrase of your text lead to a
  note or a decoded item, with a small figure of it as you point at it, and `Article::figure` puts that
  figure in the text.
- **`egui`.** The panel is gone. `DecodedGraph::shelf`, or a `Shelf` of yours, draws the foot, the lists and
  the card, and `Graph::names_column`, `overview`, `cursors`, `cursor_tools`, `lengths` and `lays` the rest
  of the window. `ViewState::selection` is `Cursors::stretch`. `Graph::flags` takes the place of `flag` and
  `flag_word`, and `Graph::wheel` that of `wheel_after_press`. `DecodeState::add_row` and `Decode::sheet`
  take the place of `add_decoder` and `Decode::menu`. `SmallRecording` draws a whole recording in small, for
  a list of them. `Graph::shares`, `DecodeState::hide` and `take_row_menu` let a reader join rows, hide
  decoders and right-click them. `Graph::row_handles`, `Decode::can_step`, `Decode::checkpoint_bytes` and
  `Viewer::open_annotated` are gone. `sheet`, `controls`, `pick`, `modal` and `icons` are for parts of your
  own.
- **`decode` and the decoders.** The contract is a new one, and its version is one number. A decoder is a
  `WireDecoder`, an `EdgeDecoder` or a `StackedDecoder`, and `Host::add` takes a `Factory`. There are no
  turns, requests or windows to ask for. DECODING.md, "Writing a decoder", says where to begin.
- **`view`.** A time within a channel is in its source's ticks: `Recording::source_edges` and
  `source_gap_ends`, and the fields of `PeriodStats`. `Recording::pairs`, `extent`, `annotations` and
  `from_footer` are new.
- **`format`.** `Writer::edges`, `samples`, `edges_all` and `channels` take many at once, from several threads
  too, and `cut::Cutter` makes edges of an analyzer's samples. `Compression` is `Threads`, with `Caller` and
  `Pool`. `Footer::read` reads a file's footer.
- **`import`.** `csv`, `derive`, `merge::trim`, `merge::worked`, `export_vcd`, `export_sr` and `Capture::at`
  are new, and `input::read_all` is gone. `merge::Error` and `merge::Note` have more variants.
- **`render`.** `Ask::annotation` takes the place of `Ask::inset`, and the note's id too.
- **`present`, `look`, `render`** hold what both viewers say and draw: `find`, `levels`, `pairs`, `spread`,
  `persistence`, the row of pulse lengths, and `Ask`'s cursors, rows and paper.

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
