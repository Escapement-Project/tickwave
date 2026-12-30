// A persistence view's plot (ANNOTATIONS.md, "Persistence"): the table's rows in the plot's box, the
// fold's image over them as the decode worker shades it, the time axis from the anchor, the names
// column, and the cursors. In a view the axis is over the rows, as the timeline's is, with a line
// under it for what the view is. In an inset it is under them, as `tickwave render --persistence`
// lays a table out.

import type { PersistGrid } from "../decode/protocol.ts";
import { onPaper } from "../face.ts";
import type { Palette } from "../palette.ts";
import { anchorRule, foldRatio, type PersistenceRow } from "../persistence.ts";
import { formatMarks, formatMarksLine, widestMark } from "../readouts.ts";
import type { Ratio } from "../source.ts";
import { timeAxis } from "./axis.ts";
import { clear, onColours } from "./canvas.ts";
import { elide, elideName, fitName } from "./fit.ts";
import { NAME_PX, NAME_X } from "./listed.ts";
import { AXIS_HEIGHT, drawMarks, flagsOf, washMarked } from "./marks.ts";
import { swatchLength } from "./overlay.ts";
import { KEY_SWATCH } from "./plot.ts";
import type { Rounded } from "./scale.ts";

/** A trace as the plot draws its key and its scale: its channel's shown name, its colour and dash
 * (in line widths, null for solid), and an analog trace's unit and the values its row spans. */
export interface PersistTrace {
  readonly channel: string;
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
  /** What the cursors and the anchor's rule run from and to. */
  readonly reach: readonly [top: number, foot: number];
  /** The middle of what takes the row of each trace away, by its place in the table. */
  readonly crosses: readonly { readonly x: number; readonly y: number }[];
}

/** Where trace `trace` stood as it was folded, inside its row, and which rows of pixels of the fold's
 * image it is. */
export interface PersistPlace {
  readonly trace: number;
  readonly key: string;
  readonly top: number;
  readonly height: number;
  readonly from: number;
  readonly high: number;
}

/** A fold's image, each trace by itself, one under the other, and what it is of: what the view was
 * taken at, the window it folded, and its traces, at the pixel ratio its grid took. */
export interface PersistImage {
  readonly bitmap: ImageBitmap;
  readonly at: string;
  readonly window: { readonly start: number; readonly end: number };
  readonly traces: readonly PersistPlace[];
  readonly ratio: number;
}

export type PersistHit = { readonly area: "row"; readonly row: number } | { readonly area: "axis" } | { readonly area: "none" };

/** As the timeline's plot lays its own out (plot.ts). */
const AXIS_PX = 11;
const RIGHT_PAD = 10;
const KEY_GAP = 4;
const MARKS_GAP = 10;
/** Where a name starts, and what it leaves free before the plot. */
const NAME_AT = 6;
const NAME_ROOM = 4;
const ROWS_TOP = 6;
/** Room above an analog row that isn't the first, for its top label. */
const ANALOG_ABOVE = 8;
/** A row's least height, and the height it takes where the plot is given none. */
const LEAST = { digital: 24, analog: 40 } as const;
const NATURAL = { digital: 28, analog: 72 } as const;
/** Inside a row, above its high rail or highest value and below its low rail or lowest. */
export const INSET = 4;
/** With the axis over the rows: the room over and under a row, this share of what it has between
 * these, and the most it is high. */
const APART = 0.14;
const APART_IN = [4, 20] as const;
const APART_PAPER = 12;
const TALLEST = 520;
/** What takes a row away: its side, and how far it is from the names column's edge or, over the
 * row, from the name. */
export const CROSS = 24;
const CROSS_GAP = 8;
/** How high the line of names over a row is, and what is free between two of them. */
const OVER_LINE = 26;
const OVER_GAP = 8;
/** How high each of several lines of names is where a finger takes their rows away. */
const PRESSED = 40;
/** What a line of `none` is high, and leaves free at its ends. */
const NONE_LINE = 18;
const NONE_PAD = 16;
/** What a picture says over the plot, as the line there has it on screen (folds.ts): what a line is
 * high, what is free at its ends, over the first and under the last, and between two items. */
const SAID = { line: 20, from: 8, to: 13, pad: 4, gap: 24 } as const;
/** In an item: before its first count, and beside the shades. */
const SAID_ONE = 14;
const SAID_SHADES = 6;

