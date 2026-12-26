# Rendering a figure

`tickwave render` draws a window of a recording as an image, the way the viewer draws it: each
channel in its row with its name, on one time axis, with the value marks, the overlaid rows, the
decoded tracks and the annotations the viewer would show there. It writes an SVG or a PNG. Reach for
it where a page can't run tickwave's elements, such as a README, a paper or a slide, or where a
still figure says all the reader needs. Where the reader should move along the capture and read
it, put the capture in the page instead
([Publishing a recording](converter.md#publishing-a-recording)). For a quick picture of what's on
your screen, both viewers can [save one](viewer.md#saving-a-picture).

![tickwave render's drawing of overlaid.tickwave, the whole 40 ms: the Rails row, its key V5 solid and V3 and V1 dashed, on one scale from 1 V to 6 V; the annotation "The load is on" from 10 ms to 25 ms, over the row it's about; that row, I / P, its key I and P, each trace's own marks stacked beside its line, 150 mA and 400 mW over 0 mW and 0 mA; EN in a lane of its own; and the time axis from 5 ms to 35 ms](img/render/rails-day.webp)

```sh
tickwave render overlaid.tickwave --sidecar overlaid.annotations.toml --width 720 -o rails.svg
```

That's the repository's synthetic recording of three supply rails and a load,
`web/fixtures/overlaid.tickwave`, drawn with the sidecar beside it. The figures on this page are
`tickwave render`'s own PNGs, taken at the page's width by day and by night.

It draws a capture too, such as a sigrok session, converted in memory for the figure
([Describing a recording](converter.md#describing-a-recording)).

It draws by the viewer's own rules, so a figure shows what a reader sees when they open the
recording at that window. The rest of the viewer stays out: there's no pointer,
toolbar or panel in a figure. A figure is also shorter than a view, which holds room so that nothing
moves as you pan. In a figure, an annotation sits right over the first row it's about, and a decoded
row with nothing in the window takes only the height of its name.

## The window and the channels

`--window` gives the window as `START..END`, as `tickwave open --window` takes it: both ends whole
numbers of the recording's ticks, or both decimals with a unit.

```sh
tickwave render overlaid.tickwave --sidecar overlaid.annotations.toml --window 8ms..27ms -o load.svg
```

`--annotation` gives an annotation's id, or a decoded item's citation, and draws the window an
inset shows it over: its span with 6 % of the span either side, or for a point, the larger of 1,000
ticks and a two-thousandth of the recording either side. That's tighter than the window the
viewer's `--at` opens at, which leaves a quarter of the span either side. Over the rows it draws the
annotation's own label on its span, and the annotations that lie inside that span, and no others. An
inset on a page leaves that label out, since the words around it say what it shows. A citation is
found through the recording's decode record where it's current, and by decoding the recording where
it isn't. It has no label of its own: its item's box in the track says what it is.

With neither, the window is the span the recording's stored view opens at (its sidecar's
[`[view]`](../../ANNOTATIONS.md#the-stored-view)), else the whole recording.

`--channel` names a channel to draw. Give it once for each, in the order they draw. Without it,
render draws the channels the stored view shows, else every channel. That holds with
`--annotation` too: as with an inset, the annotation's own channels don't choose them.

`--sidecar` draws the recording with a sidecar's hand-written file in place of the one it bundles,
as the viewer takes one: its annotations, overlays, decoders and stored view all apply, and
`--annotation` looks in it. Without `--sidecar`, a recording is drawn with the
`<name>.annotations.toml` beside it, if there is one, and render says so. Render draws no `paint`: a line that an annotation paints in a role's
look on a page draws in its own. Its includes are read from beside it. It's checked against the
recording first, and a sidecar with problems stops the render, listing them. A bundled sidecar that
doesn't read doesn't stop the render, which draws every channel in a row of its own.

## SVG or PNG

`--format` chooses `svg` or `png`. Without it, `-o`'s extension does, `.svg` or `.png`, and any
other is refused. Without either, the render is an SVG. Without `-o`, or with `-o -`, it goes to
standard output. The file is written whole once it's drawn, so Ctrl-C during a render leaves nothing
behind.

An SVG stands alone and loads nothing. Its text stays text, set in subsets of the site's fonts,
Hanken Grotesk and Martian Mono, that the file carries. Every colour is one of the design system's
roles, written as the page's token with the design system's value after it, by day, and by night
where the reader's system asks for dark. So an SVG shown as an image follows its reader's day or
night, and one set inline in a page of the project takes that page's tokens. A trace's series
colour, such as the load current's `verge`, falls back the same way: the page's `--series-verge`,
else the design system's value of it. A series the design system doesn't name takes the trace's own
colour instead. A program that knows no tokens, such as Inkscape, draws the day's colours.

A PNG takes one face's colours, the ones the SVG falls back on: `--face day`, the default, or
`--face night`. An SVG takes no `--face`, as it carries both. A PNG has a pixel for each device
pixel, and `--scale` gives how many device pixels make a CSS px, 2 unless you give it. So
`--width 720 --scale 3` writes a PNG 2,160 pixels wide, sharp at 720 CSS px on a screen of three
device pixels a CSS px. Both formats draw from one list of shapes, so a PNG shows what its SVG
shows on that face.

Both draw on the colour of the design system's pages. `--background` draws on another: `white`, for
paper, or a colour as `'#rrggbb'`, in quotes, as a shell takes a bare `#` for a comment. The ink is
the day's or the night's, whichever stands out more on it, so a colour takes no `--face`, and an SVG
drawn on one looks the same to every reader, by day or by night.

`--background none` draws on nothing, so what the figure lies on shows through. Render can't tell
what that will be: give a PNG `--face day`, the default, to lie on something light, and
`--face night` to lie on something dark. An SVG still follows its reader's day or night, so what's
under it has to follow them too.

## Width, scale and busy channels

`--width` is the width the image is shown at, in CSS px, 960 unless you give it. Names, axis labels
and how crowded a channel reads are all decided at it, so give the width the figure will show at.
The figures here are 720 px wide, this page's column.

For paper, give the width in millimetres, such as a journal's column:

```sh
tickwave render overlaid.tickwave --sidecar overlaid.annotations.toml \
    --width 85mm --background white -o rails.png
```

Names and annotations then print at 9 pt and axis labels at 8.25 pt, whatever the width, as long as
the figure is placed at the size it was drawn for. The file says that size: an SVG gives it in mm,
and a PNG gives its pixels an inch. `--dpi` sets how many of those there are, 300 unless you give
it, so the PNG above is 1,004 pixels wide. `--dpi` goes with a width in millimetres and `--scale`
with one in CSS px, and render refuses either with the other. It refuses an image more than 65,536
pixels wide too, and a PNG of more than 536,870,912 pixels in all. An A0 sheet at 600 dpi is just
over that: draw one so large as an SVG, or give a smaller `--dpi`.

A trace is read and drawn a column for each device pixel, `--scale` of them a CSS px or `--dpi` of
them an inch. Where a digital channel's edges come closer together than a device pixel, its lane
shades the band between its levels instead, as the viewer's does
([Where edges crowd](viewer.md#where-edges-crowd)).

`--oversample` sets how finely a channel is read for those shades: the larger the number, the
finer, and 64 unless you give one. `--oversample 1` reads as the viewer reads, the quickest.
`--oversample exact` reads every edge or sample, however many, and shows a bar while it does.

## Analog rows and overlays

An analog row shows its channel's whole range, from its least to its greatest value out to round
steps, with a mark at each end. `--values fit` shows the values the window holds instead, as a
page's `values="fit"` does. Either way the names column keeps room for the widest marks each unit
takes, as a view's does. A mark never carries a digit finer than the channel's resolution
([How the scale starts](viewer.md#how-the-scale-starts)).

A sidecar's `[[overlay]]` tables draw several analog channels in one row
([Overlays](../../ANNOTATIONS.md#overlays)), and render draws them as the viewer does. The row's
names column holds its label, or its channels' names, and a key of each trace's line and name. In
the figure at the top, the rails share one scale, marked once for all three, and the load's current
and power each keep their own, their marks stacked beside each trace's line. A figure too narrow for
the key's names and those lines leaves out the lines beside the marks. The marks at the row's edges
are then the first trace's, and the next trace's lie inside them. `--no-overlays` draws each channel
in a row of its own instead.

## Decoded tracks

Where the recording's sidecar holds `[[decode]]` tables ([Decoding](../../ANNOTATIONS.md#decoding)),
render runs them and draws each analysis as a track under the rows, as the viewer draws it
([Reading the tracks](viewer.md#reading-the-tracks)). A track is shaded from where its decoder
stopped, if it broke a rule, and render says on stderr when and why. Here is one SWD transfer of the
decoders' synthetic fixture, `testdata/decoders/swd-wait-runs.tickwave`, drawn by its citation, with
a sidecar holding one SWD `[[decode]]` table. `-d swd:swclk=SWCLK,swdio=SWDIO` would do in the
sidecar's place: it gives a decoder as [`tickwave decode`](converter.md#decoding-a-recording) takes
one, once for each, and render draws those instead of the bundled sidecar's:

```sh
tickwave render swd-wait-runs.tickwave --sidecar swd.annotations.toml \
    --annotation swd/transfer/23510 --width 720 -o transfer.svg
```

![tickwave render's drawing of the SWD transfer swd/transfer/23510, SWCLK and SWDIO over the SWD track: the transfers row holds "Read AP 0x0C: OK, 0x24770011", the parts row Request, OK and "Data and parity", the WAIT runs row the end of the run before it, and the bits row the request as 0x9F, then the data's bits, each part filled by who drives it; the time axis from 25 µs to 70 µs](img/render/transfer-day.webp)

Over a wider window, each box takes the fullest of its item's labels that fits, and one with room
for none stays bare. Here is the whole fixture:

![tickwave render's drawing of the whole of swd-wait-runs.tickwave, 1.04 ms: SWCLK shaded as a busy lane, SWDIO's bursts, and the SWD track's rows, the transfers labelled AP or DP where those fit and bare where they don't, the WAIT runs row holding the run of 40 as "Read AP 0x0C: 40 WAIT in 600 µs, then OK", and the bits row's parts filled by who drives them, too narrow to show their values; the time axis from 0.1 ms to 1.0 ms](img/render/whole-day.webp)

Where a row's items crowd closer than its boxes can be drawn, it shades the columns where they start
instead, as the viewer's does.

An image has nothing provisional in it, so render runs the decode to the recording's end before it
draws. Where the recording holds a decode record that's current for its tables, the record gives
the tracks at once. Without one, render says so first: it names an analysis it decodes from the
start, and the command that writes a record, `tickwave decode <recording> --record`, with
`--sidecar` where you gave one. Then it decodes the whole recording from its start, which takes a
while for a long capture. So write the record once
([Writing the decode into the recording](converter.md#writing-the-decode-into-the-recording)), then
render as many figures from it as you like.

The sidecar's aliases of decoded items join the lane of notes at their anchors, as in the viewer.
One whose item the decode doesn't hold draws dashed in the attention ink.

## Persistence views

`--persistence` draws one of the sidecar's persistence views in place of a window: every occurrence
of its anchor laid over the others, each pixel shaded by the share of the occurrences that pass
through it ([Persistence views](viewer.md#persistence-views)). Here the sidecar holds the SWD
example's decoder and one persistence view, of SWCLK and SWDIO at each rise of SWCLK where the
target drives SWDIO. The two lines at its top name the file's format and the recording's content id,
which every sidecar has to give:

```toml
format = "tickwave-annotations/1.3"
recording_id = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697"

[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[persistence]]
id = "target"
label = "SWDIO where the target drives it, at each SWCLK rise"
anchor = "SWCLK:rise"
around = "-200ns..800ns"
paint = { channel = "SWDIO", role = "target" }
traces = [{ channel = "SWCLK" }, { channel = "SWDIO" }]
```

```sh
tickwave render identify-swd.tickwave --sidecar target.annotations.toml --persistence target \
    --width 720 -o target.svg
```

![tickwave render's drawing of the persistence view "target" of identify-swd.tickwave, from −200 ns to 800 ns around each SWCLK rise the target drives SWDIO at: SWCLK rises at 0 and falls at about 500 ns, and SWDIO's two levels change in a narrow band of strokes just after 0. A rule across the rows marks 0. The key over the rows reads "share of 4,716 occurrences", and the time axis runs from −100 ns to 700 ns](img/render/target-day.webp)

Render lays out the rows and shades them as the viewer does, with the key over the rows and a rule
across them at 0. In an SVG, the axis, the names and the key stay vectors. Each trace's shade is its
colour under a mask, an image of its opacities at the PNG's pixels, so it follows the reader's day
or night as the rest of the SVG does.

Render folds every occurrence before it draws. Where the table needs decoded items, as this one's
`paint` does, it decodes the recording first, as it does for the tracks above: from the decode
record where it's current, else from the start, saying so first. While it folds, it shows how many
occurrences it has folded.

A table the sidecar doesn't have, or leaves out with a problem, stops the render, and so does an
anchor or a `paint` role no decoder declares. `--persistence` takes the place of `--window`,
`--annotation`, `--channel`, `--no-overlays`, `--values` and `--oversample`, and refuses them.

## Where next

- [The viewer](viewer.md): what each row, scale and track shows, which a figure shows the same way.
- [The converter](converter.md): every other command of `tickwave`.
- [Sidecar](../../ANNOTATIONS.md): the stored view, overlays, decoders and persistence views a
  figure draws by.
