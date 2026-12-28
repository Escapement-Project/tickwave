// The list A to B, in the shelf's list: a row for each channel shown, with what it does between the
// cursors and its trace over that stretch, analog channels first and digital ones after them. With
// one cursor, what each channel reads at it. Its figures are read as the cursors move and written
// in place, each in the room its widest form takes, so no row moves another.

import { clockNote, formatClockPeriod, formatClockRate, formatCount, formatInterval, formatRate, type CyclesAsk } from "../readouts.ts";
import type { PulseFigures } from "../probe.ts";
import type { Plot } from "../render/plot.ts";
import { SmallTraces } from "../render/small.ts";
import type { Track } from "../render/track.ts";
import { channelM, isAbort, readingStep, type AnalogChannel, type DigitalChannel, type SpanStatistics } from "../source.ts";
import type { Loaded } from "./base.ts";
import { el } from "./dom.ts";
import { icon } from "./icons.ts";
import { analogCells, analogHeads, COLUMNS, copiedTable, digitalCells, digitalHeads, mayNote, noteOf, PULSE_HEADS, pulseCells, widestAnalog, widestDigital, widestPulse, type Cell, type Goes } from "./measure-rows.ts";
import { between, cyclesOver, edgesIn, Measuring, periodPlace, pulseAt, samplePlace, selectedPeriods, valueAt, type Between, type Measured, type Span } from "./measured.ts";

/** A row's height, CSS pixels, and on a phone; and what a line under its name adds. */
const ROW = 26;
const PHONE_ROW = 34;
const NOTE = 14;
/** The room between two columns, and before the first, and how much of it is after a figure, for
 * the button it may stand in. */
const PAD = 14;
const AFTER = 5;
/** How wide the names' column gets, there too, and the least room for the traces. */
const NAMES = { least: 58, most: 190, phone: 92 } as const;
const TRACE = 120;
/** How much of A to B a trace shows on either side of it. */
const AROUND = 0.12;
/** How long the last figures stand after the cursors moved before they give way to "…", ms: most
 * are in by then. */
const LATE_MS = 120;

export const MEASURE_CSS = `
.measure { height: 100%; box-sizing: border-box; overflow: auto; font-size: 13px; scrollbar-width: thin; overscroll-behavior: contain; }
.measure:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -2px; }
.measure table { table-layout: fixed; border-spacing: 0; }
.measure .ruler { position: absolute; width: 0; height: 0; overflow: hidden; visibility: hidden; white-space: nowrap; }
.measure .ruler .name { font-weight: 600; }
.measure .ruler .head { font-size: 12.5px; }
.measure :is(th, td) { box-sizing: border-box; height: ${ROW}px; padding: 0 ${AFTER}px 0 ${PAD - AFTER}px; overflow: hidden; border-bottom: 1px solid var(--hair, GrayText); text-align: right; white-space: nowrap; }
.measure .noted > * { height: ${ROW + NOTE}px; padding-bottom: ${NOTE}px; }
.measure .heads th { color: var(--ink-2, GrayText); font-weight: 400; font-size: 12.5px; }
.measure th:first-child { position: sticky; left: 0; z-index: 1; padding-left: ${PAD}px; padding-right: 0; background: var(--page, Canvas); text-align: left; font-weight: 600; text-overflow: ellipsis; }
.measure .noted th { overflow: visible; }
.measure .noted th > span { display: block; overflow: hidden; text-overflow: ellipsis; }
.measure .note { position: absolute; left: ${PAD}px; bottom: 3px; color: var(--ink-2, GrayText); font-weight: 400; font-size: 12px; line-height: 14px; }
.measure td.words { color: var(--ink-2, GrayText); text-align: left; text-overflow: ellipsis; }
.measure button { min-height: 0; height: 22px; margin: 0 -${AFTER}px; padding: 0 ${AFTER}px; border: 0; border-radius: 4px; background: none; }
.measure .go { text-decoration: underline; text-decoration-color: var(--rule, GrayText); text-underline-offset: .25em; }
.measure button:hover, .measure .go[aria-pressed=true] { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.measure .go[aria-pressed=true] { text-decoration-color: currentColor; }
.measure .go[aria-pressed=true]:focus-visible { outline-color: var(--ink, CanvasText); outline-offset: -2px; }
.measure .turn { display: inline-flex; align-items: center; gap: 2px; }
.measure .turn .ic { width: 12px; height: 12px; }
.measure .turn.falls .ic { transform: rotate(180deg); }
.measure .trace { padding: 0 0 0 ${PAD - AFTER}px; vertical-align: top; }
.measure canvas { display: block; background: var(--surface, Canvas); }
.narrow .measure :is(th, td) { height: ${PHONE_ROW}px; }
.narrow .measure .noted > * { height: ${PHONE_ROW + NOTE}px; }
.narrow .measure button { height: ${PHONE_ROW - 2}px; }
.list .what .quiet { margin-left: 5px; color: var(--ink-2, GrayText); font-size: 13.5px; }
.narrow .list .names:has(.quiet) { overflow: hidden; line-height: 18px; white-space: nowrap; text-overflow: ellipsis; }
.narrow .list .what .quiet { font-size: 13px; }
.narrow .list .quiet .comma { display: none; }
.narrow .list .quiet .rate { display: block; margin-left: 0; }
`;

