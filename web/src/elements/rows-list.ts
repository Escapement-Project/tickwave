// The rows of a view: which it has, in what order, and what stands before each one's trace, the
// grip that moves it, the control that folds it, its name and its reading. listing.ts says what they
// are, the plot draws them (render/listed.ts); this holds what the reader has open and moved.

import { channelsText } from "../attributes.ts";
import { browserKey } from "../keys.ts";
import { readAt, saidRead, saidReads } from "../prober.ts";
import { tr, trN, of as saidOf } from "../tr.ts";
import { sameKey } from "../render/decoded.ts";
import { FOLD_X, GRIP_X, NAME_X, nameEnd, nameMiddle, nameX, readingEnd, type ListLine, type RowList } from "../render/listed.ts";
import type { Plot, Row } from "../render/plot.ts";
import { opensFirst, type ViewRow } from "../rows.ts";
import { asksForMenu, placeAt, type Point } from "./menu.ts";
import type { RecordingInfo } from "../source.ts";
import type { Analyses, ItemKey } from "../decode/protocol.ts";
import { DRAG_PX } from "./base.ts";
import type { Capture } from "./capture.ts";
import { el, scroller } from "./dom.ts";
import { byFinger, FINGER_PX } from "./finger.ts";
import type { KeptHead } from "./kept-head.ts";
import { icon } from "./icons.ts";
import type { LengthRows } from "./length-rows.ts";
import { listOf, type Block, type Listed, type Listing } from "./listing.ts";
import type { RowPlace } from "./row-place.ts";
import type { Sharing } from "./sharing.ts";
import { TRACE_NAMES_CSS, TraceNames } from "./trace-names.ts";

/** The least height of a row whose edge has room for a range's two ends between its scale's. */
const TWO_AT = 56;
/** How near the edge of what scrolls a drag scrolls it, and by how much a move. */
const EDGE_PX = 28;

export const ROWS_CSS = `.row-name { position: absolute; left: 0; width: 100%; height: 0; pointer-events: none; }
.row-name > * { position: absolute; box-sizing: border-box; min-width: 0; min-height: 0; margin: 0; padding: 0; border: 0; background: none; pointer-events: auto; }
.row-name > button { border-radius: 4px; }
.row-name > .row-grip { left: ${GRIP_X}px; width: 14px; height: 24px; margin-top: -12px; cursor: grab; touch-action: none; opacity: .6;
  background: radial-gradient(circle, var(--ink-2, GrayText) 1.1px, transparent 1.4px) 0 0 / 5px 5px content-box; padding: 4.5px 2px; }
.row-name > .row-grip:hover, .row-name > .row-grip:focus-visible, .row-name > .row-grip.dragging { opacity: 1; }
.row-name > .row-grip.dragging { cursor: grabbing; }
.row-name > .row-grip[aria-disabled=true] { visibility: hidden; }
.row-name > .row-out { width: 20px; height: 22px; margin-top: -11px; display: grid; place-items: center; cursor: pointer; color: var(--ink-2, GrayText); }
.row-name > .row-out .ic { width: 12px; height: 12px; }
.row-name > .fold { width: 20px; height: 22px; margin-top: -11px; cursor: pointer; color: var(--ink, CanvasText); display: grid; place-items: center; }
.row-name > .fold svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
.row-name > .fold[aria-expanded=true] svg { transform: rotate(90deg); }
.row-name > .name { height: 20px; margin-top: -10px; }
.row-name > button.name { cursor: pointer; }
.row-name > .row-out:hover, .row-name > .fold:hover, .row-name > button.name:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.row-name > .row-reading { height: 18px; margin-top: -9px; line-height: 18px; color: var(--ink, CanvasText); text-align: right; white-space: nowrap;
  overflow: hidden; text-overflow: ellipsis; pointer-events: none; contain: strict; }
.row-name > .row-reading.two { height: 32px; margin-top: -16px; line-height: 16px; white-space: pre; }
.row-name > button:focus-visible { outline-offset: -2px; }
/* A finger's: what a grip does the row's sheet does. In the line over a row each comes down over the
   row's own trace. */
@media (pointer: coarse) {
  .row-name > .row-grip { display: none; }
  .row-name > button:is(.name, .fold, .row-out) { min-width: ${FINGER_PX}px; height: ${FINGER_PX}px; margin-top: ${-FINGER_PX / 2}px; }
  .row-name > button.name { height: var(--high, ${FINGER_PX}px); margin-top: calc(var(--high, ${FINGER_PX}px) / -2 + var(--lower, 0px)); }
}
@media print { .row-name { display: none; } }
/* The row that one being dragged joins where it's let go. */
.joining { position: absolute; left: 0; right: 0; box-sizing: border-box; border: 2px dashed var(--ink, CanvasText); border-radius: 4px; pointer-events: none; }
${TRACE_NAMES_CSS}`;

export const foldWords = (open: boolean) => (open ? tr("Fold into one row") : tr("Show its wires and rows"));

