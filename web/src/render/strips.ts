// Shapes in bands, drawn by the column. A view zoomed out has thousands of shapes in a band, a few
// columns wide or less: a rectangle each costs a browser far more than the columns they cover do.
// So a band's shapes are a row of an image, a pixel a device-pixel column, drawn stretched to the
// band's height.

import { onPaper } from "../face.ts";
import { rgba } from "../palette.ts";

/** How much of each of a band's columns spans cover. They come in the order they start: where one
 * starts inside those before it, the columns they share count once. */
class Cover {
  readonly of: Float32Array;
  #from = 0;
  #to = 0;

  constructor(columns: number) {
    this.of = new Float32Array(columns);
  }

  add(x0: number, x1: number): void {
    const { of } = this;
    const inside = x0 >= this.#from && x0 < this.#to;
    const from = Math.max(0, inside ? this.#to : x0);
    const to = Math.min(of.length, x1);
    this.#from = x0;
    if (!inside || x1 > this.#to) this.#to = x1;
    if (to <= from) return;
    let c = Math.trunc(from);
    if (to <= c + 1) {
      of[c] += to - from;
      return;
    }
    of[c] += c + 1 - from;
    while (++c + 1 <= to) of[c] = 1;
    if (c < to) of[c] += to - c;
  }
}

/** Boxes of one look in one band: the columns they cover, and those their outlines' sides do. */
interface Band {
  readonly colour: string;
  readonly alpha: number;
  /** Their outline's width; 0 for boxes filled. */
  readonly line: number;
  readonly y: number;
  readonly h: number;
  readonly boxes: Cover;
  readonly sides: Cover;
  /** For paper, the shapes themselves: a browser prints them sharp, and an image as coarse as the
   * screen. */
  readonly path: Path2D | null;
}

/** Boxes drawn as the columns they cover, each column at the share of it that's covered, as a canvas
 * draws a rectangle's edge. Those of one look in one band don't darken a column they share. */
export class Bands {
  readonly #bands: Band[] = [];
  readonly #dpr: number;
  readonly #left: number;
  readonly #columns: number;

  /** Over a plot from `left` to `right`, in CSS pixels as every length here is. */
  constructor(left: number, right: number, dpr: number) {
    this.#dpr = dpr;
    this.#left = Math.floor(left * dpr);
    this.#columns = Math.max(1, Math.ceil(right * dpr) - this.#left);
  }

  #band(colour: string, line: number, y: number, h: number, alpha: number): Band {
    for (const b of this.#bands) if (b.y === y && b.colour === colour && b.line === line && b.h === h && b.alpha === alpha) return b;
    const boxes = new Cover(this.#columns);
    const band = { colour, alpha, line, y, h, boxes, sides: line > 0 ? new Cover(this.#columns) : boxes, path: onPaper() ? new Path2D() : null };
    this.#bands.push(band);
    return band;
  }

  fill(colour: string, x: number, y: number, w: number, h: number, alpha = 1): void {
    const x0 = x * this.#dpr - this.#left;
    const { boxes, path } = this.#band(colour, 0, y, h, alpha);
    boxes.add(x0, x0 + w * this.#dpr);
    path?.rect(x, y, w, h);
  }

  /** A box's outline, `line` wide inside it. */
  outline(colour: string, line: number, x: number, y: number, w: number, h: number): void {
    const { boxes, sides, path } = this.#band(colour, line, y, h, 1);
    const x0 = x * this.#dpr - this.#left;
    const x1 = x0 + w * this.#dpr;
    const side = line * this.#dpr;
    boxes.add(x0, x1);
    sides.add(x0, Math.min(x1, x0 + side));
    sides.add(Math.max(x0, x1 - side), x1);
    if (!path) return;
    const across = Math.min(w, line);
    for (const at of [x, x + w - across]) path.rect(at, y, across, h);
    for (const at of [y, y + h - line]) path.rect(x, at, w, line);
  }

  /** Draws the boxes filled, then the outlines over them. */
  draw(ctx: CanvasRenderingContext2D): void {
    const columns = this.#columns;
    const bands = [...this.#bands.filter((b) => b.line === 0), ...this.#bands.filter((b) => b.line > 0)];
    const under = ctx.globalAlpha;
    for (const { path, colour, alpha } of bands) {
      if (!path) continue;
      ctx.globalAlpha = under * alpha;
      ctx.fillStyle = colour;
      ctx.fill(path);
    }
    ctx.globalAlpha = under;
    const depths = bands.map((b) => (b.path ? [] : depthsOf(b.y * this.#dpr, (b.y + b.h) * this.#dpr, b.line * this.#dpr)));
    const rows = depths.flat();
    if (rows.length === 0) return;
    const pixels = new Uint32Array(columns * rows.length);
    let i = 0;
    for (const [k, band] of bands.entries()) {
      const paint = rgba(band.colour);
      const ink = inkOf(paint);
      const most = 255 * paint[3] * band.alpha;
      const [boxes, sides] = [band.boxes.of, band.sides.of];
      for (const { box, rail } of depths[k]) {
        for (let c = 0; c < columns; c++, i++) {
          if (boxes[c] > 0) pixels[i] = ink | ((most * (Math.min(1, sides[c]) * (box - rail) + Math.min(1, boxes[c]) * rail) + 0.5) << 24);
        }
      }
    }
    drawSheet(ctx, pixels, columns, this.#left, rows.flatMap(({ at }, row) => at.map(([y, h]) => [row, y, h] as const)));
  }
}

/** The device-pixel rows of boxes from `y0` to `y1` with an outline `line` wide in them: how much of
 * a row the boxes cover, how much their outlines' tops and bottoms do, and the runs of rows, `[y,
 * height]`, that are so. */
function depthsOf(y0: number, y1: number, line: number): { readonly box: number; readonly rail: number; readonly at: [number, number][] }[] {
  const depths: { box: number; rail: number; at: [number, number][] }[] = [];
  for (let y = Math.floor(y0); y < y1; y++) {
    const covered = (from: number, to: number) => Math.max(0, Math.min(y + 1, to) - Math.max(y, from));
    const box = covered(y0, y1);
    const rail = Math.min(box, covered(y0, y0 + line) + covered(y1 - line, y1));
    const alike = depths.find((d) => Math.abs(d.box - box) + Math.abs(d.rail - rail) < 1e-6);
    const last = alike?.at.at(-1);
    if (last && last[0] + last[1] === y) last[1]++;
    else if (alike) alike.at.push([y, 1]);
    else depths.push({ box, rail, at: [[y, 1]] });
  }
  return depths;
}

let sheet: CanvasRenderingContext2D | null = null;

/** `colour` ([red, green, blue, alpha], as `rgba` gives it) as an image's pixel, its alpha left 0. */
export const inkOf = ([r, g, b]: readonly [number, number, number, number]): number => r | (g << 8) | (b << 16);

/** Draws rows of an image of `pixels`, `columns` a row, from device-pixel column `left` on: each of
 * `at` a row, and the device-pixel rows it is stretched over. */
export function drawSheet(ctx: CanvasRenderingContext2D, pixels: Uint32Array<ArrayBuffer>, columns: number, left: number, at: readonly (readonly [row: number, y: number, height: number])[]): void {
  const image = new ImageData(new Uint8ClampedArray(pixels.buffer), columns);
  sheet ??= document.createElement("canvas").getContext("2d")!;
  const { canvas } = sheet;
  if (canvas.width < columns) canvas.width = columns;
  if (canvas.height < image.height) canvas.height = image.height;
  sheet.putImageData(image, 0, 0);
  ctx.save();
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.imageSmoothingEnabled = false;
  for (const [row, y, height] of at) if (height > 0) ctx.drawImage(canvas, 0, row, columns, 1, left, y, columns, height);
  ctx.restore();
}