/** What the list needs of the view it is of. */
export interface MeasureHost {
  plot(): Plot;
  loaded(): Loaded | null;
  /** Whether the reader sees it. */
  shown(): boolean;
  /** Brings a stretch of a channel into sight, or one tick, and gives what takes the view back. */
  see(stretch: Span, channel: number): () => void;
  /** Lights a stretch of the plot, or none. */
  light(stretch: Span | null): void;
  emit(name: string, detail: unknown): void;
  fail(e: unknown): void;
}

/** A figure read, and the stretch it is of. */
interface Of<T> {
  readonly of: string;
  readonly is: T;
}

interface Line {
  readonly track: Track;
  readonly c: AnalogChannel | DigitalChannel;
  readonly row: HTMLTableRowElement;
  /** What it says beneath its name, where it may come to say something. */
  readonly note: HTMLElement | null;
  readonly top: number;
  readonly height: number;
  readonly trace: { readonly canvas: HTMLCanvasElement; readonly traces: SmallTraces } | null;
  cells: readonly Cell[];
  at: Of<readonly (number | null)[]> | null;
  statistics: Of<SpanStatistics> | null;
  between: Of<Between> | null;
  pulse: Of<PulseFigures | null> | null;
}

export class MeasureList {
  readonly el = el("div", "measure");
  /** What stands beside the list's name: how long A to B is and the rate that is, or where A is. */
  readonly quiet = el("span", "quiet figures");
  readonly #host: MeasureHost;
  /** The latest reading's number: one overtaken by a later one says nothing more. */
  #seq = 0;
  #reading: Promise<unknown> = Promise.resolve();
  readonly #measuring = new Measuring();
  /** The cursors `tickwave-select` is still owed for: whichever reading has their figures first
   * tells the page, once, and none does once they have moved. */
  #owed: string | null = null;
  /** A cursor is being dragged: whether it has moved since the figures now being read were asked
   * for, or null where none are. */
  #dragging = false;
  #moved: boolean | null = null;
  /** The cursors, in words, and whether what was read for others may no longer stand. */
  #of = "";
  #late = false;
  #lateTimer = 0;
  #from: CyclesAsk["from"] = "rise";
  /** What the table was made for, its columns and how wide each is, and its rows. */
  #made: readonly unknown[] = [];
  #both = false;
  #heads: (readonly string[])[] = [];
  readonly #table = el("table", null);
  #cols: readonly HTMLElement[] = [];
  #widths: number[] = [];
  /** The most characters a figure in each column has room for. */
  #longest: number[] = [];
  /** Where a text's width is read, as only the page's own fonts can say, and those read. */
  readonly #ruler = el("div", "ruler");
  readonly #sizes = new Map<string, number>();
  #least = 0;
  #lines: readonly Line[] = [];
  #atMost = 0;
  #narrow = false;
  /** Where it is scrolled to and how much of it shows. */
  readonly #room = { top: 0, width: 0, height: 0 };
  #frame = 0;
  #seen: { readonly line: Line; readonly goes: Goes; readonly back: () => void } | null = null;
  /** The figure pressed whose place is still looked for. */
  #sought: { readonly line: Line; readonly goes: Goes } | null = null;

