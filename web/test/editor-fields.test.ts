// What the annotation editor writes into the hand-written file's fields: times that read back as
// the tick they came from, and ids a page can cite.

import { test } from "node:test";
import assert from "node:assert/strict";
import { idFrom, settingTime, shifted, timeText } from "../../site/editor-fields.ts";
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

test("a Save setting comes within 0.01 of its tick, which the converter and the merge hold a move and an alignment to, and keeps the field's text where that does", () => {
  const at = (hz: number) => ({ num: hz, den: 1 });
  for (const [ticks, tb, want] of [
    // One tick at 96 MHz is 10.4167 ns, which the field writes as 10 ns, 0.96 of a tick.
    [1, at(96e6), "10.4 ns"],
    [-1, at(96e6), "-10.4 ns"],
    [2, at(96e6), "20.8 ns"],
    [200, at(96e6), "2.0833 µs"],
    // Exact: the field's text.
    [96, at(96e6), "1.00 µs"],
    [0, at(96e6), "0 ns"],
    // 7 ticks at 12 GHz, the identify-swd and energy fixtures' merged rate, is 583.3 ps; the field
    // writes 580 ps, 6.96 ticks.
    [7, at(12e9), "583 ps"],
    // One tick at 31.5 kHz is 31.746 µs; the field writes 30 µs, 0.945 of a tick.
    [1, at(31500), "32 µs"],
    [12345678, at(31500), "391.926286 s"],
    // At 3 Hz, 330 ms is exactly 0.01 of a tick off 1, which the merge takes.
    [1, at(3), "330 ms"],
    [10, at(3), "3.33 s"],
    [5, at(1024), "4.88 ms"],
  ] as const) {
    assert.equal(settingTime(ticks, tb), want, `${ticks} at ${tb.num} Hz`);
  }
});

test("an id comes from the label, in lower case with dashes, and unlike the ids taken", () => {
  assert.equal(idFrom("The 12-cycle period before read data", new Set()), "the-12-cycle-period-before-read-data");
  assert.equal(idFrom("Café: ACK/NAK", new Set()), "cafe-ack-nak");
  assert.equal(idFrom("misread", new Set(["misread", "misread-2"])), "misread-3");
  assert.equal(idFrom("  ", new Set()), "annotation");
  assert.ok(idFrom("x".repeat(60), new Set()).length <= 40);
  assert.doesNotMatch(idFrom("a / b c", new Set()), /[\s/]/);
});

test("a time field shifted by a move: ticks or a time, written back as a time; as typed where there is no move or no time", () => {
  const tb = { num: 10_000_000, den: 1 };
  assert.equal(shifted(5000, -10, tb), timeText(4990, tb));
  assert.equal(shifted("500.0 µs", 10, tb), timeText(5010, tb));
  assert.equal(shifted("0.5 ms", 0, tb), "0.5 ms");
  assert.equal(shifted(undefined, 10, tb), undefined);
  assert.equal(shifted("soon", 10, tb), "soon");
});
