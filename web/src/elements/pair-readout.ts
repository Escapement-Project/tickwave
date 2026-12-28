// Every pair of edges like the one the cursors are on, in a view's shelf: the rule they were found
// by, how many, the shortest, the median and the longest, how many a typed limit parts, and the edges
// in no pair. A figure takes the cursors to its pair, and the toolbar's stepper walks the rest.

import { EDGE_KINDS, formatPair, pairLimit, type ChannelShape, type EdgeKind, type PairEnd, type PairsAsk, type PairsPast, type PairsRead, type PairsReading } from "../pairs.ts";
import { formatCount } from "../readouts.ts";
import { isMergePreview } from "../merge-preview.ts";
import { isAbort } from "../source.ts";
import { typedTime, type TimeSpec } from "../time.ts";
import type { Loaded } from "./base.ts";
import { held, lineOf, scroller } from "./dom.ts";

export const PAIRS_CSS = `
.readout .pairs { display: grid; align-content: start; gap: 5px; }
.readout .pairs .rule { gap: 2px 5px; }
.readout .pairs b { font-weight: 600; color: var(--ink, CanvasText); }
.readout .pairs .where { margin-left: 9px; }
.readout .pairs .told { color: var(--ink, CanvasText); }
/* A figure that takes the cursors to its pair, set as the text it is; one of no pair is only text. */
.readout .go { margin: -6px -2px; padding: 6px 2px; border: 0; min-height: 0; background: none; font: inherit; color: inherit; text-align: start; cursor: pointer; }
.readout .go:disabled { opacity: 1; cursor: inherit; }
.readout .go:enabled .held > :first-child { text-decoration: underline; text-underline-offset: .2em; border-radius: 4px; }
.readout .go[aria-pressed=true] .held > :first-child { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); text-decoration-thickness: 2px; }
.readout .go:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -2px; border-radius: 4px; }
.readout .limit { box-sizing: border-box; width: 7em; padding: 2px 6px; font: inherit; color: var(--ink, CanvasText);
  background: var(--raised, Canvas); border: 1px solid var(--line, var(--ink-2, GrayText)); border-radius: 4px; }
.readout .limit:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -1px; }
.readout .limit[aria-invalid] { text-decoration: underline wavy; }
`;

/** What the answer needs of its view. */
export interface PairsHost {
  loaded(): Loaded | null;
  /** The name channel `index` is shown by. */
  name(index: number): string;
  cursors(): { readonly a: number | null; readonly b: number | null };
  /** The channel each cursor was last placed on, by its index; -1 for none. */
  cursorsOn(): { readonly a: number; readonly b: number };
  /** The digital channels drawn, by their indices. */
  digital(): readonly number[];
  /** What the view does to the channels it shapes. */
  shape(): readonly ChannelShape[];
  /** Puts the cursors on a pair of `ends`, or A alone on an edge in none, and shows it. */
  goToPair(ends: readonly [PairEnd, PairEnd], from: number, to: number | null): void;
  /** What the stepper walks has changed; with `chosen`, it walks it from now on. */
  stepsChanged(chosen: boolean): void;
  say(text: string): void;
  fail(e: unknown): void;
}

/** The lists the stepper walks. */
type Walk = "shortest" | "longest" | "under" | "over" | "first" | "second" | "unsure";

/** A list the stepper walks: its words, how many it is of, how many of them can be stepped to, and
 * which one the cursors are on, -1 for none. */
export interface PairSteps {
  readonly words: string;
  readonly count: number;
  readonly listed: number;
  readonly at: number;
}

/** A figure's place: as wide as the widest it has shown since the answer was asked for. */
class Place {
  readonly el: HTMLElement;
  #widest = "";

  constructor(el: HTMLElement) {
    this.el = el;
  }

