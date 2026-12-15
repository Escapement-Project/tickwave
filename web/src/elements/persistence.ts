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
import { anchorsOf, keyWords, readingWords, readoutWords, rows, shade, tableLabel } from "../persistence.ts";
import { formatMarksSaid } from "../readouts.ts";
import {
  limits as overlayLimits,
  moveEach,
  ranges as overlayRanges,
  resolutions as overlayResolutions,
  swatchLength,
  traceColour,
  traceDash,
  wholes,
  zoomEach,
} from "../render/overlay.ts";
import { INSET, PersistencePlot, type PersistLayoutRow, type PersistTrace } from "../render/persistence.ts";
import { KEY_SWATCH } from "../render/plot.ts";
import { clampRange, edgePlace, fitRange, type Rounded, type ScaleLimits, type ValueRange } from "../render/scale.ts";
import { readingStep } from "../source.ts";
import { browserKey } from "../keys.ts";
import { DRAG_PX, type Loaded } from "./base.ts";

export const PERSISTENCE_CSS = `
/* Over the plot's box, which keeps the timeline's height; the timeline's own parts stay where they
   are, hidden, and none of them takes the focus. Nothing in it is selectable: a double click would
   select what a press and drag then carries off as the browser's own drag, cancelling the gesture. */
.persistence { position: absolute; inset: 0; z-index: 2; background: var(--surface, Canvas); touch-action: pan-y; user-select: none; -webkit-user-select: none; }
.persistence.panning { cursor: grabbing; }
.plot.persisting { overflow: hidden; }
.plot.persisting > :not(.persistence, .hint) { visibility: hidden; }
.plot.persisting > .hint { z-index: 3; }
.viewer.persisting .steps, .viewer.persisting .panel-open { visibility: hidden; }
.viewer.persisting > .readout:not(.persist) { display: none; }
.key .counted { font-variant-numeric: tabular-nums; }
.key .held { display: inline-grid; justify-items: start; }
.key .held > span { grid-area: 1 / 1; }
.key .held > .widest { visibility: hidden; }
.key canvas { display: inline-block; vertical-align: middle; margin-right: 5px; }
/* The pointer's reading and the value scale, as the view styles its timeline's, for an inset too. */
.persistence .reading { position: absolute; left: 0; top: 0; z-index: 1; pointer-events: none; padding: 3px 7px; border-radius: 5px;
  background: var(--raised, Canvas); border: 1px solid var(--hair, GrayText); color: var(--ink, CanvasText);
  font-size: 12px; line-height: 1.4; white-space: nowrap; font-variant-numeric: tabular-nums; }
.persistence .reading .swatch { vertical-align: -1px; margin-right: 6px; }
.persistence .scale { position: absolute; left: 0; cursor: grab; touch-action: none; }
.persistence .scale.dragging { cursor: grabbing; }
.persistence .scale:focus-visible { outline-offset: -2px; border-radius: 4px; }
`;

/** What the persistence view needs of the view or inset it draws in. */
export interface PersistenceHost {
  readonly root: ShadowRoot;
  readonly plotBox: HTMLElement;
  readonly viewer: HTMLElement;
  readonly key: HTMLElement;
  /** What the readout of the cursors and the selection goes after, as tall; null where the host
   * has none, and no cursors or selection either. */
  readout(): HTMLElement | null;
  /** The height the plot's box keeps while a table shows, CSS px; null keeps the height the rows
   * first lay out at, each its kind's own. */
  height(): number | null;
  /** The window a table shows first and fits to, inside which it zooms and pans: `around`, or
   * the host's part of it for a plot `width` CSS px wide. */
  home(around: { start: number; end: number }, width: number): { start: number; end: number };
  loaded(): Loaded | null;
  palette(): Palette | null;
  /** The recording's annotations whole: a bundle's every part read. */
  annotations(): Promise<Resolved>;
  decode(): ViewDecode | null;
  shownName(channel: string): string;
  /** The timeline's key, back in its place. */
  timelineKey(): void;
  /** What the plot is, for its accessible name; null gives it back to the timeline. */
  label(said: string | null): void;
  /** Says how the wheel zooms, as the timeline does. */
  hint(): void;
  emit(name: string, detail: unknown): void;
  fail(e: unknown): void;
}

