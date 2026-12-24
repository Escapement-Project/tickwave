// A plot whose rows take more than a canvas holds: it draws at a pixel ratio of 1 where the screen's
// doesn't fit, then the first rows that fit, and the rest read nothing.

import { test } from "node:test";
import assert from "node:assert/strict";
import { drawn } from "./overlay-fixture.ts";
import { MemorySource } from "../src/memory-source.ts";
import { canvasRatio, LONGEST_SIDE, tallestCanvas } from "../src/render/canvas.ts";
import type { Plot } from "../src/render/plot.ts";

const AREA = 2 ** 28;

test("a canvas keeps the screen's pixel ratio where it fits, else takes 1, and less only where 1 doesn't fit", () => {
  assert.equal(canvasRatio(900, 600, 2), 2);
  assert.equal(canvasRatio(900, 600, 0.8), 1);
  // By its side.
  assert.equal(canvasRatio(900, 32_767, 2), 2);
  assert.equal(canvasRatio(900, 32_768, 2), 1);
  assert.equal(canvasRatio(900, LONGEST_SIDE, 1), 1);
  // By its area.
  assert.equal(canvasRatio(8192, 8192, 2), 2);
  assert.equal(canvasRatio(8192, 8193, 2), 1);
  assert.equal(tallestCanvas(900), LONGEST_SIDE);
  assert.equal(tallestCanvas(8192), 32_768);
  for (const [w, h] of [[900, 65_536], [900, 300_000], [70_001, 65], [40_013, 40_009], [1, 1e7]] as const) {
    const ratio = canvasRatio(w, h, 2);
    assert.ok(ratio > 0 && ratio < 1, `${w} by ${h}: ${ratio}`);
    const [cw, ch] = [Math.round(w * ratio), Math.round(h * ratio)];
    assert.ok(cw <= LONGEST_SIDE && ch <= LONGEST_SIDE && cw * ch <= AREA, `${w} by ${h}: ${cw} by ${ch}`);
  }
});

/** A source of `n` channels of two edges, every fourth analog, that notes which it is asked for. */
function many(n: number, analog = false, levels = [16]): { source: MemorySource; asked: Set<number> } {
  const values = Float64Array.from({ length: 40 }, (_, i) => i % 2);
  const channels = Array.from({ length: n }, (_, i) =>
    analog && i % 4 === 0
      ? { kind: "analog" as const, name: `A${i}`, end: 400, unit: "V", first: 0, period: { num: 10, den: 1 }, resolution: null, values }
      : { kind: "digital" as const, name: `D${i}`, end: 400, initial: 0 as const, ticks: Float64Array.of(100, 300) },
  );
  const source = new MemorySource({ title: "many", timebase: { num: 1e6, den: 1 }, length: 400, channels }, { levels });
  const asked = new Set<number>();
  for (const what of ["edges", "samples", "overview", "edgeCount"] as const) {
    const read = source[what].bind(source) as (c: number, ...a: unknown[]) => unknown;
    Object.assign(source, { [what]: (c: number, ...a: unknown[]) => (asked.add(c), read(c, ...a)) });
  }
  return { source, asked };
}

const channelsOf = (n: number) => Array.from({ length: n }, (_, i) => i);
const names = (plot: Plot) => plot.drawn.map((t) => t.index);

test("rows past the tallest canvas are left out, and read nothing", async (t) => {
  for (const analog of [false, true]) {
    const { source, asked } = many(3000, analog);
    const { plot } = await drawn(t, channelsOf(3000), undefined, [], source);
    const l = plot.layout!;
    assert.equal(l.of, 3000);
    assert.ok(l.rows.length > 700 && l.rows.length < 2600, String(l.rows.length));
    // As many as fit: one more wouldn't.
    assert.ok(l.height <= LONGEST_SIDE && l.height > LONGEST_SIDE - 80, String(l.height));
    assert.equal(plot.canvas.height, l.height);
    assert.ok(plot.settled);
    assert.deepEqual(names(plot), channelsOf(l.rows.length));
    assert.deepEqual([...asked].sort((a, b) => a - b), channelsOf(l.rows.length));
  }
});

test("a plot whose rows fit lays out every one, at the screen's pixel ratio where that fits too", async (t) => {
  const screen = globalThis.devicePixelRatio;
  t.after(() => Object.assign(globalThis, { devicePixelRatio: screen }));
  Object.assign(globalThis, { devicePixelRatio: 2 });
  for (const [n, ratio] of [[1000, 2], [1500, 1]] as const) {
    const { source } = many(n);
    const { plot } = await drawn(t, channelsOf(n), undefined, [], source);
    const l = plot.layout!;
    assert.deepEqual([l.rows.length, l.of], [n, n]);
    assert.equal(plot.canvas.height, l.height * ratio);
    assert.equal(plot.drawn, plot.tracks);
  }
});

test("a row dragged taller pushes the last ones out, and they come back and read as it shrinks", async (t) => {
  // With no overview, a row that comes back draws nothing until its edges land: the stub draws none.
  const { source, asked } = many(2300, false, []);
  const { plot } = await drawn(t, channelsOf(2300), undefined, [], source);
  assert.equal(plot.layout!.rows.length, 2300);
  plot.heights.set(0, 10_000);
  plot.resize(800, null);
  const left = plot.layout!.rows.length;
  assert.ok(left < 2300, String(left));
  assert.ok(plot.tracks.slice(left).every((t) => t.tile === null));
  asked.clear();
  plot.heights.delete(0);
  plot.resize(800, null);
  plot.drawNow();
  assert.equal(plot.layout!.rows.length, 2300);
  assert.deepEqual([...asked].sort((a, b) => a - b), channelsOf(2300).slice(left));
});

test("a height the page gives past the tallest canvas is given up to it", async (t) => {
  const { source } = many(8, true);
  const { plot } = await drawn(t, channelsOf(8), undefined, [], source);
  const l = plot.resize(800, 200_000);
  assert.equal(l.rows.length, 8);
  assert.ok(l.height <= LONGEST_SIDE, String(l.height));
});
