// The shelf's list of the time between two wires: a sentence of which edges, how long their pairs
// last, a limit over that (pair-spread.ts), and the pairs themselves, which are gone to as a
// decoder's items are. The worker reads and counts them (pairs.ts); what is held here are the first
// of them in time and the shortest and the longest.

import { isMergePreview } from "../merge-preview.ts";
import { EDGE_KINDS, formatPair, pairLimit, ticksPast, type ChannelShape, type EdgeKind, type PairEnd, type PairOrder, type PairsAsk, type PairsPast, type PairsRead, type PairsReading, type Side, type TotalsRead } from "../pairs.ts";
import { formatCount, plainFigure, TIME_UNITS } from "../readouts.ts";
import type { Name } from "../render/names.ts";
import { stretchOf } from "../render/small.ts";
import { aborted, isAbort, type Ratio } from "../source.ts";
import { Spread } from "../spread.ts";
import { parseTime, typedTime, type TimeSpec } from "../time.ts";
import type { Loaded } from "./base.ts";
import type { CellShown } from "./cells.ts";
import { cutChosen, el, named, optionOf, titleChosen } from "./dom.ts";
import type { Figured } from "./figured.ts";
import type { Chip, ListSource, Row, Tally } from "./list.ts";
import { Lists, type ListsHost } from "./lists.ts";
import type { NoteSpan } from "./note-moment.ts";
import { SpreadView, type LimitShown } from "./pair-spread.ts";
import { eitherSide, inEnglish, of as saidOf, tr, trN, trParts } from "../tr.ts";

/** Which edges, as the sentence and the card say them. */
/** Each kind of edge: its mark, and what one is in a table, which is in English. */
const KINDS: Readonly<Record<EdgeKind, { readonly mark: string; readonly one: string }>> = {
  rise: { mark: "\u2191", one: "rise" },
  fall: { mark: "\u2193", one: "fall" },
  edge: { mark: "\u2195", one: "edge" },
};

/** `n` edges of `kind` in words, but for the figure. */
const edgeWords = (kind: EdgeKind, n: number): string =>
  kind === "rise" ? trN(n, "rise", "rises") : kind === "fall" ? trN(n, "fall", "falls") : trN(n, "edge", "edges");

const pairsSaid = (n: number): string => trN(n, "{n} pair", "{n} pairs", { n: formatCount(n) });

export const PAIRS_CSS = `
.list .pairing { display: flex; align-items: center; gap: 6px; min-width: 0; font-size: 14px; }
.list .pairing select { min-width: 0; max-width: 11em; font-weight: 600; text-overflow: ellipsis; }
.list .pairing .kind { flex: none; font-weight: 400; }
.list .pairing span { flex: none; color: var(--ink-2, GrayText); }
.list .apart { display: flex; align-items: center; gap: 5px; min-height: 28px; padding: 0 14px 4px; box-sizing: border-box; flex: none; overflow: auto hidden; scrollbar-width: none; font-size: 13px; }
.list .apart .chip { flex: none; max-width: none; cursor: pointer; }
.list .apart .chip b { order: -1; }
.narrow .list .l1:has(.pairing) { height: auto; align-items: flex-start; padding-top: 6px; }
.narrow .list .what:has(.pairing) { flex: 1; }
.narrow .list .what:has(.pairing) ~ .gap { display: none; }
.narrow .list .pairing { display: grid; grid-template-columns: auto minmax(0, 1fr) minmax(0, 1fr); gap: 5px 6px; flex: 1; padding-bottom: 13px; }
.narrow .list .pairing select { width: 100%; max-width: none; }
/* The three figures stand in boxes of a width, each under its name, and all three fit at 320 px. */
.narrow .list .l1:has(.pairing) ~ .l2 .chips { box-sizing: border-box; gap: min(5px, 1vw); padding-right: min(10px, 1.2vw); }
.narrow .list .l1:has(.pairing) ~ .l2 .chip { flex: 1 0 0; min-width: max-content; display: grid; justify-items: start; align-content: center; gap: 0; height: 42px; padding: 0 clamp(2px, 6vw - 17px, 8px); border-radius: 6px; line-height: 16px; }
.narrow .list .l1:has(.pairing) ~ .l2 .chip span { font-size: 11.5px; line-height: 13px; }
.narrow .list .l1:has(.pairing) ~ .l2 .chip b { font-size: min(12px, 3.4vw); }
`;

/** A pair of edges, or an edge in none, as it is selected: on the plot, in the list and on the
 * card. */
export interface PairShown {
  readonly start: number;
  readonly end: number;
  /** Its ticks in the pairs' unit; null for an edge in no pair. */
  readonly ticks: number | null;
  /** How long it needs on the plot, in the axis's ticks: as long as it lasts, and for an edge in no
   * pair as the others usually do. */
  readonly room: number;
  readonly heading: string;
  /** That with the whole names of its channels. */
  readonly whole: string;
  /** When it starts, and how long it lasts. */
  readonly when: readonly [string, string | null];
  readonly cells: readonly CellShown[];
  readonly span: NoteSpan;
  /** The channels of its edges, by their indices. */
  readonly on: readonly number[];
}

/** What the list asks of the view whose pairs it lists. */
export interface PairsHost {
  loaded(): Loaded | null;
  /** What channel `index` is called. */
  name(index: number): Name;
  /** The digital channels drawn, by their indices, from the top. */
  drawn(): readonly number[];
  /** The one whose row is under the pointer, or was pressed last; null for none. */
  pointed(): number | null;
  /** What the view does to the channels it shapes. */
  shape(): readonly ChannelShape[];
  /** The pair selected. */
  selected(): PairShown | null;
  /** Selects `p` and brings it into sight: the way back to where the view was. */
  select(p: PairShown): () => void;
  /** Nothing is selected any more. */
  letGo(): void;
}

