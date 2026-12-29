// What the sheet for a channel worked out from others offers (site/derive.ts), from
// testdata/view/worked-out.json.

import { inputsOf, product } from "../../site/derive.ts";
import { runTable } from "./tables.ts";

runTable("worked-out", {
  inputs_of: (a) => inputsOf(a.make, a.of).map(({ word, of }) => [word, of.map((c) => c.key)]),
  product: (a) => product(a.a, a.b),
});
