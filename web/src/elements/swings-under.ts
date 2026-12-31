// What opens under an analog channel's row in the list A to B once its name is pressed: how long
// its rises and falls take between two levels, which are the reader's to type. They take every
// sample from A to B, so nothing is read for them until then.

import { formatCount } from "../readouts.ts";
import type { AnalogChannel, RecordingInfo, Swings } from "../source.ts";
import type { Loaded } from "./base.ts";
import { el } from "./dom.ts";
import { icon } from "./icons.ts";
import { COLUMNS, tooMany, type Cell, type Copied, type Goes } from "./measure-rows.ts";
import type { Span } from "./measured.ts";
import { counted, LEVELS, NO_LEVEL, swingCells, swingPlace, swingsCopied, turnedBack, untimed, type SwingGoes } from "./swing-rows.ts";
import { of, tr, trN, trParts } from "../tr.ts";

/** How many of the list's rows it is tall: the heads, the rises and the falls. */
export const UNDER_ROWS = 3;
/** A level's field, and the room after it. */
const FIELD = 62;
const GAP = 6;
/** The room before the words from the list's left, and after a value or a count. */
const PAD = 14;
/** The arrow before a count, and the room after it. */
const ARROW = 16;

/** The columns' widths are the list's to hold, for all that is open in it. */
export const UNDER_CSS = `
.measure .opens { display: flex; align-items: center; max-width: calc(100% + ${PAD - 1}px); margin: 0 0 0 -${PAD - 1}px; padding: 0 5px 0 ${PAD - 1}px; font: inherit; }
.measure .opens .ic { position: absolute; left: 1.5px; width: 10px; height: 10px; color: var(--ink-2, GrayText); }
.measure .opens:is(:hover, [aria-expanded=true]) .ic { color: inherit; }
.measure .opens[aria-expanded=true] { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.measure .opens span { overflow: hidden; text-overflow: ellipsis; }
.measure tr:has(+ .under) > :not(.trace) { border-bottom-color: transparent; }
/* Its line takes none of the rows' height. */
.measure .under > td { padding: 0; border: 0; box-shadow: inset 0 -1px var(--hair, GrayText); }
.measure .swings :is(th, td) { padding: 0; border: 0; }
.measure .swings th { color: var(--ink-2, GrayText); font-weight: 400; font-size: 12.5px; }
.measure .swings td:first-child { position: relative; padding-left: ${PAD}px; overflow: visible; text-align: left; }
.measure .swings .turned { overflow: hidden; color: var(--ink-2, GrayText); font-size: 12.5px; text-overflow: ellipsis; }
.measure .turned .go { font: inherit; }
.measure .swings .level { padding-left: ${GAP}px; color: var(--ink-2, GrayText); text-align: left; }
.measure .swings .swung { color: var(--ink, CanvasText); font-size: 13px; text-align: left; }
.measure .way { display: flex; align-items: center; gap: ${ARROW - 12}px; }
.measure .way span { overflow: hidden; text-overflow: ellipsis; }
.measure .words .way span { color: var(--ink-2, GrayText); font: inherit; }
.measure .way .ic { flex: none; width: 12px; height: 12px; color: var(--ink-2, GrayText); }
.measure .falls .way .ic { transform: rotate(180deg); }
.measure .swings input { box-sizing: border-box; width: ${FIELD}px; height: 22px; min-height: 0; margin: 0; padding: 0 5px; border: 1px solid var(--rule, GrayText); border-radius: 2px; background: var(--surface, Canvas); color: var(--ink, CanvasText); font-size: inherit; text-align: center; vertical-align: middle; }
.measure .swings input:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -1px; }
.measure .swings input[aria-invalid] { text-decoration: underline wavy; }
.measure .swings .why { position: absolute; z-index: 2; top: 50%; left: ${PAD + FIELD + GAP}px; translate: 0 -50%; padding: 2px 8px; border-radius: 4px; background: var(--ink, CanvasText); color: var(--page, Canvas); }
.measure .swings .why:empty { display: none; }
.narrow .measure .swings input { height: 32px; font-size: 16px; }
`;

/** What the reader asked for under a channel's row, which a table made again goes on from. */
export class Asked {
  open = false;
  readonly levels: [lower: string, higher: string] = [...LEVELS];
  /** What is being read or was, and the last that came. */
  reading: Reading | null = null;
  last: { readonly of: string; readonly atMost: number; readonly is: Swings } | null = null;

  stop(): void {
    this.reading?.stop.abort();
    this.reading = null;
  }
}

export interface UnderHost {
  loaded(): Loaded | null;
  /** Writes `cell` in `td`, one that goes somewhere as a button. */
  write(td: HTMLElement, cell: Cell): void;
  go(goes: Goes, says: string, title: string): HTMLButtonElement;
  /** What was asked for came. */
  came(): void;
  /** One of its levels was set. */
  changed(): void;
  fail(e: unknown): void;
}

interface Reading {
  readonly info: RecordingInfo;
  readonly key: string;
  readonly stop: AbortController;
  readonly is: Promise<Swings>;
}