/** After the last wheel step, how long a zoom or a pan waits before it folds again, ms: as an
 * ease's step. */
const SETTLE_MS = 150;
/** The closest zoom, as the timeline's: this many CSS pixels a tick. */
const MAX_PX_PER_TICK = 40;
/** A key's swatch's height, CSS px. */
const SWATCH_HEIGHT = 8;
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
  #pointer: { x: number; y: number } | null = null;
  #askSeq = 0;
  /** Problems said once a table: a refusal, a failed walk. */
  #said = new Set<string>();
  /** What the key says before the table's first fold has sent anything: what it waits for. */
  #before: string | null = null;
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

  /** Shows the table `id` names, or with null the timeline as it was. An id the sidecar doesn't
   * have, or a table it leaves out, says so and leaves the timeline shown. */
  sync(id: string | null, annotated: boolean): void {
    const l = this.#host.loaded();
    if (id === null) {
      this.#leave();
      return;
    }
    if (!l || !annotated) return;
    if (id === this.#id && l.annotations === this.#of && l.src.href === this.#src) return;
    const table = l.annotations.declared.persistences.find((t) => t.id === id) ?? null;
    if (table && this.#table && id === this.#id && l.src.href === this.#src && JSON.stringify(table) === JSON.stringify(this.#table)) {
      this.#of = l.annotations;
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

  /** Resolves once the fold shown, and any refold a move has asked for, can go no further; at once
   * with none. */
  settled(): Promise<void> {
    if (this.#id === null || (this.#settle === 0 && (this.#fold?.ended ?? true))) return Promise.resolve();
    return new Promise((resolve) => this.#waiters.push(resolve));
  }

  /** The page's face or fonts changed: the colours go to the worker, which shades again. */
  restyle(): void {
    if (this.#id === null) return;
    this.#plot.palette = this.#host.palette();
    this.#plot.forgetMeasures();
    this.#plot.traces = this.#traces(this.#host.loaded()!, this.#plot.traces.map((t) => t.range));
    this.#relayout();
    const looks = this.#colours();
    const persisting = this.#fold?.persisting;
    if (persisting && JSON.stringify(looks) !== this.#sent) {
      this.#sent = JSON.stringify(looks);
      void persisting.colours(looks).catch((e) => this.#host.fail(e));
    }
    this.#renderKey();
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
      if (height !== null) box.style.height = `${height}px`;
      const before = this.#host.readout();
      this.#marks = before !== null;
      if (before) {
        this.#readout.style.minHeight = `${before.getBoundingClientRect().height}px`;
        before.after(this.#readout);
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
    this.#said.clear();
    this.#anchors = anchorsOf(table);
    this.#stopFold();
    this.#shown = null;
    this.#plot.image?.bitmap.close();
    this.#plot.image = null;
    this.#plot.palette = this.#host.palette();
    const digital = table.traces.map((t) => this.#kindOf(l, t.channel) === "digital");
    this.#plot.rows = rows(digital);
    this.#plot.scale = table.scale ?? "shared";
    const analog = table.traces.filter((_, k) => !digital[k]);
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
    box.style.height = "";
    box.classList.remove("persisting");
    this.#host.viewer.classList.remove("persisting");
    this.#readout.replaceChildren();
    this.#readout.style.minHeight = "";
    this.#host.timelineKey();
    this.#host.label(null);
    this.#release();
    this.#host.emit("tickwave-persistence", { id: null, folded: [], total: [], complete: false });
  }

  #kindOf(l: Loaded, name: string): string | null {
    return l.info.channels.find((c) => c.name === name)?.kind ?? null;
  }

  /** Each trace's key and scale: its look by its place in its row, as an overlaid trace's, and an
   * analog trace's unit and `ranges`. */
  #traces(l: Loaded, ranges: readonly (PersistTrace["range"] | null)[]): PersistTrace[] {
    const table = this.#table!;
    const p = this.#host.palette();
    const placeOf = (k: number) => {
      for (const r of this.#plot.rows) {
        if ("digital" in r && r.digital === k) return 0;
        if ("analog" in r && r.analog.includes(k)) return r.analog.indexOf(k);
      }
      return 0;
    };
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

  /** Lays the plot out in the box at its kept height, or with none yet, at the rows' own, which
   * the box keeps from then on. */
  #layout(): void {
    const box = this.#host.plotBox;
    const kept = parseFloat(box.style.height);
    const l = this.#plot.resize(box.clientWidth, Number.isFinite(kept) ? kept : null);
    if (!Number.isFinite(kept)) box.style.height = `${l.height}px`;
    this.#plot.view = this.#atHome ? this.#home() : this.#clamped(this.#plot.view);
    this.#placeScale();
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
    if (!table || !l || !p || !this.#plot.layout) {
      this.#release();
      return;
    }
    this.#stopFold();
    const seq = ++this.#seq;
    const fold: Fold = { seq, grid: "", window: { start: 0, end: 0 }, ratio: this.#plot.ratio, persisting: null, state: null, ended: false };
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
      const grid = this.#plot.grid();
      fold.grid = JSON.stringify(grid);
      fold.window = { start: grid.window[0], end: grid.window[1] };
      fold.ratio = this.#plot.ratio;
      const given = this.#given(table, annotations, decoding !== null);
      const located = await withTail(target);
      if (stale()) return;
      // Before the worker's first push, which can say it completed.
      const n = this.#anchors.anchors.length;
      if (fresh) this.#host.emit("tickwave-persistence", { id: table.id, folded: Array(n).fill(0), total: Array(n).fill(null), complete: false });
      const looks = this.#colours();
      this.#sent = JSON.stringify(looks);
      const persisting = await Persisting.start(located, table, grid, looks, given, decoding, (push) => this.#pushed(fold, push));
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
    void f.persisting?.stop().catch(() => {});
  }

  /** What fold `fold` sent: its image, taken where it is the image's fold or has folded as many as
   * the image shows, or can go no further; and where it stands. */
  #pushed(fold: Fold, push: FoldPush): void {
    if (this.#fold !== fold) {
      if (push.push === "persisted") push.bitmap?.close();
      return;
    }
    if (push.push === "failed") {
      fold.ended = true;
      this.#host.fail(new Error(push.message));
      this.#release();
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
    const lines: string[] = [];
    const items = this.#anchors.anchors.map((_, a) => {
      const item = document.createElement("span");
      const folded = state?.folded[a] ?? 0;
      this.#anchors.of.forEach((of, k) => {
        if (of === a) item.append(this.#swatch(k, folded, p));
      });
      const total = state?.total[a] ?? null;
      const complete = state?.complete ?? false;
      const said =
        state?.refused ?? (state?.failed ? `the decode failed: ${state.failed}` : null) ?? state?.waiting ?? (state ? null : this.#before) ?? keyWords(folded, total, complete, spanned);
      // Tabular figures: a number of as many digits takes as much room whatever its digits.
      const most = (n: number) => "9".repeat(String(n).length);
      const top = Number(most(Math.max(folded, total ?? 0)));
      const forms = [said, keyWords(top, top, false, spanned), keyWords(top, top, true, spanned), keyWords(top, null, false, spanned)];
      item.append(held(said, forms));
      lines.push(said);
      return item;
    });
    this.#host.key.replaceChildren(...items);
    const label = tableLabel(table, (c) => this.#host.shownName(c));
    const keys = this.#marks
      ? "Left and right arrows pan, up and down zoom, Home fits the window around each occurrence and each analog trace's whole range, as the menu beside Panel does; Enter or a click places a cursor, Shift-drag on the plot or drag on the time axis to select a span, Escape clears them."
      : "Left and right arrows pan, up and down zoom, Home goes back to the window shown first and each analog trace's whole range.";
    this.#host.label(`Persistence view of ${label}, ${lines.join("; ")}. ${keys}`);
  }

  /** Trace `k`'s swatch: each column shaded as a pixel a share of `folded` occurrences passed
   * through, from one at its left to all at its right, cut by its dash; empty before any. */
  #swatch(k: number, folded: number, p: Palette): HTMLCanvasElement {
    const t = this.#plot.traces[k];
    const d = Math.max(1, globalThis.devicePixelRatio || 1);
    const c = document.createElement("canvas");
    const [w, h] = [Math.round(KEY_SWATCH * d), Math.round(SWATCH_HEIGHT * d)];
    [c.width, c.height] = [w, h];
    c.style.width = `${KEY_SWATCH}px`;
    c.style.height = `${SWATCH_HEIGHT}px`;
    c.setAttribute("aria-hidden", "true");
    if (folded === 0) return c;
    const ctx = c.getContext("2d")!;
    const period = t.dash ? t.dash.reduce((x, y) => x + y, 0) * p.lineWeight * d : 0;
    for (let x = 0; x < w; x++) {
      if (t.dash && period > 0 && !inDash(x + 0.5, t.dash.map((v) => v * p.lineWeight * d))) continue;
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
    const lines = said.map((parts) => line(parts.map(([name, value]) => item(name, value))));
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
    if (seq !== this.#askSeq || got.length === 0) {
      if (seq === this.#askSeq) this.#reading.hidden = true;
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

  #minSpan(): number {
    const l = this.#plot.layout;
    return l ? Math.max(2, (l.plotRight - l.plotLeft) / MAX_PX_PER_TICK) : 2;
  }

  /** `w` held inside the home window, no narrower than the closest zoom. */
  #clamped(w: { start: number; end: number }): { start: number; end: number } {
    const a = this.#home();
    const span = Math.min(a.end - a.start, Math.max(this.#minSpan(), w.end - w.start));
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
    const span = (end - start) * factor;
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

  #placeCursor(tick: number): void {
    const c = this.#plot.cursors;
    if (this.#nextCursor === "a") {
      this.#plot.cursors = { a: tick, b: null };
      this.#nextCursor = "b";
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

  /**
   * The analog row's value scale, as an overlaid row's on the timeline: Ctrl or Cmd with the wheel
   * zooms its values about the pointer, a drag moves them, two fingers zoom them, and a double
   * click fits them to what the fold shows. Up and down move them, plus and minus zoom, Enter fits
   * and Home shows the whole range. A gesture folds again once it ends, a wheel or key step once
   * the steps settle.
   */
  #makeScale(): HTMLElement {
    const s = Object.assign(document.createElement("div"), { className: "scale", tabIndex: 0, hidden: true });
    s.setAttribute("role", "group");
    s.setAttribute("aria-roledescription", "scale");
    const rowOf = () => this.#plot.layout?.rows.find((r) => !r.digital) ?? null;
    /** Where `y`, in the overlay's pixels, sits in the row's values: 0 at its foot, 1 at its top. */
    const placeAt = (r: PersistLayoutRow, y: number) => (r.top + r.height - INSET - y) / (r.height - 2 * INSET);
    const top = () => this.#overlay.getBoundingClientRect().top;
    const pointers = new Map<number, number>();
    let drag: { y: number; ranges: ValueRange[] } | null = null;
    let pinch: { distance: number; place: number; ranges: ValueRange[] } | null = null;
    let moved = false;
    // The plot's own handlers pan, select and place cursors: none of that from the scale.
    s.addEventListener("pointerdown", (e) => {
      e.stopPropagation();
      const r = rowOf();
      const t = this.#rowTraces();
      if (e.button !== 0 || !r || !t) return;
      s.setPointerCapture(e.pointerId);
      pointers.set(e.pointerId, e.clientY);
      this.#reading.hidden = true;
      if (pointers.size === 2) {
        const [a, b] = [...pointers.values()];
        pinch = { distance: Math.abs(a - b) || 1, place: placeAt(r, (a + b) / 2 - top()), ranges: t.ranges };
        drag = null;
      } else if (pointers.size === 1) {
        drag = { y: e.clientY, ranges: t.ranges };
        s.classList.add("dragging");
      }
    });
    s.addEventListener("pointermove", (e) => {
      if (!pointers.has(e.pointerId)) return;
      e.stopPropagation();
      pointers.set(e.pointerId, e.clientY);
      const r = rowOf();
      const t = this.#rowTraces();
      if (!r || !t) return;
      if (pinch && pointers.size === 2) {
        // Each trace zooms about the value that was under the fingers' middle, which follows the
        // middle as it moves.
        const [a, b] = [...pointers.values()];
        const now = placeAt(r, (a + b) / 2 - top());
        const zoomed = zoomEach(pinch.ranges, t.limits, pinch.place, pinch.distance / (Math.abs(a - b) || 1));
        this.#setRanges(moveEach(zoomed, t.limits, pinch.place - now), null);
        moved = true;
      } else if (drag) {
        this.#setRanges(moveEach(drag.ranges, t.limits, (e.clientY - drag.y) / (r.height - 2 * INSET)), null);
        moved = true;
      }
    });
    const end = (e: PointerEvent) => {
      if (!pointers.delete(e.pointerId)) return;
      e.stopPropagation();
      // The finger left down after two moves nothing.
      if (pinch) drag = null;
      if (pointers.size < 2) pinch = null;
      if (pointers.size > 0) return;
      s.classList.remove("dragging");
      if (moved) this.#refoldIn(0);
      moved = false;
    };
    s.addEventListener("pointerup", end);
    s.addEventListener("pointercancel", end);
    s.addEventListener("dblclick", (e) => {
      e.stopPropagation();
      this.#fitScale();
    });
    s.addEventListener(
      "wheel",
      (e) => {
        // Without Ctrl or Cmd, before a press in the plot, the plot's handler pans or says how to
        // zoom.
        if (!(e.ctrlKey || e.metaKey || (this.#wheelZooms && !e.shiftKey))) return;
        const r = rowOf();
        const t = this.#rowTraces();
        if (!r || !t) return;
        e.preventDefault();
        e.stopPropagation();
        const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? r.height : 1;
        this.#setRanges(zoomEach(t.ranges, t.limits, placeAt(r, this.#local(e).y), Math.exp(e.deltaY * unit * 0.004)), SETTLE_MS);
      },
      { passive: false },
    );
    s.addEventListener("keydown", (e) => {
      const t = this.#rowTraces();
      if (!t || browserKey(e)) return;
      // Up moves the trace up, as a drag up does: the values shown move down.
      if (e.key === "ArrowUp") this.#setRanges(moveEach(t.ranges, t.limits, e.shiftKey ? -0.5 : -0.125), SETTLE_MS);
      else if (e.key === "ArrowDown") this.#setRanges(moveEach(t.ranges, t.limits, e.shiftKey ? 0.5 : 0.125), SETTLE_MS);
      else if (e.key === "+" || e.key === "=") this.#setRanges(zoomEach(t.ranges, t.limits, 0.5, 1 / 1.6), SETTLE_MS);
      else if (e.key === "-" || e.key === "_" || e.key === "−") this.#setRanges(zoomEach(t.ranges, t.limits, 0.5, 1.6), SETTLE_MS);
      else if (e.key === "Enter") this.#fitScale();
      else if (e.key === "Home") this.#setRanges(null, 0);
      else return;
      e.preventDefault();
      e.stopPropagation();
    });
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
      if (this.#marks && p.x >= l.plotLeft && p.x <= l.plotRight && this.#plot.hit(p.x, p.y).area === "row") this.#placeCursor(Math.round(this.#plot.tickAt(p.x)));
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
        if (e.ctrlKey || e.metaKey || (this.#wheelZooms && !e.shiftKey && Math.abs(dy) >= Math.abs(dx))) {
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

/** Whether `x` falls in a dash of `pattern`, dash and gap lengths from 0. */
function inDash(x: number, pattern: readonly number[]): boolean {
  const period = pattern.reduce((a, b) => a + b, 0);
  let at = x % period;
  for (let k = 0; k < pattern.length; k++) {
    if (at < pattern[k]) return k % 2 === 0;
    at -= pattern[k];
  }
  return false;
}

/** `text` in the place the widest of `forms` would take, which isn't read out. */
function held(text: string, forms: readonly string[]): HTMLElement {
  const s = Object.assign(document.createElement("span"), { className: "held counted" });
  s.append(Object.assign(document.createElement("span"), { textContent: text }));
  for (const f of forms) {
    const w = Object.assign(document.createElement("span"), { className: "widest", textContent: f });
    w.setAttribute("aria-hidden", "true");
    s.append(w);
  }
  return s;
}

function item(name: string, value: string): HTMLElement {
  const s = document.createElement("span");
  const f = Object.assign(document.createElement("span"), { className: "figures", textContent: value });
  s.append(`${name} `, f);
  return s;
}

function line(parts: HTMLElement[]): HTMLElement {
  const div = document.createElement("div");
  div.className = "line";
  div.append(...parts.flatMap((p, i) => (i > 0 ? [" ", p] : [p])));
  return div;
}
