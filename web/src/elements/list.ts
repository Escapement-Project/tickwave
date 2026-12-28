// The list in the shelf over a view's foot: one for errors, a decoder's items, its text, the notes
// and what a find found, told what its rows are by a source (lists.ts), and the place of what lists
// its rows itself, as A to B does (measure-list.ts).
// It holds where every row starts and ends, and reads the rows themselves only as they come on
// screen: the window's own rows are a slice of the whole list's, so following the window asks the
// decode nothing.

import type { TraceStretch } from "../decode/protocol.ts";
import { lowerBound } from "../search.ts";
import { isAbort } from "../source.ts";
import { BESIDE_CSS, BesideRows, type Beside, type BesideRow } from "./beside.ts";
import { download, el, held } from "./dom.ts";
import { icon, iconButton, type IconName } from "./icons.ts";
import { asksForMenu, placeAt, type Point } from "./menu.ts";

/** A row's height, CSS pixels, and on a phone, where its trace stands under its words. */
const ROW = 27;
const TALL_ROW = 53;
/** A trace's height, and there. */
const TRACE = ROW - 1;
const TALL_ROW_TRACE = 24;
/** What a trace takes there, and the share of a wider row its words take, between these. */
const TALL_TRACE = 126;
const WORDS = { share: 0.24, least: 150, most: 420 } as const;
/** Between a row's parts, before its first, and its mark's width. */
const GAP = 10;
const LEFT = 14;
const MARK = 18;
/** Rows asked for at a time. */
const PAGE = 64;
/** The most rows kept that aren't on screen. */
const KEPT = 64 * PAGE;
/** The least time between two reads of a list as the decode goes on or the window moves, ms. */
const REFRESH_MS = 100;
/** How long the window stands still before a list is read for it alone, ms. */
const STILL_MS = 250;
/** How long after its first rows came, or came afresh, a list goes on to the time it is to stand at,
 * where a search hasn't come that far and the reader hasn't scrolled it, ms. */
const AIMED_MS = 500;
/** How long the list says it copied, ms. */
const COPIED_MS = 2000;
/** How far before the window's start a row is looked for that still reaches into it. */
const REACH = 64;

export interface Row {
  readonly icon: IconName | null;
  readonly time: string;
  /** Its kind's name, where the list names each row's. */
  readonly kind: string | null;
  readonly words: string | (() => Node);
  /** Marked on its track. */
  readonly marked: boolean;
  /** Its mark in the colour of an error, where that isn't an error's. */
  readonly fault?: boolean;
  /** The row as assistive tech says it. */
  readonly said: string;
  readonly start: number;
  readonly end: number;
  pick(): void;
  /** Opens the menu of what it is, where that has one. */
  readonly menu?: (at: Point, back: () => void) => void;
}

/** What a list may be narrowed to, and how many rows it has of that. */
export interface Chip {
  readonly says: string;
  readonly count: number;
  /** What stands in place of the count on one that goes to a row and narrows nothing, and whether
   * it is still to change. */
  readonly figure?: string;
  readonly holds?: boolean;
  readonly on: boolean;
  press(): void;
  /** On a group of errors, whether the reader expects them, and has them expected or no more. */
  readonly expects?: { readonly on: boolean; press(): void };
}

/** How many rows a list has, in words: `n` between `lead` and `tail`; and, where they are only some
 * of its rows, what lists all again. */
export interface Tally {
  readonly lead: string;
  readonly n: number;
  readonly tail: string;
  readonly narrowed: (() => void) | null;
}

/** What a list lists. Its answers may come late: the list drops those of another source. */
export interface ListSource {
  readonly icon: IconName;
  readonly name: string;
  /** What stands in place of its name, what stands between its head and its chips, as wide as a row
   * is before its trace, and what stands under them: the same elements for good. */
  readonly head: HTMLElement | null;
  readonly over: HTMLElement | null;
  readonly below: HTMLElement | null;
  /** What stands beside its name, which its source writes in. */
  readonly quiet: HTMLElement | null;
  /** The field its rows are looked for with, the same element for good. */
  readonly field: HTMLInputElement | null;
  /** The kinds it can list, the one it does among them. */
  readonly kinds: { readonly options: readonly (readonly [string, string])[]; readonly value: string; take(value: string): void } | null;
  /** The orders its rows can be in, `usual` among them, and whether the one they are in is that of
   * time. */
  readonly order: { readonly options: readonly (readonly [string, string])[]; readonly value: string; readonly usual: string; take(value: string): void } | null;
  readonly inTime: boolean;
  /** Whether it shows its rows as text, where it can. */
  readonly asText: { readonly on: boolean; toggle(): void } | null;
  /** What a file of its rows is called; null where it has none to copy. */
  readonly file: string | null;
  /** Whether it can list the window's rows alone. */
  readonly windowed: boolean;
  setUp: ((back: () => HTMLElement | null) => void) | null;
  /** Rows that stand first whatever the window: their time or place isn't an item's. */
  readonly fixed: readonly Row[];
  readonly chips: readonly Chip[];
  /** How many rows it lists in all, where that is known before they are read or `read` gives only the
   * window's; and how much of the recording it has looked at, null once that is all of it. */
  readonly count: number | null;
  readonly done: number | null;
  /** How many it has, where it says that itself. */
  readonly tally: Tally | null;
  /** What stops its reading or has it go on, while that isn't over. */
  readonly halt: { readonly stopped: boolean; press(): void } | null;
  /** What else it says of its rows. */
  readonly says: string;
  /** The first wire its decoder reads, by its name. */
  readonly wire: string | null;
  /** The channels its rows are of, by index, where a trace of them all stands beside each. */
  readonly wires: readonly number[];
  /** What stands in place of the rows, or where it lists none. */
  readonly stand: HTMLElement | null;
  readonly empty: string;
  /** Whether `read` gives the rows of the window it is asked for alone. */
  readonly byWindow: boolean;
  /** Where each row starts, in order, then where each ends; null where there is none to list yet.
   * `within` is the window, where only its rows are asked for. */
  read(within: readonly [number, number] | null): Promise<Float64Array | null>;
  rows(from: number, to: number): Promise<{ readonly rows: readonly Row[]; readonly stretch: TraceStretch | null } | null>;
  /** The row of what is selected, where it holds it. */
  selected(): Promise<number | null>;
  /** Rows `from` to `to` as text, and what it says once they are copied. */
  copied(from: number, to: number): Promise<{ readonly text: string; readonly says: string } | null>;
  /** How many characters a row of its text holds, where it wraps them; whether that is another. */
  wrap(columns: number): boolean;
  /** Its list was shut, or another took its place. */
  left(): void;
}

export interface ListHost {
  /** The window shown, or the one the view is on its way to. */
  window(): readonly [number, number];
  /** The recording's length as a time reads, at its finest step: as wide as a row's time gets. */
  widestTime(): string | null;
  /** The recording, for what stands beside each row; null before it can be drawn. */
  beside(): Beside | null;
  time(ticks: number): string;
  /** Gives the focus back to the plot. */
  back(): void;
  shut(): void;
  /** Runs `then` once a note being written is let go. */
  leaving(then: () => void): void;
  copy(text: string): void;
  /** Where its rows start changed. */
  marked(): void;
  /** What is selected is at another of its rows, or in none. */
  placed(): void;
  fail(e: unknown): void;
}

