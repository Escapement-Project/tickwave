# tickwave charts

`<tickwave-chart>` draws measurements against a setting, such as throughput against the clock
asked for. This document specifies the element and its data, `tickwave-chart/1`.

Status: draft, with the recording format.

## What a chart is

Each series is a line through its points. A point can name the wire recording behind it, so
pointing at the point opens an inset of that recording, as `<tickwave-ref>` does for a phrase in
the text.

The x values are a short list of settings, the same for every series, and the y values are
measurements. A chart isn't a capture: it has no time axis, no zoom and no decoder.

## Loading

`tickwave-chart.js` is its own module. It's published beside `tickwave.js` in each version's
directory (`/tickwave/v<semver>/`), so one version covers every file:

```html
<script type="module" src="tickwave-chart.js"></script>
```

A page without charts never loads it. A chart loads nothing else until a reader points at a point
that names a recording. Then it imports `tickwave.js` from beside itself, and the inset loads the
worker and the WASM module as it does on any page. A page that has already loaded the elements
keeps its own.

A page can load `tickwave-load.js` instead, from the same directory. The loader defines nothing
itself. It imports `tickwave-chart.js` from beside itself once the first chart comes within 600 px
of the window, and `tickwave.js` once the first view, inset or reference does.

```html
<script type="module" src="tickwave-load.js"></script>
```

A chart in the page's markup takes no room until the module defines it, and its data comes after
that. So to keep the page still through both, link `tickwave.css`, published beside the modules,
and state the chart's room in CSS:

```html
<link rel="stylesheet" href="tickwave.css">
<style>
#throughput { --tickwave-chart-height: 250px; --tickwave-chart-readout-lines: 3; }
</style>
<tickwave-chart id="throughput" src="throughput.chart.json" readout="below"></tickwave-chart>
```

`tickwave.css` reserves the plot's height and, for a readout below, its lines, until the chart is
defined, and the chart then holds the same room until its data arrives. A legend above the plot
comes with the data, since its rows depend on the series and the width.

`tickwave-load.js` puts the same rules first in the page's head when it runs, once the page is
parsed, but a page that links `tickwave.css` in its head has them from its first frame.

## Drawing

The chart draws SVG into its own children, not into a shadow root, because Firefox's reader view
keeps an element's SVG children and drops any shadow root, clonable or not (Firefox 160).

The SVG reads the same in reader view, in a feed, or on a page without its CSS:

- Data colours come from the page's tokens when the chart draws, and go into the SVG as
  presentation attributes. Each also has a style that refers to its token, so where the page's CSS
  applies, the colours follow the face without a redraw. Reader view clears the style, and keeps
  the attributes.
- Text, grid, axes and neutral marks are `currentColor`.
- Fonts are presentation attributes, since reader view's sanitizer clears `style`.
- Nothing refers to an id (`url(#id)`), since reader view sets a `<base>`. So the entry sweep cuts
  the lines where it has reached, rather than clipping them.

The chart draws at its box's width in CSS pixels, not into a fixed `viewBox` that scales, so text
stays at its CSS size at any width, and the chart redraws when its box changes width.

d3-scale places the points on both axes. The x axis labels the settings themselves, from
`x.values`, and leaves out a label that would sit within 22 px of the one before it: a tick at a
value nobody measured would mislead. The y axis takes d3's ticks, in steps of 1, 2 or 5 times a
power of ten, unless the data fixes them. The plot's left margin makes room for the widest y label,
and for the unit above them.

## The data: `tickwave-chart/1`

A chart reads one JSON object, from a URL (`src`) or from the page (`data`). Every value is a
decimal string, as whatever measured it wrote it, so `"81.0"` keeps its last digit, where a JSON
number would lose it. A readout shows a value with exactly the digits it came with, and groups the
whole part's thousands with commas: `"1238.6"` reads "1,238.6".

The measurements page's SWD write chart, cut to three clocks:

