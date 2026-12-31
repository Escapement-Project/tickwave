// A row of how long each of a digital channel's pulses lasts: a dot for every pulse, where it begins
// across and how long it lasts up. The recording's module places the dots and says how long those unlike
// the rest are (crates/look/src/dot_row.rs). This draws them in the page's colours.

import type { Palette } from "../palette.ts";
import { tr, trMark } from "../tr.ts";

/** What dots are asked for, in CSS pixels but for `ratio`, the device's to one of them. */
export interface DotsAsk {
  /** Whole ticks. */
  readonly start: number;
  readonly end: number;
  readonly wide: number;
  readonly tall: number;
  readonly ratio: number;
  /** A line of the figures beside a dot, and how wide each of `letters` is in it. */
  readonly high: number;
  readonly letters: string;
  readonly widths: Float64Array;
}

/** Each whole power of ten that the row's height spans, and what it says. */
export interface LengthMark {
  readonly y: number;
  readonly says: string;
}

/** How long a pulse unlike the rest is, `right` of where it begins at tick `from`. */
export interface LengthLabel {
  readonly from: number;
  readonly right: number;
  readonly y: number;
  readonly says: string;
}

/** The dots as the module gives them: `covers` is an image `wide` by three times `tall` device pixels. */
export interface DotsDrawn {
  readonly covers: Uint8ClampedArray<ArrayBuffer>;
  readonly wide: number;
  readonly tall: number;
  readonly marks: readonly LengthMark[];
  readonly labels: readonly LengthLabel[];
  /** How many pulses there are unlike the rest, of the first 1,000. */
  readonly odd: number;
}

/** The dots of ticks `[start, end)` in a row `tall` CSS pixels high. */
export interface LengthDots extends Pick<DotsDrawn, "marks" | "labels" | "odd"> {
  /** By its alpha, what the low pulses cover, under that what the high ones do, and what those unlike the
   * rest do. */
  readonly masks: ImageBitmap;
  readonly start: number;
  readonly end: number;
  readonly tall: number;
}

/** A place in the row that ticks `[start, end)` make `wide` and `tall` CSS pixels large. */
export interface PulseAsk extends Pick<DotsAsk, "start" | "end" | "wide" | "tall"> {
  readonly x: number;
  readonly y: number;
  /** How far from it a dot may be. */
  readonly reach: number;
}

/** A pulse from tick `from` to tick `to`, `ticks` of its source's long, whose dot is `y` down the row, with
 * a ring of radius `ring` about it. */
export interface Pulse {
  readonly high: boolean;
  readonly from: number;
  readonly to: number;
  readonly ticks: number;
  readonly y: number;
  readonly ring: number;
}

/** What a channel's row has to draw. */
export interface LengthRow {
  readonly dots: LengthDots | null;
  /** In place of dots: that there are none, or why. */
  readonly says: string | null;
  /** The pulse at the pointer. */
  readonly at: Pulse | null;
}

/** What the row's name says. */
export const LENGTHS_NAME = trMark("how long each lasts");
/** A row's height, and the least and the most a reader gives it, in CSS pixels. */
export const LENGTHS_PX = 76;
export const LENGTHS_LIMITS = [48, 400] as const;
/** The scale's widest label, but one of very long times. */
export const WIDEST_LENGTH = "100\u00a0µs";
/** All that a length is written with. */
export const LENGTH_LETTERS = "0123456789.\u00a0mµnps";
export const LENGTH_LINE = 13;

export interface DrawLengths {
  readonly ctx: CanvasRenderingContext2D;
  readonly palette: Palette;
  readonly row: LengthRow | undefined;
  readonly top: number;
  readonly height: number;
  readonly left: number;
  readonly right: number;
  readonly xAt: (tick: number) => number;
  /** Writes a label of the scale at `y`. */
  readonly scale: (says: string, y: number) => void;
  readonly fonts: { readonly text: string; readonly scale: string; readonly figures: string };
}

const inked = new WeakMap<ImageBitmap, { readonly inks: string; readonly canvas: HTMLCanvasElement }>();

/** `masks` in `inks`, the later over the earlier. Kept, as every frame draws it. */
function painted(masks: ImageBitmap, inks: readonly string[]): HTMLCanvasElement {
  const had = inked.get(masks);
  if (had?.inks === inks.join()) return had.canvas;
  const [width, height] = [masks.width, masks.height / inks.length];
  const [canvas, one] = [0, 1].map(() => Object.assign(document.createElement("canvas"), { width, height }));
  const [ctx, of] = [canvas.getContext("2d")!, one.getContext("2d")!];
  inks.forEach((ink, k) => {
    of.globalCompositeOperation = "copy";
    of.drawImage(masks, 0, -k * height);
    of.globalCompositeOperation = "source-in";
    of.fillStyle = ink;
    of.fillRect(0, 0, width, height);
    ctx.drawImage(one, 0, 0);
  });
  inked.set(masks, { inks: inks.join(), canvas });
  return canvas;
}

export function drawLengths(d: DrawLengths): void {
  const { ctx, palette: p, row, top, height, left, right, xAt } = d;
  if (!row) return;
  ctx.textAlign = "left";
  if (row.says !== null) {
    ctx.font = d.fonts.text;
    ctx.fillStyle = p.ink2;
    ctx.fillText(row.says, left + 8, top + height / 2 + 4, right - left - 16);
    return;
  }
  const { dots } = row;
  if (!dots) return;
  // Until those of a new height are read, the ones there are stretch to it.
  const y = (down: number) => top + (down * height) / dots.tall;
  ctx.strokeStyle = p.hair;
  ctx.lineWidth = 1;
  ctx.beginPath();
  for (const m of dots.marks) {
    const at = Math.round(y(m.y)) + 0.5;
    ctx.moveTo(left, at);
    ctx.lineTo(right, at);
  }
  ctx.stroke();
  ctx.save();
  ctx.beginPath();
  ctx.rect(left, top, right - left, height - 1);
  ctx.clip();
  const from = xAt(dots.start);
  ctx.drawImage(painted(dots.masks, [p.ink2, p.trace, p.attentionFill]), from, top, xAt(dots.end) - from, height);
  ctx.font = d.fonts.figures;
  ctx.fillStyle = p.ink;
  for (const l of dots.labels) ctx.fillText(l.says, xAt(l.from) + l.right, y(l.y) + 4);
  if (row.at) {
    ctx.strokeStyle = p.ink;
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.arc(xAt(row.at.from), y(row.at.y), row.at.ring, 0, 2 * Math.PI);
    ctx.stroke();
  }
  ctx.restore();
  // Every power of ten where they have room, else the first and the last.
  const close = dots.marks.some((m, k) => k > 0 && Math.abs(y(m.y) - y(dots.marks[k - 1].y)) < LENGTH_LINE);
  ctx.font = d.fonts.scale;
  ctx.fillStyle = p.ink2;
  dots.marks.forEach((m, k) => {
    if (!close || k === 0 || k === dots.marks.length - 1) d.scale(m.says, y(m.y) + 4);
  });
}

/** What the marks of `row`'s scale say in one line, the shortest first: "10 µs to 1 ms". */
export function lengthsLine(row: LengthRow | undefined): string {
  const marks = [...(row?.dots?.marks ?? [])].sort((a, b) => b.y - a.y);
  return marks.length < 2 ? (marks[0]?.says ?? "") : tr("{first} to {second}", { first: marks[0].says, second: marks.at(-1)!.says });
}
