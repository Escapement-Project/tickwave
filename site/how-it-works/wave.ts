// A digital row painted as the viewer paints it, from its columns and their looks.

import type { DigitalColumns } from "../../web/src/render/columns.ts";
import { looks } from "../../web/src/render/shade.ts";
import { digitalTrace } from "../../web/src/render/trace.ts";

/** Every recording here counts nanoseconds. */
export const TIMEBASE = { num: 1e9, den: 1 };

export interface Row {
  readonly top: number;
  /** How deep it is, and how far inside it the levels stand. */
  readonly h: number;
  readonly inset: number;
  /** The line's width. */
  readonly lw: number;
}

/** What draws columns `c0` to `c1` of `cols` in `row`, a device pixel each, at the pen's opacity.
 * `per` is a column's ticks. */
export function painter(cols: DigitalColumns, per: number, row: Row): (pen: CanvasRenderingContext2D, colour: string, c0?: number, c1?: number) => void {
  const { top, h, inset, lw } = row;
  const [yH, yL] = [top + inset + lw / 2, top + h - inset - lw / 2];
  const line = new Path2D();
  const w = cols.state.length;
  const fills = digitalTrace(cols, looks(cols, 0, w, lw, per, TIMEBASE), w, { left: 0, yH, yL, lw }, line);
  return (pen, colour, c0 = 0, c1 = w) => {
    pen.save();
    pen.beginPath();
    pen.rect(c0, top, c1 - c0, h);
    pen.clip();
    [pen.strokeStyle, pen.fillStyle, pen.lineWidth] = [colour, colour, lw];
    pen.stroke(line);
    const base = pen.globalAlpha;
    if (fills) {
      for (const [alpha, y, depth] of [[fills.band, yH + lw / 2, yL - yH - lw], [fills.high, yH - lw / 2, lw], [fills.low, yL - lw / 2, lw]] as const) {
        for (let k = c0; k < c1; ) {
          const [a, k0] = [alpha[k], k];
          while (k < c1 && alpha[k] === a) k++;
          if (a === 0) continue;
          pen.globalAlpha = (base * a) / 255;
          pen.fillRect(k0, y, k - k0, depth);
        }
      }
    }
    pen.restore();
  };
}