```json
{
  "format": "tickwave-chart/1",
  "source": "mculink-bench results/throughput/2026-11-04: SWD, probe-rs 4 KiB writes, the median of two runs",
  "x": { "name": "SWD clock asked for", "unit": "MHz", "scale": "log", "values": ["20", "30", "50"] },
  "y": { "name": "4 KiB writes", "unit": "KiB/s", "scale": "linear", "max": "2500", "step": "500" },
  "series": [
    {
      "id": "clang", "name": "Verge, Clang build", "short": "Verge",
      "colour": "verge", "pattern": "solid", "marker": "circle",
      "points": [{ "value": "1238.6" }, { "value": "1779.8" }, { "value": "2257.8" }]
    },
    {
      "id": "stock", "name": "NXP's firmware V3.174", "short": "NXP",
      "colour": "nxp", "pattern": "solid", "marker": "circle",
      "points": [
        { "value": "666.7" },
        { "failed": true },
        { "partial": { "failed": 1, "of": 2, "value": "744.6" }, "verdict": "wrong" }
      ]
    }
  ],
  "limits": [{ "x": "20", "series": "stock", "label": "NXP's firmware reads right up to 20 MHz" }]
}
```

### The axes

| Field | Means |
|---|---|
| `x.values` | the settings, ascending. Every series has one point for each |
| `x.min`, `x.max` | the axis' ends, where it reaches past the first and last settings: `"0.8"` and `"62.5"` keep points at 1 and 50 MHz off the plot's edges |
| `x.name`, `x.unit`, `y.name`, `y.unit` | the axes' names. A unit is written once, at its axis |
| `x.scale`, `y.scale` | `linear` or `log` |
| `y.max`, `y.step` | a fixed top and tick step. Without them, the chart picks both from the data |
| `reference` | `"y=x"` draws the diagonal, named "as asked" in the legend |

### A series

| Field | Means |
|---|---|
| `id` | names the series in attributes, events and other charts: letters, digits, `.`, `_` and `-` |
| `name` | in the legend and in a readout below the plot |
| `short` | in the end label, a fail mark ("GCC failed"), a tooltip readout, and a readout below where `name` does not fit |
| `colour` | a series token: `verge` draws in `--series-verge`. Lower-case letters, digits, `_` and `-`, starting with a letter |
| `pattern` | `solid`, `second-build`, `reference` or `capture-second`: the design system's line patterns |
| `marker` | `circle`, `square`, `diamond`, `triangle-up` or `triangle-down` |
| `capture` | a run under energy capture: the line takes `--capture-width` and `--capture-opacity` |
| `hidden` | drawn only once the page shows it |
| `fails` | `"mark"`: a failure takes a mark at the axis ("GCC failed"). Without it, a failure shows only as the break in the line and in the readout |

### A point

A point is `null` where the series has no figure and nothing to say about it. A line only joins
neighbouring settings that both have a value, and breaks at any other, because a segment across a
setting would read as a figure there, whether the run failed, partly failed or never happened.

| Field | Means |
|---|---|
| `value` | the figure, or absent where none was measured |
| `verdict` | `wrong` where the firmware reads wrong at this setting: the segment into the point takes `--dash-misread`, and the point is hollow |
| `failed` | the run failed here: the line breaks, the readout says "failed", and a fail mark shows if the series marks its failures |
| `partial` | `{ "failed": 1, "of": 2, "value": "1180.5" }`: some runs failed, and the others gave this figure. The point has no `value`. The line breaks, a fail mark shows if the series marks its failures, and the readout gives this figure |
| `range` | `["1230.1", "1247.0"]`: the spread across runs, in the readout |
| `ring` | a ring around the point, such as for a figure measured another way: a circle 8 px out from the point's middle, unfilled, a pixel wide in `--ink`. It stays whatever the reader picks, and fades with its series. A highlight's ring, which marks what the text points at, is larger and 2 px wide, so the two read apart |
| `note` | a few words the readout adds after the figure: "18.4 MHz, the read failed partway" |
| `evidence` | `{ "recording": "...", "annotations": "...", "annotation": "..." }`: the recording, its sidecar, and the annotation that shows this point. URLs are relative to the chart's file, or to the page for data set through `data`. A failed or partial point's recording opens from its fail mark, so only in a series that marks its failures |

### A limit

A limit is a dashed vertical line at an x, with its `label` in the legend. With `series`, the line
grows from that series' point during the entry sweep.

## The element

### Attributes

