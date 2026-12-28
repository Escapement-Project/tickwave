# escapement-tickwave-render

This crate draws a window of a recording once, as tickwave's web view draws it, for `tickwave
render`: a still figure for a page, a README or anything else that takes an image. Every rule it
draws by comes from the view crate and from `escapement-tickwave-present`, the code the web view and
the native renderer draw by: a column's look, the time axis, an analog row's range and marks, the
rows a sidecar overlays, the lane of notes, which rows a decoder has and what they show, or a
persistence view's fold in their place. This crate lays them out and writes them, as an SVG or a PNG.

## Drawing

`render` takes a recording, an `Ask`, a cancel flag and a progress callback, and gives a `Scene`.
Build an `Ask` with `Ask::new(window, channels)`, the window in the recording's ticks and the
channels by index in the order they draw, then set the rest:

- `width`: the width the figure shows at, in CSS px, 960 unless set. Names, labels and how crowded
  a channel reads are decided at it.
- `scale`: device pixels a CSS px, 2 unless set, at least a quarter. A trace is read and drawn a
  column a device pixel, and a PNG has a pixel for each.
- `paper`: a width in mm and device pixels an inch, in place of `width` and `scale`. A CSS px is
  then 1/96 inch, so a name is set at 9.75 pt and an axis label at 8.25 pt whatever the width. The SVG
  gives its size in mm, and the PNG its pixels an inch.
- `background`: what to draw on, `Background::Surface`, the page's, unless set. On a
  `Background::Colour` the figure has one face, the one whose ink stands out more on it, and on
  `Background::Transparent` what it lies on shows through.
- `oversample`: how finely each channel is read, as `Recording::render_columns` reads it,
  `Oversample::default()` unless set.
- `series`: a page's series the trace takes its colour from, as a view's `series` attribute names
  one.
- `overlays`: the overlays to draw, among those `Recording::overlays` gives. None, the default,
  draws every one, and an empty list none, so each channel takes a row of its own.
- `values`: `Values::Whole`, the default, shows each analog row's whole range, and `Values::Fit`
  the values its window shows.
- `decoders`: the decoders the recording's `[[decode]]` tables bind through. The decode runs to its
  end first, and each decoder has a row, with nothing provisional in it. Without it, none has.
- `unfold`: the decoders whose every row is drawn that has something in the window, and their bits.
  The others are folded to one row.
- `as_window`: the rows of a viewer's own window. A folded decoder names its wires beside its own
  name, where a figure has their rows, and an unfolded one keeps the rows with nothing in them.
- `cursors`: A and B, either or both: a line down the rows at each with its time over it, and between
  two how long it is from one to the other.
- `names`, `heights` and `ranges`: by channel, what a viewer's own row has in place of the
  recording's name for it, a view's height for it, and the values `values` gives it.
- `annotation`: the annotation the figure is of, by its id and span. The notes drawn are its own and
  those of the annotations that lie inside it, in place of all a view would show. Of a decoded item,
  its decoder has the item's own row, its bits and its wires, and the others on those wires are left
  out.

The time axis is on top, then the lane of notes, then the rows. The channels take rows in the ask's
order, but each overlay drawn takes one row, at the place of the earliest of its channels the ask
shows (`overlay::rows`). A decoder has its row among them, as `present::rows` lists a view's: at the
place of its first wire, under its wires, and those stacked on it under that. What went wrong is
marked in that row, but for the errors the recording says its reader expects. An analog row's marks
never carry a digit finer than its channel's resolution, as the view crate's `scale` gives them. A
wire's line is in the look of the role that drives it, as the sidecar's paint and the decoders say,
and a key of those roles stands under its name unless they all look alike. A channel this version
can't read keeps its row and says so.

A view holds room so that nothing moves as its reader pans, and a figure, being still, doesn't. The
notes, annotations and a decode's aliases of decoded items, lie in as few sub-lanes as give each the
label a view's three would, and without one there is no lane. A decoded row is taller where more of
its items lie over one another. The names column takes what its rows need, up to two fifths of the
width. An overlaid row without room for its key's names beside its marks draws no line samples
beside the marks.

`progress` is told, for each channel by its place in the ask, the edges or samples read so far and
how many its window holds, while the channel is read from them. Setting the cancel flag stops the
read, and `render` gives `Error::View` with the view crate's `Cancelled`.

`Ask::fold` asks for a persistence view in place of a window and its channels (ANNOTATIONS.md,
"Persistence"): a table `Recording::persistences` gives, its whole `around` over the width, its rows
laid out as a view lays them out, with a line of the key over them for each anchor. Of the rest,
`width`, `scale`, `paper`, `background`, `series` and `decoders` apply. The fold runs to its end
before anything is drawn, a decode's walk feeding it where the table needs decoded items, and
`progress` is told each anchor's occurrences folded and how many there are, 0 until that's known.
Each trace's shade is an item of its own, a raster of opacities in the trace's colour. `Scene::svg`
writes it as a rect under a mask, an embedded PNG, so an SVG of a fold needs the `png` feature, and
without it is refused with `Error::Persistence`.

`render_with` draws from a `Decode` the caller binds instead of the one `decoders` binds, for a
caller that needs the decode before it asks, as `tickwave render --annotation` finds a decoded
item's span in it. A table that doesn't bind draws no row, and `Decode::left_out` says why.
`Decode::bind` binds the recording's tables, given the window the render will draw or a citation to
watch for; `from_start` names the first analysis the decode record doesn't give, which `run` then
decodes from the recording's start; and after `run`, `item` gives the span of an alias or the
citation watched for. Given a window, the decode tallies its items only there and a width either
side (`DecodeOptions::tally_within`), not over the whole recording. A decode bound over another
recording, even one of the same file, is refused with `Error::Decode`.

## Writing

A `Scene` is a list of rects, stroked paths and text in device pixels, each in a colour and an
opacity, some under a clip. Both writers take the same list, so a PNG shows what its SVG shows.

`Scene::svg` writes an SVG that stands alone, shown at the scene's size in CSS px, or in mm for one
on paper, its coordinates device pixels. Each colour is one of the design system's roles, written as
the page's token with the role's value from `site/tokens.css` after it: `var(--ink-2, …)`. Those
values are the day's, and the night's under `prefers-color-scheme: dark`. So the image follows its
reader's day or night, and set inline in a page of the project it takes that page's tokens. A
trace's series colour falls back the same way, on the series' value in `site/tokens.css`, and on the
trace's own colour where that names no such series. None of the roles it draws with is one the
reader's contrast setting changes. A program that reads no `var()`, such as Inkscape, draws it in
the day's values, which come first, without tokens. On a `Background::Colour`, a scene's colours are
one face's, with no tokens and nothing for the night.

`Scene::png`, with the `png` feature, on by default, writes a PNG of one face, `Colours::Day` or
`Colours::Night`, or the one a `Background::Colour` takes: a pixel for each device pixel, in the
colours the SVG falls back on for that face, as a page that sets none of the tokens shows it.
tiny-skia draws it and the png crate writes it, three bytes a pixel where every pixel is opaque.

## Text and fonts

Text is set in the site's faces: Hanken Grotesk, at the weights a row's name and the time axis
take, and Martian Mono for a decoded part's values and bits and a cursor's time. The crate carries them from
`crates/desktop/fonts/` and shapes each string with harfrust, so a label's width is its glyphs'
advances, kerned, and its fit is decided as a browser would lay it out. An SVG embeds a subset of
each face it uses, holding the characters it draws, as a data URI under a family name of its own,
so no font on a page stands in for it. Its text stays text and loads nothing. Each subset keeps the
font's copyright and its licence's description and address, as the SIL Open Font License asks of
a font carried in a document. A PNG fills each glyph from its outline, unhinted, where the shaping
placed it.

`LICENCES` gives each family's licence text, which ships with any binary that carries the faces,
so the crate's licence is `(MIT OR Apache-2.0) AND OFL-1.1`.

## Tests

`tests/svg.rs` draws the synthetic fixtures and holds each SVG to its file in `tests/expected/`,
with the fonts' data left out, as a subset's bytes are the subsetter's and a test of their own
holds them. It then reads each one back for what a reader would see: the rows' order, an edge's
place, the axis marks, the colours' fallbacks, an analog row's bands, marks and washes, a decode's
rows with what went wrong in them, and the cursors. `TICKWAVE_EXPECTED=write` writes the expected files again. The sidecars it draws
the decoders' fixtures with are in `tests/sidecars/`. `crates/bench`'s `render` bench counts the
instructions a scene and each writer take.
