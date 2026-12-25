// The decoder dialog's line on what an analysis has decoded.

import { test } from "node:test";
import assert from "node:assert/strict";
import { passLine } from "../src/elements/pass-line.ts";
import type { Progress } from "../src/decode/protocol.ts";

const pass = (p: Partial<Progress>): Progress => ({ settled: 0, finished: null, over: false, done: 0.4, items: 0, pass: "the pass", ...p });

test("the dialog's line says why an analysis decodes nothing while it has no items, and where it stopped whatever it has", () => {
  const why = "SWCLK has no edges";
  assert.deepEqual(passLine(pass({}), why), { text: why, stopped: false });
  assert.deepEqual(passLine(pass({}), null), { text: "the pass", stopped: false });
  assert.deepEqual(passLine(pass({ items: 3 }), why), { text: "the pass", stopped: false });
  assert.deepEqual(passLine(pass({ over: true, finished: 9 }), why), { text: why, stopped: false });
  assert.deepEqual(passLine(pass({ over: true }), why), { text: "the pass", stopped: true });
  assert.deepEqual(passLine(undefined, null), { text: "", stopped: false });
});
