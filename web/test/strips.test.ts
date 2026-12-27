// Boxes drawn by the column: each pixel takes the share of it that they cover, whatever part of a
// pixel they start at and however narrow, on a screen of any ratio.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Bands } from "../src/render/strips.ts";
import { canvases, stripOf, type Strip } from "./sheet-stub.ts";

/** Subpixels a side: every edge below lies on one. */
const SUB = 16;

type Box = readonly [x0: number, x1: number];

/** The strips `draw` has bands draw, over 60 device pixels at `dpr`. */
function strips(dpr: number, draw: (bands: Bands) => void): Strip[] {
  const out: Strip[] = [];
  const bands = new Bands(0, 60 / dpr, dpr);
  draw(bands);
  bands.draw({ save() {}, restore() {}, setTransform() {}, drawImage: (...args: unknown[]) => out.push(stripOf(args)) } as unknown as CanvasRenderingContext2D);
  return out;
}

/** The alpha at each device pixel, a row at a time. */
function alphas(of: readonly Strip[], height: number): number[][] {
  const rows = Array.from({ length: height }, () => new Array<number>(60).fill(0));
  for (const { pixels, x, y, height: h } of of) for (let r = y; r < y + h; r++) pixels.forEach((p, c) => (rows[r][x + c] = p[3]));
  return rows;
}

/** The share of each pixel that outlines `line` wide inside `boxes`, from `y0` to `y1`, cover, by
 * its subpixels; all of it for boxes filled, with no `line`. Lengths in device pixels. */
function covered(boxes: readonly Box[], y0: number, y1: number, line: number | null, height: number): number[][] {
  const at = (k: number) => (k + 0.5) / SUB;
  const inked = (x: number, y: number) =>
    y > y0 && y < y1 && boxes.some(([l, r]) => x > l && x < r && (line === null || y < y0 + line || y > y1 - line || x < l + line || x > r - line));
  return Array.from({ length: height }, (_, y) =>
    Array.from({ length: 60 }, (_, x) => {
      let n = 0;
      for (let j = 0; j < SUB; j++) for (let i = 0; i < SUB; i++) n += Number(inked(x + at(i), y + at(j)));
      return n / SUB ** 2;
    }),
  );
}

function close(got: number[][], share: number[][], said: string): void {
  got.forEach((row, y) => row.forEach((a, x) => assert.ok(Math.abs(a - 255 * share[y][x]) <= 1, `${said}: ${a} for ${255 * share[y][x]} at ${x}, ${y}`)));
}

/** Device-pixel boxes, in subpixels: under a pixel wide and over, some touching, some apart. */
const ROW: readonly Box[] = [[0, 5], [5, 16], [20, 47], [47, 64], [70, 86], [86, 102], [150, 183], [183, 260], [265, 500], [500, 503], [507, 900]].map(([a, b]) => [a / SUB, b / SUB]);

for (const dpr of [1, 1.25, 1.5, 2]) {
  test(`at ${dpr} device pixels, a row of boxes covers each pixel as much as they do, outlined or filled`, (t) => {
    canvases(t);
    const draw = (each: (b: Bands, x: number, w: number) => void) => alphas(strips(dpr, (b) => ROW.forEach(([l, r]) => each(b, l / dpr, (r - l) / dpr))), 30);
    close(draw((b, x, w) => b.outline("#123456", 1, x, 3, w, 9)), covered(ROW, 3 * dpr, 12 * dpr, dpr, 30), "outlined");
    close(draw((b, x, w) => b.outline("#123456", 2, x, 3, w, 9)), covered(ROW, 3 * dpr, 12 * dpr, 2 * dpr, 30), "outlined twice as wide");
    close(draw((b, x, w) => b.fill("#123456", x, 3, w, 9)), covered(ROW, 3 * dpr, 12 * dpr, null, 30), "filled");
  });
}

test("a box drawn over the start of the next, or inside another, darkens no column they share", (t) => {
  canvases(t);
  // The first two an item a pixel wide at least, the next starting inside it; then one starting
  // inside a wide one, whose side shows there, and ending past it.
  const boxes: Box[] = [[1.25, 2.25], [1.75, 2.75], [10, 30], [20.5, 40.25]];
  const got = alphas(strips(1, (b) => boxes.forEach(([l, r]) => b.outline("#123456", 1, l, 2, r - l, 8))), 12);
  close(got, covered(boxes, 2, 10, 1, 12), "overlapping");
});

test("a fill lies under the outlines, each in its colour and at its opacity", (t) => {
  canvases(t);
  const [fill, outline, ...rest] = strips(1, (b) => {
    b.outline("#0000ff", 1, 4, 2, 10, 1);
    b.fill("#ff0000", 4, 2, 10, 1, 0.5);
  });
  assert.equal(rest.length, 0);
  assert.deepEqual([fill.pixels[3], fill.pixels[4]], [[0, 0, 0, 0], [255, 0, 0, 128]]);
  assert.deepEqual(outline.pixels[4], [0, 0, 255, 255]);
});
