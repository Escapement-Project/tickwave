// The notes and decoders on a capture converted on the Open page, carried into the saved
// recording's sidecar, from testdata/view/carry.json, which the native viewer's tests read too: a
// note moves with its channels where they all move alike, the rest keep their time, a decoder stays on the channels
// kept, what can't be carried is counted, and the recording opens as the view stood, a recording saved
// again among them.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import type { Analysis, DeclaredPersistence, StoredView } from "../src/annotations.ts";
import { carriedText, carry, keptIn, laidOver, laidText, opening, rescale, type Axis, type Kept, type Note } from "../../site/carry.ts";

interface Case {
  readonly name: string;
  readonly notes: Note[];
  readonly tables: Analysis[];
  readonly saved: { channels: [string, Kept][]; from: Axis; to: Axis & { length: number } };
  readonly expect: Record<string, unknown>;
}

const table = JSON.parse(readFileSync(new URL("../../testdata/view/carry.json", import.meta.url), "utf8")) as {
  cases: Case[];
  opens: { name: string; shown: string[]; hidden_decoders?: string[]; window: [number, number] | null; from: Axis | null; to: Axis & { length: number }; holds: string[]; expect: object | null; said: string | null }[];
  kept: { name: string; stored: StoredView | null; shown: string[]; hidden_decoders?: string[]; window: [number, number]; to: Axis & { length: number }; holds: string[]; expect: object | null; said: string | null }[];
  rescale: { tick: number; from: Axis["timebase"]; to: Axis["timebase"]; expect: number }[];
};

for (const c of table.cases) {
  test(c.name, () => {
    const carried = carry(c.notes, c.tables, { ...c.saved, channels: new Map(c.saved.channels) });
    assert.deepEqual({ ...carried, said: carriedText(carried) }, c.expect);
  });
}

for (const o of table.opens) {
  test(`opens: ${o.name}`, () => assert.deepEqual(opening({ shown: o.shown, hidden: o.hidden_decoders ?? [], window: o.window, from: o.from ?? o.to }, o.to, o.holds), { view: o.expect, said: o.said }));
}

for (const k of table.kept) {
  test(`kept: ${k.name}`, () => assert.deepEqual(keptIn(k.stored, { shown: k.shown, hidden: k.hidden_decoders ?? [], window: k.window, from: k.to }, k.to, k.holds), k.said === null ? null : { view: k.expect, said: k.said }));
}

test("a tick at another rate is the nearest, halves away from zero, exactly past 2^53", () => {
  for (const r of table.rescale) assert.equal(rescale(r.tick, r.from, r.to), r.expect, JSON.stringify(r));
  // The float formula is a tick off for the last row: the exact one is needed.
  const big = table.rescale.at(-1)!;
  assert.notEqual(Math.round((big.tick * big.to.num * big.from.den) / (big.to.den * big.from.num)), big.expect);
});

test("a persistence view on the recording saved keeps the time around it, and looks at what is left of its part", () => {
  const [from, to] = [
    { timebase: { num: 1000, den: 1 }, origin: 0, beginS: 0 },
    { timebase: { num: 4000, den: 1 }, origin: 0, beginS: 0.5, length: 800 },
  ];
  const table = (around: [number, number], span: [number, number] | null): DeclaredPersistence => ({
    id: "a",
    anchor: { by: "edge", channel: "D0", edge: "rise" },
    around,
    label: null,
    paint: null,
    scale: null,
    span: span && { by: "ticks", start: span[0], end: span[1] },
    traces: [{ channel: "D0", series: null, colour: null, dash: null, anchor: null }],
  });
  const over = (around: [number, number], span: [number, number] | null) => laidOver(table(around, span), from, to);
  assert.deepEqual(over([-10, 30], null), table([-40, 120], null));
  // What is saved is 0.2 s from 0.5 s into the capture.
  assert.deepEqual(over([-10, 30], [550, 600]), table([-40, 120], [200, 400]));
  assert.deepEqual(over([-10, 30], [600, 5000]), table([-40, 120], [400, 800]));
  assert.deepEqual(over([-10, 30], [10, 20]), table([-40, 120], null), "none of it left");
  // A tick at another rate can be less than one.
  assert.deepEqual(laidOver(table([-1, 1], null), to, { ...from, length: 10 }).around, [0, 1]);
});

test("Save says which persistence views it keeps, and how many it can't", () => {
  assert.equal(laidText(0, 0), "");
  assert.equal(laidText(2, 0), "It keeps your persistence views.");
  assert.equal(laidText(0, 1), "Left out: 1 persistence view of what isn't kept.");
  assert.equal(laidText(1, 3), "It keeps your persistence views. Left out: 3 persistence views of what isn't kept.");
});
