// What stands in place of a list too long to hold: how many of each kind there are against how many
// a list holds, and where in the recording they lie, with a stretch of it to drag that a list does
// hold.

import type { AnalysisInfo, Tally } from "../decode/protocol.ts";
import { fitting } from "../search.ts";
import { DRAG_PX } from "./base.ts";
import { el } from "./dom.ts";

export const MANY_CSS = `
.many { display: grid; gap: 8px; padding: 2px 14px 10px; font-size: 13px; }
.many .bars { position: relative; display: grid; grid-template-columns: max-content minmax(0, 1fr) max-content; gap: 3px 10px; align-items: center; padding-top: 16px; }
.many .bars .name { color: var(--ink-2, GrayText); }
.many .bar { display: block; height: 10px; border-radius: 2px; background: var(--ink, CanvasText); min-width: 1px; }
.many .bar.over { background: repeating-linear-gradient(-45deg, var(--rule, GrayText) 0 2px, transparent 2px 5px); }
.many .bars .figures { text-align: end; }
.many .atmost { grid-column: 2; position: relative; align-self: stretch; pointer-events: none; margin-top: -16px; }
.many .atmost::before { content: ""; position: absolute; left: var(--at); top: 14px; bottom: 0; border-left: 1.5px dashed var(--ink, CanvasText); }
.many .atmost span { position: absolute; left: var(--at); top: 0; line-height: 14px; font-size: 12px; white-space: nowrap; }
.many .atmost.far span { transform: translateX(-100%); }
.many .where { position: relative; height: 52px; border-bottom: 1px solid var(--rule, GrayText); touch-action: none; cursor: pointer; }
.many .where svg { position: absolute; inset: 0; width: 100%; height: 100%; fill: var(--ink-2, GrayText); }
.many .pick { position: absolute; top: 0; bottom: 0; box-sizing: border-box; min-width: 4px; border: 2px solid var(--ink, CanvasText); border-radius: 3px;
  background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); cursor: grab; touch-action: none; }
.many .pick:active { cursor: grabbing; }
.many .pick:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 2px; }
.many .pick i { position: absolute; top: 0; bottom: 0; width: 14px; cursor: ew-resize; }
.many .pick i:first-child { left: -8px; }
.many .pick i:last-child { right: -8px; }
.many .take { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
/* An article's shelf is too low for one over the other. */
.in-article:not(.narrow) .many { grid-template-columns: repeat(2, minmax(0, 1fr)); column-gap: 24px; }
.in-article:not(.narrow) .many .bars { grid-row: 1 / 3; align-self: start; }
`;

/** What it asks of the view. */
export interface ManyHost {
  window(): readonly [number, number];
  length(): number;
  time(tick: number): string;
}

const count = (n: number) => n.toLocaleString("en-US");

export class Many {
  readonly el = el("div", "many");
  #tally: Tally;
  readonly #most: number;
  readonly #host: ManyHost;
  #bars: HTMLElement;
  readonly #where: HTMLElement;
  /** Whether the reader has moved the stretch, which then stays. */
  #moved = false;
  readonly #pick = el("div", "pick");
  readonly #take: HTMLButtonElement;
  readonly #holds = el("span", "quiet");
  #from = 0;
  #to = 1;