/** What a picture and a sheet of paper say over the plot: what it is of; its key, an item an anchor, its
 * words and then the shades between their two counts; and why there is no picture, where there is none. */
export interface PersistSaid {
  readonly of: string;
  readonly key: readonly (readonly (string | HTMLCanvasElement)[])[];
  readonly none: string;
}

/** Whether the traces of `img` are those of `now`, each where it lies now. */
const inPlace = (img: PersistImage, now: readonly PersistPlace[]) =>
  now.length === img.traces.length && now.every((t, i) => t.key === img.traces[i].key && Math.abs(t.top - img.traces[i].top) < 0.01 && Math.abs(t.height - img.traces[i].height) < 0.01);

/** `traces`, which share a row, over each other; with `colours`, each in its own of them: its shades are
 * how opaque it is, which stays. */
function overlaid(image: ImageBitmap, traces: readonly PersistPlace[], colours: readonly string[] | null): HTMLCanvasElement {
  const [{ width }, { high }] = [image, traces[0]];
  const pixels = () => Object.assign(document.createElement("canvas"), { width, height: high }).getContext("2d")!;
  const row = pixels();
  traces.forEach((t, i) => {
    if (!colours) return row.drawImage(image, 0, t.from, width, high, 0, 0, width, high);
    const one = pixels();
    one.drawImage(image, 0, t.from, width, high, 0, 0, width, high);
    one.globalCompositeOperation = "source-in";
    one.fillStyle = colours[i];
    one.fillRect(0, 0, width, high);
    row.drawImage(one.canvas, 0, 0);
  });
  return row.canvas;
}

export class PersistencePlot {
  readonly canvas: HTMLCanvasElement;
  readonly #ctx: CanvasRenderingContext2D;
  palette: Palette | null = null;
  readonly labelPx: number;
  /** The least there is beside the plot, CSS px: a view's own names column, or what it leaves where
   * its names stand over the rows. */
  column = 0;
  /** How high the line under the axis is; null puts the axis under the rows, without one. */
  head: number | null = null;
  /** Whether the names stand over their rows, for want of a column. */
  over = false;
  /** Whether a row can be taken away. */
  crossed = false;
  /** Whether a finger does it. */
  pressed = false;
  /** The analog row's label where the axis is under the rows: the table's own, else the row's
   * traces' channel names joined. */
  label = "";
  /** What the view is taken at: an image of anything else keeps the window it was folded over. */
  at = "";
  /** The view's window is still to come. */
  waits = false;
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
  onDraw: (() => void) | null = null;
  /** For paper and a picture, why there is no picture, in the middle of where it would be. */
  none = "";
  /** Whether this is a sheet's, made before the page is on paper. */
  #sheet = false;
  /** The row that several traces share, laid over each other from where `from` says they are in `image`. */
  #shared: { readonly image: ImageBitmap; readonly from: string; readonly row: HTMLCanvasElement } | null = null;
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
    this.layout = this.#laidOut(width, height);
    this.#dpr = Math.max(1, globalThis.devicePixelRatio || 1);
    const w = Math.round(width * this.#dpr);
    const h = Math.round(this.layout.height * this.#dpr);
    this.canvas.style.width = `${width}px`;
    this.canvas.style.height = `${this.layout.height}px`;
    if (w !== this.canvas.width || h !== this.canvas.height) [this.canvas.width, this.canvas.height] = [w, h];
    this.drawNow();
    return this.layout;
  }

  #laidOut(width: number, height: number | null, tall: readonly number[] | null = null): PersistLayout {
    const laid = this.rows.map((r) => ("digital" in r ? { traces: [r.digital], digital: true } : { traces: [...r.analog], digital: false }));
    return this.head === null ? this.#overAxis(laid, width, height) : this.#underAxis(laid, this.head, width, height, tall);
  }

