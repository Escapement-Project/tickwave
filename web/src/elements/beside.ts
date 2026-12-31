// What stands beside each row of the shelf's list: what one channel did around the row's item,
// small, and what it read there. The channel is chosen in the list's head, over the traces, and over
// the figures what they are: what it reads as the item starts, or of an analog one its least, its
// most, its mean or its total over the item.

import type { TraceStretch } from "../decode/protocol.ts";
import type { Palette } from "../palette.ts";
import { readAt, saidRead } from "../prober.ts";
import { of as saidOf, tr, trMark } from "../tr.ts";
import { formatMarks, formatValue } from "../readouts.ts";
import type { Name } from "../render/names.ts";
import { SmallTraces, type Recorded, type SmallRow } from "../render/small.ts";
import { isAbort, type AnalogChannel } from "../source.ts";
import { cutChosen, el, optionOf } from "./dom.ts";
import { readFigures, type Figured } from "./figured.ts";
import { FINGER_PX } from "./finger.ts";
import { widestValue } from "./measure-rows.ts";
import { keeps, valueAt } from "./measured.ts";

/** The recording beside whose list the traces stand, as the view shows it. */
export interface Beside extends Recorded {
  readonly palette: Palette;
  /** What channel `index` is called. */
  name(index: number): Name;
}

export interface BesideRow extends SmallRow {
  readonly value: HTMLElement;
}

/** The height of the line that says what the figures are, CSS pixels. */
export const FIGURED = 18;

export const BESIDE_CSS = `
.list .beside { display: flex; align-items: center; gap: 8px; min-width: 0; color: var(--ink-2, GrayText); white-space: nowrap; }
.list .beside select { min-height: 24px; height: 24px; max-width: 10em; padding: 0 2px; border-color: transparent; background: none; color: var(--ink, CanvasText); font-weight: 600; }
.list .beside select:hover { border-color: var(--rule, GrayText); }
.list .beside .figures { overflow: hidden; text-overflow: ellipsis; font-size: 12.5px; }
.list .row > .value { text-align: right; font-size: 12.5px; overflow: hidden; }
.list .row > canvas { background: var(--surface, Canvas); }
.list:not(.traced) .row > :is(.value, canvas) { display: none; }
/* As high as the words it stands in place of: its own height reaches over what is around it. */
.list .figured select { height: 24px; min-height: 0; vertical-align: top; margin-block: ${(FIGURED - 24) / 2}px; padding: 0; border-color: transparent; background: none; color: var(--ink, CanvasText); font-size: 12.5px; font-weight: 600; text-align-last: right; field-sizing: content; }
.list .figured select:hover { border-color: var(--rule, GrayText); }
.list .figured select:focus-visible { outline-offset: -2px; }
.list .row[aria-selected=true] > canvas { outline: 2px solid var(--ink, CanvasText); outline-offset: -2px; }
.narrow .list .beside select { min-width: 0; height: 36px; font-size: 16px; text-overflow: ellipsis; }
.narrow .list .beside .figures { display: none; }
.narrow .list .figured select { font-size: 16px; }
@media (pointer: coarse) { .list .figured select { margin-block: ${(FIGURED - FINGER_PX) / 2}px; } }
`;

/** In place of a channel's index: every wire the rows are of, and none. */
const ALL = -1;
const NOTHING = -2;

/** What a value the recording can't give reads as. */
const NONE = "\u2013";

/** What the figure is of a channel that has no others. */
const STARTS = trMark("as it starts");

export class BesideRows {
  readonly el = el("label", "beside");
  /** What the figure beside each row is. */
  readonly figured = el("span", "figured");
  readonly #starts = el("span", null, saidOf(STARTS));
  readonly #figures = el("select", null);
  readonly #select = el("select", null);
  readonly #scale = el("span", "figures");
  readonly #traces: SmallTraces;
  readonly #fail: (e: unknown) => void;
  readonly #changed: () => void;
  #of: Beside | null = null;
  /** The channel the reader chose, by its recorded name; and beside rows of several wires. */
  #chosen: string | null = null;
  #chosenOf: string | null = null;
  #index = NOTHING;
  /** The wires the rows are of, all of which are drawn while `#index` is `ALL`. */
  #wires: readonly number[] = [];
  /** The figure chosen of an analog channel, by its place among them, whichever channel that is; and
   * where it isn't the first, that of the one drawn. */
  #figure = 0;
  #over: Figured | null = null;
  /** What each row's channel read, once that was asked for; and the ask for those over the rows. */
  readonly #values = new Map<string, string>();
  #reading: AbortController | null = null;

