// An item's cells on its card: what it holds, in time's order, each as wide as its time but never
// narrower than what it says. Cells that overlay others stand on a line under them, at the same
// places. What doesn't fit scrolls sideways. A cell pressed shows its bits in a row under them all,
// which a shape joins to it.

import type { CellAnswer, ItemAt, Selected } from "../decode/protocol.ts";
import type { Palette } from "../palette.ts";
import { el } from "./dom.ts";
import { fade } from "./fades.ts";
import { byFinger, FINGER_PX } from "./finger.ts";
import { icon } from "./icons.ts";
import { tr, trN } from "../tr.ts";

/** A cell, in the look of an error where `fault`: its name says why, as it is none. */
export interface CellShown extends CellAnswer {
  readonly fault?: boolean;
  /** What it says with a channel's whole name, where it has a shorter one. */
  readonly whole?: string;
}

/** What has cells: an item, or a pair of edges. */
export type Celled = Pick<Selected, "citation" | "moreCells" | "after" | "start" | "frameEnd"> & { readonly cells: readonly CellShown[] };

/** Room in a cell beside what it says, and what the mark of an error takes, CSS pixels. */
const PAD = 22;
const MARK = 21;
/** The least a cell takes, however short it is. */
const LEAST = 23;
/** How high the shape from a cell to its bits is, under the cells. */
const JOINT = 14;
const VALUE_PX = 13.5;
const NAME_PX = 11;

/** A cell to be laid out: its line, its stretch, and the width each of its texts takes, fullest
 * first. */
export interface CellNeed {
  readonly line: number;
  readonly start: number;
  readonly end: number;
  readonly needs: readonly number[];
}

/** Where a cell stands from the line's left edge, and which of its texts it says. */
export interface CellPlace {
  readonly x: number;
  readonly width: number;
  readonly text: number;
}

/** `room` shared among stretches by their times `times`, none getting less than its `least`: where
 * those alone take more, each has its least. Stretches that all last no time share alike. */
export function shared(times: readonly number[], least: readonly number[], room: number): number[] {
  const free = new Set(times.keys());
  const out = [...least];
  const weights = times.some((t) => t > 0) ? times : times.map(() => 1);
  let left = room;
  for (;;) {
    const total = [...free].reduce((n, i) => n + weights[i], 0);
    // One that its time gives too little is held at its least, and the rest share what is left.
    const short = [...free].filter((i) => (total > 0 ? (left * weights[i]) / total : 0) < least[i]);
    if (short.length === 0) {
      for (const i of free) out[i] = total > 0 ? (left * weights[i]) / total : least[i];
      return out;
    }
    for (const i of short) {
      free.delete(i);
      left -= least[i];
    }
    if (free.size === 0 || left <= 0) return out;
  }
}

/** Lays out the cells of an item that lasts [start, end) in `room`. The first line shares it by
 * time, its pauses too; cells of the other lines stand where the first line has their time. Every
 * cell says the first of its texts that fits. */
export function layCells(cells: readonly CellNeed[], [start, end]: readonly [number, number], room: number): CellPlace[] {
  const out = cells.map((): CellPlace => ({ x: 0, width: 0, text: 0 }));
  const first = [...cells.keys()].filter((i) => cells[i].line === 0).sort((a, b) => cells[a].start - cells[b].start || a - b);
  const levels = Math.max(1, ...first.map((i) => cells[i].needs.length));
  const need = (i: number, level: number) => cells[i].needs[Math.min(level, cells[i].needs.length - 1)] ?? 0;
  let level = 0;
  while (level < levels - 1 && first.reduce((n, i) => n + need(i, level), 0) > room) level++;
  // The first line's stretches in time's order: its cells, and the pauses between them.
  const stretches: { readonly from: number; readonly to: number; readonly cell: number | null }[] = [];
  let at = start;
  for (const i of first) {
    if (cells[i].start > at) stretches.push({ from: at, to: cells[i].start, cell: null });
    stretches.push({ from: cells[i].start, to: Math.max(cells[i].start, cells[i].end), cell: i });
    at = Math.max(at, cells[i].end);
  }
  if (end > at) stretches.push({ from: at, to: end, cell: null });
  const widths = shared(stretches.map((s) => s.to - s.from), stretches.map((s) => (s.cell === null ? 0 : need(s.cell, level))), room);
  const says = (i: number, width: number) => {
    const fits = cells[i].needs.findIndex((n) => n <= width + 0.5);
    return fits < 0 ? cells[i].needs.length - 1 : fits;
  };
  const edges: [tick: number, x: number][] = [];
  let x = 0;
  stretches.forEach((s, k) => {
    if (s.cell !== null) out[s.cell] = { x, width: widths[k], text: says(s.cell, widths[k]) };
    edges.push([s.from, x], [s.to, x + widths[k]]);
    x += widths[k];
  });
  const placed = (tick: number) => {
    const k = edges.findIndex(([t]) => t >= tick);
    if (k < 0) return x;
    const [[t0, x0], [t1, x1]] = [edges[Math.max(0, k - 1)], edges[k]];
    return t1 > t0 ? x0 + ((tick - t0) / (t1 - t0)) * (x1 - x0) : x1;
  };
  const lines = new Set(cells.map((c) => c.line).filter((l) => l > 0));
  for (const line of lines) {
    let before = 0;
    for (const i of [...cells.keys()].filter((i) => cells[i].line === line).sort((a, b) => cells[a].start - cells[b].start || a - b)) {
      const from = Math.max(before, placed(cells[i].start));
      const its = Math.max(0, placed(cells[i].end) - from);
      const text = says(i, its);
      // Too narrow for its shortest words, it takes their room to its right, or, at the end, left.
      const width = Math.max(its, need(i, cells[i].needs.length - 1));
      out[i] = { x: Math.max(before, Math.min(from, Math.max(room, x) - width)), width, text };
      before = out[i].x + width;
    }
  }
  return out;
}

