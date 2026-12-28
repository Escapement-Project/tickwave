// A view's readout, in the shelf's list for what stands from A to B: the cursors' times, each
// channel's value or pulse at them, and between them each channel's edges, periods or statistics,
// and where that holds gaps, how many. Each line is read from the recording; one overtaken by the
// next says nothing more.

import { clockNote, countEdges, formatClockPeriod, formatClockRate, formatCount, formatDifference, formatInterval, formatRate, formatSourceInterval, formatValue, periodStats, type PeriodStats } from "../readouts.ts";
import { completePulse, knownSpan, pulseFigures, pulseFromEdges, type PulseFigures } from "../probe.ts";
import type { Plot } from "../render/plot.ts";
import type { Track } from "../render/track.ts";
import { channelM, channelSampleTick, gapsMeeting, inChannel, isAbort, readingStep, sampleHolding, sourceEdges, spanned, type AnalogChannel, type Ratio, type RecordingInfo, type SpanStatistics } from "../source.ts";
import type { Loaded } from "./base.ts";
import { held, lineOf } from "./dom.ts";
import type { Trimmed } from "./shaping.ts";

/** An analog channel's line where the recording gives its values no unit. */
export const NO_UNIT = "no unit";

/** Said once a tap has placed cursor A, which places nothing else: the next tap places B. */
export const TAP_AGAIN = "Tap again to place B";

/** The most samples the readout reads for the analog channels it measures, all of them
 * together: a channel whose overview keeps no sums needs every sample of the span. */
const SAMPLES_AT_MOST = 4_000_000;

/** What the readout needs of the view it reads. */
export interface ReadoutHost {
  readonly plot: Plot;
  loaded(): Loaded | null;
  /** Takes back the trim just made (`trimmed`), else removes both cursors. */
  clearMarks(): void;
  /** The trim just made, where the view shapes and one was. */
  trimmed(): Trimmed | null;
  /** Gives the focus back to the plot. */
  back(): void;
  /** Whether the reader sees it. */
  shown(): boolean;
  emit(name: string, detail: unknown): void;
  fail(e: unknown): void;
}

function fig(text: string | Node): HTMLElement {
  const s = Object.assign(document.createElement("span"), { className: "figures" });
  s.append(text);
  return s;
}

export function item(name: string, value: string | Node): HTMLElement {
  const s = document.createElement("span");
  s.append(`${name} `, fig(value));
  return s;
}

/** A line added to a readout under way, and given back. */
type Line = (...parts: (string | Node)[]) => HTMLElement;

/** The periods of digital channel `index` in ticks [from, to), worked out where its edges are read
 * where the source can: no edge comes to the page then. */
function periodsOf(l: Loaded, index: number, from: number, to: number): Promise<PeriodStats | null> {
  if (l.source.periods) return l.source.periods(index, from, to);
  return sourceEdges(l.source, index, l.info.channels[index], from, to).then((e) => periodStats(e));
}

/** How many of digital channel `index`'s gaps meet ticks [from, to): those its info states, or for
 * a channel whose gaps are in pages, those an answer over the span carries: an overview's, which
 * brings no edge, or where the source gives none, its edges'. */
export async function gapsIn(l: Pick<Loaded, "info" | "source">, index: number, from: number, to: number): Promise<number> {
  const c = l.info.channels[index];
  if (c.kind !== "digital") return 0;
  if (!c.paged) return gapsMeeting(c.gaps, from, to);
  const listed = (await l.source.overview(index, from, to, Number.MAX_SAFE_INTEGER))?.listed ?? (await l.source.edges(index, from, to)).listed;
  const s = spanned(c, listed);
  return s.kind === "digital" ? gapsMeeting(s.gaps, from, to) : 0;
}

/** The value of analog channel `index` a cursor at `tick` reads: the sample's whose time holds it, the
 * last where several share a tick; null where none does. */
export async function valueAt(l: Pick<Loaded, "info" | "source">, index: number, tick: number): Promise<number | null> {
  const c = l.info.channels[index];
  // A channel whose breaks are in pages is placed by those an answer at the tick carries.
  const cc = c.kind === "analog" && c.paged ? spanned(c, (await l.source.samples(index, tick, tick + 1)).listed) : c;
  if (cc.kind !== "analog") return null;
  const i = sampleHolding(cc, tick);
  if (i === null) return null;
  const from = channelSampleTick(cc, i);
  const s = await l.source.samples(index, from, from + 1);
  return s.values[i - s.first] ?? null;
}

