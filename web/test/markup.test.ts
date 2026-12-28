// What Copy for a page puts on the clipboard, from testdata/view/markup.json, which the native
// viewer's tests read too.

import { addressOf, forPage, viewForPage } from "../src/elements/item-menu.ts";
import { runTable, type Row } from "./tables.ts";

/** The page's files as a view opened from the reader's own names them. */
const files = ({ recording, sidecar }: Row["args"]) => ({ src: addressOf(recording), annotations: sidecar === undefined ? null : addressOf(sidecar) });

/** The table names its entities, and the page writes them by number: the same characters. */
const NAMED: Record<string, string> = { "&#38;": "&amp;", "&#60;": "&lt;", "&#62;": "&gt;", "&#34;": "&quot;" };
const named = (markup: string) => markup.replace(/&#\d+;/g, (entity) => NAMED[entity] ?? entity);

runTable("markup", {
  reference: (a) => named(forPage(files(a), a.cited, a.words)),
  view: (a) => named(viewForPage(files(a), a.window, a.channels)),
});