| Attribute | Means |
|---|---|
| `src` | the chart's data |
| `show` | the series to draw, by id. Without it, every series not `hidden` |
| `selected` | an x selected from the start. With it, a selection stays until another replaces it. Without it, the selection follows the pointer and clears |
| `group` | charts with the same group share their selected x |
| `highlight` | points to ring, as `series@x`, and `limits` to strengthen the limit lines as their legend entry does: `"clang@50 stock@20 limits"`. A claim in the prose sets it |
| `readout` | `tooltip`, beside the selected x, or `below`, a row under the plot |
| `legend` | `above` draws a legend over the plot. Without it, the page has its own key |
| `end-labels` | names each line at its last point, with its `short`. Labels that would overlap move apart, and the plot leaves room for the widest |
| `table` | the id of the page's table that gives the chart as text. The chart keeps it in step with the plot (The table) |
| `height` | the plot's height in CSS pixels. `--tickwave-chart-height` wins over it |
| `sweep` | `off` draws at once |

### Properties, methods and events

| Property or method | Does |
|---|---|
| `data` | the chart's data as an object. Setting it redraws: a page that slices a larger table sets each slice here. The reader's picked x stays picked where the new data has it. Reading it gives the parsed data, not the object set, so a page that skips unchanged data keeps track of what it set |
| `pick(x, series)` | selects an x, a series or both, as a reader's pick does, and moves the group with it. It fires no event. `pick()` clears |
| `settled()` | resolves once the chart has drawn, its sweep included |
| `reserved` | the room the chart took at its first layout with data, `{height, lines, matches}`: the plot's height in CSS pixels, the readout's lines (null for a tooltip), and whether the page's properties reserved it. Null before |

| Event | When, and its `detail` |
|---|---|
| `tickwave-pick` | the reader picks an x or a series: `{x, series}`, either null when cleared |
| `tickwave-evidence` | the reader opens a point's recording: `{x, series, recording, annotations, annotation}`, the URLs absolute. Cancelable (see Evidence) |
| `tickwave-reserved` | the chart has laid out its first data and compared its room with the page's properties: the `reserved` value |
| `tickwave-ready` | the chart has first drawn: `{height}` |
| `tickwave-error` | the data did not load or does not parse: `{message, error}` |

### Reading a chart

A reader picks an x by pointing at the plot or tapping it, and the nearest x is picked: each x owns
the band between the midpoints to its neighbours. The chart takes focus. Focus with no x picked
picks the last, and the arrow keys step through the x values from there. Unlike End, the focus
opens no point's recording, so a reader tabbing past a chart loads nothing. Escape clears, and so
does a tap outside the chart and its table, or the focus leaving the chart. A mouse leaving the
plot clears, but a finger lifting doesn't. With `selected`, nothing clears.

A reader picks a series from the legend, from its end label, or from the chart's table, and the
other series fade to 20 %. A page picks one with `pick`, for a key of its own.

The readout gives the picked x and each shown series' figure there, with the series' swatch, its
line and marker as drawn. A figure takes its range in brackets, its partial runs, its note and its
verdict, such as "failed in 1 of 2 runs (744.6 KiB/s in the other), reads wrong". As a tooltip,
the readout sits beside the picked x, or to its left near the plot's right edge. It sits at the
plot's top, or lower where that hides less of the lines, and a long line wraps.

A readout below the plot holds a line for the x and one for each shown series, whether or not an x
is picked, so a pick moves nothing under it. Before the data, it holds the lines
`--tickwave-chart-readout-lines` states, or else those for the series `show` names. Each line stays
one line. So a series whose name doesn't fit beside its figures, at the chart's width, takes its
`short` for every x, and a name that still doesn't fit ends in an ellipsis, but a figure is never
cut. The full name stays in the line's text for a screen reader, and shows when the pointer rests
on it.

On a chart too narrow for some setting's readout to fit beside it, as on a phone, the tooltip
floats off the chart for every setting. It sits below the chart at the picked x, or above it where
the window has no room below, so it covers the page around the chart, and none of the chart.

### The table

`table` names the page's table that gives the chart as text. The chart keeps the two in step, both
ways, through the table's elements that name what they show in `data-ref`:

| `data-ref` | On | Names |
|---|---|---|
| `series@x` | a figure | a point, such as `clang@50` |
| `series` | a series' header | the series |
| `@x` | a setting's cell | the setting |

An x is written as `x.values` writes it: `@50` names the setting `"50"`, and `@50.0` none.

The chart marks those elements with three attributes, and adds nothing else to the page's table:

| Attribute | On |
|---|---|
| `data-picked` | the picked setting's cell and each figure at that setting |
| `data-dimmed` | each other series' header and figures, while a series is picked |
| `data-ringed` | a figure whose point is ringed, by `highlight` or by a reference |

The page styles them as it likes:

```html
<style>
#figures td[data-picked] { background: var(--wash); }
#figures [data-dimmed] { color: var(--ink-2); }
#figures td[data-ringed] { background: var(--ink); color: var(--page); }
</style>
```

![Figure 1, with its legend above and end labels, picked at 50 MHz: the tooltip readout "50 MHz", "Verge 2,257.8 KiB/s" and "NXP failed in 1 of 2 runs (744.6 KiB/s in the other), reads wrong" beside the picked x, and under the chart its table, a row of the settings and one for each series, with the 50 MHz column washed as those rules mark data-picked](site/docs/img/charts/picked-day.webp)

Pointing at a figure, or tapping it, picks its setting and its series in the chart, as a reader's
pick in the chart does. A header picks its series, and a setting's cell its setting, and the focus
on an element inside one, such as a link, picks the same. A mouse leaving the table clears the
pick, and so does the focus leaving it. A finger lifting doesn't, but a tap outside the table and
the chart does. With `selected`, a header leaves the selected x picked. The table's cells get no
tab stops, because the keys read the chart.

### Evidence

A point that names a recording behaves as `<tickwave-ref>` does. An inset of its annotation opens
in a popover when a mouse rests within 12 px of the point for 150 ms, when a finger taps it, or
when the keys reach its setting. The popover opens below the chart, or above it when there's no
room below, across the point's x. Nothing on the page moves, and the popover covers none of the
chart, nor a floating readout, because the picked x's rule joins it to the point. Its first line
names the series, and the inset draws the probe's lines in the series' colour. A failure's mark
opens its point's recording the same way.

![A made-up chart whose first and last points name annotations of identify-swd.tickwave, the pointer resting on the last: the tooltip readout "3", "A 200.0 kHz", and below the chart the popover, its first line naming Series A, then an inset of the annotation "Reading the debug port's ID register" with the probe's lines in the series' colour](site/docs/img/charts/evidence-day.webp)

A mouse only passing over the plot opens nothing, so it loads nothing. Where points lie on one
another, the picked series' point opens, or else the first series' in the data. The keys open the
picked series' point at that setting, or else the first there that names a recording.

A click or Enter fires `tickwave-evidence`, and a page can cancel it and take over. A finger has no
hover, so on a touch screen, a tap on a point shows its popover and fires nothing, and the next tap
on the point closes it. The popover then has Open, beside the series' name, which fires the event
as a click does. A finger held on a point that turns into a scroll closes the popover. Unless the
page cancels the event, the chart opens the page's `<tickwave-view>` of the same recording at the
annotation. With no such view, the popover stays open, and the event is all that happens.

The page decides what a point leads to, through the data it writes, and a chart never guesses a
recording from a setting.

### References to points

A `<tickwave-ref>` cites a chart's points as well as an annotation. `for` names the chart by id,
and `points` names its points as `highlight` does:

```html
Verge writes at <tickwave-ref for="figure-1" points="clang@50 stock@20">3.4×</tickwave-ref> the rate of NXP's firmware.
```

While the pointer is on the reference, the focus is on it, or a finger has tapped it, the chart
rings its points over its own `highlight`, and its table rings their figures (`data-ringed`). A
popover beside the text lists the points as the tooltip readout does: each setting in bold, then
each point at it, with its series' swatch, short name and figure. The pointer can move into the
popover, with 300 ms to cross to it. The rings go when the mouse leaves the reference and its
popover, on Escape, on a tap elsewhere, and when the focus moves anywhere else. A finger lifting
leaves them, and so does a tap on the chart or its table, which closes the popover, or the focus
moving to the chart. The reader then reads the chart with the points ringed, until the focus
leaves it for anything else. A finger has no hover, so a tap on the reference opens the popover,
and the next tap on it closes it.

![Figure 1 with two of its points ringed, its table with their figures ringed, and under them the sentence "Verge writes at 3.4× the rate of NXP's firmware." with the pointer on "3.4×", its popover listing 50 MHz, Verge 2,257.8 KiB/s, and 20 MHz, NXP 666.7 KiB/s](site/docs/img/charts/ringed-day.webp)