export const LIST_CSS = `
.list { display: flex; flex-direction: column; min-width: 0; min-height: 0; font-size: 14px; }
.list .l1 { flex: none; display: flex; align-items: center; gap: 6px; height: 32px; padding: 0 10px 0 14px; white-space: nowrap; }
.list .what { display: flex; align-items: center; gap: 7px; font-size: 15px; min-width: 0; }
.list .what b { font-weight: 600; overflow: hidden; text-overflow: ellipsis; }
.list .gap { flex: 1 1 0; }
.list .l1 select { min-height: 26px; max-width: 14em; padding: 0 4px 0 7px; }
.list .field { position: relative; display: flex; align-items: center; flex: 0 1 300px; min-width: 0; }
.list .field .ic { position: absolute; left: 9px; pointer-events: none; }
.list .field input { font: inherit; box-sizing: border-box; width: 100%; height: 28px; padding: 0 8px 0 32px; border: 1px solid var(--rule, GrayText);
  border-radius: 6px; background: var(--surface, Canvas); color: inherit; }
.list .field input:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -2px; }
.shelf button { font: inherit; color: inherit; cursor: pointer; }
.shelf .sq { display: inline-flex; align-items: center; justify-content: center; flex: none; width: 28px; height: 28px; min-height: 0; padding: 0;
  border: 0; border-radius: 6px; background: none; }
.shelf .sq:hover:not(:disabled) { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.shelf .sq:disabled { opacity: .35; cursor: default; }
.shelf .plain { display: inline-flex; align-items: center; gap: 6px; min-height: 26px; height: 26px; padding: 0 9px; border: 1px solid var(--rule, GrayText);
  border-radius: 6px; background: none; font-size: 13px; white-space: nowrap; }
.shelf .plain:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.shelf .plain[aria-pressed=true], .list .seg button[aria-pressed=true] { background: var(--ink, CanvasText); color: var(--page, Canvas); }
.shelf button:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -2px; }
.shelf button[aria-pressed=true]:focus-visible { outline-color: var(--page, Canvas); outline-offset: -4px; }
.list .seg { display: flex; border: 1px solid var(--rule, GrayText); border-radius: 6px; overflow: hidden; }
.list .seg button { height: 26px; min-height: 0; padding: 0 9px; border: 0; border-radius: 0; background: none; font-size: 13px; }
.list .l2 { flex: none; display: grid; grid-template-columns: minmax(0, auto) minmax(0, 1fr); align-items: center; gap: 0 14px; min-height: 32px; padding: 0 10px 0 14px; font-size: 13px; }
.list .left { display: flex; align-items: center; gap: 6px 10px; min-width: 0; flex-wrap: wrap; padding: 3px 0; }
.list .chips { display: flex; gap: 5px; min-width: 0; flex-wrap: wrap; }
.list .order { position: relative; overflow: hidden; }
.list .order select { position: absolute; inset: 0; width: 100%; height: 100%; min-height: 0; margin: 0; padding: 0; opacity: 0; cursor: pointer; }
.list .order:has(:focus-visible) { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -2px; }
.list .order.on { background: var(--ink, CanvasText); color: var(--page, Canvas); }
.list .order.on:has(:focus-visible) { outline-color: var(--page, Canvas); outline-offset: -4px; }
.list .chip { display: inline-flex; align-items: center; gap: 6px; height: 24px; min-height: 0; padding: 0 9px; border: 1px solid var(--rule, GrayText); border-radius: 12px;
  background: var(--surface, Canvas); font-size: 12.5px; max-width: 24em; }
.list .chip span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.list .chip:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.list .chip[aria-pressed=true] { background: var(--ink, CanvasText); color: var(--page, Canvas); }
/* A group of errors, with what has them expected at its end. */
.list span.chip { padding: 0; gap: 0; overflow: hidden; }
.list span.chip:hover { background: var(--surface, Canvas); }
.list span.chip button { display: inline-flex; align-items: center; gap: 6px; height: 100%; min-height: 0; min-width: 0; border: 0; border-radius: 0; background: none; padding: 0 5px 0 9px; font-size: inherit; }
.list span.chip button:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.list span.chip .expects { flex: none; padding: 0 8px 0 5px; }
.list span.chip .expects .ic { width: 14px; height: 14px; color: var(--ink-2, GrayText); }
.list span.chip .expects:hover .ic { color: inherit; }
.list span.chip button[aria-pressed=true], .list span.chip button[aria-pressed=true]:hover { background: var(--ink, CanvasText); color: var(--page, Canvas); }
.list span.chip button[aria-pressed=true] .ic { color: inherit; }
.list span.chip.quiet { background: none; border-color: var(--hair, GrayText); color: var(--ink-2, GrayText); }
.list span.chip.quiet .says { display: inline-flex; align-items: center; gap: 6px; padding: 0 5px 0 9px; }
.list .count { display: flex; align-items: baseline; gap: 6px; color: var(--ink-2, GrayText); white-space: nowrap; }
.list .count b, .list .chip b { font: 500 12.5px var(--font-figures, inherit); font-variant-numeric: tabular-nums; }
.list .count b { color: var(--ink, CanvasText); }
.shelf .link { border: 0; padding: 0; min-height: 0; background: none; text-decoration: underline; text-underline-offset: .2em; color: var(--ink, CanvasText); }
.list .meter { position: relative; display: inline-block; width: 72px; height: 5px; align-self: center; }
.list .meter::after { left: 0; right: 0; }
.list .said { color: var(--ink-2, GrayText); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.list .rows { position: relative; flex: 1 1 auto; min-height: 0; overflow: hidden auto; scrollbar-width: thin; overscroll-behavior: contain; }
.list .rows:focus-visible { outline-offset: -2px; }
.list .spacer { position: relative; }
.list .row { position: absolute; left: 0; right: 0; top: 0; height: ${ROW}px; box-sizing: border-box; padding: 0 ${GAP}px 0 ${LEFT}px; display: grid;
  grid-template-columns: ${MARK}px var(--time-width, auto) minmax(0, 1fr); gap: 0 ${GAP}px; align-items: center;
  border-bottom: 1px solid var(--hair, GrayText); white-space: nowrap; cursor: pointer; }
.list.traced .row { grid-template-columns: ${MARK}px var(--time-width, auto) var(--words) var(--value) minmax(0, 1fr); padding-right: 0; }
.list.traced .l2 { grid-template-columns: minmax(var(--beside), auto) minmax(min-content, 1fr); gap: 0; }
.list .row:hover, .list .row.active { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.list .row .ic { width: 14px; height: 14px; color: var(--ink-2, GrayText); }
.list .row.fault > .ic { color: var(--fault-ink, var(--attention-ink, CanvasText)); }
.list .row .time { color: var(--ink-2, GrayText); font-size: 12.5px; }
.list .row .words { overflow: hidden; text-overflow: ellipsis; font-size: 13px; }
.list .row .kind { color: var(--ink-2, GrayText); margin-right: 8px; }
.list .row .mark { color: var(--attention-ink, CanvasText); font-weight: 600; margin-left: 6px; }
.list .row[aria-selected=true] { background: var(--ink, CanvasText); color: var(--page, Canvas); }
.list .row[aria-selected=true] :is(.time, .kind, .ic, .mark) { color: inherit; }
.list .char:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.list .char.doubted { color: var(--attention-ink, CanvasText); text-decoration: underline wavy 1px; text-underline-offset: 3px; }
/* A byte that isn't text, by its value. */
.list .char.byte { border: 1px solid var(--rule, GrayText); border-radius: 3px; padding: 0 2px; margin: 0 1px; font-size: 11.5px; }
.list .astext .row { border-bottom-color: transparent; }
.list .astext .words { white-space: pre; text-overflow: clip; font-family: var(--font-figures, inherit); }
.list .astext .row[aria-selected=true] { background: none; color: inherit; }
/* The selected item's characters, outlined in ink as its box is on the track. */
.list .char.picked { outline: 1px solid var(--ink, CanvasText); outline-offset: -1px; border-radius: 2px; }
.list .stand { flex: 1 1 auto; min-height: 0; overflow: hidden auto; scrollbar-width: thin; }
.list .none { padding: 5px 14px 9px; color: var(--ink-2, GrayText); font-size: 13px; }
.narrow .list .l1 { height: 44px; padding: 0 4px 0 14px; }
.narrow .list .l1 :is(select, input) { height: 36px; font-size: 16px; }
.narrow .list .l1 select { flex: 0 1 auto; min-width: 0; padding: 0 0 0 4px; }
.narrow .list .seg button { padding: 0 7px; }
.narrow .list .l1 :is(.seg, button) { flex: none; }
.narrow .shelf .sq { width: 40px; height: 40px; }
.narrow .list .field { flex: 1 1 auto; }
/* What narrows the list has a line of its own there, which scrolls. */
.narrow .list .l2 { display: flex; flex-wrap: wrap; gap: 0; padding: 0 4px 0 14px; }
.narrow .list .left { display: contents; }
.narrow .list .chips { flex: 0 0 100%; flex-wrap: nowrap; overflow: auto hidden; scrollbar-width: none; }
.narrow .list .count { flex: 1 1 0; }
/* The count grows without pushing the buttons beside it to a line of their own. */
.narrow .list .so-far { display: none; }
.narrow .list .meter { flex: 0 1 72px; width: auto; min-width: 0; }
.narrow .list .said { flex: none; }
.narrow .list .chip { flex: none; height: 34px; border-radius: 17px; }
.narrow .list span.chip .expects { min-width: 38px; justify-content: center; }
.narrow .list .seg button, .narrow .shelf .plain { height: 36px; }
.narrow .list .plain > span { display: none; }
.narrow .list .l2 .plain { height: 40px; border-color: transparent; }
.narrow .list .row { height: ${TALL_ROW}px; grid-template: "icon time value" 22px "icon words trace" 1fr / 18px minmax(0, 1fr) auto; gap: 0 8px; padding-block: 4px; }
.narrow .list .row > .ic { grid-area: icon; }
.narrow .list .row > .time { grid-area: time; }
.narrow .list .row > .words { grid-area: words; font-size: 14px; }
.narrow .list.traced .row { grid-template-columns: ${MARK}px minmax(0, 1fr) ${TALL_TRACE}px; padding-right: 10px; }
.narrow .list .row > .value { grid-area: value; }
.list .row > canvas { display: block; width: 100%; height: ${TRACE}px; }
.narrow .list .row > canvas { grid-area: trace; height: ${TALL_ROW_TRACE}px; }
${BESIDE_CSS}`;

