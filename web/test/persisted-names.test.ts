// The names of a persistence view on a phone, in lines over their rows, with each scale's figures at a
// line's end, 7 px a letter. Expected values are worked by hand.

import { test } from "node:test";
import assert from "node:assert/strict";
import { swatchLength } from "../src/render/overlay.ts";
import { PersistencePlot, type PersistTrace } from "../src/render/persistence.ts";
import { KEY_SWATCH } from "../src/render/plot.ts";
import { context } from "./plot-stub.ts";

const SOLID = swatchLength(null, 1.5, KEY_SWATCH) + 4;
const rail = (name: string): PersistTrace => ({ channel: name, name, colour: "#000", dash: null, unit: "V", range: { lo: 1, hi: 6, place: 0 } });

/** A view `width` wide, 10 px of it before its plot, of the analog `names` in a row and a wire under it. */
function laid(width: number, names: readonly string[], over: Partial<PersistencePlot> = {}) {
  const texts: string[] = [];
  const canvas = { style: {}, getContext: () => context({ texts, strokes: [] }) } as unknown as HTMLCanvasElement;
  const plot = new PersistencePlot(canvas, 12);
  const wire: PersistTrace = { channel: "EN", name: "EN", colour: "#000", dash: null, unit: null, range: null };
  Object.assign(plot, { column: 10, head: 40, over: true, crossed: true, pressed: true, palette: {}, traces: [...names.map(rail), wire], rows: [{ analog: names.map((_, i) => i) }, { digital: names.length }], ...over });
  const l = plot.resize(width, null);
  return { plot, l, texts, row: l.rows[0], crosses: l.crosses };
}

test("the traces of a row have their names side by side with what takes each away after it, and the scale's figures at the line's end", () => {
  const { plot, crosses, row, texts } = laid(390, ["V5", "V3", "V1"]);
  assert.equal(new Set(crosses.slice(0, 3).map((c) => c.y)).size, 1);
  // The name, 8 px, and the middle of 24.
  const first = 10 + SOLID + 14 + 8 + 12;
  assert.deepEqual(crosses.slice(0, 3).map((c) => c.x), [0, 1, 2].map((n) => first + n * (SOLID + 14 + 32 + 8)));
  assert.deepEqual(texts.filter((t) => t.includes("to")).map((t) => t.replace("\u00a0", " ")), ["1 to 6 V"]);
  assert.deepEqual(plot.figures(row), { y: crosses[0].y, width: 56 });
  assert.equal(plot.figures(plot.layout!.rows[1]), null);
});

test("those with no room beside the figures go to a line of their own, each as high as a finger needs", () => {
  const { crosses } = laid(200, ["V5", "V3", "V1"]);
  const [a, b, c] = crosses.map(({ y }) => y);
  assert.equal(b - a, 40);
  assert.equal(c, b);
  // With a mouse, as high as a line of names is.
  const mouse = laid(200, ["V5", "V3", "V1"], { pressed: false }).crosses;
  assert.equal(mouse[1].y - mouse[0].y, 26);
});

test("with a scale each, a line each, its figures at the end", () => {
  const { crosses, texts } = laid(390, ["V5", "V3"], { scale: "own" });
  assert.equal(crosses[1].y - crosses[0].y, 40);
  assert.equal(texts.filter((t) => t.includes("to")).length, 2);
});

test("figures that grow shorter again leave the names where they were", () => {
  // The three end at 230, the figures begin at 320 - 10 - 56, and longer ones at 320 - 10 - 126.
  const { plot } = laid(320, ["V5", "V3", "V1"]);
  const lines = () => new Set(plot.layout!.crosses.slice(0, 3).map((c) => c.y)).size;
  const range = (lo: number, hi: number, place: number) => {
    plot.traces = plot.traces.map((t) => (t.unit ? { ...t, range: { lo, hi, place } } : t));
    plot.resize(320, null);
    return lines();
  };
  const before = lines();
  const zoomed = range(2.0012, 2.0034, -4);
  assert.notEqual(zoomed, before);
  assert.equal(range(1, 6, 0), zoomed);
});
