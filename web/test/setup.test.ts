// What a capture on the Open page takes from a recording saved before (site/setup.ts), held to the
// table the native viewer's test reads.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { takeSetup, type Channel, type Setup } from "../../site/setup.ts";

const table = JSON.parse(readFileSync(new URL("../../testdata/view/setup.json", import.meta.url), "utf8")) as { cases: { name: string; setup: Setup; capture: Channel[]; expect: unknown }[] };

for (const c of table.cases) test(c.name, () => assert.deepEqual(takeSetup(c.setup, c.capture), c.expect));