  /** `most`: how many a list holds. */
  constructor(tally: Tally, most: number, info: AnalysisInfo, host: ManyHost, take: (part: readonly [number, number]) => void) {
    this.#tally = tally;
    this.#host = host;
    this.#most = most;
    this.#take = el("button", "plain");
    this.#take.type = "button";
    this.#take.addEventListener("click", () => take(this.#part));
    const row = el("div", "take");
    row.append(this.#take, this.#holds);
    this.#bars = this.#barsOf(info);
    this.#where = this.#whereOf();
    this.el.append(this.#bars, this.#where, row);
    this.tallied(tally, info);
  }

  /** The decode went on, and `tally` counts what it has now. */
  tallied(tally: Tally, info: AnalysisInfo): void {
    this.#tally = tally;
    const { columns } = tally;
    const n = columns.length;
    const bars = this.#barsOf(info);
    this.#bars.replaceWith(bars);
    this.#bars = bars;
    const top = Math.max(1, ...columns);
    const path = columns.map((c, i) => (c > 0 ? `M${i} 100V${100 - Math.max(3, (c / top) * 100)}H${i + 1}V100Z` : "")).join("");
    this.#where.querySelector("svg")!.outerHTML = `<svg viewBox="0 0 ${n} 100" preserveAspectRatio="none" aria-hidden="true"><path d="${path}"/></svg>`;
    this.#pick.setAttribute("aria-valuemax", String(n - 1));
    if (this.#moved) return this.#set(this.#from, this.#to);
    const [a, b] = this.#host.window();
    this.#set(...fitting(columns, Math.max(0, Math.min(n - 1, Math.floor(((a + b) / 2 / this.#host.length()) * n))), this.#most));
  }

  get #part(): [number, number] {
    const at = (c: number) => Math.round((c / this.#tally.columns.length) * this.#host.length());
    return [at(this.#from), at(this.#to)];
  }

  #barsOf(info: AnalysisInfo): HTMLElement {
    const bars = el("div", "bars");
    const rows = this.#tally.rows.filter((r) => r.count > 0).map((r) => [r.kinds.map((k) => info.kinds[k]).join(", "), r.count] as const);
    const all: (readonly [string, number])[] = [["everything it decodes", this.#tally.items], ...[...rows].sort((a, b) => b[1] - a[1])];
    const widest = Math.max(this.#most, ...all.map(([, n]) => n));
    // Their places are given, as what a list holds stands across them all.
    all.forEach(([name, n], i) => {
      const room = el("span", null);
      const bar = el("span", n > this.#most ? "bar over" : "bar");
      bar.style.width = `${(n / widest) * 100}%`;
      room.append(bar);
      [el("span", "name", name), room, el("span", "figures", count(n))].forEach((cell, k) => {
        cell.style.gridArea = `${i + 1} / ${k + 1}`;
        bars.append(cell);
      });
    });
    const most = el("div", "atmost");
    most.style.gridRow = `1 / ${all.length + 1}`;
    most.style.setProperty("--at", `${(this.#most / widest) * 100}%`);
    most.classList.toggle("far", this.#most / widest > 0.6);
    most.append(el("span", null, `a list holds ${count(this.#most)}`));
    bars.append(most);
    return bars;
  }

  /** Where they lie in the recording, and the stretch of it to list. */
  #whereOf(): HTMLElement {
    const where = el("div", "where");
    where.innerHTML = "<svg></svg>";
    const pick = this.#pick;
    pick.tabIndex = 0;
    pick.setAttribute("role", "slider");
    pick.setAttribute("aria-label", "Stretch of the recording to list");
    pick.setAttribute("aria-valuemin", "0");
    pick.append(el("i", null), el("i", null));
    where.append(pick);
    let held: { readonly x: number; readonly from: number; readonly to: number; readonly end: -1 | 0 | 1; moved: boolean } | null = null;
    const column = (x: number) => Math.max(0, Math.min(this.#tally.columns.length - 1, Math.floor(((x - where.getBoundingClientRect().left) / where.clientWidth) * this.#tally.columns.length)));
    where.addEventListener("pointerdown", (e) => {
      if (e.button !== 0) return;
      const [first, last] = pick.querySelectorAll("i");
      this.#moved = true;
      if (e.target === where || e.target instanceof SVGElement) this.#set(...fitting(this.#tally.columns, column(e.clientX), this.#most));
      held = { x: e.clientX, from: this.#from, to: this.#to, end: e.target === first ? -1 : e.target === last ? 1 : 0, moved: false };
      where.setPointerCapture(e.pointerId);
    });
    where.addEventListener("pointermove", (e) => {
      if (!held || (!held.moved && Math.abs(e.clientX - held.x) < DRAG_PX)) return;
      held.moved = true;
      const by = Math.round(((e.clientX - held.x) / where.clientWidth) * this.#tally.columns.length);
      if (held.end < 0) this.#set(held.from + by, held.to, -1);
      else if (held.end > 0) this.#set(held.from, held.to + by, 1);
      else this.#move(held.from, held.to, by);
    });
    const end = () => (held = null);
    where.addEventListener("pointerup", end);
    where.addEventListener("pointercancel", end);
    pick.addEventListener("keydown", (e) => {
      const by = e.key === "ArrowLeft" ? -1 : e.key === "ArrowRight" ? 1 : 0;
      if (by === 0) return;
      this.#moved = true;
      e.preventDefault();
      e.stopPropagation();
      if (e.shiftKey) this.#set(this.#from, this.#to + by, 1);
      else this.#move(this.#from, this.#to, by);
    });
    return where;
  }

  #move(from: number, to: number, by: number): void {
    const n = this.#tally.columns.length;
    const moved = Math.max(-from, Math.min(n - to, by));
    this.#set(from + moved, to + moved, by < 0 ? -1 : 1);
  }

  /** The stretch from column `from` to `to`, shortened at the end that moved, `end`, until a list
   * holds it. */
  #set(from: number, to: number, end: -1 | 1 = 1): void {
    const { columns } = this.#tally;
    if (end < 0) from = Math.min(from, to - 1);
    else to = Math.max(to, from + 1);
    [from, to] = [Math.max(0, from), Math.min(columns.length, to)];
    const holds = () => columns.slice(from, to).reduce((a, b) => a + b, 0);
    while (to - from > 1 && holds() > this.#most) end < 0 ? from++ : to--;
    [this.#from, this.#to] = [from, to];
    this.#say();
  }

  #say(): void {
    const n = this.#tally.columns.length;
    Object.assign(this.#pick.style, { left: `${(this.#from / n) * 100}%`, width: `${((this.#to - this.#from) / n) * 100}%` });
    const [a, b] = this.#part.map((t) => this.#host.time(t));
    const holds = this.#tally.columns.slice(this.#from, this.#to).reduce((x, y) => x + y, 0);
    this.#take.textContent = `List ${a} to ${b}`;
    this.#holds.textContent = `${count(holds)} of ${count(this.#tally.items)}`;
    this.#pick.setAttribute("aria-valuenow", String(this.#from));
    this.#pick.setAttribute("aria-valuetext", `${a} to ${b}`);
  }
}