/** What the rows ask of their view. */
export interface RowsHost {
  readonly plot: Plot;
  readonly plotBox: HTMLElement;
  readonly root: ShadowRoot;
  info(): RecordingInfo | null;
  analyses(): Analyses | null;
  /** How far the pass of analysis `k` has come, in words. */
  pass(k: number): string;
  /** Whether the view is for reading: wires always show, and no row moves or is set up. */
  article(): boolean;
  /** Whether the reader shapes the recording: then `channels` holds the order, and the editor's own
   * grips move the channels. */
  shaping(): boolean;
  /** What a page that makes a recording puts at the rows; null for a view of one. */
  capture(): Capture | null;
  /** The element's `channels`, and setting it. */
  channels(): string | null;
  setChannels(names: string): void;
  /** The reader moved what holds channel `channel`, where the view shapes. */
  ordered(channel: number): void;
  /** Drops down what sets up analysis `k`, or the channel, at `opener`, the name in its row. */
  edit(row: { readonly analysis: number } | { readonly channel: number }, opener: () => HTMLElement): void;
  /** Opens the menu of such a row at a place on screen, `back` giving the focus back; false where it has
   * none. */
  menu(row: { readonly analysis: number } | { readonly channel: number }, at: Point, back: () => void): boolean;
  /** The decoders without a row, by their ids. */
  hidden(): ReadonlySet<string>;
  /** The rows of how long each pulse lasts. */
  lengths(): LengthRows;
  /** Where the form that makes a digital channel stands, while there is one. */
  levels(): Listing["levels"];
  /** Which analog channels share a row. */
  readonly sharing: Sharing;
  /** What stays in sight over the rows. */
  readonly head: KeptHead;
  /** The mouse or pen over the plot, in its coordinates. */
  pointer(): { readonly x: number; readonly y: number } | null;
  /** The reader is about to move a row, or keep it at the top. */
  changes(): void;
  layout(): void;
}

/** A row's controls and its reading. */
interface Cell {
  readonly box: HTMLElement;
  /** None where the view is for reading. */
  readonly grip: HTMLButtonElement | null;
  /** Takes the row away: of how long each pulse lasts, before its words. */
  readonly out: HTMLButtonElement | null;
  readonly fold: HTMLButtonElement;
  readonly button: HTMLButtonElement;
  readonly name: HTMLElement;
  readonly reading: HTMLElement;
  /** In place of the name, where several traces share the row. */
  readonly traces: TraceNames;
  line: ListLine;
}

export class RowsList {
  readonly #host: RowsHost;
  readonly #cells = new Map<string, Cell>();
  #listed: Listed | null = null;
  /** The analyses open, by id. */
  readonly #open = new Set<string>();
  /** The one that opens by itself, or null for none, once the first with a row have come (`opensFirst`). */
  #first: string | null | undefined;
  /** The view was told which are open. */
  #told = false;
  #order: readonly string[] | null = null;
  /** The channels whose rows the reader keeps at the top, by name. */
  #kept: ReadonlySet<string> = new Set();
  #cited: { readonly analysis: string; readonly lane: number; all: boolean } | null = null;
  /** What was selected, cited or asked for last, whose row a citation brings into sight. */
  #brought: { readonly analysis: string; readonly lane: number } | { readonly channel: number } | null = null;
  /** Around the row that the one being moved would join. */
  readonly #joining = el("div", "joining");
  /** The row the reader is moving: the first channel it holds, and the order it would leave. */
  #moving: { readonly channel: number; order: readonly string[] } | null = null;

  constructor(host: RowsHost) {
    this.#host = host;
  }

  /** Another recording: nothing open, moved or cited. */
  forget(): void {
    this.#open.clear();
    this.#first = undefined;
    this.#told = false;
    this.#order = null;
    this.#kept = new Set();
    this.#cited = null;
    this.#brought = null;
    this.#moving = null;
  }

  /** The analyses open before the reader opened or shut any. */
  get opened(): readonly string[] {
    return this.#first ? [this.#first] : [];
  }

