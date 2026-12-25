// A view's readout under the plot: the cursors' times, each channel's value or pulse at them and
// each digital channel's periods between them, and the selection's span, edge counts and the
// periods of the channel it measures, and where a span holds gaps, how many. Each line is read
// from the recording; one overtaken by the next says nothing more.

import { clockNote, countEdges, formatClockPeriod, formatClockRate, formatCount, formatDifference, formatInterval, formatRate, formatSourceInterval, formatValue, periodStats, type PeriodStats } from "../readouts.ts";
import { isMergePreview } from "../merge-preview.ts";
import { completePulse, knownSpan, pulseFigures, pulseFromEdges, type PulseFigures } from "../probe.ts";
import type { Plot } from "../render/plot.ts";
import type { Track } from "../render/track.ts";
import { channelM, channelSampleTick, gapsMeeting, inChannel, isAbort, readingStep, sampleHolding, sourceEdges, spanned, type AnalogChannel, type Ratio, type RecordingInfo, type SpanStatistics } from "../source.ts";
import type { Loaded } from "./base.ts";
import { held, lineOf } from "./dom.ts";
import { PairReadout, type PairsHost } from "./pair-readout.ts";
import type { Trimmed } from "./shaping.ts";
import type { PairEnd } from "../pairs.ts";
import { toTicks, typedTime } from "../time.ts";

/** An analog channel's line where the recording gives its values no unit. */
export const NO_UNIT = "no unit";

/** Cursor A's line after a tap placed it, which places nothing else: the next tap places B. */
export const TAP_AGAIN = "Tap again to place B";

/** The most samples a selection's readout reads for the analog channels it measures, all of them
 * together: a channel whose overview keeps no sums needs every sample of the span. */
const SAMPLES_AT_MOST = 4_000_000;

/** What the readout needs of the view it reads. */
export interface ReadoutHost {
  readonly plot: Plot;
  loaded(): Loaded | null;
  /** Takes back the trim just made (`trimmed`), else removes both cursors and the selection. */
  clearMarks(): void;
  /** The trim just made, where the view shapes and one was. */
  trimmed(): Trimmed | null;
  /** Gives the focus back to the plot. */
  back(): void;
  /** Moves a cursor to `tick` and shows it there; or where the recording doesn't reach it, says so
   * and gives false. */
  moveCursor(which: "a" | "b", tick: number): boolean;
  /** Says `text` over the plot. */
  say(text: string): void;
  emit(name: string, detail: unknown): void;
  fail(e: unknown): void;
  /** What the view does to the channels it shapes, and where a pair of edges is shown. */
  readonly pairs: Pick<PairsHost, "shape" | "goToPair" | "stepsChanged">;
  /** The channel each cursor was last placed on, by its index; -1 for none. */
  cursorsOn(): { a: number; b: number };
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

/** What a readout names an integral over time that is a quantity of its own: a line between the
 * cursors gives it, where volt-seconds would say nothing. */
const TOTALS: ReadonlySet<string> = new Set(["charge", "energy"]);

/** A span's analog channels being measured, or measured. */
interface Measured {
  readonly info: RecordingInfo;
  /** The span and the channels, in words, to tell it from another. */
  readonly of: string;
  /** The most samples read for each. */
  readonly atMost: number;
  readonly figures: readonly Promise<SpanStatistics>[];
  /** Them all, by channel name; null where the selection went first, or a read failed. */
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
  /** The track whose periods the selection's readout gives; -1 for none. */
  #periodChannel = -1;
  /** The latest readout's number: one overtaken by a later one says nothing more. */
  #seq = 0;
  /** Cursor A was placed by a tap: its line says the next tap places B, until B is placed. */
  tapped = false;
  readonly #selected = new Measuring();
  readonly #between = new Measuring();
  /** The height it keeps once laid out, in CSS pixels: a cursor's line at first, and as tall as it
   * has been since, so a cursor moves nothing under the view, and after a selection's first
   * readout, nothing else does. Zero until it is laid out. */
  #room = 0;
  /** What the pairs' answer takes of its height besides. */
  #pairsRoom = 0;
  /** Its room was taken before the recording's footer came, with a stand-in time. */
  #early = false;
  /** A cursor's time is being typed: the lines stay as they are until it is done. */
  #typing = false;
  /** A cursor is being dragged: whether it has moved since the lines now being read were asked for,
   * or null where none are. */
  #moved: boolean | null = null;
  /** Every pair like the cursors', shown after `#head` while it is open. */
  readonly pairs: PairReadout;
  /** The line of the cursors, or one of its own for the pairs' button where they aren't placed. */
  #head: HTMLElement | null = null;

