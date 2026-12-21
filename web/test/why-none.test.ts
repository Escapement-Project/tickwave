// Why an analysis may decode nothing, from testdata/view/why-none.json, which present's tests read
// too.

import { whyNone } from "../src/elements/why-none.ts";
import { runTable } from "./tables.ts";

runTable("why-none", {
  why_none_shown: (a) => whyNone(a.inputs, a.channels, a.edges, new Map(a.shown)),
});