  /** The analyses open, the order given to the rows, null for their own, and the channels whose rows
   * are kept at the top. */
  get stand(): { readonly open: readonly string[]; readonly order: readonly string[] | null; readonly kept: readonly string[] } {
    return { open: [...this.#open].sort(), order: this.#order, kept: [...this.#kept].sort() };
  }

  set stand({ open, order, kept }) {
    const first = this.#first;
    this.forget();
    for (const id of open) this.#open.add(id);
    [this.#first, this.#told] = [first, true];
    this.arrange(order, kept);
  }

  /** The rows in `order`, null for their own, with those of the channels `kept` at the top. */
  arrange(order: readonly string[] | null, kept: readonly string[]): void {
    [this.#order, this.#kept] = [order, new Set(kept)];
  }

  /** The channels shown, by name, in their rows' order. */
  get shown(): string[] {
    const names = this.#host.plot.tracks.map((t) => t.channel.name);
    const at = (name: string) => (this.#order!.includes(name) ? this.#order!.indexOf(name) : names.length);
    return this.#order ? names.sort((a, b) => at(a) - at(b)) : names;
  }

  /** The view has the full tools from now on: its rows' controls are others. */
  remake(): void {
    for (const { box } of this.#cells.values()) box.remove();
    this.#cells.clear();
  }

  /** The passes went on, which the decoders' names say on hover. */
  progressed(): void {
    for (const { line, button, name } of this.#cells.values()) {
      const over = button.hidden ? name : button;
      if (line.row.kind === "decoder") over.title = `${over.title.split("\n", 1)[0]}${this.#recorded(line.row.analysis)}`;
    }
  }

  /** What the decode record gives of analysis `k`, where that isn't all, and how far its pass is. */
  #recorded(k: number): string {
    const a = this.#host.analyses()?.analyses[k];
    return !a || a.from === "record" ? "" : `\n${a.recordSaid}\n${this.#host.pass(k)}`;
  }

  /** The page gives `channels` anew, whose order is the rows'. */
  reordered(): void {
    this.#order = null;
  }

  /** The rows for a view `width` wide, before it lays them out. */
  list(width: number): RowList | null {
    const info = this.#host.info();
    if (!info) return null;
    const { plot } = this.#host;
    const own = this.#host.capture()?.own;
    const from = (): Listing => ({
      channels: plot.rowChannels(),
      info,
      called: (c) => plot.names.of(info.channels[c].name),
      groups: plot.groups,
      analyses: this.#host.analyses(),
      order: this.#moving?.order ?? this.#order,
      kept: this.#keeps ? this.#kept : new Set(),
      lengths: this.#host.lengths().channels,
      levels: this.#host.levels(),
      shut: this.#host.capture()?.shut ?? new Set(),
      open: this.#open,
      opened: new Set(this.opened),
      hidden: this.#host.hidden(),
      cited: this.#cited,
      wires: this.#host.article() || own != null,
      given: own?.wider ?? null,
      grips: this.#host.shaping() || !(this.#host.article() || byFinger()),
      finger: byFinger(),
      width,
    });
    let listed = listOf(from());
    if (this.#opensFirst(listed.list.first)) listed = listOf(from());
    this.#listed = listed;
    const moving = this.#moving ? this.#blockOf(this.#moving.channel) : -1;
    return { ...listed.list, moving: moving < 0 ? null : moving };
  }

  /** Whether one opens by itself, as the first decoders with a row come: `rows` with none open. */
  #opensFirst(rows: readonly ViewRow[]): boolean {
    const analyses = this.#host.analyses()?.analyses ?? [];
    if (analyses.length === 0) {
      // Those added once the reader has taken out every one are the first again.
      if (this.#first !== undefined) [this.#first, this.#told] = [undefined, false];
      return false;
    }
    if (this.#first !== undefined || analyses.every((a) => this.#host.hidden().has(a.id))) return false;
    const k = opensFirst(rows);
    this.#first = k === null ? null : analyses[k].id;
    if (this.#first !== null && !this.#told) this.#open.add(this.#first);
    return this.#first !== null;
  }

  /** Shows the group of analysis `id` as a page that cites an item of its row at `lane` has it. */
  cite(id: string, lane: number): void {
    if (!this.#host.article()) return this.reach(id, lane);
    this.#cited = { analysis: id, lane, all: false };
    this.#host.layout();
    this.#bring(id, lane);
  }

  /** The page shows a note on `channel`, below 0 where it is on none, and not an item: no rows are left
   * out for one. */
  uncite(channel: number): void {
    this.#brought = channel < 0 ? null : { channel };
    if (!this.#cited) return;
    this.#cited = null;
    this.#host.layout();
  }

  /** Has analysis `id`'s row at `lane` shown, where it isn't: an item there was selected. In place of
   * a cited item's, where the rest is left out for that. One that is hidden stays so. */
  reach(id: string, lane: number): void {
    if (!this.#host.plot.layout || this.#host.hidden().has(id) || !this.#host.analyses()?.analyses.some((a) => a.id === id)) return;
    if (!this.#lineOf(id, lane)) {
      if (this.#cited && !this.#cited.all) this.#cited = { analysis: id, lane, all: false };
      else this.#open.add(id);
      this.#host.layout();
    }
    this.#bring(id, lane);
  }

  /** Scrolls to `channel`'s row, opening what it is folded under. */
  show(channel: number): void {
    const at = () => this.#host.plot.layout?.lines.find(({ row }) => (row.kind === "channel" || row.kind === "wire") && row.channel === channel);
    if (!at()) {
      const name = this.#host.info()?.channels[channel].name;
      for (const a of this.#host.analyses()?.analyses ?? []) if (a.inputs.some(([, on]) => on === name)) this.#open.add(a.id);
      this.#host.layout();
    }
    const line = at();
    if (line) this.#scrollTo(line);
  }

  /** Where analysis `id`'s row at `lane` is, or undefined while it is folded away. */
  #lineOf(id: string, lane: number): ListLine | undefined {
    const analyses = this.#host.analyses()?.analyses ?? [];
    return this.#host.plot.layout?.lines.find(({ row, place }) => "analysis" in row && analyses[row.analysis]?.id === id && place?.bits === null && place.lane === lane);
  }

  #bring(id: string, lane: number): void {
    this.#brought = { analysis: id, lane };
    this.bringAgain();
  }

  /** Scrolls to the row `channel` is drawn in, an overlay's among them; to the first of a decoder
   * that reads it, where it is folded away under one. */
  bringChannel(channel: number): void {
    this.#brought = { channel };
    this.bringAgain();
  }

  /** Scrolls to the first row of analysis `id`. */
  bringDecoder(id: string): void {
    const analyses = this.#host.analyses()?.analyses ?? [];
    const line = this.#host.plot.layout?.lines.find(({ row }) => "analysis" in row && analyses[row.analysis]?.id === id);
    if (line) this.#scrollTo(line);
  }

  /** Its row, or undefined where that isn't shown. */
  get brought(): ListLine | undefined {
    const b = this.#brought;
    return !b ? undefined : "channel" in b ? this.#lineWith(b.channel) : this.#lineOf(b.analysis, b.lane);
  }

  /** Scrolls to it, once more where what stands under the rows took of their room since. */
  bringAgain(): void {
    const line = this.brought;
    if (line) this.#scrollTo(line);
  }

  #lineWith(channel: number): ListLine | undefined {
    const l = this.#host.plot.layout;
    const own = l?.rows.find((r) => r.track.index === channel || r.overlay?.traces.some((t) => t.track.index === channel))?.line;
    const name = this.#host.info()?.channels[channel].name;
    const analyses = this.#host.analyses()?.analyses ?? [];
    return own ?? l?.lines.find(({ row }) => "analysis" in row && analyses[row.analysis]?.inputs.some(([, on]) => on === name));
  }

  /** Scrolls the rows, not the page, as far as shows the middle of `line`; all of it in an article, and
   * where its name stands over it, as half would be the name alone. */
  #scrollTo(line: ListLine): void {
    const box = this.#host.plotBox.parentElement!;
    const { head } = this.#host;
    // One that is kept in sight is there.
    if (line.top < head.foot) return;
    const [top, bottom] = [line.top - head.foot, line.top + line.height - box.clientHeight];
    const middle = this.#host.article() || (this.#host.plot.list?.band ?? 0) > 0 ? 0 : line.height / 2;
    if (box.scrollTop > top + middle) box.scrollTop = top;
    else if (box.scrollTop < Math.min(top, bottom - middle)) box.scrollTop = Math.min(top, bottom);
  }

  // Order ----------------------------------------------------------------------------------------

  #blockOf(channel: number): number {
    return this.#listed?.blocks.findIndex((b) => b.channels.includes(channel)) ?? -1;
  }

  /** Whether the reader can keep rows at the top: not while the rows are those of a capture, whose
   * order is that of the recording it makes. */
  get #keeps(): boolean {
    return !this.#host.shaping() && this.#host.capture()?.own == null;
  }

  /** Where the row of a channel or of an analysis stands, and what moves it. */
  placeOf(row: { readonly channel: number } | { readonly analysis: number }): RowPlace | null {
    const same = (r: ListLine["row"]) => ("channel" in row ? "channel" in r && r.channel === row.channel : "analysis" in r && r.analysis === row.analysis);
    const at = this.#listed?.list.rows.find((r) => same(r.row))?.of ?? ("channel" in row ? this.#blockOf(row.channel) : -1);
    if (at < 0 || this.#host.article()) return null;
    const { blocks } = this.#listed!;
    const block = blocks[at];
    if (block.channels.length === 0) return null;
    return {
      up: this.#moved(at, at - 1) !== null,
      down: this.#moved(at, at + 1) !== null,
      kept: this.#keeps ? block.kept : null,
      move: (by) => void this.moveBy(block.channels[0], by),
      keep: (on) => this.#keep(block, on),
    };
  }

  #keep(block: Block, on: boolean): void {
    this.#host.changes();
    const names = block.channels.map((c) => this.#host.info()!.channels[c].name);
    this.#kept = new Set([...[...this.#kept].filter((name) => !names.includes(name)), ...(on ? names : [])]);
    this.#host.layout();
  }

  /** The recording's channels, by name, with the block at `from` at place `to` among the others: a
   * grouped one stays among its group's, and one kept at the top among those. Null where that moves
   * nothing. */
  #moved(from: number, to: number): string[] | null {
    const blocks = this.#listed!.blocks;
    const mates = blocks.flatMap((b, i) => (this.#mates(b, blocks[from]) ? [i] : []));
    const at = Math.max(mates[0], Math.min(mates[mates.length - 1], to));
    if (at === from) return null;
    const order = blocks.filter((_, i) => i !== from);
    order.splice(at, 0, blocks[from]);
    const { channels } = this.#host.info()!;
    // Those that share its row go with a channel.
    const { overlays } = this.#host.plot;
    const beside = (c: number) => overlays.find((o) => o.traces.some((t) => t.channel === c))?.traces.map((t) => t.channel) ?? [];
    return [...new Set(order.flatMap((b) => b.channels.flatMap((c) => [c, ...beside(c)])))].map((c) => channels[c].name);
  }

  #mates(a: Block, b: Block): boolean {
    return a.group === b.group && a.kept === b.kept;
  }

  /** Whether what holds `channel` has anywhere to go. */
  #movable(of: number): boolean {
    const blocks = this.#listed!.blocks;
    return blocks.some((b, i) => i !== of && this.#mates(b, blocks[of]));
  }

  #take(order: readonly string[], channel: number): void {
    if (!this.#host.shaping()) {
      this.#host.changes();
      this.#order = order;
      this.#host.layout();
      return;
    }
    const { plot } = this.#host;
    const shown = plot.tracks.map((t) => t.channel.name);
    // An overlaid row's other traces go with its first.
    const rows = [...plot.rowChannels().keys()].map((c) => this.#host.info()!.channels[c].name);
    const others = shown.filter((name) => !rows.includes(name));
    const text = channelsText([...order.filter((name) => rows.includes(name)), ...others]);
    // The view lays its rows out by it at the next update, and a drag may ask for it again first.
    if (text === this.#host.channels()) return;
    this.#host.setChannels(text);
    this.#host.ordered(channel);
  }

  /** Moves what holds `channel` by `by` places. */
  moveBy(channel: number, by: number): boolean {
    const from = this.#blockOf(channel);
    const order = from < 0 ? null : this.#moved(from, from + by);
    if (order) this.#take(order, channel);
    return order !== null;
  }

  /** Moves what holds `channel` to where `y` is among the others, by their middles; whether that
   * is another place. */
  moveTo(channel: number, y: number): boolean {
    const from = this.#blockOf(channel);
    const order = from < 0 ? null : this.#moved(from, this.#placeAt(from, y));
    if (order) this.#take(order, channel);
    return order !== null;
  }

  /** How many of the blocks other than `from` have their middle over `y`. The pointer has passed one
   * it's within a pixel of, as Firefox gives its place in whole ones. */
  #placeAt(from: number, y: number): number {
    const spans = new Map<number, [number, number]>();
    for (const { of, top, height } of this.#host.plot.layout?.lines ?? []) spans.set(of, [spans.get(of)?.[0] ?? top, top + height]);
    return [...spans].filter(([of, [top, bottom]]) => of !== from && (top + bottom) / 2 < y + (of < from ? -1 : 1)).length;
  }

  // Controls -------------------------------------------------------------------------------------

  /** Each row's controls where the layout puts it. */
  place(): void {
    this.#widths.clear();
    const { plot, plotBox, root } = this.#host;
    const l = plot.layout;
    const list = plot.list;
    if (!l || !list) return;
    const rowOf = new Map(l.rows.map((r) => [r.line?.id, r]));
    const cells = l.lines.map((line, i) => {
      let cell = this.#cells.get(line.id);
      if (!cell) this.#cells.set(line.id, (cell = this.#cell(line)));
      cell.line = line;
      this.#fill(cell, l.lines[i - 1]?.of !== line.of, list, l.width);
      this.#share(cell, rowOf.get(line.id));
      return cell;
    });
    for (const [id, { box }] of this.#cells) {
      if (l.lines.some((line) => line.id === id)) continue;
      box.remove();
      this.#cells.delete(id);
    }
    const { head } = this.#host;
    const focused = root.activeElement as HTMLElement | null;
    for (const [of, into] of [[cells.filter((c) => head.holds(c.line.of)), head.rows], [cells.filter((c) => !head.holds(c.line.of)), plotBox]] as const) {
      // The keys go from row to row in the rows' order. The one with the pointer stays in the page:
      // out of it, it would lose the pointer.
      const boxes = of.map((c) => c.box);
      if (boxes.every((box, i) => box.parentNode === into && (i === 0 || box.previousSibling === boxes[i - 1]))) continue;
      const held = Math.max(0, boxes.findIndex((box) => box.contains(focused)));
      if (boxes[held].parentNode !== into) into.append(boxes[held]);
      boxes[held].before(...boxes.slice(0, held));
      boxes[held].after(...boxes.slice(held + 1));
    }
    if (focused && root.activeElement !== focused && focused.isConnected) focused.focus({ preventScroll: true });
    this.follow();
    this.read();
  }

  #fill(cell: Cell, first: boolean, list: RowList, width: number): void {
    const { box, grip, out, fold, button, name, reading, line } = cell;
    const { row } = line;
    if (out && row.kind === "lengths") {
      const of = this.#host.plot.wholeName(this.#host.info()!.channels[row.of]);
      out.style.left = byFinger() ? "0" : `${nameX(line, list.names) - 20}px`;
      out.setAttribute("aria-label", tr("Take away the row of how long {channel}'s pulses last", { channel: of }));
    }
    const part = row.kind === "decoder" ? "row-name track-name" : "row-name";
    if (box.className !== part) {
      box.setAttribute("part", (box.className = part));
      grip?.setAttribute("part", row.kind === "decoder" ? "button row-grip track-grip" : "button row-grip");
    }
    const own = row.kind === "channel" || row.kind === "wire";
    const { name: called = line.name, beside = row.kind === "lengths" ? saidOf(line.beside) : line.beside } = line.whole ?? {};
    const given = own ? (this.#host.capture()?.row(row.channel) ?? null) : null;
    if (given) {
      if (given.parentNode !== box) box.append(given);
      const high = list.band > 0 ? 36 : Math.min(28, line.height - 4);
      Object.assign(given.style, { width: `${list.band > 0 ? width - 20 : list.column - 24}px`, height: `${high}px`, marginTop: `${-high / 2}px` });
    }
    if (own && given) box.dataset.given = this.#host.info()!.channels[row.channel].kind;
    else delete box.dataset.given;
    if (grip) {
      grip.hidden = !first || row.kind === "levels" || (own && this.#host.shaping());
      if (this.#movable(line.of)) grip.removeAttribute("aria-disabled");
      else grip.setAttribute("aria-disabled", "true");
      grip.setAttribute("aria-label", tr("Move {name}", { name: called }));
      grip.title = tr("Drag to move the row, or press ↑ or ↓");
    }
    const x = nameX(line, list.names);
    fold.hidden = !line.folds;
    const away = byFinger() ? FINGER_PX + 4 : line.depth === null || row.kind === "more" ? FOLD_X + 9 : 20;
    fold.style.left = `${x - away}px`;
    const open = row.kind === "more" ? row.analyses.length === 0 : "analysis" in row && this.#open.has(this.#host.analyses()!.analyses[row.analysis].id);
    fold.setAttribute("aria-expanded", String(open));
    const what = row.kind === "more" ? tr("Every row") : tr("The rows of {name}", { name: line.name });
    fold.setAttribute("aria-label", what);
    fold.title = row.kind === "more" && !open ? tr("Show them all") : foldWords(open);
    const end = nameEnd(line, list, width, 0);
    const article = this.#host.article();
    const sets = !article && (row.kind === "decoder" || (own && this.#host.capture()?.own == null));
    const names = row.kind === "more" || sets;
    button.hidden = !names;
    name.hidden = names || given !== null;
    const over = names ? button : name;
    // Only as wide as its words: a finger on the trace under one would press it, and its ring would
    // cross what the row reads.
    const wide = names || list.band > 0 ? Math.min(end - x, this.#host.plot.lineWidth(line) + 8) : end - x;
    Object.assign(over.style, { left: `${x - 4}px`, width: `${Math.max(0, wide)}px` });
    const whole = beside ? `${called}, ${beside}` : called;
    if (!out) over.title = row.kind === "decoder" ? `${article ? whole : tr("{name}: its ports and settings", { name: whole })}${this.#recorded(row.analysis)}` : sets ? tr("{name}: its scale and place", { name: whole }) : whole;
    if (names) button.setAttribute("aria-label", called);
    if (sets) button.setAttribute("aria-haspopup", "dialog");
    else button.removeAttribute("aria-haspopup");
    reading.style.right = `${width - readingEnd(line, list, width, this.#scaled(line))}px`;
  }

  /** The names of the traces that share `cell`'s row, in place of its own but for a label it has. */
  #share({ button, name, traces }: Cell, r: Row | undefined): void {
    traces.place(r);
    const { plot } = this.#host;
    const lines = r && plot.traceLines(r);
    for (const e of [button, name]) e.style.top = lines?.label == null ? "" : `${lines.label - r!.height / 2}px`;
    if (byFinger()) {
      button.style.setProperty("--high", lines ? `${r.height}px` : "");
      if (!lines || button.hidden) return;
      const { from, to } = plot.traceNames(r);
      const widest = Math.max(...r.overlay!.traces.map((t) => plot.nameWidth(plot.shownName(t.track.channel))));
      Object.assign(button.style, { top: "", width: `${Math.max(parseFloat(button.style.width), Math.min(to, from + widest) + 8 - NAME_X)}px` });
      return;
    }
    if (lines?.label !== null) return;
    [button.hidden, name.hidden, name.title] = [true, false, button.title];
    name.style.width = "0";
  }

  #cell(line: ListLine): Cell {
    const box = el("div", "");
    const control = (cls: string, part: string) => {
      const b = el("button", cls);
      b.type = "button";
      b.setAttribute("part", `button ${part}`);
      return b;
    };
    const { row } = line;
    const out = row.kind === "lengths" ? control("row-out", "row-out") : null;
    const grip = this.#host.article() || out ? null : control("row-grip", "row-grip");
    const fold = control("fold", "fold-button");
    fold.innerHTML = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M6 3.5 10.5 8 6 12.5"/></svg>';
    const button = control("name", "track-name-button");
    const name = el("span", "name");
    name.setAttribute("aria-hidden", "true");
    const reading = el("span", "row-reading figures");
    reading.setAttribute("aria-hidden", "true");
    reading.append("");
    reading.setAttribute("part", "row-reading");
    if (out && row.kind === "lengths") {
      out.title = tr("Take this row away");
      out.append(icon("close"));
      out.addEventListener("click", () => {
        this.#host.lengths().show(row.of, false);
        this.#host.plotBox.focus({ preventScroll: true });
      });
    }
    const traces = new TraceNames(this.#host);
    box.append(...(grip ?? out ? [(grip ?? out)!] : []), fold, button, name, reading, traces.el);
    const cell: Cell = { box, grip, out, fold, button, name, reading, traces, line };
    const { plotBox } = this.#host;
    // The plot's own handlers pan, measure and zoom: none of that on a row's controls, but for a finger
    // that goes on from one.
    for (const b of box.querySelectorAll("button")) {
      b.addEventListener("pointerdown", (e) => (b === grip || e.pointerType !== "touch") && e.stopPropagation());
      b.addEventListener("dblclick", (e) => e.stopPropagation());
    }
    // Taken here, so that a page's own handlers see the key as one a control acted on.
    for (const b of [fold, button]) {
      b.addEventListener("keydown", (e) => {
        if (e.key !== "Enter" || browserKey(e)) return;
        e.preventDefault();
        b.click();
      });
    }
    fold.addEventListener("click", () => this.#fold(cell.line));
    const opener = () => this.#cells.get(cell.line.id)?.button ?? plotBox;
    asksForMenu(button, (at) => {
      const { row } = cell.line;
      return row.kind !== "more" && ("analysis" in row || "channel" in row) && this.#host.menu(row, at ?? placeAt(button), () => opener().focus({ preventScroll: true }));
    });
    button.addEventListener("click", () => {
      const { row } = cell.line;
      if (row.kind === "more") this.#fold(cell.line);
      else if ("analysis" in row || "channel" in row) this.#host.edit(row, opener);
    });
    if (grip) this.#drags(cell, grip);
    return cell;
  }

  /** The name of analysis `k`'s row, which its sheet drops down at. */
  nameOf(k: number): HTMLElement {
    const at = (cell: Cell) => cell.line.row.kind === "decoder" && cell.line.row.analysis === k;
    return [...this.#cells.values()].find(at)?.button ?? this.#host.plotBox;
  }

  /** Whether analysis `k` shows its wires and rows, and what turns that; null where it has one row alone. */
  foldOf(k: number): { readonly open: boolean; turn(): void } | null {
    const line = this.#host.plot.layout?.lines.find((l) => l.row.kind === "decoder" && l.row.analysis === k);
    if (!line?.folds) return null;
    return { open: this.#open.has(this.#host.analyses()!.analyses[k].id), turn: () => this.#fold(line) };
  }

  /** Opens or shuts what `line` stands for. Its row stays where it is on screen, and where that is
   * a cited item's rest, the item's row. */
  #fold({ row, id }: ListLine): void {
    const cited = this.#cited;
    const { plot, plotBox } = this.#host;
    const box = plotBox.parentElement!;
    const top = (e: Element) => e.getBoundingClientRect().top;
    const y = () => top(plotBox) + ((row.kind === "more" ? cited && this.#lineOf(cited.analysis, cited.lane) : plot.layout?.lines.find((l) => l.id === id))?.top ?? 0);
    const scrolls = () => box.scrollHeight > box.clientHeight;
    const was = { box: top(box), row: y(), scrolls: scrolls() };
    if (row.kind === "more") cited!.all = row.analyses.length > 0;
    else if (row.kind === "decoder") {
      const of = this.#host.analyses()!.analyses[row.analysis].id;
      if (!this.#open.delete(of)) this.#open.add(of);
    }
    this.#host.layout();
    // Once laid out, and before it is drawn: the browser may have scrolled the page to hold what
    // stands under the view.
    const held = new ResizeObserver(() => {
      held.disconnect();
      const page = scroller(box);
      page?.scrollBy(0, top(box) - was.box);
      const by = y() - was.row;
      if (was.scrolls || scrolls()) box.scrollTop += by;
      else page?.scrollBy(0, by);
    });
    held.observe(plotBox);
  }

  /** `cell`'s grip: a drag up or down shows what it moves, faded, at the place it would land, the
   * rows between sliding aside; let go, it stays there. Over the middle of another analog row, that one
   * is marked, and the two share a row once it's let go. Escape puts it back. */
  #drags(cell: Cell, grip: HTMLButtonElement): void {
    const { plotBox } = this.#host;
    let drag: { readonly pointer: number; readonly y: number; readonly channel: number; moved: boolean; onto: Row | null } | null = null;
    const channel = () => this.#listed!.blocks[cell.line.of].channels[0];
    const stop = () => {
      drag = null;
      grip.classList.remove("dragging");
      this.#moving = null;
      this.#joining.remove();
    };
    grip.addEventListener("pointerdown", (e) => {
      if (e.button !== 0 || !this.#movable(cell.line.of)) return;
      drag = { pointer: e.pointerId, y: e.clientY, channel: channel(), moved: false, onto: null };
      grip.setPointerCapture(e.pointerId);
      // Escape reaches the grip only with the focus, which Safari doesn't give a pressed button.
      grip.focus({ preventScroll: true });
      grip.classList.add("dragging");
    });
    grip.addEventListener("pointermove", (e) => {
      if (drag?.pointer !== e.pointerId) return;
      if (!drag.moved && Math.abs(e.clientY - drag.y) < DRAG_PX) return;
      const page = scroller(plotBox);
      const seen = page && page !== document.scrollingElement ? page.getBoundingClientRect() : { top: 0, bottom: innerHeight };
      if (e.clientY < seen.top + EDGE_PX) page?.scrollBy(0, -EDGE_PX / 2);
      else if (e.clientY > seen.bottom - EDGE_PX) page?.scrollBy(0, EDGE_PX / 2);
      const names = this.#host.info()!.channels;
      const from = this.#blockOf(drag.channel);
      const { head } = this.#host;
      const under = e.clientY - plotBox.getBoundingClientRect().top;
      const y = head.holds(from) ? under - head.at : under;
      drag.onto = this.#host.sharing.under(from, y, (of) => head.holds(of));
      this.#join(drag.onto);
      const order = drag.onto ? null : this.#moved(from, this.#placeAt(from, y));
      if (drag.moved && !order) return;
      drag.moved = true;
      this.#moving = { channel: drag.channel, order: order ?? this.#listed!.blocks.flatMap((b) => b.channels.map((c) => names[c].name)) };
      this.#host.layout();
    });
    const end = (e: PointerEvent) => {
      if (drag?.pointer !== e.pointerId) return;
      const { moved, channel, onto } = drag;
      const order = this.#moving?.order;
      stop();
      if (!moved) return;
      if (e.type === "pointerup" && onto) {
        this.#host.layout();
        this.#host.sharing.share(channel, onto.track.index);
      } else if (e.type === "pointerup" && order) this.#take(order, channel);
      else this.#host.layout();
    };
    grip.addEventListener("pointerup", end);
    grip.addEventListener("pointercancel", end);
    grip.addEventListener("keydown", (e) => {
      if (browserKey(e)) return;
      if (e.key === "Escape" && drag) {
        grip.releasePointerCapture(drag.pointer);
        stop();
        this.#host.layout();
      } else if (e.key === "ArrowUp" || e.key === "ArrowDown") this.moveBy(channel(), e.key === "ArrowUp" ? -1 : 1);
      else return;
      e.preventDefault();
    });
  }

  /** Marks row `r` as the one that what is dragged would join; null marks none. */
  #join(r: Row | null): void {
    if (!r) return this.#joining.remove();
    const { head, plotBox } = this.#host;
    const into = head.holds(r.line!.of) ? head.rows : plotBox;
    if (this.#joining.parentNode !== into) into.append(this.#joining);
    Object.assign(this.#joining.style, { top: `${r.line!.top}px`, height: `${r.line!.height}px` });
  }

  /** The controls where the frame drew their rows, on their way to their places. */
  follow(): void {
    const { plot } = this.#host;
    for (const { box, line, name } of this.#cells.values()) {
      if (line.row.kind === "lengths") this.#tell(name, line.row.of);
      const band = plot.list?.band ?? 0;
      const [plain, middle] = [false, plot.keyed.has(line.id)].map((keyed) => nameMiddle(line, band, keyed));
      const top = `${(plot.drawnTop(line.id) ?? line.top) + middle}px`;
      if (box.style.top !== top) box.style.top = top;
      // By finger a name over its key is pressed about its row's middle, off the row above.
      const lower = plain === middle ? "" : `${plain - middle}px`;
      if (box.style.getPropertyValue("--lower") !== lower) box.style.setProperty("--lower", lower);
    }
  }

  /** What the row of `channel`'s pulse lengths shows, for a reader who can't see it. */
  #tell(name: HTMLElement, channel: number): void {
    const { plot } = this.#host;
    const odd = plot.lengths.get(channel)?.dots?.odd ?? 0;
    const of = plot.wholeName(this.#host.info()!.channels[channel]);
    const says = odd > 0 ? trN(odd, "How long each pulse of {channel} lasts, {n} here unlike the rest", { channel: of, n: odd }) : tr("How long each pulse of {channel} lasts", { channel: of });
    if (name.ariaLabel === says) return;
    name.removeAttribute("aria-hidden");
    Object.assign(name, { role: "img", ariaLabel: says, title: says });
  }

  // Readings ------------------------------------------------------------------------------------

  /** What each row reads at the pointer, else where the selected item starts. */
  read(): void {
    const { plot } = this.#host;
    const l = plot.layout;
    const list = plot.list;
    if (!l || !list) return;
    const p = this.#host.pointer();
    const inside = p !== null && p.x >= l.plotLeft && p.x < l.plotRight;
    const item = plot.selectedItem;
    const tick = inside ? plot.tickAt(p.x) : item ? item.start : null;
    const pixel = tick === null ? null : plot.pixelAt(inside ? p.x : plot.xAt(tick));
    const taken = new Map<string, number>();
    const rows = new Map(l.rows.map((r) => [r.track.index, r]));
    for (const cell of this.#cells.values()) {
      const read = pixel === null ? null : this.#says(cell.line, rows, tick!, pixel, inside ? null : (item?.key ?? null));
      const { button, reading, line } = cell;
      const level = (line.row.kind === "channel" || line.row.kind === "wire") && (read === "high" || read === "low");
      const said = level ? saidRead(read) : read;
      // The text alone is changed, in a box of its own: as the view pans, every frame reads anew.
      const words = reading.firstChild as Text;
      if (words.data !== (said ?? "")) {
        words.data = said ?? "";
        reading.classList.toggle("two", said?.includes("\n") ?? false);
        reading.classList.toggle("says", said !== null);
      }
      // What it takes only grows while there is one, so a figure's row moves nothing as it changes.
      const had = tick === null ? 0 : (plot.readings.get(line.id) ?? 0);
      const named = line.row.kind !== "channel" && line.row.kind !== "wire";
      const across = readingEnd(line, list, l.width, this.#scaled(line)) - nameX(line, list.names);
      const room = named ? across - 8 - Math.min(plot.nameWidth(line.name), across / 2) : across;
      const width = said === null ? had : Math.max(had, Math.min(room, level ? Math.max(this.#wide(saidRead("high")), this.#wide(saidRead("low"))) : this.#wide(said)));
      // The name is drawn cut short of the reading, and its button with it.
      const most = width === 0 ? "" : `${Math.max(0, across - width)}px`;
      if (button.style.maxWidth !== most) button.style.maxWidth = most;
      if (width === 0) continue;
      taken.set(line.id, width);
      if (reading.style.width !== `${width}px`) reading.style.width = `${width}px`;
    }
    if (taken.size === plot.readings.size && [...taken].every(([id, w]) => plot.readings.get(id) === w)) return;
    plot.readings = taken;
    plot.mark();
  }

  /** The room its scale's figures have in the line over `line`'s row. */
  #scaled(line: ListLine): number {
    const { plot } = this.#host;
    return (plot.list?.band ?? 0) > 0 ? plot.scaled(line) : 0;
  }

  /** The widths readings take, by their text with every digit a 0: figures are tabular. */
  readonly #widths = new Map<string, number>();

  #wide(text: string): number {
    // A range's two ends have as many figures, but for a sign.
    const key = text.split("\n").reduce((a, b) => (b.length > a.length ? b : a)).replace(/\d/g, "0");
    let width = this.#widths.get(key);
    if (width === undefined) {
      const probe = el("span", "row-reading figures", key);
      Object.assign(probe.style, { visibility: "hidden", contain: "none" });
      const box = el("div", "row-name");
      box.append(probe);
      this.#host.plotBox.append(box);
      this.#widths.set(key, (width = Math.ceil(probe.getBoundingClientRect().width)));
      box.remove();
    }
    return width;
  }

  /** What `line` reads at `tick`, in the pixel from and to `pixel`, or of the item `key` in its own row,
   * a range's greatest over its least; null where it can't say. `rows` are the plot's by their channel. */
  #says({ row, place, height }: ListLine, rows: ReadonlyMap<number, Row>, tick: number, pixel: readonly [number, number], key: ItemKey | null): string | null {
    const { plot } = this.#host;
    if (row.kind === "channel" || row.kind === "wire") {
      // The levels' flags have its place.
      if (plot.list!.band === 0 && this.#host.levels()?.of === row.channel) return null;
      const r = rows.get(row.channel);
      const reads = r && !r.overlay ? readAt(r.track, tick, pixel) : null;
      if (!reads || reads.length === 1) return reads?.[0] ?? null;
      return plot.list!.band > 0 || plot.given.has(row.channel) ? saidReads(reads) : height >= TWO_AT ? `${reads[1]}\n${reads[0]}` : null;
    }
    if (row.kind === "more" || row.kind === "lengths" || row.kind === "levels") return null;
    const items = plot.decoded.answers[row.analysis]?.lane.items ?? [];
    if (row.kind === "bits") {
      for (const item of items) for (const part of item.start <= tick && tick < item.end ? item.parts : []) if (part.start <= tick && tick < part.end) return part.texts[0] || null;
      return null;
    }
    const stands = place!.lane === plot.decoded.specs[row.analysis]?.lead;
    const mine = items.filter((i) => i.row === place!.lane || (stands && i.wrong?.apart));
    const now = mine.filter((i) => i.start <= tick && tick < i.end);
    const at = (key && mine.find((i) => sameKey(i.key, key))) ?? now.find((i) => i.wrong?.apart) ?? now[0];
    return at?.wrong?.error[0] ?? at?.labels[0] ?? null;
  }
}
