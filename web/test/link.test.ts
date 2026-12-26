// The Open page's address with a recording in it, from testdata/view/link.json, which the native
// viewer's tests read too.

import { linkQuery, stretch } from "../../site/link.ts";
import { runTable } from "./tables.ts";

runTable("link", {
  link: ({ window, ...a }) => `?${linkQuery({ src: a.src, annotations: a.annotations, annotation: a.annotation, window: window && stretch({ start: window[0], end: window[1] }) })}`,
});
