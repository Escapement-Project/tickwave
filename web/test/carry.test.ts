// The notes and decoders on a capture converted on the Open page, carried into the saved
// recording's sidecar, from testdata/view/carry.json, which the native viewer's tests read too: a
// note on one channel moves with it, the rest keep their time, a decoder stays on the channels
// kept, what can't be carried is counted, and the recording opens as the view stood, a recording saved
// again among them.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import type { Analysis, StoredView } from "../src/annotations.ts";
import { carriedText, carry, keptIn, opening, rescale, type Axis, type Kept, type Note } from "../../site/carry.ts";

interface Case {
  readonly name: string;
  readonly notes: Note[];
  readonly tables: Analysis[];
  readonly saved: { channels: [string, Kept][]; from: Axis; to: Axis & { length: number } };
  readonly expect: Record<string, unknown>;
}

const table = JSON.parse(readFileSync(new URL("../../testdata/view/carry.json", import.meta.url), "utf8")) as {
  cases: Case[];
  opens: { name: string; shown: string[]; window: [number, number] | null; from: Axis | null; to: Axis & { length: number }; holds: string[]; expect: object | null; said: string | null }[];
  kept: { name: string; stored: StoredView | null; shown: string[]; window: [number, number]; to: Axis & { length: number }; holds: string[]; expect: object | null; said: string | null }[];
  rescale: { tick: number; from: Axis["timebase"]; to: Axis["timebase"]; expect: number }[];
};

for (const c of table.cases) {
  test(c.name, () => {
    const carried = carry(c.notes, c.tables, { ...c.saved, channels: new Map(c.saved.channels) });
    assert.deepEqual({ ...carried, said: carriedText(carried) }, c.expect);
  });
}

for (const o of table.opens) {
  test(`opens: ${o.name}`, () => assert.deepEqual(opening({ shown: o.shown, window: o.window, from: o.from ?? o.to }, o.to, o.holds), { view: o.expect, said: o.said }));
}

for (const k of table.kept) {
  test(`kept: ${k.name}`, () => assert.deepEqual(keptIn(k.stored, { shown: k.shown, window: k.window, from: k.to }, k.to, k.holds), k.said === null ? null : { view: k.expect, said: k.said }));
}

test("a tick at another rate is the nearest, halves away from zero, exactly past 2^53", () => {
  for (const r of table.rescale) assert.equal(rescale(r.tick, r.from, r.to), r.expect, JSON.stringify(r));
  // The float formula is a tick off for the last row: the exact one is needed.
  const big = table.rescale.at(-1)!;
  assert.notEqual(Math.round((big.tick * big.to.num * big.from.den) / (big.to.den * big.from.num)), big.expect);
});