/** What the list asks of the shelf it stands in. */
export interface PairsShelf {
  /** More of the same rows came. */
  grew(): void;
  /** Its rows may be others. */
  changed(): void;
  /** They are the same, and say something else. */
  resaid(): void;
  /** Its rows are others, in another order. */
  restart(): void;
  /** What stands over the rows changed, not them. */
  headed(): void;
  /** The pair selected is said otherwise. */
  said(p: PairShown): void;
  /** What the channel beside the rows comes to over `summed`, once all is read; null where that
   * can't be, or is of no use any more. */
  total(): Promise<TotalsRead | null>;
  /** Brings the row of the pair selected into sight: the way back to where the list stood. */
  toSelected(): () => void;
  /** Does what takes the card, once a note being written on it is let go. */
  leaving(then: () => void): void;
}

/** What the rows are narrowed to: the pairs on one side of the limit, or the edges in no pair, by their
 * end, or whose partner may lie where nothing was recorded. */
type Lone = 0 | 1 | "unsure";
type Alone = Side | Lone;

/** The orders the rows can be in: those the pairs are read in, and by what the channel beside them
 * comes to over each. */
type Order = PairOrder | "most" | "least";
const byTotal = (order: Order): order is "most" | "least" => order === "most" || order === "least";

interface Limit {
  readonly time: TimeSpec;
  readonly says: string;
}

interface Listed {
  readonly ends: readonly [PairEnd, PairEnd];
  readonly limit: Limit | null;
  readonly wrong: Side;
}

const lone = (a: Alone | null): a is Lone => a === 0 || a === 1 || a === "unsure";
const other = (end: 0 | 1): 0 | 1 => (end === 0 ? 1 : 0);
const cell = (name: string, text: string, start: number, end: number, fault = false): CellShown =>
  ({ name, texts: [text], start, end, fault, error: false, line: 0, driver: null, part: null, elements: [], moreElements: 0 });
const NONE = new Float64Array(0);

export class PairsList extends Lists {
  readonly icon = "pairs";
  readonly name = tr("time between two wires");
  readonly #pairs: PairsHost;
  readonly #shelf: PairsShelf;
  readonly #ask = el("div", "pairing");
  readonly #wires: readonly [HTMLSelectElement, HTMLSelectElement];
  readonly #kinds: readonly [HTMLSelectElement, HTMLSelectElement];
  readonly #spread: SpreadView;
  readonly #apart = el("div", "apart");
  #ends: readonly [PairEnd, PairEnd] | null = null;
  /** The wires it tries after this one, opened for the first time, until one has pairs. */
  #next: readonly number[] = [];
  /** The cursors it was opened for, while the sentence is as it was then; and what it listed
   * before, where that was in sight. */
  #for = "";
  #before: Listed | null = null;
  /** The list is open: it reads only then. */
  #here = false;
  /** What was asked for last, in words to tell it from another. */
  #asked = "";
  #reading: PairsReading | null = null;
  #read: PairsRead | null = null;
  /** The read under way; the reader stopped it. */
  #run: AbortController | null = null;
  #stopped = false;
  /** Rows were shown before it had read all. */
  #grew = false;
  #limit: Limit | null = null;
  /** The side of it that pairs aren't to be on: the one whose count the reader pressed last. */
  #wrong: Side = "over";
  #past: PairsPast | null = null;
  #scale: Spread | null = null;
  #bounds: readonly number[] = [];
  #under: Float64Array | null = null;
  /** The reader has the limit in hand: the scale stays as it is. */
  #held = false;
  #counting: Promise<void> | null = null;
  #countAgain = false;
  #order: Order = "time";
  /** The channel beside the rows, where the figure there is its total. */
  #total: Figured | null = null;
  #alone: Alone | null = null;
  /** The end that takes both edges since its chip was pressed, and which it took before. */
  #widened: { readonly end: 0 | 1; readonly from: EdgeKind } | null = null;
  /** What was gone to, by the chip or the bar pressed for it, and the way back. */
  #gone: { readonly by: string; readonly to: PairShown; readonly back: () => void } | null = null;
  /** The rows listed: each pair's edges and its length, NaN for an edge in no pair. */
  #rows: Float64Array = NONE;
  /** The pairs listed on one side of the limit, by the ticks they last and their order, where neither the
   * first of all nor the shortest and the longest hold them. */
  #sought: { readonly of: string; readonly rows: Promise<Float64Array | null> } | null = null;
  #stretch: ReturnType<typeof stretchOf> | null = null;

