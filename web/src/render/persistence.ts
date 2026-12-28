// A persistence view's plot (ANNOTATIONS.md, "Persistence"): the table's rows in the plot's box, the
// fold's image over them as the decode worker shades it, the time axis from the anchor, the names
// column, and the cursors and the selection. As `tickwave render --persistence` lays it out, a
// digital row's name is its channel's, and the analog row's is an overlaid row's: the label, a key
// a trace, and the marks.

import type { PersistGrid } from "../decode/protocol.ts";
import type { Palette } from "../palette.ts";
import { anchorRule, foldRatio, type PersistenceRow } from "../persistence.ts";
import { formatMarks, widestMark } from "../readouts.ts";
import type { Ratio } from "../source.ts";
import { timeAxis } from "./axis.ts";
import { clear } from "./canvas.ts";
import { fitName } from "./fit.ts";
import { NAME_X } from "./listed.ts";
import { drawMarks, flagsOf, type Flag } from "./marks.ts";
import { swatchLength } from "./overlay.ts";
import { KEY_SWATCH } from "./plot.ts";
import type { Rounded } from "./scale.ts";

/** A trace as the plot draws its key and its scale: its channel's shown name, its colour and dash
 * (in line widths, null for solid), and an analog trace's unit and the values its row spans. */
export interface PersistTrace {
  readonly name: string;
  readonly colour: string;
  readonly dash: readonly number[] | null;
  readonly unit: string | null;
  readonly range: Rounded | null;
}

export interface PersistLayoutRow {
  readonly top: number;
  readonly height: number;
  /** Its traces, by their place in the table. */
  readonly traces: readonly number[];
  readonly digital: boolean;
}

export interface PersistLayout {
  readonly width: number;
  readonly height: number;
  readonly plotLeft: number;
  readonly plotRight: number;
  readonly rows: readonly PersistLayoutRow[];
  readonly axisTop: number;
}

/** What a fold's image is of: the window it folded, at the pixel ratio its grid took. */
export interface PersistImage {
  readonly bitmap: ImageBitmap;
  readonly window: { readonly start: number; readonly end: number };
  readonly ratio: number;
}

export type PersistHit = { readonly area: "row"; readonly row: number } | { readonly area: "axis" } | { readonly area: "none" };

/** As the timeline's plot lays its own out (plot.ts). */
const AXIS_PX = 11;
const AXIS_HEIGHT = 24;
const RIGHT_PAD = 10;
const KEY_GAP = 4;
const MARKS_GAP = 10;
/** Where a name starts, and what it leaves free before the plot. */
const NAME_AT = 6;
const NAME_ROOM = 4;
const SELECTION_BAR = 4;
const ROWS_TOP = 6;
/** Room above an analog row that isn't the first, for its top label. */
const ANALOG_ABOVE = 8;
/** A row's least height, and the height it takes where the plot is given none. */
const LEAST = { digital: 24, analog: 40 } as const;
const NATURAL = { digital: 28, analog: 72 } as const;
/** Inside a row, above its high rail or highest value and below its low rail or lowest. */
export const INSET = 4;

export class PersistencePlot {
  readonly canvas: HTMLCanvasElement;
  readonly #ctx: CanvasRenderingContext2D;
  palette: Palette | null = null;
  readonly labelPx: number;
  /** The least the names column takes, CSS px: that of a view's rows, whose names' place it then
   * takes too. */
  column = 0;
  /** The analog row's label: the table's own, else the row's traces' channel names joined. */
  label = "";
  traces: readonly PersistTrace[] = [];
  rows: readonly PersistenceRow[] = [];
  /** Whether the analog row's traces share one scale or each take their own. */
  scale: "shared" | "own" = "shared";
  timebase: Ratio = { num: 1, den: 1 };
  /** The table's window around each occurrence, in ticks from it. */
  around = { start: -1, end: 1 };
  /** The window shown, in ticks from the anchor, inside `around`. */
  view = { start: -1, end: 1 };
  layout: PersistLayout | null = null;
  image: PersistImage | null = null;
  cursors: { a: number | null; b: number | null } = { a: null, b: null };
  selection: { start: number; end: number } | null = null;
  onDraw: (() => void) | null = null;
  #dpr = 1;
  #frame = 0;
  readonly #measured = new Map<string, number>();

