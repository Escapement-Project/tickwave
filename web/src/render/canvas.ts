// How large a canvas a browser draws. Past it, Chromium draws nothing and says nothing, and Firefox
// throws. These are Chromium's limits: Firefox takes as long a side and twice the area.

import { onPaper } from "../face.ts";

/** The longest side of a canvas, in its own pixels. */
export const LONGEST_SIDE = 65_535;

const LARGEST_AREA = 2 ** 28;

/** The height of the tallest canvas `width` CSS pixels wide, at a pixel ratio of 1. */
export function tallestCanvas(width: number): number {
  return Math.floor(Math.min(LONGEST_SIDE, LARGEST_AREA / Math.max(1, width)));
}

/** The pixel ratio a canvas of `width` by `height` CSS pixels draws at: the screen's where it fits,
 * else 1, or less where even that doesn't. */
export function canvasRatio(width: number, height: number, screen = globalThis.devicePixelRatio || 1): number {
  const fits = (ratio: number) => {
    const [w, h] = [Math.round(width * ratio), Math.round(height * ratio)];
    return w <= LONGEST_SIDE && h <= LONGEST_SIDE && w * h <= LARGEST_AREA;
  };
  const ratio = Math.max(1, screen);
  if (fits(ratio)) return ratio;
  if (fits(1)) return 1;
  // Down to a thousandth, so rounding a side up keeps within the limit.
  const most = Math.min(LONGEST_SIDE / width, LONGEST_SIDE / height, Math.sqrt(LARGEST_AREA / (width * height)));
  return Math.floor(most * 1000 - 1) / 1000;
}

/** A copy of `canvas` from its pixel `left` on, without its rows of pixels from `cut`'s first to its
 * second, over `colours`, the first undermost: a canvas is clear where nothing is drawn. */
export function onColours(canvas: HTMLCanvasElement, colours: readonly string[], left = 0, [from, to]: readonly number[] = [0, 0]): HTMLCanvasElement {
  const [width, height] = [canvas.width - left, canvas.height - (to - from)];
  const copy = Object.assign(document.createElement("canvas"), { width, height });
  const ctx = copy.getContext("2d")!;
  for (const c of colours) {
    ctx.fillStyle = c;
    ctx.fillRect(0, 0, width, height);
  }
  if (from > 0) ctx.drawImage(canvas, left, 0, width, from, 0, 0, width, from);
  ctx.drawImage(canvas, left, to, width, canvas.height - to, 0, from, width, canvas.height - to);
  return copy;
}

/** Clears a canvas to draw it again. For paper one that's `grounded` takes the background behind it,
 * because Chromium prints one drawn for the paper with white where it was cleared. A layer outside the
 * page has none and stays clear. */
export function clear(ctx: CanvasRenderingContext2D, grounded = true): void {
  const { width, height } = ctx.canvas;
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.clearRect(0, 0, width, height);
  if (!onPaper() || !grounded || !ctx.canvas.isConnected) return;
  for (let e: Element | null = ctx.canvas; e; e = e.parentElement ?? (e.getRootNode() as Partial<ShadowRoot>).host ?? null) {
    const behind = getComputedStyle(e).backgroundColor;
    if (behind === "rgba(0, 0, 0, 0)") continue;
    ctx.fillStyle = behind;
    ctx.fillRect(0, 0, width, height);
    return;
  }
}