  constructor(host: ListsHost, pairs: PairsHost, shelf: PairsShelf) {
    super(host);
    [this.#pairs, this.#shelf] = [pairs, shelf];
    const select = (cls: string, key: string, says: string, take: (value: string) => void) => {
      const s = el("select", cls);
      s.dataset.key = key;
      s.setAttribute("aria-label", says);
      s.addEventListener("change", () => take(s.value));
      return s;
    };
    const wire = (end: 0 | 1) => select("wire", `wire ${end}`, end === 0 ? tr("From wire") : tr("To wire"), (v) => this.#change(end, { channel: Number(v) }));
    const kind = (end: 0 | 1) => {
      const s = select("kind", `kind ${end}`, end === 0 ? tr("From which of its edges") : tr("To which of its edges"), (v) => this.#change(end, { kind: v as EdgeKind }));
      s.append(...EDGE_KINDS.map((k) => new Option(`${KINDS[k].mark} ${edgeWords(k, 2)}`, k)));
      return s;
    };
    [this.#wires, this.#kinds] = [[wire(0), wire(1)], [kind(0), kind(1)]];
    this.#ask.setAttribute("role", "group");
    this.#ask.setAttribute("aria-label", tr("Between which edges"));
    this.#ask.append(el("span", null, tr("From")), this.#wires[0], this.#kinds[0], el("span", null, tr("to the next")), this.#wires[1], this.#kinds[1]);
    this.#spread = new SpreadView({
      press: (i) => this.#goToBar(i),
      says: (i) => this.#barSays(i),
      drag: (at, held) => this.#drag(at, held),
      type: (text) => this.#type(text),
      step: (by) => this.#step(by),
      narrow: (side) => {
        this.#wrong = side;
        this.#narrow(side);
        this.#sayAgain();
      },
      sized: () => void this.#count(),
    });
    this.#apart.setAttribute("role", "group");
    this.#apart.setAttribute("aria-label", tr("Edges in no pair"));
  }

  // What it is asked ------------------------------------------------------------------------------

  /** Opened for the first time, it lists how long a wire's rise is from its next: of the wire
   * pointed at, else of the first that has any, else of the first. */
  start(): void {
    const l = this.#pairs.loaded();
    if (this.#ends || !l) return;
    const [pointed, all] = [this.#pairs.pointed(), this.#digital(l)];
    // Of the only one there is, it is told once that it has none.
    this.#try(pointed !== null ? [pointed] : all.length > 1 ? [...all, all[0]] : all);
  }

  #try([channel, ...next]: readonly number[]): void {
    if (channel === undefined) return;
    this.#set([{ channel, kind: "rise" }, { channel, kind: "rise" }]);
    this.#next = next;
  }

  /** The digital channels, those drawn before the others. */
  #digital(l: Loaded): readonly number[] {
    const drawn = this.#pairs.drawn();
    return [...drawn, ...l.info.channels.flatMap((c, i) => (c.kind === "digital" && !drawn.includes(i) ? [i] : []))];
  }

  /** Lists the pairs from each edge of `ends` to the next of the other, which the cursors `of`
   * stand on. */
  take(ends: readonly [PairEnd, PairEnd], of: string): void {
    const before = this.#here && this.#ends ? { ends: this.#ends, limit: this.#limit, wrong: this.#wrong } : null;
    this.#widened = null;
    this.#set(ends, of, before);
  }

  /** Whether it lists what it was opened for with the cursors `of`. */
  isFor(of: string): boolean {
    return this.#for === of;
  }

  /** Lists again what it did before it was opened for the cursors. Whether it listed anything. */
  takeBack(): boolean {
    const was = this.#before;
    if (!was) return false;
    this.#set(was.ends);
    this.#wrong = was.wrong;
    if (was.limit) this.#limitTo(was.limit);
    return true;
  }

  #change(end: 0 | 1, to: Partial<PairEnd>): void {
    if (!this.#ends) return;
    const now = { ...this.#ends[end], ...to };
    this.#widened = null;
    this.#set(end === 0 ? [now, this.#ends[1]] : [this.#ends[0], now]);
  }

  #set(ends: readonly [PairEnd, PairEnd], of = "", before: Listed | null = null): void {
    // A limit is of these two wires: between others it says nothing.
    if (this.#ends?.some((e, i) => e.channel !== ends[i].channel)) [this.#limit, this.#wrong] = [null, "over"];
    [this.#ends, this.#for, this.#before, this.#next] = [ends, of, before, []];
    this.refresh();
  }

  /** The names of the channels, or what the view does to them, may be others: asks again where that
   * changes the answer. */
  refresh(): void {
    const l = this.#pairs.loaded();
    if (!this.#ends || !l) return;
    const named = this.#sentence(l);
    // Every tick: a channel moved earlier may reach before the capture's start.
    const ask: PairsAsk = { ends: this.#ends, start: Number.MIN_SAFE_INTEGER, end: Number.MAX_SAFE_INTEGER, shape: this.#pairs.shape() };
    const asked = JSON.stringify(ask);
    if (asked === this.#asked) {
      if (!named) return;
      this.#draw();
      this.#sayAgain();
      return this.#shelf.resaid();
    }
    this.#asked = asked;
    this.#close();
    if (this.#pairs.selected()) this.#pairs.letGo();
    this.#draw();
    this.#shelf.restart();
    if (l.source.pairs) void this.#begin(l, ask);
  }


  /** What the sentence can be about: the channels drawn before those that aren't. Whether they have
   * other names now. */
  #sentence(l: Loaded): boolean {
    const all = this.#digital(l).map((i) => [i, this.#pairs.name(i)] as const);
    const says = JSON.stringify(all);
    const other = this.#wires[0].dataset.says !== says;
    this.#ends!.forEach((e, i) => {
      const [wire, kind] = [this.#wires[i], this.#kinds[i]];
      if (wire.dataset.says !== says) {
        wire.dataset.says = says;
        wire.replaceChildren(...all.map(([index, name]) => optionOf(name, String(index))));
      }
      [wire.value, kind.value] = [String(e.channel), e.kind];
      titleChosen(wire, "");
      cutChosen(wire);
    });
    return other;
  }

  async #begin(l: Loaded, ask: PairsAsk): Promise<void> {
    const asked = this.#asked;
    try {
      const reading = await l.source.pairs!(ask);
      if (asked !== this.#asked) return reading.close();
      this.#reading = reading;
      this.#go();
    } catch (e) {
      if (asked === this.#asked && !isAbort(e)) this.host.fail(e);
    }
  }

  /** Reads on from where it stands. */
  #go(): void {
    const reading = this.#reading;
    if (!reading || !this.#here || this.#run || this.#read?.done || this.#stopped) return;
    const run = (this.#run = new AbortController());
    const on = async () => {
      while (!this.#read?.done) {
        const read = await reading.on(run.signal);
        if (reading !== this.#reading) return;
        if (read.count > 0) this.#next = [];
        else if (read.done && this.#next.length > 0) return this.#try(this.#next);
        this.#read = read;
        if (read.count > 0) this.#stretch ??= stretchOf([read.median ?? read.shortest[2]], this.host.length());
        // Before it reads on: they are counts of what was read last.
        await this.#count();
        if (reading !== this.#reading) return;
        if (read.done) this.#shelf.changed();
        else {
          this.#grew = true;
          this.#shelf.grew();
        }
      }
    };
    void on()
      .catch((e: unknown) => {
        if (!isAbort(e) && reading === this.#reading) this.host.fail(e);
      })
      .finally(() => {
        if (this.#run === run) this.#run = null;
      });
  }

  #pause(): void {
    this.#run?.abort();
    this.#run = null;
  }

  #close(): void {
    this.#pause();
    this.#reading?.close();
    this.#reading = this.#read = this.#past = this.#scale = this.#under = this.#sought = this.#stretch = this.#alone = this.#gone = null;
    this.#rows = NONE;
    this.#stopped = this.#grew = false;
  }

  /** The recording is gone. */
  override gone(): void {
    this.#asked = "";
    this.#close();
  }

  override left(): void {
    this.#here = false;
    this.#pause();
  }

  override get halt(): ListSource["halt"] {
    const r = this.#read;
    if (!r || r.done) return null;
    return {
      stopped: this.#stopped,
      press: () => {
        this.#stopped = !this.#stopped;
        if (this.#stopped) this.#pause();
        else this.#go();
        this.#shelf.headed();
      },
    };
  }

  // Counting --------------------------------------------------------------------------------------

  get #timebase(): Ratio {
    return this.host.timebase();
  }

  /** Ticks of the pairs' unit in a second, for what is drawn. */
  get #rate(): number {
    const { num, den } = this.#timebase;
    const u = this.#read!.unit;
    return num / den / (u.own ? u.num / u.den : 1);
  }

  /** A pair's `ticks` as its time reads. */
  #time(ticks: number): string {
    return formatPair(ticks, this.#read!.unit, this.#timebase);
  }

  /** The limit between two whole ticks, or on one. */
  get #cut(): readonly [number, number] | null {
    return this.#limit && this.#read && pairLimit(this.#limit.time, this.#read.unit, this.#timebase);
  }

  /** What a pair of `ticks` is past, where it is on the wrong side of the limit: "over 10 µs". */
  #pastBy(ticks: number): string | null {
    const cut = this.#cut;
    if (!cut) return null;
    const [least, end] = ticksPast(this.#wrong, cut);
    if (ticks < least || ticks >= end) return null;
    const value = this.#limit!.says;
    return this.#wrong === "under" ? tr("under {limit}", { limit: value }) : tr("over {limit}", { limit: value });
  }

  /** Counts the pairs under each bar's start and past the limit, again after the last change. */
  #count(): Promise<void> {
    if (this.#counting) {
      this.#countAgain = true;
      return this.#counting;
    }
    const counts = async () => {
      do {
        this.#countAgain = false;
        const [reading, read] = [this.#reading, this.#read];
        if (!reading || !read) break;
        if (read.count === 0) {
          this.#draw();
          break;
        }
        const cut = this.#cut;
        if (!this.#held || !this.#scale) this.#scale = new Spread(read.shortest[2], read.longest[2], cut && cut[1]);
        const bounds = this.#scale.bars(this.#spread.room);
        const [under, past] = await Promise.all([reading.under(Float64Array.from(bounds)), cut && reading.past(...cut)]);
        if (reading !== this.#reading) return;
        // While it reads, too many different times are counted once it is done.
        if (under || read.done || !this.#under) [this.#under, this.#bounds] = [under, bounds];
        // The limit may have gone meanwhile.
        this.#past = this.#limit && past;
        this.#draw();
      } while (this.#countAgain);
    };
    this.#counting = counts()
      .catch((e: unknown) => {
        if (!isAbort(e)) this.host.fail(e);
      })
      .finally(() => {
        this.#counting = null;
        if (this.#countAgain) void this.#count();
      });
    return this.#counting;
  }

  get #limitShown(): LimitShown | null {
    const [cut, limit, past] = [this.#cut, this.#limit, this.#past];
    if (!limit) return null;
    return {
      at: cut ? (cut[0] + cut[1]) / 2 : 0,
      says: limit.says,
      past,
      title: past ? tr("{over} over {limit}, {under} under it", { over: pairsSaid(past.over), limit: limit.says, under: formatCount(past.under) }) : tr("The limit, {limit}", { limit: limit.says }),
      wrong: this.#wrong,
      alone: lone(this.#alone) ? null : this.#alone,
    };
  }

  #draw(): void {
    const read = this.#read;
    const bars = read && read.count > 0 && this.#scale ? { scale: this.#scale, bounds: this.#bounds, under: this.#under, rate: this.#rate } : null;
    this.#spread.show(bars, this.#limitShown, this.#pairs.selected()?.ticks ?? null);
    this.#sayApart();
  }

  // The limit -------------------------------------------------------------------------------------

  #drag(at: number | null, held: boolean): void {
    const [read, scale] = [this.#read, this.#scale];
    if (!read || !scale) return;
    this.#held = held;
    this.#limitTo(at === null ? null : this.#limitOf(scale.limit(at, this.#rate)));
  }

  #step(by: 1 | -1): void {
    const [read, scale, cut] = [this.#read, this.#scale, this.#cut];
    if (!read || !scale) return;
    const at = cut ? scale.at((cut[0] + cut[1]) / 2) : 1;
    // A coarse scale's least step may be no more than the limit was rounded by.
    let to = this.#limitOf(scale.limit(at, this.#rate, by));
    if (to.says === this.#limit?.says) to = this.#limitOf(scale.limit(at, this.#rate, 2 * by));
    this.#limitTo(to);
  }

  #limitOf(says: string): Limit {
    return { time: parseTime(says.replace("\u00a0", " "))!, says };
  }

  /** The limit as typed: a number alone in the unit the shortest pair is shown in. */
  #type(text: string): string | null {
    if (text === "") {
      this.#limitTo(null);
      return null;
    }
    const read = this.#read;
    const shown = read && read.count > 0 ? this.#time(read.shortest[2]) : "";
    const time = typedTime(text, this.#limit?.says ?? shown);
    if (!time || ("seconds" in time && time.seconds.mantissa < 0n)) return tr('Write a time as "10 us"');
    const unit = /[a-z\u00b5\u03bc]+$/i.exec(text)?.[0] ?? /[a-z\u00b5]+$/i.exec(this.#limit?.says ?? shown)?.[0] ?? "ticks";
    this.#limitTo({ time, says: `${/^[\d.]+/.exec(text)?.[0] ?? text}\u00a0${unit.replace("us", "\u00b5s")}` });
    return null;
  }

  #limitTo(limit: Limit | null): void {
    if (limit?.says === this.#limit?.says && this.#held) return;
    this.#limit = limit;
    if (limit === null) {
      this.#past = null;
      if (!this.#held) this.#wrong = "over";
      if (this.#alone !== null && !lone(this.#alone)) {
        this.#alone = null;
        this.#shelf.restart();
      }
    }
    this.#spread.move(this.#limitShown);
    void this.#count().then(() => this.#limited());
  }

  /** What is past the limit is others: in the rows, and on the card. */
  #limited(): void {
    if (this.#alone === null || lone(this.#alone)) this.#shelf.resaid();
    else this.#shelf.changed();
    this.#sayAgain();
  }

  /** The pair selected is said as the limit and the names are now. */
  #sayAgain(): void {
    const p = this.#pairs.selected();
    if (p && p.ticks !== null) this.#shelf.said(this.#now(p));
  }

  // The rows --------------------------------------------------------------------------------------

  override get head(): HTMLElement {
    return this.#ask;
  }

  override get over(): HTMLElement | null {
    return this.#any ? this.#spread.el : null;
  }

  /** Whether there are pairs, or may still be. */
  get #any(): boolean {
    const r = this.#read;
    return !!this.#pairs.loaded()?.source.pairs && !(r?.done && r.count === 0);
  }

  override get below(): HTMLElement | null {
    return this.#pairs.loaded()?.source.pairs ? this.#apart : null;
  }

  override get file(): string {
    return "pairs.tsv";
  }

  override get windowed(): boolean {
    return false;
  }

  override get wires(): readonly number[] {
    return this.#ends ? [...new Set(this.#ends.map((e) => e.channel))] : [];
  }

  override get inTime(): boolean {
    return this.#order === "time" || lone(this.#alone);
  }

  override get order(): ListSource["order"] {
    const [most, least] = (this.#total?.orders ?? []).map((english) => {
      const order = saidOf(english);
      return tr("{order} first", { order: `${order[0].toUpperCase()}${order.slice(1)}` });
    });
    return {
      options: [["time", tr("In order of time")], ["longest", tr("Longest first")], ["shortest", tr("Shortest first")], ...(this.#total ? [["most", most], ["least", least]] as const : [])],
      value: this.#order,
      usual: "time",
      take: (v) => {
        this.#order = v as Order;
        this.#shelf.restart();
      },
    };
  }

  /** Every pair it counts, those it has no row for too. */
  override summed(): ReturnType<ListSource["summed"]> {
    const [r, a, cut] = [this.#read, this.#alone, this.#cut];
    if (lone(a) || r?.count === 0) return null;
    if (!r?.done) return undefined;
    const ask = JSON.parse(this.#asked) as PairsAsk;
    return a === null || !cut ? ask : { ...ask, lasting: ticksPast(a, cut) };
  }

  /** Pairs in order of a total that is no longer there go back to that of time. */
  override totalled(of: Figured | null): void {
    this.#total = of;
    if (!byTotal(this.#order)) return;
    if (!of) this.#order = "time";
    this.#shelf.restart();
  }

  /** Whether every pair is among the first held. */
  get #whole(): boolean {
    const r = this.#read;
    return r !== null && r.first.length === 3 * r.count;
  }

  override get tally(): Tally | null {
    const r = this.#read;
    if (!r) return null;
    const held = this.#rows.length / 3;
    const a = this.#alone;
    const count = a === null ? r.count : a === "unsure" ? r.unsure.count : lone(a) ? r.alone[a].count : (this.#past?.[a] ?? held);
    const narrowed = a === null ? null : () => this.#narrow(a);
    if (held > 0 && held < count && r.done) {
      const by = this.inTime ? "time" : this.#order;
      const parts = by === "longest" ? trParts("the longest {n} of {all}") : by === "shortest" ? trParts("the shortest {n} of {all}") : trParts("the first {n} of {all}");
      const [lead, tail] = eitherSide(parts, "n", { all: formatCount(count) });
      return { lead, n: held, tail, narrowed, partly: true };
    }
    const past = a !== null && !lone(a);
    const [lead, tail] = past ? eitherSide(trParts("{n} of {all}"), "n", { all: formatCount(r.count) }) : !r.done ? eitherSide(trParts("{n} so far"), "n") : a === null ? eitherSide(trParts("all {n}"), "n") : ["", ""];
    return { lead, n: count, tail, narrowed };
  }

  override get done(): number | null {
    return this.#read && !this.#read.done ? this.#read.part : null;
  }

  override get empty(): string {
    const l = this.#pairs.loaded();
    if (l && !l.source.pairs) return isMergePreview(l.src) ? tr("Save the merge first, then pair its edges.") : tr("This recording's edges can't be paired here.");
    const a = this.#alone;
    // While the limit is dragged, those past it may be none of the pairs held.
    if (a !== null && !lone(a)) {
      if (this.#past?.[a]) return "\u2026";
      const limit = this.#limit?.says ?? "";
      return a === "under" ? tr("None under {limit}.", { limit }) : tr("None over {limit}.", { limit });
    }
    return this.#read?.done === false ? tr("None so far.") : tr("No pairs of these edges.");
  }

  override get chips(): readonly Chip[] {
    const r = this.#read;
    if (!this.#any) return [];
    const figure = (says: "shortest" | "median" | "longest", ticks: number | null, find: () => Promise<PairShown | null>): Chip => ({
      says: { shortest: tr("shortest"), median: tr("median"), longest: tr("longest") }[says],
      figure: ticks === null || r?.count === 0 ? "\u2013" : this.#time(ticks),
      holds: !r?.done,
      count: 0,
      on: this.#isAt(says),
      press: () => this.#goTo(says, find),
    });
    const listed = (of: "shortest" | "longest") => () => Promise.resolve(r && r.count > 0 ? this.#shown(r[of][0], r[of][1], r[of][2]) : null);
    return [
      figure("shortest", r?.shortest[2] ?? null, listed("shortest")),
      figure("median", r?.median ?? null, () => this.#firstOf(r!.median!, r!.median! + 1)),
      figure("longest", r?.longest[2] ?? null, listed("longest")),
    ];
  }

  override async read(): Promise<Float64Array | null> {
    this.#here = true;
    if (!this.#pairs.loaded()?.source.pairs) return NONE;
    this.#go();
    if (!this.#read) return null;
    let rows = (await this.#ranked()) ?? this.#listed(this.#read);
    while (rows === null) {
      const sought = this.#sought!;
      const all = await sought.rows;
      if (!this.#read || !all) return null;
      rows = sought === this.#sought ? all : this.#listed(this.#read);
    }
    this.#rows = rows;
    const n = rows.length / 3;
    return Float64Array.from({ length: 2 * n }, (_, i) => rows[3 * (i % n) + (i < n ? 0 : 1)]);
  }

  /** The rows by what the channel beside them comes to; null where they are in another order, or that
   * can't be told. */
  async #ranked(): Promise<Float64Array | null> {
    const { summed, order } = { summed: this.summed(), order: this.#order };
    if (!byTotal(order) || !summed) return null;
    return (await this.#shelf.total())?.[order] ?? null;
  }

  /** The rows as they are to be listed; null where `#sought` has them. */
  #listed(r: PairsRead): Float64Array | null {
    const a = this.#alone;
    const by = byTotal(this.#order) ? "time" : this.#order;
    if (lone(a)) {
      const { first } = a === "unsure" ? r.unsure : r.alone[a];
      return Float64Array.from({ length: 3 * first.length }, (_, i) => (i % 3 === 2 ? NaN : first[Math.floor(i / 3)]));
    }
    const cut = this.#cut;
    if (a === null || !cut) return this.#whole ? ordered(r.first, by) : by === "time" ? r.first : r[by];
    const [least, end] = ticksPast(a, cut);
    const past = (of: Float64Array) => kept(of, (t) => t >= least && t < end);
    if (this.#whole) return ordered(past(r.first), by);
    const furthest = a === "under" ? "shortest" : "longest";
    const held = past(r[furthest]);
    // Fewer than are listed: those are all there are.
    if (held.length < r[furthest].length) return ordered(held, by);
    if (by === furthest) return held;
    const of = `${least} ${end} ${by}`;
    if (this.#sought?.of !== of) {
      if (this.#held || !r.done) return past(by === "time" ? r.first : r[by]);
      this.#sought = { of, rows: this.#within([least, end], Infinity, by) };
    }
    return null;
  }

  /** The pairs that last from the one to less than the other of `lasting`, in ticks, read on their own: the
   * first `most` in time, or as many as are listed `by` another order. */
  async #within(lasting: readonly [number, number], most: number, by: PairOrder): Promise<Float64Array | null> {
    const l = this.#pairs.loaded();
    if (!l?.source.pairs) return null;
    const own = await l.source.pairs({ ...(JSON.parse(this.#asked) as PairsAsk), lasting, by });
    try {
      let read = await own.on();
      while (!read.done && (by !== "time" || read.first.length < 3 * Math.min(most, FIRST))) read = await own.on();
      return read.first;
    } finally {
      own.close();
    }
  }

  override rows(from: number, to: number): ReturnType<ListSource["rows"]> {
    const rows: Promise<Row>[] = [];
    for (let i = from; i < Math.min(to, this.#rows.length / 3); i++) rows.push(this.#row(...triple(this.#rows, i)));
    const stretch = this.#stretch ?? stretchOf([], this.host.length());
    return Promise.all(rows).then((rows) => ({ rows, stretch }));
  }

  async #row(start: number, end: number, ticks: number): Promise<Row> {
    const p = Number.isNaN(ticks) ? await this.#lone(start) : this.#shown(start, end, ticks);
    const time = p.when[0];
    const past = p.ticks === null ? null : this.#pastBy(p.ticks);
    const long = p.ticks === null ? null : this.#time(p.ticks);
    return {
      icon: "pairs",
      fault: past !== null,
      time,
      kind: null,
      words: long === null ? p.heading : () => el("span", "figures", long),
      whole: p.whole,
      marked: false,
      said: `${time}  ${long ?? p.whole}${past ? `, ${past}` : ""}`,
      start,
      end,
      pick: () => this.#pairs.select(this.#now(p)),
    };
  }

  override selected(): Promise<number | null> {
    return Promise.resolve(this.#at);
  }

  /** The row of the pair selected. */
  get #at(): number | null {
    const [p, r] = [this.#pairs.selected(), this.#rows];
    for (let i = 0; p && i < r.length; i += 3) if (r[i] === p.start && r[i + 1] === p.end && Number.isNaN(r[i + 2]) === (p.ticks === null)) return i / 3;
    return null;
  }

  /** The place of the pair selected among the rows, and how many they are. */
  get place(): readonly [number, number] | null {
    const at = this.#at;
    return at === null ? null : [at + 1, this.#rows.length / 3];
  }

  /** The row after the pair selected, or before it: by its time where it is in none. */
  #beside(by: 1 | -1): number | null {
    const [at, p, n] = [this.#at, this.#pairs.selected(), this.#rows.length / 3];
    if (!p || (at === null && !this.inTime)) return null;
    let to = at === null ? 0 : at + by;
    if (at === null) {
      while (to < n && this.#rows[3 * to] <= p.start) to++;
      if (by < 0) to--;
    }
    return to >= 0 && to < n ? to : null;
  }

  canStep(by: 1 | -1): boolean {
    return this.#beside(by) !== null;
  }

  /** Selects the row beside the pair selected. */
  async step(by: 1 | -1): Promise<void> {
    const to = this.#beside(by);
    if (to !== null) (await this.#row(...triple(this.#rows, to))).pick();
  }

  /** The pair selected is another, or none. */
  marked(): void {
    const p = this.#pairs.selected();
    if (this.#gone && (p?.start !== this.#gone.to.start || p.end !== this.#gone.to.end)) {
      this.#gone = null;
      this.#shelf.headed();
    }
    this.#draw();
  }

  override async copied(from: number, to: number): ReturnType<ListSource["copied"]> {
    if (!this.#ends || !this.#read) return null;
    const edges = lone(this.#alone);
    const heads = this.#ends.map((e) => `${this.#pairs.name(e.channel).whole} ${KINDS[e.kind].one}`);
    const past = this.#limit && `${this.#wrong} ${this.#limit.says.replace("\u00a0", " ")}`;
    const lines = [edges ? "time (ms)\tedge" : [`${heads[0]} (ms)`, `${heads[1]} (ms)`, "length (ms)", ...(past ? [past] : [])].join("\t")];
    for (let i = from; i < to; i++) {
      const [a, b, t] = triple(this.#rows, i);
      if (edges) {
        const of = await this.#loneEnd(a);
        const whole = inEnglish(() => this.#loneHeading(of, this.#pairs.name(of.channel).whole, this.#alone));
        lines.push(`${this.host.ms(a, of.channel)}\t${whole}`);
      } else lines.push([this.host.ms(a, this.#ends[0].channel), this.host.ms(b, this.#ends[1].channel), plainFigure(this.#time(t), TIME_UNITS, "ms"), ...(past ? [this.#pastBy(t) ? "yes" : ""] : [])].join("\t"));
    }
    const n = lines.length - 1;
    return { text: lines.join("\n") + "\n", says: trN(n, "Copied {n} row", "Copied {n} rows", { n: formatCount(n) }) };
  }

  // One pair --------------------------------------------------------------------------------------

  /** The pair of the edges at `start` and `end`, as the limit and the names are now. */
  #shown(start: number, end: number, ticks: number): PairShown {
    const [a, b] = this.#ends!;
    const long = this.#time(ticks);
    const past = this.#pastBy(ticks);
    const [of, onto] = [this.#pairs.name(a.channel), this.#pairs.name(b.channel)];
    const heading = (is: keyof Name) => {
      if (a.channel !== b.channel) return tr("{first} to {second}", { first: of[is], second: onto[is] });
      return a.kind === b.kind && a.kind !== "edge" ? tr("{first} period", { first: of[is] }) : tr("{first} pulse", { first: of[is] });
    };
    const [from, to] = [this.host.time(start, a.channel), this.host.time(end, b.channel)];
    return {
      start,
      end,
      ticks,
      room: end - start,
      heading: heading("shown"),
      whole: heading("whole"),
      when: [from, long],
      cells: [
        this.#edgeCell(from, a, start),
        cell(past ?? tr("to the next"), long, start, end, past !== null),
        this.#edgeCell(to, b, end),
      ],
      span: { start, end, channels: this.#named([a, b]) },
      on: [a.channel, b.channel],
    };
  }

  /** The same, as it is said now. */
  #now(p: PairShown): PairShown {
    return p.ticks === null ? p : this.#shown(p.start, p.end, p.ticks);
  }

  /** The end that the edge at `tick`, which is in no pair, is of. */
  async #loneEnd(tick: number): Promise<PairEnd> {
    const [ends, a] = [this.#ends!, this.#alone];
    const of = a === 0 || a === 1 ? ends[a] : ((await this.#endAt(tick)) ?? ends[0]);
    // Other edges may be asked for by now.
    if (!this.#read) throw aborted();
    return of;
  }

  #loneHeading(of: PairEnd, name: string, a: Alone | null): string {
    const edge = edgeWords(of.kind, 1);
    return a === "unsure" ? `${name} ${edge}` : tr("{name} {edge}, in no pair", { name, edge });
  }

  /** An edge at `tick` that is in no pair. */
  async #lone(tick: number): Promise<PairShown> {
    const a = this.#alone;
    const of = await this.#loneEnd(tick);
    const time = this.host.time(tick, of.channel);
    const { num, den } = this.#timebase;
    const name = this.#pairs.name(of.channel);
    const heading = (is: keyof Name) => this.#loneHeading(of, name[is], a);
    return {
      start: tick,
      end: tick,
      ticks: null,
      room: ((this.#read!.median ?? 0) * num) / den / this.#rate,
      heading: heading("shown"),
      whole: heading("whole"),
      when: [time, null],
      cells: [this.#edgeCell(time, of, tick)],
      span: { start: tick, end: tick, channels: this.#named([of]) },
      on: [of.channel],
    };
  }

  /** The end that an edge at `tick` is of. */
  async #endAt(tick: number): Promise<PairEnd | null> {
    const l = this.#pairs.loaded();
    for (const e of l ? this.#ends! : []) {
      const { level, ticks } = await l!.source.edges(e.channel, tick, tick + 1);
      if (ticks.length > 0 && (e.kind === "edge" || (e.kind === "rise") === (level === 0))) return e;
    }
    return null;
  }

  /** The cell of an edge of `e` at `tick`, `time` as it reads. */
  #edgeCell(time: string, e: PairEnd, tick: number): CellShown {
    const { shown, whole } = this.#pairs.name(e.channel);
    const { mark } = KINDS[e.kind];
    return { ...cell(time, `${shown} ${mark}`, tick, tick), whole: `${whole} ${mark}` };
  }

  #named(ends: readonly PairEnd[]): readonly string[] {
    const channels = this.#pairs.loaded()?.info.channels;
    return [...new Set(ends.map((e) => channels?.[e.channel].name ?? ""))];
  }

  // Going to one ----------------------------------------------------------------------------------

  #isAt(by: string): boolean {
    const p = this.#pairs.selected();
    return this.#gone?.by === by && p?.start === this.#gone.to.start && p.end === this.#gone.to.end;
  }

  /** Goes to the pair `find` finds for the chip or the bar `by`, or back where it is there. */
  #goTo(by: string, find: () => Promise<PairShown | null>): void {
    void this.#going(by, find).catch((e: unknown) => !isAbort(e) && this.host.fail(e));
  }

  async #going(by: string, find: () => Promise<PairShown | null>): Promise<void> {
    if (this.#isAt(by)) {
      const { back } = this.#gone!;
      return this.#shelf.leaving(() => {
        this.#pairs.letGo();
        back();
      });
    }
    const reading = this.#reading;
    const to = await find();
    if (!to || reading !== this.#reading) return;
    this.#shelf.leaving(() => {
      const before = this.#gone;
      const ways = [this.#pairs.select(to), this.#shelf.toSelected()];
      // From one gone to straight after another, the way back is that of both.
      this.#gone = { by, to, back: () => (ways.forEach((back) => back()), before?.back()) };
      this.#shelf.headed();
    });
  }

  /** The first pair that lasts from `least` ticks to less than `end`. */
  async #firstOf(least: number, end: number): Promise<PairShown | null> {
    const r = this.#read!;
    const at = (of: Float64Array) => {
      for (let i = 2; i < of.length; i += 3) if (of[i] >= least && of[i] < end) return this.#shown(...triple(of, (i - 2) / 3));
      return null;
    };
    const held = at(r.first);
    if (held || this.#whole) return held;
    const reading = this.#reading;
    const found = await this.#within([least, end], 1, "time");
    return found && reading === this.#reading ? at(found) : null;
  }

  #goToBar(i: number): void {
    const [least, end] = [this.#bounds[i], this.#bounds[i + 1]];
    this.#goTo(`bar ${least}`, () => this.#firstOf(least, end));
  }

  #barSays(i: number): string {
    const [least, end, n] = [this.#bounds[i], this.#bounds[i + 1], this.#under![i + 1] - this.#under![i]];
    return end - least > 1
      ? tr("{pairs} from {from} to {to}", { pairs: pairsSaid(n), from: this.#time(least), to: this.#time(end - 1) })
      : trN(n, "{n} pair of {time}", "{n} pairs of {time}", { n: formatCount(n), time: this.#time(least) });
  }

  // Edges in no pair ------------------------------------------------------------------------------

  /** Has the list hold what is `a` alone, or all again. */
  #narrow(a: Alone): void {
    this.#alone = this.#alone === a ? null : a;
    this.#draw();
    this.#shelf.restart();
  }

  #sayApart(): void {
    const [r, ends] = [this.#read, this.#ends];
    const chips: { readonly key: string; readonly n: number; readonly says: Name; readonly on: boolean; press(): void }[] = [];
    if (r && ends) {
      const of = (end: 0 | 1, says: (name: string) => string): Name => {
        const { shown, whole } = this.#pairs.name(ends[end].channel);
        return { shown: says(shown), whole: says(whole) };
      };
      const unpaired = (end: 0 | 1) => {
        const { count } = r.alone[end];
        const { kind } = ends[end];
        const alone = (name: string) =>
          kind === "rise"
            ? trN(count, "{name} rise in no pair", "{name} rises in no pair", { name })
            : kind === "fall"
              ? trN(count, "{name} fall in no pair", "{name} falls in no pair", { name })
              : trN(count, "{name} edge in no pair", "{name} edges in no pair", { name });
        // On one wire each edge has its next: none is left out but at a gap or an end.
        if (count > 0 && ends[0].channel !== ends[1].channel) chips.push({ key: `lone ${end}`, n: count, says: of(end, alone), on: this.#alone === end, press: () => this.#narrow(end) });
      };
      unpaired(0);
      unpaired(1);
      const n = r.unsure.count;
      if (n > 0) chips.push({ key: "unsure", n, says: named(trN(n, "edge whose partner may not be recorded", "edges whose partner may not be recorded")), on: this.#alone === "unsure", press: () => this.#narrow("unsure") });
      const [w, was] = [r.wider, this.#widened];
      if (was) chips.push({ key: "wider", n: r.count, says: of(was.end, (name) => tr("with both edges of {name}", { name })), on: true, press: () => this.#change(was.end, { kind: was.from }) });
      else if (w) {
        const under = this.#past?.wider;
        chips.push({
          key: "wider",
          n: w.count,
          says: of(w.end, (name) => {
            const said = { name, shortest: this.#time(w.shortest[2]) };
            return under
              ? tr("with both edges of {name}, the shortest {shortest}, {n} under {limit}", { ...said, n: formatCount(under), limit: this.#limit!.says })
              : tr("with both edges of {name}, the shortest {shortest}", said);
          }),
          on: false,
          press: () => this.#widen(w.end),
        });
      }
    }
    const says = JSON.stringify(chips);
    if (this.#apart.dataset.says === says) return;
    this.#apart.dataset.says = says;
    const had = new Map([...this.#apart.children].map((b) => [(b as HTMLElement).dataset.key, b as HTMLButtonElement]));
    this.#apart.replaceChildren(...chips.map((c) => {
      const b = had.get(c.key) ?? el("button", "chip");
      b.type = "button";
      b.dataset.key = c.key;
      b.setAttribute("aria-pressed", String(c.on));
      const { shown, whole } = c.says;
      b.replaceChildren(el("b", null, formatCount(c.n)), el("span", null, shown));
      b.title = whole === shown ? "" : whole;
      b.ariaLabel = whole === shown ? null : `${formatCount(c.n)} ${whole}`;
      b.onclick = c.press;
      return b;
    }));
    // The line is held for what may come to stand in it, and then stays: the rows are under it.
    this.#apart.hidden = chips.length === 0 && r?.done === true && !this.#grew;
  }

  #widen(end: 0 | 1): void {
    const from = this.#ends![end].kind;
    const [mine, others] = [{ ...this.#ends![end], kind: "edge" as const }, this.#ends![other(end)]];
    this.#set(end === 0 ? [mine, others] : [others, mine]);
    this.#widened = { end, from };
  }
}

/** The most pairs a read lists in order of time, as crates/wasm's `IN_TIME`. */
const FIRST = 10_000;

/** Row `i` of `of`. */
const triple = (of: Float64Array, i: number): [number, number, number] => [of[3 * i], of[3 * i + 1], of[3 * i + 2]];

function kept(of: Float64Array, wanted: (ticks: number) => boolean): Float64Array {
  const out: number[] = [];
  for (let i = 0; i < of.length; i += 3) if (wanted(of[i + 2])) out.push(of[i], of[i + 1], of[i + 2]);
  return Float64Array.from(out);
}

/** The pairs `of`, any order, in order `by`: of equal lengths the earliest first. */
function ordered(of: Float64Array, by: PairOrder): Float64Array {
  const at = Array.from({ length: of.length / 3 }, (_, i) => i);
  const long = (i: number) => of[3 * i + 2];
  const start = (a: number, b: number) => of[3 * a] - of[3 * b];
  at.sort(by === "time" ? start : (a, b) => (by === "longest" ? long(b) - long(a) : long(a) - long(b)) || start(a, b));
  return Float64Array.from({ length: of.length }, (_, i) => of[3 * at[Math.floor(i / 3)] + (i % 3)]);
}
