# The view's shared cases

Each file here holds the fixed cases of one of the web viewer's modules and of the Rust code that
does the same work. The web's unit tests in `web/test/` read every file but
`persistence-setup.json`, and of `persistence.json` only its rows, shade, words, readout and limits:
the WASM module reads a sidecar's tables for the page. `edits.json` and `markup.json` are read by browser tests instead, `web/e2e/editor.spec.ts` and
`web/e2e/markup.spec.ts`. On the Rust side, the view core's `crates/view/tests/tables.rs` reads the files of its
modules, egui's decode view reads `seek.json` and its graph the grips' words in `shape.json`, the
native viewer reads `facts.json`, `explain.json`, `files.json`, `capture.json`,
`merge-settings.json`, `carry.json`, `edits.json`, `link.json` and `markup.json`, `present` reads `decoder-name.json`, `ends.json`, `find.json`, `lines.json`, `persistence-setup.json`, `rows.json`, `spread.json`, `stretch.json`, `trail.json`, `why-none.json` and `wire.json`, the
decoders read `decode-moved.json`, and format, the CLI and the view core read `persistence.json`,
each its own groups. So each pair of implementations is held to one set of cases.

| File | Holds | Web module; test | Rust module; test |
| --- | --- | --- | --- |
| `readouts.json` | readouts with the digits their source supports: intervals, a source's own intervals, rates, periods, values, counts and sizes in bytes; a scale's marks, as its labels write them and as its accessible name says them; and the round step the marks fall on | `web/src/readouts.ts`; `readouts.test.ts` | `readouts`; `tables.rs` |
| `periods.json` | a span's periods as `PeriodCounter` counts them in its two passes, gaps included | `web/src/readouts.ts`; `periods.test.ts` | `readouts` (`PeriodCounter`); `tables.rs` |
| `time.json` | times as attributes and annotations write them, to ticks | `web/src/time.ts`; `time.test.ts` | `time`; `tables.rs` |
| `scale.json` | an analog row's whole range out to round steps, its value range as the reader zooms and moves it, and the marks its scale labels, never finer than the channel's resolution: where they fall, where each one's label sits, and the digits an overlaid trace's own scale labels its ends with | `web/src/render/scale.ts`; `scale.test.ts` | `scale`; `tables.rs` |
| `axis.json` | the time axis's labelled ticks | `web/src/render/axis.ts`; `layout.test.ts` | `axis`; `tables.rs` |
| `columns.json` | what each pixel column of a row shows, and the runs a line through samples draws, broken at a NaN sample and a break, with the values it draws over a span and the fit a window takes of them | `web/src/render/columns.ts`; `columns.test.ts` | `columns`; `tables.rs` |
| `probe.json` | a pulse around a tick and its figures, a crowded pixel's edges and share high, a channel's known span around a tick, where an analog channel's data ends, and an analog channel at a pixel | `web/src/probe.ts`, `web/src/source.ts` (`dataEnd`); `probe.test.ts` | `probe`, `runs` (`data_end`); `tables.rs` |
| `shade.json` | how a digital column with edges reads | `web/src/render/shade.ts`; `shade.test.ts` | `shade`; `tables.rs` |
| `roles.json` | a paint role's look, which role draws each stretch of a row, where a dash's phase starts, and whether numbers make a dash | `web/src/roles.ts`; `roles.test.ts` | `roles`; `tables.rs` |
| `notes.json` | the annotation lane: which annotations it takes, their order and text, where each note lies and in which sub-lane, a label cut to its room, the span a view shows an annotation over, and the one an inset shows it over | `web/src/render/notes.ts`, `web/src/render/fit.ts` (`elide`), `web/src/annotations.ts`; `notes.test.ts` | `notes`; `tables.rs` |
| `overlay.json` | overlaid channels: the rows a view lays out for the channels it shows, an overlay's value ranges and scale limits, shared or each its own, the resolution each trace is rounded and marked by and its whole range, a gesture on an overlaid row's scale, a trace's colour by place, its dash, its neutral fallbacks by token and its key's swatch, and where a dash cuts a trace drawn as its columns' bands | `web/src/render/overlay.ts`; `overlay.test.ts` | `overlay`; `tables.rs` |
| `shape.json` | the shaping editor's rules: the least further move that lands an edge of the rows being moved on another row's edge, the part of a channel a trim keeps, how far a key moves a grip or a trim bar, where a channel's own move lands on whole ticks of its source, and a grip's words: its name for a screen reader, and the alignment a recording's grip says beside the pointer | `web/src/shape-rules.ts`; `shape.test.ts` | `shape`; `tables.rs`; and a grip's words, egui's `graph::shaping`, its tests |
| `shaped.json` | a recording read with its channels moved along the time axis, as the convert flow previews a move: where each channel's data starts and ends and the length, its edges and their count, its periods and its samples at the moved ticks; and, in a row marked `only`, where an overview's buckets start once moved, which the view core reads only inside a query | `web/src/shaped-source.ts`; `shaped-source.test.ts` | `Recording::moved`; `tables.rs`, and `moved.rs` reads its recording |
| `seek.json` | the look past the window for a selected decoded item's previous or next of its kind: where it looks, how far, and the item it finds or the window it goes back to | `web/src/decode/seek.ts`; `seek.test.ts` | egui's decode view's planner, `crates/egui/src/decode/seek.rs`; its tests |
| `rows.json` | which rows a view has: a channel's own, a decoder's folded into one or with its wires, other rows and bits, decoders that share wires as one group, and what stays beside a cited item | `web/src/rows.ts`; `rows.test.ts` | `present`'s `rows`; its tests |
| `trail.json` | where a view goes back and forward to: the windows it rested on, and none that a pan went through | `web/src/trail.ts`; `trail.test.ts` | `present`'s `trail`; its tests |
| `facts.json` | a recording's details as the Open page lists them: from a description of the recording as the page reads it, and from fixtures each side opens with its own reader | `site/facts.ts`; `facts.test.ts` | the native viewer's `facts`, `crates/viewer/src/facts.rs`; its tests |
| `explain.json` | why a recording didn't open, in the Open page's words, by case, those only one side meets marked `only`: a cross-origin read and an address that doesn't end in `.tickwave` for the web, a cut-off recording read by its address or in a zip for the native viewer | `site/explain.ts`; `explain.test.ts` | the native viewer's `explain`, `crates/viewer/src/explain.rs`; its tests |
| `files.json` | what a set of chosen or dropped files opens as, by their names: one recording with its sidecar, a list of several in order, zips to unzip first, a capture to convert, or words saying why not; which capture a set converts, its kind, its files and its recording's name, or why it isn't one capture; what a set added to a merge brings: the recordings that join with their sidecars and the capture to convert, or why not; and, in rows marked `only`, what the native viewer takes while a recording is shown (`shown`), where a sidecar dropped alone is read over it, but not over a capture shaped or a merge being made (`shaped`) | `site/files.ts`; `files.test.ts` | the native viewer's `files`, `crates/viewer/src/files.rs`; its tests |
| `capture.json` | what a viewer says of a capture as it converts and shapes it: its name and what it holds, a channel's place in it, what the reader left out, why there is nothing to convert, the reader refused it or the conversion failed, each pass under way and how far it has got, the recording's size and how each analog channel is stored, a channel's move and trim as its Time fields write and read them and as Save's settings write them, what shaping says it can't do, and what Save refuses in the list: the channels taken and their names, and the metadata field's lines; a merge's table: its heading, its facts, its head rows' labels and a channel's place in its recording; a recording's name in a merge, the merged recording's, why one wasn't added or merged, and what a merge carried, left out or renamed, after Save, each note a sentence; and, in a row marked `only`, what Save says of a merge before its preview shows | `site/capture.ts`; `capture.test.ts` | the native viewer's `capture_words`, `crates/viewer/src/capture_words.rs`; its tests |
| `capture-rows.json` | what a capture that isn't saved says at its rows: a channel's edges, how many are kept, how far one is moved, there and beside its grip; and what each channel keeps as an end of all that is kept moves | `site/capture.ts`, `web/src/shape-rules.ts`; `capture-rows.test.ts` | none yet |
| `worked-out.json` | what a channel worked out from others takes: the inputs of a current, a power and a difference, with the channels each can be, and a shunt times its gain as exact as they are typed | `site/derive.ts`; `worked-out.test.ts` | none yet |
| `merge-settings.json` | what a merge's Save takes from its table and the view's shape: each recording's alignment and channels, the channels' units, their moves in their sources' own ticks and their kept spans in their recordings' own ticks, each within 0.01 of its tick, or why it can't be saved | `site/merge-settings.ts`; `merge-settings.test.ts` | the native viewer's `merge_settings`, `crates/viewer/src/merge_settings.rs`; its tests |
| `carry.json` | the notes and decoders on a capture, carried into the sidecar of the recording Save writes from it: each note moved with its one channel, or keeping its time, at the saved recording's rate, its channels under their new names; the decoders on the channels kept; what was left out, counted; and what Save, or Save with its sidecar, says of it. Its own layout, which its `about` gives, not the rows of a group | `site/carry.ts`; `carry.test.ts` | the native viewer's `carry`, `crates/viewer/src/carry.rs`; its tests |
| `edits.json` | an annotation file of a later minor version that holds every field, and changes made to it one after another in an editor's form, with the file's text after each. Its own layout, which its `about` gives | `site/editor.ts`; `web/e2e/editor.spec.ts` | the native viewer's `annotation_edit`, `crates/viewer/src/annotation_edit.rs`; its tests |
| `link.json` | the Open page's address with a recording in it, as Share and the native viewer's Open in the browser make it: the recording's address, its sidecar's, the annotation or decoded item it opens at, and the stretch | `web/src/link.ts`; `link.test.ts` | the native viewer's `browser`, `crates/viewer/src/browser.rs`; its tests |
| `markup.json` | what Copy for a page puts on the clipboard for a note, a decoded item or a stretch, by the names of the recording and of a sidecar of its own, its names and words escaped | none: a browser test puts each row's markup in a page and sees it draw, `web/e2e/markup.spec.ts` | the native viewer's `markup`, `crates/viewer/src/markup.rs`; its tests |
| `decode-moved.json` | SWD decoded over a capture, and over a merge, read with channels moved and trimmed, as a shaped capture's preview decodes it: the items, the first ones' ticks and where the recording Save writes with the same moves and trims starts, each row's preview held to Save's items; or why binding is refused, in full. Its own layout, which its `about` gives | none yet | `Recording::shaped` and the wire source; `crates/decoders/tests/moved.rs`, Save's conversion and merge run in the test |
| `ends.json` | what a viewer says of an item's end that its decoder didn't see: a cut's words by what made it | `web/src/elements/ends.ts`; `ends.test.ts` | `present`'s `cut_label`, `crates/present/src/text.rs`; its tests |
| `lines.json` | how many of a decoder's run of lines, such as SPI's data lines, its form shows, and what so many need a channel for | `web/src/elements/lines.ts`; `lines.test.ts` | `decode`'s `LinesDecl::covering` and `check`; `present`'s tests, `crates/present/src/decoding.rs` |
| `decoder-name.json` | what a decoder is called once a name is typed for it: its label, or none where it goes by its decoder's own name | none: the page asks the WebAssembly module | `present`'s `named`, `crates/present/src/decoding.rs`; its tests |
| `find.json` | what a find makes of what is typed: the time it goes to, which takes a unit, and which notes and channels' names it matches | none: the page asks the WebAssembly module | `present`'s `find`, `crates/present/src/find.rs`; its tests |
| `spread.json` | how the times between pairs of edges spread: the scale's bars and marks, and the limit that a drag along it sets | none yet | `present`'s `spread`, `crates/present/src/spread.rs`; its tests |
| `stretch.json` | the stretch of time a list's small traces share, from how long its rows last, and where a row stands in it | none: the page asks the WebAssembly module | `present`'s `stretch`, `crates/present/src/stretch.rs`; its tests |
| `wire.json` | what a card says a wire did while an item lasted: its level, its edges or clocks, or who drove it | none: the page asks the WebAssembly module | `present`'s `moment`, `crates/present/src/moment.rs`; its tests |
| `why-none.json` | why an analysis may decode nothing, as the decoder dialog says it: two ports on one channel, or a port's channel with no edges, each channel by the name the view shows it under unless two channels would show alike | `web/src/elements/why-none.ts`; `why-none.test.ts` | `present`'s `why_none_shown`, `crates/present/src/decoding.rs`; its tests |
| `persistence.json` | a persistence table's anchor, the window around each occurrence and the span its occurrences come from, each read or refused in words; `tickwave merge --anchor`'s anchor, whose edge is split as `edge_anchor` splits a persistence anchor's, so rows of each hold the same splits; the rows a view lays a table out in; the role painting a paint filter's channel at an occurrence's tick; a pixel's shade by the share of occurrences that passed through it; a persistence view's key and pointer readout in words, and the key's while it waits on its host; the readout's lines under the plot for its cursors and its selection; the most pixels a fold counts, and the pixel ratio a grid takes under that bound; and small folds of a digital trace, worked by hand: the counts in each pixel | `web/src/persistence.ts`, the rows, the shade, the key's, the pointer readout's and the readout's words, and the pixel bound and ratio; `persistence.test.ts` | format's `annotations::persistence`, `crates/format/src/annotations/persistence.rs`; its tests. The CLI's `anchor`, `crates/cli/src/main.rs`; its tests. The view core's `persistence`, the rows, the paint, the shade, the key's, the pointer readout's and the readout's words, the pixel bound and ratio, and the fold; `tables.rs` |
| `persistence-setup.json` | a persistence view as a reader sets one up: what is usual of its occurrences and the window that gives, what it is taken at first and may be taken at, the rows it opens with, its sentence's words, what a change makes of its table, and the tables a file is left with. Its own layout, which its `about` gives, its rows in groups | none yet | `present`'s `persistence`, `crates/present/src/persistence.rs`; its tests |

