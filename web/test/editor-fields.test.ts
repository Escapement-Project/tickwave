// The times the Open page writes into the hand-written file, which read back as the tick they came
// from.

import { test } from "node:test";
import assert from "node:assert/strict";
import { timeText } from "../../site/editor-fields.ts";
import { parseTime, toTicks } from "../src/time.ts";

test("a time is written at the recording's resolution and reads back as its tick", () => {
  assert.equal(timeText(317858820, { num: 1e9, den: 1 }), "317.858820 ms");
  assert.equal(timeText(0, { num: 1e9, den: 1 }), "0 ns");
  // A tick that is no whole power of ten long: three samples a microsecond, 50/3 MHz.
  for (const [tick, timebase] of [
    [7, { num: 3_000_000, den: 1 }],
    [123456789, { num: 50_000_000, den: 3 }],
    [999, { num: 781_250, den: 1 }],
  ] as const) {
    const text = timeText(tick, timebase);
    assert.equal(typeof text, "string");
    assert.equal(toTicks(parseTime(String(text))!, timebase), tick, `${tick} at ${timebase.num}/${timebase.den}`);
  }
});
