// A view's or an inset's persistence view (ANNOTATIONS.md, "Persistence"): the table its
// `persistence` attribute names, drawn in the plot's box over the timeline, which it puts aside as
// it was. The fold runs in the decode worker. This side lays the rows out, sends the grid and the
// colours, draws each image the worker sends, and gives the key, the pointer's reading, the
// cursors' and the selection's readout, the zoom and pan inside the table's window, and the analog
// row's value scale.

import type { DeclaredPersistence, PersistenceAnchor, Resolved } from "../annotations.ts";
import { Persisting, type FoldPush } from "../decode/client.ts";
import type { CountAt, PersistGiven, PersistLook, PersistState } from "../decode/protocol.ts";
import { decodeTarget, withTail, type ViewDecode } from "../decode/tracks.ts";
import { rgba, type Palette } from "../palette.ts";
import { anchorsOf, keyWords, places, readingWords, readoutWords, rows, shade, tableLabel, unavailableWords, unreadableWords } from "../persistence.ts";
import { formatCount, formatMarksSaid } from "../readouts.ts";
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
import { onColours } from "../render/canvas.ts";
import { INSET, PersistencePlot, type PersistTrace } from "../render/persistence.ts";
import { KEY_SWATCH, leastSpan } from "../render/plot.ts";
import { clampRange, edgePlace, fitRange, type Rounded, type ScaleLimits, type ValueRange } from "../render/scale.ts";
import { named, readingStep } from "../source.ts";
import { browserKey } from "../keys.ts";
import { DRAG_PX, TAP_AGAIN, type Loaded } from "./base.ts";
import { held, lineOf } from "./dom.ts";
import { wholeMarks, wholeTicks, type Showing } from "./showing.ts";
import { valueScale } from "./value-scale.ts";

export const PERSISTENCE_CSS = `
/* Over the plot's box, which keeps the timeline's height; the timeline's own parts stay where they
   are, hidden, and none of them takes the focus. Nothing in it is selectable: a double click would
   select what a press and drag then carries off as the browser's own drag, cancelling the gesture. */
.persistence { position: absolute; inset: 0; z-index: 2; background: var(--surface, Canvas); touch-action: pan-y; user-select: none; -webkit-user-select: none; }
.persistence.panning { cursor: grabbing; }
.plot.persisting { overflow: hidden; }
.plot.persisting > :not(.persistence, .hint) { visibility: hidden; }
.plot.persisting > .hint { z-index: 3; }
/* Its readout stands in the place of what adds a row. */
.viewer.persisting :is(.shelf, .further, .add-row) { display: none; }
.key .counted { font-variant-numeric: tabular-nums; }
.key .held { display: inline-grid; justify-items: start; }
.key .held > span { grid-area: 1 / 1; }
.key .held > .widest { visibility: hidden; }
.key canvas { display: inline-block; vertical-align: middle; margin-right: 5px; }
`;

/** What the persistence view needs of the view or inset it draws in. */
export interface PersistenceHost {
  readonly root: ShadowRoot;
  readonly plotBox: HTMLElement;
  readonly viewer: HTMLElement;
  readonly key: HTMLElement;
  /** Whether the key says its counts without their words, for a place that has little room. */
  readonly brief: boolean;
  /** What the readout of the cursors and the selection stands after, and its least height, CSS px;
   * null where the host has none, and no cursors or selection either. */
  readout(): { readonly after: HTMLElement; readonly height: number } | null;
  /** The height the plot's box keeps while a table shows, CSS px; null keeps the height the rows
   * first lay out at, each its kind's own. */
  height(): number | null;
  /** Whether the page gives the plot's box its height: a table then follows it. */
  given(): boolean;
  /** The window a table shows first and fits to, inside which it zooms and pans: `around`, or
   * the host's part of it for a plot `width` CSS px wide. */
  home(around: { start: number; end: number }, width: number): { start: number; end: number };
  loaded(): Loaded | null;
  palette(): Palette | null;
  /** The recording's annotations whole: a bundle's every part read. */
  annotations(): Promise<Resolved>;
  decode(): ViewDecode | null;
  /** Whether the view shows a channel moved or trimmed, as it shapes a capture: a fold refuses
   * then. */
  shaped(): boolean;
  shownName(channel: string): string;
  /** The table's key says something of another width: the host fits it to its place. */
  fitKey(): void;
  /** The table has folded `n` occurrences, of `total` where that is known, and all where `done`. */
  counted(n: number, total: number | null, done: boolean): void;
  /** The least its names column takes, CSS px. */
  column(): number;
  /** The timeline's key, back in its place. */
  timelineKey(): void;
  /** The table is laid out, or has gone: its edges may be others. */
  laid(): void;
  /** What the plot is, for its accessible name; null gives it back to the timeline. */
  label(said: string | null): void;
  /** Whether the plain wheel zooms with no press first. */
  wheelAtOnce(): boolean;
  /** Says how the wheel zooms, as the timeline does. */
  hint(): void;
  emit(name: string, detail: unknown): void;
  fail(e: unknown): void;
  /** A problem `fail` told of has gone. */
  recovered(message: string): void;
}