/** A span's gaps as a readout says them, so neither its edge counts nor its periods read as
 * whole: "1 gap in span". Nothing where there are none. */
function gapNote(n: number): string[] {
  return n > 0 ? [`${formatCount(n)} gap${n === 1 ? "" : "s"} in span`] : [];
}

/** Period figures as a readout gives them: their count, least, median and greatest, and the clock
 * they make, `m` the recording's ticks one of the channel's source's lasts. */
function periodItems(stats: PeriodStats, tb: Ratio, m: Ratio): (string | Node)[] {
  const interval = (ticks: number) => formatSourceInterval(ticks, tb, m);
  return [
    item("count", formatCount(stats.count)),
    item("min", interval(stats.sourceMin)),
    item("median", stats.sourceMedian === null ? held("\u2013", [interval(stats.sourceMax)]) : interval(stats.sourceMedian)),
    item("max", interval(stats.sourceMax)),
    item("clock", formatClockRate(stats, tb, m)),
    clockNote(stats),
  ];
}

/** Period figures as `tickwave-select` gives them: their times in the recording's ticks, `m` to each
 * of the source's, which need not be whole. */
export function selectedPeriods(stats: PeriodStats, m: Ratio) {
  const { count, sourceMedian, sourceMin, sourceMax, used, runs, sourceSpan } = stats;
  const ticks = (own: number) => (own * m.num) / m.den;
  return { count, median: sourceMedian === null ? null : ticks(sourceMedian), min: ticks(sourceMin), max: ticks(sourceMax), used, runs, span: ticks(sourceSpan) };
}

/** The widest a figure of analog channel `c` gets, whose values lie in `range`: the digits of the
 * value furthest from 0, or its significant figures before the range is in, and a prefix. */
function widestValue(c: AnalogChannel, range: { lo: number; hi: number } | null, resolution: number | null, unit: string): string {
  const furthest = range && Math.max(Math.abs(range.lo), Math.abs(range.hi));
  const digits = furthest && Number.isFinite(furthest) ? formatValue(furthest, resolution, "", c.significant).replace(/\D/g, "").length : (c.significant ?? 4);
  return `${range && range.lo >= 0 ? "" : "\u2212"}${"8".repeat(digits)}.\u00a0m${unit}`;
}

/** An analog channel's statistics over a span in a readout's line, a "…" for each until `s` is in,
 * in the room its widest form takes, so the places hold as the figures come and change. Where the
 * span holds more than `atMost` samples to read, how many it holds and what to do about it. */
function statisticsItems(t: Track, atMost: number, s: SpanStatistics | null): (string | Node)[] {
  const c = t.channel as AnalogChannel;
  const { names, unit } = c.statistics!;
  const samples = item(names[0], held(s ? formatCount(s.samples) : "…", [formatCount(c.count)]));
  if (s?.integral === null) return [samples, `too many to read: select at most ${formatCount(atMost)}`];
  const range = t.wholeRange();
  const value = (name: string, v: number | null | undefined, resolution: number | null, u: string) => {
    const text = v === undefined ? "…" : v === null || !Number.isFinite(v) ? "\u2013" : formatValue(v, resolution, u, c.significant);
    return item(name, held(text, [widestValue(c, range, resolution, u)]));
  };
  return [
    samples,
    value(names[1], s?.min, c.resolution, c.unit),
    value(names[2], s?.mean, c.resolution, c.unit),
    value(names[3], s?.max, c.resolution, c.unit),
    // A code step is no integral's resolution: its significant figures alone.
    value(names[4], s?.integral, null, unit),
  ];
}

/** A span's analog channels being measured, or measured. */
interface Measured {
  readonly info: RecordingInfo;
  /** The span and the channels, in words, to tell it from another. */
  readonly of: string;
  /** The most samples read for each. */
  readonly atMost: number;
  readonly figures: readonly Promise<SpanStatistics>[];
  /** Them all, by channel name; null where the span went first, or a read failed. */
  readonly all: Promise<Record<string, SpanStatistics> | null>;
  readonly stop: AbortController;
}

