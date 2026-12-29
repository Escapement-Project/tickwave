// The Open page's address with a recording in it, from testdata/view/link.json, which the native
// viewer's tests read too.

import { cursorsText, linkQuery, stretch } from "../src/link.ts";
import { runTable } from "./tables.ts";

runTable("link", {
  link: ({ src, annotations, annotation, window: [start, end], cursors: [a, b] = [null, null] }) =>
    `?${linkQuery({ src, annotations, annotation, window: stretch({ start, end }), cursors: cursorsText({ a, b }) })}`,
});
