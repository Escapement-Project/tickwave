// A view's or an inset's persistence view (ANNOTATIONS.md, "Persistence"): the table its
// `persistence` attribute names, drawn in the plot's box over the timeline, which it puts aside as
// it was. The fold runs in the decode worker. This side lays the rows out, sends the grid and the
// colours, draws each image the worker sends, and gives the key, the pointer's reading, the
// cursors, the zoom and pan, and the analog row's value scale.

import type { DeclaredPersistence, PersistenceAnchor, Resolved } from "../annotations.ts";
import { Persisting, type Decoding, type FoldPush } from "../decode/client.ts";
import type { CountAt, PersistGiven, PersistLook, PersistState } from "../decode/protocol.ts";
import { decodeTarget, withTail, type ViewDecode } from "../decode/tracks.ts";
import { rgba, type Palette } from "../palette.ts";
import { anchorsOf, keyWords, places, readingWords, rows, shade, unavailableWords, unreadableWords } from "../persistence.ts";
import { formatCount, formatInterval, formatMarksSaid } from "../readouts.ts";
import {
  dashRuns,
  limits as overlayLimits,
  ranges as overlayRanges,
  resolutions as overlayResolutions,
  swatchLength,
  traceColour,
  traceDash,
  wholes,
} from "../render/overlay.ts";
import type { Name } from "../render/names.ts";
import { AXIS_HEIGHT, flagsOf, heldAt } from "../render/marks.ts";
import { INSET, PersistencePlot, type PersistPlace, type PersistSaid, type PersistTrace } from "../render/persistence.ts";
import { KEY_SWATCH, leastSpan } from "../render/plot.ts";
import { clampRange, edgePlace, fitRange, type Rounded, type ScaleLimits, type ValueRange } from "../render/scale.ts";
import { named, readingStep } from "../source.ts";
import { browserKey } from "../keys.ts";
import { DRAG_PX, type Loaded } from "./base.ts";
import { el, held } from "./dom.ts";
import { FINGER_PX } from "./finger.ts";
import { wholeMarks, wholeTicks, type Showing, type Ticks } from "./showing.ts";
import { valueScale } from "./value-scale.ts";
import { inEnglish, type Marked, of as saidOf, tr, trMark } from "../tr.ts";

export const PERSISTENCE_CSS = `
/* Over the plot's box, which keeps the timeline's height; the timeline's own parts stay where they
   are, hidden, and none of them takes the focus. Nothing in it is selectable: a double click would
   select what a press and drag then carries off as the browser's own drag, cancelling the gesture. */
.persistence { position: absolute; inset: 0; z-index: 2; background: var(--surface, Canvas); touch-action: pan-y; user-select: none; -webkit-user-select: none; }
.persistence.panning { cursor: grabbing; }
.plot.persisting { overflow: hidden; }
.plot.persisting > :not(.persistence, .hint) { visibility: hidden; }
.plot.persisting > .hint { z-index: 3; }
.viewer.persisting :is(.shelf, .further, .add-row:not(.lay-row)) { display: none; }
/* On paper, what it is of and its key, over its plot (see "sheet"). */
.paper > .of { display: flex; flex-wrap: wrap; justify-content: end; gap: 0 24px; padding: 6px 14px; font-size: 13px; line-height: 20px; }
.paper > .of > b { flex: 1 0 auto; max-width: 100%; }
.paper > .of > span { white-space: nowrap; font-variant-numeric: tabular-nums; }
.paper .one { margin-left: 14px; }
.paper > .of canvas { display: inline-block; margin: 0 6px; }
/* Why there is no picture, in the middle of where it would be. */
.persistence .none { position: absolute; display: flex; align-items: center; justify-content: center; box-sizing: border-box; padding: 0 16px; text-align: center; font-size: 13px; color: var(--ink-2, GrayText); pointer-events: none; }
.persistence .none[hidden] { display: none; }
.key .counted { font-variant-numeric: tabular-nums; }
.key .held { display: inline-grid; justify-items: start; }
.key .held > span { grid-area: 1 / 1; }
.key .held > .widest { visibility: hidden; }
.key canvas { display: inline-block; vertical-align: middle; margin-right: 5px; }
`;

/** A table to show. */
export interface TableShown {
  readonly table: DeclaredPersistence;
  /** For one a reader sets up: the window that Home goes back to, how far the window may go, and
   * whether the window the table has is still to come. Null for one that keeps to its own window. */
  readonly laid: { readonly home: Ticks; readonly reach: Ticks; readonly waits: boolean } | null;
}

/** What the persistence view needs of the view or inset it draws in. */
export interface PersistenceHost {
  readonly root: ShadowRoot;
  readonly plotBox: HTMLElement;
  readonly viewer: HTMLElement;
  readonly key: HTMLElement;
  /** What stands over the plot beside its canvas. */
  readonly over: readonly HTMLElement[];
  /** How wide the key shades from the first count to the last, CSS px; null for a key in words. */
  shades(): number | null;
  /** Whether it has cursors. */
  readonly marks: boolean;
  /** How the plot is laid out: the line under its axis, null with the axis under the rows, the least
   * its names column takes, or whether the names stand over the rows, and whether a row can be
   * taken away. `high` is how high the page or the timeline has it, CSS px; NaN for as high as it
   * needs. */
  shape(high: number): { readonly head: number | null; readonly column: number; readonly over: boolean; readonly crossed: boolean; readonly pressed: boolean };
  /** The height the plot's box keeps while a table shows, CSS px; null keeps the height the rows
   * first lay out at, each its kind's own. */
  height(): number | null;
  /** Whether the page gives the plot's box its height: a table then follows it. */
  given(): boolean;
  /** The window a table that keeps to its own shows first and fits to, inside which it zooms and
   * pans: `around`, or the host's part of it for a plot `width` CSS px wide. */
  home(around: { start: number; end: number }, width: number): { start: number; end: number };
  loaded(): Loaded | null;
  palette(): Palette | null;
  /** The recording's annotations whole: a bundle's every part read. */
  annotations(): Promise<Resolved>;
  decode(): ViewDecode | null;
  /** Whether the view shows a channel moved or trimmed, as it shapes a capture: a fold refuses
   * then. */
  shaped(): boolean;
  /** The table `id` names; null where there is none. */
  table(id: string): TableShown | null;
  /** What `table` is of, in words, with its channels' whole names. */
  called(table: DeclaredPersistence): string;
  nameOf(channel: string): Name;
  /** The reader moved the window of a table they set up. */
  looked(around: Ticks): void;
  /** Whether what the table takes of the recording is under the pointer, still to change. */
  dragged(): boolean;
  /** The table's key says something of another width: the host fits it to its place. */
  fitKey(): void;
  /** Where the fold of the table shown stands. */
  stood(state: PersistState): void;
  /** The timeline is back in the plot's place, and its key. */
  back(): void;
  /** The table is laid out, or has gone: its edges may be others. */
  laid(): void;
  /** The plot was drawn. */
  drew(): void;
  /** What the plot is, for its accessible name; null gives it back to the timeline. */
  label(said: string | null): void;
  /** Escape with no cursor to take away: whether that was for the host. */
  escaped(): boolean;
  /** Whether the plain wheel zooms with no press first. */
  wheelAtOnce(): boolean;
  /** Says how the wheel zooms, as the timeline does. */
  hint(): void;
  /** A finger placed a cursor, `first` where the next is B. */
  tapped(first: boolean): void;
  emit(name: string, detail: unknown): void;
  fail(e: unknown): void;
  /** A problem `fail` told of has gone. */
  recovered(message: string): void;
}

/** After the last wheel step, how long a zoom or a pan waits before it folds again, ms: as an
 * ease's step. */
const SETTLE_MS = 150;
/** How long nothing shows before that says why, ms. */
const SLOW_MS = 600;
const READING = trMark("reading the recording");
/** A key's swatch's height, CSS px, and how wide it is on paper. */
const SWATCH_HEIGHT = 8;
const SHEET_SHADES = 110;
/** The pointer's reading, off the pointer. */
const READING_GAP = 12;

/** A fold under way: its own number, its grid, the window and pixel ratio it folds at, and where it
 * stands. */
interface Fold {
  readonly seq: number;
  grid: string;
  window: { readonly start: number; readonly end: number };
  traces: readonly PersistPlace[];
  ratio: number;
  /** What the table is taken at, and what the page resolved for it. */
  readonly at: string;
  given: string;
  /** It only finds the window the table is to have. */
  readonly measures: boolean;
  /** Its image shows some of it. */
  shows: boolean;
  persisting: Persisting | null;
  state: PersistState | null;
  /** Complete, refused or stopped: it goes no further. */
  ended: boolean;
  /** Started while the view showed a channel moved or trimmed, so refused. */
  shaped: boolean;
  /** The view's decode's analyses as the fold read them, as `[[decode]]` tables; null for a fold
   * that reads no decoded items. */
  recipe: string | null;
  /** What its reads that failed and wait to be made again said, as the view shows it. */
  readonly failing: Set<string>;
  /** Lets its start go, where another fold takes its place first. */
  readonly stop: AbortController;
}

