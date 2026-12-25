# The docs' interactive figures

Each figure stands apart from the text it's in. `<name>.html` is its markup, with its own controls and caption, and `<name>.ts` draws it. The text can be rewritten around one, and one can move to another document, without a change here.

| Figure | Shows | Draws |
| --- | --- | --- |
| `drawing` | why a view is quick to draw at any zoom | `data/oscan1.bin.gz` |
| `fetching` | which bytes of the file a view asks for | `data/oscan1.bin.gz` |
| `stack` | SWD, ADIv5 and MEM-AP reading each other's items | `data/stack.json.gz` |
| `jump` | decoding from the middle, from a checkpoint | `data/jump.json.gz` |

A document has one as a still that leads to it, alone in a paragraph:

```markdown
[![what it shows](img/how-it-works/drawing-day.webp)](https://escapement-project.github.io/tickwave/docs/how-it-works.html#figure-drawing)
```

GitHub shows the still. `web/scripts/site.ts` puts the figure in its place, with the still for a page that runs no script or a figure whose data doesn't come. The build stops if the address isn't the page the figure is on.

Colours and faces come from the page's tokens, in `stage.ts`. A figure keeps its height from the first paint: its canvas has it in the markup, and words that change have room for their longest.

- `npm run figures -- how-it-works`, in `web/`, takes the stills.
- `node scripts/how-it-works.ts <folder>`, in `web/`, makes the data again from the published recordings. Run it after a change to the format, to what the web reader asks for or to a decoder's items.
