---
name: tickwave-embed
description: Put a logic analyser or oscilloscope capture into a web page so that readers can look around in it, with tickwave's custom elements (tickwave-view, tickwave-inset, tickwave-ref, tickwave-chart). Use it when building or editing a web page, blog post, article or static site that talks about signals, buses, timing or measurements from captures; when a page should show a waveform or a timing diagram, a .tickwave, .sr or .vcd file, or a decoded bus; or when an embedded tickwave view stays empty or shows an error.
license: MIT OR Apache-2.0
---

# A capture in a web page

tickwave has custom elements for plain HTML. No framework, build step or JavaScript of your own is needed. This says which to use, in which order to go, and what goes wrong. The full reference is <https://github.com/Escapement-Project/tickwave/blob/main/web/README.md#the-elements>.

## Which element

| To | Use |
| --- | --- |
| back a phrase in the text | `<tickwave-ref for="capture" annotation="the-note">the phrase</tickwave-ref>`: pointing at it opens the stretch beside the text |
| have one stretch always in sight | `<tickwave-inset src="x.tickwave" annotation="the-note"></tickwave-inset>` |
| let the reader look around | `<tickwave-view id="capture" src="x.tickwave"></tickwave-view>`, closed until it's pressed |
| show figures against a setting | `<tickwave-chart>`, its data written by `tickwave chart` |
| have a picture where scripts aren't allowed, as in a README on GitHub | none of them: `tickwave render`, linked to the Open page |

An article usually wants one view with the whole recording at its end, and references to it in the text.

| Element | Attributes |
| --- | --- |
| `<tickwave-view>` | `src`, `annotations`, `open`, `window`, `channels`, `series`, `download`, `values`, `wheel`, `persistence`, `shaping` |
| `<tickwave-inset>` | `src`, `annotations`, `annotation`, `for`, `href`, `channels`, `series`, `pad`, `scale`, `sweep`, `persistence` |
| `<tickwave-ref>` | `annotation`, `for`, `src`, `annotations`, `series`, `points` |

`annotation` is a note's id or a decoded item's citation, such as `swd/transfer/377095057`, and `window` takes those too, or two times: `"377.09 ms 377.25 ms"`. `for` is the `id` of a view on the page, which a press then opens at that place. `download` offers the recording. An inset of a decoded item draws the decoder's row, one of a note doesn't.

## In this order

1. **Make a recording.** The elements read `.tickwave` files only: `tickwave convert sigrok x.sr -o x.tickwave`, or `vcd`, `csv` or `saleae`.
2. **Put what the page shows into the sidecar,** `x.annotations.toml` beside it: the notes, the decoders, what it opens at. Don't draw labels or measurements over an element with HTML or CSS. Whoever downloads the recording would lose them.

```toml
format = "tickwave-annotations/1.1"
recording_id = "blake3:…"

[view]
channels = ["SWCLK", "SWDIO"]
start = "377.09 ms"
end = "377.25 ms"

[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[annotation]]
id = "first-read"
start = "377.0946 ms"
end = "377.1484 ms"
channels = ["SWDIO"]
label = "Who are you?"
text = "The probe's first read asks the chip for its ID."
```

   `tickwave info x.tickwave` prints the id, and `tickwave decoders i2c` a decoder's table and settings. The rest of the format is <https://github.com/Escapement-Project/tickwave/blob/main/ANNOTATIONS.md>.
3. **If it decodes anything,** run `tickwave decode x.tickwave --record`, so that readers don't have to wait for the decode. It goes with tickwave's version: do it again with the new release's command when the page moves to one.
4. **Check it:** `tickwave annotations check x.tickwave --decode`. A status of 3 only says that step 3 is missing or out of date.
5. **Write the page:**

```html
<meta charset="utf-8">
<meta name="viewport" content="width=device-width">
<meta name="color-scheme" content="light dark">
<link rel="stylesheet" href="https://escapement-project.github.io/tickwave/vX.Y.Z/tickwave.css">
<script type="module" src="https://escapement-project.github.io/tickwave/vX.Y.Z/tickwave.js"></script>

<p>The sensor <tickwave-ref for="capture" annotation="no-answer">doesn't answer</tickwave-ref>
the first time.</p>

<tickwave-view id="capture" src="x.tickwave" annotations="x.annotations.toml"></tickwave-view>
```

   A `<tickwave-chart>` isn't in `tickwave.js`: link `tickwave-chart.js` from the same folder too, or `tickwave-load.js` in place of both. It leaves an empty place without a word otherwise.

6. **Serve it and look at it.** From `file://` nothing loads. `python3 -m http.server` in the page's folder is enough. Open the view, point at each reference, look at the browser's console, and look at it dark and at a phone's width.

## What goes wrong

- **`type="module"`** is needed on the script, and each element needs its closing tag: `<tickwave-view … />` swallows the rest of the page.
- **A version in the address** is a release's, and its files never change. Take one that exists. To have no other site involved, unpack the release's `tickwave-web-vX.Y.Z.zip` beside the page and keep the folder whole.
- **The two `meta` tags** are easily left out. Without `viewport` a phone shows the page tiny, and without `color-scheme` the elements stay light at night.
- **A citation** needs the decoder in the sidecar that the view names.
- **Nothing on the page checks its ids:** a closed view says nothing of a misspelt one until it's opened. For a page that's kept, `tickwave annotations check x.tickwave --cite swd/transfer/23510`, once for each item it cites, and the notes' ids against `--json`.
- **A recording that's converted again** is another recording. Its sidecar needs the new `recording_id`, which `tickwave info` prints, and the file a new name if the old one was published.
- **`annotations`** is left out only where the recording has its sidecar inside, as `tickwave bundle` makes it.
- **The recording on another host than the page** needs `Access-Control-Allow-Origin` there. GitHub Pages sends it, and byte ranges, with which a reader loads only what they look at.
- **A Content-Security-Policy** has to allow WebAssembly and inline styles. The reference has the lines.
- **A sticky header** covers a view's time axis unless the page sets `--tickwave-toolbar-top` to the header's height.
- **Colours** come from the page's CSS variables, `--ink`, `--ink-2`, `--surface`. Set those, and don't style inside the elements.
- **A page that mustn't move** as an open view or an inset loads: give that element a `min-height`.
- **An element that stays empty or says something is wrong:** the console has it too, and <https://github.com/Escapement-Project/tickwave/blob/main/web/README.md#when-nothing-shows> has each message with its cure.

Before a capture goes public, look at what else is in it: other channels, other traffic, serial numbers, keys. `tickwave trim` keeps a stretch, and `tickwave convert` with `--channel` keeps only the channels you name.