The arrow keys light a point in the list, and a screen reader says it, while the pointer lights
the point it's on. Enter or a click opens the lit point's recording, as a click on the point in the
chart does (Evidence), but a point of a series the chart doesn't show, or a failure without its
mark, has none to open. With no point lit, or a point that opens nothing, Enter or a click brings
the chart into view with the points ringed. They stay ringed until Escape, a press outside the
chart and its table, or the focus moving anywhere but the chart.

A reference loads nothing until it scrolls into view. Then it loads `tickwave-chart.js` from
beside `tickwave.js`, if the page hasn't, and the points' figures describe it to a screen reader.
Without scripts, it reads as its text.

### Motion

A chart sweeps in once, when 60 % of it first shows, or 60 % of the window for a chart taller than
the window. The lines draw from the first x to the last over 750 ms, easing out, and a limit grows
from its series' point as the sweep crosses it. The end labels then appear a whole character at a
time over 200 ms. A reader who prefers reduced motion, a printed page, and a chart that already has
a highlight get the end state at once. A highlight set, or a reference's points ringed, before or
while the sweep plays ends it. A face change doesn't redraw the chart, and a redraw for a resize or
new data never plays the sweep again.

### Accessibility

The plot is a focusable `role="group"` with `aria-roledescription="chart"`, as the view's plot is a
"capture". The page's caption names it, and its `table` describes it. Each x is a stop for the
arrow keys, announced as "20 MHz", and the readout is a polite live region inside the group. When a
shown point names a recording, the description adds one sentence: "Enter opens the recording
behind the picked point."

An image role wouldn't do, because its children are presentational, so the readout might never be
announced. A page with no table has the readout as the chart's only text form.

### Styling

The chart reads the tokens the other elements read (`--ink`, `--ink-2`, `--surface`, `--hair`,
`--wash`, `--series-*`, `--font-text`, `--font-figures`), and the line patterns `--dash-*`,
`--capture-width` and `--capture-opacity`. Interaction is hue-free, as on the view: an ink focus
ring and an ink wash under the pointer.

Two properties set the chart's room, and `tickwave.css` reads them too:

| Property | Sets |
|---|---|
| `--tickwave-chart-height` | the plot's height, any length. Without it, the `height` attribute's, else 330 px |
| `--tickwave-chart-readout-lines` | the lines a readout below holds before the data: one for the x, and one a series |

At its first layout with data, the chart warns in the console where the room it took isn't the
room the page reserved. That's where the `height` attribute and `--tickwave-chart-height` differ,
where the readout holds other lines than `--tickwave-chart-readout-lines` states, or where its
tallest x takes more height than those lines, as a page's rule for the readout can make it. Later
data, and the series a reader shows, change the readout without a warning, so a page script that
sets new data can set the property beside it.

## Charts from recordings

A chart only reads chart data. `tickwave chart` writes that data from recordings. Each point is an
annotation in a recording's sidecar, and its figures are the annotation's values or its measure
(ANNOTATIONS.md). A recipe, `tickwave-chart-recipe/1`, says which annotations are points and which
of their figures go on the axes. It also holds what a recording can't say: each series' look, and
the judgements on its points, such as a run that failed. Publish the recipe beside the charts and
their recordings, and a reader who downloads them can write the same charts again.

```sh
tickwave chart wire-clock.chart.toml
tickwave chart wire-clock.chart.toml --check
```

The first writes each chart file the recipe names, beside the recipe. With `--check` it writes
nothing. It compares each file with what the recipe writes, byte for byte, lists each one that's
stale or missing, and exits with status 3 if there's any. A problem with the recipe, a sidecar or a
figure writes nothing, lists every problem found, and exits with status 1. So does a chart that the
element would refuse, such as one with a colour that's no series token. Where the only problems
are broken decode records (Points from annotations), the status is 4, as `tickwave annotations check
--decode` gives. The same recipe and recordings always write the same bytes.

The measurements page's wire-clock recipe, cut to one chart and one series:

```toml
format = "tickwave-chart-recipe/1"
source = "mculink-recordings 2026-11-04: SWD, 64 KiB flash reads of an MSPM0L1306"
reference = "y=x"

[x]
name = "SWD clock asked for"
unit = "MHz"
scale = "log"
key = "asked"

[pick]
analysis = "sessions"
kind = "session"

[[chart]]
file = "wire-clock-request.chart.json"
y = { name = "Request clock", unit = "MHz", scale = "log", key = "request" }

[[series]]
recording = "stock-swd-reads.tickwave"
id = "stock-v3174"
name = "Stock V3.174"
short = "Stock"
colour = "nxp"
pattern = "solid"
marker = "circle"
fails = "mark"
points."20" = { failed = true }
points."25" = { note = "the read failed partway" }
```

