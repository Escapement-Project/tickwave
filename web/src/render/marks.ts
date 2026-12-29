// A plot's cursors: the rules across its rows, the wash from the one to the other, and the flags in
// its axis band, as a view's timeline and a persistence view draw them alike.

import type { Palette } from "../palette.ts";

/** The height of a plot's axis band, in CSS pixels. */
export const AXIS_HEIGHT = 24;

/** A plot that holds cursors A and B, in ticks; none placed where null. */
export interface Marked {
  readonly cursors: { readonly a: number | null; readonly b: number | null };
  xAt(tick: number): number;
  measure(text: string, font: string): number;
}

/** The part of a plot's layout the marks keep to, CSS px. */
export interface MarksLayout {
  readonly plotLeft: number;
  readonly plotRight: number;
  readonly axisTop: number;
}

/** A cursor's flag in the axis band: its name, its left edge and its width, CSS px. */
export interface Flag {
  readonly name: string;
  readonly x: number;
  readonly w: number;
}

/** Where `m`'s cursor flags go, their names in `font`: kept inside the plot's right edge, and none
 * for a cursor off the plot. Without a font each is as wide as its rule, for a plot whose view
 * stands flags of its own over it. */
export function flagsOf(m: Marked, l: MarksLayout, font: string | null): Flag[] {
  const out: Flag[] = [];
  for (const [name, tick] of [["A", m.cursors.a], ["B", m.cursors.b]] as const) {
    if (tick === null) continue;
    const x = Math.round(m.xAt(tick)) + 0.5;
    if (x < l.plotLeft || x > l.plotRight) continue;
    const w = font === null ? 0 : m.measure(name, font) + 8;
    out.push({ name, x: Math.min(x - 0.5, l.plotRight - w), w });
  }
  return out;
}

/** How near a rule or a flag a pointer takes hold of its cursor, and a finger of the flag, CSS px. */
const HOLD_PX = 4;
const FINGER_PX = 14;

/** The cursor a press at (x, y) takes hold of: the nearest whose rule or flag is within a few
 * pixels, B where both are as near. A finger takes a flag alone, as it pans over the rows. */
export function heldAt(m: Marked, l: MarksLayout, flags: readonly Flag[], x: number, y: number, finger: boolean): "a" | "b" | null {
  const banded = y >= l.axisTop && y < l.axisTop + AXIS_HEIGHT;
  if (x < l.plotLeft - FINGER_PX || (finger && !banded)) return null;
  const away = (f: Flag): number => {
    const which = f.name === "A" ? m.cursors.a : m.cursors.b;
    const rule = which === null ? Infinity : Math.abs(m.xAt(which) - x);
    return !banded ? rule : Math.min(rule, Math.max(0, f.x - x, x - f.x - f.w));
  };
  let held: "a" | "b" | null = null;
  let least = finger ? FINGER_PX : HOLD_PX;
  for (const f of flags) {
    const d = away(f);
    if (d > least) continue;
    least = d;
    held = f.name === "A" ? "a" : "b";
  }
  return held;
}

/** From A to B down `reach`, to go under the rows. */
export function washMarked(ctx: CanvasRenderingContext2D, p: Palette, m: Marked, l: MarksLayout, [top, foot]: readonly [number, number]): void {
  const { a, b } = m.cursors;
  if (a === null || b === null) return;
  const within = (tick: number) => Math.min(l.plotRight, Math.max(l.plotLeft, m.xAt(tick)));
  const [from, to] = [within(Math.min(a, b)), within(Math.max(a, b))];
  ctx.fillStyle = p.wash;
  ctx.fillRect(from, top, to - from, foot - top);
}

/** `m`'s rules in ink from `top` to `bottom`, and with `flags`, its cursors'
 * flags in `font` at the axis band's top: ink, their names in the page's colour. A plot without an
 * axis passes no flags, and its font is left as it was. */
export function drawMarks(ctx: CanvasRenderingContext2D, p: Palette, m: Marked, l: MarksLayout, top: number, bottom: number, flags: { flags: readonly Flag[]; font: string } | null): void {
  const vline = (tick: number, top: number) => {
    const x = Math.round(m.xAt(tick)) + 0.5;
    if (x < l.plotLeft || x > l.plotRight) return;
    ctx.beginPath();
    ctx.moveTo(x, top);
    ctx.lineTo(x, bottom);
    ctx.stroke();
  };
  ctx.strokeStyle = p.ink;
  ctx.lineWidth = 1;
  for (const tick of [m.cursors.a, m.cursors.b]) if (tick !== null) vline(tick, top);
  if (!flags) return;
  ctx.font = flags.font;
  ctx.textAlign = "left";
  for (const f of flags.flags) {
    ctx.fillStyle = p.ink;
    ctx.fillRect(f.x, l.axisTop + 2, f.w, 16);
    ctx.fillStyle = p.page;
    ctx.fillText(f.name, f.x + 4, l.axisTop + 14);
  }
}
