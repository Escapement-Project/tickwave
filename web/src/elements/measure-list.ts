// The list A to B, in the shelf's list: a row for each channel shown, with what it does between the
// cursors and its trace over that stretch, analog channels first and digital ones after them. With
// one cursor, what each channel reads at it. Its figures are read as the cursors move and written
// in place, each in the room its widest form takes, so no row moves another.

import { clockNote, formatCount, formatInterval, formatRate, type CyclesAsk } from "../readouts.ts";
import type { PulseFigures } from "../probe.ts";
import { SmallTraces } from "../render/small.ts";
import type { Track } from "../render/track.ts";
import { isAbort, readingStep, type AnalogChannel, type DigitalChannel, type Source, type SpanStatistics } from "../source.ts";
import type { Loaded } from "./base.ts";
import { el, sayName } from "./dom.ts";
import { fade } from "./fades.ts";
import { icon } from "./icons.ts";
import { analogCells, analogHeads, COLUMNS, copiedTable, digitalCells, digitalHeads, mayNote, noteOf, PULSE_HEADS, pulseCells, saidHead, widestAnalog, widestDigital, widestPulse, type Cell, type Goes } from "./measure-rows.ts";
import { between, periodPlace, pulseAt, samplePlace, SAMPLES_AT_MOST, valueAt, type Between, type Measured, type Span } from "./measured.ts";
import { Selecting, type SelectingHost } from "./selecting.ts";
import { widestSwing } from "./swing-rows.ts";
import { Asked, SwingsUnder, UNDER_CSS, UNDER_ROWS, underWidths } from "./swings-under.ts";
import { inEnglish, type Marked, of as saidOf, tr, trMark, trN } from "../tr.ts";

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
/* The names stand still at its left. */
.measure.fades.before { --before: 0px; }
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
${UNDER_CSS}`;

/** What the list needs of the view it is of. */
export interface MeasureHost extends SelectingHost {
  /** Whether the reader sees it. */
  shown(): boolean;
  /** Brings a stretch of a channel into sight, or one tick, and gives what takes the view back. */
  see(stretch: Span, channel: number): () => void;
  /** Lights a stretch of the plot, or none. */
  light(stretch: Span | null): void;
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
  /** Opens how long its rises and falls take, or shuts it, where it has any to time; and that,
   * where it is open. */
  readonly opens: HTMLButtonElement | null;
  under: SwingsUnder | null;
  /** What it says beneath its name, where it may come to say something. */
  readonly note: HTMLElement | null;
  /** Where it is in the table, with what is open under it, and how tall it is without. */
  top: number;
  height: number;
  readonly own: number;
  readonly trace: { readonly canvas: HTMLCanvasElement; readonly traces: SmallTraces } | null;
  cells: readonly Cell[];
  at: Of<readonly (number | null)[]> | null;
  statistics: Of<SpanStatistics> | null;
  between: Of<Between | null> | null;
  pulse: Of<(() => PulseFigures) | null> | null;
}

/** What the button of a figure that goes somewhere is titled. */
const SHOWS: Record<Goes, Marked> = {
  least: trMark("Show the least value"),
  greatest: trMark("Show the greatest value"),
  shortest: trMark("Show the shortest period"),
  longest: trMark("Show the longest period"),
  "rise-shortest": trMark("Show the shortest rise"),
  "rise-median": trMark("Show the median rise"),
  "rise-longest": trMark("Show the longest rise"),
  "rise-turned": trMark("Show the rise that turned back the farthest"),
  "fall-shortest": trMark("Show the shortest fall"),
  "fall-median": trMark("Show the median fall"),
  "fall-longest": trMark("Show the longest fall"),
  "fall-turned": trMark("Show the fall that turned back the farthest"),
};

function sayOpens(b: HTMLButtonElement, name: string, open: boolean): void {
  b.setAttribute("aria-expanded", String(open));
  b.title = open ? tr("Shut the rise and fall times") : tr("Rise and fall times of {name}", { name });
}

export class MeasureList {
  readonly el = el("div", "measure fades");
  /** What stands beside the list's name: how long A to B is and the rate that is, or where A is. */
  readonly quiet = el("span", "quiet figures");
  readonly #host: MeasureHost;
  /** The latest reading's number: one overtaken by a later one says nothing more. */
  #seq = 0;
  #reading: Promise<unknown> = Promise.resolve();
  readonly #selecting: Selecting;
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
  /** What the reader asked for under the rows of a recording's channels, and how wide the columns
   * there are. */
  #asked: { readonly of: Source | null; readonly by: Map<number, Asked> } = { of: null, by: new Map() };
  #under: number[] = [];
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
    this.#selecting = new Selecting(host);
    this.el.setAttribute("part", "measure");
    this.el.setAttribute("role", "region");
    this.el.setAttribute("aria-label", tr("What each channel does"));
    this.el.setAttribute("aria-live", "polite");
    this.el.tabIndex = 0;
    this.#ruler.setAttribute("aria-hidden", "true");
    this.el.append(this.#table, this.#ruler);
    this.el.addEventListener("scroll", () => {
      this.#room.top = this.el.scrollTop;
      fade(this.el);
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
    this.#selecting.clear();
    this.#letGo(false);
    clearTimeout(this.#lateTimer);
    for (const line of this.#lines) line.trace?.traces.clear();
    // Opened again, it times nothing before it is asked to.
    for (const asked of this.#asked.by.values()) {
      asked.stop();
      asked.open = false;
    }
    [this.#lines, this.#made, this.#widths, this.#longest, this.#under, this.#of] = [[], [], [], [], [], ""];
    this.#table.replaceChildren();
  }

  /** The figures while a cursor is dragged: read again for where it is each time the last ones are
   * in, and not read out until `rest`. */
  follow(): void {
    this.#selecting.follow();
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
    const announce = this.#selecting.owes(announces);
    const shown = this.#host.shown() && a !== null;
    if (!l || (!announce && !shown)) return this.clear();
    const { span } = this.#selecting;
    // They may take every sample of the stretch, so not while a cursor is dragged.
    const measured = span && !this.#dragging ? this.#selecting.measured(l, span) : null;
    if (!measured) this.#selecting.stop();
    // A reading another has replaced says nothing of its failures: they may be the last
    // recording's.
    const failed = (e: unknown) => {
      if (seq === this.#seq && !isAbort(e)) this.#host.fail(e);
    };
    const betweens = new Map<number, Promise<Between | null>>();
    const from = this.#from;
    if (shown) {
      this.#stand(l, span !== null);
      this.#moveTo(`${a} ${span && b}`);
      this.#say();
      this.#reading = this.#read(l, span ? [a, b!] : [a], span, measured, betweens).catch(failed);
      await this.#reading;
    }
    if (span) await this.#selecting.tell(l, span, measured, betweens, from === "rise").catch(failed);
  }

  /** Reads every row's figures and writes each as it comes. */
  async #read(l: Loaded, ticks: readonly number[], span: Span | null, measured: Measured | null, betweens: Map<number, Promise<Between | null>>): Promise<void> {
    const [of, seq] = [this.#of, this.#seq];
    this.#atMost = measured?.atMost ?? this.#atMost;
    const swingsAtMost = Math.floor(SAMPLES_AT_MOST / this.#lines.filter((line) => line.under).length);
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
        if (!measured) this.#asked.by.get(index)?.stop();
        await Promise.all([at, statistics, measured && line.under?.read(l, span!, of, swingsAtMost)]);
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
    const made = [l.info, plot.palette, both, ...rows.flatMap((t) => [t.index, t.channel, plot.shownName(t.channel), plot.wholeName(t.channel)])];
    if (made.length === this.#made.length && made.every((v, i) => v === this.#made[i])) return this.#widen(l);
    const again = made[0] === this.#made[0] && both === this.#both;
    if (l.source !== this.#asked.of) {
      for (const asked of this.#asked.by.values()) asked.stop();
      this.#asked = { of: l.source, by: new Map() };
    }
    for (const line of this.#lines) line.trace?.traces.clear();
    const had = this.#lines;
    [this.#made, this.#both, this.#heads] = [made, both, []];
    if (!again) [this.#widths, this.#longest, this.#under] = [[], [], []];
    this.#sizes.clear();
    this.#letGo(false);
    const cols = Array.from({ length: COLUMNS + 2 }, () => el("col", null));
    this.#cols = cols;
    const group = el("colgroup", null);
    group.append(...cols);
    const lines: Line[] = [];
    const bodies = (["analog", "digital"] as const).flatMap((kind) => {
      const of = rows.filter((t) => t.channel.kind === kind);
      if (of.length === 0) return [];
      const heads = kind === "analog" ? analogHeads(of.map((t) => t.channel as AnalogChannel), both) : both ? digitalHeads(this.#from) : PULSE_HEADS;
      const body = el("tbody", kind);
      body.append(this.#head(heads, kind === "digital" && both));
      this.#heads.push(heads);
      for (const track of of) {
        const line = this.#line(l, track, both);
        const same = again && had.find((h) => h.c === line.c);
        if (same) Object.assign(line, { at: same.at, statistics: same.statistics, between: same.between, pulse: same.pulse });
        lines.push(line);
        body.append(line.row);
        if (this.#asked.by.get(track.index)?.open) this.#open(line);
      }
      return [body];
    });
    this.#lines = lines;
    this.#table.replaceChildren(group, ...bodies);
    this.#table.setAttribute("aria-label", both ? tr("A to B") : tr("At A"));
    this.#place();
    this.#widen(l);
  }

  get #row(): number {
    return this.#narrow ? PHONE_ROW : ROW;
  }

  /** Has every line know where it is. */
  #place(): void {
    let [top, kind] = [0, ""];
    for (const line of this.#lines) {
      if (line.c.kind !== kind) [top, kind] = [top + this.#row, line.c.kind];
      line.top = top;
      line.height = line.own + (line.under ? UNDER_ROWS * this.#row : 0);
      top += line.height;
    }
  }

  #head(heads: readonly string[], turns: boolean): HTMLTableRowElement {
    const row = el("tr", "heads");
    const cells = heads.map((says, i) => {
      const th = el("th", null, turns && i === 1 ? undefined : saidHead(says));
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
      const rise = this.#from === "rise";
      b.replaceChildren(icon("up"), el("span", null, rise ? tr("rises") : tr("falls")));
      b.classList.toggle("falls", !rise);
      b.title = rise ? tr("Periods from rise to rise. Press to count them from fall to fall") : tr("Periods from fall to fall. Press to count them from rise to rise");
      b.setAttribute("aria-label", rise ? tr("rises, the periods from rise to rise") : tr("falls, the periods from fall to fall"));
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

  #line(l: Loaded, track: Track, both: boolean): Line {
    const c = track.channel as AnalogChannel | DigitalChannel;
    const { shown, whole } = this.#host.plot().names.of(c.name);
    const row = el("tr", "of");
    const head = el("th", null);
    head.scope = "row";
    const words = el("span", null);
    sayName(words, shown);
    if (whole !== shown) head.ariaLabel = whole;
    // A worked-out channel has no samples of its own to time.
    const opens = both && c.kind === "analog" && !c.derived && l.source.swings ? el("button", "opens") : null;
    if (opens) {
      opens.type = "button";
      opens.append(icon("slope"), words);
      opens.addEventListener("click", () => this.#toggle(line));
      sayOpens(opens, whole, false);
    } else words.title = whole;
    head.append(opens ?? words);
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
    const line: Line = { track, c, row, opens, under: null, note, top: 0, height: 0, own: this.#row + (note ? NOTE : 0), trace, cells: [], at: null, statistics: null, between: null, pulse: null };
    return line;
  }

  /** What `line`'s name was pressed for: how long its rises and falls take opens under it, or shuts. */
  #toggle(line: Line): void {
    const l = this.#host.loaded();
    if (!l) return;
    const { index } = line.track;
    const asked = this.#asked.by.get(index) ?? new Asked();
    this.#asked.by.set(index, asked);
    asked.open = !asked.open;
    this.#letGo(false);
    if (asked.open) this.#open(line);
    else this.#shut(line);
    this.#place();
    this.#widen(l);
    void this.render();
  }

  #open(line: Line): void {
    const { track: { index }, opens, row } = line;
    if (!opens) return;
    const name = this.#host.plot().wholeName(line.c);
    const under = new SwingsUnder({
      loaded: () => this.#host.loaded(),
      write: (td, cell) => this.#sayCell(td, line, cell),
      go: (goes, says, title) => this.#go(line, goes, says, title),
      came: () => {
        this.#sayUnder(line);
        this.draw();
      },
      changed: () => {
        this.#letGo(false);
        void this.render();
      },
      fail: (e) => this.#host.fail(e),
    }, line.c as AnalogChannel, index, name, this.#asked.by.get(index)!);
    line.under = under;
    row.after(under.row);
    row.querySelector<HTMLTableCellElement>(".trace")!.rowSpan = 2;
    sayOpens(opens, name, true);
    this.#sayUnder(line);
  }

  #shut(line: Line): void {
    this.#asked.by.get(line.track.index)?.stop();
    line.under?.row.remove();
    line.under = null;
    line.row.querySelector<HTMLTableCellElement>(".trace")!.rowSpan = 1;
    sayOpens(line.opens!, this.#host.plot().wholeName(line.c), false);
  }

  #sayUnder(line: Line): void {
    line.under?.say(this.#of, !this.#late && !this.#dragging);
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
    const turn = both ? [0, Math.max(...this.#widthsOf("head", [tr("rises"), tr("falls")])) + 20] : [];
    this.#hold([[first], ...[...this.#heads.map((h) => this.#widthsOf("head", h.map(saidHead))), turn].map((h) => [0, ...h.map((w) => w + PAD)])]);
    const whole = figures(length);
    const room = this.#room.width || this.el.clientWidth;
    const fits = !both || this.#narrow || this.#held(this.#rowsOf(whole)).reduce((x, w) => x + w, TRACE) <= room;
    this.#holdFigures(fits ? whole : figures(Math.min(length, 10 ** String(Math.abs(b! - a!)).length - 1)));
    // What opens under a row is no wider than the row's figures, so none of them moves as it does.
    const last = this.#widths[COLUMNS] + this.#holdUnder(l) - this.#widths.reduce((x, w) => x + w, 0);
    this.#hold([[...Array<number>(COLUMNS).fill(0), last]]);
  }

  /** Has the columns hold rows of figures, each at its column from the first one's on. */
  #holdFigures(rows: readonly (readonly string[])[]): void {
    const longest = Array.from({ length: COLUMNS }, (_, i) => Math.max(this.#longest[i] ?? 0, ...rows.map((r) => r[i]?.length ?? 0)));
    this.#longest = longest;
    this.#hold(this.#rowsOf(rows));
  }

  /** Has what opens under the rows hold the widest its texts get, and gives how wide that is. */
  #holdUnder(l: Loaded): number {
    const { a, b } = this.#host.plot().cursors;
    const of = this.#lines.filter((line) => line.opens);
    if (of.length === 0 || a === null || b === null) return 0;
    const long = 10 ** String(Math.abs(b - a)).length - 1;
    const widest = of.map(({ c, track }) => this.#widthsOf("figures", widestSwing(c as AnalogChannel, track.wholeRange(), long, l.info.timebase)));
    const head = Math.max(...this.#widthsOf("head", [tr("shortest"), tr("median"), tr("longest")]));
    const most = [0, 1, 2].map((i) => Math.max(...widest.map((w) => w[i])));
    this.#under = underWidths(most[0], most[1], Math.max(most[2], head)).map((w, i) => Math.max(w, this.#under[i] ?? 0));
    for (const { under } of this.#lines) if (under) under.widths = this.#under;
    return this.#under.reduce((x, w) => x + w, 0);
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
    fade(this.el, this.el.scrollLeft, this.#least - this.#room.width);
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
    const pulse = fresh(line.pulse);
    return pulseCells(pulse && pulse());
  }

  #sayLine(line: Line): void {
    if (!this.#host.loaded()) return;
    this.#sayUnder(line);
    const was = line.cells;
    const now = this.#cellsOf(line);
    line.cells = now;
    const note = noteOf(line.c, line.between?.is?.gaps ?? 0);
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
    else td.replaceChildren(this.#go(line, goes, c.says, saidOf(SHOWS[goes])));
  }

  #go(line: Line, goes: Goes, says: string, title: string): HTMLButtonElement {
    const b = Object.assign(el("button", "go figures", says), { type: "button", title });
    b.dataset.goes = goes;
    b.setAttribute("aria-pressed", "false");
    b.addEventListener("click", () => void this.#press(line, goes).catch((e: unknown) => !isAbort(e) && this.#host.fail(e)));
    return b;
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
    if (goes === "shortest" || goes === "longest") return line.between?.is ? periodPlace(line.c as DigitalChannel, line.between.is.cycles, goes) : null;
    if (goes !== "least" && goes !== "greatest") return line.under?.place(goes) ?? null;
    const l = this.#host.loaded();
    const { a, b } = this.#host.plot().cursors;
    const value = goes === "least" ? line.statistics?.is.min : line.statistics?.is.max;
    if (!l || a === null || b === null || value == null) return null;
    const at = await samplePlace(l, line.track.index, { start: Math.min(a, b), end: Math.max(a, b) }, value);
    return at === null ? null : { start: at, end: at };
  }

  #mark(on: boolean): void {
    const s = this.#seen;
    for (const row of [s?.line.row, s?.line.under?.row]) row?.querySelector(`.go[data-goes=${s!.goes}]`)?.setAttribute("aria-pressed", String(on));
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
    for (const { trace, top, height, track, under } of this.#lines) {
      if (!trace) continue;
      const { canvas, traces } = trace;
      const high = height - 1;
      const inSight = top + height > room.top && top < room.top + room.height;
      if (inSight && (canvas.style.width !== `${width}px` || canvas.style.height !== `${high}px`)) Object.assign(canvas.style, { width: `${width}px`, height: `${high}px` });
      traces.take(l, [track.index]);
      traces.show(inSight ? [{ key: "", start, end, canvas, levels: under?.levels }] : [], stretch, width, high, palette);
    }
  }

  // Copying ----------------------------------------------------------------------------------------

  /** The table as text, once every figure of it is in. */
  async copied(): Promise<{ readonly text: string; readonly says: string } | null> {
    await this.#reading;
    const l = this.#host.loaded();
    const { a, b } = this.#host.plot().cursors;
    if (!l || a === null || this.#lines.length === 0) return null;
    // A table is in English whoever reads it, so its words are said again from what was read.
    const text = inEnglish(() => {
      const { from, to, length, rate } = this.#ends(l, a, b);
      const rows = this.#lines.map((line) => {
        const periods = line.between?.is?.cycles.periods ?? null;
        const whole = !periods || periods.used === periods.count;
        return {
          name: this.#host.plot().wholeName(line.c),
          channel: line.c,
          cells: this.#cellsOf(line),
          note: [noteOf(line.c, line.between?.is?.gaps ?? 0), ...(whole ? [] : [clockNote(periods)])].filter((s) => s !== "").join("; "),
          of: line.c.kind === "analog" ? (line.statistics?.is.samples ?? null) : (periods?.count ?? null),
        };
      });
      return copiedTable({ a: from, b: to, long: length, rate }, rows, this.#from, this.#lines.flatMap((line) => line.under?.copied(l) ?? []));
    });
    const n = this.#lines.length;
    return { text, says: trN(n, "Copied {n} row", "Copied {n} rows", { n: formatCount(n) }) };
  }
}