  constructor(el: HTMLElement, host: ReadoutHost) {
    this.el = el;
    this.#host = host;
    this.pairs = new PairReadout({
      ...host.pairs,
      loaded: () => host.loaded(),
      name: (i) => host.plot.shownName(host.loaded()!.info.channels[i]),
      selection: () => host.plot.selection,
      say: (text) => host.say(text),
      fail: (e) => host.fail(e),
    });
  }

  /** The periods are the first digital row's, as a recording's rows are first laid out. */
  measureFirstDigital(): void {
    this.#periodChannel = this.#host.plot.drawn.findIndex((t) => t.channel.kind === "digital");
  }

  /** Empties it, and stops any readout under way. */
  clear(): void {
    this.#seq++;
    this.#typing = false;
    this.#selected.stop();
    this.#between.stop();
    this.pairs.close();
    this.#head = null;
    this.#set([]);
  }

  /** Takes its room where it has none yet and is laid out: a cursor's line, measured as stand-ins
   * in a readout of their own beside it, and again once the footer gives the line's time where it
   * was taken before. A selection's further lines then grow it the first time they come (`#hold`). */
  keepRoom(): void {
    const l = this.#host.loaded();
    if ((this.#room > 0 && !(l && this.#early)) || this.el.getClientRects().length === 0) return;
    const probe = this.el.cloneNode(false) as HTMLElement;
    probe.removeAttribute("aria-live");
    probe.setAttribute("aria-hidden", "true");
    probe.style.cssText = `position: absolute; visibility: hidden; width: ${this.el.getBoundingClientRect().width}px`;
    probe.append(this.#standIn(l));
    this.el.after(probe);
    const stand = probe.getBoundingClientRect().height;
    probe.remove();
    this.#room = Math.max(this.#room, Math.ceil(stand));
    this.#early = !l;
    this.#hold();
  }

  /** Cursor A's line as `#cursorLines` lays it out, with the tap hint's words and Clear: its time
   * as wide as the recording's length reads, or before the footer, a time of one figure. */
  #standIn(l: Loaded | null): HTMLElement {
    const time = l ? formatInterval(l.info.length, l.info.timebase, readingStep(l.info)) : formatInterval(0, { num: 1, den: 1 });
    const clear = Object.assign(document.createElement("button"), { type: "button", className: "clear", textContent: "Clear" });
    const line = lineOf([item("A", time), TAP_AGAIN]);
    line.append(" ", clear);
    return line;
  }

  /** Lets its room go, for another recording, whose readouts take their own. */
  forgetRoom(): void {
    this.#room = 0;
    this.#early = false;
    this.el.style.minHeight = "";
  }

  /** As tall as it has been since it took its room. */
  #hold(): void {
    if (this.#room === 0) return;
    const pairs = this.pairs.takeRoom();
    // The answer closed gives its room back, which the height would still hold.
    if (pairs < this.#pairsRoom) this.el.style.minHeight = `${this.#room + pairs}px`;
    this.#pairsRoom = pairs;
    this.#room = Math.max(this.#room, Math.ceil(this.el.getBoundingClientRect().height - pairs));
    this.el.style.minHeight = `${this.#room + pairs}px`;
  }

  /** The lines while a cursor is dragged: read again for where it is each time the last ones are
   * in, and not read out until `rest`. */
  follow(): void {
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

  /** The dragged cursor is let go. */
  rest(): void {
    this.el.removeAttribute("aria-busy");
    void this.render();
  }

  /** The lines for the cursors and the selection, read from the recording; with `announce`,
   * `tickwave-select` once the selection's figures are in. */
  async render(announce = false): Promise<void> {
    const seq = ++this.#seq;
    const l = this.#host.loaded();
    if (!l) return;
    // A readout another has replaced says nothing of its failures: they may be the last recording's.
    const failed = (e: unknown) => {
      if (seq === this.#seq && !isAbort(e)) this.#host.fail(e);
    };
    this.pairs.refresh();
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
    const { a, b } = this.#host.plot.cursors;
    const at = lines.length;
    if (a !== null && !(await this.#cursorLines(seq, l, { a, b }, line, failed))) return;
    if (a === null && this.pairs.open) line();
    const head = lines[at] ?? null;
    if (this.pairs.open || (b !== null && this.#host.plot.drawn.some((t) => t.channel.kind === "digital"))) head.append(" ", this.#everyPair());
    const sel = this.#host.plot.selection;
    if (!sel) this.#selected.stop();
    if (b === null) this.#between.stop();
    let detail: Record<string, unknown> | null = null;
    if (sel) {
      const read = await this.#selectionLines(seq, l, sel, line, () => this.#set(lines, head), failed);
      if (read === false) return;
      detail = read;
    }
    if (seq !== this.#seq) return;
    if (trim || a !== null || sel) {
      const clear = Object.assign(document.createElement("button"), { type: "button", className: "clear", textContent: "Clear" });
      clear.setAttribute("part", "clear-button");
      clear.setAttribute("aria-label", trim ? `Clear the trim of ${trim.name}` : "Clear the cursors and the selection");
      clear.addEventListener("click", () => {
        this.#host.clearMarks();
        // The button goes with what it cleared.
        this.#host.back();
      });
      lines[0].append(" ", clear);
    }
    this.#set(lines, head);
    if (!announce || !detail || !sel) return;
    const statistics = await this.#selected.last?.all;
    if (statistics) this.#host.emit("tickwave-select", { ...detail, statistics });
  }

  /** Cursor A's time, and B's and the time between where B is placed; then each analog channel's
   * value at them, each digital channel's pulse at A, and where B is placed, each digital channel's
   * periods between them. False where a later readout overtook this one, or a read failed. */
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
    const parts: (string | Node)[] = [item("A", this.#time("a", formatInterval(a, tb, free), tb))];
    if (b !== null) {
      parts.push(item("B", this.#time("b", formatInterval(b, tb, free), tb)));
      const dt = b - a;
      const rate = formatRate(1, Math.abs(dt), tb, 1, free);
      parts.push(item("Δt", formatInterval(dt, tb, free) + (rate ? ` (${rate})` : "")));
    } else if (this.tapped) parts.push(TAP_AGAIN);
    line(...parts);
    const totals = b === null ? null : this.#totals(l, Math.min(a, b), Math.max(a, b), failed);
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
        const total = totals?.places.get(t);
        if (total) parts.push(total);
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
    if (b === null) return true;
    // Each digital channel's periods between the cursors, as the selection's readout gives one's, but
    // for a period that ends on the later cursor, which a selection's end leaves out.
    const digital = this.#host.plot.drawn.filter((t) => t.channel.kind === "digital");
    const [from, to] = a <= b ? [a, b] : [b, a];
    let stats: (PeriodStats | null)[];
    let gaps: number[];
    try {
      [stats, gaps] = await Promise.all([Promise.all(digital.map((t) => periodsOf(l, t.index, from, to + 1))), Promise.all(digital.map((t) => gapsIn(l, t.index, from, to)))]);
    } catch (e) {
      failed(e);
      return false;
    }
    if (seq !== this.#seq) return false;
    digital.forEach((t, i) => {
      const s = stats[i];
      line(`${this.#host.plot.shownName(t.channel)} from A to B`, ...(s ? periodItems(s, tb, channelM(t.channel)) : ["fewer than two rising edges"]), ...gapNote(gaps[i]));
    });
    totals?.read();
    return true;
  }

  /** Where the charge or the energy between the cursors goes, for each current or power drawn: a "…"
   * until `read`, which goes through every sample, so it is asked for after the line's other figures,
   * and not while a cursor is dragged. */
  #totals(l: Loaded, start: number, end: number, failed: (e: unknown) => void): { places: Map<Track, Node>; read: () => void } {
    const summed = this.#host.plot.drawn.filter((t) => t.channel.kind === "analog" && TOTALS.has(t.channel.statistics?.names[4] ?? "") && l.source.statistics);
    const show = (t: Track, s: SpanStatistics | null) => {
      const c = t.channel as AnalogChannel;
      const { names, unit } = c.statistics!;
      const text = s === null ? "…" : s.integral === null ? "too many samples" : s.samples === 0 ? "–" : formatValue(s.integral, null, unit, c.significant);
      return item(names[4], held(text, [widestValue(c, t.wholeRange(), null, unit)]));
    };
    const places = new Map(
      summed.map((t) => {
        const place = document.createElement("span");
        place.append(show(t, null));
        return [t, place];
      }),
    );
    const read = () => {
      if (this.el.hasAttribute("aria-busy")) return;
      const { figures } = this.#between.of(l, { start, end }, summed);
      summed.forEach((t, i) => void figures[i].then((s) => places.get(t)!.replaceChildren(show(t, s)), failed));
    };
    return { places, read };
  }

  /** Cursor `which`'s time, `shown`: a button that turns into a box to type another in, which moves
   * the cursor there. */
  #time(which: "a" | "b", shown: string, tb: Ratio): HTMLElement {
    const button = Object.assign(document.createElement("button"), { type: "button", className: "time", textContent: shown, title: "Type a time" });
    button.setAttribute("part", "cursor-time");
    button.addEventListener("click", () => {
      const box = Object.assign(document.createElement("input"), { type: "text", className: "time", value: shown, spellcheck: false, autocomplete: "off" });
      box.setAttribute("part", "cursor-time");
      box.setAttribute("aria-label", `Time of cursor ${which.toUpperCase()}`);
      box.style.width = `${button.getBoundingClientRect().width}px`;
      const close = (back: boolean) => {
        if (!this.#typing) return;
        this.#typing = false;
        void this.render();
        if (back) this.#host.back();
      };
      /** Whether the cursor went where the box says. */
      const take = (): boolean => {
        const t = typedTime(box.value, shown);
        if (!t) this.#host.say('Write a time as "12.4 ms"');
        return t !== null && this.#host.moveCursor(which, toTicks(t, tb));
      };
      box.addEventListener("keydown", (e) => {
        if (e.key === "Escape") close(true);
        else if (e.key === "Enter") {
          if (box.value === shown || take()) close(true);
          else box.setAttribute("aria-invalid", "true");
        } else return;
        e.preventDefault();
        e.stopPropagation();
      });
      box.addEventListener("input", () => box.removeAttribute("aria-invalid"));
      // A phone's keyboard put away takes the time as Enter does. The focus going to something else
      // leaves the cursor where it is: a press on the plot has its own place in mind.
      box.addEventListener("blur", (e) => {
        if (this.#typing && e.relatedTarget === null && box.value !== shown) take();
        close(false);
      });
      this.#typing = true;
      button.replaceWith(box);
      box.focus();
      box.select();
    });
    return button;
  }

  /** The selection's span, then its edge counts by channel and the periods of the one chosen, and
   * each analog channel's statistics, each waiting where its figures go, shown by `show`, until
   * they are read: an analog channel's come in their own time. What `tickwave-select` gives but for
   * those; false where a later readout overtook this one, or a read failed. */
  async #selectionLines(
    seq: number,
    l: Loaded,
    sel: { start: number; end: number },
    line: Line,
    show: () => void,
    failed: (e: unknown) => void,
  ): Promise<Record<string, unknown> | false> {
    const tb = l.info.timebase;
    // The selection is tied to no channel: the finest source's tick.
    const free = readingStep(l.info);
    line(item("Selection", `${formatInterval(sel.start, tb, free)} to ${formatInterval(sel.end, tb, free)}`), item("Δt", formatInterval(sel.end - sel.start, tb, free)));
    const digital = this.#host.plot.drawn.filter((t) => t.channel.kind === "digital");
    const chosen = Math.max(0, digital.indexOf(this.#host.plot.drawn[this.#periodChannel]));
    // Each line as it will be, a "…" in the figures' font where a figure goes, so neither grows
    // as the figures come: the counts by channel, and the periods with their menu.
    const counts = digital.length > 0 ? line(...digital.map((t) => item(this.#host.plot.shownName(t.channel), "…"))) : null;
    const select = document.createElement("select");
    select.setAttribute("aria-label", "Channel for periods");
    for (const t of digital) select.append(new Option(this.#host.plot.shownName(t.channel), String(t.index)));
    select.selectedIndex = chosen;
    select.addEventListener("change", () => {
      this.#periodChannel = this.#host.plot.drawn.findIndex((t) => t.index === Number(select.value));
      void this.render();
    });
    const label = document.createElement("label");
    label.append("Periods of", select);
    const waiting = fig("…");
    const periods = digital.length > 0 ? line(label, waiting) : null;
    const analog = this.#host.plot.drawn.filter((t) => t.channel.kind === "analog" && t.channel.statistics && l.source.statistics);
    const measured = this.#selected.of(l, sel, analog);
    analog.forEach((t, i) => {
      const items = (s: SpanStatistics | null) => [this.#host.plot.shownName(t.channel), ...statisticsItems(t, measured.atMost, s)];
      const div = line(...items(null));
      measured.figures[i].then((s) => {
        // Fewer words than the figures it waited for: as tall as it was.
        if (s.integral === null) div.style.minHeight = `${div.getBoundingClientRect().height}px`;
        div.replaceChildren(...lineOf(items(s)).childNodes);
      }, failed);
    });
    show();
    try {
      // Each channel's count from the source's index where it keeps one, and the periods of
      // the channel the readout measures worked out where its edges are read, where the source
      // can: no edge comes to the page then. A period that ends as the span does is in it.
      const measured = digital[chosen]?.index;
      const [ns, gaps, stats] = await Promise.all([
        Promise.all(
          digital.map((t) =>
            l.source.edgeCount ? l.source.edgeCount(t.index, sel.start, sel.end) : l.source.edges(t.index, sel.start, sel.end).then((e) => countEdges(e.ticks, sel.start, sel.end)),
          ),
        ),
        Promise.all(digital.map((t) => gapsIn(l, t.index, sel.start, sel.end))),
        measured === undefined ? Promise.resolve(null) : periodsOf(l, measured, sel.start, sel.end + 1),
      ]);
      if (seq !== this.#seq) return false;
      const edgeCounts: Record<string, number> = {};
      counts?.replaceChildren();
      digital.forEach((t, i) => {
        const n = ns[i];
        edgeCounts[t.channel.name] = n;
        if (i > 0) counts!.append(" ");
        counts!.append(item(this.#host.plot.shownName(t.channel), [`${formatCount(n)} edge${n === 1 ? "" : "s"}`, ...gapNote(gaps[i])].join(", ")));
      });
      waiting.remove();
      let periodDetail: Record<string, unknown> | null = null;
      if (stats) {
        const m = channelM(digital[chosen].channel);
        const rate = formatClockRate(stats, tb, m);
        const period = formatClockPeriod(stats, tb, m);
        // A space before each, as a line has between its parts, for the live region.
        periods!.append(...periodItems(stats, tb, m).flatMap((p) => [" ", p]));
        periodDetail = { channel: digital[chosen].channel.name, ...selectedPeriods(stats, m), rate, period };
      } else periods?.append("fewer than two rising edges");
      periods?.append(...gapNote(gaps[chosen] ?? 0).flatMap((p) => [" ", p]));
      return { start: sel.start, end: sel.end, duration: formatInterval(sel.end - sel.start, tb, free), edges: edgeCounts, periods: periodDetail };
    } catch (e) {
      failed(e);
      return false;
    }
  }

  /** Puts `lines` in place of those there, with the pairs' answer after `head` while it is open: that
   * stays where it is, as the focus may be in it. */
  #set(lines: HTMLElement[], head: HTMLElement | null = null): void {
    if (this.#typing) return;
    this.#head = head;
    const pairs = this.pairs.el;
    if (this.pairs.open && head) {
      if (pairs.parentElement !== this.el) this.el.append(pairs);
      for (const c of [...this.el.children]) if (c !== pairs) c.remove();
      const after = lines.indexOf(head) + 1;
      pairs.before(...lines.slice(0, after));
      pairs.after(...lines.slice(after));
    } else this.el.replaceChildren(...lines);
    this.#hold();
  }

  /** The button that finds every pair of edges like the two the cursors are on, and pressed again,
   * closes the answer. */
  #everyPair(): HTMLElement {
    const button = Object.assign(document.createElement("button"), { type: "button", className: "every", textContent: "Every pair like this" });
    button.setAttribute("part", "button pairs-button");
    button.setAttribute("aria-pressed", String(this.pairs.open));
    const press = async () => {
      if (this.pairs.open) {
        this.pairs.close();
        // Without cursors its line had the button alone.
        if (this.#host.plot.cursors.a === null) {
          this.#host.back();
          return void this.render();
        }
      } else {
        const ends = await this.#cursorEnds();
        if (!ends || this.pairs.open || !button.isConnected) return;
        this.pairs.ask(ends);
        this.#head!.after(this.pairs.el);
      }
      button.setAttribute("aria-pressed", String(this.pairs.open));
      this.#hold();
    };
    button.addEventListener("click", () => void press().catch((e: unknown) => this.#host.fail(e)));
    return button;
  }

  /** The edges the cursors are on, the earlier first; null, having said why, where they aren't both
   * on one or the recording's can't be paired. */
  async #cursorEnds(): Promise<[PairEnd, PairEnd] | null> {
    const l = this.#host.loaded();
    const { a, b } = this.#host.plot.cursors;
    if (!l || a === null || b === null) return null;
    if (!l.source.pairs) {
      this.#host.say(isMergePreview(l.src) ? "Save the merge first, then pair its edges" : "This recording's edges can't be paired here");
      return null;
    }
    const on = this.#host.cursorsOn();
    const digital = this.#host.plot.drawn.filter((t) => t.channel.kind === "digital").map((t) => t.index);
    const ends: PairEnd[] = [];
    for (const which of a <= b ? (["a", "b"] as const) : (["b", "a"] as const)) {
      const at = which === "a" ? a : b;
      let end: PairEnd | null = null;
      for (const channel of new Set([...digital.filter((i) => i === on[which]), ...digital])) {
        const { level, ticks } = await l.source.edges(channel, at, at + 1);
        if (ticks.length > 0) {
          end = { channel, kind: level === 0 ? "rise" : "fall" };
          break;
        }
      }
      if (!end) {
        this.#host.say(`Put cursor ${which.toUpperCase()} on an edge first`);
        return null;
      }
      ends.push(end);
    }
    return this.#host.loaded() === l ? [ends[0], ends[1]] : null;
  }
}
