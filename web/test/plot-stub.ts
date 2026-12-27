// Stand-ins for the browser under a Plot in node: a 2D context that takes every call and records
// what it draws, and the frames and paths the plot asks for.

import type { PlotHost } from "../src/render/plot.ts";
import { stripOf, type Strip } from "./sheet-stub.ts";

/** What a context drew: each text, each stroke with the style, dash and width it took, and, where
 * the caller keeps them, each rectangle filled, each clip as the rectangles it took and each strip
 * of an image. */
export interface Drawn {
  readonly texts: string[];
  readonly strokes: { readonly style: string; readonly dash: readonly number[]; readonly width: number }[];
  readonly rects?: { readonly style: string; readonly x: number; readonly y: number; readonly w: number; readonly h: number }[];
  readonly clips?: { readonly x: number; readonly w: number }[][];
  readonly strips?: Strip[];
}

/** A 2D context that takes every call, and records in `drawn` the text and strokes it draws. */
export function context(drawn: Drawn): CanvasRenderingContext2D {
  let dash: readonly number[] = [];
  let path: { x: number; w: number }[] = [];
  const o: Record<string | symbol, unknown> = {};
  const fns: Record<string, unknown> = {
    measureText: (s: string) => ({ width: 7 * s.length }),
    fillText: (s: string) => void drawn.texts.push(s),
    setLineDash: (d: readonly number[]) => void (dash = [...d]),
    stroke: () => void drawn.strokes.push({ style: String(o.strokeStyle), dash, width: Number(o.lineWidth) }),
    fillRect: (x: number, y: number, w: number, h: number) => void drawn.rects?.push({ style: String(o.fillStyle), x, y, w, h }),
    beginPath: () => void (path = []),
    rect: (x: number, _y: number, w: number) => void path.push({ x, w }),
    clip: () => void drawn.clips?.push(path),
    drawImage: (...args: unknown[]) => void drawn.strips?.push(stripOf(args)),
  };
  return new Proxy(o, {
    get: (o, k) => (k in o ? o[k] : typeof k === "string" && k in fns ? fns[k] : () => undefined),
    set: (o, k, v) => ((o[k] = v), true),
  }) as unknown as CanvasRenderingContext2D;
}

/** Stand-ins for the browser's frames and paths: `frame` runs the frame the plot asked for, if
 * it asked, and says whether it did. */
export function browser(t: { after: (f: () => void) => void }): { frame: () => boolean } {
  const g = globalThis as { requestAnimationFrame?: unknown; Path2D?: unknown };
  let asked: (() => void) | null = null;
  g.requestAnimationFrame = (f: () => void) => {
    asked = f;
    return 1;
  };
  g.Path2D = function () {
    return new Proxy({}, { get: () => () => undefined });
  };
  t.after(() => {
    delete g.requestAnimationFrame;
    delete g.Path2D;
  });
  return {
    frame: () => {
      const f = asked;
      asked = null;
      f?.();
      return f !== null;
    },
  };
}

/** A plot's host that does nothing with what it is told, but for what a test sets on it. */
export const host = (): { -readonly [K in keyof PlotHost]: PlotHost[K] } => ({ onDraw() {}, onRange() {}, onError() {}, onRecovered() {}, onStall() {} });

/** Runs the frames the plot asks for, while `ms` pass. */
export async function frames(frame: () => boolean, ms: number): Promise<void> {
  const end = performance.now() + ms;
  while (performance.now() < end) {
    frame();
    await new Promise((r) => setTimeout(r, 1));
  }
  while (frame());
}