export const CELLS_CSS = `
.card .cells { position: relative; flex: none; background: var(--raised, Canvas); border: 1px solid var(--rule, GrayText); border-radius: 4px; }
.card.beamed .cells { border-radius: 0 0 4px 4px; border-top-color: transparent; }
.card .cells .across { overflow-x: auto; overflow-y: hidden; scrollbar-width: thin; }
.card .cells .line { display: flex; position: relative; min-width: 100%; }
.card .cells .line + .line { border-top: 1px solid var(--hair, GrayText); }
.card .cells .cell { position: relative; flex: none; display: flex; align-items: center; gap: 7px; box-sizing: border-box; height: auto; min-height: 46px; margin: 0; padding: 4px 10px; border: 0;
  border-radius: 0; background: var(--raised, Canvas); font: inherit; text-align: left; white-space: nowrap; cursor: pointer; }
.card .cells .cell:not(:first-child) { box-shadow: inset 1px 0 var(--hair, GrayText); }
.card .cells .cell > span { display: grid; min-width: 0; line-height: 17px; }
.card .cells .cell b { font-family: var(--font-figures, monospace); font-size: ${VALUE_PX}px; font-weight: 400; overflow: hidden; text-overflow: ellipsis; }
.card .cells .cell small { font-size: ${NAME_PX}px; line-height: 14px; color: var(--ink-2, GrayText); overflow: hidden; text-overflow: ellipsis; }
.card .cells .cell::before { content: ""; position: absolute; left: 0; right: 0; top: 0; height: var(--driven, 0px); background: var(--driver, none); }
.card .cells .cell:is(:hover, [aria-expanded=true]) { background: linear-gradient(var(--wash, transparent) 0 0) var(--raised, Canvas); }
.card .cells .cell:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -3px; z-index: 2; }
.card .cells .cell.wrong, .card .cells .cell.wrong small { color: var(--fault-ink, CanvasText); }
.card .cells .cell.wrong { background: color-mix(in srgb, var(--fault-fill, red) 12%, var(--raised, Canvas)); }
.card .cells .cell.plain { min-height: 34px; padding: 4px 0; justify-content: center; }
.card .cells .cell.rest { cursor: pointer; text-decoration: underline; text-underline-offset: .2em; color: var(--ink-2, GrayText); }
.card .cells .joint { position: relative; display: block; width: 100%; overflow: visible; pointer-events: none; }
.card .cells .joint path { fill: var(--wash, transparent); stroke: var(--ink-2, GrayText); }
.card .cells .elements { display: flex; overflow-x: auto; scrollbar-width: thin; border-radius: 0 0 3px 3px; background: linear-gradient(var(--wash, transparent) 0 0) var(--raised, Canvas); }
.card .cells .elements > span { flex: 1 0 auto; min-width: 30px; padding: 4px 5px; text-align: center; line-height: 16px; font-family: var(--font-figures, monospace); font-size: 12.5px; }
.card .cells .elements > span + span { border-left: 1px solid var(--hair, GrayText); }
.card .cells .elements small { display: block; font-family: var(--font-text, sans-serif); font-size: 10.5px; line-height: 13px; color: var(--ink-2, GrayText); }
.narrow .card .cells .cell { min-height: 50px; }
`;

const SVG = "http://www.w3.org/2000/svg";

