// An analog row's line through its samples, on the plot's node stand-ins (overlay-fixture.ts): it
// leaves a gap at a NaN sample, and a sample between two draws alone, as a dot, as
// testdata/view/columns.json's `line_runs` has it.

import { test } from "node:test";
import assert from "node:assert/strict";
import { MemorySource } from "../src/memory-source.ts";
import { analog, drawn } from "./overlay-fixture.ts";

type Op = [string, number, number];

test("a line through samples leaves a gap at a NaN sample, and one between two NaN draws alone, as a dot", async (t) => {
  // A sample every 10 ticks to 400: NaN at 100, 150 and 170, so 160 stands alone. Shown alone, the
  // third channel, as the first two take losses before their first samples.
  const values = Float64Array.from({ length: 40 }, (_, i) => ([10, 15, 17].includes(i) ? NaN : i % 3));
  const s = new MemorySource(
    { title: "gaps", timebase: { num: 1e6, den: 1 }, length: 400, channels: [analog("A", "V", 0, 1), analog("B", "V", 0, 1), { ...analog("R", "V", 0, 0), values }] },
    { levels: [16, 256] },
  );
  // Every path the plot builds, as the ops it was given.
  const paths: Op[][] = [];
  const recordPaths = () => {
    (globalThis as { Path2D?: unknown }).Path2D = function () {
      const ops: Op[] = [];
      paths.push(ops);
      return { moveTo: (x: number, y: number) => ops.push(["M", x, y]), lineTo: (x: number, y: number) => ops.push(["L", x, y]), arc: (x: number, y: number) => ops.push(["A", x, y]), rect: () => {}, closePath: () => {} };
    };
  };
  const { plot } = await drawn(t, [2], recordPaths, [], s);
  // The stand-ins draw at one device pixel a CSS pixel.
  const x = (tick: number) => plot.xAt(tick);
  const at = (tick: number) => (o: Op) => Math.abs(o[1] - x(tick)) < 0.5;
  assert.ok(paths.flat().some((o) => o[0] === "L" && at(30)(o)), "the line through 30");
  // No segment crosses a NaN sample's place.
  for (const nan of [100, 150, 170]) {
    const across = paths.filter((p) => p.some((o, k) => k > 0 && o[0] === "L" && p[k - 1][1] < x(nan) - 0.5 && o[1] > x(nan) + 0.5));
    assert.deepEqual(across, [], `a line across ${nan}`);
  }
  // 160 alone: a dot at its place, and no line to or from it.
  assert.ok(paths.flat().some((o) => o[0] === "A" && at(160)(o)), "a dot at 160");
  assert.ok(!paths.flat().some((o) => o[0] !== "A" && at(160)(o)), "a line at 160");
});