/** After the last wheel step, how long a zoom or a pan waits before it folds again, ms: as an
 * ease's step. */
const SETTLE_MS = 150;
/** A key's swatch's height, CSS px. */
const SWATCH_HEIGHT = 8;
/** The swatch's width between the counts at its ends. */
const BRIEF_SWATCH = 64;
/** The pointer's reading, off the pointer. */
const READING_GAP = 12;

/** A fold under way: its own number, its grid, the window and pixel ratio it folds at, and where it
 * stands. */
interface Fold {
  readonly seq: number;
  grid: string;
  window: { readonly start: number; readonly end: number };
  ratio: number;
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

export class PersistenceView {
  readonly #host: PersistenceHost;
  readonly #overlay: HTMLElement;
  readonly #reading: HTMLElement;
  readonly #readout: HTMLElement;
  /** The analog row's value scale, over its names column, while the table has one. */
  readonly #scale: HTMLElement;
  readonly #plot: PersistencePlot;
  #id: string | null = null;
  /** The recording and sidecar the table was read from: another reads it again. */
  #of: Resolved | null = null;
  #src = "";
  #table: DeclaredPersistence | null = null;
  #anchors: { anchors: PersistenceAnchor[]; of: number[] } = { anchors: [], of: [] };
  #fold: Fold | null = null;
  #seq = 0;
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
  #drag: { id: number; x: number; y: number; area: "row" | "axis" | "none"; selects: boolean; view: { start: number; end: number }; moved: boolean } | null = null;
  #pointers = new Map<number, { x: number; y: number }>();
  #pinch: { distance: number; mid: number; view: { start: number; end: number } } | null = null;
  #wheelZooms = false;
  #nextCursor: "a" | "b" = "a";
  /** Cursor A was placed by a tap: its line says the next tap places B, until B is placed. */
  #tapped = false;
  #pointer: { x: number; y: number } | null = null;
  #askSeq = 0;
  /** Problems said once a table: a refusal, a failed walk. */
  #said = new Set<string>();
  /** What the key says before the table's first fold has sent anything: what it waits for. */
  #before: string | null = null;
  /** The key's lines as the plot's name says them: as a fold starts, and again as it ends. */
  #named: string[] | null = null;
  /** What sets the key's width, as the host last fitted it; null while the timeline's key shows. */
  #keyWidth: string | null = null;
  /** The traces' looks the fold shades in, as sent: fonts that load send none again. */
  #sent = "";
  /** Whether the host has a readout, and so cursors and a selection. */
  #marks = true;
  /** Whether the view shows its home window (`PersistenceHost.home`), which it follows as the
   * plot's width changes. */
  #atHome = true;
  /** By each trace's place in the table: an analog trace's whole range, its scale's limits, and
   * the resolution its marks go by, under the table's scale (overlay.ts); null for a digital one. */
  #wholes: (Rounded | null)[] = [];
  #limits: (ScaleLimits | null)[] = [];
  #marksBy: (number | null)[] = [];
  /** The ranges the reader gave the analog row's traces, by place in the table; null shows each
   * its whole range. */
  #set: (ValueRange | null)[] | null = null;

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
    this.#overlay.append(canvas, this.#scale, this.#reading);
    // Both join the view's shadow root while a table shows, and leave it with the table: a view
    // without one holds what it held before.
    this.#readout = Object.assign(document.createElement("div"), { className: "readout persist" });
    this.#readout.setAttribute("part", "readout");
    this.#readout.setAttribute("aria-live", "polite");
    this.#plot = new PersistencePlot(canvas, 12);
    this.#listen();
  }

  /** The table shown; null while the timeline is. */
  get id(): string | null {
    return this.#id;
  }

  /** The edges of the plot of the table shown, CSS px; null while the timeline is. */
  get edges(): { readonly plotLeft: number; readonly plotRight: number } | null {
    return this.#id === null ? null : this.#plot.layout;
  }