export interface CellsHost {
  palette(): Palette | null;
  measure(text: string, font: string): number;
  /** The look of role `name`, whose paint the item's wire has: its colour, and its line's weight. */
  driver(name: string): { readonly colour: string; readonly weight: number; readonly dash: readonly number[] | null } | null;
  /** Selects a part. */
  go(at: ItemAt): void;
  /** Brings a stretch of the axis into view. */
  bring(start: number, end: number): void;
  /** Opens the list at the parts that have no cell here, where there are lists. */
  readonly rest: ((at: ItemAt | null) => void) | null;
  /** The pointer or the focus is on cell `i`, or on none. */
  lit(i: number | null): void;
}

/** A cell as it stands from the box's left edge, for the lines that join it to the plot. */
export interface CellEdge {
  readonly x0: number;
  readonly x1: number;
  readonly start: number;
  readonly end: number;
}

/** Whether an item says no more in its cells than in its heading: one that has neither parts nor
 * fields read from a stretch of their own stands as a cell of itself. */
export const saysItself = (s: Selected): boolean =>
  s.cells.length === 1 && s.moreCells === 0 && s.cells[0].part === null && s.cells[0].name === s.kind && s.cells[0].elements.length === 0;

export class Cells {
  readonly el = el("div", "cells");
  readonly #host: CellsHost;
  readonly #scroll = el("div", "across fades");
  #of: Celled | null = null;
  #drawn = "";
  #room = 0;
  #places: readonly CellPlace[] = [];
  #buttons: HTMLButtonElement[] = [];
  /** The cell whose elements are shown, by its place, what shows them, and the shape between, drawn
   * on from the cell's foot past what stands under it. */
  #opened: number | null = null;
  #elements: HTMLElement | null = null;
  readonly #joint = document.createElementNS(SVG, "svg");
  readonly #shape = document.createElementNS(SVG, "path");
  #past = 0;
  /** How far they are scrolled, as the last scroll said: asked of the box itself, it lays out the
   * page. */
  #scrolled = 0;
  /** How far they can be. */
  #over = 0;

