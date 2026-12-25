// How many of a run of lines a form shows, and what they lack, from testdata/view/lines.json, which the
// decode crate's tests read too.

import { covering, lacking } from "../src/elements/lines.ts";
import { runTable } from "./tables.ts";

runTable("lines", {
  covering: (a) => covering(a.run, a.ports, (p) => a.given.includes(p)),
  lacking: (a) => lacking(a.run, a.ports, a.count, (p) => a.given.includes(p)),
});
