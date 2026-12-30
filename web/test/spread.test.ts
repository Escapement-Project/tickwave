// How the times between pairs of edges spread, as testdata/view/spread.json gives it for the native
// viewer too.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { needs, places, Spread } from "../src/spread.ts";

interface Row {
  readonly args: { shortest: number; longest: number; limit?: number; rate: number; bars: number; marks: number; drags: number[] };
  readonly expect: { bars: number[]; marks: string[]; at: number[]; limits: string[] };
  readonly note: string;
}

const table = JSON.parse(readFileSync(new URL("../../testdata/view/spread.json", import.meta.url), "utf8")) as { tests: { rows: Row[] }[] };

for (const { args, expect, note } of table.tests[0].rows) {
  test(note, () => {
    const s = new Spread(args.shortest, args.longest, args.limit ?? null);
    assert.deepEqual(s.bars(args.bars).slice(0, -1), expect.bars);
    const marks = s.marks(args.rate, args.marks);
    assert.deepEqual(marks.map((m) => m.says), expect.marks);
    marks.forEach((m, i) => assert.ok(Math.abs(m.at - expect.at[i]) < 1e-3, `${m.says} at ${m.at}`));
    assert.deepEqual(args.drags.map((at) => s.limit(at, args.rate)), expect.limits);
  });
}

test("every time has its bar, and a place on the scale agrees with its time", () => {
  for (const [shortest, longest] of [[0, 3], [1, 1], [36, 1791], [998, 1002], [10, 9_000_000], [0, Number.MAX_SAFE_INTEGER]]) {
    const s = new Spread(shortest, longest, null);
    const bars = s.bars(40);
    assert.ok(bars.length > 1 && bars.length <= 41, `${shortest} to ${longest}: ${bars}`);
    assert.ok(bars.every((b, i) => i === 0 || b > bars[i - 1]));
    assert.ok(bars[0] <= shortest && longest < bars[bars.length - 1]);
    for (const at of [0, 0.25, 1]) assert.ok(Math.abs(s.at(s.ticks(at)) - at) < 1e-9);
  }
});

test("a time past the scale stands at its end, and few whole ticks have a mark each, with none between them", () => {
  const s = new Spread(36, 1791, null);
  assert.deepEqual([0, 5000].map((t) => s.at(t)), [0, 1]);
  assert.deepEqual(new Spread(3, 4, null).marks(1e9, 20).map((m) => m.says), ["3\u00a0ns", "4\u00a0ns"]);
});

test("a key moves a limit by the least that a drag does, to round times, and never to none", () => {
  const s = new Spread(36, 1791, null);
  const at = s.at(250);
  assert.deepEqual([-1, 0, 1].map((by) => s.limit(at, 1e6, by)), ["240\u00a0\u00b5s", "250\u00a0\u00b5s", "260\u00a0\u00b5s"]);
  assert.equal(new Spread(1, 1, null).limit(0, 1e6, -1e6), "1\u00a0ns");
});

test("a limit's field and both counts find their places beside its line, wherever it stands", () => {
  const field = 84;
  for (const past of [[58, 88], [20, 20], [24, 61], [120, 30]] as const) {
    for (const width of [Math.ceil(needs(field, past)), 560]) {
      for (let x = 0; x <= width; x += 0.5) {
        const at = places(width, x, field, past);
        const all = [[at.field, field], ...at.past.map((from, i) => [from, past[i]])].map(([from, wide]) => [from, from + wide] as const);
        const [input, under, over] = all;
        const says = `${x} of ${width}: ${all.join(" | ")}`;
        assert.ok(input[0] <= x && x <= input[1], says);
        assert.ok(all.every(([from, to]) => from >= 0 && to <= width), says);
        assert.ok(under[1] < over[0], says);
        assert.ok([under, over].every(([from, to]) => to < input[0] || from > input[1]), says);
      }
    }
  }
  // With room for it on both sides, one count is left of the line and the other right of it.
  const { field: from, past } = places(560, 280, field, [58, 88]);
  assert.ok(past[0] + 58 < 280 && past[1] > from + field);
});
