// What the sheet for a channel worked out from others offers (site/derive.ts), and the levels of a digital
// one (web/src/two-levels.ts), from testdata/view/worked-out.json.

import { inputsOf, product } from "../../site/derive.ts";
import { digitalName, dragged } from "../src/two-levels.ts";
import { runTable } from "./tables.ts";

runTable("worked-out", {
  inputs_of: (a) => inputsOf(a.make, a.of).map(({ word, of }) => [word, of.map((c) => c.key)]),
  product: (a) => product(a.a, a.b),
  digital_name: (a) => digitalName(a.of, a.taken),
  dragged: (a) => {
    const { held, at } = dragged({ low: a.at[0], high: a.at[1] }, a.held, a.to);
    return [held, [at.low, at.high]];
  },
});