  constructor(host: CellsHost) {
    this.#host = host;
    this.el.append(this.#scroll);
    this.el.setAttribute("role", "group");
    this.el.setAttribute("aria-label", tr("What it holds"));
    this.#scroll.addEventListener("keydown", (e) => this.#keys(e));
    this.#joint.setAttribute("class", "joint");
    this.#joint.setAttribute("aria-hidden", "true");
    this.#joint.append(this.#shape);
    this.#scroll.addEventListener("scroll", () => {
      this.#scrolled = this.#scroll.scrollLeft;
      this.#moved();
    }, { passive: true });
    this.#scroll.addEventListener("pointerleave", () => host.lit(null));
    this.#scroll.addEventListener("focusout", () => host.lit(null));
  }

  /** Shows the cells of `s`. The cell with the focus keeps it, by its place, from item to item. */
  show(s: Celled): void {
    const says = JSON.stringify([s.citation, s.cells, s.moreCells]);
    this.#of = s;
    if (says === this.#drawn) return;
    this.#drawn = says;
    this.#open(null);
    this.#scrolled = 0;
    this.#lay();
  }

  /** The room it has; whether that changed what it shows. */
  fit(room: number): void {
    if (room === this.#room) return;
    this.#room = room;
    this.#lay();
  }

  /** The colours or the fonts changed. */
  recoloured(): void {
    this.#lay();
  }

  /** The cells of the first line that can be seen, from the box's left edge, by their places. */
  edges(): ReadonlyMap<number, CellEdge> {
    const out = new Map<number, CellEdge>();
    this.#of?.cells.forEach((c, i) => {
      if (c.line !== 0 || !this.#places[i]) return;
      const [x0, x1] = this.#seen(i);
      if (x1 > x0) out.set(i, { x0, x1, start: c.start, end: c.end });
    });
    return out;
  }

  /** From the first cell's start to where the last ends: an item may last longer than what was read
   * of it. */
  get span(): readonly [number, number] | null {
    const cells = this.#of?.cells ?? [];
    return cells.length > 0 ? [Math.min(...cells.map((c) => c.start)), Math.max(...cells.map((c) => c.end))] : null;
  }

  /** The edges of cell `i` from the box's left, held to the box. */
  #seen(i: number): readonly [number, number] {
    const { x, width } = this.#places[i];
    const within = (at: number) => Math.max(0, Math.min(this.#room, at - this.#scrolled));
    return [within(x), within(x + width)];
  }

  /** The cells were scrolled or laid out: their edges fade where there is more, and the shape goes
   * with its cell. */
  #moved(): void {
    fade(this.#scroll, this.#scrolled, this.#over);
    if (this.#opened === null || !this.#places[this.#opened]) return;
    const [x0, x1] = this.#seen(this.#opened);
    const [down, w] = [this.#past, this.#room];
    const [a, b, d] = [down + JOINT * 0.7, down + JOINT * 0.3, down + JOINT];
    this.#shape.setAttribute("d", `M${x0} 0V${down}C${x0} ${a} 0 ${b} 0 ${d}H${w}C${w} ${b} ${x1} ${a} ${x1} ${down}V0`);
  }

  onScroll(f: () => void): void {
    this.#scroll.addEventListener("scroll", f, { passive: true });
  }

  /** Whether every cell of a line says one short thing and is called alike, as a word's characters
   * or bits are: their names say nothing then. */
  #alike(cells: readonly CellAnswer[]): ReadonlySet<number> {
    const lines = new Map<number, CellAnswer[]>();
    for (const c of cells) lines.set(c.line, [...(lines.get(c.line) ?? []), c]);
    const alike = (of: CellAnswer[]) => of.length > 3 && of.every((c) => c.name === of[0].name && !c.error);
    return new Set([...lines].filter(([, of]) => alike(of)).map(([line]) => line));
  }

  #lay(): void {
    const s = this.#of;
    const p = this.#host.palette();
    if (!s || !p || this.#room <= 0) return;
    const fonts = [`400 ${VALUE_PX}px ${p.fontFigures}`, `400 ${NAME_PX}px ${p.fontText}`];
    const wide = (text: string, font: number) => Math.ceil(this.#host.measure(text, fonts[font]));
    const alike = this.#alike(s.cells);
    const least = byFinger() ? FINGER_PX : LEAST;
    const rest = s.moreCells > 0 ? trN(s.moreCells, "and {n} more", { n: s.moreCells.toLocaleString("en-US") }) : null;
    const restWide = rest === null ? 0 : wide(rest, 1) + PAD + 10;
    const needs = s.cells.map((c): CellNeed => {
      const name = alike.has(c.line) || c.error ? 0 : wide(c.name, 1);
      const pad = (alike.has(c.line) ? 8 : PAD) + (c.error ? MARK : 0);
      const texts = c.texts.length > 0 ? c.texts : [""];
      return { line: c.line, start: c.start, end: c.end, needs: texts.map((t) => Math.max(least, Math.max(wide(t, 0), name) + pad)) };
    });
    const room = this.#room - restWide;
    this.#places = layCells(needs, this.span ?? [s.start, s.frameEnd], room);
    const right = Math.max(0, ...this.#places.map((q) => q.x + q.width));
    this.#over = Math.max(0, right - room);
    const focused = this.#buttons.indexOf((this.el.getRootNode() as ShadowRoot).activeElement as HTMLButtonElement);
    this.#buttons = s.cells.map((c, i) => this.#cell(c, i, alike.has(c.line)));
    const lines = Array.from({ length: Math.max(0, ...s.cells.map((c) => c.line)) + 1 }, () => el("div", "line"));
    const ends = lines.map(() => 0);
    [...s.cells.keys()].sort((a, b) => this.#places[a].x - this.#places[b].x || a - b).forEach((i) => {
      const { line } = s.cells[i];
      const { x, width } = this.#places[i];
      const b = this.#buttons[i];
      // A pause before it.
      if (x - ends[line] > 0.5) b.style.marginLeft = `${x - ends[line]}px`;
      b.style.width = `${width}px`;
      ends[line] = x + width;
      lines[line].append(b);
    });
    if (rest !== null) {
      const b = el("button", "cell rest", rest);
      b.type = "button";
      b.style.width = `${restWide}px`;
      b.dataset.key = "rest";
      if (this.#host.rest) b.addEventListener("click", () => this.#host.rest?.(s.after));
      else b.disabled = true;
      lines[0].append(b);
      this.#buttons.push(b);
    }
    this.#buttons.forEach((b, i) => (b.tabIndex = i === Math.max(0, focused) ? 0 : -1));
    this.#scroll.replaceChildren(...lines);
    if (this.#scrolled > 0) this.#scroll.scrollLeft = this.#scrolled = Math.min(this.#scrolled, this.#over);
    this.#join();
    if (focused >= 0) (this.#buttons[Math.min(focused, this.#buttons.length - 1)] ?? null)?.focus({ preventScroll: true });
  }

  #cell(c: CellShown, i: number, plain: boolean): HTMLButtonElement {
    const b = el("button", "cell");
    b.type = "button";
    b.dataset.key = `cell ${i}`;
    const text = c.texts[this.#places[i].text] ?? "";
    const whole = c.whole ?? c.texts[0] ?? "";
    const words = el("span", null);
    if (text !== "") words.append(el("b", null, text));
    // What went wrong is said by its words, not by the name of its kind too.
    if (!plain && !(c.error && text !== "")) words.append(el("small", null, c.name));
    if (c.error) b.append(icon("errors"));
    b.append(words);
    b.classList.toggle("wrong", c.error || c.fault === true);
    b.classList.toggle("plain", plain);
    b.setAttribute("aria-label", [c.name, whole, c.error ? tr("an error") : ""].filter((x) => x !== "").join(", "));
    if (whole !== text || c.driver) b.title = [whole, c.driver ? tr("driven by {driver}", { driver: c.driver }) : ""].filter((x) => x !== "").join("\n");
    const look = c.driver ? this.#host.driver(c.driver) : null;
    if (look) {
      b.style.setProperty("--driven", `${look.weight + 1}px`);
      b.style.setProperty("--driver", dashed(look));
    }
    if (c.elements.length > 0) b.setAttribute("aria-expanded", String(i === this.#opened));
    b.addEventListener("pointerenter", () => this.#host.lit(i));
    b.addEventListener("focus", () => this.#host.lit(i));
    b.addEventListener("click", () => {
      if (c.part) this.#host.go(c.part);
      else {
        if (c.elements.length > 0) this.#open(this.#opened === i ? null : i);
        this.#host.bring(c.start, c.end);
      }
    });
    return b;
  }

  /** Shows the elements of cell `i`'s sequence under the cells, or none. */
  #open(i: number | null): void {
    if (this.#opened !== null) this.#buttons[this.#opened]?.setAttribute("aria-expanded", "false");
    this.#elements?.remove();
    this.#joint.remove();
    this.#elements = null;
    this.#opened = i;
    const c = i === null ? undefined : this.#of?.cells[i];
    if (i === null || !c) return;
    this.#buttons[i].setAttribute("aria-expanded", "true");
    const line = el("div", "elements fades");
    line.setAttribute("role", "group");
    line.setAttribute("aria-label", tr("{name}, one by one", { name: c.name }));
    line.tabIndex = 0;
    line.append(...c.elements.map(([name, value, at]) => {
      const e = el("span", null, value);
      e.append(el("small", null, name));
      e.title = at;
      return e;
    }));
    if (c.moreElements > 0) line.append(el("span", null, trN(c.moreElements, "and {n} more", { n: c.moreElements.toLocaleString("en-US") })));
    line.addEventListener("scroll", () => fade(line), { passive: true });
    this.#elements = line;
    this.el.append(this.#joint, line);
    this.#join();
  }

  /** Has the shape begin at the foot of the cell whose elements are shown: over the lines under its
   * own, and over the box's scrollbar. */
  #join(): void {
    const line = this.#opened === null ? null : this.#buttons[this.#opened]?.parentElement;
    if (line) {
      this.#past = Math.max(0, this.#scroll.offsetTop + this.#scroll.offsetHeight - line.offsetTop - line.offsetHeight);
      this.#joint.style.height = `${this.#past + JOINT}px`;
      this.#joint.style.marginTop = `${-this.#past}px`;
    }
    if (this.#elements) fade(this.#elements);
    this.#moved();
  }

  /** The arrows go from cell to cell, Home and End to the first and the last. */
  #keys(e: KeyboardEvent): void {
    const at = this.#buttons.indexOf(e.target as HTMLButtonElement);
    const to = e.key === "ArrowRight" ? at + 1 : e.key === "ArrowLeft" ? at - 1 : e.key === "Home" ? 0 : e.key === "End" ? this.#buttons.length - 1 : null;
    if (at < 0 || to === null || e.ctrlKey || e.altKey || e.metaKey) return;
    e.preventDefault();
    const b = this.#buttons[Math.max(0, Math.min(this.#buttons.length - 1, to))];
    for (const x of this.#buttons) x.tabIndex = x === b ? 0 : -1;
    b.focus();
  }
}

/** A line in a role's look, as a background: its dash is in line widths. */
function dashed({ colour, weight, dash }: { readonly colour: string; readonly weight: number; readonly dash: readonly number[] | null }): string {
  if (!dash || dash.length === 0) return colour;
  const stops: string[] = [];
  let at = 0;
  dash.forEach((d, i) => {
    const to = at + d * weight;
    stops.push(`${i % 2 ? "transparent" : colour} ${at}px ${to}px`);
    at = to;
  });
  return `repeating-linear-gradient(90deg, ${stops.join(", ")})`;
}