| Key | Means |
|---|---|
| `format` | `"tickwave-chart-recipe/1"` |
| `source`, `reference` | as a chart's, written into each chart |
| `x` | the x axis: `name`, `unit`, `scale`, `min` and `max` as a chart's, and its figure. The figures give `x.values` |
| `pick` | which annotations are points |
| `chart` | a chart file to write: `file`, its name, beside the recipe and ending in `.chart.json`, and `y`, the y axis: `name`, `unit`, `scale`, `max` and `step` as a chart's, and its figure. One recipe writes several charts that differ only in y |
| `series` | a series: its recording, its look, and its judgements |
| `limits` | as a chart's, written into each chart |

Any key this section doesn't name is an error, anywhere in the recipe.

### Points from annotations

A series' points are annotations in its recording's sidecar. `recording` is the recording's path,
relative to the recipe. `annotations` is the sidecar's, where it isn't the one beside the recording
by the usual name, `<name>.annotations.toml`. The sidecar is resolved as `tickwave annotations check
--decode` resolves it, so an alias of a decoded item takes the item's span, measure and values
(ANNOTATIONS.md, "Decoded items"). A sidecar that doesn't check is an error. A `[[decode]]` table
whose decoder the command lacks, or can't run, is left out with a line, and so is each annotation
that names an item of it, and neither is an error. Where the recording's
decode record is missing or stale, the command decodes the recording instead and says so in a line,
and that isn't an error. A broken record, whose stamps match the sidecar's tables but a part of
which doesn't read, is an error, as it is for `annotations check --decode`.

`pick` picks an annotation whose `ref` names an item of analysis `pick.analysis` and kind
`pick.kind`. In the recipe above, that's each alias of a session. A decoded item that no annotation
names is never a point. Without `analysis`, `pick` picks each hand-written annotation that has no
`ref` and whose `kind` is `pick.kind`. A series that picks nothing is an error.

### Figures

An axis reads one figure from each picked annotation. With `key`, it's the annotation's `values`
entry of that name. With `measure = true`, it's the annotation's measure as an inset reads it,
with the inset's digits (ANNOTATIONS.md, "Measures"). An axis gives exactly one of the two. A figure
is a decimal, one space and a unit, or a decimal alone for a count.

A picked annotation without its x figure is an error, which names its recording and its id. One
without its y figure, or whose measure reads none, is a point with no `value`, though its evidence
still names the annotation.

A figure in the axis' `unit` is taken as written. A figure in another SI prefix of the same unit
moves its decimal point and keeps every digit: "4000 kHz" on an axis in MHz is `"4.000"`. The
prefixes are those the readouts write: p, n, µ, m, k, M and G. A move that would need a digit the
figure doesn't have is an error, as "4.5 MHz" would be on an axis in kHz. So is a figure in any
other unit, a unit on an axis without one, and a figure without one on an axis with one. No figure
passes through floating point.

The x values are the series' x figures, each once, in ascending order by number. A series with no
point at an x has `null` there. One number written two ways, such as "20" and "20.0", is an error,
in one series or across two. So are two picked annotations of one series at one x.

### Series in a recipe

A series takes tickwave-chart/1's series keys, `capture` and `hidden` included, and each chart
writes them as they are. It adds `recording` and `annotations`, above, and `points`, its
judgements. The chart's points come from the annotations, so the recipe's `points` holds only what a
recording can't say: `failed`, `partial`, `verdict`, `note`, `ring` and `range`, each as a chart's
point takes it (A point). A failed or partial point has no `value`.

A key of `points` is an x, matched by number, so `points."20.0"` judges the point at `"20"`. Quote
it: TOML reads `points.37.5` as a key `37` holding a key `5`. A key that matches none of the series'
picked annotations is an error. A limit's `x` matches an x by number too, and each chart writes it
as `x.values` writes it. Its `series` names a series by its `id`.

Each point's `evidence` names its annotation: the recording, the sidecar and the annotation's id,
as URLs relative to the chart file.
