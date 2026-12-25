// A real SWD recording as the decoder and checkpoint figures hold it: what the real host decoded of a
// passage and of windows across it (crates/decoders/examples/how_it_works.rs writes it), and how
// both figures draw a wire and the items of a decoder's row.

import { digitalFromEdges } from "../../web/src/render/columns.ts";
import type { Edges } from "../../web/src/source.ts";
import type { Colours, Stage } from "./stage.ts";
import { painter } from "./wave.ts";

/** Edges as steps from the one before, the first from the span's start. */
interface Steps {
  readonly high: boolean;
  readonly steps: readonly number[];
}

/** An item as it stood at a moment. `end` is null while it is open. */
export interface State {
  readonly label: string;
  readonly start: number;
  readonly end: number | null;
  readonly ok: boolean;
  /** Whether it holds a value its decoder couldn't know. */
  readonly unknown: boolean;
}

export interface StackItem {
  readonly id: string;
  /** Its decoder: 0 SWD, 1 ADIv5, 2 MEM-AP. */
  readonly a: number;
  readonly kind: string;
  readonly parent: string | null;
  /** Its states in order, `at` the end of the transfer that brought each. */
  readonly states: readonly (State & { readonly at: number })[];
  readonly what: {
    /** `[field, value, start, end, who drives the wire]`, for each that lies on the wire. */
    readonly fields: readonly (readonly [string, string, number, number, string | null])[];
    readonly links: readonly (readonly [role: string, id: string])[];
    /** `[value, tick]`, each bit where the decoder read it. */
    readonly bits: readonly (readonly [number, number])[];
  };
}

export interface WindowItem extends State {
  readonly a: number;
  readonly kind: string;
}

export interface Taken {
  /** The checkpoint it was restored from. */
  readonly restored: number | null;
  readonly provisional: boolean;
  readonly items: readonly WindowItem[];
}

/** What the decoders' figure draws: a passage of the recording. */
export interface Passage {
  readonly from: number;
  readonly to: number;
  readonly clock: Steps;
  readonly data: Steps;
  readonly items: readonly StackItem[];
  /** What items link to outside the passage. */
  readonly elsewhere: Readonly<Record<string, State>>;
}

/** What the checkpoints' figure draws: windows across the recording. */
export interface Checkpoints {
  readonly length: number;
  readonly bucket: number;
  readonly density: readonly number[];
  /** Edges between checkpoints. */
  readonly every: number;
  readonly checkpoints: readonly number[];
  readonly edges: number;
  readonly windows: readonly {
    readonly start: number;
    readonly end: number;
    /** The part of the recording it stands for: they lie end to end across it. */
    readonly over: readonly [number, number];
    /** The edges before it. */
    readonly edges: number;
    /** Of those, the ones since its checkpoint. */
    readonly again: number;
    readonly clock: Steps;
    readonly data: Steps;
    readonly exact: Taken;
    readonly ahead: Taken;
  }[];
}

/** The edges of `s` from `from`, as the viewer's drawing code takes them. */
export function edgesOf(s: Steps, from: number): Edges {
  const ticks = new Float64Array(s.steps.length);
  let at = from;
  s.steps.forEach((d, i) => (ticks[i] = at += d));
  return { level: s.high ? 1 : 0, ticks };
}

/** Draws a wire over the window from `from`, `width` ticks wide, in a row `h` CSS pixels deep at
 * `y`, each `[start, end, colour, alpha]` of `parts` in its colour. */
export function wire(s: Stage, edges: Edges, span: readonly [number, number], from: number, width: number, y: number, h: number, parts: readonly (readonly [number, number, string, number])[]): void {
  const { ctx, dpr } = s;
  const w = Math.round(s.width * dpr);
  const per = width / w;
  const cols = digitalFromEdges({ x0: from, per, count: w }, edges, span[0], span[1]);
  const x = (tick: number) => Math.min(w, Math.max(0, Math.round((tick - from) / per)));
  const paint = painter(cols, per, { top: Math.round(y * dpr), h: Math.round(h * dpr), inset: Math.round(3 * dpr), lw: Math.max(1, Math.round(1.5 * dpr)) });
  ctx.save();
  // A column a device pixel.
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  for (const [a, b, colour, alpha] of parts) {
    if (x(b) <= x(a)) continue;
    ctx.globalAlpha = alpha;
    paint(ctx, colour, x(a), x(b));
  }
  ctx.restore();
}

export const BOX = 24;

export interface Look {
  /** Still open: its end is not known yet. */
  readonly open?: boolean;
  /** Worked out without what came before: pale and dashed, as the viewer draws it. */
  readonly provisional?: boolean;
  /** What the reader is looking at. */
  readonly lit?: boolean;
  /** The part of the figure it shows in, `[left, right]`: all of it where not given. */
  readonly within?: readonly [number, number];
}

/** Draws an item from `x0` to `x1` at `y` with the first of `labels` that fits it. */
export function box(s: Stage, c: Colours, x0: number, x1: number, y: number, labels: readonly string[], look: Look = {}): void {
  const { ctx } = s;
  const [from, to] = look.within ?? [0, s.width];
  const [a, b] = [Math.max(from - 6, x0), Math.min(to + 6, x1)];
  if (b - a < 1) return;
  ctx.save();
  ctx.beginPath();
  if (look.within) {
    ctx.rect(from, y, to - from, BOX);
    ctx.clip();
    ctx.beginPath();
  }
  if (look.open) ctx.roundRect(a, y + 0.75, b - a, BOX - 1.5, [3, 0, 0, 3]);
  else ctx.roundRect(a, y + 0.75, b - a, BOX - 1.5, 3);
  ctx.fillStyle = look.lit ? c.lume : c.raised;
  if (look.provisional) ctx.globalAlpha = 0.35;
  ctx.fill();
  ctx.globalAlpha = look.provisional ? 0.6 : 1;
  [ctx.strokeStyle, ctx.lineWidth] = [look.lit ? c.onLume : look.provisional ? c.ink2 : c.rule, 1.25];
  if (look.provisional || look.open) ctx.setLineDash([3, 2]);
  ctx.stroke();
  ctx.restore();
  const [left, right] = [Math.max(from, a) + 6, Math.min(to, b) - 6];
  const text = labels.find((l) => s.measure(l) <= right - left);
  if (text) s.text(text, left, y + BOX / 2, look.lit ? c.onLume : look.provisional ? c.ink2 : c.ink);
}

/** An item's label, then shorter ones for a narrower box. */
export function shorter(label: string): string[] {
  const value = label.match(/(0x)?[0-9A-F]{8}$/)?.[0];
  return [label, label.replace(": OK,", ","), label.replace(/ (?!0x)[\w./]+(?= = )/, ""), ...(value ? [value] : []), label.split(" ").slice(0, 2).join(" ")];
}

/** The first free lane for each of `items` in order, none overlapping in one lane. */
export function lanes(items: readonly { readonly start: number; readonly end: number | null }[], most: number): number[] {
  const free = new Array<number>(most).fill(-Infinity);
  return items.map(({ start, end }) => {
    const k = Math.max(0, free.findIndex((t) => t <= start));
    free[k] = end ?? Infinity;
    return k;
  });
}
