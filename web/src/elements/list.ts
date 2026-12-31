// The list in the shelf over a view's foot: one for errors, a decoder's items, its text, the notes
// and what a find found, told what its rows are by a source (lists.ts), and the place of what lists
// its rows itself, as A to B does (measure-list.ts).
// It holds where every row starts and ends, and reads the rows themselves only as they come on
// screen: the window's own rows are a slice of the whole list's, so following the window asks the
// decode nothing. Of a list too long for that it holds a part, the rows around those in sight, and
// asks for the next as it is scrolled (long.ts, reel.ts).
//
// A row is known by a number: its place among all rows where the list has them all, else the one the
// reel gives it, which it keeps from part to part.

import type { ListNear, RowsRead, TraceStretch } from "../decode/protocol.ts";
import type { PairsAsk, TotalsRead } from "../pairs.ts";
import { lowerBound } from "../search.ts";
import { isAbort } from "../source.ts";
import { BESIDE_CSS, BesideRows, FIGURED, type Beside, type BesideRow } from "./beside.ts";
import { download, el, held } from "./dom.ts";
import { Column, Totals, type Figured } from "./figured.ts";
import { byFinger, FINGER_PX } from "./finger.ts";
import { icon, iconButton, type IconName } from "./icons.ts";
import type { Long } from "./long.ts";
import { HIGHEST, Reel } from "./reel.ts";
import { asksForMenu, placeAt, type Point } from "./menu.ts";
import { eitherSide, of as saidOf, tr, trN, trParts } from "../tr.ts";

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
/** How many times N or P asks for a row whose list is read again before it answers. */
const TRIES = 4;
/** How long a long list rests before its bar goes to where in it the reader is, ms. */
const RESTS_MS = 200;
/** The most rows in sight that are asked for while none are. */
const FEW = 20;
/** The most text of a long list that is copied, characters: the clipboard holds little more. */
const COPIED_AT_MOST = 64 << 20;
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
  /** Its words with a channel's whole name, where they have a shorter one. */
  readonly whole?: string;
  /** Not decoded yet: it says about when it is. */
  readonly waits?: boolean;
  /** Marked on its track. */
  readonly marked: boolean;
  /** Its mark in the colour of an error, where that isn't an error's. */
  readonly fault?: boolean;
  /** The row as assistive tech says it. */
  readonly said: string;
  readonly start: number;
  readonly end: number;
  /** Selects what it is of; over once that is selected, or won't be. */
  pick(): unknown;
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
  /** The rows listed are only the first of those it counts, and what they come to is of them all. */
  readonly partly?: boolean;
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
  /** Whether chips may come after its first rows have. */
  readonly grouped: boolean;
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
  /** What a channel's total over its rows is over: `rows` gives them, two ticks each, or null while they
   * are still to come; or what it lists only some of. Undefined while that isn't known yet, and null
   * where they add up to nothing. */
  summed(rows: () => Float64Array | null): Float64Array | PairsAsk | null | undefined;
  /** The channel beside its rows is `of`, and the figure there its total; null for any other. */
  totalled(of: Figured | null): void;
  /** What stands in place of the rows, or where it lists none. */
  readonly stand: HTMLElement | null;
  readonly empty: string;
  /** Whether `read` gives the rows of the window it is asked for alone. */
  readonly byWindow: boolean;
  /** What it says of its rows where `read` gave only a part of them, which are too many. The rows it
   * is asked for are by their places in that part. */
  readonly long: Long | null;
  /** Where what is selected starts, where one of its rows may be of that. */
  readonly picked: number | null;
  /** Where each row starts, in order, then where each ends; null where there is none to list yet.
   * `within` is the window, where only its rows are asked for. Of too many it gives those around
   * `near`, the first of `seen` in sight. */
  read(within: readonly [number, number] | null, near: ListNear, seen: number): Promise<Float64Array | null>;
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
  /** A time known to `within` ticks. */
  about(tick: number, within: number): string;
  /** Gives the focus back to the plot. */
  back(): void;
  shut(): void;
  /** Runs `then` once a note being written is let go. */
  leaving(then: () => void): void;
  copy(text: string | Promise<string>): void;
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
.shelf .plain[aria-pressed=true], .list .sq[aria-pressed=true], .list .seg button[aria-pressed=true] { background: var(--ink, CanvasText); color: var(--page, Canvas); }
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
.list .chip { display: inline-flex; align-items: center; gap: 6px; height: 24px; min-height: 0; padding: 0 9px; border: 1px solid var(--rule, GrayText); border-radius: 20px;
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
.list :is(.count, .chip, .sum) b { font: 500 12.5px var(--font-figures, inherit); font-variant-numeric: tabular-nums; }
.list :is(.count, .sum) b { color: var(--ink, CanvasText); }
.list .tallied { display: contents; }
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
/* Its right edge is that of the figures under it. */
.list .figured { flex: none; margin: 0 ${GAP}px 0 auto; color: var(--ink-2, GrayText); font-size: 12.5px; line-height: ${FIGURED}px; text-align: right; white-space: nowrap; }
.list > .figured { width: calc(var(--beside) + ${LEFT - GAP}px); margin: 0; }
.list:not(.traced) .figured { display: none; }
@media (pointer: coarse) { .list .row { height: ${FINGER_PX}px; } .list .astext .row { height: ${ROW}px; } }
.list .row:hover, .list .row.active { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.list .row .ic { width: 14px; height: 14px; color: var(--ink-2, GrayText); }
.list .row.fault > .ic { color: var(--fault-ink, var(--attention-ink, CanvasText)); }
.list .row .time { color: var(--ink-2, GrayText); font-size: 12.5px; }
.list .row .words { overflow: hidden; text-overflow: ellipsis; font-size: 13px; }
.list .row .kind { color: var(--ink-2, GrayText); margin-right: 8px; }
.list .row .mark { color: var(--attention-ink, CanvasText); font-weight: 600; margin-left: 6px; }
.list .row.waits { cursor: default; background: none; }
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
/* With no room to spare it takes none, the space beside it included: the kinds read whole. */
.narrow .list .l1 .gap { margin-left: -6px; }
.shelf.narrow .sq { width: 40px; height: 40px; }
.narrow .list .field { flex: 1 1 auto; }
/* What narrows the list has a line of its own there, which scrolls. The buttons' line stays one,
   whatever is said beside them: that takes two short ones, and drops the words that find no room. */
.narrow .list .l2 { display: grid; grid-template-columns: minmax(min-content, 1fr) minmax(0, auto) repeat(4, auto); gap: 0; padding: 0 4px 0 14px; }
.narrow .list .l2 > *, .narrow .list :is(.count, .left > .said) { grid-row: 2; }
.narrow .list .left { display: contents; }
.narrow .list .chips { grid-area: 1 / 1 / 2 / -1; flex-wrap: nowrap; overflow: auto hidden; scrollbar-width: none; }
.narrow .list .left > :is(.chips, .said) { contain: inline-size; }
.narrow .list :is(.count, .left > .said) { grid-column: 1; line-height: 16px; }
.narrow .list .count { row-gap: 0; }
.narrow .list .count:not(:has(.meter)), .narrow .list .tallied { flex-wrap: wrap; }
.narrow .list .tallied { display: flex; gap: 0 6px; min-width: min-content; max-height: 32px; overflow: hidden; }
.narrow .list .tallied:has(~ .link) { max-height: 16px; }
.narrow .list .left > .said { max-height: 32px; white-space: normal; overflow-wrap: anywhere; }
/* Why some may be missing has no such bound: it is read whole. */
.narrow .list .count > .said { flex: 1 0 100%; contain: inline-size; white-space: normal; }
.narrow .list .count:has(~ .said:not(:empty)) { visibility: hidden; }
.narrow .list .so-far { display: none; }
.narrow .list .meter { flex: 0 1 72px; width: auto; min-width: 0; }
.narrow .list .said { flex: none; }
.narrow .list .chip { flex: none; height: 34px; }
.narrow .list span.chip .expects { min-width: 38px; justify-content: center; }
.narrow .list .seg button, .shelf.narrow .plain { height: 36px; }
.narrow .list .plain > span { display: none; }
.narrow .list .l2 .plain { height: 40px; border-color: transparent; }
.narrow .list .row { height: ${TALL_ROW}px; grid-template: "icon time value" 22px "icon words trace" 1fr / 18px minmax(0, 1fr) auto; gap: 0 8px; padding-block: 4px; }
.narrow .list .row > .ic { grid-area: icon; }
.narrow .list .row > .time { grid-area: time; }
.narrow .list .row > .words { grid-area: words; font-size: 14px; }
.narrow .list.traced .row { grid-template-columns: ${MARK}px minmax(0, 1fr) ${TALL_TRACE}px; padding-right: 10px; }
.narrow .list .row > .value { grid-area: value; }
.narrow .list > .figured { width: auto; margin: 0 10px 0 14px; }
.list .figured .sum { float: left; }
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
  /** The chip chosen, and where it is among the others. */
  #chosen = "";
  readonly #count = el("div", "count");
  readonly #more = el("button", "link", tr("Show all"));
  readonly #halt = el("button", "link");
  readonly #said = el("span", "said");
  readonly #scroll = el("div", "rows");
  readonly #spacer = el("div", "spacer");
  readonly #instead = el("div", "stand");
  readonly #none = el("div", "none");
  /** Where each row starts, then where each ends; and the rows listed of them: all, or those the
   * window meets. */
  #spans: Float64Array = NONE;
  #from = 0;
  #to = 0;
  #windowed = false;
  #at: readonly [number, number] = [0, 0];
  /** What the source says of rows that are too many; and where they stand, as rows of any list do. */
  #long: Long | null = null;
  readonly #reel = new Reel();
  /** What is to be in sight once the part that has it is there; and what waits for that. */
  #goal: { readonly near: ListNear; came(there: boolean): void } | null = null;
  /** Where the first row in sight stood when more were asked for last. */
  #wanted = NaN;
  /** A part of its rows came, and it has yet to go to where it is to stand among them. */
  #unplaced = false;
  #resting = 0;
  /** All rows being read for a file, and how far, where that takes long. */
  #whole: { readonly to: "copy" | "save"; readonly stop: AbortController; share: number | null } | null = null;
  /** The rows read, by their numbers, and the pages asked for. */
  #rows = new Map<number, Row>();
  /** Those of them that were read of the list before: they stand until the list's own come. */
  #before = new Set<number>();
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
  /** The pick of a row whose item is not the one selected yet. */
  #picking: object | null = null;
  #narrow = false;
  #refreshedAt = -Infinity;
  #timer = 0;
  #sayTimer = 0;
  readonly #beside: BesideRows;
  /** The figure over each row, undefined until the source is told of it; and what it comes to over
   * them all. */
  #figured: Figured | null | undefined = undefined;
  readonly #totals: Totals;
  /** The rows listed, two ticks each, and what they were made of. */
  #listed: { readonly of: Float64Array; readonly from: number; readonly to: number; readonly spans: Float64Array } | null = null;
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
    this.#kinds.setAttribute("aria-label", tr("Kinds listed"));
    this.#kinds.setAttribute("part", "list-kinds");
    this.#kinds.addEventListener("change", () => {
      this.#source?.kinds?.take(this.#kinds.value);
      this.reload(true);
    });
    this.#orders.dataset.key = "order";
    this.#orders.setAttribute("aria-label", tr("Order of the rows"));
    this.#orders.addEventListener("change", () => this.#source?.order?.take(this.#orders.value));
    this.#order.append(icon("order"), this.#orders);
    this.#asText = plain("text", tr("As text"), "as-text", () => {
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
    this.#seg.setAttribute("aria-label", tr("Rows listed"));
    this.#seg.append(span("all", tr("all"), false), span("window", tr("this window"), true));
    this.#setUp = plain("sliders", tr("Set up"), "set-up", () => this.#source?.setUp?.(() => (this.#setUp.isConnected ? this.#setUp : null)));
    this.#copy = iconButton("copy", tr("Copy the rows"), "copy", () => void this.#output("copy"));
    this.#save = iconButton("save", tr("Download the rows"), "save", () => void this.#output("save"));
    this.#l1.append(this.#what, this.#field, this.#kinds, this.#asText, el("span", "gap"), this.#seg, this.#order, this.#setUp, this.#copy, this.#save, iconButton("close", tr("Shut the list"), "shut", () => host.shut()));
    const left = this.#left;
    this.#said.setAttribute("role", "status");
    this.#more.type = "button";
    this.#more.dataset.key = "show-all";
    this.#more.addEventListener("click", () => this.#showAll());
    this.#halt.type = "button";
    this.#halt.dataset.key = "halt";
    this.#halt.addEventListener("click", () => this.#halting?.press());
    left.append(this.#chips, this.#count, this.#said);
    this.#beside = new BesideRows(() => this.#later(), () => this.#besides(), (e) => host.fail(e));
    this.#totals = new Totals(() => this.#source && this.#renderCount(this.#source), (e) => host.fail(e));
    this.#l2.append(left, this.#beside.el);
    this.#scroll.tabIndex = 0;
    this.#scroll.setAttribute("role", "listbox");
    this.#scroll.setAttribute("part", "list-rows");
    this.#scroll.append(this.#spacer);
    this.#scroll.addEventListener("scroll", () => this.#scrolled(), { passive: true });
    asksForMenu(this.#scroll, (at, e) => this.#menuOf(at, e));
    for (const from of [this.#scroll, this.#field]) from.addEventListener("keydown", (e) => this.#key(e));
    this.#none.setAttribute("role", "status");
    this.el.append(this.#l1, this.#over, this.#l2, this.#below, this.#beside.figured, this.#none, this.#scroll, this.#instead);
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
    if (this.#long) return this.#long.marks;
    return this.#source.inTime ? this.#starts : (this.#sorted ??= this.#starts.slice().sort());
  }

  #starts: Float64Array = NONE;
  /** They in order of time, where the rows are in another, once that is asked for. */
  #sorted: Float64Array | null = null;

  /** What stops what is being read for it, or has that go on. */
  get #halting(): ListSource["halt"] {
    return this.#source?.halt ?? this.#totals.halt;
  }

  /** Stops what is being read for it, if anything is: whether that was so. */
  halt(): boolean {
    const halt = this.#halting;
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
    this.#whole?.stop.abort();
    this.#reaches(false);
    [this.#aim, this.#aimedUntil] = [null, 0];
    this.#rows.clear();
    this.#before.clear();
    this.#asked.clear();
    this.#windowed = false;
    this.#active = this.#selected = null;
    this.#stretch = null;
    this.#beside.clear();
    this.#figured = undefined;
    this.#totals.letGo();
    this.#said.textContent = "";
    this.#hold(NONE, null);
    this.#host.marked();
    if (!source) return;
    this.el.setAttribute("aria-label", source.name);
    this.#scroll.setAttribute("aria-label", tr("{name}: rows", { name: source.name }));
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
    more.textContent = on ? tr("window") : tr("this window");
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
    const text = this.#source?.asText?.on;
    return this.#narrow && !text ? TALL_ROW : byFinger() && !text ? FINGER_PX : ROW;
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
    const { figured } = this.#beside;
    const own = figured.parentElement === this.el ? [figured] : [];
    const over = [this.#l1, this.#over, this.#l2, this.#below, ...own].reduce((h, e) => h + e.offsetHeight, 0);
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

  /** The view shapes the recording otherwise: what stands beside the rows is read again. */
  reshaped(): void {
    if (this.#source) this.#later();
  }

  /** What the rows say changed with the decode: all are read again, wherever they stand. */
  changed(): void {
    this.#afresh = this.#seq + 1;
    this.reload();
  }

  /** What is to be the first in sight, for a list that is too long to have all its rows. */
  #near(fresh: boolean): ListNear {
    if (this.#goal) return this.#goal.near;
    const [start] = this.#host.window();
    if (!this.#answered) return { time: this.#aim?.start ?? this.#source!.picked ?? start };
    const { base, end, top } = this.#reel;
    // Where it isn't decoded the counts say where it is.
    if (!fresh && this.#long && (top < base || top >= end)) return { row: Math.floor(this.#reel.before(top)) };
    return { time: this.#top()?.start ?? start };
  }

  async #load(): Promise<void> {
    const source = this.#source;
    if (!source) return;
    this.#refreshedAt = performance.now();
    const seq = ++this.#seq;
    let spans: Float64Array | null;
    try {
      const near = this.#near(seq >= this.#afresh);
      spans = await source.read(this.#windowed ? this.#host.window() : null, near, Math.ceil(this.#reel.shown) || FEW);
    } catch (e) {
      // What was read of a decoder that is gone, or decodes otherwise by now, nobody waits for.
      if (source === this.#source && seq === this.#seq && !isAbort(e)) this.#host.fail(e);
      return;
    }
    if (source !== this.#source || seq !== this.#seq) return;
    // It had nothing to say yet: the first it says shows at once.
    if (spans === null) this.#refreshedAt = -REFRESH_MS;
    const now = spans ?? NONE;
    const { long } = source;
    const again = seq >= this.#afresh;
    if (again) this.#afresh = Infinity;
    if (this.#answered && !again && now.length > 0 && (long || this.#long)) {
      this.#turn(now, long);
      this.#host.marked();
      await this.#select();
      if (source !== this.#source) return;
      this.render();
      this.#reaches(true);
      if (long?.more) this.reload();
      return;
    }
    const grew = this.#answered && !again && !long && !this.#long && grewFrom(this.#spans, now);
    const aimed = performance.now() < this.#aimedUntil && this.#scroll.scrollTop === this.#put;
    const first = this.#spans.length === 0;
    if (!grew) {
      if (this.#answered && !aimed) this.#aim = this.#top();
      this.#gen++;
      this.#asked.clear();
      this.#beside.clear();
      this.#selected = this.#active = null;
      if (long || this.#long) this.#rows.clear();
      else for (const i of this.#rows.keys()) if (i >= now.length / 2) this.#rows.delete(i);
      this.#before = new Set(this.#rows.keys());
    } else if (now.length > this.#spans.length) this.#asked.delete(Math.floor(this.#spans.length / 2 / PAGE));
    this.#hold(now, long);
    this.#host.marked();
    // One that is selected may be among those that came.
    if (!grew || this.#selected === null) await this.#select();
    if (source !== this.#source) return;
    this.#answered ||= spans !== null;
    if (now.length === 0) this.#aimedUntil = Infinity;
    else if (!grew || first) this.#aimedUntil = performance.now() + AIMED_MS;
    this.render();
    if (this.#answered && (!grew || aimed)) this.#toAim();
    if (spans !== null) this.#reaches(true);
    if (long?.more) this.reload();
  }

  /** Takes `spans` as the rows there are: a part of them where they are `long`. */
  #hold(spans: Float64Array, long: Long | null): void {
    this.#spans = spans;
    this.#starts = spans.subarray(0, spans.length / 2);
    this.#sorted = null;
    this.#long = long;
    [this.#wanted, this.#unplaced] = [NaN, long !== null];
    if (long) this.#reel.take(long.part, null);
    this.#slice();
  }

  /** Takes another part of the rows it has, or all of them: those of the part before that are in it
   * keep their numbers, and what is in sight stays there. */
  #turn(spans: Float64Array, long: Long | null): void {
    const reel = this.#reel;
    const n = spans.length / 2;
    const [had, now] = [this.#spans, spans.subarray(0, n)];
    const [was, { base, end }] = [this.#starts, reel];
    // By one that both have, the nearest to the first in sight.
    const at = Math.max(0, Math.min(was.length - 1, Math.floor(reel.top) - base));
    const tick = Math.max(now[0], Math.min(now[n - 1], was[at]));
    const [i, j] = [lowerBound(now, tick), lowerBound(was, tick)];
    const kept = was[j] === now[i] ? j - i : null;
    const part = long?.part ?? { length: n, before: 0, counted: n, after: 0, exact: true };
    if (reel.take(part, kept)) {
      for (const u of this.#rows.keys()) {
        const [to, from] = [u - reel.base, u - base];
        const same = to >= 0 && to < n && from >= 0 && from < was.length && spans[to] === had[from] && spans[n + to] === had[was.length + from];
        if (!same) this.#rows.delete(u);
      }
    } else {
      const to = (u: number | null) => (u === null || kept === null ? null : u - base - kept + reel.base);
      [this.#selected, this.#active] = [to(this.#selected), to(this.#active)];
      this.#rows.clear();
      this.#clearRows();
    }
    this.#gen++;
    this.#asked.clear();
    [this.#spans, this.#starts, this.#sorted, this.#long] = [spans, now, null, long];
    this.#slice();
    // What is in sight may still be in none of it, where the counts led another way.
    if (reel.base !== base || reel.end !== end) this.#wanted = NaN;
  }

  /** Has the part of a long list that `near` is in: whether that came, or another was sought. */
  #reach(near: ListNear): Promise<boolean> {
    this.#reaches(false);
    return new Promise((came) => {
      this.#goal = { near, came };
      void this.#load();
    });
  }

  #reaches(there: boolean): void {
    const goal = this.#goal;
    this.#goal = null;
    goal?.came(there);
  }

  /** Asks for the rows after those there are, or before them, as what is in sight nears their end. */
  #want(): void {
    const { wants, top, shown } = this.#reel;
    if (!wants || this.#unplaced || Math.abs(top - this.#wanted) < Math.max(1, shown / 2)) return;
    this.#wanted = top;
    this.reload();
  }

  /** The rows listed: all, or those the window meets. */
  #slice(): void {
    const n = this.#starts.length;
    this.#at = this.#host.window();
    [this.#from, this.#to] = [0, n];
    // A part has the window's alone where they are asked for.
    if (this.#long) return;
    if (this.#windowed) {
      const [start, end] = this.#at;
      this.#to = lowerBound(this.#starts, end);
      let from = lowerBound(this.#starts, start);
      // A row may start before the window and reach in: a long one before short ones, too.
      for (let i = from - 1; i >= Math.max(0, from - REACH); i--) if (this.#spans[n + i] > start) from = i;
      this.#from = Math.min(from, this.#to);
    }
    const length = this.#total;
    this.#reel.take({ length, before: 0, counted: length, after: 0, exact: true }, null);
  }

  /** The number of the first row that starts at `tick` or after it, among those there are. */
  #find(tick: number): number {
    return this.#first + lowerBound(this.#starts, tick);
  }

  /** The number of the first row there is. */
  get #first(): number {
    return this.#long ? this.#reel.base : 0;
  }

  /** Has the row at place `top` the first in sight, as far as the list goes. */
  #stand(top: number): void {
    this.#scroll.scrollTop = this.#reel.to(top);
    this.#reel.is(this.#scroll.scrollTop);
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
    this.#size();
    if (at) this.#stand(this.#place(this.#find(at.start)));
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
      if (byWindow) {
        this.#afresh = this.#seq + 1;
        return void this.#load();
      }
      const at = this.#top();
      this.#slice();
      this.#size();
      if (at) this.#stand(this.#place(this.#find(at.start)) + at.off);
      this.render();
    }, byWindow ? STILL_MS : REFRESH_MS);
  }

  /** The first row on screen: when it starts, about where it isn't there, and how much of it is
   * scrolled away, of its height. */
  #top(): { readonly start: number; readonly off: number } | null {
    const { top } = this.#reel;
    const p = Math.floor(top);
    // In another order than that of time a row is known by its place alone.
    if (this.#source?.inTime === false) return { start: p, off: top - p };
    if (this.#long) {
      const start = this.#starts[p - this.#reel.base];
      return start === undefined ? { start: Math.floor(this.#long.when(this.#reel.before(p))[0]), off: 0 } : { start, off: top - p };
    }
    const start = this.#starts[this.#index(p)];
    return p < (this.#source?.fixed.length ?? 0) || start === undefined ? null : { start, off: top - p };
  }

  /** The number of the row at place `p` among those listed, and back: a long list's are the same. */
  #index(p: number): number {
    return this.#long ? p : p - (this.#source?.fixed.length ?? 0) + this.#from;
  }

  #place(i: number): number {
    if (this.#long) return i;
    return Math.max(this.#from, Math.min(this.#to, i)) - this.#from + (this.#source?.fixed.length ?? 0);
  }

  get #total(): number {
    return (this.#source?.fixed.length ?? 0) + this.#to - this.#from;
  }

  /** The places there are rows at, from the first to one past the last, as far as the counts know. */
  get #places(): readonly [number, number] {
    return this.#long ? [Math.round(this.#reel.least), Math.round(this.#reel.most)] : [0, this.#total];
  }

  /** The place of what is selected among its rows, and how many they are, where that is known. */
  get place(): readonly [number, number] | null {
    if (this.#selected === null || this.#starts.length === 0 || this.#long?.part.exact === false) return null;
    return [this.#selected + 1, this.#long ? this.#reel.total : this.#starts.length];
  }

  /** Whether what is selected is one of its rows. */
  get holds(): boolean {
    return this.#selected !== null && this.#starts.length > 0;
  }

  /** Another item is selected, by no row of this list: it has no place until it is found here. */
  leaves(): void {
    if (this.#picking) this.#picking = null;
    else this.#selected = null;
  }

  /** Stands at the first row that starts at `tick` or after it. */
  aim(tick: number): void {
    [this.#aim, this.#aimedUntil] = [{ start: tick, off: 0 }, performance.now() + AIMED_MS];
    // Its first read may be out already, for another time.
    if (!this.#answered) void this.#load();
    else if (this.#long?.has(tick) === false) void this.#reach({ time: tick }).then((there) => there && this.#toAim());
    else this.#toAim();
  }

  /** Puts the list where it stood, or as it opens, at the time one is looking at: at the row of what
   * is selected, else at the first that starts in the window, the one before it over it. */
  #toAim(): void {
    const aim = this.#aim;
    const inTime = this.#source?.inTime !== false;
    this.#unplaced = false;
    if (aim) this.#stand((inTime ? this.#place(this.#find(aim.start)) : aim.start) + aim.off);
    else if (this.#selected !== null) this.#scrollTo(this.#place(this.#selected), true);
    else if (!inTime) this.#stand(0);
    else this.#stand(this.#place(this.#find(this.#host.window()[0])) - 1);
    this.#put = this.#scroll.scrollTop;
    this.#draw();
  }

  #scrollTo(p: number, middle: boolean): void {
    const { top, shown } = this.#reel;
    if (middle) this.#stand(p - Math.max(0, shown - 1) / 2);
    else if (p < top) this.#stand(p);
    else if (p + 1 > top + shown) this.#stand(p + 1 - shown);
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
    const was = this.#reel.top;
    let put: number | null = null;
    const bring = async (): Promise<void> => {
      await this.#select();
      const picked = this.#source?.picked ?? null;
      if (this.#selected === null && picked !== null && this.#long?.has(picked) === false) await this.#reach({ time: picked });
      if (this.#selected === null || s.clientHeight === 0) return;
      this.#scrollTo(this.#place(this.#selected), false);
      put = s.scrollTop;
      this.#draw();
    };
    void bring();
    return () => {
      if (s.scrollTop !== put) return;
      this.#stand(was);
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
    // The row picked stands: what is selected until its item is, is the one before.
    if (!source || (this.#picking && this.#selected !== null)) return;
    const seq = ++this.#selecting;
    try {
      const row = await source.selected();
      if (source !== this.#source || seq !== this.#selecting) return;
      this.#selected = row === null ? null : this.#first + row;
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
    // Of rows that are being read again, as of another kind, there is no telling yet.
    const none = stand === null && this.#answered && this.#total === 0 && this.#afresh === Infinity;
    this.#instead.hidden = stand === null;
    this.#scroll.hidden = stand !== null || none;
    this.#none.hidden = !none;
    this.#scroll.classList.toggle("astext", s.asText?.on === true);
    if (stand && this.#instead.firstChild !== stand) this.#instead.replaceChildren(stand);
    else if (!stand && this.#instead.firstChild) this.#instead.replaceChildren();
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
      const says = JSON.stringify(options);
      if (this.#orders.dataset.says !== says) {
        this.#orders.dataset.says = says;
        this.#orders.replaceChildren(...options.map(([v, words]) => new Option(words, v)));
      }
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
    for (const [b, to, does, stops] of [[this.#copy, "copy", tr("Copy the rows"), tr("Stop copying")], [this.#save, "save", tr("Download the rows"), tr("Stop saving")]] as const) {
      const on = this.#whole?.to === to;
      if (b.ariaPressed === (on ? "true" : null)) continue;
      b.ariaPressed = on ? "true" : null;
      b.title = on ? stops : does;
      b.setAttribute("aria-label", b.title);
    }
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
      const { style, dataset } = chip as HTMLElement;
      const { width } = chip.getBoundingClientRect();
      const widest = c.holds ? Math.max(Number(dataset.widest ?? 0), width) : width;
      // Room for a figure still to change lies beside the chip, which is as wide as what it says.
      style.marginRight = widest > width ? `${widest - width}px` : "";
      dataset.widest = String(widest);
    });
    this.#chips.hidden = chips.length === 0;
    // Chips take the room beside the chooser, as a phone's buttons do, and none that comes late moves
    // the rows.
    const own = this.#narrow || s.grouped || chips.length > 0;
    const { figured } = this.#beside;
    if ((figured.parentElement === this.el) !== own) own ? this.#none.before(figured) : this.#left.append(figured);
    this.#chosenInSight(chips);
    this.#renderCount(s);
  }

  /** Brings the chip chosen in where the chips scroll, as it's chosen and as others put it somewhere else. */
  #chosenInSight(chips: readonly Chip[]): void {
    const at = chips.findIndex((c) => c.on && c.figure === undefined);
    const chip = this.#chips.children[at] as HTMLElement | undefined;
    const left = chip?.offsetLeft ?? 0;
    const is = chip ? `${chips[at].says} ${left}` : "";
    if (is === this.#chosen) return;
    this.#chosen = is;
    if (!chip) return;
    const box = this.#chips;
    const from = left - box.offsetLeft;
    box.scrollLeft = Math.min(from, Math.max(box.scrollLeft, from + chip.offsetWidth - box.clientWidth));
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
    const title = on ? tr("You expect these: {what}. Press to count them as errors again.", { what: c.says }) : tr("Expect these: {what}. They are no errors then.", { what: c.says });
    const expects = press("expects", "expects", title, [icon("expected")], () => this.#source?.chips[i]?.expects?.press());
    expects.setAttribute("aria-label", tr("Expect these: {what}", { what: c.says }));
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
    const long = this.#long;
    const all = Math.max(s.count ?? 0, long ? 0 : this.#starts.length);
    const { tally } = s;
    const sum = this.#sum(s);
    const inLine = sum !== null && !this.#narrow;
    const halt = this.#halting;
    const narrowed = tally ? tally.narrowed !== null : s.chips.some((c) => c.on && c.figure === undefined);
    const shown = long ? this.#reel.total : this.#to - this.#from;
    const done = this.#whole?.share ?? s.done ?? this.#totals.part;
    const says = JSON.stringify([this.#windowed, narrowed, all, shown, long?.counts, done, s.done, s.says, s.stand === null, s.fixed.length > 0, this.#answered, tally, halt?.stopped, sum, inLine]);
    if (this.#count.dataset.says === says) return;
    this.#count.dataset.says = says;
    const words: (Node | string)[] = [];
    const parts: (Node | string)[] = [];
    // A comma has no room before it.
    const room = inLine ? "" : " ";
    const inWindow = () => el("span", null, ` ${tr("in this window")}${room}`);
    const around = (figure: Node, [before, after]: readonly string[], end = "") => [before, figure, after + end].filter((part) => part !== "");
    const ofAll = (figure: Node, end?: string) => around(figure, eitherSide(trParts("{n} of {all}"), "n", { all: n(all) }), end);
    const allOf = (figure: Node) => around(figure, eitherSide(trParts("all {n}"), "n"));
    const soFar = (figure: readonly (Node | string)[]) => {
      const [before, after] = eitherSide(trParts("{n} so far"), "n");
      return [before, ...figure, el("span", "so-far", `${after} `)].filter((part) => part !== "");
    };
    if (tally) {
      const { lead, n: count, tail } = tally;
      words.push(lead, el("b", null, n(count)));
      if (tail) words.push(el("span", s.done === null ? null : "so-far", tail + room));
      if (narrowed) parts.push(this.#more);
    } else if (long) {
      // Of rows counted with others, or of a window's of them all, it says what is known.
      const figure = el("b", null, n(shown));
      const count = long.counts === "bytes" ? around(figure, trN(shown, "{n} bytes", { n: "{n}" }).split("{n}")) : [figure];
      if (this.#windowed) words.push(...(long.counts === "rows" && all > shown ? ofAll(figure) : long.counts ? count : [tr("rows")]), inWindow());
      else if (long.counts) words.push(...(s.done !== null ? soFar(count) : long.counts === "rows" ? allOf(figure) : count));
      if (this.#windowed) parts.push(this.#more);
      // Where only a time or a channel was found, those rows say it all.
    } else if (s.stand === null && (this.#answered || (s.count !== null && !this.#windowed)) && !(all === 0 && s.fixed.length > 0)) {
      if (this.#windowed) {
        const b = el("b", null);
        b.append(held(n(shown), [n(all)]));
        words.push(...ofAll(b), inWindow());
      } else if (narrowed) words.push(...ofAll(el("b", null, n(shown)), room));
      else if (s.done !== null) words.push(...soFar([el("b", null, n(all))]));
      else words.push(...allOf(el("b", null, n(all))));
      if (this.#windowed || narrowed) parts.push(this.#more);
    }
    // A phone's count has no room for the sum, which has the line of the figure's name there.
    const { figured } = this.#beside;
    figured.querySelector(".sum")?.remove();
    if (sum && !inLine) figured.prepend(this.#sumSaid(sum));
    if (words.length > 0) {
      if (inLine) {
        const before = el("span", null);
        before.append(words.pop()!, ", ");
        words.push(before, this.#sumSaid(sum));
      }
      const said = el("span", "tallied");
      said.append(...words);
      parts.unshift(said);
    }
    if (done !== null) {
      const meter = el("span", "meter");
      meter.style.setProperty("--done", `${done * 100}%`);
      const percent = Math.floor(done * 100);
      parts.push(meter, halt?.stopped ? tr("stopped at {percent} %", { percent }) : `${percent} %`);
    }
    if (halt) {
      const press = halt.stopped ? tr("Read on") : tr("Stop");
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

  /** The rows listed, two ticks each; null until they are read. */
  #spansListed(): Float64Array | null {
    if (!this.#answered) return null;
    const [of, from, to, n] = [this.#spans, this.#from, this.#to, this.#starts.length];
    const was = this.#listed;
    if (was?.of === of && was.from === from && was.to === to) return was.spans;
    const spans = Float64Array.from({ length: 2 * (to - from) }, (_, i) => of[from + (i >> 1) + (i & 1) * n]);
    this.#listed = { of, from, to, spans };
    return spans;
  }

  /** Has the channel beside the rows added up over them, where the figure there is its total. Whether
   * it is. */
  #addUp(): boolean {
    const [s, f] = [this.#source, this.#figured];
    const over = s && f?.orders && !s.asText?.on ? s.summed(() => this.#spansListed()) : null;
    if (over) this.#totals.take(f!, over);
    else this.#totals.letGo();
    return over !== null;
  }

  /** What the rows come to together, once all of it is read: null where that can't be, or they add up
   * to nothing. */
  total(): Promise<TotalsRead | null> {
    this.#addUp();
    return this.#totals.whole();
  }

  /** The same as it is said: how it reads, and what it is of. */
  #sum(s: ListSource): { readonly says: string; readonly title: string; readonly all: boolean } | null {
    if (!this.#addUp()) return null;
    const { says, why } = this.#totals.sum ?? { says: "\u2026", why: null };
    const { word, name } = this.#figured!;
    return { says, title: why ?? tr("The {figure} of {name} over each, added up", { figure: saidOf(word), name }), all: s.tally?.partly === true };
  }

  #sumSaid({ says, title, all }: { readonly says: string; readonly title: string; readonly all: boolean }): HTMLElement {
    const sum = el("span", "sum");
    const b = el("b", null);
    b.append(held(says, [this.#beside.widestTotal]));
    b.title = title;
    const [before, after] = all ? eitherSide(trParts("{sum} in all"), "sum") : ["", ""];
    sum.append(before, b, `${after} `);
    return sum;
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
    const outside = this.#windowed && n > 0 && s.done === null;
    const says = outside ? trN(n, "None in this window, {n} in the whole recording.", { n: n.toLocaleString("en-US") }) : s.empty;
    if (this.#none.dataset.says === says) return;
    this.#none.dataset.says = says;
    this.#none.replaceChildren(says);
    if (!outside) return;
    const show = el("button", "link", tr("Show them"));
    show.type = "button";
    show.addEventListener("click", () => this.#showAll());
    this.#none.append(" ", show);
  }

  /** The rows' room: that of as many as there will be, before they are read. */
  #size(): void {
    const reel = this.#reel;
    reel.size(this.#height, this.#scroll.clientHeight);
    const rows = Math.max(this.#total, this.#source?.count ?? 0);
    const height = `${this.#answered ? reel.room : Math.min(HIGHEST, rows * this.#height)}px`;
    if (this.#spacer.style.height === height) return;
    const { top } = reel;
    this.#spacer.style.height = height;
    // In a room of another height the bar says the same place elsewhere.
    if (this.#long && this.#answered && this.#scroll.clientHeight > 0) this.#stand(top);
  }

  /** The places on screen, from the first to one past the last. */
  #onScreen(): [number, number] {
    const [least, most] = this.#places;
    const first = Math.max(least, Math.floor(this.#reel.top));
    return [first, Math.min(most, first + Math.ceil(this.#scroll.clientHeight / this.#height) + 1)];
  }

  #scrolled(): void {
    this.#draw();
    if (!this.#long) return;
    clearTimeout(this.#resting);
    const { scrollTop, clientHeight } = this.#scroll;
    // At an end of the room, but not of the list, nothing more would scroll.
    if (scrollTop <= 0 || scrollTop + clientHeight >= this.#reel.room - 1) this.#settle();
    else this.#resting = window.setTimeout(() => this.#settle(), RESTS_MS);
  }

  /** Has the bar say where in a long list the reader is; no row moves on screen. */
  #settle(): void {
    if (!this.#long || this.#scroll.clientHeight === 0) return;
    const to = this.#reel.settles();
    if (to === null) return;
    this.#scroll.scrollTop = to;
    this.#reel.is(this.#scroll.scrollTop);
    this.#draw();
  }

  #draw(): void {
    const s = this.#source;
    if (!s || this.#scroll.hidden) return;
    if (this.#scroll.clientHeight > 0) this.#reel.scrolled(this.#scroll.scrollTop);
    const [p0, p1] = this.#onScreen();
    const fixed = s.fixed;
    const seen = new Set<string>();
    for (let p = p0; p < p1; p++) {
      const i = this.#index(p);
      const row = (this.#long ? undefined : fixed[p]) ?? this.#rows.get(i) ?? this.#waiting(i);
      if (!row) continue;
      const key = this.#keyAt(p);
      seen.add(key);
      this.#drawRow(key, row, p, !key.startsWith("f") && i === this.#selected);
    }
    for (const key of [...this.#drawn.keys()]) if (!seen.has(key)) this.#drop(key);
    const active = this.#active === null ? undefined : this.#drawn.get(this.#keyAt(this.#active));
    if (active) this.#scroll.setAttribute("aria-activedescendant", active.el.id);
    else this.#scroll.removeAttribute("aria-activedescendant");
    if (this.#long) {
      const { base, end } = this.#reel;
      if (p0 < end && p1 > base) this.#ask(Math.max(p0, base), Math.min(p1, end));
      if (this.#answered && this.#scroll.clientHeight > 0) this.#want();
    } else if (p1 > fixed.length) this.#ask(this.#index(Math.max(p0, fixed.length)), this.#index(p1));
    // The line over the rows comes with them: a frame later it would move them under a press.
    if (!this.el.classList.contains("traced")) this.#besides();
    this.#later();
  }

  /** What stands for row `u` of a long list where that isn't decoded yet: about when it is. */
  #waiting(u: number): Row | null {
    const { base, end } = this.#reel;
    if (!this.#long || (u >= base && u < end)) return null;
    const time = this.#host.about(...this.#long.when(this.#reel.before(u)));
    return { icon: null, time, kind: null, words: "", waits: true, marked: false, said: tr("about {time}, not decoded yet", { time }), start: 0, end: 0, pick() {} };
  }

  /** The traces are drawn after the rows, in a frame of their own: a row's words never wait. */
  #later(): void {
    this.#frame ||= requestAnimationFrame(() => {
      this.#frame = 0;
      this.#drawBeside();
    });
  }

  #palette: Beside["palette"] | null = null;

  /** Whether a trace stands beside each row: the line over the rows that says which, and the room each
   * part of a row takes for it. */
  #besides(): boolean {
    const s = this.#source;
    const of = this.#host.beside();
    const on = s !== null && s.stand === null && !this.#scroll.hidden && !s.asText?.on && this.#beside.take(of, s.wire, s.wires);
    this.#palette = of?.palette ?? null;
    this.#beside.el.hidden = !on;
    if (this.el.classList.toggle("traced", on)) this.#widths();
    this.#beside.figured.style.visibility = this.#beside.widest.length > 0 ? "" : "hidden";
    if (s && (on || !of)) this.#figures(s, on ? this.#beside.over : null);
    return on;
  }

  /** The figure over each row is `over` from here on: what stands over the rows says so, and their
   * order may be by it. */
  #figures(s: ListSource, over: Figured | null): void {
    if (over === this.#figured) return;
    this.#figured = over;
    s.totalled(over?.orders ? over : null);
    this.#renderHead(s);
    this.#later();
  }

  #drawBeside(): void {
    if (!this.#besides() || this.#stretch === null || this.#trace < 1) return;
    const rows: BesideRow[] = [];
    // Its number may come to be another item's in a long list, not that and its start.
    for (const [key, d] of this.#drawn) if (d.beside) rows.push({ key: `${key} ${d.row.start}`, start: d.row.start, end: d.row.end, ...d.beside });
    this.#beside.show(rows, this.#stretch, this.#trace, this.#narrow ? TALL_ROW_TRACE : TRACE, (t) => this.#host.time(t));
  }

  #keyAt(p: number): string {
    return !this.#long && p < (this.#source?.fixed.length ?? 0) ? `f${p}` : String(this.#index(p));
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
      const beside = key.startsWith("f") || row.waits || this.#source?.asText?.on ? null : { value: el("span", "value figures"), canvas: this.#canvases.pop() ?? el("canvas", null) };
      d = { row, el: this.#made(row, key), beside };
      if (beside) d.el.append(beside.value, beside.canvas);
      this.#drawn.set(key, d);
      this.#spacer.append(d.el);
    }
    d.row = row;
    const { el: e } = d;
    const top = `translateY(${this.#reel.y(p)}px)`;
    if (e.style.transform !== top) e.style.transform = top;
    const known = this.#long?.part.exact !== false;
    if (known) e.setAttribute("aria-posinset", String(p + 1));
    else e.removeAttribute("aria-posinset");
    e.setAttribute("aria-setsize", String(!known ? -1 : this.#long ? this.#reel.total : this.#total));
    e.setAttribute("aria-selected", String(selected));
    e.classList.toggle("active", p === this.#active);
  }

  #made(row: Row, key: string): HTMLElement {
    const e = el("div", row.waits ? "row waits" : row.icon === "errors" || row.fault ? "row fault" : "row");
    e.id = `list-row-${key}`;
    e.setAttribute("role", "option");
    e.setAttribute("aria-label", row.said);
    const words = el("span", "words");
    if (row.kind !== null) words.append(el("span", "kind", row.kind));
    words.append(typeof row.words === "string" ? row.words : row.words());
    if (row.marked) {
      const mark = el("span", "mark", "!");
      mark.title = tr("Marked on its track");
      words.append(mark);
    }
    if (typeof row.words === "string") words.title = row.whole ?? row.words;
    e.append(row.icon ? icon(row.icon) : el("span", null), el("span", "time figures", row.time), words);
    if (row.waits) return e;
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
      const picking = {};
      if (!key.startsWith("f")) [this.#selected, this.#picking] = [Number(key), picking];
      // A look for the row of the one before is void.
      this.#selecting++;
      this.#draw();
      void Promise.resolve(row.pick()).finally(() => {
        if (this.#picking !== picking) return;
        this.#picking = null;
        this.selectionMoved();
      });
    });
  }

  /** Asks for the pages of rows `from` to `to` that aren't here. */
  #ask(from: number, to: number): void {
    const source = this.#source!;
    const gen = this.#gen;
    for (let page = Math.floor(from / PAGE); page * PAGE < to; page++) {
      if (this.#asked.has(page)) continue;
      this.#asked.add(page);
      // By their numbers, of which the source knows the place in what is there.
      const base = this.#first;
      const start = Math.max(page * PAGE, base);
      const end = Math.min((page + 1) * PAGE, base + this.#starts.length);
      void source.rows(start - base, end - base).then(
        (got) => {
          if (source !== this.#source || gen !== this.#gen) return;
          got?.rows.forEach((row, k) => {
            this.#rows.set(start + k, row);
            this.#before.delete(start + k);
          });
          if (got?.stretch) this.#stretch = got.stretch;
          this.#prune(start);
          this.#draw();
          // What it was asked of had begun again: the read that follows asks for the rest.
          if ((got?.rows.length ?? 0) < end - start) this.#asked.delete(page);
        },
        (e: unknown) => {
          if (source !== this.#source || gen !== this.#gen) return;
          this.#asked.delete(page);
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
      const { top } = this.#reel;
      this.#size();
      if (this.#scroll.clientHeight > 0) this.#stand(top);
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
    const first = this.#firstTaken();
    const [least, most] = this.#places;
    const at = taken ?? first - (e.key === "ArrowUp" ? -1 : 1);
    const inField = e.target === this.#source?.field;
    const to = e.key === "ArrowDown" ? at + 1
      : e.key === "ArrowUp" ? at - 1
      : e.key === "PageDown" ? at + page
      : e.key === "PageUp" ? at - page
      : e.key === "Home" && !inField ? least
      : e.key === "End" && !inField ? most - 1
      : null;
    if (e.key === "Enter") {
      const p = taken ?? first;
      const key = this.#keyAt(p);
      const row = this.#drawn.get(key)?.row ?? this.#rows.get(this.#index(p));
      if (row && !row.waits) this.#pick(row, key);
    } else if (to === null) return;
    else if (to === least && e.key === "Home") void this.#toEnd(0);
    else if (to === most - 1 && e.key === "End") void this.#toEnd(1);
    else {
      this.#active = Math.max(least, Math.min(most - 1, to));
      this.#scrollTo(this.#active, false);
      this.#draw();
    }
    e.preventDefault();
  }

  /** Goes to the first row, or the last with 1: a long list has the part with it first, as only that
   * says where its rows end. */
  async #toEnd(end: 0 | 1): Promise<void> {
    const { before = 0, after = 0 } = this.#long?.part ?? {};
    if ((end ? after : before) > 0 && !(await this.#reach({ row: end ? this.#reel.total : 0 }))) return;
    const [least, most] = this.#places;
    this.#active = end ? most - 1 : least;
    this.#scrollTo(this.#active, false);
    this.#draw();
  }

  /** The place a key goes to while no row is taken: the first in sight, or the first of them that
   * starts in the window. */
  #firstTaken(): number {
    const reel = this.#reel;
    const top = Math.min(this.#places[1] - 1, Math.ceil(reel.top));
    if (!this.#long && top < (this.#source?.fixed.length ?? 0)) return top;
    if (this.#source?.inTime === false) return top;
    const [start] = this.#host.window();
    if (this.#long?.has(start) === false) return top;
    const p = this.#place(this.#find(start));
    return p < this.#places[1] && p < reel.top + reel.shown ? Math.max(top, p) : top;
  }

  /** Picks the row after, or before, the one selected; with none selected, the first from tick `at`
   * or from the window's start on, or the last before it. Whether there is one. */
  step(by: 1 | -1, at: number | null = null): Promise<boolean> {
    // One after the other: the next goes on from the row this one comes to.
    const step = this.#stepping.catch(() => {}).then(() => this.#step(by, at));
    this.#stepping = step;
    return step;
  }

  #stepping: Promise<unknown> = Promise.resolve();

  async #step(by: 1 | -1, at: number | null): Promise<boolean> {
    const source = this.#source;
    if (!source || source.stand || this.#starts.length === 0) return false;
    const from = at ?? this.#host.window()[0];
    const first = () => (source.inTime ? this.#find(from) : 0);
    const next = () => (this.#selected ?? first() - (by > 0 ? 1 : 0)) + by;
    const ends = () => [this.#first, this.#first + this.#starts.length];
    const long = this.#long;
    if (long && this.#selected === null && !long.has(from) && !(await this.#reach({ time: from }))) return true;
    const there = (i: number) => this.#reach({ row: Math.max(0, Math.floor(this.#reel.before(i))) });
    for (let tries = 0; tries < TRIES; tries++) {
      let i = next();
      if (this.#long) {
        // The next one may be in the next part.
        const { before, after } = this.#long.part;
        const [least, most] = ends();
        if ((i < least && before > 0) || (i >= most && after > 0)) {
          if (!(await there(i))) return true;
          i = next();
        }
      }
      const [least, most] = ends();
      if (i < least || i >= most) return true;
      const held = this.#before.has(i) ? undefined : this.#rows.get(i);
      const row = held ?? (await source.rows(i - least, i - least + 1))?.rows[0];
      if (source !== this.#source) return true;
      if (row) {
        if (this.#long || (i >= this.#from && i < this.#to)) {
          this.#active = this.#place(i);
          this.#scrollTo(this.#active, false);
        }
        this.#pick(row, String(i));
        return true;
      }
      // The list is being read again, which voids what was asked of the reading before.
      if (!(await there(i))) return true;
    }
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

  /** Copies the rows or downloads them, the figure over each with them. Of a long list it reads them
   * all first, and stops that when asked again. */
  async #output(to: "copy" | "save"): Promise<void> {
    const source = this.#source;
    const reading = this.#whole;
    reading?.stop.abort();
    if (!source || reading?.to === to) return;
    const name = source.file;
    const save = (text: BlobPart[]) => {
      download(name!, new Blob(text, { type: "text/plain" }));
      this.#say(tr("Saved {file}", { file: name! }));
    };
    const column = this.#figured && name?.endsWith(".tsv") ? new Column(this.#figured) : null;
    if (!this.#long && !column) {
      const got = await source.copied(this.#from, this.#to);
      if (!got) return;
      if (to === "save") return save([got.text]);
      this.#host.copy(got.text);
      this.#say(got.says);
      return;
    }
    const all = this.#readAll(source, to, column);
    // Only while the press is fresh may a page write to the clipboard: it is promised the rest.
    if (to === "copy") this.#host.copy(all.then(({ text }) => text.join("")));
    try {
      const { text, rows } = await all;
      if (to === "save") save(text);
      else {
        const given = { n: rows.toLocaleString("en-US") };
        this.#say(this.#long?.counts === "bytes" ? trN(rows, "Copied {n} line", "Copied {n} lines", given) : trN(rows, "Copied {n} row", "Copied {n} rows", given));
      }
    } catch (e) {
      if (!isAbort(e)) this.#say(e instanceof Error ? e.message : String(e));
    }
  }

  /** The rows of a list that has them all, as `Long.all` gives a long one's. */
  async *#all(source: ListSource): AsyncGenerator<RowsRead> {
    const [from, to, spans] = [this.#from, this.#to, this.#spansListed()];
    const got = await source.copied(from, to);
    if (got && spans) yield { text: got.text, rows: to - from, spans, share: 1 };
  }

  /** Reads all rows, saying how far that is, with the figure over each where there is a `column`. */
  async #readAll(source: ListSource, to: "copy" | "save", column: Column | null): Promise<{ readonly text: string[]; readonly rows: number }> {
    const long = this.#long;
    const whole = (this.#whole = { to, stop: new AbortController(), share: long && 0 });
    const { signal } = whole.stop;
    const share = (now: number) => {
      whole.share = now;
      this.render();
    };
    const text: string[] = [];
    let [rows, held] = [0, 0];
    try {
      if (long) this.render();
      for await (const some of long ? long.all(signal) : this.#all(source)) {
        const lines = column ? await column.onto(some.text, some.spans, signal, (part) => long || share(part)) : some.text;
        text.push(lines);
        rows += some.rows;
        held += lines.length;
        if (to === "copy" && held > COPIED_AT_MOST) throw new Error(tr("That is too much to copy. Download it instead."));
        if (long) share(some.share);
      }
      signal.throwIfAborted();
      if (column && text.length > 0) text[0] = column.headed(text[0]);
      return { text, rows };
    } finally {
      if (this.#whole === whole) this.#whole = null;
      this.render();
    }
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