  /** The plot for a sheet of paper, `width` CSS pixels wide: its rows and its axis, as `on` has them, on
   * its page's colour. The picture is the one there is, as a page about to be printed can't wait for
   * another: drawn smaller pixel by pixel, so each shade stays what the key says it is. */
  sheet(width: number, on: Pick<PersistencePlot, "traces" | "column" | "over" | "none"> & { readonly palette: Palette }): HTMLCanvasElement | null {
    const own = this.layout;
    if (!own) return null;
    const sheet = new PersistencePlot(document.createElement("canvas"), this.labelPx);
    Object.assign(sheet, this, { canvas: sheet.canvas, onDraw: null, head: 0, crossed: false, pressed: false }, on);
    const { plotLeft, plotRight } = sheet.#laidOut(width, null);
    const ratio = Math.max(1, ((own.plotRight - own.plotLeft) * this.#ratio) / (plotRight - plotLeft));
    const l = (sheet.layout = sheet.#laidOut(width, null, own.rows.map((r) => this.#pixelsOf(r, this.#ratio).height / ratio + 2 * INSET)));
    [sheet.#ratio, sheet.#dpr, sheet.#sheet] = [ratio, ratio, true];
    Object.assign(sheet.canvas, { width: Math.round(width * sheet.#dpr), height: Math.round(l.height * sheet.#dpr) });
    sheet.drawNow();
    return onColours(sheet.canvas, [on.palette.page]);
  }

  /** The plot as it stands over `colours` (`onColours`), with what is `said` of it in the line under the
   * axis, whose foot goes on down as far as that takes. */
  picture(colours: readonly string[], said: PersistSaid): HTMLCanvasElement {
    const [l, p, d] = [this.layout, this.palette, this.#dpr];
    if (!l || !p) return onColours(this.canvas, colours);
    const [bold, font] = [this.#font(NAME_PX, 600), this.#font(NAME_PX)];
    const [left, right] = [l.plotLeft + SAID.from, l.plotRight - SAID.to];
    const room = right - left;
    const before = (i: number) => (i === 0 ? 0 : i === 1 ? SAID_ONE : SAID_SHADES);
    const wide = (part: string | HTMLCanvasElement) => (typeof part === "string" ? this.measure(part, font) : parseFloat(part.style.width));
    const takes = (item: PersistSaid["key"][number]) => item.reduce((sum, part, i) => sum + before(i) + wide(part), 0);
    const items = said.key.flatMap((item) => (takes(item) <= room ? [item] : [...this.#wrapped(String(item[0]), font, room).map((words) => [words]), item.slice(1)]));
    const names = this.#wrapped(said.of, bold, room);
    const lines: (typeof items)[] = names.map(() => []);
    let free = room - this.measure(names.at(-1)!, bold) - SAID.gap;
    for (const item of items) {
      if (item.length === 0) continue;
      if (takes(item) > free) {
        lines.push([]);
        free = room;
      }
      lines.at(-1)!.push(item);
      free -= takes(item) + SAID.gap;
    }

    this.none = said.none;
    this.drawNow();
    const { canvas } = this;
    const [head, high] = [this.head ?? 0, lines.length * SAID.line + 2 * SAID.pad];
    const [from, more] = [Math.round((AXIS_HEIGHT + head) * d) - 1, Math.round(Math.max(0, high - head) * d)];
    const picture = Object.assign(document.createElement("canvas"), { width: canvas.width, height: canvas.height + more });
    const ctx = picture.getContext("2d")!;
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(canvas, 0, 0, canvas.width, from, 0, 0, canvas.width, from);
    // The line's last row of pixels again and again: the rules down it go on.
    if (more > 0) ctx.drawImage(canvas, 0, from, canvas.width, 1, 0, from, canvas.width, more);
    ctx.drawImage(canvas, 0, from, canvas.width, canvas.height - from, 0, from + more, canvas.width, canvas.height - from);
    this.none = "";
    this.drawNow();

    ctx.setTransform(d, 0, 0, d, 0, 0);
    ctx.fillStyle = p.ink;
    const put = (part: string | HTMLCanvasElement, x: number, y: number, font: string) => {
      if (typeof part !== "string") return ctx.drawImage(part, x, y - part.height / d / 2, wide(part), part.height / d);
      ctx.font = font;
      // Off the rules behind it.
      ctx.clearRect(x - 2, y - SAID.line / 2, this.measure(part, font) + 4, SAID.line);
      ctx.fillText(part, x, y + 4.5);
    };
    lines.forEach((items, n) => {
      const y = AXIS_HEIGHT + Math.max(head, high) / 2 + (n - (lines.length - 1) / 2) * SAID.line;
      if (names[n]) put(names[n], left, y, bold);
      let x = right - items.reduce((sum, item, i) => sum + takes(item) + (i > 0 ? SAID.gap : 0), 0);
      for (const item of items) {
        item.forEach((part, i) => {
          x += before(i);
          put(part, x, y, font);
          x += wide(part);
        });
        x += SAID.gap;
      }
    });
    return onColours(picture, colours);
  }

  /** `text` on as many lines of `room` as it takes, a word longer than that cut. */
  #wrapped(text: string, font: string, room: number): string[] {
    const measure = (t: string) => this.measure(t, font);
    const lines = [""];
    for (const word of text.split(" ")) {
      const longer = `${lines.at(-1)} ${word}`.trim();
      if (measure(longer) <= room) lines[lines.length - 1] = longer;
      else lines.push(elide(word, room, measure, 1) ?? word);
    }
    return lines[0] === "" && lines.length > 1 ? lines.slice(1) : lines;
  }

  /** The rows under the axis and the line under that, which stand still as rows come and go; for paper,
   * each `tall`, where its names and marks have the room at that. */
  #underAxis(laid: readonly Pick<PersistLayoutRow, "traces" | "digital">[], head: number, width: number, height: number | null, tall: readonly number[] | null): PersistLayout {
    const shared = this.scale === "shared";
    const marks = Math.max(0, ...laid.map((r) => this.#marksRoom(r, shared)));
    const plotLeft = this.over ? this.column : Math.min(Math.max(this.column, marks > 0 ? marks + MARKS_GAP + NAME_AT : 0), width - RIGHT_PAD - 1);
    const least = laid.map((r, i) => {
      const marked = r.digital || this.over ? 0 : (shared ? 2 : 2 * r.traces.length) * (AXIS_PX + 2);
      // Between the marks of the row's top and those of its foot.
      const named = this.over || r.digital ? 0 : r.traces.length * this.#lineH;
      return Math.max(r.digital ? LEAST.digital : LEAST.analog, marked + named + 2 * INSET, tall?.[i] ?? 0);
    });
    const first = AXIS_HEIGHT + head;
    const lines = laid.map((r) => {
      if (!this.over) return 0;
      const t = this.#titles(r, width);
      return t.lines * t.high;
    });
    const needs = laid.map((_, i) => least[i] + lines[i] + 2 * (tall ? APART_PAPER : APART_IN[0]));
    const per = height === null ? 0 : (height - 1 - first) / Math.max(1, laid.length);
    let top = first;
    const rows = laid.map((r, i) => {
      const room = Math.max(per, needs[i]);
      const gap = tall ? APART_PAPER : Math.min(Math.max(APART_IN[0], Math.min(APART_IN[1], room * APART)), (room - lines[i] - least[i]) / 2);
      const row = { top: top + lines[i] + gap, height: Math.min(TALLEST, room - lines[i] - 2 * gap), traces: r.traces, digital: r.digital };
      top += room;
      return row;
    });
    const foot = Math.max(top, height === null ? 0 : height - 1);
    const at = { plotLeft, plotRight: Math.max(plotLeft + 1, width - RIGHT_PAD), width };
    return { ...at, height: Math.ceil(foot + 1 - 1e-6), rows, axisTop: 0, reach: [0, foot], crosses: this.#crosses(rows, at) };
  }

  get #lineH(): number {
    return !this.crossed ? NAME_PX + 5 : this.pressed ? PRESSED : CROSS + 2;
  }

  /** The most each trace's figures have taken in the line over its row, by its channel: a zoom of the
   * scale doesn't move the names beside them. */
  readonly #figured = new Map<string, number>();

  /** Trace `k`'s scale as the line over its row says it. */
  #figuresOf(k: number): string {
    const { range, unit } = this.traces[k];
    return range && unit !== null ? formatMarksLine(range.hi, range.lo, range.place, unit) : "";
  }

  /** The lines over row `r`: its traces' names side by side as far as they fit, and at the end of the
   * first the figures of the scale they share; with a scale each, a line each. */
  #titles(r: Pick<PersistLayoutRow, "traces">, width: number): { readonly at: readonly { readonly x: number; readonly line: number; readonly room: number }[]; readonly lines: number; readonly high: number } {
    const each = this.scale !== "shared";
    const right = width - RIGHT_PAD;
    const cross = this.crossed ? CROSS + CROSS_GAP : 0;
    const figures = (k: number) => {
      const { channel } = this.traces[k];
      const most = Math.max(this.#figured.get(channel) ?? 0, Math.ceil(this.measure(this.#figuresOf(k), this.#font(AXIS_PX))));
      this.#figured.set(channel, most);
      return most > 0 ? most + MARKS_GAP : 0;
    };
    const first = each ? 0 : figures(r.traces[0]);
    let [from, line] = [this.column, 0];
    const at = r.traces.map((k, n) => {
      const lead = r.traces.length > 1 ? this.#swatch(k) + KEY_GAP : 0;
      const wide = lead + this.measure(this.traces[k].name, this.#font(NAME_PX, 600)) + cross;
      const end = () => right - (each ? figures(k) : line === 0 ? first : 0);
      if (n > 0 && (each || from + wide > end())) [from, line] = [this.column, line + 1];
      const x = from + lead;
      from += wide + OVER_GAP;
      return { x, line, room: Math.max(0, end() - cross - x) };
    });
    return { at, lines: line + 1, high: line > 0 && this.crossed && this.pressed ? PRESSED : OVER_LINE };
  }

  /** The middle of trace `k`'s line in row `r`'s names, the `n`th of them. */
  #lineY(r: PersistLayoutRow, n: number, width: number): number {
    if (this.over) {
      const { at, lines, high } = this.#titles(r, width);
      return r.top - (lines - at[n].line - 0.5) * high;
    }
    return r.top + r.height / 2 + (n - (r.traces.length - 1) / 2) * this.#lineH;
  }

  #crosses(rows: readonly PersistLayoutRow[], l: Pick<PersistLayout, "plotLeft" | "width">): { x: number; y: number }[] {
    const font = this.#font(NAME_PX, 600);
    const out: { x: number; y: number }[] = [];
    for (const r of rows) {
      r.traces.forEach((k, n) => {
        const { x, room } = this.#nameIn(r, n, l);
        const right = this.over ? x + Math.min(room, this.measure(this.traces[k].name, font)) + CROSS_GAP + CROSS : l.plotLeft - CROSS_GAP;
        out[k] = { x: right - CROSS / 2, y: this.#lineY(r, n, l.width) };
      });
    }
    return out;
  }

  /** Where the name of the `n`th trace of row `r` starts, and the room it has. */
  #nameIn(r: Pick<PersistLayoutRow, "traces" | "digital">, n: number, l: Pick<PersistLayout, "plotLeft" | "width">): { x: number; room: number } {
    if (this.over) return this.#titles(r, l.width).at[n];
    const cross = this.crossed ? CROSS + CROSS_GAP : 0;
    const x = NAME_X + (r.traces.length > 1 ? this.#swatch(r.traces[n]) + KEY_GAP : 0);
    return { x, room: Math.max(0, l.plotLeft - CROSS_GAP - cross - x) };
  }

  /** The rows over the axis, beside a names column as wide as they need. */
  #overAxis(laid: readonly Pick<PersistLayoutRow, "traces" | "digital">[], width: number, height: number | null): PersistLayout {
    const shared = this.scale === "shared";
    const nameFont = this.#font(this.labelPx, 500);
    const keyFont = this.#font(this.labelPx);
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
    return {
      width,
      // Rows that share a given height add up to a hair over it at times.
      height: Math.max(Math.ceil(axisTop + AXIS_HEIGHT - 1e-6), height ?? 0),
      plotLeft,
      plotRight: Math.max(plotLeft + 1, width - RIGHT_PAD),
      rows,
      axisTop,
      reach: [ROWS_TOP, axisTop],
      crosses: [],
    };
  }

  /** The pixel ratio the last grid took (`grid`). */
  get ratio(): number {
    return this.#ratio;
  }

  #ratio = 1;

  /** The grid the decode worker folds the view into: the `window` in whole ticks, a column a pixel
   * across the plot, and each row inside its inset, in pixels from the canvas's top, an analog
   * row's traces each over its range. Its pixels are the device's, or where so many pass the most a
   * fold counts, the largest under it (`foldRatio`). */
  grid(window: { readonly start: number; readonly end: number } = this.view): PersistGrid {
    const counted = (g: PersistGrid) => g.columns * g.rows.reduce((sum, r) => sum + r.height * Math.max(1, r.values?.length ?? 0), 0);
    this.#ratio = foldRatio(this.#dpr, (r) => counted(this.#gridAt(r, window)));
    return this.#gridAt(this.#ratio, window);
  }

  #gridAt(d: number, window: { readonly start: number; readonly end: number }): PersistGrid {
    const l = this.layout!;
    const start = Math.round(window.start);
    const end = Math.max(start + 1, Math.round(window.end));
    return {
      window: [start, end],
      columns: Math.max(1, Math.round((l.plotRight - l.plotLeft) * d)),
      rows: l.rows.map((r) => {
        const values = r.digital ? [] : r.traces.map((k) => (this.traces[k].range ? ([this.traces[k].range!.lo, this.traces[k].range!.hi] as const) : null));
        return { ...this.#pixelsOf(r, d), values };
      }),
    };
  }

  /** The rows of pixels that row `r` counts in at the ratio `d`. */
  #pixelsOf(r: PersistLayoutRow, d: number): { readonly top: number; readonly height: number } {
    const top = Math.round((r.top + INSET) * d);
    return { top, height: Math.max(1, Math.round((r.top + r.height - INSET) * d) - top) };
  }

  /** For paper, the image takes the traces' colours, where it was shaded in others, and no pixel of it
   * is blurred. An inset prints as it stands, its plot drawn while the page is on paper. */
  get #recolours(): boolean {
    return this.#sheet || onPaper();
  }

  get perPx(): number {
    const l = this.layout;
    return l ? (this.view.end - this.view.start) / (l.plotRight - l.plotLeft) : 1;
  }

  /** The window drawn: the view's, or that of an image of what the view was taken at before, until
   * there is one of what it is taken at now. */
  get drawn(): { readonly start: number; readonly end: number } {
    return this.image && this.image.at !== this.at ? this.image.window : this.view;
  }

  xAt(t: number): number {
    const l = this.layout!;
    const { start, end } = this.drawn;
    return l.plotLeft + ((t - start) / (end - start)) * (l.plotRight - l.plotLeft);
  }

  tickAt(x: number): number {
    const l = this.layout!;
    return this.view.start + ((x - l.plotLeft) / (l.plotRight - l.plotLeft)) * (this.view.end - this.view.start);
  }

  /** The traces that have a row as they lie now, in the table's order, for the image of this grid. */
  places(): PersistPlace[] {
    const d = this.#ratio;
    const traces = this.layout!.rows.flatMap((r) => r.traces.map((trace) => ({ trace, ...this.#pixelsOf(r, d) })));
    let from = 0;
    // A channel may be traced under two anchors.
    const nth = new Map<string, number>();
    return traces.sort((a, b) => a.trace - b.trace).map(({ trace, top, height }) => {
      const { channel } = this.traces[trace];
      nth.set(channel, (nth.get(channel) ?? 0) + 1);
      const place = { trace, key: `${nth.get(channel)} ${channel}`, top: top / d, height: height / d, from, high: height };
      from += height;
      return place;
    });
  }

  /** The pixel of the image's grid under (`x`, `y`) in CSS pixels, where the image shows the view's
   * own window in the rows as they lie; null elsewhere. */
  gridPixel(x: number, y: number): { x: number; y: number } | null {
    const l = this.layout;
    const img = this.image;
    if (!l || !img || x < l.plotLeft || x >= l.plotRight || img.at !== this.at || !inPlace(img, this.places())) return null;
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
    washMarked(ctx, p, this, l, l.reach);
    this.#drawImage(l);
    this.#drawRules(l, p);
    if (this.head === null) this.#drawNames(l, p);
    else this.#drawNamed(l, p);
    this.#drawAxis(l, p);
    drawMarks(ctx, p, this, l, l.reach[0], l.reach[1], null);
    if (this.none) this.#drawNone(l, p);
    this.onDraw?.();
  }

  #drawNone(l: PersistLayout, p: Palette): void {
    const [ctx, font] = [this.#ctx, this.#font(NAME_PX)];
    const lines = this.#wrapped(this.none, font, l.plotRight - l.plotLeft - 2 * NONE_PAD);
    Object.assign(ctx, { font, textAlign: "center", fillStyle: p.ink2 });
    const [x, y] = [(l.plotLeft + l.plotRight) / 2, ((l.rows[0]?.top ?? 0) + l.reach[1]) / 2];
    lines.forEach((line, i) => ctx.fillText(line, x, y + (i - (lines.length - 1) / 2) * NONE_LINE + 4.5));
  }

  /** The last image, at the window it folded: moved and scaled to the view until the next one, each row
   * of it where that row lies now, its traces over each other in the table's order. */
  #drawImage(l: PersistLayout): void {
    const img = this.image;
    if (!img) return;
    const ctx = this.#ctx;
    // On paper the plot starts between two pixels: moved to the next, none of the image's is cut.
    const whole = (px: number) => (this.#recolours ? Math.round(px * this.#dpr) / this.#dpr : px);
    const [x0, left] = [whole(this.xAt(img.window.start)), whole(l.plotLeft)];
    const wide = whole(this.xAt(img.window.end) - this.xAt(img.window.start));
    ctx.save();
    ctx.beginPath();
    ctx.rect(left, l.reach[0], whole(l.plotRight - l.plotLeft), l.reach[1] - l.reach[0]);
    ctx.clip();
    // Device pixel for device pixel where it is the view's own: no smoothing blurs the counts.
    const [places, { width }] = [this.places(), img.bitmap];
    ctx.imageSmoothingEnabled = !this.#recolours && (Math.abs(wide * this.#dpr - width) > 0.5 || img.ratio !== this.#dpr || !inPlace(img, places));
    const has = new Map(img.traces.map((t) => [t.key, t]));
    for (const row of l.rows) {
      const now = places.filter((p) => row.traces.includes(p.trace) && has.has(p.key));
      if (now.length === 0) continue;
      const was = now.map((p) => has.get(p.key)!);
      const [pixels, from] = this.#pixels(img.bitmap, was, now);
      ctx.drawImage(pixels, 0, from, width, was[0].high, x0, now[0].top, wide, now[0].height);
    }
    ctx.restore();
  }

  /** Where to draw a row's traces from. Those that share one, which a table has one of at most, are laid
   * over each other once an image, not in every frame of a drag. */
  #pixels(image: ImageBitmap, was: readonly PersistPlace[], now: readonly PersistPlace[]): readonly [CanvasImageSource, number] {
    if (this.#recolours) return [overlaid(image, was, now.map((p) => this.traces[p.trace].colour)), 0];
    if (was.length === 1) return [image, was[0].from];
    const from = was.map((t) => t.from).join();
    if (this.#shared?.image !== image || this.#shared.from !== from) this.#shared = { image, from, row: overlaid(image, was, null) };
    return [this.#shared.row, 0];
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
    if (this.head !== null) {
      const foot = Math.round(l.reach[1]) + 0.5;
      ctx.beginPath();
      ctx.moveTo(l.plotLeft, foot);
      ctx.lineTo(l.plotRight, foot);
      ctx.stroke();
    }
    const x = this.#timed ? anchorRule(this.drawn.start, this.drawn.end, l.plotLeft, l.plotRight) : null;
    if (x === null || l.rows.length === 0) return;
    ctx.strokeStyle = p.rule;
    ctx.beginPath();
    ctx.moveTo(x, this.head === null ? l.reach[0] : AXIS_HEIGHT);
    ctx.lineTo(x, l.reach[1]);
    ctx.stroke();
  }

  /** Whether the axis has times: there is a window, or an image of one. */
  get #timed(): boolean {
    return !this.waits || this.image !== null;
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

  /** Where the figures of an analog row's scale stand in the lines over it: the middle of the first, and
   * how much they take. */
  figures(r: PersistLayoutRow): { readonly y: number; readonly width: number } | null {
    const l = this.layout;
    const k = r.traces[0];
    return l && this.over && this.#figuresOf(k) ? { y: this.#lineY(r, 0, l.width), width: this.#figured.get(this.traces[k].channel) ?? 0 } : null;
  }

  /** Row `r`'s marks, at the names column's right, or with the names over the rows, as one at the end of
   * their line. */
  #drawMarksOf(r: PersistLayoutRow, l: PersistLayout, p: Palette): void {
    const ctx = this.#ctx;
    const shared = this.scale === "shared";
    if (this.over) {
      if (r.digital) return;
      Object.assign(ctx, { font: this.#font(AXIS_PX), textAlign: "right", fillStyle: p.ink2 });
      (shared ? r.traces.slice(0, 1) : r.traces).forEach((k, n) => ctx.fillText(this.#figuresOf(k), l.width - RIGHT_PAD, this.#lineY(r, n, l.width) + 4));
      return;
    }
    const marks = this.#marks(r, shared);
    if (marks.length === 0) return;
    const axisFont = this.#font(AXIS_PX);
    ctx.font = axisFont;
    ctx.textAlign = "right";
    ctx.fillStyle = p.ink2;
    const right = l.plotLeft - 6;
    const widest = Math.max(...marks.flatMap((m) => m.labels.map((t) => this.measure(t, axisFont))));
    marks.forEach(({ k, labels }, line) => {
      const top = r.top + INSET + AXIS_PX - 1 + line * (AXIS_PX + 2);
      const bottom = r.top + r.height - INSET - 2 - line * (AXIS_PX + 2);
      ctx.fillText(labels[0], right, top);
      ctx.fillText(labels[1], right, bottom);
      if (shared) return;
      const x = right - widest - KEY_GAP - this.#swatch(k);
      this.#drawSwatch(k, x, top - 4, p);
      this.#drawSwatch(k, x, bottom - 4, p);
    });
  }

  /** Each trace's name, as a row of the timeline has it: beside its row or over it, with what an
   * analog trace draws in where its row has several. */
  #drawNamed(l: PersistLayout, p: Palette): void {
    const ctx = this.#ctx;
    const font = this.#font(NAME_PX, 600);
    for (const r of l.rows) {
      this.#drawMarksOf(r, l, p);
      r.traces.forEach((k, n) => {
        const { x, room } = this.#nameIn(r, n, l);
        const y = this.#lineY(r, n, l.width);
        if (r.traces.length > 1) this.#drawSwatch(k, x - KEY_GAP - this.#swatch(k), y, p);
        ctx.font = font;
        ctx.textAlign = "left";
        ctx.fillStyle = p.ink;
        const name = elideName(this.traces[k].name, room, (t) => this.measure(t, font), 1);
        if (!name) return;
        // Over its row, the rule at the anchor makes room for it.
        if (this.over) {
          ctx.save();
          Object.assign(ctx, { globalCompositeOperation: "destination-out", lineWidth: 5, lineJoin: "round" });
          ctx.strokeText(name, x, y + 4.5);
          ctx.restore();
        }
        ctx.fillText(name, x, y + 4.5);
      });
    }
  }

  /** The names column, each row's in its middle: a digital row's name; the analog row's label over
   * a key a trace, and its marks at the column's right. */
  #drawNames(l: PersistLayout, p: Palette): void {
    const ctx = this.#ctx;
    const nameFont = this.#font(this.labelPx, 500);
    const keyFont = this.#font(this.labelPx);
    const lineH = this.labelPx + 3;
    const shared = this.scale === "shared";
    const left = this.#nameX;
    for (const r of l.rows) {
      this.#drawMarksOf(r, l, p);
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
    const over = this.head !== null;
    // Its line and ticks are on the rows' side.
    const edge = (y: number) => (over ? l.axisTop + AXIS_HEIGHT - y : l.axisTop + y);
    ctx.strokeStyle = p.hair;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(l.plotLeft, edge(0.5));
    ctx.lineTo(l.plotRight, edge(0.5));
    ctx.stroke();
    if (!this.#timed) return;
    const font = this.#font(AXIS_PX);
    const axis = timeAxis(this.drawn.start, this.drawn.end, l.plotRight - l.plotLeft, this.timebase, (s) => this.measure(s, font));
    const flags = flagsOf(this, l, null);
    const ticks = axis.ticks.filter((t) => {
      const x = l.plotLeft + t.x;
      return !flags.some((f) => x + t.width / 2 + 4 > f.x && x - t.width / 2 - 4 < f.x + f.w);
    });
    ctx.font = font;
    ctx.textAlign = "left";
    ctx.beginPath();
    for (const t of ticks) {
      const x = Math.round(l.plotLeft + t.x) + 0.5;
      ctx.moveTo(x, edge(0));
      ctx.lineTo(x, edge(4));
    }
    ctx.strokeStyle = p.ink2;
    ctx.stroke();
    ctx.fillStyle = p.ink2;
    for (const t of ticks) ctx.fillText(t.label, l.plotLeft + t.x - t.width / 2, l.axisTop + (over ? 14 : 16));
  }
}