type Which = "a" | "b";
type Cursors = { a: number | null; b: number | null };

/** A press on the plot, and what it moves: the window, a cursor it took hold of, or with `sets`, A
 * from where it began and B with the pointer. */
interface Drag {
  readonly id: number;
  readonly x: number;
  readonly y: number;
  readonly sets: boolean;
  readonly held: { readonly which: Which; readonly off: number } | null;
  readonly view: { readonly start: number; readonly end: number };
  /** The cursors before it moved any. */
  readonly was: Cursors;
  moved: boolean;
}

/** The least and the greatest value of the analog channel `index`. */
export async function valuesOf({ source, info }: Loaded, index: number): Promise<ValueRange> {
  const ov = await source.overview(index, 0, info.length, Infinity);
  const [mins, maxes] = ov?.kind === "analog" ? [ov.min, ov.max] : await source.samples(index, 0, info.length).then((s) => [s.values, s.values]);
  let [lo, hi] = [Infinity, -Infinity];
  for (const v of mins) if (v < lo) lo = v;
  for (const v of maxes) if (v > hi) hi = v;
  return { lo, hi };
}

/** What another of is another table to fold: all of it, but for the window around each occurrence. */
const foldOf = (table: DeclaredPersistence) => JSON.stringify({ ...table, around: null });

export class PersistenceView {
  readonly #host: PersistenceHost;
  readonly #overlay: HTMLElement;
  readonly #reading: HTMLElement;
  /** Why there is no picture. */
  readonly #none = el("div", "none");
  /** The analog row's value scale, over its names column, while the table has one. */
  readonly #scale: HTMLElement;
  readonly #plot: PersistencePlot;
  #id: string | null = null;
  #src = "";
  #table: DeclaredPersistence | null = null;
  #laid: TableShown["laid"] = null;
  #anchors: { anchors: PersistenceAnchor[]; of: number[] } = { anchors: [], of: [] };
  #fold: Fold | null = null;
  #seq = 0;
  /** The table changed, and the fold under way goes on until some of it shows. */
  #due = false;
  /** The fold went with the element, off the page: `sync` folds again. */
  #letGo = false;
  /** The image shown: the fold it came from and the occurrences it shades; and where that fold
   * stood when it was sent, which the key gives until another image takes its place. */
  #shown: { seq: number; folded: number; state: PersistState } | null = null;
  #waiters: (() => void)[] = [];
  /** A refold waits for the view to settle. */
  #settle = 0;
  /** `tickwave-persistence` has said the table's fold completed: a refold says nothing more. */
  #announced = false;
  #drag: Drag | null = null;
  #pointers = new Map<number, { x: number; y: number }>();
  #pinch: { distance: number; mid: number; view: { start: number; end: number } } | null = null;
  #wheelZooms = false;
  #nextCursor: Which = "a";
  #pointer: { x: number; y: number } | null = null;
  #askSeq = 0;
  /** The problems said of the table, a refusal or a failed walk, until it folds or shows no more. */
  #said = new Set<string>();
  /** What the key says before the table's first fold has sent anything: what it waits for. */
  #before: Marked | null = null;
  #slowly = 0;
  /** The key's lines as the plot's name says them: as a fold starts, and again as it ends. */
  #named: string[] | null = null;
  /** What sets the key's width, as the host last fitted it; null while the timeline's key shows. */
  #keyWidth: string | null = null;
  /** The traces' looks the fold shades in, as sent: fonts that load send none again. */
  #sent = "";
  /** Whether the view shows its home window (`PersistenceHost.home`), which it follows as the
   * plot's width changes. */
  #atHome = true;
  /** What each analog channel's values span, once read. */
  readonly #spans = new Map<string, ValueRange>();
  /** By each trace's place in the table: an analog trace's whole range, its scale's limits, and
   * the resolution its marks go by, under the table's scale (overlay.ts); null for a digital one. */
  #wholes: (Rounded | null)[] = [];
  #limits: (ScaleLimits | null)[] = [];
  #marksBy: (number | null)[] = [];
  /** The ranges the reader gave the analog row's traces, by their channels, which keep them as rows
   * come and go. */
  readonly #set = new Map<string, ValueRange>();

  constructor(host: PersistenceHost) {
    this.#host = host;
    this.#overlay = Object.assign(document.createElement("div"), { className: "persistence", hidden: true });
    const canvas = document.createElement("canvas");
    canvas.setAttribute("aria-hidden", "true");
    // Named as the timeline's own, so a page's ::part rules style both: the view adds no part.
    this.#reading = Object.assign(document.createElement("div"), { className: "reading", hidden: true });
    this.#reading.setAttribute("part", "reading");
    this.#reading.setAttribute("aria-hidden", "true");
    this.#scale = this.#makeScale();
    this.#none.hidden = true;
    this.#overlay.append(canvas, this.#none, this.#scale, ...host.over, this.#reading);
    this.#plot = new PersistencePlot(canvas, 12);
    this.#plot.onDraw = () => this.#id !== null && host.drew();
    this.#listen();
  }

  /** The table shown; null while the timeline is. */
  get id(): string | null {
    return this.#id;
  }

  /** How far the window may go. */
  get reach(): Ticks {
    const { start, end } = this.#home();
    return this.#laid?.reach ?? [start, end];
  }

  /** The plot of the table shown; null while the timeline is. */
  get plot(): PersistencePlot | null {
    return this.#id === null ? null : this.#plot;
  }

