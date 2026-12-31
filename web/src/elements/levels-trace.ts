// The digital trace that two levels give, over the window in sight, and at the pointer the sample that
// made an edge of it.

import type { Palette } from "../palette.ts";
import { formatInterval, formatValue } from "../readouts.ts";
import type { Plot } from "../render/plot.ts";
import type { Grid } from "../render/columns.ts";
import { drawColumns, PADDING } from "../render/row-trace.ts";
import { isAbort, readingStep, type AnalogChannel, type Crossing, type CrossingTrace, type Thresholds } from "../source.ts";
import type { Loaded } from "./base.ts";
import { el } from "./dom.ts";
import type { KeptHead } from "./kept-head.ts";

/** How much of the window's width is drawn past either end, for a pan to show while the next is on its
 * way. */
const PAST = 1 / 8;
/** How far from an edge the pointer finds it, CSS pixels. */
const REACH = 26;

export const LEVELS_TRACE_CSS = `
.levels-trace { position: absolute; overflow: hidden; }
.levels-trace canvas { position: absolute; left: 0; top: 0; transform-origin: 0 0; }
.edge-dot, .edge-drop, .edge-says { position: absolute; z-index: 3; pointer-events: none; }
.edge-dot { width: 7px; height: 7px; margin: -3.5px 0 0 -3.5px; border-radius: 50%; background: var(--ink, CanvasText); }
.edge-drop { width: 0; margin-left: -.5px; border-left: 1px dashed var(--ink, CanvasText); }
.edge-says { padding: 3px 8px; border-radius: 5px; background: var(--ink, CanvasText); color: var(--page, Canvas); font-size: 12px; line-height: 18px; white-space: nowrap; }
`;

/** The levels, and what they are of. */
export interface TraceOf {
  readonly loaded: Loaded;
  readonly channel: number;
  readonly at: Thresholds;
}

export interface LevelsTraceHost {
  readonly plot: Plot;
  readonly plotBox: HTMLElement;
  readonly head: KeptHead;
  palette(): Palette | null;
  /** Another edge is at the pointer, or none. */
  found(): void;
  fail(e: unknown): void;
}

/** The ticks of the pixel columns the plot draws, going to `target`, with those past its ends. */
function gridOf(plot: Plot): Grid {
  const { columns, target } = plot;
  const per = (target.end - target.start) / columns;
  const past = Math.ceil(columns * PAST);
  return { x0: target.start - past * per, per, count: columns + 2 * past };
}

export class LevelsTrace {
  readonly el = el("div", "levels-trace");
  readonly #canvas = el("canvas", null);
  readonly #host: LevelsTraceHost;
  #of: TraceOf | null = null;
  #height = 0;
  #drawn: { readonly trace: CrossingTrace; readonly grid: Grid; readonly palette: Palette | null } | null = null;
  /** What the trace was last asked for by, and of which recording as it was shaped then. */
  #asked = "";
  #info: Loaded["info"] | null = null;
  #reading: { readonly abort: AbortController; readonly done: Promise<void> } | null = null;