  constructor(host: MeasureHost) {
    this.#host = host;
    this.el.setAttribute("part", "measure");
    this.el.setAttribute("role", "region");
    this.el.setAttribute("aria-label", "What each channel does");
    this.el.setAttribute("aria-live", "polite");
    this.el.tabIndex = 0;
    this.#ruler.setAttribute("aria-hidden", "true");
    this.el.append(this.#table, this.#ruler);
    this.el.addEventListener("scroll", () => {
      this.#room.top = this.el.scrollTop;
      this.draw();
    }, { passive: true });
    new ResizeObserver(() => {
      Object.assign(this.#room, { width: this.el.clientWidth, height: this.el.clientHeight });
      this.#fit();
      this.draw();
    }).observe(this.el);
  }

  set narrow(on: boolean) {
    if (on === this.#narrow) return;
    this.#narrow = on;
    this.#made = [];
    void this.render();
  }

  /** Empties it, and stops any reading under way. */
  clear(): void {
    this.#seq++;
    this.#owed = null;
    this.#measuring.stop();
    this.#letGo(false);
    clearTimeout(this.#lateTimer);
    for (const line of this.#lines) line.trace?.traces.clear();
    [this.#lines, this.#made, this.#widths, this.#longest, this.#of] = [[], [], [], [], ""];
    this.#table.replaceChildren();
  }

  /** The figures while a cursor is dragged: read again for where it is each time the last ones are
   * in, and not read out until `rest`. */
  follow(): void {
    this.#owed = null;
    if (!this.#host.shown()) return;
    this.#dragging = true;
    this.el.setAttribute("aria-busy", "true");
    const { a, b } = this.#host.plot().cursors;
    // One passing over the other is on its way to its other side.
    if (a === b && this.#lines.length > 0) return;
    if (this.#moved !== null) {
      this.#moved = true;
      this.#say();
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
    this.#dragging = false;
    this.el.removeAttribute("aria-busy");
    void this.render(announce);
  }

  /** Reads the figures for the cursors where the reader sees them; with `announces`,
   * `tickwave-select` once those from A to B are in, seen or not. */
  async render(announces = false): Promise<void> {
    const seq = ++this.#seq;
    const l = this.#host.loaded();
    const { a, b } = this.#host.plot().cursors;
    const cursors = `${a} ${b}`;
    const announce = announces || this.#owed === cursors;
    this.#owed = announce ? cursors : null;
    const shown = this.#host.shown() && a !== null;
    if (!l || (!announce && !shown)) return this.clear();
    const span = a === null || b === null || a === b ? null : { start: Math.min(a, b), end: Math.max(a, b) };
    const { drawn, tracks } = this.#host.plot();
    const analog = tracks.filter((t) => t.channel.kind === "analog" && t.channel.statistics && l.source.statistics);
    // They may take every sample of the stretch, so not while a cursor is dragged.
    const measured = span && !this.#dragging ? this.#measuring.of(l, span, analog) : null;
    if (!measured) this.#measuring.stop();
    // A reading another has replaced says nothing of its failures: they may be the last
    // recording's.
    const failed = (e: unknown) => {
      if (seq === this.#seq && !isAbort(e)) this.#host.fail(e);
    };
    const betweens = new Map<number, Promise<Between>>();
    const from = this.#from;
    if (shown) {
      this.#stand(l, span !== null);
      this.#moveTo(`${a} ${span && b}`);
      this.#say();
      this.#reading = this.#read(l, span ? [a, b!] : [a], span, measured, betweens).catch(failed);
      await this.#reading;
    }
    if (!span || this.#owed !== cursors) return;
    try {
      const digital = drawn.filter((t) => t.channel.kind === "digital");
      const first = digital[0] as Track | undefined;
      const [counts, cycles] = await Promise.all([
        Promise.all(digital.map(async (t) => (await betweens.get(t.index))?.edges ?? edgesIn(l, t.index, span))),
        // The event gives the first's periods, from rise to rise however the list counts them.
        first && (from === "rise" && betweens.has(first.index) ? betweens.get(first.index)!.then((r) => r.cycles) : cyclesOver(l, first.index, span, "rise")),
      ]);
      const tb = l.info.timebase;
      const stats = cycles?.periods;
      const m = first && channelM(first.channel);
      const statistics = await measured?.all;
      if (!statistics || this.#owed !== cursors) return;
      this.#owed = null;
      this.#host.emit("tickwave-select", {
        ...span,
        duration: formatInterval(span.end - span.start, tb, readingStep(l.info)),
        edges: Object.fromEntries(digital.map((t, i) => [t.channel.name, counts[i]])),
        periods: stats && m ? { channel: first.channel.name, ...selectedPeriods(stats, m), rate: formatClockRate(stats, tb, m), period: formatClockPeriod(stats, tb, m) } : null,
        statistics,
      });
    } catch (e) {
      failed(e);
    }
  }

  /** Reads every row's figures and writes each as it comes. */
  async #read(l: Loaded, ticks: readonly number[], span: Span | null, measured: Measured | null, betweens: Map<number, Promise<Between>>): Promise<void> {
    const [of, seq] = [this.#of, this.#seq];
    this.#atMost = measured?.atMost ?? this.#atMost;
    const write = (line: Line, read: Partial<Pick<Line, "at" | "statistics" | "between" | "pulse">>) => {
      if (seq !== this.#seq) return;
      Object.assign(line, read);
      this.#sayLine(line);
    };
    const one = async (line: Line): Promise<void> => {
      const { index } = line.track;
      if (line.c.kind === "analog") {
        const at = Promise.all(ticks.map((t) => valueAt(l, index, t))).then((is) => write(line, { at: { of, is } }));
        const statistics = measured?.figures.get(index)?.then((is) => write(line, { statistics: { of, is } }));
        await Promise.all([at, statistics]);
      } else if (span) {
        const read = between(l, index, span, this.#from);
        betweens.set(index, read);
        const is = await read;
        write(line, { between: { of: `${of} ${this.#from}`, is } });
      } else {
        const is = await pulseAt(l, index, ticks[0]);
        write(line, { pulse: { of, is } });
      }
    };
    await Promise.all(this.#lines.map(one));
  }

  /** The cursors are at `of` now: what was read elsewhere stands a moment more. */
  #moveTo(of: string): void {
    if (of === this.#of) return;
    this.#of = of;
    this.#letGo(false);
    this.#late = false;
    clearTimeout(this.#lateTimer);
    this.#lateTimer = window.setTimeout(() => {
      this.#late = !this.#dragging;
      if (this.#late) for (const line of this.#lines) this.#sayLine(line);
    }, LATE_MS);
  }

  // The table --------------------------------------------------------------------------------------

  /** The channels it has a row for: those folded away under a decoder too. */
  get #rows(): readonly Track[] {
    return this.#host.plot().tracks.filter((t) => t.channel.kind !== "unavailable");
  }

  /** Has the table hold a row for each channel shown, made again only where they changed. */
  #stand(l: Loaded, both: boolean): void {
    const plot = this.#host.plot();
    const rows = this.#rows;
    const made = [l.info, plot.palette, both, ...rows.flatMap((t) => [t.index, t.channel, plot.shownName(t.channel)])];
    if (made.length === this.#made.length && made.every((v, i) => v === this.#made[i])) return this.#widen(l);
    const again = made[0] === this.#made[0] && both === this.#both;
    for (const line of this.#lines) line.trace?.traces.clear();
    const had = this.#lines;
    [this.#made, this.#both, this.#heads] = [made, both, []];
    if (!again) [this.#widths, this.#longest] = [[], []];
    this.#sizes.clear();
    this.#letGo(false);
    const cols = Array.from({ length: COLUMNS + 2 }, () => el("col", null));
    this.#cols = cols;
    const group = el("colgroup", null);
    group.append(...cols);
    const height = this.#narrow ? PHONE_ROW : ROW;
    let top = 0;
    const lines: Line[] = [];
    const bodies = (["analog", "digital"] as const).flatMap((kind) => {
      const of = rows.filter((t) => t.channel.kind === kind);
      if (of.length === 0) return [];
      const heads = kind === "analog" ? analogHeads(of.map((t) => t.channel as AnalogChannel), both) : both ? digitalHeads(this.#from) : PULSE_HEADS;
      const body = el("tbody", kind);
      body.append(this.#head(heads, kind === "digital" && both));
      this.#heads.push(heads);
      top += height;
      for (const track of of) {
        const line = this.#line(track, both, top, height);
        const same = again && had.find((h) => h.c === line.c);
        if (same) Object.assign(line, { at: same.at, statistics: same.statistics, between: same.between, pulse: same.pulse });
        lines.push(line);
        body.append(line.row);
        top += line.height;
      }
      return [body];
    });
    this.#lines = lines;
    this.#table.replaceChildren(group, ...bodies);
    this.#table.setAttribute("aria-label", both ? "A to B" : "At A");
    this.#widen(l);
  }

  #head(heads: readonly string[], turns: boolean): HTMLTableRowElement {
    const row = el("tr", "heads");
    const cells = heads.map((says, i) => {
      const th = el("th", null, turns && i === 1 ? undefined : says);
      th.scope = "col";
      if (turns && i === 1) th.append(this.#turn());
      return th;
    });
    row.append(el("th", null), ...cells, ...Array.from({ length: COLUMNS + 1 - heads.length }, () => el("td", null)));
    return row;
  }

  /** What has the periods counted from rise to rise or from fall to fall. */
  #turn(): HTMLButtonElement {
    const b = el("button", "turn");
    b.type = "button";
    b.dataset.key = "turn";
    const say = () => {
      const [is, other] = this.#from === "rise" ? ["rise", "fall"] : ["fall", "rise"];
      b.replaceChildren(icon("up"), el("span", null, `${is}s`));
      b.classList.toggle("falls", is === "fall");
      b.title = `Periods from ${is} to ${is}. Press to count them from ${other} to ${other}`;
      b.setAttribute("aria-label", `${is}s, the periods from ${is} to ${is}`);
    };
    b.addEventListener("click", () => {
      this.#from = this.#from === "rise" ? "fall" : "rise";
      this.#letGo(false);
      // Those counted the other way stand no longer.
      this.#late = true;
      for (const line of this.#lines) this.#sayLine(line);
      say();
      void this.render();
    });
    say();
    return b;
  }

  #line(track: Track, both: boolean, top: number, height: number): Line {
    const c = track.channel as AnalogChannel | DigitalChannel;
    const name = this.#host.plot().shownName(c);
    const row = el("tr", "of");
    const head = el("th", null);
    head.scope = "row";
    const words = el("span", null, name);
    words.title = name;
    head.append(words);
    const note = mayNote(c, both) ? el("span", "note") : null;
    if (note) {
      row.classList.add("noted");
      head.append(" ", note);
    }
    row.append(head);
    const canvas = both ? el("canvas", null) : null;
    const last = el("td", "trace");
    if (canvas) {
      canvas.setAttribute("aria-hidden", "true");
      last.append(canvas);
    }
    row.append(last);
    const trace = canvas && { canvas, traces: new SmallTraces({ changed: () => this.draw(), fail: (e) => this.#host.fail(e) }) };
    return { track, c, row, note, top, height: height + (note ? NOTE : 0), trace, cells: [], at: null, statistics: null, between: null, pulse: null };
  }

  /** Has every column hold the widest its figures get over the whole recording; or, where the
   * traces would then be out of sight, over any stretch of as many digits as A to B's. None gives
   * any of its room back. */
  #widen(l: Loaded): void {
    const plot = this.#host.plot();
    const both = this.#both;
    const { a, b } = plot.cursors;
    const { length, timebase } = l.info;
    const figures = (long: number) => this.#lines.map(({ c, track }) => (c.kind === "analog" ? widestAnalog(c, track.wholeRange(), both) : both ? widestDigital(c, long, timebase) : widestPulse(c, long, timebase)));
    const names = Math.max(...this.#widthsOf("name", this.#lines.map((line) => plot.shownName(line.c))), 0);
    const first = Math.ceil(Math.min(this.#narrow ? NAMES.phone : NAMES.most, Math.max(NAMES.least, names))) + PAD;
    // The arrow and the room of the button there.
    const turn = both ? [0, this.#widthsOf("head", ["falls"])[0] + 20] : [];
    this.#hold([[first], ...[...this.#heads.map((h) => this.#widthsOf("head", h)), turn].map((h) => [0, ...h.map((w) => w + PAD)])]);
    const whole = figures(length);
    const room = this.#room.width || this.el.clientWidth;
    const fits = !both || this.#narrow || this.#held(this.#rowsOf(whole)).reduce((x, w) => x + w, TRACE) <= room;
    this.#holdFigures(fits ? whole : figures(Math.min(length, 10 ** String(Math.abs(b! - a!)).length - 1)));
  }

  /** Has the columns hold rows of figures, each at its column from the first one's on. */
  #holdFigures(rows: readonly (readonly string[])[]): void {
    const longest = Array.from({ length: COLUMNS }, (_, i) => Math.max(this.#longest[i] ?? 0, ...rows.map((r) => r[i]?.length ?? 0)));
    this.#longest = longest;
    this.#hold(this.#rowsOf(rows));
  }

  /** How wide each column has to be for rows of figures, the names' having no say. */
  #rowsOf(rows: readonly (readonly string[])[]): number[][] {
    return rows.map((r) => [0, ...this.#widthsOf("figures", r).map((w) => w + PAD)]);
  }

  /** How wide each column is once it holds `rows` too. */
  #held(rows: readonly (readonly number[])[]): number[] {
    return Array.from({ length: COLUMNS + 1 }, (_, i) => Math.ceil(Math.max(this.#widths[i] ?? 0, ...rows.map((r) => r[i] ?? 0))));
  }

  #hold(rows: readonly (readonly number[])[]): void {
    const now = this.#held(rows);
    // A table made again has columns of its own.
    now.forEach((w, i) => (this.#cols[i].style.width = `${w}px`));
    if (now.every((w, i) => w === this.#widths[i])) return;
    this.#widths = now;
    this.#least = now.reduce((x, w) => x + w, 0) + (this.#both ? TRACE : 0);
    this.#fit();
  }

  /** How wide `texts` are, set as the table sets its names, its heads or its figures. */
  #widthsOf(as: "name" | "head" | "figures", texts: readonly string[]): number[] {
    const fresh = texts.filter((says) => !this.#sizes.has(`${as} ${says}`));
    if (fresh.length > 0) {
      const spans = fresh.map((says) => el("span", as, says));
      this.#ruler.append(...spans);
      spans.forEach((s, i) => this.#sizes.set(`${as} ${fresh[i]}`, s.getBoundingClientRect().width));
      this.#ruler.replaceChildren();
    }
    return texts.map((says) => this.#sizes.get(`${as} ${says}`)!);
  }

  /** The traces take the room there is, and the table is scrolled where there is too little. */
  #fit(): void {
    if (this.#lines.length > 0) this.#table.style.width = `${Math.max(this.#least, this.#room.width)}px`;
  }

  // What it says ----------------------------------------------------------------------------------

  /** What stands beside its name, for the cursors as they are now, and the traces with it. */
  #say(): void {
    if (!this.#dragging) this.#sayHead();
    this.draw();
  }

  #sayHead(): void {
    const l = this.#host.loaded();
    const { a, b } = this.#host.plot().cursors;
    if (!l || a === null) return;
    const { length, rate, from } = this.#ends(l, a, b);
    const says = [length ?? from, ...(rate === null ? [] : [el("span", "comma", ", "), el("span", "rate", rate)])];
    // On a phone the rate has a line of its own, and no comma before it.
    if (this.quiet.textContent !== says.map((s) => (typeof s === "string" ? s : s.textContent)).join("")) this.quiet.replaceChildren(...says);
  }

  /** The cursors' times and what is between them. They are tied to no channel: the finest source's
   * tick is their step. */
  #ends(l: Loaded, a: number, b: number | null): { from: string; to: string | null; length: string | null; rate: string | null } {
    const { timebase } = l.info;
    const step = readingStep(l.info);
    const long = b === null ? 0 : Math.abs(b - a);
    const time = (t: number) => formatInterval(t, timebase, step);
    return { from: time(a), to: long > 0 ? time(b!) : null, length: long > 0 ? time(long) : null, rate: formatRate(1, long, timebase, 1, step) };
  }

  #cellsOf(line: Line): Cell[] {
    const l = this.#host.loaded()!;
    const fresh = <T>(read: Of<T> | null, of = this.#of, stands = !this.#late): T | undefined => (read && (read.of === of || stands) ? read.is : undefined);
    const { c } = line;
    if (c.kind === "analog") {
      const at = fresh(line.at) ?? Array<undefined>(this.#both ? 2 : 1).fill(undefined);
      return analogCells(c, { at, statistics: l.source.statistics ? fresh(line.statistics, this.#of, !this.#late && !this.#dragging) : null }, this.#atMost);
    }
    if (this.#both) return digitalCells(c, fresh(line.between, `${this.#of} ${this.#from}`), this.#from, l.info.timebase);
    return pulseCells(fresh(line.pulse));
  }

  #sayLine(line: Line): void {
    if (!this.#host.loaded()) return;
    const was = line.cells;
    const now = this.#cellsOf(line);
    line.cells = now;
    const note = noteOf(line.c, line.between?.is.gaps ?? 0);
    if (line.note && line.note.textContent !== note) line.note.textContent = note;
    if (was.length === now.length && now.every((c, i) => c.says === was[i].says && c.title === was[i].title && c.goes === was[i].goes && c.wide === was[i].wide)) return;
    // A count past a million, say.
    if (now.length === COLUMNS && now.some((c, i) => c.says.length > this.#longest[i])) this.#holdFigures([now.map((c) => c.says)]);
    const { row } = line;
    const alike = was.length === now.length && now.every((c, i) => c.wide === was[i].wide);
    if (!alike) {
      while (row.children.length > 2) row.children[1].remove();
      row.lastElementChild!.before(...now.map((c) => Object.assign(el("td", c.wide ? "words" : "figures"), { colSpan: c.wide ?? 1 })), ...this.#rest(now));
    }
    now.forEach((c, i) => {
      if (!alike || c.says !== was[i].says || c.title !== was[i].title || c.goes !== was[i].goes) this.#sayCell(row.children[i + 1] as HTMLElement, line, c);
    });
  }

  /** The columns a row has nothing to say in. */
  #rest(cells: readonly Cell[]): HTMLElement[] {
    const left = COLUMNS - cells.reduce((n, c) => n + (c.wide ?? 1), 0);
    return left > 0 ? [Object.assign(el("td", null), { colSpan: left })] : [];
  }

  #sayCell(td: HTMLElement, line: Line, c: Cell): void {
    td.title = c.title ?? (c.wide ? c.says : "");
    const { goes } = c;
    const had = td.querySelector<HTMLButtonElement>(".go");
    if (!goes) td.textContent = c.says;
    else if (had) had.textContent = c.says;
    else {
      const b = el("button", "go figures", c.says);
      b.type = "button";
      b.dataset.goes = goes;
      b.title = `Show the ${goes === "shortest" || goes === "longest" ? `${goes} period` : `${goes} value`}`;
      b.setAttribute("aria-pressed", "false");
      b.addEventListener("click", () => void this.#press(line, goes).catch((e: unknown) => !isAbort(e) && this.#host.fail(e)));
      td.replaceChildren(b);
    }
  }

  // Going to a figure ------------------------------------------------------------------------------

  /** Takes the view to where a figure is; pressed again, back to where it was. */
  async #press(line: Line, goes: Goes): Promise<void> {
    const again = (s: { readonly line: Line; readonly goes: Goes } | null) => s?.line === line && s.goes === goes;
    const undone = again(this.#sought);
    this.#sought = null;
    if (undone) return;
    if (again(this.#seen)) return this.#letGo(true);
    const sought = (this.#sought = { line, goes });
    const of = this.#of;
    const place = await this.#placeOf(line, goes);
    if (this.#sought !== sought) return;
    this.#sought = null;
    if (!place || of !== this.#of) return;
    this.#letGo(false);
    const back = this.#host.see(place, line.track.index);
    this.#host.light(place);
    this.#seen = { line, goes, back };
    this.#mark(true);
  }

  async #placeOf(line: Line, goes: Goes): Promise<Span | null> {
    if (goes === "shortest" || goes === "longest") return line.between && periodPlace(line.c as DigitalChannel, line.between.is.cycles, goes);
    const l = this.#host.loaded();
    const { a, b } = this.#host.plot().cursors;
    const value = goes === "least" ? line.statistics?.is.min : line.statistics?.is.max;
    if (!l || a === null || b === null || value == null) return null;
    const at = await samplePlace(l, line.track.index, { start: Math.min(a, b), end: Math.max(a, b) }, value);
    return at === null ? null : { start: at, end: at };
  }

  #mark(on: boolean): void {
    const s = this.#seen;
    s?.line.row.querySelector(`.go[data-goes=${s.goes}]`)?.setAttribute("aria-pressed", String(on));
  }

  /** The place shown is no longer, and with `back` the view goes back from it. */
  #letGo(back: boolean): void {
    const s = this.#seen;
    if (!s) return;
    this.#mark(false);
    this.#seen = null;
    this.#host.light(null);
    if (back) s.back();
  }

  /** The colours, the rows shown or their channels changed. */
  recoloured(): void {
    const rows = this.#rows;
    if (this.#lines.length === 0) return;
    const same = this.#host.plot().palette === this.#made[1] && rows.length === this.#lines.length && rows.every((t) => this.#lines.some((line) => line.c === t.channel));
    if (same) this.draw();
    else void this.render();
  }

  // The traces -------------------------------------------------------------------------------------

  /** Draws the traces of the rows in sight in the next frame. While a cursor is dragged, the plot
   * has that one to itself: the list says and draws what goes with it in the one after. */
  draw(): void {
    if (this.#frame !== 0 || this.#lines.length === 0) return;
    const now = () => {
      this.#frame = 0;
      if (this.#dragging) this.#sayHead();
      this.#drawNow();
    };
    this.#frame = requestAnimationFrame(this.#dragging ? () => (this.#frame = requestAnimationFrame(now)) : now);
  }

  #drawNow(): void {
    const l = this.#host.loaded();
    const { palette, cursors: { a, b } } = this.#host.plot();
    if (!l || !palette || a === null || b === null || a === b || this.#widths.length === 0) return;
    const [start, end] = [Math.min(a, b), Math.max(a, b)];
    const stretch = [Math.round(AROUND * (end - start)), Math.round((1 + 2 * AROUND) * (end - start))] as const;
    const room = this.#room;
    const width = Math.max(this.#least, room.width) - this.#widths.reduce((x, w) => x + w, 0) - (PAD - AFTER);
    for (const { trace, top, height, track } of this.#lines) {
      if (!trace) continue;
      const { canvas, traces } = trace;
      const high = height - 1;
      const inSight = top + height > room.top && top < room.top + room.height;
      if (inSight && canvas.style.width !== `${width}px`) Object.assign(canvas.style, { width: `${width}px`, height: `${high}px` });
      traces.take(l, [track.index]);
      traces.show(inSight ? [{ key: "", start, end, canvas }] : [], stretch, width, high, palette);
    }
  }

  // Copying ----------------------------------------------------------------------------------------

  /** The table as text, once every figure of it is in. */
  async copied(): Promise<{ readonly text: string; readonly says: string } | null> {
    await this.#reading;
    const l = this.#host.loaded();
    const { a, b } = this.#host.plot().cursors;
    if (!l || a === null || this.#lines.length === 0) return null;
    const { from, to, length, rate } = this.#ends(l, a, b);
    const rows = this.#lines.map((line) => {
      const periods = line.between?.is.cycles.periods ?? null;
      const whole = !periods || periods.used === periods.count;
      return {
        name: this.#host.plot().shownName(line.c),
        channel: line.c,
        cells: line.cells,
        note: [noteOf(line.c, line.between?.is.gaps ?? 0), ...(whole ? [] : [clockNote(periods)])].filter((s) => s !== "").join("; "),
        of: line.c.kind === "analog" ? (line.statistics?.is.samples ?? null) : (periods?.count ?? null),
      };
    });
    return { text: copiedTable({ a: from, b: to, long: length, rate }, rows, this.#from), says: `Copied ${formatCount(rows.length)} ${rows.length === 1 ? "row" : "rows"}` };
  }
}