  set(text: string, widest = text): void {
    if (widest.length > this.#widest.length) this.#widest = widest;
    this.el.replaceChildren(held(text, [this.#widest]));
  }

  forget(): void {
    this.#widest = "";
  }
}

const span = (className: string, ...parts: (string | Node)[]) => {
  const s = Object.assign(document.createElement("span"), { className });
  s.append(...parts);
  return s;
};

const counted = (n: number, kind: EdgeKind) => `${formatCount(n)} ${kind}${n === 1 ? "" : "s"}`;

export class PairReadout {
  readonly el = Object.assign(document.createElement("div"), { className: "pairs" });
  readonly #host: PairsHost;
  #ends: readonly [PairEnd, PairEnd] | null = null;
  /** What is being read, or was, in words to tell it from another. */
  #asked = "";
  #reading: PairsReading | null = null;
  #read: PairsRead | null = null;
  #limit: { readonly time: TimeSpec; readonly text: string } | null = null;
  #past: PairsPast | null = null;
  /** The list walked, and the edges of the pair the cursors were taken to. */
  #walk: { readonly of: Walk; from: number; to: number | null } | null = null;
  readonly #kinds: [HTMLSelectElement, HTMLSelectElement];
  readonly #names = [document.createElement("b"), document.createElement("b")];
  readonly #where = span("where");
  readonly #figures = { count: new Place(span("figures")), median: new Place(span("figures")) };
  readonly #go: Readonly<Record<Walk, { button: HTMLButtonElement; place: Place }>>;
  readonly #why = { first: span(""), second: span("") };
  readonly #unsure: HTMLElement;
  readonly #sides: HTMLElement[];
  readonly #none: HTMLElement;
  readonly #wider = Object.assign(lineOf([]), { hidden: true });
  readonly #box = Object.assign(document.createElement("input"), { type: "text", className: "limit", spellcheck: false, autocomplete: "off", placeholder: "none" });

  constructor(host: PairsHost) {
    this.#host = host;
    this.el.setAttribute("part", "pairs");
    const kind = (end: 0 | 1) => {
      const s = document.createElement("select");
      s.append(...EDGE_KINDS.map((k) => new Option(k)));
      s.addEventListener("change", () => {
        const [a, b] = this.#ends!;
        const now = { ...this.#ends![end], kind: s.value as EdgeKind };
        this.#ends = end === 0 ? [now, b] : [a, now];
        this.refresh();
      });
      return s;
    };
    this.#kinds = [kind(0), kind(1)];
    const go = (of: Walk) => {
      const button = Object.assign(document.createElement("button"), { type: "button", className: "go", disabled: true });
      button.addEventListener("click", () => this.#take(of, 0));
      return { button, place: new Place(button) };
    };
    const g = (this.#go = { shortest: go("shortest"), longest: go("longest"), under: go("under"), over: go("over"), first: go("first"), second: go("second"), unsure: go("unsure") });
    const figure = (name: string, of: Node) => span("", `${name} `, of);
    const pressed = (of: Walk) => span("figures", g[of].button);
    const rule = lineOf(["From each", this.#kinds[0], "of", this.#names[0], "to the next", this.#kinds[1], "of", this.#names[1], this.#where]);
    rule.classList.add("rule");
    const limit = document.createElement("label");
    limit.append("Limit", this.#box);
    this.#sides = [pressed("under"), pressed("over")];
    const found = lineOf([figure("count", this.#figures.count.el), figure("min", pressed("shortest")), figure("median", this.#figures.median.el), figure("max", pressed("longest")), limit, ...this.#sides]);
    this.#unsure = span("", pressed("unsure"), " cut off by a gap or an end");
    this.#none = lineOf(["Left out", span("", pressed("first"), " ", this.#why.first), span("", pressed("second"), " ", this.#why.second), this.#unsure]);
    this.#wider.classList.add("told");
    this.el.append(rule, found, this.#none, this.#wider);
    this.#box.addEventListener("change", () => void this.#takeLimit());
    this.#box.addEventListener("input", () => this.#box.removeAttribute("aria-invalid"));
    this.#box.addEventListener("keydown", (e) => {
      if (e.key === "Escape") this.#box.value = this.#limit?.text ?? "";
      else if (e.key !== "Enter") return;
      e.preventDefault();
      e.stopPropagation();
      void this.#takeLimit();
    });
  }

  get open(): boolean {
    return this.#ends !== null;
  }

  /** The list the stepper walks; null where the reader has gone to no pair. */
  get steps(): PairSteps | null {
    if (!this.#walk) return null;
    const { of, from, to } = this.#walk;
    const list = this.#list(of);
    return { words: this.#words(of), count: this.#count(of), listed: list.length, at: list.findIndex((p) => p[0] === from && p[1] === to) };
  }

  /** Goes to the pair `by` further along the list walked. */
  step(by: number): void {
    const s = this.steps;
    if (s) this.#take(this.#walk!.of, s.at < 0 ? 0 : s.at + by);
  }

  /** Reads every pair of edges like the two that the cursors are on. False, having said why, where
   * they aren't both on one, or the recording's can't be paired. */
  async ask(): Promise<boolean> {
    const ends = await this.#cursorEnds();
    if (ends === null) return false;
    this.#ends = ends;
    this.refresh();
    return true;
  }

  /** The edges the cursors are on, the earlier first. */
  async #cursorEnds(): Promise<[PairEnd, PairEnd] | null> {
    const l = this.#host.loaded();
    const { a, b } = this.#host.cursors();
    if (!l || a === null || b === null) return null;
    if (!l.source.pairs) {
      this.#host.say(isMergePreview(l.src) ? "Save the merge first, then pair its edges" : "This recording's edges can't be paired here");
      return null;
    }
    const on = this.#host.cursorsOn();
    const digital = this.#host.digital();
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

  close(): void {
    this.#stop();
    this.#ends = null;
    this.#asked = "";
    this.#leave();
  }

  /** Reads again where what it asks has changed since: the ends, or the shape. */
  refresh(): void {
    const l = this.#host.loaded();
    if (!this.#ends || !l?.source.pairs) return;
    // Every tick: a channel moved earlier may reach before the capture's start.
    const ask: PairsAsk = { ends: this.#ends, start: Number.MIN_SAFE_INTEGER, end: Number.MAX_SAFE_INTEGER, shape: this.#host.shape() };
    const asked = JSON.stringify(ask);
    this.#ends.forEach((e, i) => {
      const name = this.#host.name(e.channel);
      this.#names[i].textContent = name;
      this.#kinds[i].value = e.kind;
      this.#kinds[i].setAttribute("aria-label", `Which edges of ${name}`);
    });
    if (asked === this.#asked) return this.#draw();
    this.#asked = asked;
    this.#stop();
    this.#leave();
    for (const p of [this.#figures.count, this.#figures.median, ...Object.values(this.#go).map((g) => g.place)]) p.forget();
    this.#draw();
    void this.#readAll(l, ask);
  }

  async #readAll(l: Loaded, ask: PairsAsk): Promise<void> {
    const asked = this.#asked;
    this.el.setAttribute("aria-busy", "true");
    let reading: PairsReading | null = null;
    try {
      reading = await l.source.pairs!(ask);
      if (asked !== this.#asked) return reading.close();
      this.#reading = reading;
      for (let done = false; !done; ) {
        const read = await reading.on();
        if (this.#reading !== reading) return;
        done = read.done;
        this.#read = read;
        if (done) await this.#part();
        else this.#draw();
        if (this.#walk) this.#host.stepsChanged(false);
      }
      if (asked === this.#asked) this.el.removeAttribute("aria-busy");
    } catch (e) {
      if (asked === this.#asked && !isAbort(e)) this.#host.fail(e);
    }
  }

  #stop(): void {
    this.#reading?.close();
    this.#reading = this.#read = this.#past = null;
  }

  /** Walks no list any more. */
  #leave(): void {
    if (!this.#walk) return;
    this.#walk = null;
    this.#host.stepsChanged(false);
  }

  /** Counts what the limit parts, where there is one and the pairs are read, and draws. */
  async #part(): Promise<void> {
    const [l, read, reading, limit] = [this.#host.loaded(), this.#read, this.#reading, this.#limit];
    const past = l && read?.done && reading && limit ? await reading.past(...pairLimit(limit.time, read.unit, l.info.timebase)) : null;
    if (reading !== this.#reading || limit !== this.#limit) return;
    this.#past = past;
    this.#draw();
  }

  /** The limit as typed: a number alone in the unit the shortest pair is shown in. */
  async #takeLimit(): Promise<void> {
    const text = this.#box.value.trim();
    if (text === (this.#limit?.text ?? "")) return this.#box.removeAttribute("aria-invalid");
    const [l, read] = [this.#host.loaded(), this.#read];
    const shown = l && read && read.count > 0 ? formatPair(read.shortest[2], read.unit, l.info.timebase) : "";
    const time = text === "" ? null : typedTime(text, shown);
    if (text !== "" && !time) {
      this.#box.setAttribute("aria-invalid", "true");
      this.#host.say('Write a time as "10 us"');
      return;
    }
    const unit = /\d$/.test(text) ? ` ${shown.replace(/^[^a-zµ]*/i, "")}` : "";
    this.#limit = time && { time, text: text + unit };
    this.#box.value = this.#limit?.text ?? "";
    this.#box.removeAttribute("aria-invalid");
    if (this.#walk?.of === "under" || this.#walk?.of === "over") this.#leave();
    await this.#part();
  }

  /** The pairs, or edges in none, that `of` can be stepped through: each its edges' ticks. */
  #list(of: Walk): readonly (readonly [number, number | null])[] {
    const [read, l] = [this.#read, this.#host.loaded()];
    if (!read || !l) return [];
    const pairs = (ticks: Float64Array, wanted: (t: number) => boolean = () => true) => {
      const out: [number, number][] = [];
      for (let i = 0; i < ticks.length && wanted(ticks[i + 2]); i += 3) out.push([ticks[i], ticks[i + 1]]);
      return out;
    };
    const [floor, ceil] = this.#limit ? pairLimit(this.#limit.time, read.unit, l.info.timebase) : [0, 0];
    const edges = (ticks: Float64Array) => Array.from(ticks, (t) => [t, null] as const);
    switch (of) {
      case "shortest":
        return pairs(read.shortest);
      case "longest":
        return pairs(read.longest);
      case "under":
        return pairs(read.shortest, (t) => t < ceil);
      case "over":
        return pairs(read.longest, (t) => t > floor);
      case "first":
        return edges(read.alone[0].first);
      case "second":
        return edges(read.alone[1].first);
      case "unsure":
        return edges(read.unsure.first);
    }
  }

  #count(of: Walk): number {
    const [read, past] = [this.#read, this.#past];
    if (!read) return 0;
    const counts = { shortest: read.count, longest: read.count, under: past?.under ?? 0, over: past?.over ?? 0, first: read.alone[0].count, second: read.alone[1].count, unsure: read.unsure.count };
    return counts[of];
  }

  /** What the stepper calls a list. */
  #words(of: Walk): string {
    const edges = (i: 0 | 1) => `${this.#ends![i].kind}s of ${this.#host.name(this.#ends![i].channel)} left out`;
    switch (of) {
      case "shortest":
      case "longest":
        return `${of} pairs`;
      case "under":
      case "over":
        return `${of} ${this.#limit?.text ?? ""}`;
      case "first":
        return edges(0);
      case "second":
        return edges(1);
      case "unsure":
        return "edges cut off";
    }
  }

  /** Takes the cursors to the pair at `at` in `of`'s list. */
  #take(of: Walk, at: number): void {
    const pair = this.#list(of)[at];
    if (!pair || !this.#ends) return;
    this.#walk = { of, from: pair[0], to: pair[1] };
    this.#draw();
    this.#host.goToPair(this.#ends, pair[0], pair[1]);
    // The stepper may take a row of the toolbar as it appears: the figure pressed stays in place.
    const top = this.el.getBoundingClientRect().top;
    this.#host.stepsChanged(true);
    const grew = this.el.getBoundingClientRect().top - top;
    if (grew !== 0) scroller(this.el)?.scrollBy(0, grew);
  }

  #draw(): void {
    const [read, l, ends] = [this.#read, this.#host.loaded(), this.#ends];
    if (!l || !ends) return;
    const where = "in the whole capture";
    this.#where.textContent = !read || read.done ? where : `${where}, ${Math.floor(read.part * 100)} % read`;
    const time = (ticks: number | null | undefined) => (ticks === null || ticks === undefined ? "\u2013" : formatPair(ticks, read!.unit, l.info.timebase));
    this.#figures.count.set(read ? formatCount(read.count) : "…");
    this.#figures.median.set(read ? time(read.median) : "…");
    const go = (of: Walk, text: string, widest?: string) => {
      const { button, place } = this.#go[of];
      place.set(text, widest);
      button.disabled = this.#list(of).length === 0;
      if (button.disabled) button.removeAttribute("aria-pressed");
      else button.setAttribute("aria-pressed", String(this.#walk?.of === of));
    };
    go("shortest", read ? time(read.shortest[2]) : "…");
    go("longest", read ? time(read.longest[2]) : "…");
    const sides = this.#limit !== null;
    this.#sides.forEach((s) => (s.hidden = !sides));
    if (sides) {
      for (const side of ["under", "over"] as const) {
        go(side, this.#past ? `${formatCount(this.#past[side])} ${side}` : `… ${side}`, `${formatCount(read?.count ?? 0)} ${side}`);
      }
    }
    // On one channel no edge is left out: each is followed by one of the other kind.
    const one = ends[0].channel === ends[1].channel;
    const names = ends.map((e) => this.#host.name(e.channel));
    this.#go.first.button.parentElement!.parentElement!.hidden = this.#go.second.button.parentElement!.parentElement!.hidden = one;
    if (!one) {
      go("first", `${read ? counted(read.alone[0].count, ends[0].kind) : `… ${ends[0].kind}s`} of ${names[0]}`);
      go("second", `${read ? counted(read.alone[1].count, ends[1].kind) : `… ${ends[1].kind}s`} of ${names[1]}`);
      this.#why.first.textContent = `with no ${names[1]} before the next`;
      this.#why.second.textContent = `with no ${names[0]} since the last`;
    }
    const unsure = read?.unsure.count ?? 0;
    this.#unsure.hidden = unsure === 0;
    if (unsure > 0) go("unsure", `${formatCount(unsure)} edge${unsure === 1 ? "" : "s"}`);
    this.#none.hidden = one && unsure === 0;
    const w = read?.wider;
    this.#wider.hidden = !w;
    if (w) {
      const under = this.#past?.wider;
      this.#wider.textContent = `With each edge of ${names[w.end]}: count ${formatCount(w.count)}, min ${time(w.shortest[2])}${under === null || under === undefined ? "" : `, ${formatCount(under)} under`}`;
    }
  }
}