  /** What the table shown shows, its times in ticks from each occurrence; null while the timeline
   * is. */
  get showing(): Showing["persistence"] {
    if (this.#id === null) return null;
    const { view, selection, cursors } = this.#plot;
    return { id: this.#id, label: this.#table?.label ?? null, window: wholeTicks(view), selection: selection && wholeTicks(selection), cursors: wholeMarks(cursors) };
  }

  /** Shows the table `id` names, or with null the timeline as it was. An id the sidecar doesn't
   * have, or a table it leaves out, says so and leaves the timeline shown. */
  sync(id: string | null, annotated: boolean): void {
    const l = this.#host.loaded();
    if (id === null) {
      this.#leave();
      return;
    }
    if (!l || !annotated) return;
    if (id === this.#id && l.annotations === this.#of && l.src.href === this.#src) {
      if (this.#letGo) void this.#start();
      return;
    }
    const table = l.annotations.declared.persistences.find((t) => t.id === id) ?? null;
    if (table && this.#table && id === this.#id && l.src.href === this.#src && JSON.stringify(table) === JSON.stringify(this.#table)) {
      this.#of = l.annotations;
      if (this.#letGo) void this.#start();
      return;
    }
    this.#of = l.annotations;
    this.#src = l.src.href;
    if (!table) {
      this.#leave();
      const left = l.annotations.errors.find((e) => e.startsWith("persistence ") && e.includes(` (${JSON.stringify(id)}): `));
      // A table left out was named among the sidecar's problems as it loaded.
      if (left) this.#host.emit("tickwave-error", { message: left, error: new Error(left) });
      else this.#host.fail(new Error(`persistence ${JSON.stringify(id)}: the sidecar has no [[persistence]] table ${JSON.stringify(id)}`));
      return;
    }
    this.#enter(id, table, l);
  }

  /** The plot as it stands over `colours` (`onColours`): the pointer adds nothing to its canvas. */
  picture(colours: readonly string[]): HTMLCanvasElement {
    return onColours(this.#plot.canvas, colours);
  }

  /** Resolves once the fold shown, and any refold a move has asked for, can go no further; at once
   * with none. */
  settled(): Promise<void> {
    if (this.#id === null || (this.#settle === 0 && (this.#fold?.ended ?? true))) return Promise.resolve();
    return new Promise((resolve) => this.#waiters.push(resolve));
  }

  /** The host reads another recording or sidecar: the fold stops, its image goes and the key counts
   * none, and the table comes again from the new recording once its sidecar is in (`sync`). The
   * box keeps its place, so nothing under it moves meanwhile. */
  reload(): void {
    if (this.#id === null) return;
    this.#stopFold();
    clearTimeout(this.#settle);
    this.#settle = 0;
    this.#of = null;
    this.#src = "";
    this.#shown = null;
    this.#plot.image?.bitmap.close();
    this.#plot.image = null;
    this.#plot.invalidate();
    this.#before = null;
    this.#named = null;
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
    if (!f || f.grid === "" || f.grid === JSON.stringify(this.#plot.grid())) return;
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
        if (!this.#marks) return false;
        const middle = Math.round((v.start + v.end) / 2);
        if (e.shiftKey && this.#plot.cursors.a !== null) this.#nextCursor = "b";
        this.#placeCursor(middle);
        break;
      }
      case "Escape":
        if (!this.#marks) return false;
        this.#clearMarks();
        break;
      default:
        return false;
    }
    e.preventDefault();
    return true;
  }

  #enter(id: string, table: DeclaredPersistence, l: Loaded): void {
    const box = this.#host.plotBox;
    if (this.#id === null) {
      // The box keeps its height for as long as a table is shown (`#layout`).
      const height = this.#host.height();
      this.#follows = this.#host.given();
      if (height !== null && !this.#follows) box.style.height = `${height}px`;
      const before = this.#host.readout();
      this.#marks = before !== null;
      if (before) {
        this.#readout.style.minHeight = `${before.height}px`;
        before.after.after(this.#readout);
      }
      box.classList.add("persisting");
      this.#host.viewer.classList.add("persisting");
      box.append(this.#overlay);
      this.#overlay.hidden = false;
    }
    this.#id = id;
    this.#table = table;
    this.#announced = false;
    this.#before = null;
    this.#named = null;
    this.#said.clear();
    this.#anchors = anchorsOf(table);
    this.#stopFold();
    this.#shown = null;
    this.#plot.image?.bitmap.close();
    this.#plot.image = null;
    this.#plot.palette = this.#host.palette();
    const digital = table.traces.map((t) => this.#kindOf(l, t.channel) === "digital");
    const unavailable = table.traces.map((t) => this.#kindOf(l, t.channel) === "unavailable");
    this.#plot.rows = rows(digital, unavailable);
    this.#plot.scale = table.scale ?? "shared";
    const analog = table.traces.filter((_, k) => !digital[k] && !unavailable[k]);
    this.#plot.label = table.label ?? analog.map((t) => this.#host.shownName(t.channel)).join(" / ");
    this.#plot.timebase = l.info.timebase;
    this.#plot.around = { start: table.around[0], end: table.around[1] };
    this.#plot.view = { ...this.#plot.around };
    this.#atHome = true;
    this.#plot.cursors = { a: null, b: null };
    this.#plot.selection = null;
    this.#wholes = table.traces.map(() => null);
    this.#limits = table.traces.map(() => null);
    this.#marksBy = table.traces.map(() => null);
    this.#set = null;
    this.#plot.traces = this.#traces(l, this.#wholes);
    this.#nextCursor = "a";
    this.#renderReadout();
    this.#layout();
    this.#renderKey();
    void this.#start(true);
  }

  #leave(): void {
    if (this.#id === null) return;
    this.#stopFold();
    clearTimeout(this.#settle);
    this.#settle = 0;
    this.#id = null;
    this.#table = null;
    this.#of = null;
    this.#shown = null;
    this.#plot.image?.bitmap.close();
    this.#plot.image = null;
    this.#overlay.hidden = true;
    this.#reading.hidden = true;
    this.#overlay.remove();
    this.#readout.remove();
    const box = this.#host.plotBox;
    box.style.height = box.style.minHeight = "";
    box.classList.remove("persisting");
    this.#host.viewer.classList.remove("persisting");
    this.#readout.replaceChildren();
    this.#readout.style.minHeight = "";
    this.#keyWidth = null;
    this.#host.timelineKey();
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
  #traces(l: Loaded, ranges: readonly (PersistTrace["range"] | null)[]): PersistTrace[] {
    const table = this.#table!;
    const p = this.#host.palette();
    const placed = places(table.traces.map((t) => this.#kindOf(l, t.channel) === "digital"));
    const placeOf = (k: number) => placed[k];
    return table.traces.map((t, k) => {
      const c = l.info.channels.find((ch) => ch.name === t.channel);
      return {
        name: this.#host.shownName(t.channel),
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

  /** The analog traces' whole ranges, from each channel's least and greatest values, and their
   * scales' limits, under the table's scale, as the timeline's overlaid row takes them. */
  async #measureWholes(l: Loaded): Promise<{ wholes: (Rounded | null)[]; limits: (ScaleLimits | null)[]; marksBy: (number | null)[] }> {
    const table = this.#table!;
    const raws = await Promise.all(
      table.traces.map(async (t): Promise<ValueRange | null> => {
        const index = l.info.channels.findIndex((c) => c.name === t.channel);
        if (index < 0 || l.info.channels[index].kind !== "analog") return null;
        const ov = await l.source.overview(index, 0, l.info.length, Infinity);
        const [mins, maxes] = ov?.kind === "analog" ? [ov.min, ov.max] : await l.source.samples(index, 0, l.info.length).then((s) => [s.values, s.values]);
        let [lo, hi] = [Infinity, -Infinity];
        for (const v of mins) if (v < lo) lo = v;
        for (const v of maxes) if (v > hi) hi = v;
        return { lo, hi };
      }),
    );
    const resolution = (name: string) => {
      const c = l.info.channels.find((ch) => ch.name === name);
      return c?.kind === "analog" && c.resolution ? c.resolution : null;
    };
    const scale = table.scale ?? "shared";
    const out = { wholes: table.traces.map((): Rounded | null => null), limits: table.traces.map((): ScaleLimits | null => null), marksBy: table.traces.map((): number | null => null) };
    for (const r of this.#plot.rows) {
      if (!("analog" in r)) continue;
      const own = r.analog.map((k) => resolution(table.traces[k].channel));
      const got = wholes(scale, r.analog.map((k) => raws[k]), own);
      const limits = overlayLimits(scale, got, own);
      const by = overlayResolutions(scale, own);
      r.analog.forEach((k, i) => {
        out.wholes[k] = got[i] ?? null;
        out.limits[k] = limits[i] ?? null;
        out.marksBy[k] = by[i] ?? null;
      });
    }
    return out;
  }

  /** Each trace's range as the plot marks it: the reader's, its edges at a place finer than its
   * marks' would be (`edgePlace`), else its whole. */
  #rangesShown(): (Rounded | null)[] {
    return this.#wholes.map((whole, k) => {
      const set = this.#set?.[k];
      const place = set ? edgePlace(set, this.#marksBy[k]) : null;
      return set && place !== null ? { lo: set.lo, hi: set.hi, place } : whole;
    });
  }

  /** Whether the box has the height the page gives it, rather than one it keeps. */
  #follows = false;

  /** Lays the plot out in the box at its kept height or the page's, or with none yet, at the rows'
   * own, which the box keeps from then on. */
  #layout(): void {
    const box = this.#host.plotBox;
    if (this.#follows) box.style.minHeight = "";
    const kept = this.#follows ? box.getBoundingClientRect().height : parseFloat(box.style.height);
    this.#plot.column = this.#host.column();
    // Whole pixels, as the layout's own height is: rounded up past the box, it wouldn't fit it.
    let l = this.#plot.resize(box.clientWidth, Number.isFinite(kept) ? Math.floor(kept) : null);
    // The box keeps its height, but for a table it can't hold, which it grows to.
    if (Number.isFinite(kept) && l.height > kept) l = this.#plot.resize(box.clientWidth, null);
    if (!Number.isFinite(kept) || l.height > kept) box.style[this.#follows ? "minHeight" : "height"] = `${l.height}px`;
    this.#plot.view = this.#atHome ? this.#home() : this.#clamped(this.#plot.view);
    this.#placeScale();
    this.#host.laid();
  }

  /** The window the table shows first and fits to, inside `around` (`PersistenceHost.home`). */
  #home(): { start: number; end: number } {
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

  /** Starts a fold of the view, in place of the one under way, whose image stays until the new one
   * has folded as many occurrences or completes. With `fresh`, the table's first. */
  async #start(fresh = false): Promise<void> {
    const table = this.#table;
    const l = this.#host.loaded();
    const p = this.#host.palette();
    clearTimeout(this.#settle);
    this.#settle = 0;
    this.#letGo = false;
    if (!table || !l || !p || !this.#plot.layout) {
      this.#release();
      return;
    }
    this.#stopFold();
    const seq = ++this.#seq;
    const shaped = this.#host.shaped();
    const fold: Fold = { seq, grid: "", window: { start: 0, end: 0 }, ratio: this.#plot.ratio, persisting: null, state: null, ended: false, shaped, recipe: null, failing: new Set(), stop: new AbortController() };
    this.#fold = fold;
    const stale = () => this.#fold !== fold;
    try {
      const target = decodeTarget(l.src);
      if (!target) throw new Error(`persistence ${JSON.stringify(table.id)}: a persistence view folds a .tickwave recording`);
      if (fresh && this.#plot.rows.some((r) => "analog" in r)) {
        const measured = await this.#measureWholes(l);
        if (stale()) return;
        ({ wholes: this.#wholes, limits: this.#limits, marksBy: this.#marksBy } = measured);
        this.#plot.traces = this.#traces(l, this.#rangesShown());
        this.#layout();
      }
      const needs = table.span?.by === "annotation" || table.paint !== null || this.#anchors.anchors.some((a) => a.by === "kind");
      // In the words the worker's key gives while it waits (`persistence::waiting_words`).
      const waits = (said: string) => {
        if (!fresh) return;
        this.#before = said;
        this.#renderKey();
      };
      if (needs && l.annotations.partial) waits("reading the annotations");
      const annotations = needs ? await this.#host.annotations() : l.annotations;
      if (stale()) return;
      const alias = table.span?.by === "annotation" && !annotations.byId.has(table.span.id);
      const decoded = this.#anchors.anchors.some((a) => a.by === "decoded") || alias || (table.paint !== null && l.annotations.decode.analyses.length > 0);
      const vd = decoded ? this.#host.decode() : null;
      if (vd && !vd.bound) waits("waiting for the decode");
      const bound = vd ? await vd.ready.catch(() => null) : null;
      if (stale()) return;
      const decoding = bound ? vd!.decoding : null;
      if (decoding) fold.recipe = vd!.analyses?.recipe ?? "";
      const grid = this.#plot.grid();
      fold.grid = JSON.stringify(grid);
      fold.window = { start: grid.window[0], end: grid.window[1] };
      fold.ratio = this.#plot.ratio;
      const given = { ...this.#given(table, annotations, decoding !== null), shaped };
      const located = await withTail(target);
      if (stale()) return;
      // Before the worker's first push, which can say it completed.
      const n = this.#anchors.anchors.length;
      if (fresh) this.#host.emit("tickwave-persistence", { id: table.id, folded: Array(n).fill(0), total: Array(n).fill(null), complete: false });
      const looks = this.#colours();
      this.#sent = JSON.stringify(looks);
      const persisting = await Persisting.start(located, table, grid, looks, given, decoding, (push) => this.#pushed(fold, push), { signal: fold.stop.signal });
      if (stale()) {
        void persisting.stop();
        return;
      }
      fold.persisting = persisting;
    } catch (e) {
      if (stale()) return;
      fold.ended = true;
      this.#host.fail(e);
      this.#release();
    }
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
        this.#release();
      }
      return;
    }
    const { bitmap, ...state } = push;
    fold.state = state;
    const folded = state.folded.reduce((a, b) => a + b, 0);
    const ends = state.complete || state.refused !== null;
    const shown = this.#shown;
    if (!shown || shown.seq === fold.seq || folded >= shown.folded || ends) {
      this.#shown = { seq: fold.seq, folded, state };
      if (bitmap) {
        this.#plot.image?.bitmap.close();
        this.#plot.image = { bitmap, window: fold.window, ratio: fold.ratio };
      }
      this.#plot.invalidate();
      this.#renderKey();
      const at = this.#pointer;
      if (at && !this.#drag) void this.#readAt(at.x, at.y);
    } else bitmap?.close();
    for (const why of [state.refused, state.failed && `the decode failed: ${state.failed}`]) {
      if (!why || this.#said.has(why)) continue;
      this.#said.add(why);
      this.#host.fail(new Error(`persistence ${JSON.stringify(this.#id)}: ${why}`));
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

  /** Lets `settled` go, unless a refold is waiting to start. */
  #release(): void {
    if (this.#settle !== 0) return;
    for (const w of this.#waiters.splice(0)) w();
  }

  // The key ------------------------------------------------------------------------------------

  /** A line an anchor: a swatch a trace of it, shading from one occurrence to all of them, then
   * its words, held as wide as their widest form so the line keeps its place as it counts. */
  #renderKey(): void {
    const table = this.#table;
    const p = this.#host.palette();
    if (!table || !p) return;
    const state = this.#shown?.state ?? null;
    const spanned = table.span !== null;
    const { brief } = this.#host;
    const lines: string[] = [];
    // What sets the key's width: every form of every line, whatever its digits.
    const wide: string[] = [];
    // A channel this version can't read: an anchor on it has no occurrence, and a trace on it
    // draws nothing and has a line of its own.
    const channels = this.#host.loaded()?.info.channels ?? [];
    const unavailable = (name: string) => channels.some((c) => c.name === name && c.kind === "unavailable");
    const items = this.#anchors.anchors.map((anchor, a) => {
      const item = document.createElement("span");
      const folded = state?.folded[a] ?? 0;
      const total = state?.total[a] ?? null;
      const complete = state?.complete ?? false;
      const unreadable = anchor.by === "edge" && unavailable(anchor.channel) ? unreadableWords(this.#host.shownName(anchor.channel)) : null;
      const counting =
        state?.refused ??
        (state?.failed ? `the decode failed: ${state.failed}` : null) ??
        unreadable ??
        state?.waiting ??
        (state ? null : this.#before);
      const said = counting ?? keyWords(folded, total, complete, spanned);
      // The shade runs from one occurrence to all of them: a count at each end says it.
      const figures = brief && counting === null && (folded > 0 || !complete);
      if (figures) item.append(Object.assign(document.createElement("span"), { className: "one", textContent: "1" }));
      const looks = new Set<string>();
      this.#anchors.of.forEach((of, k) => {
        if (of !== a || unavailable(table.traces[k].channel)) return;
        const { colour, dash } = this.#plot.traces[k];
        const look = brief ? `${colour} ${dash?.join(" ")}` : String(k);
        if (!looks.has(look)) item.append(this.#swatch(k, folded, p, brief ? BRIEF_SWATCH : KEY_SWATCH));
        looks.add(look);
      });
      // Tabular figures: a number of as many digits takes as much room whatever its digits.
      const most = (n: number) => "9".repeat(String(n).length);
      const top = Number(most(Math.max(folded, total ?? 0)));
      const now = figures ? formatCount(folded) : said;
      const forms = figures ? [now, formatCount(top)] : [said, keyWords(top, top, false, spanned), keyWords(top, top, true, spanned), keyWords(top, null, false, spanned)];
      item.append(held(now, forms, figures ? "counted" : "counted words"));
      if (brief) item.title = said;
      wide.push(...forms.map((f) => f.replace(/\d/g, "9")));
      lines.push(said);
      return item;
    });
    for (const t of table.traces) {
      if (!unavailable(t.channel)) continue;
      const said = unavailableWords(this.#host.shownName(t.channel));
      items.push(Object.assign(document.createElement("span"), { textContent: said }));
      wide.push(said);
      lines.push(said);
    }
    // A count that goes on moves nothing: each line keeps its place, shown or left off.
    const width = JSON.stringify(wide);
    const kept = width === this.#keyWidth ? [...this.#host.key.children].map((c) => (c as HTMLElement).hidden) : null;
    items.forEach((item, i) => (item.hidden = kept?.[i] ?? false));
    this.#host.key.replaceChildren(...items);
    this.#keyWidth = width;
    if (!kept) this.#host.fitKey();
    if (state) {
      const all = (of: readonly (number | null)[]) => of.reduce<number | null>((sum, n) => (sum === null || n === null ? null : sum + n), 0);
      this.#host.counted(all(state.folded)!, all(state.total), state.complete);
    }
    // The name says where the fold stands as it starts and as it ends, not each count between,
    // which a screen reader would read out at every image.
    const counting = state !== null && !state.complete && state.refused === null && !state.failed;
    if (!counting || this.#named === null) this.#named = lines;
    const label = tableLabel(table, (c) => this.#host.shownName(c));
    const keys = this.#marks
      ? "Left and right arrows pan, up and down zoom, Home fits the window around each occurrence; Enter or a click places a cursor, Shift-drag on the plot or drag on the time axis to select a span, Escape clears them."
      : "Left and right arrows pan, up and down zoom, Home goes back to the window shown first and each analog trace's whole range.";
    this.#host.label(`Persistence view of ${label}, ${this.#named.join("; ")}. ${keys}`);
  }

  /** Trace `k`'s swatch: each column shaded as a pixel a share of `folded` occurrences passed
   * through, from one at its left to all at its right, cut by its dash; empty before any. */
  #swatch(k: number, folded: number, p: Palette, width: number): HTMLCanvasElement {
    const t = this.#plot.traces[k];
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

  // The readout and the pointer's reading ------------------------------------------------------

  #renderReadout(): void {
    const l = this.#host.loaded();
    if (!l) return;
    const { a, b } = this.#plot.cursors;
    const sel = this.#plot.selection;
    const tick = (t: number | null) => (t === null ? null : Math.round(t));
    const said = readoutWords(tick(a), tick(b), sel && [Math.round(sel.start), Math.round(sel.end)], l.info.timebase, readingStep(l.info));
    const item = ([name, value]: readonly [string, string]) => {
      const s = document.createElement("span");
      s.append(`${name} `, Object.assign(document.createElement("span"), { className: "figures", textContent: value }));
      return s;
    };
    const lines = said.map((parts) => lineOf(parts.map(item)));
    if (a !== null && b === null && this.#tapped) lines[0].append(" ", TAP_AGAIN);
    if (lines.length > 0) {
      const clear = Object.assign(document.createElement("button"), { type: "button", className: "clear", textContent: "Clear" });
      clear.setAttribute("part", "clear-button");
      clear.addEventListener("click", () => {
        this.#clearMarks();
        this.#host.plotBox.focus();
      });
      lines[lines.length - 1].append(" ", clear);
    }
    this.#readout.replaceChildren(...lines);
  }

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

  /** `w` held inside the home window, no narrower than the closest zoom. */
  #clamped(w: { start: number; end: number }): { start: number; end: number } {
    const a = this.#home();
    const l = this.#plot.layout;
    const span = Math.min(a.end - a.start, Math.max(l ? leastSpan(l.plotRight - l.plotLeft) : 2, w.end - w.start));
    const start = Math.min(Math.max(w.start, a.start), a.end - span);
    return { start, end: start + span };
  }

  /** The view moved: drawn at once from the last image, and folded again once it has settled
   * (`#refoldIn`). */
  #moved(to: { start: number; end: number }, ms: number | null): void {
    this.#atHome = false;
    this.#plot.view = this.#clamped(to);
    this.#plot.invalidate();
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
    if (this.#set && l) {
      this.#set = null;
      this.#plot.traces = this.#traces(l, this.#rangesShown());
      this.#layout();
    }
    this.#moved(this.#home(), 0);
    this.#atHome = true;
  }

  /** Places cursor A, or B after it, at `tick`; A by a tap where `tap`, so its readout says the
   * next tap places B. */
  #placeCursor(tick: number, tap = false): void {
    const c = this.#plot.cursors;
    if (this.#nextCursor === "a") {
      this.#plot.cursors = { a: tick, b: null };
      this.#nextCursor = "b";
      this.#tapped = tap;
    } else {
      this.#plot.cursors = { a: c.a, b: tick };
      this.#nextCursor = "a";
    }
    this.#plot.invalidate();
    this.#renderReadout();
  }

  #clearMarks(): void {
    this.#plot.cursors = { a: null, b: null };
    this.#plot.selection = null;
    this.#nextCursor = "a";
    this.#plot.invalidate();
    this.#renderReadout();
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
    if (to) {
      const set = this.#wholes.map((): ValueRange | null => null);
      t.ks.forEach((k, i) => (set[k] = clampRange(to[i], t.limits[i])));
      this.#set = set;
    } else this.#set = null;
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
    s.style.top = `${r.top}px`;
    s.style.height = `${r.height}px`;
    s.style.width = `${l.plotLeft}px`;
    const said = (k: number) => {
      const tr = this.#plot.traces[k];
      return tr.range && tr.unit !== null ? formatMarksSaid(tr.range.hi, tr.range.lo, tr.range.place, tr.unit) : "";
    };
    const says = this.#plot.scale === "shared" ? said(t.ks[0]) : t.ks.map((k) => `${this.#plot.traces[k].name} ${said(k)}`).join(", ");
    const keys = " Up and down move it, plus and minus zoom it, Enter fits it to what the fold shows, Home shows the whole range.";
    s.setAttribute("aria-label", `Scale of ${this.#plot.label}${says ? `, ${says}` : ""}.${keys}`);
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
    o.addEventListener("pointerdown", (e) => {
      e.stopPropagation();
      if (e.button !== 0 || !this.#plot.layout) return;
      this.#wheelZooms ||= e.pointerType !== "touch";
      const p = this.#local(e);
      this.#pointers.set(e.pointerId, p);
      o.setPointerCapture(e.pointerId);
      if (this.#pointers.size === 2) {
        this.#drag = null;
        const [a, b] = [...this.#pointers.values()];
        this.#pinch = { distance: Math.abs(a.x - b.x) || 1, mid: (a.x + b.x) / 2, view: { ...this.#plot.view } };
        return;
      }
      const hit = this.#plot.hit(p.x, p.y);
      const l = this.#plot.layout;
      const inPlot = p.x >= l.plotLeft && p.x <= l.plotRight;
      // A drag on the axis, or with Shift on the plot, selects; where the host has no readout,
      // nothing does.
      const selects = this.#marks && (hit.area === "axis" || (e.shiftKey && inPlot));
      this.#drag = { id: e.pointerId, x: p.x, y: p.y, area: hit.area, selects, view: { ...this.#plot.view }, moved: false };
    });
    o.addEventListener("pointermove", (e) => {
      e.stopPropagation();
      const p = this.#local(e);
      if (this.#pointers.has(e.pointerId)) this.#pointers.set(e.pointerId, p);
      const pinch = this.#pinch;
      const l = this.#plot.layout;
      if (pinch && l && this.#pointers.size === 2) {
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
      if (d && d.id === e.pointerId && l) {
        if (!d.moved && Math.hypot(p.x - d.x, p.y - d.y) < DRAG_PX) return;
        d.moved = true;
        this.#reading.hidden = true;
        if (d.selects) {
          const inside = (x: number) => Math.max(l.plotLeft, Math.min(l.plotRight, x));
          this.#plot.selection = { start: this.#plot.tickAt(inside(d.x)), end: this.#plot.tickAt(inside(p.x)) };
          this.#plot.invalidate();
        } else {
          o.classList.add("panning");
          const per = (d.view.end - d.view.start) / (l.plotRight - l.plotLeft);
          this.#moved({ start: d.view.start - (p.x - d.x) * per, end: d.view.end - (p.x - d.x) * per }, null);
        }
        return;
      }
      if (e.pointerType === "mouse" || e.pointerType === "pen") {
        this.#pointer = p;
        void this.#readAt(p.x, p.y);
      }
    });
    const end = (e: PointerEvent) => {
      e.stopPropagation();
      this.#pointers.delete(e.pointerId);
      const pinched = this.#pinch !== null;
      if (this.#pointers.size < 2) this.#pinch = null;
      if (pinched && this.#pointers.size === 0) void this.#start();
      const d = this.#drag;
      if (!d || d.id !== e.pointerId) return;
      this.#drag = null;
      o.classList.remove("panning");
      if (e.type === "pointercancel") return;
      const p = this.#local(e);
      if (d.moved) {
        if (d.selects) this.#renderReadout();
        else void this.#start();
        return;
      }
      const l = this.#plot.layout!;
      if (this.#marks && p.x >= l.plotLeft && p.x <= l.plotRight && this.#plot.hit(p.x, p.y).area === "row") {
        this.#placeCursor(Math.round(this.#plot.tickAt(p.x)), e.pointerType === "touch");
      }
    };
    o.addEventListener("pointerup", end);
    o.addEventListener("pointercancel", end);
    o.addEventListener("pointerleave", () => {
      this.#wheelZooms = false;
      this.#pointer = null;
      this.#askSeq++;
      this.#reading.hidden = true;
    });
    o.addEventListener("dblclick", (e) => e.stopPropagation());
    o.addEventListener(
      "wheel",
      (e) => {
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
      },
      { passive: false },
    );
  }
}