  /** What the table shown shows, its times in ticks from each occurrence; null while the timeline
   * is. */
  get showing(): Omit<NonNullable<Showing["persistence"]>, "part"> | null {
    if (this.#id === null) return null;
    const { view, cursors } = this.#plot;
    const { a, b } = cursors;
    const selection = a !== null && b !== null && a !== b ? wholeTicks({ start: a, end: b }) : null;
    return { id: this.#id, label: this.#table?.label ?? null, window: wholeTicks(view), selection, cursors: wholeMarks(cursors) };
  }

  /** Shows the table `id` names, as it is now, or with null the timeline as it was. An id that names
   * none, or a table the sidecar leaves out, says so and leaves the timeline shown. */
  sync(id: string | null, annotated: boolean): void {
    const l = this.#host.loaded();
    if (id === null) {
      this.#leave();
      return;
    }
    if (!l || !annotated) return;
    const shown = this.#host.table(id);
    const same = id === this.#id && l.src.href === this.#src;
    this.#src = l.src.href;
    if (!shown) {
      this.#leave();
      const left = l.annotations.errors.find((e) => e.startsWith("persistence ") && e.includes(` (${JSON.stringify(id)}): `));
      // A table left out was named among the sidecar's problems as it loaded.
      if (left) this.#host.emit("tickwave-error", { message: left, error: new Error(left) });
      else this.#host.fail(new Error(`persistence ${JSON.stringify(id)}: the sidecar has no [[persistence]] table ${JSON.stringify(id)}`));
    } else if (same) this.#take(shown, l);
    else this.#enter(id, shown, l);
  }

  /** The table shown as it is now: folded again where it is another, or what the page resolved for
   * it is, and moved where its window is another than the one shown. */
  #take(shown: TableShown, l: Loaded): void {
    const { table, laid } = shown;
    const was = this.#table!;
    const waited = this.#laid?.waits === true;
    const setUp = this.#laid === null && laid !== null;
    const other = foldOf(table) !== foldOf(was) || (laid === null && String(table.around) !== String(was.around));
    this.#table = table;
    this.#laid = laid;
    const waits = laid?.waits === true;
    if (other || laid) this.#atHome = laid === null;
    if (other) {
      this.#setTable(l);
      if (!waits && laid) this.#plot.view = { start: table.around[0], end: table.around[1] };
      this.#layout();
      this.#shown = this.#shown && { ...this.#shown, folded: 0 };
      this.#renderKey();
      this.#refold();
      return;
    }
    // Each row has its × from now on.
    if (setUp) this.#relayout();
    const [start, end] = table.around;
    const [from, to] = wholeTicks(this.#plot.view);
    const moved = (start !== was.around[0] || end !== was.around[1]) && (start !== from || end !== to);
    if (!waits && (waited || moved)) {
      this.#plot.waits = false;
      this.#plot.view = { start, end };
      this.#plot.invalidate();
      if (waited) void this.#start(true);
      else this.#refoldIn(0);
      return;
    }
    const given = this.#fold?.given;
    if (this.#letGo) void this.#start();
    else if (given && !l.annotations.partial && given !== this.#givenKey(l.annotations)) this.#refold();
  }

  /** Folds the table as it is now: at once, or while what it takes of the recording is dragged, once
   * some of the fold under way shows. */
  #refold(): void {
    const f = this.#fold;
    this.#due = this.#host.dragged() && f !== null && !f.ended && !f.shows && !f.measures;
    if (!this.#due) void this.#start(true);
  }

  /** The plot as it stands over `colours` (`onColours`), what it is `of` over it and its key in words:
   * the pointer adds nothing to its canvas. */
  picture(colours: readonly string[], of: string): HTMLCanvasElement {
    const palette = this.#host.palette()!;
    return this.#plot.picture(colours, this.#saying(of, palette, this.#plot.traces, this.#host.shades() ?? SHEET_SHADES));
  }

  /** What a print has in place of the view: what it is `of` and its key in words, over its plot laid out
   * `width` CSS pixels wide, its names as `on` has them, in the colours of `palette`; null before there
   * is a plot. */
  sheet(width: number, on: { readonly column: number; readonly over: boolean }, palette: Palette, of: string): HTMLElement | null {
    const l = this.#host.loaded();
    if (!l || !this.#table) return null;
    const traces = this.#traces(l, this.#plot.traces.map((t) => t.range), palette);
    const said = this.#saying(of, palette, traces, SHEET_SHADES);
    const plot = this.#plot.sheet(width, { ...on, palette, traces, none: said.none });
    if (!plot) return null;
    const over = el("div", "of");
    over.append(el("b", null, said.of));
    for (const [words, ...shades] of said.key) {
      const item = el("span", null);
      item.append(words, ...shades.map((part, i) => (i === 0 ? el("span", "one", String(part)) : part)));
      over.append(item);
    }
    const sheet = el("div", null);
    Object.assign(sheet.style, { color: palette.ink, background: palette.page });
    sheet.append(over, plot);
    return sheet;
  }

  /** What paper and a picture say of the plot, `of` first, its shades `wide` CSS pixels. */
  #saying(of: string, palette: Palette, traces: readonly PersistTrace[], wide: number): PersistSaid {
    const state = this.#shown?.state ?? null;
    const folded = state?.folded.map((n) => (this.#plot.image ? n : 0)) ?? [];
    const why = this.#anchors.anchors.map((anchor, a) => {
      const none = state !== null && (state.complete || state.total[a] === 0);
      return this.#instead(anchor, state) ?? (none ? this.#counted(state, a) : saidOf(READING));
    });
    const none = folded.some((n) => n > 0) ? "" : why[0];
    const key = why.flatMap((said, a) => {
      if (!folded[a]) return none ? [] : [[said]];
      return [[this.#counted(state!, a), "1", ...this.#swatches(a, folded[a], palette, wide, traces), formatCount(folded[a])]];
    });
    const unread = traces.filter((t) => this.#unavailable(t.channel)).map((t) => [unavailableWords(t.name)]);
    return { of, key: [...key, ...unread], none };
  }

  /** Resolves once the fold shown, and any refold a move has asked for, can go no further; at once
   * with none. */
  settled(): Promise<void> {
    // With no fold yet, one comes once the host has found the table's window.
    if (this.#id === null || (this.#settle === 0 && (this.#fold?.ended ?? !this.#waits))) return Promise.resolve();
    return new Promise((resolve) => this.#waiters.push(resolve));
  }

  get #waits(): boolean {
    return this.#laid?.waits === true;
  }

  /** The host reads another recording or sidecar: the fold stops, its image goes and the key counts
   * none, and the table comes again from the new recording once its sidecar is in (`sync`). The
   * box keeps its place, so nothing under it moves meanwhile. */
  reload(): void {
    if (this.#id === null) return;
    this.#stopFold();
    clearTimeout(this.#settle);
    this.#settle = 0;
    this.#src = "";
    this.#shown = null;
    this.#plot.image?.bitmap.close();
    this.#plot.image = null;
    this.#plot.invalidate();
    this.#before = null;
    this.#named = null;
    this.#spans.clear();
    this.#renderKey();
    this.#release();
  }

  /** The element has left the page: its fold goes. The image stays, and the window and the marks
   * the reader set, for `sync` to fold again under them; before the first image, nothing does. */
  letGo(): void {
    if (this.#id === null) return;
    if (!this.#shown) return this.reload();
    this.#stopFold();
    clearTimeout(this.#settle);
    this.#settle = 0;
    this.#letGo = true;
    this.#release();
  }

  /** The page's face or fonts changed: the colours go to the worker, which shades again. */
  restyle(): void {
    const l = this.#host.loaded();
    if (this.#id === null || !l) return;
    this.#plot.palette = this.#host.palette();
    this.#plot.forgetMeasures();
    this.#plot.traces = this.#traces(l, this.#plot.traces.map((t) => t.range));
    this.#relayout();
    const looks = this.#colours();
    const persisting = this.#fold?.persisting;
    if (persisting && JSON.stringify(looks) !== this.#sent) {
      this.#sent = JSON.stringify(looks);
      void persisting.colours(looks).catch((e) => this.#host.fail(e));
    }
    this.#renderKey();
  }

  /** The view's shape has settled (`ShapingHost.shapeSettled`): where a channel is moved or trimmed
   * now and none was as the fold started, or the other way round, it folds again, which refuses
   * while any is and folds as before once none is. */
  shapeSettled(): void {
    const f = this.#fold;
    if (this.#id === null || !f || f.shaped === this.#host.shaped()) return;
    void this.#start();
  }

  /** The view's decode bound its analyses again (`DecodingHost.decodersChanged`): a fold that
   * reads decoded items folds again where they are other analyses or settings than it read, as
   * the decode's walk now reads them. */
  decodeChanged(): void {
    const f = this.#fold;
    if (this.#id === null || !f || f.recipe === null) return;
    if ((this.#host.decode()?.analyses?.recipe ?? "") === f.recipe) return;
    void this.#start();
  }

  /** The plot's box changed size, or the pixel ratio did: laid out again. */
  sized(): void {
    if (this.#id !== null) this.#relayout();
  }

  /** Lays the plot out again, and folds again where that moved the grid: the last image stays only
   * until the new fold's first. */
  #relayout(): void {
    this.#layout();
    const f = this.#fold;
    if (!f || f.measures || f.grid === "" || f.grid === JSON.stringify(this.#plot.grid())) return;
    this.#shown = this.#shown && { ...this.#shown, folded: 0 };
    void this.#start();
  }

  /** Fits the window around each occurrence, as Home does: whether a table shows to fit. */
  fit(): boolean {
    if (this.#id === null) return false;
    this.#fit();
    return true;
  }

  /** Zooms by `factor` about the middle, above 1 out, as the arrow keys do: whether a table shows. */
  zoom(factor: number): boolean {
    if (this.#id === null) return false;
    this.#zoomBy(factor, null, SETTLE_MS);
    return true;
  }

  /** A key on the plot: whether it was the persistence view's. */
  keydown(e: KeyboardEvent): boolean {
    if (this.#id === null || browserKey(e)) return false;
    const v = this.#plot.view;
    const span = v.end - v.start;
    switch (e.key) {
      case "ArrowLeft":
        this.#panBy(-span * (e.shiftKey ? 0.5 : 0.125), SETTLE_MS);
        break;
      case "ArrowRight":
        this.#panBy(span * (e.shiftKey ? 0.5 : 0.125), SETTLE_MS);
        break;
      case "ArrowUp":
      case "+":
      case "=":
        this.#zoomBy(1 / 1.6, null, SETTLE_MS);
        break;
      case "ArrowDown":
      case "-":
      case "_":
      case "−":
        this.#zoomBy(1.6, null, SETTLE_MS);
        break;
      case "Home":
        this.#fit();
        break;
      case "Enter": {
        if (!this.#host.marks) return false;
        const middle = Math.round((v.start + v.end) / 2);
        if (e.shiftKey && this.#plot.cursors.a !== null) this.#nextCursor = "b";
        this.#placeCursor(middle);
        break;
      }
      case "Escape":
        if (!this.#host.marks) return false;
        if (this.#drag?.moved && (this.#drag.sets || this.#drag.held)) {
          this.#setCursors(this.#drag.was);
          this.#drag = null;
        } else if (this.#plot.cursors.a === null && this.#plot.cursors.b === null) {
          if (!this.#host.escaped()) return false;
        } else this.clearMarks();
        break;
      default:
        return false;
    }
    e.preventDefault();
    return true;
  }

  #enter(id: string, { table, laid }: TableShown, l: Loaded): void {
    const box = this.#host.plotBox;
    if (this.#id === null) {
      // The box keeps its height for as long as a table is shown (`#layout`).
      const height = this.#host.height();
      this.#follows = this.#host.given();
      this.#stood = height ?? NaN;
      if (height !== null && !this.#follows) box.style.height = `${height}px`;
      box.classList.add("persisting");
      this.#host.viewer.classList.add("persisting");
      box.append(this.#overlay);
      this.#overlay.hidden = false;
    }
    this.#id = id;
    this.#stopFold();
    this.#takesBack();
    this.#shown = null;
    this.#plot.image?.bitmap.close();
    this.#plot.image = null;
    this.#plot.palette = this.#host.palette();
    this.#plot.timebase = l.info.timebase;
    this.#plot.at = "";
    this.#spans.clear();
    this.#set.clear();
    this.#table = table;
    this.#laid = laid;
    this.#setTable(l);
    this.#atHome = laid === null;
    if (!this.#waits) this.#plot.view = { start: table.around[0], end: table.around[1] };
    this.#layout();
    this.#renderKey();
    void this.#start(true);
  }

  /** The plot of the table: its rows and their looks, and what it is taken at. Another anchor's
   * cursors are of nothing here. */
  #setTable(l: Loaded): void {
    const table = this.#table!;
    this.#announced = false;
    // Said while its window was looked for, it stands until there is something to show.
    if (this.#before !== READING) this.#before = null;
    this.#named = null;
    this.#anchors = anchorsOf(table);
    const at = JSON.stringify(this.#anchors.anchors);
    if (at !== this.#plot.at) {
      if (this.#plot.at !== "") this.#shown = null;
      this.#plot.at = at;
      this.#plot.cursors = { a: null, b: null };
      this.#nextCursor = "a";
      this.#drag = null;
    }
    this.#plot.waits = this.#waits;
    const digital = table.traces.map((t) => this.#kindOf(l, t.channel) === "digital");
    const unavailable = table.traces.map((t) => this.#kindOf(l, t.channel) === "unavailable");
    this.#plot.rows = rows(digital, unavailable);
    this.#plot.scale = table.scale ?? "shared";
    const analog = table.traces.filter((_, k) => !digital[k] && !unavailable[k]);
    this.#plot.label = table.label ?? analog.map((t) => this.#host.nameOf(t.channel).shown).join(" / ");
    this.#plot.around = { start: table.around[0], end: table.around[1] };
    this.#rangeWholes(l);
    this.#plot.traces = this.#traces(l, this.#rangesShown());
  }

  #leave(): void {
    if (this.#id === null) return;
    this.#stopFold();
    clearTimeout(this.#settle);
    this.#settle = 0;
    this.#takesBack();
    this.#id = null;
    this.#table = null;
    this.#laid = null;
    this.#shown = null;
    this.#drag = this.#pinch = null;
    this.#pointers.clear();
    this.#plot.image?.bitmap.close();
    this.#plot.image = null;
    this.#overlay.hidden = true;
    this.#reading.hidden = true;
    this.#overlay.remove();
    const box = this.#host.plotBox;
    box.style.height = box.style.minHeight = "";
    box.classList.remove("persisting");
    this.#host.viewer.classList.remove("persisting");
    this.#keyWidth = null;
    this.#host.back();
    this.#host.laid();
    this.#host.label(null);
    this.#release();
    this.#host.emit("tickwave-persistence", { id: null, folded: [], total: [], complete: false });
  }

  #kindOf(l: Loaded, name: string): string | null {
    return l.info.channels.find((c) => c.name === name)?.kind ?? null;
  }

  /** Each trace's key and scale: its look by its place in the table (`places`), as an overlaid
   * trace's, and an analog trace's unit and `ranges`. */
  #traces(l: Loaded, ranges: readonly (PersistTrace["range"] | null)[], p = this.#host.palette()): PersistTrace[] {
    const table = this.#table!;
    const placed = places(table.traces.map((t) => this.#kindOf(l, t.channel) === "digital"));
    const placeOf = (k: number) => placed[k];
    return table.traces.map((t, k) => {
      const c = l.info.channels.find((ch) => ch.name === t.channel);
      return {
        channel: t.channel,
        name: this.#host.nameOf(t.channel).shown,
        colour: p ? traceColour(p, t.series ? p.seriesColour(t.series) : null, t.colour, placeOf(k)) : "",
        dash: traceDash(t.dash, placeOf(k), (name) => p?.dashToken(name) ?? null),
        unit: c?.kind === "analog" ? c.unit : null,
        range: ranges[k] ?? null,
      };
    });
  }

  /** Each trace's look on the page's face, as the worker shades it: its colour, and its dash in the
   * grid's pixels. */
  #colours(): PersistLook[] {
    const p = this.#host.palette();
    const d = this.#plot.ratio;
    return this.#plot.traces.map((t) => {
      const [r, g, b] = rgba(t.colour);
      return { rgb: [r, g, b], dash: t.dash && p ? t.dash.map((w) => w * p.lineWeight * d) : null };
    });
  }

  /** The table's analog channels whose values' span isn't read yet. */
  #unspanned(l: Loaded): string[] {
    const names = this.#table!.traces.map((t) => t.channel);
    return [...new Set(names)].filter((name) => this.#kindOf(l, name) === "analog" && !this.#spans.has(name));
  }

  /** Reads what the values of `channels` span, from each one's least and greatest. */
  async #readSpans(l: Loaded, channels: readonly string[]): Promise<void> {
    await Promise.all(
      channels.map(async (name) => {
        const index = l.info.channels.findIndex((c) => c.name === name);
        const whole = await valuesOf(l, index);
        if (this.#host.loaded() === l) this.#spans.set(name, whole);
      }),
    );
  }

  /** The analog traces' whole ranges and their scales' limits, of the spans read, under the table's
   * scale, as the timeline's overlaid row takes them. */
  #rangeWholes(l: Loaded): void {
    const table = this.#table!;
    const resolution = (name: string) => {
      const c = l.info.channels.find((ch) => ch.name === name);
      return c?.kind === "analog" && c.resolution ? c.resolution : null;
    };
    const scale = table.scale ?? "shared";
    this.#wholes = table.traces.map(() => null);
    this.#limits = table.traces.map(() => null);
    this.#marksBy = table.traces.map(() => null);
    for (const r of this.#plot.rows) {
      if (!("analog" in r)) continue;
      const raws = r.analog.map((k) => this.#spans.get(table.traces[k].channel) ?? null);
      if (raws.includes(null)) continue;
      const own = r.analog.map((k) => resolution(table.traces[k].channel));
      const got = wholes(scale, raws, own);
      const limits = overlayLimits(scale, got, own);
      const by = overlayResolutions(scale, own);
      r.analog.forEach((k, i) => {
        this.#wholes[k] = got[i] ?? null;
        this.#limits[k] = limits[i] ?? null;
        this.#marksBy[k] = by[i] ?? null;
      });
    }
  }

  /** Each trace's range as the plot marks it: the reader's, its edges at a place finer than its
   * marks' would be (`edgePlace`), else its whole. */
  #rangesShown(): (Rounded | null)[] {
    return this.#wholes.map((whole, k) => {
      const set = whole && this.#set.get(this.#table!.traces[k].channel);
      const place = set ? edgePlace(set, this.#marksBy[k]) : null;
      return set && place !== null ? { lo: set.lo, hi: set.hi, place } : whole;
    });
  }

  /** Whether the box has the height the page gives it, rather than one it keeps. */
  #follows = false;
  /** How large the box was as it was last seen, CSS px: hidden, as for a print, it has no size, and the
   * plot stays as it is. */
  #room = { width: 0, height: 0 };
  /** How high the timeline stood in the box, CSS px; NaN where none did. */
  #stood = NaN;

  /** Lays the plot out in the box at its kept height or the page's, or with none yet, at the rows'
   * own, which the box keeps from then on. */
  #layout(): void {
    const box = this.#host.plotBox;
    if (this.#follows) box.style.minHeight = "";
    if (box.clientWidth > 0) this.#room = { width: box.clientWidth, height: box.getBoundingClientRect().height };
    const { width } = this.#room;
    const kept = this.#follows ? this.#room.height : parseFloat(box.style.height);
    Object.assign(this.#plot, this.#host.shape(this.#follows ? kept : this.#stood));
    // Whole pixels, as the layout's own height is: rounded up past the box, it wouldn't fit it.
    let l = this.#plot.resize(width, Number.isFinite(kept) ? Math.floor(kept) : null);
    // The box keeps its height, but for a table it can't hold, which it grows to.
    if (Number.isFinite(kept) && l.height > kept) l = this.#plot.resize(width, null);
    if (!Number.isFinite(kept) || l.height > kept) box.style[this.#follows ? "minHeight" : "height"] = `${l.height}px`;
    if (!this.#waits) this.#plot.view = this.#atHome ? this.#home() : this.#clamped(this.#plot.view);
    const [top, foot] = [l.rows[0]?.top ?? 0, l.reach[1]];
    Object.assign(this.#none.style, { left: `${l.plotLeft}px`, width: `${l.plotRight - l.plotLeft}px`, top: `${top}px`, height: `${foot - top}px` });
    this.#placeScale();
    this.#host.laid();
  }

  /** The window the table shows first and fits to: the one it opened with, or that inside `around`
   * (`PersistenceHost.home`). */
  #home(): { start: number; end: number } {
    if (this.#laid) return { start: this.#laid.home[0], end: this.#laid.home[1] };
    const l = this.#plot.layout;
    const a = { ...this.#plot.around };
    return l ? this.#host.home(a, l.plotRight - l.plotLeft) : a;
  }

  /** What the page resolved for the fold: the span `@<id>` names where it is one of the page's
   * annotations, each `#<kind>` anchor's starts, the annotation paint on the paint filter's
   * channel, and the roles the sidecar declares. */
  #given(table: DeclaredPersistence, a: Resolved, decode: boolean): PersistGiven {
    let span: [number, number] | null = null;
    if (table.span?.by === "annotation") {
      const named = a.byId.get(table.span.id);
      if (named) span = [named.start, Math.max(named.start + 1, named.end ?? named.start + 1)];
    }
    const within = table.span?.by === "ticks" ? [table.span.start, table.span.end] : span;
    const inSpan = (t: number) => !within || (t >= within[0] && t < within[1]);
    const occurrences = this.#anchors.anchors.flatMap((an, place): [number, number[]][] =>
      an.by === "kind"
        ? [
            [
              place,
              a.list
                .filter((x) => x.kind === an.kind && inSpan(x.start))
                .map((x) => x.start)
                .sort((x, y) => x - y),
            ],
          ]
        : [],
    );
    const roles = a.declared.roles.map((r) => r.name);
    const paint = table.paint
      ? a.list.flatMap((x, arrival) =>
          x.paint !== null && roles.includes(x.paint) && x.end !== null && (x.channels === null || x.channels.length === 0 || x.channels.includes(table.paint!.channel))
            ? [{ span: [x.start, x.end] as [number, number], role: x.paint, arrival }]
            : [],
        )
      : [];
    return { span, occurrences, paint, roles, decode };
  }

  #givenKey(a: Resolved): string {
    return JSON.stringify(this.#given(this.#table!, a, false));
  }

  /** Starts a fold of the view, in place of the one under way, whose image stays until the new one
   * has folded as many occurrences or completes. With `fresh`, the table's first. */
  async #start(fresh = false): Promise<void> {
    const table = this.#table;
    const l = this.#host.loaded();
    const p = this.#host.palette();
    clearTimeout(this.#settle);
    this.#settle = 0;
    this.#letGo = this.#due = false;
    if (!table || !l || !p || !this.#plot.layout) {
      this.#release();
      return;
    }
    this.#stopFold();
    this.#slow();
    const waits = this.#waits;
    // The host finds the window of a table taken at edges or notes.
    if (waits && this.#anchors.anchors[0].by !== "decoded") return;
    const seq = ++this.#seq;
    const shaped = this.#host.shaped();
    const fold: Fold = {
      seq, grid: "", window: { start: 0, end: 0 }, traces: [], ratio: this.#plot.ratio, at: this.#plot.at, given: "", measures: waits, shows: false,
      persisting: null, state: null, ended: false, shaped, recipe: null, failing: new Set(), stop: new AbortController(),
    };
    this.#fold = fold;
    const stale = () => this.#fold !== fold;
    try {
      const target = decodeTarget(l.src);
      if (!target) throw new Error(`persistence ${JSON.stringify(table.id)}: a persistence view folds a .tickwave recording`);
      const unread = this.#unspanned(l);
      if (unread.length > 0) {
        await this.#readSpans(l, unread);
        if (stale()) return;
        this.#rangeWholes(l);
        this.#plot.traces = this.#traces(l, this.#rangesShown());
        this.#layout();
      }
      const found = await this.#resolve(table, l, fold, fresh);
      if (!found) return;
      const window = waits ? { start: table.around[0], end: table.around[1] } : this.#plot.view;
      const grid = this.#plot.grid(window);
      fold.grid = JSON.stringify(grid);
      fold.window = { start: grid.window[0], end: grid.window[1] };
      fold.traces = this.#plot.places();
      fold.ratio = this.#plot.ratio;
      const given = { ...this.#given(table, found.annotations, found.decoding !== null), shaped };
      fold.given = this.#givenKey(found.annotations);
      const located = await withTail(target);
      if (stale()) return;
      // Before the worker's first push, which can say it completed.
      const n = this.#anchors.anchors.length;
      if (fresh) this.#host.emit("tickwave-persistence", { id: table.id, folded: Array(n).fill(0), total: Array(n).fill(null), complete: false });
      const looks = this.#colours();
      this.#sent = JSON.stringify(looks);
      const persisting = await Persisting.start(located, table, grid, looks, given, found.decoding, (push) => this.#pushed(fold, push), { signal: fold.stop.signal });
      if (stale()) {
        void persisting.stop();
        return;
      }
      fold.persisting = persisting;
    } catch (e) {
      if (stale()) return;
      fold.ended = true;
      this.#said.add(e instanceof Error ? e.message : String(e));
      this.#host.fail(e);
      this.#release();
    }
  }

  /** Has the plot say that the recording is being read, where it has nothing else to show by then. */
  #slow(): void {
    clearTimeout(this.#slowly);
    this.#slowly = window.setTimeout(() => {
      if (this.#id === null || this.#shown || this.#before !== null || this.#fold?.ended) return;
      this.#before = READING;
      this.#renderKey();
    }, SLOW_MS);
  }

  /** What `fold` of `table` reads beside the recording: the annotations, whole where it needs them,
   * and the decode, bound, where it needs decoded items. Null where another fold took its place. */
  async #resolve(table: DeclaredPersistence, l: Loaded, fold: Fold, fresh: boolean): Promise<{ annotations: Resolved; decoding: Decoding | null } | null> {
    const stale = () => this.#fold !== fold;
    const needs = table.span?.by === "annotation" || table.paint !== null || this.#anchors.anchors.some((a) => a.by === "kind");
    // In the words the worker's key gives while it waits (`persistence::waiting_words`).
    const waits = (said: Marked) => {
      if (!fresh) return;
      this.#before = said;
      this.#renderKey();
    };
    if (needs && l.annotations.partial) waits(trMark("reading the annotations"));
    const annotations = needs ? await this.#host.annotations() : l.annotations;
    if (stale()) return null;
    const alias = table.span?.by === "annotation" && !annotations.byId.has(table.span.id);
    const decoded = this.#anchors.anchors.some((a) => a.by === "decoded") || alias || (table.paint !== null && l.annotations.decode.analyses.length > 0);
    const vd = decoded ? this.#host.decode() : null;
    if (vd && !vd.bound) waits(trMark("waiting for the decode"));
    const bound = vd ? await vd.ready.catch(() => null) : null;
    if (stale()) return null;
    const decoding = bound ? vd!.decoding : null;
    if (decoding) fold.recipe = vd!.analyses?.recipe ?? "";
    return { annotations, decoding };
  }

  #stopFold(): void {
    const f = this.#fold;
    if (!f) return;
    this.#fold = null;
    f.ended = true;
    f.stop.abort();
    this.#recovered(f);
    void f.persisting?.stop().catch(() => {});
  }

  /** What fold `fold` sent: its image, taken where it is the image's fold or has folded as many as
   * the image shows, or can go no further; and where it stands. */
  #pushed(fold: Fold, push: FoldPush): void {
    if (this.#fold !== fold) {
      if (push.push === "persisted") push.bitmap?.close();
      return;
    }
    if (push.push === "recovered") {
      this.#recovered(fold);
      return;
    }
    if (push.push === "failed") {
      const said = `persistence ${JSON.stringify(this.#id)}: ${push.message}`;
      this.#host.fail(named(push.name, said));
      if (push.again) fold.failing.add(said);
      else {
        fold.ended = true;
        if (this.#due) void this.#start(true);
        else this.#release();
      }
      return;
    }
    const { bitmap, ...state } = push;
    fold.state = state;
    const folded = state.folded.reduce((a, b) => a + b, 0);
    const ends = state.complete || state.refused !== null;
    const shown = this.#shown;
    if (fold.measures) {
      bitmap?.close();
      this.#shown = { seq: fold.seq, folded: 0, state };
      this.#renderKey();
      // It may give the table its window, which another fold is then of.
      this.#host.stood(state);
      if (this.#fold !== fold) return;
    } else if (!shown || shown.seq === fold.seq || ends || (folded > 0 && folded >= shown.folded)) {
      this.#shown = { seq: fold.seq, folded, state };
      fold.shows = folded > 0;
      if (bitmap) {
        this.#plot.image?.bitmap.close();
        this.#plot.image = { bitmap, at: fold.at, window: fold.window, traces: fold.traces, ratio: fold.ratio };
      }
      this.#plot.invalidate();
      this.#renderKey();
      this.#host.stood(state);
      const at = this.#pointer;
      if (at && !this.#drag) void this.#readAt(at.x, at.y);
    } else bitmap?.close();
    if (folded > 0 || state.complete) this.#takesBack();
    const failed = state.failed;
    for (const why of [state.refused, failed && inEnglish(() => tr("the decode failed: {why}", { why: failed }))]) {
      const said = `persistence ${JSON.stringify(this.#id)}: ${why}`;
      if (!why || this.#said.has(said)) continue;
      this.#said.add(said);
      this.#host.fail(new Error(said));
    }
    if (this.#due && (fold.shows || ends)) {
      void this.#start(true);
      return;
    }
    if (!ends || fold.ended) return;
    fold.ended = true;
    // What `settled` waits for is on the canvas when it resolves.
    this.#plot.drawNow();
    if (state.complete && !this.#announced) {
      this.#announced = true;
      this.#host.emit("tickwave-persistence", { id: this.#id, folded: state.folded, total: state.total, complete: true });
    }
    this.#release();
  }

  #recovered(fold: Fold): void {
    for (const m of fold.failing) this.#host.recovered(m);
    fold.failing.clear();
  }

  #takesBack(): void {
    for (const m of this.#said) this.#host.recovered(m);
    this.#said.clear();
  }

  /** Lets `settled` go, unless a refold is waiting to start. */
  #release(): void {
    if (this.#settle !== 0 || this.#due) return;
    for (const w of this.#waiters.splice(0)) w();
  }

  // The key ------------------------------------------------------------------------------------

  /** What the fold of anchor `a` says in place of a count, where it says anything. */
  #instead(anchor: PersistenceAnchor, state: PersistState | null): string | null {
    if (state?.refused) return state.refused;
    if (state?.failed) return tr("the decode failed: {why}", { why: state.failed });
    // A channel this version can't read: an anchor on it has no occurrence.
    if (anchor.by === "edge" && this.#unavailable(anchor.channel)) return unreadableWords(this.#host.nameOf(anchor.channel).shown);
    return state ? state.waiting : this.#before && saidOf(this.#before);
  }

  /** How many the fold of anchor `a` has counted, in words. */
  #counted(state: PersistState | null, a: number): string {
    return keyWords(state?.folded[a] ?? 0, state?.total[a] ?? null, state?.complete ?? false, this.#table!.span !== null);
  }

  #unavailable(name: string): boolean {
    return (this.#host.loaded()?.info.channels ?? []).some((c) => c.name === name && c.kind === "unavailable");
  }

  /** A line an anchor: a swatch a trace of it, shading from one occurrence to all of them, then
   * its words, held as wide as their widest form so the line keeps its place as it counts. In
   * shades (`PersistenceHost.shades`) a count at each end says it, and words that stand in place of
   * a count go where the picture would be until there is one. */
  #renderKey(): void {
    const table = this.#table;
    const p = this.#host.palette();
    if (!table || !p) return;
    const state = this.#shown?.state ?? null;
    const spanned = table.span !== null;
    const shades = this.#host.shades();
    const lines: string[] = [];
    // What sets the key's width: every form of every line, whatever its digits.
    const wide: string[] = [];
    let none = "";
    const items = this.#anchors.anchors.flatMap((anchor, a) => {
      const item = document.createElement("span");
      const folded = state?.folded[a] ?? 0;
      const total = state?.total[a] ?? null;
      const complete = state?.complete ?? false;
      const instead = this.#instead(anchor, state);
      const said = instead ?? this.#counted(state, a);
      lines.push(said);
      if (shades !== null && folded === 0 && (instead !== null || complete || total === 0) && (complete || !this.#plot.image)) {
        none ||= said;
        return [];
      }
      const figures = shades !== null && instead === null;
      if (figures) item.append(Object.assign(document.createElement("span"), { className: "one", textContent: "1" }));
      if (figures && state === null) item.style.visibility = "hidden";
      if (shades === null || figures) item.append(...this.#swatches(a, folded, p, shades));
      // Tabular figures: a number of as many digits takes as much room whatever its digits.
      const most = (n: number) => "9".repeat(String(n).length);
      const top = Number(most(Math.max(folded, total ?? 0)));
      const now = figures ? formatCount(folded) : said;
      const forms = figures ? [now, formatCount(top)] : [said, keyWords(top, top, false, spanned), keyWords(top, top, true, spanned), keyWords(top, null, false, spanned)];
      item.append(held(now, forms, figures ? "counted" : "counted words"));
      if (shades !== null) item.title = said;
      wide.push(...forms.map((f) => f.replace(/\d/g, "9")));
      return [item];
    });
    // A trace on such a channel draws nothing, and has a line of its own.
    for (const t of table.traces) {
      if (!this.#unavailable(t.channel)) continue;
      const said = unavailableWords(this.#host.nameOf(t.channel).shown);
      items.push(Object.assign(document.createElement("span"), { textContent: said }));
      wide.push(said);
      lines.push(said);
    }
    this.#none.textContent = none;
    this.#none.hidden = none === "";
    // A count that goes on moves nothing: each line keeps its place, shown or left off.
    const width = JSON.stringify(wide);
    const kept = width === this.#keyWidth ? [...this.#host.key.children].map((c) => (c as HTMLElement).hidden) : null;
    items.forEach((item, i) => (item.hidden = kept?.[i] ?? false));
    this.#host.key.replaceChildren(...items);
    this.#keyWidth = width;
    if (!kept) this.#host.fitKey();
    // The name says where the fold stands as it starts and as it ends, not each count between,
    // which a screen reader would read out at every image.
    const counting = state !== null && !state.complete && state.refused === null && !state.failed;
    if (!counting || this.#named === null) this.#named = lines;
    this.#label(table);
  }

  #label(table: DeclaredPersistence): void {
    const keys = this.#host.marks
      ? tr("Left and right arrows pan, up and down zoom, Home fits the window around each occurrence; Enter or a click places a cursor, Shift-drag on the plot or drag on the time axis to set A and B, Escape clears them.")
      : tr("Left and right arrows pan, up and down zoom, Home goes back to the window shown first and each analog trace's whole range.");
    this.#host.label(tr("Persistence view of {label}, {named}. {keys}", { label: this.#host.called(table), named: this.#named!.join("; "), keys }));
  }

  /** Swatches of `folded` occurrences for the traces of anchor `a`: one for each look they have, `shades`
   * CSS px wide, or for a key in words, each trace's own. */
  #swatches(a: number, folded: number, p: Palette, shades: number | null, traces = this.#plot.traces): HTMLCanvasElement[] {
    const looks = new Map<string, HTMLCanvasElement>();
    traces.forEach((t, k) => {
      if (this.#anchors.of[k] !== a || this.#unavailable(t.channel)) return;
      const look = shades === null ? String(k) : `${t.colour} ${t.dash?.join(" ")}`;
      if (!looks.has(look)) looks.set(look, this.#swatch(t, folded, p, shades ?? KEY_SWATCH));
    });
    return [...looks.values()];
  }

  /** Trace `t`'s swatch: each column shaded as a pixel a share of `folded` occurrences passed
   * through, from one at its left to all at its right, cut by its dash; empty before any. */
  #swatch(t: PersistTrace, folded: number, p: Palette, width: number): HTMLCanvasElement {
    const d = Math.max(1, globalThis.devicePixelRatio || 1);
    const c = document.createElement("canvas");
    const [w, h] = [Math.round(width * d), Math.round(SWATCH_HEIGHT * d)];
    [c.width, c.height] = [w, h];
    c.style.width = `${width}px`;
    c.style.height = `${SWATCH_HEIGHT}px`;
    c.setAttribute("aria-hidden", "true");
    if (folded === 0) return c;
    const ctx = c.getContext("2d")!;
    const dashes = dashRuns(0, w, t.dash?.map((v) => v * p.lineWeight * d) ?? [], []);
    for (let x = 0; x < w; x++) {
      if (!dashes.some(([a, b]) => x + 0.5 >= a && x + 0.5 < b)) continue;
      const count = Math.max(1, Math.round(folded ** (x / Math.max(1, w - 1))));
      ctx.globalAlpha = shade(count, folded) / 255;
      ctx.fillStyle = t.colour;
      ctx.fillRect(x, 0, 1, h);
    }
    return c;
  }

  // The pointer's reading ----------------------------------------------------------------------

  /** The traces under the pointer, a line each: its time from the anchor and how many of the
   * occurrences passed through the pixel. */
  async #readAt(x: number, y: number): Promise<void> {
    const seq = ++this.#askSeq;
    const px = this.#plot.gridPixel(x, y);
    const fold = this.#fold;
    const persisting = fold?.persisting;
    const l = this.#host.loaded();
    const p = this.#host.palette();
    if (!px || !persisting || !l || !p || this.#shown?.seq !== fold.seq) {
      this.#reading.hidden = true;
      return;
    }
    let got: CountAt[];
    try {
      got = await persisting.at(px.x, px.y);
    } catch {
      return;
    }
    if (seq !== this.#askSeq) return;
    // Another fold's traces may be another table's.
    if (got.length === 0 || this.#fold !== fold) {
      this.#reading.hidden = true;
      return;
    }
    const tick = Math.round(this.#plot.tickAt(x));
    const step = readingStep(l.info);
    this.#reading.replaceChildren(
      ...got.map(({ trace, count, folded }) => {
        const div = document.createElement("div");
        const t = this.#plot.traces[trace];
        const s = document.createElementNS("http://www.w3.org/2000/svg", "svg");
        const len = swatchLength(t.dash, p.lineWeight, KEY_SWATCH);
        s.setAttribute("class", "swatch");
        s.setAttribute("width", String(len));
        s.setAttribute("height", "8");
        const path = document.createElementNS("http://www.w3.org/2000/svg", "line");
        for (const [k, v] of [["x1", "0"], ["y1", "4"], ["x2", String(len)], ["y2", "4"], ["stroke", t.colour], ["stroke-width", String(p.lineWeight)]]) path.setAttribute(k, v);
        if (t.dash) path.setAttribute("stroke-dasharray", t.dash.map((w) => w * p.lineWeight).join(" "));
        s.append(path);
        div.append(s, readingWords(tick, l.info.timebase, step, count, folded));
        return div;
      }),
    );
    this.#reading.hidden = false;
    const box = this.#overlay.getBoundingClientRect();
    const r = this.#reading.getBoundingClientRect();
    const left = x + READING_GAP + r.width > box.width ? x - READING_GAP - r.width : x + READING_GAP;
    const top = Math.min(Math.max(0, y + READING_GAP), Math.max(0, box.height - r.height));
    this.#reading.style.transform = `translate(${Math.round(left)}px, ${Math.round(top)}px)`;
  }

  // Controls -----------------------------------------------------------------------------------

  /** `w` held inside the home window, or for a table a reader sets up, within its reach with the
   * occurrence in sight, and no narrower than the closest zoom. */
  #clamped(w: { start: number; end: number }): { start: number; end: number } {
    const l = this.#plot.layout;
    const [from, to] = this.reach;
    const span = Math.min(to - from, Math.max(l ? leastSpan(l.plotRight - l.plotLeft) : 2, w.end - w.start));
    const [least, most] = this.#laid ? [Math.max(from, 1 - span), Math.min(0, to - span)] : [from, to - span];
    const start = Math.min(Math.max(w.start, least), most);
    return { start, end: start + span };
  }

  /** The view moved: drawn at once from the last image, and folded again once it has settled
   * (`#refoldIn`). */
  #moved(to: { start: number; end: number }, ms: number | null): void {
    if (this.#waits) return;
    this.#atHome = false;
    this.#plot.view = this.#clamped(to);
    this.#plot.invalidate();
    if (this.#laid) this.#host.looked(wholeTicks(this.#plot.view));
    this.#refoldIn(ms);
  }

  /** Folds again `ms` after the last step, or at once with 0, where the grid has moved from the
   * fold's; with null, not yet: a gesture under way. On the fold's own grid, the fold goes on, and
   * `settled` waits for it as before. */
  #refoldIn(ms: number | null): void {
    this.#reading.hidden = true;
    clearTimeout(this.#settle);
    this.#settle = 0;
    if (ms === null) return;
    this.#settle = window.setTimeout(() => {
      this.#settle = 0;
      const f = this.#fold;
      if (!f || f.grid === "" || f.grid !== JSON.stringify(this.#plot.grid())) void this.#start();
      else if (f.ended) this.#release();
    }, ms);
  }

  #zoomBy(factor: number, x: number | null, ms: number | null): void {
    const l = this.#plot.layout;
    if (!l) return;
    const { start, end } = this.#plot.view;
    const at = x === null ? (start + end) / 2 : this.#plot.tickAt(x);
    // No closer than the closest zoom before it is placed about `at`, which then stays put.
    const span = Math.max(leastSpan(l.plotRight - l.plotLeft), (end - start) * factor);
    const f = (at - start) / (end - start);
    this.#moved({ start: at - f * span, end: at - f * span + span }, ms);
  }

  #panBy(ticks: number, ms: number | null): void {
    const { start, end } = this.#plot.view;
    this.#moved({ start: start + ticks, end: end + ticks }, ms);
  }

  /** The home window, and each analog trace's whole range. */
  #fit(): void {
    const l = this.#host.loaded();
    if (this.#set.size > 0 && l) {
      this.#set.clear();
      this.#plot.traces = this.#traces(l, this.#rangesShown());
      this.#layout();
    }
    this.#moved(this.#home(), 0);
    this.#atHome = this.#laid === null;
  }

  /** Places cursor A, or B after it, at `tick`. */
  #placeCursor(tick: number): void {
    const { a } = this.#plot.cursors;
    const first = this.#nextCursor === "a";
    this.#setCursors(first ? { a: tick, b: null } : { a, b: tick });
    this.#nextCursor = first ? "b" : "a";
  }

  #setCursors(to: Cursors): void {
    this.#plot.cursors = { ...to };
    this.#nextCursor = to.a !== null && to.b === null ? "b" : "a";
    this.#plot.invalidate();
  }

  /** Takes A and B away. */
  clearMarks(): void {
    this.#setCursors({ a: null, b: null });
  }

  #tickIn(x: number): number {
    const l = this.#plot.layout!;
    return Math.round(this.#plot.tickAt(Math.max(l.plotLeft, Math.min(l.plotRight, x))));
  }

  /** The pointer took hold of cursor `which` by its flag, moved with it, and let it go: whether it
   * had moved. */
  grab(which: Which, e: PointerEvent): void {
    const { x, y } = this.#local(e);
    const at = this.#plot.cursors[which];
    const l = this.#plot.layout;
    if (at === null || !l) return;
    const rule = Math.max(l.plotLeft, Math.min(l.plotRight, this.#plot.xAt(at)));
    this.#drag = { id: e.pointerId, x, y, sets: false, held: { which, off: x - rule }, view: { ...this.#plot.view }, was: { ...this.#plot.cursors }, moved: false };
  }

  drag(e: PointerEvent): void {
    const d = this.#drag;
    const { x, y } = this.#local(e);
    if (!d || d.id !== e.pointerId || (!d.moved && Math.hypot(x - d.x, y - d.y) < DRAG_PX)) return;
    // Escape in the plot puts it back.
    if (!d.moved) this.#host.plotBox.focus({ preventScroll: true });
    d.moved = true;
    this.#reading.hidden = true;
    if (d.held) this.#setCursors({ ...this.#plot.cursors, [d.held.which]: this.#tickIn(x - d.held.off) });
  }

  drop(e: PointerEvent): boolean {
    const d = this.#drag;
    if (d?.id !== e.pointerId) return true;
    this.#drag = null;
    if (d.moved && e.type === "pointercancel") this.#setCursors(d.was);
    return d.moved;
  }

  /** Puts cursor `which` at `tick` and brings it into sight, or says how far the window goes. */
  put(which: Which, tick: number): string | null {
    const l = this.#host.loaded();
    if (!l) return null;
    const [from, to] = this.reach;
    if (tick < from || tick > to) {
      const time = (t: number) => formatInterval(Math.round(t), l.info.timebase, readingStep(l.info));
      return tr("This view goes from {from} to {to}", { from: time(from), to: time(to) });
    }
    this.#setCursors({ ...this.#plot.cursors, [which]: tick });
    const { start, end } = this.#plot.view;
    if (tick < start || tick > end) this.#panBy(tick - (start + end) / 2, 0);
    return null;
  }

  // The value scale ------------------------------------------------------------------------------

  /** The analog row's traces, by place in the table, each one's range and limits; null where the
   * table has no analog row or before its ranges are known. */
  #rowTraces(): { ks: readonly number[]; ranges: ValueRange[]; limits: ScaleLimits[] } | null {
    const row = this.#plot.rows.find((r) => "analog" in r);
    if (!row || !("analog" in row)) return null;
    const ranges = row.analog.map((k) => this.#plot.traces[k]?.range ?? null);
    const limits = row.analog.map((k) => this.#limits[k] ?? null);
    if (ranges.some((r) => r === null) || limits.some((m) => m === null)) return null;
    return { ks: row.analog, ranges: ranges as ValueRange[], limits: limits as ScaleLimits[] };
  }

  /** Gives the analog row's traces `to`, in the row's order, each within its limits, or with null
   * their whole ranges; drawn at once over the last image and folded again as `#refoldIn` says. */
  #setRanges(to: readonly ValueRange[] | null, ms: number | null): void {
    const t = this.#rowTraces();
    const l = this.#host.loaded();
    if (!t || !l) return;
    this.#set.clear();
    if (to) t.ks.forEach((k, i) => this.#set.set(this.#table!.traces[k].channel, clampRange(to[i], t.limits[i])));
    this.#plot.traces = this.#traces(l, this.#rangesShown());
    this.#layout();
    this.#plot.invalidate();
    this.#refoldIn(ms);
  }

  /** Fits the analog row's traces to the values they took over the window in the fold shown
   * (`PersistState`'s `shown`), as an overlaid row's fit takes what its window shows: under a
   * shared scale every trace to all of them. A trace with none keeps its range. */
  #fitScale(): void {
    const t = this.#rowTraces();
    const shown = this.#shown?.state.shown;
    if (!t || !shown) return;
    const fits = overlayRanges(this.#plot.scale, t.ks.map((k) => (shown[k] ? { lo: shown[k]![0], hi: shown[k]![1] } : null)));
    this.#setRanges(t.ranges.map((r, i) => (fits[i] && fitRange(fits[i]!.lo, fits[i]!.hi, t.limits[i])) || r), 0);
  }

  /** The scale over the analog row's names column, where it has one, and what it says it shows:
   * under a shared scale the row's range, each trace's by its name otherwise. */
  #placeScale(): void {
    const s = this.#scale;
    const l = this.#plot.layout;
    const r = l?.rows.find((row) => !row.digital);
    const t = this.#rowTraces();
    if (!l || !r || !t) {
      if (this.#host.root.activeElement === s) this.#host.plotBox.focus();
      s.hidden = true;
      return;
    }
    s.hidden = false;
    const line = this.#plot.figures(r);
    s.classList.toggle("line", line !== null);
    s.style.top = `${line ? line.y - FINGER_PX / 2 : r.top}px`;
    s.style.height = `${line ? FINGER_PX : r.height}px`;
    s.style.width = `${line ? Math.max(FINGER_PX, line.width + 14) : l.plotLeft}px`;
    s.style.left = line ? "auto" : "";
    s.style.right = line ? "0" : "";
    const said = (k: number) => {
      const trace = this.#plot.traces[k];
      return trace.range && trace.unit !== null ? formatMarksSaid(trace.range.hi, trace.range.lo, trace.range.place, trace.unit) : "";
    };
    const whole = (k: number) => this.#host.nameOf(this.#plot.traces[k].channel).whole;
    const names = (this.#plot.head === null ? this.#table?.label : null) ?? t.ks.map(whole).join(" / ");
    const says = this.#plot.scale === "shared" ? said(t.ks[0]) : t.ks.map((k) => `${whole(k)} ${said(k)}`).join(", ");
    const keys = tr("Up and down move it, plus and minus zoom it, Enter fits it to what the fold shows, Home shows the whole range.");
    s.setAttribute("aria-label", says ? `${tr("Scale of {name}, {marks}.", { name: names, marks: says })} ${keys}` : `${tr("Scale of {scale}.", { scale: names })} ${keys}`);
  }

  /** The analog row's value scale, as an overlaid row's on the timeline (`valueScale`): its values
   * fit to what the fold shows. A gesture folds again once it ends, a wheel or key step once the
   * steps settle. */
  #makeScale(): HTMLElement {
    const s = valueScale({
      place: () => this.#plot.layout?.rows.find((r) => !r.digital) ?? null,
      inset: INSET,
      traces: () => this.#rowTraces(),
      boxTop: () => this.#overlay.getBoundingClientRect().top,
      wheelZooms: () => this.#wheelZooms || this.#host.wheelAtOnce(),
      frozen: () => false,
      pressed: () => (this.#reading.hidden = true),
      set: (ranges, step) => this.#setRanges(ranges, step === "gesture" ? null : step === "step" ? SETTLE_MS : 0),
      ended: () => this.#refoldIn(0),
      fit: () => this.#fitScale(),
      tapped: () => (this.#plot.over ? () => (this.#set.size > 0 ? this.#setRanges(null, 0) : this.#fitScale()) : null),
    });
    s.hidden = true;
    return s;
  }

  #local(e: PointerEvent | WheelEvent): { x: number; y: number } {
    const r = this.#overlay.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  }

  /** The timeline's gestures, on the persistence view's own window: none reaches the timeline. */
  #listen(): void {
    const o = this.#overlay;
    o.addEventListener("pointerdown", (e) => this.#press(e));
    o.addEventListener("pointermove", (e) => this.#move(e));
    const lift = (e: PointerEvent) => this.#lift(e);
    o.addEventListener("pointerup", lift);
    o.addEventListener("pointercancel", lift);
    o.addEventListener("pointerleave", () => {
      this.#wheelZooms = false;
      this.#pointer = null;
      this.#askSeq++;
      this.#reading.hidden = true;
    });
    o.addEventListener("dblclick", (e) => e.stopPropagation());
    o.addEventListener("wheel", (e) => this.#wheel(e), { passive: false });
  }

  /** The cursor a press at `p` takes hold of, as the timeline's do. */
  #cursorAt(p: { x: number; y: number }, finger: boolean): Which | null {
    const l = this.#plot.layout;
    return l && this.#host.marks ? heldAt(this.#plot, l, flagsOf(this.#plot, l, null), p.x, p.y, finger) : null;
  }

  #press(e: PointerEvent): void {
    e.stopPropagation();
    const l = this.#plot.layout;
    if (e.button !== 0 || !l) return;
    this.#wheelZooms ||= e.pointerType !== "touch";
    const p = this.#local(e);
    this.#pointers.set(e.pointerId, p);
    this.#overlay.setPointerCapture(e.pointerId);
    if (this.#pointers.size === 2) {
      if (this.#drag?.moved) this.#setCursors(this.#drag.was);
      this.#drag = null;
      const [a, b] = [...this.#pointers.values()];
      this.#pinch = { distance: Math.abs(a.x - b.x) || 1, mid: (a.x + b.x) / 2, view: { ...this.#plot.view } };
      return;
    }
    const hit = this.#plot.hit(p.x, p.y);
    const inPlot = p.x >= l.plotLeft && p.x <= l.plotRight;
    // A drag on the axis, or with Shift on the plot, sets A and B; where the host has no cursors,
    // nothing does.
    const shifted = e.shiftKey && inPlot && hit.area !== "axis";
    const which = shifted ? null : this.#cursorAt(p, e.pointerType === "touch");
    const held = which && { which, off: p.x - this.#plot.xAt(this.#plot.cursors[which]!) };
    const sets = this.#host.marks && !held && (shifted || (hit.area === "axis" && inPlot));
    this.#drag = { id: e.pointerId, x: p.x, y: p.y, sets, held, view: { ...this.#plot.view }, was: { ...this.#plot.cursors }, moved: false };
  }

  #move(e: PointerEvent): void {
    e.stopPropagation();
    const p = this.#local(e);
    if (this.#pointers.has(e.pointerId)) this.#pointers.set(e.pointerId, p);
    const l = this.#plot.layout;
    if (!l) return;
    if (this.#pinch && this.#pointers.size === 2) {
      const pinch = this.#pinch;
      const [a, b] = [...this.#pointers.values()];
      const distance = Math.abs(a.x - b.x) || 1;
      const span = ((pinch.view.end - pinch.view.start) * pinch.distance) / distance;
      const f = (pinch.mid - l.plotLeft) / (l.plotRight - l.plotLeft);
      const anchor = pinch.view.start + f * (pinch.view.end - pinch.view.start);
      const g = ((a.x + b.x) / 2 - l.plotLeft) / (l.plotRight - l.plotLeft);
      this.#moved({ start: anchor - g * span, end: anchor - g * span + span }, null);
      return;
    }
    const d = this.#drag;
    if (d && d.id === e.pointerId) {
      if (d.held) this.drag(e);
      else if (d.moved || Math.hypot(p.x - d.x, p.y - d.y) >= DRAG_PX) this.#dragged(d, p.x, l);
      return;
    }
    if (e.pointerType !== "mouse" && e.pointerType !== "pen") return;
    const on = this.#cursorAt(p, false);
    this.#overlay.style.cursor = on ? "ew-resize" : this.#host.marks && this.#plot.hit(p.x, p.y).area === "axis" ? "col-resize" : "";
    this.#pointer = p;
    void this.#readAt(p.x, p.y);
  }

  /** The pointer is at `x` in drag `d`, which moves the window, or sets A and B. */
  #dragged(d: Drag, x: number, l: { readonly plotLeft: number; readonly plotRight: number }): void {
    d.moved = true;
    this.#reading.hidden = true;
    if (d.sets) {
      const [a, b] = [this.#tickIn(d.x), this.#tickIn(x)];
      this.#setCursors({ a, b: a === b ? null : b });
      return;
    }
    this.#overlay.classList.add("panning");
    const per = (d.view.end - d.view.start) / (l.plotRight - l.plotLeft);
    this.#moved({ start: d.view.start - (x - d.x) * per, end: d.view.end - (x - d.x) * per }, null);
  }

  #lift(e: PointerEvent): void {
    e.stopPropagation();
    this.#pointers.delete(e.pointerId);
    const pinched = this.#pinch !== null;
    if (this.#pointers.size < 2) this.#pinch = null;
    if (pinched && this.#pointers.size === 0) this.#refoldIn(0);
    const d = this.#drag;
    if (!d || d.id !== e.pointerId) return;
    this.#overlay.classList.remove("panning");
    if (d.held && this.drop(e)) return;
    this.#drag = null;
    const { a, b } = this.#plot.cursors;
    const marks = d.sets || d.held !== null;
    if (d.moved) {
      if (!marks) this.#refoldIn(0);
      // One that came back to where it began sets nothing.
      else if (e.type === "pointercancel" || a === null || b === null) this.#setCursors(d.was);
      return;
    }
    if (e.type === "pointercancel" || !this.#host.marks) return;
    const p = this.#local(e);
    const l = this.#plot.layout!;
    if (p.x >= l.plotLeft && p.x <= l.plotRight && p.y > l.axisTop + AXIS_HEIGHT && p.y < l.reach[1]) {
      this.#placeCursor(this.#tickIn(p.x));
      if (e.pointerType === "touch") this.#host.tapped(this.#nextCursor === "b");
    }
  }

  #wheel(e: WheelEvent): void {
    e.stopPropagation();
    const l = this.#plot.layout;
    if (!l) return;
    const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? l.width : 1;
    const [dx, dy] = [e.deltaX * unit, e.deltaY * unit];
    const plain = this.#wheelZooms || (this.#host.wheelAtOnce() && this.#local(e).x >= l.plotLeft);
    if (e.ctrlKey || e.metaKey || (plain && !e.shiftKey && Math.abs(dy) >= Math.abs(dx))) {
      e.preventDefault();
      this.#zoomBy(Math.exp(dy * 0.004), this.#local(e).x, SETTLE_MS);
      return;
    }
    if (e.shiftKey || Math.abs(dx) > Math.abs(dy)) {
      e.preventDefault();
      this.#panBy((Math.abs(dx) > Math.abs(dy) ? dx : dy) * this.#plot.perPx, SETTLE_MS);
      return;
    }
    this.#host.hint();
  }
}
