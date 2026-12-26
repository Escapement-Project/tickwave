# tickwave vX.Y.Z for a web page

These files show `.tickwave` recordings in a page. Put this folder on your site, and link two of them
from the page:

```html
<link rel="stylesheet" href="tickwave-web-vX.Y.Z/tickwave.css">
<script type="module" src="tickwave-web-vX.Y.Z/tickwave.js"></script>

<tickwave-view src="capture.tickwave"></tickwave-view>
```

The script needs its `type="module"`: without it, nothing shows. Keep the folder whole, because
`tickwave.js` finds the rest beside itself.

| File | When a page loads it |
| --- | --- |
| `tickwave.js` | always: it defines the elements |
| `tickwave.css` | always: it keeps the elements' room until they're defined |
| `tickwave-worker.js`, `tickwave.wasm` | with its first recording |
| `tickwave-decode-worker.js`, `tickwave-decode.wasm` | when it first decodes one |
| `tickwave-convert-worker.js`, `tickwave-convert.wasm` | when a reader first exports one, which takes the view's `download` attribute |
| `tickwave-chart.js` | for a `<tickwave-chart>`: give it a script tag of its own |
| `tickwave-load.js` | instead of `tickwave.js` and `tickwave-chart.js`, to load each only once a reader comes near one of its elements |

[Elements](https://escapement-project.github.io/tickwave/docs/elements.html) says what the elements
show and how to set them. tickwave is under the MIT licence or the Apache-2.0 one, whichever you
choose. THIRD-PARTY-LICENSES.md has the notices of what these files are built from.