A file holds `tests`, each a named group of rows that runs as one test. A row gives:

- `fn`: the function, by its Rust name. Each test file maps it to its own.
- `args`: its arguments by name. One left out takes the function's default: `step`, `m` and `runs`
  1, an axis's `gap` 16. A timebase or a period is `[num, den]`.
- `expect`: what it gives. An object expected of an object names only the keys checked, and one
  expected of an array names the indices checked. A missing value is `null`. A refusal is
  `{"refused": words}`, the words in full.
- `close`, optionally: numbers match within it rather than exactly. Without it they match as
  `assert.deepStrictEqual` matches them, so NaN equals NaN and −0 is not +0.
- `view`, optionally: what of the result is checked, in place of all of it. `span_and_place` is a
  range's `hi − lo` and where `args.at` sits in it, from 0 to 1.
- `then`, optionally: rows called on the result, as a `stats` argument.
- `note`: why the expected value is what it is.
- `only`, optionally: `"web"` or `"native"`, for a case one side alone meets, or one the two say
  in different words. The other side's tests leave the row out.

Expected values are worked by hand from the inputs, never copied from what the code gives.
`make-shade.py` writes `shade.json`: it works the edge counts a density stands for from FORMAT.md's
definition in exact integers, and holds the other rows as worked by hand. JSON has no literal for
some numbers, so `"Infinity"`, `"-Infinity"` and `"NaN"` stand for them, and a count of `"Infinity"`
is a tile whose channel's count doesn't matter. A no-break space and the minus sign are written
`\u00a0` and `\u2212`, since they look like a space and a hyphen. A pulse's edge is a tick, `null`
where there is none, or `"unread"` where the edges in hand don't reach it. A tick of a pulse or a
known span is `[axis, source]` where the channel's `map` puts its source's tick at another on the
axis, and edges give their `source` ticks where two of those can share one there. A periods row's
`clock` stands for a clock's edges, as runs of periods, which the file's `about` describes. A row's
`gap_ends` are the ends of its span's gaps, each `[tick, level]`, in order, in the same ticks as its
edges; none where it gives none. A table's `recording`, where it has one, is a small recording both
sides build: the web as a `MemoryRecording`, the Rust tests with the format's writer.

Rows in one group that name the same `samples` read one tile in the web's tests, as two draws of
one tile do: the web keeps a tile's runs between draws.

A notes row's text is measured a fixed width a character. The web counts a string's UTF-16 units
and the Rust core its characters, and they cut a label at those, so the rows keep to characters of
the Basic Multilingual Plane. `around`'s window is in whole ticks: the web's fractional one is
rounded outward to compare.