  /** `changed` where there is more to draw, `chosen` where the reader chose another figure. */
  constructor(changed: () => void, chosen: () => void, fail: (e: unknown) => void) {
    [this.#changed, this.#fail] = [changed, fail];
    this.#traces = new SmallTraces({ changed, fail });
    this.#select.dataset.key = "beside";
    this.#select.setAttribute("aria-label", tr("Channel drawn beside each row"));
    this.#select.addEventListener("change", () => {
      const name = this.#of?.info.channels[Number(this.#select.value)]?.name ?? null;
      if (this.#wires.length > 0) this.#chosenOf = name;
      else this.#chosen = name;
      changed();
    });
    this.el.append(this.#select, this.#scale);
    this.#figures.dataset.key = "figure";
    this.#figures.setAttribute("aria-label", tr("Figure beside each row"));
    this.#figures.addEventListener("change", () => {
      this.#figure = this.#figures.selectedIndex;
      this.#choose();
      chosen();
    });
    this.figured.append(this.#starts, this.#figures);
  }

  /** Draws from `of` from here on: the channel chosen, else all of `wires`, which the rows are of,
   * else the first analog one, else `wire`, one that a decoder reads. Whether there is one to draw. */
  take(of: Beside | null, wire: string | null, wires: readonly number[] = []): boolean {
    const channels = of?.info.channels ?? [];
    const find = (is: (c: (typeof channels)[number]) => boolean) => channels.findIndex((c) => c.kind !== "unavailable" && is(c));
    const named = (name: string | null) => find((c) => c.name === name);
    const index = wires.length > 0
      ? (named(this.#chosenOf) + 1 || (wires.length > 1 ? 0 : wires[0] + 1)) - 1
      : ([named(this.#chosen), find((c) => c.kind === "analog"), named(wire), find(() => true)].find((i) => i >= 0) ?? NOTHING);
    if (index !== this.#index || of?.source !== this.#of?.source || of?.info !== this.#of?.info) this.#forget();
    [this.#of, this.#index, this.#wires] = [of, index, wires];
    this.#choose();
    const on = of !== null && index !== NOTHING;
    this.#traces.take(of, !on ? [] : index === ALL ? wires : [index]);
    const both = wires.length > 1;
    const options = JSON.stringify([both, channels.map((c, i) => [c.kind, of!.name(i)])]);
    if (this.#select.dataset.says !== options) {
      this.#select.dataset.says = options;
      const each = channels.flatMap((c, i) => (c.kind === "unavailable" ? [] : [optionOf(of!.name(i), String(i))]));
      this.#select.replaceChildren(...(both ? [new Option(tr("both wires"), String(ALL))] : []), ...each);
    }
    this.#select.value = String(index);
    cutChosen(this.#select);
    return on;
  }

  /** The rows' keys stand for others now. */
  clear(): void {
    this.#traces.clear();
    this.#forget();
  }

  #forget(): void {
    this.#values.clear();
    this.#reading?.abort();
    this.#reading = null;
  }

  /** The figure over each row, where it isn't what the channel reads as the row starts: the same one
   * while it is of the same channel by the same name. */
  get over(): Figured | null {
    return this.#over;
  }

  /** Has the figure be the one chosen, of the channel drawn, which may have none to choose of. */
  #choose(): void {
    const [of, index, c] = [this.#of, this.#index, this.#analog];
    const { figures: words = [], orders = null } = c?.statistics ?? {};
    [this.#starts.hidden, this.#figures.hidden] = [words.length > 0, words.length === 0];
    if (this.#figures.dataset.says !== words.join()) {
      this.#figures.dataset.says = words.join();
      this.#figures.replaceChildren(...words.map((w) => new Option(saidOf(w))));
    }
    if (words.length > 0) this.#figures.selectedIndex = this.#figure;
    const was = this.#over;
    if (!of || !c || words.length === 0 || this.#figure === 0) this.#over = null;
    else {
      const now: Figured = { source: of.source, info: of.info, index, channel: c, name: of.name(index).whole, figure: this.#figure, word: words[this.#figure], orders: this.#figure === words.length - 1 ? orders : null };
      if (!was || (Object.keys(now) as (keyof Figured)[]).some((k) => was[k] !== now[k])) this.#over = now;
    }
    if (this.#over !== was) this.#forget();
  }

  get #analog(): AnalogChannel | null {
    const c = this.#of?.info.channels[this.#index];
    return c?.kind === "analog" ? c : null;
  }

  /** What takes the most room that a value may read, whichever figure is chosen: a choice leaves the
   * others where they are, and itself. */
  get widest(): readonly string[] {
    const c = this.#analog;
    const s = this.#traces.scale;
    return this.#index === ALL ? [] : !c ? [saidRead("high"), saidRead("low")] : s ? [this.#says(c, s.lo), this.#says(c, s.hi), ...(c.statistics ? [this.widestTotal] : [])] : [];
  }

  /** The widest that what the channel adds up to gets. */
  get widestTotal(): string {
    const c = this.#analog;
    if (!c?.statistics) return "";
    const widest = widestValue(c, null, null, c.statistics.unit);
    // Of values that are never below 0 it isn't either.
    return (this.#traces.scale?.lo ?? -1) >= 0 ? widest.slice(1) : widest;
  }

  #says(c: AnalogChannel, v: number | null): string {
    return v === null || !Number.isFinite(v) ? NONE : formatValue(v, c.resolution, c.unit, c.significant);
  }

  /** Reads and draws the rows in sight, and says in the head on what scale. */
  show(rows: readonly BesideRow[], stretch: TraceStretch, width: number, height: number, time: (ticks: number) => string): void {
    const of = this.#of;
    if (!of) return;
    this.#traces.show(rows, stretch, width, height, of.palette);
    const s = this.#traces.scale;
    const [hi, lo] = this.#analog && s ? formatMarks(s.hi, s.lo, s.place, this.#analog.unit) : ["", ""];
    const [value, unit] = hi.split("\u00a0");
    const scale = lo === "" ? "" : `${unit !== undefined && lo.endsWith(`\u00a0${unit}`) ? lo.slice(0, -unit.length - 1) : lo}\u2013${value}${unit === undefined ? "" : `\u00a0${unit}`}`;
    if (this.#scale.textContent !== scale) this.#scale.textContent = scale;
    const long = time(stretch[1]);
    const beside = this.#index === ALL ? tr("Beside each row, {time} of both wires", { time: long }) : tr("Beside each row, {time} of {channel}", { time: long, channel: of.name(this.#index).whole });
    this.el.title = `${beside}${scale ? `, ${scale}` : ""}`;
    if (this.#over) this.#readOver(this.#over, rows);
    for (const r of rows) {
      const says = this.#index === ALL ? "" : (this.#value(r) ?? "");
      if (r.value.textContent !== says) r.value.textContent = says;
    }
  }

  /** What the channel reads where the row's item starts: from its trace, where that holds every
   * sample or edge and nothing of the channel is cut, else read by itself. */
  #value(r: BesideRow): string | null {
    const had = this.#values.get(r.key);
    if (had !== undefined || this.#over) return had ?? null;
    if (this.#of!.source.kept?.(this.#index)) return this.#ask(r);
    const reads = this.#traces.at(r.key, (t) => ({ exact: t.tile!.kind === "samples" || t.tile!.kind === "edges", reads: readAt(t, r.start) }));
    if (reads === null) return null;
    if (reads.reads?.length === 1 || reads.exact) {
      const says = reads.reads ? saidRead(reads.reads[0]) : NONE;
      this.#values.set(r.key, says);
      return says;
    }
    return this.#ask(r);
  }

  #ask(r: BesideRow): string {
    const [of, index] = [this.#of!, this.#index];
    this.#values.set(r.key, "");
    void this.#read(of, index, r.start).then(
      (says) => {
        if (this.#of?.info !== of.info || this.#index !== index || this.#over || !this.#values.has(r.key)) return;
        this.#values.set(r.key, says);
        this.#changed();
      },
      (e: unknown) => this.#fail(e),
    );
    return "";
  }

  /** Reads the figure over those of `rows` that don't have it: as many as a turn takes, and the rest as
   * they are drawn again. */
  #readOver(figured: Figured, rows: readonly BesideRow[]): void {
    const wanted = rows.filter((r) => !this.#values.has(r.key));
    if (this.#reading || wanted.length === 0) return;
    const reading = (this.#reading = new AbortController());
    readFigures(figured, Float64Array.from(wanted.flatMap((r) => [r.start, r.end])), reading.signal).then(
      (got) => {
        if (reading !== this.#reading) return;
        this.#reading = null;
        got.forEach((says, i) => this.#values.set(wanted[i].key, says));
        this.#changed();
      },
      (e: unknown) => {
        if (reading !== this.#reading) return;
        this.#reading = null;
        if (!isAbort(e)) this.#fail(e);
      },
    );
  }

  async #read(of: Beside, index: number, tick: number): Promise<string> {
    const c = of.info.channels[index];
    if (c.kind === "analog") return this.#says(c, await valueAt(of, index, tick));
    if (!(await keeps(of, index, tick))) return NONE;
    const tile = { kind: "edges", start: tick, end: tick + 1, data: await of.source.edges(index, tick, tick + 1) } as const;
    const read = readAt({ channel: c, tile, layers: () => [{ tile, start: tick, end: tick + 1 }] }, tick);
    return read ? saidRead(read[0]) : NONE;
  }
}