/** The analog channels' statistics over one span at a time. */
class Measuring {
  #measured: Measured | null = null;

  /** The statistics of `analog`, each channel's as it comes, over `span`: read once for as long as
   * it stays the span, whatever else the readout is asked for. The reads for the one before stop, so
   * a span dragged to and fro has one span's reads under way. */
  of(l: Loaded, span: { start: number; end: number }, analog: readonly Track[]): Measured {
    const of = [span.start, span.end, ...analog.map((t) => t.index)].join(" ");
    if (this.#measured?.info === l.info && this.#measured.of === of) return this.#measured;
    this.stop();
    const stop = new AbortController();
    const atMost = Math.floor(SAMPLES_AT_MOST / Math.max(1, analog.length));
    const figures = analog.map((t) => l.source.statistics!(t.index, span.start, span.end, atMost, stop.signal));
    const all = Promise.all(figures).then(
      (s) => Object.fromEntries(analog.map((t, i) => [t.channel.name, s[i]])),
      () => {
        // The next readout asks again.
        if (this.#measured === measured) this.#measured = null;
        return null;
      },
    );
    const measured: Measured = { info: l.info, of, atMost, figures, all, stop };
    return (this.#measured = measured);
  }

  /** What was read last, or is being read. */
  get last(): Measured | null {
    return this.#measured;
  }

  stop(): void {
    this.#measured?.stop.abort();
    this.#measured = null;
  }
}

export class Readout {
  readonly el: HTMLElement;
  readonly #host: ReadoutHost;
  /** The latest readout's number: one overtaken by a later one says nothing more. */
  #seq = 0;
  readonly #measuring = new Measuring();
  /** A cursor is being dragged: whether it has moved since the lines now being read were asked for,
   * or null where none are. */
  #moved: boolean | null = null;
  /** The cursors as the stretch was set that the page is still to be told of: by whichever of the
   * readouts has its figures first, and not once they have moved. */
  #due: { readonly a: number | null; readonly b: number | null } | null = null;

  constructor(el: HTMLElement, host: ReadoutHost) {
    this.el = el;
    this.#host = host;
  }

  /** Empties it, and stops any readout under way. */
  clear(): void {
    this.#seq++;
    this.#due = null;
    this.#measuring.stop();
    this.el.replaceChildren();
  }

  /** The lines while a cursor is dragged: read again for where it is each time the last ones are
   * in, and not read out until `rest`. */
  follow(): void {
    if (!this.#host.shown()) return;
    this.el.setAttribute("aria-busy", "true");
    if (this.#moved !== null) {
      this.#moved = true;
      return;
    }
    void (async () => {
      do {
        this.#moved = false;
        await this.render();
      } while (this.#moved);
      this.#moved = null;
    })();
  }

  /** The dragged cursor is let go, or with `announce` the stretch a drag set. */
  rest(announce = false): void {
    this.el.removeAttribute("aria-busy");
    if (this.#moved) this.#moved = false;
    void this.render(announce);
  }

  /** The lines for the cursors, read from the recording where the reader sees them; with
   * `announce`, `tickwave-select` once the figures from A to B are in, seen or not. */
  async render(announce = false): Promise<void> {
    const seq = ++this.#seq;
    const l = this.#host.loaded();
    if (!l) return;
    const { a, b } = this.#host.plot.cursors;
    if (announce) this.#due = { a, b };
    else if (this.#due?.a !== a || this.#due.b !== b) this.#due = null;
    const due = this.#due;
    const shown = this.#host.shown();
    if (!due && !shown) {
      this.#measuring.stop();
      this.el.replaceChildren();
      return;
    }
    // A readout another has replaced says nothing of its failures: they may be the last recording's.
    const failed = (e: unknown) => {
      if (seq === this.#seq && !isAbort(e)) this.#host.fail(e);
    };
    const lines: HTMLElement[] = [];
    const line: Line = (...parts) => {
      const div = lineOf(parts);
      lines.push(div);
      return div;
    };
    const trim = this.#host.trimmed();
    if (trim) {
      const step = readingStep(l.info, [trim.channel]);
      const [from, to] = [trim.from, trim.to].map((t) => formatInterval(t, l.info.timebase, step));
      line(item(`${trim.name} kept`, `${from} to ${to}`));
    }
    if (shown && a !== null && !(await this.#cursorLines(seq, l, { a, b }, line, failed))) return;
    let detail: Record<string, unknown> | null = null;
    if (a === null || b === null || a === b) this.#measuring.stop();
    else {
      const read = await this.#betweenLines(seq, l, { start: Math.min(a, b), end: Math.max(a, b) }, line, () => this.el.replaceChildren(...lines), failed);
      if (read === false) return;
      detail = read;
    }
    if (seq !== this.#seq) return;
    if (trim || a !== null) {
      const clear = Object.assign(document.createElement("button"), { type: "button", className: "clear", textContent: "Clear" });
      clear.setAttribute("part", "clear-button");
      clear.setAttribute("aria-label", trim ? `Clear the trim of ${trim.name}` : "Clear the cursors");
      clear.addEventListener("click", () => {
        this.#host.clearMarks();
        // The button goes with what it cleared.
        this.#host.back();
      });
      lines[0].append(" ", clear);
    }
    this.el.replaceChildren(...lines);
    if (!due || !detail) return;
    const statistics = await this.#measuring.last?.all;
    if (!statistics || this.#due !== due) return;
    this.#due = null;
    this.#host.emit("tickwave-select", { ...detail, statistics });
  }

  /** Cursor A's time, and B's and the time between where B is placed; then each analog channel's
   * value at them and each digital channel's pulse at A. False where a later readout overtook this
   * one, or a read failed. */
  async #cursorLines(
    seq: number,
    l: Loaded,
    { a, b }: { a: number; b: number | null },
    line: Line,
    failed: (e: unknown) => void,
  ): Promise<boolean> {
    const tb = l.info.timebase;
    // Cursors are tied to no channel: the finest source's tick.
    const free = readingStep(l.info);
    const parts: (string | Node)[] = [item("A", formatInterval(a, tb, free))];
    if (b !== null) {
      parts.push(item("B", formatInterval(b, tb, free)));
      const dt = b - a;
      const rate = formatRate(1, Math.abs(dt), tb, 1, free);
      parts.push(item("Δt", formatInterval(dt, tb, free) + (rate ? ` (${rate})` : "")));
    }
    line(...parts);
    // Each analog channel's value at the cursors, to the digit of one code step.
    for (const t of this.#host.plot.drawn) {
      const c = t.channel;
      if (c.kind !== "analog") continue;
      const at = (tick: number) => valueAt(l, t.index, tick);
      let values: (number | null)[];
      try {
        values = await Promise.all([at(a), b !== null ? at(b) : null]);
      } catch (e) {
        failed(e);
        return false;
      }
      if (seq !== this.#seq) return false;
      const parts: (string | Node)[] = [this.#host.plot.shownName(c)];
      // A recording stores NaN samples as the source had them; no figure says that better than "–".
      const figure = (v: number | null) => (v === null || !Number.isFinite(v) ? "–" : formatValue(v, c.resolution, c.unit, c.significant));
      parts.push(item("A", figure(values[0])));
      if (b !== null) {
        parts.push(item("B", figure(values[1])));
        const [x, y] = values;
        if (x !== null && y !== null) parts.push(item("Δ", Number.isFinite(x) && Number.isFinite(y) ? formatDifference(x, y, c.resolution, c.unit, c.significant) : "–"));
      }
      // Where the recording gives its values no unit, its line says so rather than leave it out.
      if (c.unit === "") parts.push(NO_UNIT);
      line(...parts);
    }
    // Each digital channel's pulse at cursor A, as the label at the pointer gives it.
    for (const t of this.#host.plot.drawn) {
      let c = t.channel;
      if (c.kind !== "digital" || (!c.paged && !inChannel(c, a))) continue;
      let f: PulseFigures;
      try {
        const e = await l.source.edges(t.index, a, a + 1);
        // A channel whose gaps are in pages knows them around the cursor from the answer.
        c = spanned(c, e.listed);
        if (c.kind !== "digital" || !inChannel(c, a)) continue;
        const known = knownSpan(c, a);
        f = pulseFigures(await completePulse(l.source, t.index, c, pulseFromEdges(e, c, a, a + 1, known, a), a, known), tb, known, channelM(c));
      } catch (e) {
        failed(e);
        return false;
      }
      if (seq !== this.#seq) return false;
      const parts: (string | Node)[] = [this.#host.plot.shownName(c), item(f.level, f.width)];
      if (f.inverseWidth) parts.push(item("1/width", f.inverseWidth));
      if (f.period) parts.push(item("period", f.period), fig(f.frequency ?? "–"), item("duty", f.duty ?? "–"));
      line(...parts);
    }
    return true;
  }

  /** From A to B, each digital channel's edges and periods and each analog channel's statistics,
   * each line waiting where its figures go, shown by `show`, until they are read: an analog
   * channel's come in their own time, which may take every sample, so not while a cursor is
   * dragged. What `tickwave-select` gives but for those; false where a later readout overtook this
   * one, or a read failed. */
  async #betweenLines(
    seq: number,
    l: Loaded,
    { start, end }: { start: number; end: number },
    line: Line,
    show: () => void,
    failed: (e: unknown) => void,
  ): Promise<Record<string, unknown> | false> {
    const tb = l.info.timebase;
    const name = (t: Track) => this.#host.plot.shownName(t.channel);
    const digital = this.#host.plot.drawn.filter((t) => t.channel.kind === "digital");
    const waiting = digital.map((t) => line(`${name(t)} from A to B`, fig("…")));
    const analog = this.#host.plot.drawn.filter((t) => t.channel.kind === "analog" && t.channel.statistics && l.source.statistics);
    const measured = this.el.hasAttribute("aria-busy") ? null : this.#measuring.of(l, { start, end }, analog);
    analog.forEach((t, i) => {
      const items = (s: SpanStatistics | null) => [name(t), ...statisticsItems(t, measured?.atMost ?? 0, s)];
      const div = line(...items(null));
      measured?.figures[i].then((s) => {
        // Fewer words than the figures it waited for: as tall as it was.
        if (s.integral === null) div.style.minHeight = `${div.getBoundingClientRect().height}px`;
        div.replaceChildren(...lineOf(items(s)).childNodes);
      }, failed);
    });
    show();
    // The event gives the first's periods, all that is read of them where the reader sees none.
    const timed = this.#host.shown() ? digital : digital.slice(0, 1);
    try {
      // Counted from the source's index where it keeps one, and the periods worked out where the
      // edges are read, where the source can: no edge comes to the page then. A period that ends
      // on the later cursor is in it.
      const [counts, gaps, periods] = await Promise.all([
        Promise.all(digital.map((t) => l.source.edgeCount?.(t.index, start, end) ?? l.source.edges(t.index, start, end).then((e) => countEdges(e.ticks, start, end)))),
        Promise.all(digital.map((t) => gapsIn(l, t.index, start, end))),
        Promise.all(timed.map((t) => periodsOf(l, t.index, start, end + 1))),
      ]);
      if (seq !== this.#seq) return false;
      digital.forEach((t, i) => {
        const stats = periods[i];
        const times = stats ? periodItems(stats, tb, channelM(t.channel)) : ["fewer than two rising edges"];
        waiting[i].replaceChildren(...lineOf([`${name(t)} from A to B`, fig(`${formatCount(counts[i])} edge${counts[i] === 1 ? "" : "s"}`), ...times, ...gapNote(gaps[i])]).childNodes);
      });
      const [first, stats] = [digital[0]?.channel, periods[0]];
      return {
        start,
        end,
        duration: formatInterval(end - start, tb, readingStep(l.info)),
        edges: Object.fromEntries(digital.map((t, i) => [t.channel.name, counts[i]])),
        periods: stats ? { channel: first.name, ...selectedPeriods(stats, channelM(first)), rate: formatClockRate(stats, tb, channelM(first)), period: formatClockPeriod(stats, tb, channelM(first)) } : null,
      };
    } catch (e) {
      failed(e);
      return false;
    }
  }
}
