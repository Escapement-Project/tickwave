# The view's shared cases

Each file here holds the fixed cases of one of the web viewer's modules and of the Rust code that
does the same work. The web's unit tests in `web/test/` read every file, and of `persistence.json`
only its rows, shade, words, readout and limits: the WASM module reads a sidecar's tables for the
page. On the Rust side, the view core's `crates/view/tests/tables.rs` reads the files of its
modules, egui's decode view reads `seek.json`, the native viewer reads `steps.json`, `facts.json`,
`explain.json` and `files.json`, `present` reads `ends.json`, and format, the CLI and the view core
read `persistence.json`, each its own groups. So each pair of implementations is held to one set
of cases.

| File | Holds | Web module; test | Rust module; test |
| --- | --- | --- | --- |
| `readouts.json` | readouts with the digits their source supports: intervals, a source's own intervals, rates, periods, values, counts and sizes in bytes; a scale's marks, as its labels write them and as its accessible name says them; and the round step the marks fall on | `web/src/readouts.ts`; `readouts.test.ts` | `readouts`; `tables.rs` |
| `periods.json` | a span's periods as `PeriodCounter` counts them in its two passes, gaps included | `web/src/readouts.ts`; `periods.test.ts` | `readouts` (`PeriodCounter`); `tables.rs` |
| `time.json` | times as attributes and annotations write them, to ticks | `web/src/time.ts`; `time.test.ts` | `time`; `tables.rs` |
| `scale.json` | an analog row's whole range out to round steps, its value range as the reader zooms and moves it, and the marks its scale labels, never finer than the channel's resolution: where they fall, where each one's label sits, and the digits an overlaid trace's own scale labels its ends with | `web/src/render/scale.ts`; `scale.test.ts` | `scale`; `tables.rs` |
| `axis.json` | the time axis's labelled ticks | `web/src/render/axis.ts`; `layout.test.ts` | `axis`; `tables.rs` |
| `columns.json` | what each pixel column of a row shows | `web/src/render/columns.ts`; `columns.test.ts` | `columns`; `tables.rs` |
| `probe.json` | a pulse around a tick and its figures, a crowded pixel's edges and share high, a channel's known span around a tick, and an analog channel at a pixel | `web/src/probe.ts`; `probe.test.ts` | `probe`; `tables.rs` |
| `shade.json` | how a digital column with edges reads | `web/src/render/shade.ts`; `shade.test.ts` | `shade`; `tables.rs` |
| `roles.json` | a paint role's look, which role draws each stretch of a row, where a dash's phase starts, and whether numbers make a dash | `web/src/roles.ts`; `roles.test.ts` | `roles`; `tables.rs` |
| `notes.json` | the annotation lane: which annotations it takes, their order and text, where each note lies and in which sub-lane, a label cut to its room, the span a view shows an annotation over, and the one an inset shows it over | `web/src/render/notes.ts`, `web/src/render/fit.ts` (`elide`), `web/src/annotations.ts`; `notes.test.ts` | `notes`; `tables.rs` |
| `overlay.json` | overlaid channels: the rows a view lays out for the channels it shows, an overlay's value ranges and scale limits, shared or each its own, the resolution each trace is rounded and marked by and its whole range, a gesture on an overlaid row's scale, a trace's colour by place, its dash, its neutral fallbacks by token and its key's swatch, and where a dash cuts a trace drawn as its columns' bands | `web/src/render/overlay.ts`; `overlay.test.ts` | `overlay`; `tables.rs` |
| `seek.json` | the look past the window for a selected decoded item's previous or next of its kind: where it looks, how far, and the item it finds or the window it goes back to | `web/src/decode/seek.ts`; `seek.test.ts` | egui's decode view's planner, `crates/egui/src/decode/seek.rs`; its tests |
| `steps.json` | the stepper's rules: the kinds to choose from, one kind's annotations in the order it steps through them, where ‹ and › go, the annotation that names a selected decoded item, and the count | `web/src/annotations.ts`; `steps.test.ts` | the native viewer's `steps`, `crates/viewer/src/steps.rs`; its tests |
| `facts.json` | a recording's details as the Open page lists them: from a description of the recording as the page reads it, and from fixtures each side opens with its own reader | `site/facts.ts`; `facts.test.ts` | the native viewer's `facts`, `crates/viewer/src/facts.rs`; its tests |
| `explain.json` | why a recording didn't open, in the Open page's words, by case, those only one side meets marked `only`: a cross-origin read and an address that doesn't end in `.tickwave` for the web, a cut-off recording read by its address or in a zip for the native viewer; and a file that isn't a recording, a row for each side | `site/explain.ts`; `explain.test.ts` | the native viewer's `explain`, `crates/viewer/src/explain.rs`; its tests |
| `files.json` | what a set of chosen or dropped files opens as, by their names: one recording with its sidecar, a list of several in order, zips to unzip first, a capture to convert, or words saying why not; and, in rows marked `only`, what the native viewer takes while a recording is shown (`shown`), where a sidecar dropped alone is read over it, and where there's nothing to open, a row for each side | `site/files.ts`; `files.test.ts` | the native viewer's `files`, `crates/viewer/src/files.rs`; its tests |
| `ends.json` | what a viewer says of an item's end the recording doesn't hold: a cut's words by the boundary that made it, and the note on a decoder older than contract 1.2 | `web/src/elements/ends.ts`; `ends.test.ts` | `present`'s `cut_label` and `LEGACY_ENDS`, `crates/present/src/text.rs`; its tests |
| `persistence.json` | a persistence table's anchor, the window around each occurrence and the span its occurrences come from, each read or refused in words; `tickwave merge --anchor`'s anchor, whose edge is split as `edge_anchor` splits a persistence anchor's, so rows of each hold the same splits; the rows a view lays a table out in; the role painting a paint filter's channel at an occurrence's tick; a pixel's shade by the share of occurrences that passed through it; a persistence view's key and pointer readout in words, and the key's while it waits on its host; the readout's lines under the plot for its cursors and its selection; the most pixels a fold counts; and small folds of a digital trace, worked by hand: the counts in each pixel | `web/src/persistence.ts`, the rows, the shade, the key's, the pointer readout's and the readout's words, and the pixel bound; `persistence.test.ts` | format's `annotations::persistence`, `crates/format/src/annotations/persistence.rs`; its tests. The CLI's `anchor`, `crates/cli/src/main.rs`; its tests. The view core's `persistence`, the rows, the paint, the shade, the words, the pixel bound and the fold; `tables.rs` |