const NONE = new Float64Array(0);

/** Whether the first rows of `now` are those of `was`: rows only came after them. */
function grewFrom(was: Float64Array, now: Float64Array): boolean {
  const [n, m] = [was.length / 2, now.length / 2];
  if (m < n) return false;
  for (let i = 0; i < n; i++) if (was[i] !== now[i] || was[n + i] !== now[m + i]) return false;
  return true;
}

interface Drawn {
  row: Row;
  readonly el: HTMLElement;
  /** What the channel beside the rows read at its item, and its trace. */
  beside: { readonly value: HTMLElement; readonly canvas: HTMLCanvasElement } | null;
}

export class List {
  readonly el = el("section", "list");
  readonly #host: ListHost;
  #source: ListSource | null = null;
  readonly #what = el("div", "what");
  readonly #field = el("div", "field");
  readonly #kinds = el("select", "kinds");
  /** The order of the rows, chosen on a mark. */
  readonly #order = el("label", "sq order");
  readonly #orders = el("select", null);
  readonly #over = el("div", "atop");
  readonly #below = el("div", "below");
  readonly #asText: HTMLButtonElement;
  readonly #seg = el("div", "seg");
  readonly #setUp: HTMLButtonElement;
  readonly #copy: HTMLButtonElement;
  readonly #save: HTMLButtonElement;
  readonly #l1 = el("div", "l1");
  readonly #l2 = el("div", "l2");
  readonly #left = el("div", "left");
  readonly #chips = el("div", "chips");
  readonly #count = el("div", "count");
  readonly #more = el("button", "link", "Show all");
  readonly #halt = el("button", "link");
  readonly #said = el("span", "said");
  readonly #scroll = el("div", "rows");
  readonly #spacer = el("div", "spacer");
  readonly #stand = el("div", "stand");
  readonly #none = el("div", "none");
  /** Where each row starts, then where each ends; and the rows listed of them: all, or those the
   * window meets. */
  #spans: Float64Array = NONE;
  #from = 0;
  #to = 0;
  #windowed = false;
  #at: readonly [number, number] = [0, 0];
  /** The rows read, by their places in the whole list, and the pages asked for. */
  #rows = new Map<number, Row>();
  #asked = new Set<number>();
  #gen = 0;
  #seq = 0;
  /** Whether the source has answered since it was opened, and the list was put where one is looking. */
  #answered = false;
  /** The first read whose rows are others than those held, even where they stand alike. */
  #afresh = Infinity;
  /** The row it is to stand at, null for the window's or what is selected; until when it goes on
   * there; and where it was put last. */
  #aim: { readonly start: number; readonly off: number } | null = null;
  #aimedUntil = 0;
  #put = 0;
  #drawn = new Map<string, Drawn>();
  #active: number | null = null;
  #selected: number | null = null;
  #selecting = 0;
  /** A row was picked, and its item is not the one selected yet. */
  #picking = false;
  #narrow = false;
  #refreshedAt = -Infinity;
  #timer = 0;
  #sayTimer = 0;
  readonly #beside: BesideRows;
  #stretch: TraceStretch | null = null;
  #frame = 0;
  /** The traces' width, CSS pixels. */
  #trace = 0;
  /** Canvases of rows gone from sight. */
  readonly #canvases: HTMLCanvasElement[] = [];