interface Level {
  readonly field: HTMLInputElement;
  readonly value: HTMLElement;
  readonly why: HTMLElement;
  /** The field holds what the reader typed, not taken yet. */
  typed: boolean;
}

interface Row {
  readonly el: HTMLTableRowElement;
  readonly count: HTMLElement;
  readonly words: HTMLElement;
  readonly figures: readonly HTMLElement[];
  cells: readonly Cell[];
}

/** How wide its columns have to be for these widths of its texts. */
export const underWidths = (value: number, count: number, time: number): number[] =>
  [PAD + FIELD, GAP + value + PAD, ARROW + count + PAD, ...Array<number>(3).fill(time + PAD)].map(Math.ceil);

export class SwingsUnder {
  readonly row = el("tr", "under");
  readonly c: AnalogChannel;
  readonly #index: number;
  readonly #name: string;
  readonly #asked: Asked;
  readonly #host: UnderHost;
  readonly #table = el("table", "swings");
  readonly #cols = Array.from({ length: 6 }, () => el("col", null));
  readonly #turned = el("td", "turned");
  /** The lower level, then the higher; the rises, then the falls. */
  readonly #levels: readonly Level[];
  readonly #ways: readonly Row[];
  #said: Swings | undefined;

  constructor(host: UnderHost, c: AnalogChannel, index: number, name: string, asked: Asked) {
    [this.#host, this.c, this.#index, this.#name, this.#asked] = [host, c, index, name, asked];
    this.#levels = [this.#level(0), this.#level(1)];
    this.#ways = [this.#way(0), this.#way(1)];
    const heads = el("tr", null);
    this.#turned.colSpan = 3;
    heads.append(this.#turned, ...[tr("shortest"), tr("median"), tr("longest")].map((says) => Object.assign(el("th", null, says), { scope: "col" })));
    const group = el("colgroup", null);
    group.append(...this.#cols);
    const body = el("tbody", null);
    body.append(heads, ...this.#ways.map((w) => w.el));
    this.#table.append(group, body);
    this.#table.setAttribute("aria-label", tr("Rise and fall times of {name}", { name }));
    const all = Object.assign(el("td", null), { colSpan: COLUMNS + 1 });
    all.append(this.#table);
    this.row.append(all);
  }

  /** The values of its two levels, as last said. */
  get levels(): readonly number[] {
    return this.#said?.levels?.map((l) => l.value) ?? [];
  }

  /** Has its columns as wide as `underWidths` has them. */
  set widths(all: readonly number[]) {
    all.forEach((w, i) => (this.#cols[i].style.width = `${w}px`));
    this.#table.style.width = `${all.reduce((x, w) => x + w, 0)}px`;
  }

  // Reading ----------------------------------------------------------------------------------------

  /** Has the rises and falls over `span`, which `of` names, read, unless they are or have been. */
  async read(l: Loaded, { start, end }: Span, of: string, atMost: number): Promise<void> {
    const asked = this.#asked;
    const [lower, higher] = asked.levels;
    const key = [of, lower, higher, atMost].join("\n");
    if (asked.reading?.key !== key || asked.reading.info !== l.info) {
      asked.stop();
      const stop = new AbortController();
      asked.reading = { info: l.info, key, stop, is: l.source.swings!(this.#index, [lower, higher], start, end, atMost, stop.signal) };
    }
    const { reading } = asked;
    try {
      const is = await reading.is;
      if (asked.reading !== reading) return;
      asked.last = { of, atMost, is };
      this.#host.came();
    } catch (e) {
      // Asked for again, it is read again.
      if (asked.reading === reading) asked.reading = null;
      throw e;
    }
  }

  // What it says -----------------------------------------------------------------------------------

  /** Says what was read for the cursors `of`, or for others while that still `stands`. */
  say(of: string, stands: boolean): void {
    const l = this.#host.loaded();
    const { last } = this.#asked;
    if (!l) return;
    const s = (this.#said = last && (last.of === of || stands) ? last.is : undefined);
    this.#levels.forEach(({ field, value, typed }, k) => {
      const level = this.#asked.levels[k];
      if (!typed && field.value !== level) field.value = level;
      const says = level.endsWith("%") ? (s?.levels?.[k].says ?? "") : "";
      if (value.textContent !== says) value.textContent = says;
    });
    this.#sayTurned(s);
    const why = !s || s.ways ? null : s.why === null ? tooMany(s.samples, last!.atMost) : { says: s.why };
    this.#ways.forEach((row, k) => {
      const count = s?.ways ? counted(s.ways[k].count, k === 1) : why === null ? "\u2026" : "";
      row.el.classList.toggle("words", why !== null);
      row.count.setAttribute("colspan", why ? "4" : "1");
      const says = why && k === 0 ? why : { says: count };
      if (row.words.textContent !== says.says) row.words.textContent = says.says;
      row.count.title = says.title ?? "";
      for (const td of row.figures) td.hidden = why !== null;
      const cells = swingCells(s?.ways?.[k], k === 1, this.c, l.info.timebase);
      cells.forEach((cell, i) => {
        const was = row.cells[i];
        if (was?.says !== cell.says || was.goes !== cell.goes) this.#host.write(row.figures[i], cell);
      });
      row.cells = cells;
    });
  }

  #sayTurned(s: Swings | undefined): void {
    const back = s ? turnedBack(s, this.c) : [];
    const cut = s ? untimed(s) : "";
    const buttons: (Node | string)[] = back.flatMap((t, i) => [...(i > 0 ? [", "] : []), this.#host.go(t.goes, t.says, t.title)]);
    const parts: (Node | string)[] = back.length > 0 ? trParts("{counts} turned back").flatMap((p) => ("text" in p ? [p.text] : buttons)) : [];
    if (cut !== "") {
      const all = s!.open + s!.across;
      const n = el("span", null, `${back.length > 0 ? ", " : ""}${trN(all, "{n} cut off", { n: formatCount(all) })}`);
      n.title = cut;
      parts.push(n);
    }
    const now = parts.map((p) => (typeof p === "string" ? p : `${p.textContent} ${(p as HTMLElement).title}`)).join("");
    if (now === this.#turnedSays) return;
    this.#turnedSays = now;
    this.#turned.replaceChildren(...parts);
  }

  #turnedSays = "";

  /** Where the figure that `goes` names is. */
  place(goes: SwingGoes): Span | null {
    return this.#said ? swingPlace(this.#said, goes, this.c) : null;
  }

  /** Its rows of a copy. */
  copied(l: Loaded): Copied[] {
    const s = this.#said;
    if (!s) return [];
    const note = untimed(s).replaceAll(", ", "; ");
    return swingsCopied(s, this.c, l.info.timebase).map((cells) => ({ name: this.#name, channel: this.c, cells, note, of: null }));
  }

  // Its rows ---------------------------------------------------------------------------------------

  /** The rises, with the higher level before them as it lies on the plot; or the falls. */
  #way(k: 0 | 1): Row {
    const { field, value, why } = this.#levels[1 - k];
    const row = el("tr", k === 1 ? "falls" : "rises");
    const at = el("td", null);
    at.append(field, why);
    const count = Object.assign(el("th", "swung"), { scope: "row" });
    const words = el("span", "figures");
    const way = el("span", "way");
    way.append(icon("up"), words);
    count.append(way);
    const figures = Array.from({ length: 3 }, () => el("td", "figures"));
    row.append(at, value, count, ...figures);
    return { el: row, count, words, figures, cells: [] };
  }

  #level(k: 0 | 1): Level {
    const field = el("input", "figures");
    Object.assign(field, { type: "text", spellcheck: false, autocomplete: "off", value: this.#asked.levels[k] });
    const name = this.#name;
    field.setAttribute("aria-label", k === 0 ? tr("Lower level of {name}", { name }) : tr("Higher level of {name}", { name }));
    const level: Level = { field, value: el("td", "level figures"), why: el("div", "why"), typed: false };
    const undo = () => {
      level.typed = false;
      field.value = this.#asked.levels[k];
      this.#refuse(level, null);
    };
    field.addEventListener("focus", () => field.select());
    field.addEventListener("input", () => {
      level.typed = true;
      this.#refuse(level, null);
    });
    field.addEventListener("keydown", (e) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.key === "Enter") void this.#take(level, k).then((took) => took && field.select(), this.#host.fail);
      else if (e.key === "Escape" && level.typed) undo();
      else return;
      e.preventDefault();
      e.stopPropagation();
    });
    // A phone's keyboard put away takes the level as Enter does.
    field.addEventListener("blur", (e) => {
      if ((field.getRootNode() as ShadowRoot).activeElement === field) return;
      if (!level.typed) return;
      if (e.relatedTarget !== null) undo();
      else void this.#take(level, k).then((took) => took || undo(), this.#host.fail);
    });
    return level;
  }

  /** Sets level `k` to what its field says, or says beside it why not: whether it is set. */
  async #take(level: Level, k: 0 | 1): Promise<boolean> {
    const { field } = level;
    const { levels } = this.#asked;
    const source = this.#host.loaded()?.source;
    if (!level.typed || !source?.level) return true;
    const text = field.value;
    const says = (await source.level(this.#index, text.trim(), levels[k]))?.says ?? null;
    // The reader typed on, or undid it.
    if (!level.typed || field.value !== text) return true;
    this.#refuse(level, says === null ? of(NO_LEVEL) : null);
    if (says === null) return false;
    level.typed = false;
    field.value = says;
    if (says !== levels[k]) {
      levels[k] = says;
      this.#asked.last = null;
      this.#host.changed();
    }
    return true;
  }

  #refuse({ field, why }: Level, says: string | null): void {
    if (says === null) field.removeAttribute("aria-invalid");
    else field.setAttribute("aria-invalid", "true");
    why.textContent = says ?? "";
  }
}