  constructor(canvas: HTMLCanvasElement, labelPx: number) {
    this.canvas = canvas;
    this.#ctx = canvas.getContext("2d")!;
    this.labelPx = labelPx;
  }

  get dpr(): number {
    return this.#dpr;
  }

  #font(px: number, weight = 400): string {
    return `${weight} ${px}px ${this.palette?.fontText ?? "sans-serif"}`;
  }

  measure(text: string, font: string): number {
    const key = `${font}\n${text}`;
    let w = this.#measured.get(key);
    if (w === undefined) {
      if (this.#measured.size > 4096) this.#measured.clear();
      this.#ctx.font = font;
      w = this.#ctx.measureText(text).width;
      this.#measured.set(key, w);
    }
    return w;
  }

  /** Forgets what it measured: the fonts or the face changed. */
  forgetMeasures(): void {
    this.#measured.clear();
  }

  #swatch(k: number): number {
    return swatchLength(this.traces[k].dash, this.palette?.lineWeight ?? 1.5, KEY_SWATCH);
  }

  /** An analog row's marks, of the values it spans: under a shared scale its first trace's two,
   * else each trace's. */
  #marks(r: { readonly traces: readonly number[]; readonly digital: boolean }, shared: boolean): { k: number; labels: [string, string] }[] {
    if (r.digital) return [];
    const ks = shared ? r.traces.slice(0, 1) : r.traces;
    return ks.flatMap((k) => {
      const t = this.traces[k];
      return t.range && t.unit !== null ? [{ k, labels: formatMarks(t.range.hi, t.range.lo, t.range.place, t.unit) }] : [];
    });
  }

  /** The room an analog row's marks keep at the right of the names column, whatever its scale
   * shows: the widest label each trace's unit can take (`widestMark`), under a shared scale its
   * first trace's, and under scales of their own the swatch before it. So a zoom or a move of the
   * scale leaves the plot where it is, and the marks off the label and key, as the timeline's. */
  #marksRoom(r: { readonly traces: readonly number[]; readonly digital: boolean }, shared: boolean): number {
    if (r.digital) return 0;
    const axisFont = this.#font(AXIS_PX);
    const ks = (shared ? r.traces.slice(0, 1) : r.traces).filter((k) => this.traces[k].unit !== null);
    if (ks.length === 0) return 0;
    const widest = Math.max(...ks.map((k) => this.measure(widestMark(this.traces[k].unit!), axisFont)));
    return widest + (shared ? 0 : KEY_GAP + Math.max(...ks.map((k) => this.#swatch(k))));
  }

  /** The lines of a row's names column: a digital row's name, or the analog row's label over a key
   * a trace. */
  #lines(r: { readonly traces: readonly number[]; readonly digital: boolean }): number {
    return r.digital ? 1 : r.traces.length + 1;
  }

  /** Lays the plot out at `width` CSS pixels and `height`, the timeline's, split evenly among the
   * rows, each at least its kind's least: taller only where the rows need it. */
  resize(width: number, height: number | null): PersistLayout {
    const shared = this.scale === "shared";
    const nameFont = this.#font(this.labelPx, 500);
    const keyFont = this.#font(this.labelPx);
    const laid = this.rows.map((r) => ("digital" in r ? { traces: [r.digital], digital: true } : { traces: [...r.analog], digital: false }));
    let left = 0;
    let right = 0;
    for (const r of laid) {
      if (r.digital) left = Math.max(left, this.measure(this.traces[r.traces[0]].name, nameFont));
      else left = Math.max(left, this.measure(this.label, nameFont));
      for (const k of r.digital ? [] : r.traces) left = Math.max(left, this.#swatch(k) + KEY_GAP + this.measure(this.traces[k].name, keyFont));
      right = Math.max(right, this.#marksRoom(r, shared));
    }
    const gutter = left + (right > 0 ? MARKS_GAP + right : 0);
    const plotLeft = Math.max(this.column, this.#nameX - NAME_AT + Math.ceil(Math.min(Math.max(gutter + 14, 40), Math.max(40, width * 0.3))));
    const lineH = this.labelPx + 3;
    const least = laid.map((r) => {
      const own = r.digital ? LEAST.digital : LEAST.analog;
      const marks = r.digital ? 0 : (shared ? 2 : 2 * r.traces.length) * (AXIS_PX + 2) + 12;
      return Math.ceil(Math.max(own, this.#lines(r) * lineH + 6, marks));
    });
    const above: number[] = laid.map((r, i) => (i > 0 && !r.digital ? ANALOG_ABOVE : 0));
    const fixed = ROWS_TOP + above.reduce((a, b) => a + b, 0) + AXIS_HEIGHT + 2;
    const per = height !== null && laid.length > 0 ? (height - fixed) / laid.length : null;
    let top = ROWS_TOP;
    const rows = laid.map((r, i) => {
      top += above[i];
      const h = Math.max(least[i], per ?? (r.digital ? NATURAL.digital : NATURAL.analog));
      const row = { top, height: h, traces: r.traces, digital: r.digital };
      top += h;
      return row;
    });
    const axisTop = top + 2;
    this.layout = {
      width,
      // Rows that share a given height add up to a hair over it at times.
      height: Math.max(Math.ceil(axisTop + AXIS_HEIGHT - 1e-6), height ?? 0),
      plotLeft,
      plotRight: Math.max(plotLeft + 1, width - RIGHT_PAD),
      rows,
      axisTop,
    };
    this.#dpr = Math.max(1, globalThis.devicePixelRatio || 1);
    const w = Math.round(width * this.#dpr);
    const h = Math.round(this.layout.height * this.#dpr);
    this.canvas.style.width = `${width}px`;
    this.canvas.style.height = `${this.layout.height}px`;
    if (w !== this.canvas.width || h !== this.canvas.height) [this.canvas.width, this.canvas.height] = [w, h];
    this.drawNow();
    return this.layout;
  }

  /** The pixel ratio the last grid took (`grid`). */
  get ratio(): number {
    return this.#ratio;
  }

  #ratio = 1;

  /** The grid the decode worker folds the view into: the window in whole ticks, a column a pixel
   * across the plot, and each row inside its inset, in pixels from the canvas's top, an analog
   * row's traces each over its range. Its pixels are the device's, or where so many pass the most a
   * fold counts, the largest under it (`foldRatio`). */
  grid(): PersistGrid {
    const counted = (g: PersistGrid) => {
      const image = Math.max(0, ...g.rows.map((r) => r.top + r.height));
      const traces = g.rows.reduce((sum, r) => sum + r.height * Math.max(1, r.values?.length ?? 0), 0);
      return g.columns * Math.max(image, traces);
    };
    this.#ratio = foldRatio(this.#dpr, (r) => counted(this.#gridAt(r)));
    return this.#gridAt(this.#ratio);
  }

  #gridAt(d: number): PersistGrid {
    const l = this.layout!;
    const start = Math.round(this.view.start);
    const end = Math.max(start + 1, Math.round(this.view.end));
    return {
      window: [start, end],
      columns: Math.max(1, Math.round((l.plotRight - l.plotLeft) * d)),
      rows: l.rows.map((r) => {
        const top = Math.round((r.top + INSET) * d);
        const bottom = Math.round((r.top + r.height - INSET) * d);
        const values = r.digital ? [] : r.traces.map((k) => (this.traces[k].range ? ([this.traces[k].range!.lo, this.traces[k].range!.hi] as const) : null));
        return { top, height: Math.max(1, bottom - top), values };
      }),
    };
  }

  get perPx(): number {
    const l = this.layout;
    return l ? (this.view.end - this.view.start) / (l.plotRight - l.plotLeft) : 1;
  }

  xAt(t: number): number {
    const l = this.layout!;
    return l.plotLeft + ((t - this.view.start) / (this.view.end - this.view.start)) * (l.plotRight - l.plotLeft);
  }

  tickAt(x: number): number {
    const l = this.layout!;
    return this.view.start + ((x - l.plotLeft) / (l.plotRight - l.plotLeft)) * (this.view.end - this.view.start);
  }

  /** The pixel of the image's grid under (`x`, `y`) in CSS pixels, where the image shows the view's
   * own window; null elsewhere. */
  gridPixel(x: number, y: number): { x: number; y: number } | null {
    const l = this.layout;
    const img = this.image;
    if (!l || !img || x < l.plotLeft || x >= l.plotRight || y < 0 || y >= l.axisTop) return null;
    if (img.window.start !== Math.round(this.view.start) || img.window.end !== Math.max(img.window.start + 1, Math.round(this.view.end))) return null;
    return { x: Math.floor((x - l.plotLeft) * img.ratio), y: Math.floor(y * img.ratio) };
  }

  hit(x: number, y: number): PersistHit {
    const l = this.layout;
    if (!l || x < 0 || x > l.width) return { area: "none" };
    if (y >= l.axisTop && y <= l.axisTop + AXIS_HEIGHT) return { area: "axis" };
    const row = l.rows.findIndex((r) => y >= r.top && y < r.top + r.height);
    return row >= 0 ? { area: "row", row } : { area: "none" };
  }

  invalidate(): void {
    if (this.#frame) return;
    this.#frame = requestAnimationFrame(() => {
      this.#frame = 0;
      this.drawNow();
    });
  }

  drawNow(): void {
    const l = this.layout;
    const p = this.palette;
    if (!l || !p) return;
    const ctx = this.#ctx;
    const d = this.#dpr;
    clear(ctx);
    ctx.setTransform(d, 0, 0, d, 0, 0);
    this.#drawImage(l);
    this.#drawRules(l, p);
    this.#drawNames(l, p);
    this.#drawAxis(l, p);
    this.#drawMarks(l, p);
    this.onDraw?.();
  }

  /** The last image, at the window it folded: moved and scaled to the view until the next one. */
  #drawImage(l: PersistLayout): void {
    const img = this.image;
    if (!img) return;
    const ctx = this.#ctx;
    const [x0, x1] = [this.xAt(img.window.start), this.xAt(img.window.end)];
    ctx.save();
    ctx.beginPath();
    ctx.rect(l.plotLeft, 0, l.plotRight - l.plotLeft, l.axisTop);
    ctx.clip();
    // Device pixel for device pixel where it is the view's own: no smoothing blurs the counts.
    ctx.imageSmoothingEnabled = Math.abs((x1 - x0) * this.#dpr - img.bitmap.width) > 0.5 || img.ratio !== this.#dpr;
    ctx.drawImage(img.bitmap, x0, 0, x1 - x0, img.bitmap.height / img.ratio);
    ctx.restore();
  }

  /** The anchor's time, a rule across the rows, and an analog row's top and bottom values'. */
  #drawRules(l: PersistLayout, p: Palette): void {
    const ctx = this.#ctx;
    ctx.lineWidth = 1;
    ctx.strokeStyle = p.hair;
    ctx.beginPath();
    for (const r of l.rows) {
      if (r.digital) continue;
      for (const y of [Math.round(r.top + INSET) + 0.5, Math.round(r.top + r.height - INSET) - 0.5]) {
        ctx.moveTo(l.plotLeft, y);
        ctx.lineTo(l.plotRight, y);
      }
    }
    ctx.stroke();
    const x = anchorRule(this.view.start, this.view.end, l.plotLeft, l.plotRight);
    if (x === null || l.rows.length === 0) return;
    ctx.strokeStyle = p.rule;
    ctx.beginPath();
    ctx.moveTo(x, l.rows[0].top);
    ctx.lineTo(x, l.axisTop);
    ctx.stroke();
  }

  #drawSwatch(k: number, x: number, y: number, p: Palette): void {
    const ctx = this.#ctx;
    const t = this.traces[k];
    ctx.save();
    ctx.strokeStyle = t.colour;
    ctx.lineWidth = p.lineWeight;
    ctx.setLineDash(t.dash ? t.dash.map((w) => w * p.lineWeight) : []);
    ctx.beginPath();
    ctx.moveTo(x, y);
    ctx.lineTo(x + this.#swatch(k), y);
    ctx.stroke();
    ctx.restore();
  }

  /** Where a row's name starts. */
  get #nameX(): number {
    return this.column > 0 ? NAME_X : NAME_AT;
  }

  /** The names column, each row's in its middle: a digital row's name; the analog row's label over
   * a key a trace, and its marks at the column's right. */
  #drawNames(l: PersistLayout, p: Palette): void {
    const ctx = this.#ctx;
    const nameFont = this.#font(this.labelPx, 500);
    const keyFont = this.#font(this.labelPx);
    const axisFont = this.#font(AXIS_PX);
    const lineH = this.labelPx + 3;
    const shared = this.scale === "shared";
    const left = this.#nameX;
    for (const r of l.rows) {
      const marks = this.#marks(r, shared);
      ctx.font = axisFont;
      ctx.textAlign = "right";
      ctx.fillStyle = p.ink2;
      if (marks.length > 0) {
        const widest = Math.max(...marks.flatMap((m) => m.labels.map((t) => this.measure(t, axisFont))));
        marks.forEach(({ k, labels }, line) => {
          const top = r.top + INSET + AXIS_PX - 1 + line * (AXIS_PX + 2);
          const bottom = r.top + r.height - INSET - 2 - line * (AXIS_PX + 2);
          ctx.fillText(labels[0], l.plotLeft - 6, top);
          ctx.fillText(labels[1], l.plotLeft - 6, bottom);
          if (shared) return;
          const x = l.plotLeft - 6 - widest - KEY_GAP - this.#swatch(k);
          this.#drawSwatch(k, x, top - 4, p);
          this.#drawSwatch(k, x, bottom - 4, p);
        });
      }
      // The names take the room the marks leave them, as the column was laid out.
      const marksWidth = this.#marksRoom(r, shared);
      const room = l.plotLeft - left - NAME_ROOM - (marksWidth > 0 ? marksWidth + MARKS_GAP : 0);
      const y0 = r.top + (r.height - this.#lines(r) * lineH) / 2;
      ctx.textAlign = "left";
      ctx.font = nameFont;
      ctx.fillStyle = p.ink2;
      const named = fitName(r.digital ? this.traces[r.traces[0]].name : this.label, room, (t) => this.measure(t, nameFont));
      if (named) ctx.fillText(named, left, y0 + lineH - 3, room);
      if (r.digital) continue;
      let line = 2;
      ctx.font = keyFont;
      for (const k of r.traces) {
        const base = y0 + line * lineH - 3;
        this.#drawSwatch(k, left, base - 4, p);
        const x = left + this.#swatch(k) + KEY_GAP;
        const name = fitName(this.traces[k].name, room - (x - left), (t) => this.measure(t, keyFont));
        if (name) ctx.fillText(name, x, base, room - (x - left));
        line++;
      }
    }
  }

  #drawAxis(l: PersistLayout, p: Palette): void {
    const ctx = this.#ctx;
    const font = this.#font(AXIS_PX);
    const axis = timeAxis(this.view.start, this.view.end, l.plotRight - l.plotLeft, this.timebase, (s) => this.measure(s, font));
    ctx.strokeStyle = p.hair;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(l.plotLeft, l.axisTop + 0.5);
    ctx.lineTo(l.plotRight, l.axisTop + 0.5);
    ctx.stroke();
    const sel = this.selection;
    if (sel) {
      const sx0 = Math.max(l.plotLeft, this.xAt(Math.min(sel.start, sel.end)));
      const sx1 = Math.min(l.plotRight, this.xAt(Math.max(sel.start, sel.end)));
      if (sx1 > sx0) {
        ctx.fillStyle = p.ink;
        ctx.fillRect(sx0, l.axisTop, Math.max(1, sx1 - sx0), SELECTION_BAR);
      }
    }
    const flags = this.#flags(l);
    const ticks = axis.ticks.filter((t) => {
      const x = l.plotLeft + t.x;
      return !flags.some((f) => x + t.width / 2 + 4 > f.x && x - t.width / 2 - 4 < f.x + f.w);
    });
    ctx.font = font;
    ctx.textAlign = "left";
    ctx.beginPath();
    for (const t of ticks) {
      const x = Math.round(l.plotLeft + t.x) + 0.5;
      ctx.moveTo(x, l.axisTop);
      ctx.lineTo(x, l.axisTop + 4);
    }
    ctx.strokeStyle = p.ink2;
    ctx.stroke();
    ctx.fillStyle = p.ink2;
    for (const t of ticks) ctx.fillText(t.label, l.plotLeft + t.x - t.width / 2, l.axisTop + 16);
  }

  /** Where the cursor flags go, in the axis band. */
  #flags(l: PersistLayout): Flag[] {
    return flagsOf(this, l, this.#font(AXIS_PX, 600));
  }

  #drawMarks(l: PersistLayout, p: Palette): void {
    drawMarks(this.#ctx, p, this, l, l.rows[0]?.top ?? 0, l.axisTop, { flags: this.#flags(l), font: this.#font(AXIS_PX, 600) });
  }
}