  constructor(host: LevelsTraceHost) {
    this.#host = host;
    this.el.setAttribute("aria-hidden", "true");
    this.el.append(this.#canvas);
  }

  /** Waits for the trace of the levels and the window as they are. */
  async settled(): Promise<void> {
    while (this.#reading) await this.#reading.done;
  }

  /** Draws that of `of` from here on, `height` high; with null, none. One at a time is asked for, and what
   * is drawn stays until the next is there. */
  show(of: TraceOf | null, height: number): void {
    [this.#of, this.#height] = [of, height];
    if (!of) {
      this.#reading?.abort.abort();
      this.#reading = this.#drawn = null;
      this.#asked = "";
      this.#canvas.width = 0;
      return;
    }
    this.#place();
    if (this.#reading) return;
    const { loaded: { source, info }, channel, at } = of;
    const grid = gridOf(this.#host.plot);
    const asked = [channel, at.low, at.high, grid.x0, grid.per, grid.count].join();
    if (asked === this.#asked && info === this.#info) return;
    [this.#asked, this.#info] = [asked, info];
    const abort = new AbortController();
    this.#reading = { abort, done: this.#read(source.crossingTrace!(channel, at, grid, abort.signal), grid, abort.signal) };
  }

  async #read(asked: Promise<CrossingTrace>, grid: Grid, signal: AbortSignal): Promise<void> {
    try {
      const trace = await asked;
      if (signal.aborted) return;
      this.#drawn = { trace, grid, palette: null };
    } catch (e) {
      if (signal.aborted || isAbort(e)) return;
      this.#host.fail(e);
    }
    this.#reading = null;
    this.show(this.#of, this.#height);
  }

  /** Puts what is drawn where the window has it by now. */
  #place(): void {
    const d = this.#drawn;
    const palette = this.#host.palette();
    if (!d || !palette) return;
    const { plot } = this.#host;
    const dpr = devicePixelRatio || 1;
    const high = Math.round(this.#height * dpr);
    if (d.palette !== palette || this.#canvas.height !== high) {
      this.#drawn = { ...d, palette };
      this.#draw(d.trace, d.grid, palette, dpr, high);
    }
    const { start } = plot.view;
    this.#canvas.style.transform = `translateX(${(d.grid.x0 - start) / plot.perPx}px) scaleX(${(d.grid.per * dpr) / plot.perPx})`;
  }

  #draw(trace: CrossingTrace, grid: Grid, palette: Palette, dpr: number, high: number): void {
    const canvas = this.#canvas;
    if (canvas.width !== grid.count || canvas.height !== high) Object.assign(canvas, { width: grid.count, height: high });
    Object.assign(canvas.style, { width: `${grid.count / dpr}px`, height: `${high / dpr}px` });
    const ctx = canvas.getContext("2d")!;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, canvas.width, high);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const px = (tick: number) => (tick - grid.x0) / grid.per / dpr;
    const unknown: [number, number][] = [];
    for (let i = 0; i < trace.unknown.length; i += 2) unknown.push([px(trace.unknown[i]), px(trace.unknown[i + 1])]);
    drawColumns({ ctx, palette, dpr, plotLeft: 0, timebase: this.#of!.loaded.info.timebase }, { top: 0, height: this.#height }, trace, grid, unknown);
  }
}

/** Where the pointer looks for an edge, and what it is of. */
export interface EdgeSpot extends TraceOf {
  readonly x: number;
}

/** Where the marks of an edge go, in the plot: the sample's height, and the new row's trace. */
export interface EdgePlace {
  y(value: number): number;
  readonly trace: { readonly top: number; readonly height: number };
}

export class LevelsEdge {
  readonly #host: LevelsTraceHost;
  readonly #place: () => EdgePlace | null;
  readonly #marks = [el("div", "edge-drop"), el("div", "edge-dot"), el("div", "edge-says figures")] as const;
  #spot: EdgeSpot | null = null;
  #sought = "";
  #seeking = false;
  #found: Crossing | null = null;

  constructor(host: LevelsTraceHost, place: () => EdgePlace | null) {
    [this.#host, this.#place] = [host, place];
    for (const mark of this.#marks) mark.setAttribute("aria-hidden", "true");
  }

  /** Whether an edge is at the pointer. */
  get found(): boolean {
    return this.#found !== null;
  }

  /** The pointer is at `spot`, or off the two rows. Looks for the edge there, one search at a time. */
  point(spot: EdgeSpot | null): void {
    this.#spot = spot;
    if (!spot) {
      this.#sought = "";
      this.#put(null);
      return;
    }
    this.#follow();
    if (this.#seeking) return;
    const { plot } = this.#host;
    const { loaded: { source }, channel, at, x } = spot;
    const tick = plot.tickAt(x);
    const sought = [channel, at.low, at.high, tick, plot.perPx].join();
    if (sought === this.#sought) return;
    this.#sought = sought;
    this.#seeking = true;
    // Why a trace can't be read the row says.
    void source.crossingNear!(channel, at, Math.round(tick), REACH * plot.perPx).catch(() => null).then((found) => {
      this.#seeking = false;
      if (this.#spot) this.#put(found);
      this.point(this.#spot);
    });
  }

  #put(found: Crossing | null): void {
    const was = this.#found;
    this.#found = found;
    this.#follow();
    if ((was === null) !== (found === null)) this.#host.found();
  }

  /** Marks the edge found where the window has it by now. */
  #follow(): void {
    const { plot, plotBox, head } = this.#host;
    const [found, spot] = [this.#found, this.#spot];
    const place = found && spot && this.#place();
    const x = found ? plot.xAt(found.tick) : NaN;
    if (!place || !(x >= plot.layout!.plotLeft && x <= plot.layout!.plotRight)) {
      for (const mark of this.#marks) mark.remove();
      return;
    }
    const { plotLeft, plotRight } = plot.layout!;
    const [drop, dot, says] = this.#marks;
    const { info } = spot.loaded;
    const c = info.channels[spot.channel] as AnalogChannel;
    const [y, top, foot] = [place.y(found.value), place.trace.top + PADDING, place.trace.top + place.trace.height - PADDING].map((at) => head.seen(at));
    // To the near end of the edge, where its own line goes on.
    const to = y < top ? top : foot;
    const said = `${formatInterval(found.tick, info.timebase, readingStep(info))}, ${formatValue(found.value, c.resolution, c.unit, c.significant)}`;
    if (says.textContent !== said) says.textContent = said;
    if (says.parentNode !== plotBox) plotBox.append(...this.#marks);
    Object.assign(drop.style, { left: `${x}px`, top: `${Math.min(y, to)}px`, height: `${Math.abs(to - y)}px` });
    Object.assign(dot.style, { left: `${x}px`, top: `${y}px` });
    Object.assign(says.style, { left: `${Math.max(plotLeft + 4, Math.min(plotRight - 4 - says.offsetWidth, x + 10))}px`, top: `${y + (found.high ? -30 : 10)}px` });
  }
}