  constructor(host: ListHost) {
    this.#host = host;
    this.el.setAttribute("part", "list");
    this.#kinds.dataset.key = "kinds";
    this.#kinds.setAttribute("aria-label", "Kinds listed");
    this.#kinds.setAttribute("part", "list-kinds");
    this.#kinds.addEventListener("change", () => {
      this.#source?.kinds?.take(this.#kinds.value);
      this.reload(true);
    });
    this.#orders.dataset.key = "order";
    this.#orders.setAttribute("aria-label", "Order of the rows");
    this.#orders.addEventListener("change", () => this.#source?.order?.take(this.#orders.value));
    this.#order.append(icon("order"), this.#orders);
    this.#asText = plain("text", "As text", "as-text", () => {
      this.#source?.asText?.toggle();
      this.#wrap();
      this.reload(true);
    });
    const span = (key: string, words: string, on: boolean) => {
      const b = el("button", null, words);
      b.type = "button";
      b.dataset.key = key;
      b.addEventListener("click", () => this.#take(on));
      return b;
    };
    this.#seg.setAttribute("role", "group");
    this.#seg.setAttribute("aria-label", "Rows listed");
    this.#seg.append(span("all", "all", false), span("window", "this window", true));
    this.#setUp = plain("sliders", "Set up", "set-up", () => this.#source?.setUp?.(() => (this.#setUp.isConnected ? this.#setUp : null)));
    this.#copy = iconButton("copy", "Copy the rows", "copy", () => void this.#copyRows());
    this.#save = iconButton("save", "Download the rows", "save", () => void this.#saveRows());
    this.#l1.append(this.#what, this.#field, this.#kinds, this.#asText, el("span", "gap"), this.#seg, this.#order, this.#setUp, this.#copy, this.#save, iconButton("close", "Shut the list", "shut", () => host.shut()));
    const left = this.#left;
    this.#said.setAttribute("role", "status");
    this.#more.type = "button";
    this.#more.dataset.key = "show-all";
    this.#more.addEventListener("click", () => this.#showAll());
    this.#halt.type = "button";
    this.#halt.dataset.key = "halt";
    this.#halt.addEventListener("click", () => this.#source?.halt?.press());
    left.append(this.#chips, this.#count, this.#said);
    this.#beside = new BesideRows(() => this.#later(), (e) => host.fail(e));
    this.#l2.append(left, this.#beside.el);
    this.#scroll.tabIndex = 0;
    this.#scroll.setAttribute("role", "listbox");
    this.#scroll.setAttribute("part", "list-rows");
    this.#scroll.append(this.#spacer);
    this.#scroll.addEventListener("scroll", () => this.#draw(), { passive: true });
    asksForMenu(this.#scroll, (at, e) => this.#menuOf(at, e));
    for (const from of [this.#scroll, this.#field]) from.addEventListener("keydown", (e) => this.#key(e));
    this.#none.setAttribute("role", "status");
    this.el.append(this.#l1, this.#over, this.#l2, this.#below, this.#none, this.#scroll, this.#stand);
    this.el.addEventListener("keydown", (e) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      e.preventDefault();
      if (!this.halt()) host.back();
    });
    // Rows are drawn for the height there is, which is none while the page hides the view.
    new ResizeObserver(() => {
      if (this.#scroll.clientHeight > 0) this.#fit();
    }).observe(this.#scroll);
  }

  get source(): ListSource | null {
    return this.#source;
  }

  /** Where its rows start, for the marks over the recording. */
  get starts(): Float64Array | null {
    if (!this.#source || this.#spans.length === 0 || this.#source.stand) return null;
    return this.#source.inTime ? this.#starts : (this.#sorted ??= this.#starts.slice().sort());
  }

  #starts: Float64Array = NONE;
  /** They in order of time, where the rows are in another, once that is asked for. */
  #sorted: Float64Array | null = null;

  /** Stops what its source reads, if it does: whether that was reading. */
  halt(): boolean {
    const halt = this.#source?.halt;
    if (!halt || halt.stopped) return false;
    halt.press();
    return true;
  }

  /** Shows `source`'s rows, or nothing. */
  open(source: ListSource | null): void {
    if (source === this.#source) return;
    this.#source?.left();
    this.#source = source;
    clearTimeout(this.#timer);
    this.#timer = 0;
    this.#gen++;
    this.#answered = false;
    this.#rows.clear();
    this.#asked.clear();
    this.#windowed = false;
    this.#active = this.#selected = null;
    this.#stretch = null;
    this.#beside.clear();
    this.#said.textContent = "";
    this.#hold(NONE);
    this.#host.marked();
    if (!source) return;
    this.el.setAttribute("aria-label", source.name);
    this.#scroll.setAttribute("aria-label", `${source.name}: rows`);
    this.#measure();
    // Its head stands at once: a field in it is to take the caret.
    this.render();
    void this.#load();
  }

  /** The view is as narrow as a phone. */
  set narrow(on: boolean) {
    if (on === this.#narrow) return;
    this.#narrow = on;
    const [, more] = this.#seg.children;
    more.textContent = on ? "window" : "this window";
    this.#placeTools();
    this.#clearRows();
    this.#fit();
  }

  /** A phone's first line holds no more than what the list is of, but where it has no second. */
  #placeTools(): void {
    const [into, before] = this.#narrow && !this.#source?.stand ? [this.#l2, null] : [this.#l1, this.#l1.lastElementChild];
    if (this.#setUp.parentElement === into) return;
    into.insertBefore(this.#setUp, before);
    this.#setUp.before(this.#order);
    this.#setUp.after(this.#copy, this.#save);
  }

  get #height(): number {
    return this.#narrow && !this.#source?.asText?.on ? TALL_ROW : ROW;
  }

  /** Reads the rows again: at most every `REFRESH_MS` as the decode goes on, and once more after the
   * last change; at once with `now`, as the reader asks. */
  reload(now = false): void {
    if (now) this.#afresh = this.#seq + 1;
    if (!this.#source || (this.#timer && !now)) return;
    clearTimeout(this.#timer);
    this.#timer = 0;
    const wait = now ? 0 : this.#refreshedAt + REFRESH_MS - performance.now();
    if (wait > 0) this.#timer = window.setTimeout(() => ((this.#timer = 0), void this.#load()), wait);
    else void this.#load();
    if (now) this.render();
  }

  /** What it takes to show what stands over its rows and a few of them, CSS pixels. */
  get least(): number {
    if (this.el.hidden || this.#scroll.hidden) return 0;
    const over = [this.#l1, this.#over, this.#l2, this.#below].reduce((h, e) => h + e.offsetHeight, 0);
    return over + (this.#narrow ? 2 : 3) * this.#height;
  }

  /** Its rows are others, or in another order: it stands as one just opened does. */
  restart(): void {
    this.#answered = false;
    this.#aim = null;
    this.reload(true);
  }

  /** The rows are the same, and say something else. */
  resaid(): void {
    this.#gen++;
    this.#asked.clear();
    this.render();
  }

  /** What the rows say changed with the decode: all are read again, wherever they stand. */
  changed(): void {
    this.#afresh = this.#seq + 1;
    this.reload();
  }

  async #load(): Promise<void> {
    const source = this.#source;
    if (!source) return;
    this.#refreshedAt = performance.now();
    const seq = ++this.#seq;
    let spans: Float64Array | null;
    try {
      spans = await source.read(this.#windowed ? this.#host.window() : null);
    } catch (e) {
      if (!isAbort(e)) this.#host.fail(e);
      return;
    }
    if (source !== this.#source || seq !== this.#seq) return;
    // It had nothing to say yet: the first it says shows at once.
    if (spans === null) this.#refreshedAt = -REFRESH_MS;
    const now = spans ?? NONE;
    const grew = this.#answered && seq < this.#afresh && grewFrom(this.#spans, now);
    if (seq >= this.#afresh) this.#afresh = Infinity;
    const aimed = performance.now() < this.#aimedUntil && this.#scroll.scrollTop === this.#put;
    const first = this.#spans.length === 0;
    if (!grew) {
      if (!this.#answered) this.#aim = null;
      else if (!aimed) this.#aim = this.#top();
      this.#gen++;
      this.#asked.clear();
      this.#beside.clear();
      this.#selected = this.#active = null;
      for (const i of this.#rows.keys()) if (i >= now.length / 2) this.#rows.delete(i);
    } else if (now.length > this.#spans.length) this.#asked.delete(Math.floor(this.#spans.length / 2 / PAGE));
    this.#hold(now);
    this.#host.marked();
    // One that is selected may be among those that came.
    if (!grew || this.#selected === null) await this.#select();
    if (source !== this.#source) return;
    this.#answered ||= spans !== null;
    if (now.length === 0) this.#aimedUntil = Infinity;
    else if (!grew || first) this.#aimedUntil = performance.now() + AIMED_MS;
    this.render();
    if (this.#answered && (!grew || aimed)) this.#toAim();
  }

  /** Takes `spans` as the rows there are. */
  #hold(spans: Float64Array): void {
    this.#spans = spans;
    this.#starts = spans.subarray(0, spans.length / 2);
    this.#sorted = null;
    this.#slice();
  }

  /** The rows listed: all, or those the window meets. */
  #slice(): void {
    const n = this.#starts.length;
    this.#at = this.#host.window();
    [this.#from, this.#to] = [0, n];
    if (!this.#windowed) return;
    const [start, end] = this.#at;
    this.#to = lowerBound(this.#starts, end);
    let from = lowerBound(this.#starts, start);
    // A row may start before the window and reach in: a long one before short ones, too.
    for (let i = from - 1; i >= Math.max(0, from - REACH); i--) if (this.#spans[n + i] > start) from = i;
    this.#from = Math.min(from, this.#to);
  }

  #take(windowed: boolean): void {
    if (windowed === this.#windowed) return;
    const at = this.#top();
    this.#windowed = windowed;
    if (this.#source?.byWindow) {
      this.reload(true);
      return;
    }
    this.#slice();
    if (at) this.#scroll.scrollTop = this.#place(lowerBound(this.#starts, at.start)) * this.#height;
    this.render();
  }

  /** The window moved: a list of its rows alone follows it. */
  follow(): void {
    if (this.#source && this.#host.beside()?.palette !== this.#palette) this.#later();
    if (!this.#windowed || !this.#source || this.#timer) return;
    const [start, end] = this.#host.window();
    if (start === this.#at[0] && end === this.#at[1]) return;
    const { byWindow } = this.#source;
    this.#timer = window.setTimeout(() => {
      this.#timer = 0;
      const now = this.#host.window();
      // Rows are decoded for one window at a time: for the one it comes to rest at.
      if (byWindow && (now[0] !== start || now[1] !== end)) return this.follow();
      if (byWindow) return void this.#load();
      const at = this.#top();
      this.#slice();
      if (at) this.#scroll.scrollTop = this.#place(lowerBound(this.#starts, at.start)) * this.#height + at.off;
      this.render();
    }, byWindow ? STILL_MS : REFRESH_MS);
  }

  /** The first row on screen: when it starts, and how much of it is scrolled away. */
  #top(): { readonly start: number; readonly off: number } | null {
    const h = this.#height;
    const p = Math.floor(this.#scroll.scrollTop / h);
    // In another order than that of time a row is known by its place alone.
    if (this.#source?.inTime === false) return { start: p, off: this.#scroll.scrollTop - p * h };
    const start = this.#starts[this.#index(p)];
    return p < (this.#source?.fixed.length ?? 0) || start === undefined ? null : { start, off: this.#scroll.scrollTop - p * h };
  }

  /** The row at place `p` among those listed, by its place in the whole list, and back. */
  #index(p: number): number {
    return p - (this.#source?.fixed.length ?? 0) + this.#from;
  }

  #place(i: number): number {
    return Math.max(this.#from, Math.min(this.#to, i)) - this.#from + (this.#source?.fixed.length ?? 0);
  }

  get #total(): number {
    return (this.#source?.fixed.length ?? 0) + this.#to - this.#from;
  }

  /** The place of what is selected among its rows, and how many they are. */
  get place(): readonly [number, number] | null {
    return this.#selected === null || this.#starts.length === 0 ? null : [this.#selected + 1, this.#starts.length];
  }

  /** Another item is selected, by no row of this list: it has no place until it is found here. */
  leaves(): void {
    if (this.#picking) this.#picking = false;
    else this.#selected = null;
  }

  /** Stands at the first row that starts at `tick` or after it. */
  aim(tick: number): void {
    [this.#aim, this.#aimedUntil] = [{ start: tick, off: 0 }, performance.now() + AIMED_MS];
    this.#toAim();
  }

  /** Puts the list where it stood, or as it opens, at the time one is looking at: at the row of what
   * is selected, else at the first that starts in the window, the one before it over it. */
  #toAim(): void {
    const aim = this.#aim;
    const inTime = this.#source?.inTime !== false;
    if (aim) this.#scroll.scrollTop = (inTime ? this.#place(lowerBound(this.#starts, aim.start)) : aim.start) * this.#height + aim.off;
    else if (this.#selected !== null) this.#scrollTo(this.#place(this.#selected), true);
    else if (!inTime) this.#scroll.scrollTop = 0;
    else {
      const first = lowerBound(this.#starts, this.#host.window()[0]);
      this.#scroll.scrollTop = Math.max(0, this.#place(first) - 1) * this.#height;
    }
    this.#put = this.#scroll.scrollTop;
    this.#draw();
  }

  #scrollTo(p: number, middle: boolean): void {
    const s = this.#scroll;
    const h = this.#height;
    const top = p * h;
    if (middle) s.scrollTop = Math.max(0, top - (s.clientHeight - h) / 2);
    else if (top < s.scrollTop) s.scrollTop = top;
    else if (top + h > s.scrollTop + s.clientHeight) s.scrollTop = top + h - s.clientHeight;
  }

  /** What is selected is another: its row is marked, and the list stays where it is. */
  selectionMoved(): void {
    void this.#select().then(() => {
      // Its characters in a row of text are drawn as selected.
      if (this.#source?.asText?.on) this.#clearRows();
      this.#draw();
    });
  }

  /** Brings the row of what is selected into sight, and gives what puts the list back where it
   * stood, unless it was scrolled since. */
  toSelected(): () => void {
    const s = this.#scroll;
    const was = s.scrollTop;
    let put: number | null = null;
    void this.#select().then(() => {
      if (this.#selected === null || s.clientHeight === 0) return;
      this.#scrollTo(this.#place(this.#selected), false);
      put = s.scrollTop;
      this.#draw();
    });
    return () => {
      if (s.scrollTop !== put) return;
      s.scrollTop = was;
      this.#draw();
    };
  }

  #clearRows(): void {
    for (const key of [...this.#drawn.keys()]) this.#drop(key);
  }

  #drop(key: string): void {
    const d = this.#drawn.get(key);
    if (!d) return;
    d.el.remove();
    if (d.beside && this.#canvases.length < 64) this.#canvases.push(d.beside.canvas);
    this.#drawn.delete(key);
  }

  async #select(): Promise<void> {
    const source = this.#source;
    if (!source) return;
    const seq = ++this.#selecting;
    try {
      const row = await source.selected();
      if (source !== this.#source || seq !== this.#selecting) return;
      this.#selected = row;
      this.#host.placed();
    } catch (e) {
      if (!isAbort(e)) this.#host.fail(e);
    }
  }

  // Drawing --------------------------------------------------------------------------------------

  /** The head and what is under it, as the source is now, and the rows on screen. */
  render(): void {
    const s = this.#source;
    if (!s) return;
    this.#renderHead(s);
    const { stand } = s;
    const none = stand === null && this.#answered && this.#total === 0;
    this.#stand.hidden = stand === null;
    this.#scroll.hidden = stand !== null || none;
    this.#none.hidden = !none;
    this.#scroll.classList.toggle("astext", s.asText?.on === true);
    if (stand && this.#stand.firstChild !== stand) this.#stand.replaceChildren(stand);
    else if (!stand && this.#stand.firstChild) this.#stand.replaceChildren();
    if (none) this.#renderNone(s);
    if (this.#scroll.hidden) this.#clearRows();
    this.#size();
    this.#draw();
  }

  #renderHead(s: ListSource): void {
    if (s.head) {
      if (this.#what.firstChild !== s.head) this.#what.replaceChildren(s.head);
      this.#what.dataset.says = "";
    } else if (this.#what.dataset.says !== `${s.icon} ${s.name}`) {
      this.#what.dataset.says = `${s.icon} ${s.name}`;
      this.#what.replaceChildren(icon(s.icon), el("span", "names"));
      const names = this.#what.lastElementChild!;
      names.append(el("b", null, s.name));
      if (s.quiet) names.append(" ", s.quiet);
    }
    for (const [box, of] of [[this.#over, s.over], [this.#below, s.below]] as const) {
      if (box.firstChild !== of) box.replaceChildren(...(of ? [of] : []));
      box.hidden = of === null;
    }
    this.#order.hidden = s.order === null;
    if (s.order) {
      const { options, value, usual } = s.order;
      if (this.#orders.options.length !== options.length) this.#orders.replaceChildren(...options.map(([v, words]) => new Option(words, v)));
      this.#orders.value = value;
      this.#order.classList.toggle("on", value !== usual);
      this.#order.title = options.find(([v]) => v === value)![1];
    }
    this.#placeTools();
    // It says what it copied in its second line, or in its first where that is all it has.
    if (s.stand ? this.#said.parentElement !== this.#l1 : this.#said.parentElement !== this.#left) (s.stand ? this.#what.after(this.#said) : this.#left.append(this.#said));
    // A field is its list's name. A phone has no room for a name beside kinds; the foot says it.
    this.#what.hidden = s.field !== null || (this.#narrow && s.kinds !== null);
    if ((this.#field.lastChild ?? null) !== s.field) this.#field.replaceChildren(...(s.field ? [icon("find"), s.field] : []));
    this.#field.hidden = s.field === null;
    this.#kinds.hidden = s.kinds === null;
    if (s.kinds) {
      const options = JSON.stringify(s.kinds.options);
      if (this.#kinds.dataset.says !== options) {
        this.#kinds.dataset.says = options;
        this.#kinds.replaceChildren(...s.kinds.options.map(([v, words]) => new Option(words, v)));
      }
      this.#kinds.value = s.kinds.value;
    }
    this.#asText.hidden = s.asText === null;
    this.#asText.setAttribute("aria-pressed", String(s.asText?.on === true));
    this.#seg.hidden = !s.windowed;
    [...this.#seg.children].forEach((b, i) => b.setAttribute("aria-pressed", String(this.#windowed === (i === 1))));
    this.#setUp.hidden = s.setUp === null;
    const none = s.file === null;
    this.#copy.hidden = this.#save.hidden = none;
    this.#copy.disabled = this.#save.disabled = this.#total === 0 && s.stand === null;
    const chips = s.chips;
    this.#l2.hidden = (!s.windowed || s.stand !== null) && chips.length === 0;
    const says = JSON.stringify(chips.map((c) => [c.says, c.expects?.on, c.figure !== undefined]));
    if (this.#chips.dataset.says !== says) {
      this.#chips.dataset.says = says;
      const focused = (this.el.getRootNode() as ShadowRoot).activeElement as HTMLElement | null;
      const key = focused && this.#chips.contains(focused) ? focused.dataset.key : undefined;
      this.#chips.replaceChildren(...chips.map((c, i) => this.#chip(c, i)));
      // One that moved behind the others, or back, keeps the focus.
      if (key !== undefined) [...this.#chips.querySelectorAll<HTMLElement>("button")].find((b) => b.dataset.key === key)?.focus({ preventScroll: true });
    }
    // A count that grows leaves its chip in place, which may be being pressed.
    chips.forEach((c, i) => {
      const chip = this.#chips.children[i];
      const narrows = chip.matches("button") ? chip : chip.querySelector("button.narrows");
      narrows?.setAttribute("aria-pressed", String(c.on));
      const b = chip.querySelector("b")!;
      const count = c.figure ?? c.count.toLocaleString("en-US");
      if (b.textContent === count) return;
      b.textContent = count;
      if (c.figure === undefined) return;
      const { style, dataset, offsetWidth: width } = chip as HTMLElement;
      const widest = c.holds ? Math.max(Number(dataset.widest ?? 0), width) : width;
      // Room for a figure still to change lies beside the chip, which is as wide as what it says.
      style.marginRight = widest > width ? `${widest - width}px` : "";
      dataset.widest = String(widest);
    });
    this.#chips.hidden = chips.length === 0;
    this.#renderCount(s);
  }

  #chip(c: Chip, i: number): HTMLElement {
    const words = [el("span", null, c.says), el("b", null)];
    const press = (cls: string, key: string, title: string, parts: Node[], run: () => void) => {
      const b = el("button", cls);
      b.type = "button";
      b.dataset.key = `${key} ${c.says}`;
      b.title = title;
      b.append(...parts);
      b.addEventListener("click", run);
      return b;
    };
    const narrows = (cls: string) =>
      press(cls, "narrows", c.says, words, () => {
        this.#source?.chips[i]?.press();
        if (c.figure === undefined) this.reload(true);
      });
    if (!c.expects) return narrows("chip");
    const on = c.expects.on;
    const chip = el("span", on ? "chip quiet" : "chip");
    const title = on ? `You expect these: ${c.says}. Press to count them as errors again.` : `Expect these: ${c.says}. They are no errors then.`;
    const expects = press("expects", "expects", title, [icon("expected")], () => this.#source?.chips[i]?.expects?.press());
    expects.setAttribute("aria-label", `Expect these: ${c.says}`);
    expects.setAttribute("aria-pressed", String(on));
    if (on) {
      const says = el("span", "says");
      says.title = c.says;
      says.append(...words);
      chip.append(says, expects);
    } else chip.append(narrows("narrows"), expects);
    return chip;
  }

  /** How many rows it lists, of how many. */
  #renderCount(s: ListSource): void {
    const n = (v: number) => v.toLocaleString("en-US");
    const all = Math.max(s.count ?? 0, this.#starts.length);
    const { tally, halt } = s;
    const narrowed = tally ? tally.narrowed !== null : s.chips.some((c) => c.on && c.figure === undefined);
    const shown = this.#to - this.#from;
    const says = JSON.stringify([this.#windowed, narrowed, all, shown, s.done, s.says, s.stand === null, s.fixed.length > 0, this.#answered, tally, halt?.stopped]);
    if (this.#count.dataset.says === says) return;
    this.#count.dataset.says = says;
    const parts: (Node | string)[] = [];
    if (tally) {
      const { lead, n: count, tail } = tally;
      parts.push(lead, el("b", null, n(count)), el("span", s.done === null ? null : "so-far", `${tail} `));
      if (narrowed) parts.push(this.#more);
      // Where only a time or a channel was found, those rows say it all.
    } else if (s.stand === null && (this.#answered || (s.count !== null && !this.#windowed)) && !(all === 0 && s.fixed.length > 0)) {
      if (this.#windowed) {
        const b = el("b", null);
        b.append(held(n(shown), [n(all)]));
        parts.push(b, ` of ${n(all)} in this window `);
      } else if (narrowed) parts.push(el("b", null, n(shown)), ` of ${n(all)} `);
      else if (s.done !== null) parts.push(el("b", null, n(all)), el("span", "so-far", " so far "));
      else parts.push("all ", el("b", null, n(all)));
      if (this.#windowed || narrowed) {
        parts.push(this.#more);
      }
    }
    if (s.done !== null) {
      const meter = el("span", "meter");
      meter.style.setProperty("--done", `${s.done * 100}%`);
      parts.push(meter, `${halt?.stopped ? "stopped at " : ""}${Math.floor(s.done * 100)} %`);
    }
    if (halt) {
      const press = halt.stopped ? "Read on" : "Stop";
      if (this.#halt.textContent !== press) this.#halt.textContent = press;
      parts.push(this.#halt);
    }
    if (s.says) parts.push(el("span", "said", s.says));
    // What a find comes to is read out as it ends, not at each count on the way.
    this.#count.setAttribute("aria-live", s.field && s.done === null && !this.#windowed ? "polite" : "off");
    // What can be pressed in it stays in place as the count grows, as it may be being pressed.
    const stays = [this.#more, this.#halt].find((b) => parts.includes(b) && b.isConnected);
    if (stays) {
      while (stays.previousSibling) stays.previousSibling.remove();
      while (stays.nextSibling) stays.nextSibling.remove();
      const at = parts.indexOf(stays);
      stays.before(...parts.slice(0, at));
      stays.after(...parts.slice(at + 1));
    } else this.#count.replaceChildren(...parts);
  }

  #showAll(): void {
    const s = this.#source;
    s?.tally?.narrowed?.();
    for (const c of s?.chips ?? []) if (c.on && c.figure === undefined) c.press();
    this.#windowed = false;
    this.#scroll.focus({ preventScroll: true });
    this.reload(true);
  }

  #renderNone(s: ListSource): void {
    const n = Math.max(s.count ?? 0, this.#starts.length);
    const says = this.#windowed && n > 0 ? `None in this window, ${n.toLocaleString("en-US")} in the whole recording.` : s.empty;
    if (this.#none.dataset.says === says) return;
    this.#none.dataset.says = says;
    this.#none.replaceChildren(says);
    if (says === s.empty) return;
    const show = el("button", "link", "Show them");
    show.type = "button";
    show.addEventListener("click", () => this.#showAll());
    this.#none.append(" ", show);
  }

  /** The rows' room: that of as many as there will be, before they are read. */
  #size(): void {
    const rows = this.#answered ? this.#total : Math.max(this.#total, this.#source?.count ?? 0);
    const height = `${rows * this.#height}px`;
    if (this.#spacer.style.height !== height) this.#spacer.style.height = height;
  }

  /** The places on screen, from the first to one past the last. */
  #onScreen(): [number, number] {
    const { scrollTop, clientHeight } = this.#scroll;
    const first = Math.max(0, Math.floor(scrollTop / this.#height));
    return [first, Math.min(this.#total, first + Math.ceil(clientHeight / this.#height) + 1)];
  }

  #draw(): void {
    const s = this.#source;
    if (!s || this.#scroll.hidden) return;
    const [p0, p1] = this.#onScreen();
    const fixed = s.fixed;
    const seen = new Set<string>();
    for (let p = p0; p < p1; p++) {
      const i = this.#index(p);
      const row = fixed[p] ?? this.#rows.get(i);
      if (!row) continue;
      const key = p < fixed.length ? `f${p}` : String(i);
      seen.add(key);
      this.#drawRow(key, row, p, p >= fixed.length && i === this.#selected);
    }
    for (const key of [...this.#drawn.keys()]) if (!seen.has(key)) this.#drop(key);
    const active = this.#active !== null && this.#active < this.#total ? this.#drawn.get(this.#keyAt(this.#active)) : undefined;
    if (active) this.#scroll.setAttribute("aria-activedescendant", active.el.id);
    else this.#scroll.removeAttribute("aria-activedescendant");
    if (p1 > fixed.length) this.#ask(this.#index(Math.max(p0, fixed.length)), this.#index(p1));
    this.#later();
  }

  /** The traces are drawn after the rows, in a frame of their own: a row's words never wait. */
  #later(): void {
    this.#frame ||= requestAnimationFrame(() => {
      this.#frame = 0;
      this.#drawBeside();
    });
  }

  #palette: Beside["palette"] | null = null;

  /** Whether a trace stands beside each row, and the room each part of a row takes for it. */
  #drawBeside(): void {
    const s = this.#source;
    const of = this.#host.beside();
    const on = s !== null && s.stand === null && !this.#scroll.hidden && !s.asText?.on && this.#beside.take(of, s.wire, s.wires);
    this.#palette = of?.palette ?? null;
    this.#beside.el.hidden = !on;
    if (this.el.classList.toggle("traced", on)) this.#widths();
    if (!on || this.#stretch === null || this.#trace < 1) return;
    const rows: BesideRow[] = [];
    for (const [key, d] of this.#drawn) if (d.beside) rows.push({ key, start: d.row.start, end: d.row.end, ...d.beside });
    this.#beside.show(rows, this.#stretch, this.#trace, this.#narrow ? TALL_ROW_TRACE : TRACE, (t) => this.#host.time(t));
  }

  #keyAt(p: number): string {
    return p < (this.#source?.fixed.length ?? 0) ? `f${p}` : String(this.#index(p));
  }

  #drawRow(key: string, row: Row, p: number, selected: boolean): void {
    let d = this.#drawn.get(key);
    // The last rows are read again as the list grows: the same one stays, as it may be being
    // pressed.
    if (d && d.row !== row && JSON.stringify(d.row) !== JSON.stringify(row)) {
      this.#drop(key);
      d = undefined;
    }
    if (!d) {
      const beside = key.startsWith("f") || this.#source?.asText?.on ? null : { value: el("span", "value figures"), canvas: this.#canvases.pop() ?? el("canvas", null) };
      d = { row, el: this.#made(row, key), beside };
      if (beside) d.el.append(beside.value, beside.canvas);
      this.#drawn.set(key, d);
      this.#spacer.append(d.el);
    }
    d.row = row;
    const { el: e } = d;
    const top = `translateY(${p * this.#height}px)`;
    if (e.style.transform !== top) {
      e.style.transform = top;
      e.setAttribute("aria-posinset", String(p + 1));
    }
    e.setAttribute("aria-setsize", String(this.#total));
    e.setAttribute("aria-selected", String(selected));
    e.classList.toggle("active", p === this.#active);
  }

  #made(row: Row, key: string): HTMLElement {
    const e = el("div", row.icon === "errors" || row.fault ? "row fault" : "row");
    e.id = `list-row-${key}`;
    e.setAttribute("role", "option");
    e.setAttribute("aria-label", row.said);
    const words = el("span", "words");
    if (row.kind !== null) words.append(el("span", "kind", row.kind));
    words.append(typeof row.words === "string" ? row.words : row.words());
    if (row.marked) {
      const mark = el("span", "mark", "!");
      mark.title = "Marked on its track";
      words.append(mark);
    }
    if (typeof row.words === "string") words.title = row.words;
    e.append(row.icon ? icon(row.icon) : el("span", null), el("span", "time figures", row.time), words);
    e.addEventListener("click", () => {
      this.#active = this.#placeOf(key);
      this.#pick(this.#drawn.get(key)?.row ?? row, key);
    });
    return e;
  }

  #placeOf(key: string): number {
    return key.startsWith("f") ? Number(key.slice(1)) : this.#place(Number(key));
  }

  /** Opens the menu of the row under a press, or for the menu's key of the one the keys are at. */
  #menuOf(at: Point | null, e: Event): boolean {
    const back = () => this.#scroll.focus({ preventScroll: true });
    const taken = this.#active ?? (this.#selected === null ? null : this.#place(this.#selected));
    const under = at ? e.composedPath() : [];
    const d = at ? [...this.#drawn.values()].find((one) => under.includes(one.el)) : taken === null ? undefined : this.#drawn.get(this.#keyAt(taken));
    if (!d?.row.menu) return false;
    d.row.menu(at ?? placeAt(d.el), back);
    return true;
  }

  /** Takes the plot to `row`, which is then the one selected. */
  #pick(row: Row, key: string): void {
    this.#host.leaving(() => {
      if (!key.startsWith("f")) [this.#selected, this.#picking] = [Number(key), true];
      this.#draw();
      row.pick();
    });
  }

  /** Asks for the pages of rows `from` to `to` that aren't here. */
  #ask(from: number, to: number): void {
    const source = this.#source!;
    const gen = this.#gen;
    for (let page = Math.floor(from / PAGE); page * PAGE < to; page++) {
      if (this.#asked.has(page)) continue;
      this.#asked.add(page);
      const start = page * PAGE;
      const end = Math.min(start + PAGE, this.#starts.length);
      void source.rows(start, end).then(
        (got) => {
          if (source !== this.#source || gen !== this.#gen) return;
          got?.rows.forEach((row, k) => this.#rows.set(start + k, row));
          if (got?.stretch) this.#stretch = got.stretch;
          this.#prune(start);
          this.#draw();
          // What it was asked of had begun again: the read that follows asks for the rest.
          if ((got?.rows.length ?? 0) < end - start) this.#asked.delete(page);
        },
        (e: unknown) => {
          if (gen === this.#gen) this.#asked.delete(page);
          if (!isAbort(e)) this.#host.fail(e);
        },
      );
    }
  }

  /** Lets go of the rows farthest from `at` once too many are held. */
  #prune(at: number): void {
    if (this.#rows.size <= KEPT) return;
    const pages = [...this.#asked].sort((a, b) => Math.abs(b * PAGE - at) - Math.abs(a * PAGE - at));
    for (const page of pages.slice(0, pages.length / 2)) {
      this.#asked.delete(page);
      for (let i = 0; i < PAGE; i++) this.#rows.delete(page * PAGE + i);
    }
  }

  // Fitting --------------------------------------------------------------------------------------

  /** The rows' room changed. */
  #fit(): void {
    this.#measure();
    if (this.#wrap()) this.reload(true);
    else {
      this.#size();
      this.#draw();
    }
  }

  /** The width of the widest time, so the words of every row start at one place. */
  #measure(): void {
    const widest = this.#host.widestTime();
    if (widest === null) return;
    const width = this.#wide("time figures", widest);
    if (width > 0) this.el.style.setProperty("--time-width", `${Math.ceil(width)}px`);
    this.#wrap();
  }

  /** Tells a source that wraps its text how many characters a row holds. */
  #wrap(): boolean {
    if (!this.#source?.asText?.on || this.#scroll.clientWidth === 0) return false;
    const char = this.#wide("words", "x".repeat(32)) / 32;
    const time = parseFloat(this.el.style.getPropertyValue("--time-width")) || 0;
    const room = this.#scroll.clientWidth - 2 * GAP - MARK - LEFT - time - GAP;
    return char > 0 && this.#source.wrap(Math.max(8, Math.floor(room / char)));
  }

  /** How wide `text` stands in a row's part `cls`. */
  #wide(cls: string, text: string): number {
    const row = el("div", "row");
    row.style.cssText = "visibility: hidden; display: block; width: max-content; right: auto";
    const e = el("span", cls, text);
    e.style.cssText = "display: inline-block; overflow: visible; max-width: none";
    row.append(e);
    this.#spacer.append(row);
    const width = e.getBoundingClientRect().width;
    row.remove();
    return width;
  }

  #fitted = "";

  /** The room each part of a row takes with a trace beside it: the trace has what is left. The
   * channel's choice stands over the traces. */
  #widths(): void {
    const width = this.#scroll.clientWidth;
    const values = this.#beside.widest;
    const now = [width, this.#narrow, this.el.style.getPropertyValue("--time-width"), ...values].join();
    if (now === this.#fitted || width === 0) return;
    this.#fitted = now;
    this.#trace = TALL_TRACE;
    if (this.#narrow) return;
    const time = parseFloat(this.el.style.getPropertyValue("--time-width")) || 0;
    const words = Math.round(Math.max(WORDS.least, Math.min(WORDS.most, width * WORDS.share)));
    const value = Math.ceil(Math.max(0, ...values.map((v) => this.#wide("value figures", v))));
    const before = MARK + time + words + value + 4 * GAP;
    this.#trace = Math.max(0, width - LEFT - before);
    for (const [name, px] of [["--words", words], ["--value", value], ["--beside", before]] as const) this.el.style.setProperty(name, `${px}px`);
  }

  // Keys -----------------------------------------------------------------------------------------

  /** A key in the rows, or in the field they are looked for with. */
  #key(e: KeyboardEvent): void {
    if (e.ctrlKey || e.metaKey || e.altKey || this.#total === 0 || this.#scroll.hidden) return;
    const page = Math.max(1, Math.floor(this.#scroll.clientHeight / this.#height) - 1);
    const taken = this.#active ?? (this.#selected === null ? null : this.#place(this.#selected));
    const first = this.#first();
    const at = taken ?? first - (e.key === "ArrowUp" ? -1 : 1);
    const inField = e.target === this.#source?.field;
    const to = e.key === "ArrowDown" ? at + 1
      : e.key === "ArrowUp" ? at - 1
      : e.key === "PageDown" ? at + page
      : e.key === "PageUp" ? at - page
      : e.key === "Home" && !inField ? 0
      : e.key === "End" && !inField ? this.#total - 1
      : null;
    if (e.key === "Enter") {
      const p = taken ?? first;
      const key = this.#keyAt(p);
      const row = this.#drawn.get(key)?.row ?? this.#rows.get(this.#index(p));
      if (row) this.#pick(row, key);
    } else if (to === null) return;
    else {
      this.#active = Math.max(0, Math.min(this.#total - 1, to));
      this.#scrollTo(this.#active, false);
      this.#draw();
    }
    e.preventDefault();
  }

  /** The place a key goes to while no row is taken: the first in sight, or the first of them that
   * starts in the window. */
  #first(): number {
    const { scrollTop, clientHeight } = this.#scroll;
    const top = Math.min(this.#total - 1, Math.ceil(scrollTop / this.#height));
    if (top < (this.#source?.fixed.length ?? 0)) return top;
    if (this.#source?.inTime === false) return top;
    const p = this.#place(lowerBound(this.#starts, this.#host.window()[0]));
    return p < this.#total && p * this.#height < scrollTop + clientHeight ? Math.max(top, p) : top;
  }

  /** Picks the row after, or before, the one selected; with none selected, the first from tick `at`
   * or from the window's start on, or the last before it. Whether there is one. */
  async step(by: 1 | -1, at: number | null = null): Promise<boolean> {
    const source = this.#source;
    if (!source || source.stand || this.#starts.length === 0) return false;
    const first = () => (source.inTime ? lowerBound(this.#starts, at ?? this.#host.window()[0]) : 0);
    const from = this.#selected ?? first() - (by > 0 ? 1 : 0);
    const i = from + by;
    if (i < 0 || i >= this.#starts.length) return true;
    const page = this.#rows.get(i) ? null : await source.rows(i, i + 1);
    if (source !== this.#source) return true;
    const row = this.#rows.get(i) ?? page?.rows[0];
    if (!row) return true;
    if (i >= this.#from && i < this.#to) {
      this.#active = this.#place(i);
      this.#scrollTo(this.#active, false);
    }
    this.#pick(row, String(i));
    return true;
  }

  focus(): void {
    (this.#source?.field ?? (this.#scroll.hidden ? this.el.querySelector<HTMLElement>("button:not([hidden])") : this.#scroll))?.focus({ preventScroll: true });
  }

  // Copying --------------------------------------------------------------------------------------

  #say(words: string): void {
    this.#said.textContent = words;
    clearTimeout(this.#sayTimer);
    this.#sayTimer = window.setTimeout(() => (this.#said.textContent = ""), COPIED_MS);
  }

  async #copyRows(): Promise<void> {
    const got = await this.#source?.copied(this.#from, this.#to);
    if (!got) return;
    this.#host.copy(got.text);
    this.#say(got.says);
  }

  async #saveRows(): Promise<void> {
    const name = this.#source?.file;
    const got = await this.#source?.copied(this.#from, this.#to);
    if (!got || !name) return;
    download(this.el, name, new Blob([got.text], { type: "text/plain" }));
    this.#say(`Saved ${name}`);
  }
}

function plain(mark: IconName, words: string, key: string, press: () => void): HTMLButtonElement {
  const b = el("button", "plain");
  b.type = "button";
  b.dataset.key = key;
  b.setAttribute("aria-label", words);
  b.title = words;
  b.append(icon(mark), el("span", null, words));
  b.addEventListener("click", press);
  return b;
}