A file holds `tests`, each a named group of rows that runs as one test. A row gives:

- `fn`: the function, by its Rust name. Each test file maps it to its own.
- `args`: its arguments by name. One left out takes the function's default: `step` and `runs` 1,
  an axis's `gap` 16. A timebase or a period is `[num, den]`.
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
some numbers, so `"Infinity"`, `"-Infinity"` and `"NaN"` stand for them, and a count of
`"Infinity"` is a tile whose channel's count doesn't matter. A no-break space and the minus sign
are written `\u00a0` and `\u2212`, since they look like a space and a hyphen. A pulse's edge is a
tick, `null` where there is none, or `"unread"` where the edges in hand don't reach it. A periods
row's `clock` stands for a clock's edges, as runs of periods, which the file's `about` describes. A
row's `gap_ends` are the ends of its span's gaps, each `[tick, level]`, in order; none where it
gives none.

Rows in one group that name the same `samples` read one tile in the web's tests, as two draws of
one tile do: the web keeps a tile's runs between draws.

A notes row's text is measured a fixed width a character. The web counts a string's UTF-16 units
and the Rust core its characters, and they cut a label at those, so the rows keep to characters of
the Basic Multilingual Plane. `around`'s window is in whole ticks: the web's fractional one is
rounded outward to compare.
