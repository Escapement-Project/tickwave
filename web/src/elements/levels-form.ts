// The form that makes a digital channel from an analog one: two levels on the trace itself
// (level-lines.ts), and under its row what they give (levels-trace.ts), where the new row will stand.

import { browserKey } from "../keys.ts";
import { formatCount } from "../readouts.ts";
import type { ListLine } from "../render/listed.ts";
import type { Row, RowRange } from "../render/plot.ts";
import { PADDING } from "../render/row-trace.ts";
import { isAbort, type Thresholds } from "../source.ts";
import { digitalName, levelSays, levelScale, levelTo, onStep, type End, type LevelScale } from "../two-levels.ts";
import { el, held } from "./dom.ts";
import { byFinger } from "./finger.ts";
import { LEVEL_LINES_CSS, LevelLines, placeIn } from "./level-lines.ts";
import { LEVELS_TRACE_CSS, LevelsEdge, LevelsTrace, type EdgePlace, type LevelsTraceHost, type TraceOf } from "./levels-trace.ts";
import type { Point } from "./menu.ts";
import { closeButton } from "./sheet.ts";
import { tr, trN } from "../tr.ts";

/** A digital channel as the form asks for it: its name, and the channel it is from by its own. */
export interface DigitalAsk extends Thresholds {
  readonly name: string;
  readonly from: string;
}

/** What a page makes digital channels with. */
export interface DigitalRows {
  /** The names of the channels there are. */
  names(): readonly string[];
  /** Adds one, in the place of the channel `instead` where that isn't null, or answers why it can't. */
  add(asked: DigitalAsk, instead: string | null): Promise<string | null>;
}

export interface LevelsFormHost extends LevelsTraceHost {
  readonly loaded: () => TraceOf["loaded"] | null;
  /** Null where the page makes none. */
  page(): DigitalRows | null;
  /** Has channel `name` a row in the timeline. */
  shows(name: string): void;
  layout(): void;
  /** Scrolls `of` into sight. */
  see(of: HTMLElement): void;
  hideProbe(): void;
}

/** How long the levels rest before their edges are counted, ms. */
const REST_MS = 250;
/** How high its controls are, for a finger too, and what stands around them and the trace, CSS pixels. */
const [HIGH, HIGH_BY_FINGER] = [28, 44];
const [TOP, GAP, FOOT] = [3, 4, 6];
const [TRACE, TRACE_UNDER] = [82, 68];
const WAITS = "…";

export const LEVELS_FORM_CSS = `${LEVEL_LINES_CSS}${LEVELS_TRACE_CSS}
.levels-row { position: absolute; left: 0; width: 100%; box-sizing: border-box; border-bottom: 1px solid var(--hair, GrayText); font-size: 13px; cursor: default; outline: none; }
.levels-row > .says { position: absolute; right: 10px; display: flex; flex-wrap: wrap; align-items: center; gap: ${GAP}px 14px; color: var(--ink-2, GrayText); }
.levels-row .says > div { display: flex; align-items: center; gap: 7px; }
.levels-row .acts { flex: 1 1 0; justify-content: flex-end; }
.levels-row label { display: flex; align-items: center; gap: 7px; white-space: nowrap; }
.levels-row input { box-sizing: border-box; height: var(--high); min-height: 0; padding: 0 8px; border: 1px solid var(--rule, GrayText); border-radius: 6px; background: var(--raised, Canvas); color: var(--ink, CanvasText); font: inherit; user-select: text; -webkit-user-select: text; }
.levels-row label input { width: 84px; min-width: 74px; font: 500 12.5px var(--font-figures, ui-monospace, monospace); font-variant-numeric: tabular-nums; }
.levels-row input[aria-invalid] { text-decoration: underline wavy; }
.levels-row > .called { position: absolute; font-weight: 600; }
.levels-row .count { display: flex; gap: 6px; white-space: nowrap; }
.levels-row .count b { text-align: right; font-size: 13px; color: var(--ink, CanvasText); }
.levels-row .why { flex: 0 1 auto; min-width: 0; max-height: var(--high); overflow: auto; margin: 0; line-height: 1.2; color: var(--ink, CanvasText); overflow-wrap: anywhere; }
.levels-row .add { flex: none; height: var(--high); margin-left: 1px; padding: 0 14px; border: 0; background: var(--ink, CanvasText); color: var(--page, Canvas); font-weight: 500; }
.levels-row .add:disabled { background: var(--ink, CanvasText); }
.levels-row .close { width: var(--high); height: var(--high); border: 1px solid var(--rule, GrayText); }
.levels-row .close:disabled { opacity: .45; }
.levels-row.over .says { right: 8px; }
.levels-row.over .fields { flex: 1 0 100%; }
.levels-row.over .count { margin-right: auto; }
@media print { .levels-over, .levels-row { display: none; } }
`;

/** The channel being made. */
interface On {
  readonly channel: number;
  /** The one it goes in the place of. */
  readonly instead: string | null;
  at: Thresholds | null;
  /** Its first levels are asked for. */
  asked: boolean;
  /** Stops what is asked for it alone. */
  readonly stop: AbortController;
}

/** Where its parts are: its row and that of its trace, each `slid` from its place as the plot draws it. */
interface Stands {
  readonly line: ListLine;
  readonly row: Row;
  readonly range: RowRange | null;
  readonly slid: { readonly line: number; readonly row: number };
}

export class LevelsForm {
  readonly el = el("div", "levels-row");
  readonly #host: LevelsFormHost;
  readonly #lines: LevelLines;
  readonly #trace: LevelsTrace;
  readonly #edge: LevelsEdge;
  readonly #name = el("input", "called");
  readonly #says = el("div", "says");
  readonly #fields: Readonly<Record<End, HTMLInputElement>>;
  readonly #count = el("span", "count");
  readonly #number = el("b", "figures", WAITS);
  readonly #why = el("p", "why");
  readonly #add = el("button", "add");
  readonly #close = closeButton(() => this.shut(true));
  #on: On | null = null;
  #scale: LevelScale | null = null;
  /** The characters of the longest that a level has read since it opened, or can at the scale's ends: a drag
   * changes the width of nothing. */
  #widest = 0;
  /** The fields that say what the reader typed, not yet what they come to. */
  readonly #typed = new Set<HTMLInputElement>();
  /** The channel is on its way. */
  #busy = false;
  /** How many lines its words and controls take. */
  #deep = 1;
  #resting: { readonly timer: ReturnType<typeof setTimeout>; readonly stop: AbortController } | null = null;
  /** The view is drawn without it. */
  #aside = false;

  constructor(host: LevelsFormHost) {
    this.#host = host;
    this.#lines = new LevelLines({ still: () => this.#busy, pressed: () => this.#pressed(), moved: (at) => this.#to(at) });
    const own = { ...host, fail: (e: unknown) => this.#refuse(e instanceof Error ? e.message : String(e)) };
    this.#trace = new LevelsTrace(own);
    this.#edge = new LevelsEdge(own, () => this.#edgePlace());
    this.#fields = { high: this.#field("high"), low: this.#field("low") };
    this.#make();
  }

  /** Where its row stands among the others; null while there is none. */
  get listed(): { readonly of: number; readonly under: number; readonly instead: number | null } | null {
    const [on, l] = [this.#on, this.#host.loaded()];
    if (!on || !l || this.#aside) return null;
    const instead = l.info.channels.findIndex((c) => c.name === on.instead);
    return { of: on.channel, under: this.#host.plot.rowHolding(on.channel), instead: instead < 0 ? null : instead };
  }

  /** Whether what lies at the pointer is said by it. */
  get reads(): boolean {
    return this.#edge.found || this.#lines.held;
  }

  /** Whether `channel` can have one made from it, or is one so made whose levels can be others. */
  can(channel: number): boolean {
    const l = this.#host.loaded();
    const c = l?.info.channels[channel];
    if (!l || !c || !this.#host.page() || !l.source.crossingTrace) return false;
    return c.kind === "analog" || (c.kind === "digital" && l.info.channels.some((x) => x.name === c.levels?.of));
  }

  /** Opens on analog `channel`, or for one made so on the trace it is from, as it was made. */
  open(channel: number): void {
    const host = this.#host;
    if (this.#busy || !this.can(channel)) return;
    const { info } = host.loaded()!;
    const c = info.channels[channel];
    const levels = c.kind === "digital" ? c.levels! : null;
    const from = levels ? info.channels.findIndex((x) => x.name === levels.of) : channel;
    const of = info.channels[from];
    const instead = levels && c.name;
    if (this.#on?.channel === from && this.#on.instead === instead) return this.el.focus({ preventScroll: true });
    this.#end();
    const at = levels && { low: Number(levels.low), high: Number(levels.high) };
    this.#on = { channel: from, instead, at, asked: at !== null, stop: new AbortController() };
    this.#name.value = levels ? host.plot.shownName(c) : digitalName(host.plot.shownName(of), host.page()!.names());
    this.#add.textContent = levels ? tr("Change the row") : tr("Add the row");
    this.#number.style.minWidth = `${formatCount(of.kind === "analog" ? of.count : 0).length}ch`;
    this.el.setAttribute("aria-label", tr("Digital from {name}", { name: host.plot.shownName(of) }));
    this.#put(this.#lines.el, -1);
    this.#put(this.el, -1);
    host.shows(of.name);
    host.layout();
    this.follow();
    host.see(this.el);
    if (at) this.#changed();
    if (at) this.#lines.focus("high");
    else this.el.focus({ preventScroll: true });
  }

  /** Puts it away and leaves all as it was, with `focus` the focus on the plot; nothing while its channel is
   * on the way. False where it isn't open. */
  shut(focus: boolean): boolean {
    if (!this.#on) return false;
    if (this.#busy) return true;
    this.#end();
    this.#host.layout();
    if (focus) this.#host.plotBox.focus({ preventScroll: true });
    return true;
  }

  /** Another recording comes. */
  forget(): void {
    this.#busy = false;
    this.#end();
  }

  /** Has `make` draw the view without it. */
  without<T>(make: () => T): T {
    if (!this.#on) return make();
    this.#aside = true;
    this.#host.layout();
    try {
      return make();
    } finally {
      this.#aside = false;
      this.#host.layout();
    }
  }

  async settled(): Promise<void> {
    await this.#trace.settled();
  }

  /** How tall its row is, `wide` beside the names: under the line with its name on a phone, `band` high. */
  height(band: number, wide: number): number {
    if (!this.#on) return 0;
    this.el.classList.toggle("over", band > 0);
    this.el.style.setProperty("--high", `${this.#high}px`);
    const one = [this.#says.firstElementChild as HTMLElement, this.#count, this.#add, this.#close].reduce((sum, e) => sum + e.offsetWidth + 7, 0);
    // With its ends' room, and what the fields keep off the count.
    this.#deep = band > 0 ? 3 : one + 18 > wide ? 2 : 1;
    return this.#traceTop + this.#traceHigh + FOOT - band;
  }

  /** The plot has drawn: puts its parts where the rows are, and asks for what they show. */
  follow(): void {
    const on = this.#on;
    if (!on || this.#aside) return;
    const s = this.#stands();
    // The reader put its trace's row away.
    if (!s) return void this.shut(false);
    const { plot } = this.#host;
    const { plotLeft: left, plotRight: right } = plot.layout!;
    const { line, row, range, slid } = s;
    this.#put(this.#lines.el, row.line!.of);
    this.#put(this.el, line.of);
    Object.assign(this.#lines.el.style, { top: `${row.top + slid.row}px` });
    Object.assign(this.el.style, { top: `${line.top + slid.line}px`, height: `${line.height}px` });
    const over = plot.list!.band > 0;
    Object.assign(this.#name.style, over ? { left: "8px", right: "8px", width: "auto", top: `${TOP}px` } : { left: "17px", right: "auto", width: `${Math.min(150, left - 17 - 12)}px`, top: `${this.#traceTop + (this.#traceHigh - this.#high) / 2}px` });
    Object.assign(this.#says.style, { left: `${over ? 8 : left + 8}px`, top: `${over ? TOP + this.#high + GAP : TOP}px` });
    Object.assign(this.#trace.el.style, { left: `${left}px`, width: `${right - left}px`, top: `${this.#traceTop}px`, height: `${this.#traceHigh}px` });
    const c = this.#host.loaded()!.info.channels[on.channel];
    if (!range || c.kind !== "analog") return this.#lines.show(null);
    this.#scale = levelScale(range, row.height - 2 * PADDING, c.unit);
    if (!on.asked) void this.#starts(on, this.#scale);
    this.#show();
    // The fields can take another width on another scale.
    if (this.height(plot.list!.band, plot.layout!.width - left) !== line.height - plot.list!.band) this.#host.layout();
  }

  /** The pointer is at `p` in the plot, or off it: on the two rows, but for their controls, it looks for an
   * edge. */
  point(p: Point | null): void {
    const [on, l] = [this.#on, this.#host.loaded()];
    if (!on) return;
    const s = p && l && on.at && !this.#lines.held ? this.#stands() : null;
    if (!s || !p) return this.#edge.point(null);
    const { plotLeft, plotRight } = this.#host.plot.layout!;
    const { row, line } = s;
    const onTrace = p.y >= row.top && p.y < row.top + row.height && !this.#lines.on(p.y - row.top);
    const onNew = p.y >= line.top + this.#traceTop && p.y < line.top + line.height;
    const at = p.x >= plotLeft && p.x <= plotRight && (onTrace || onNew);
    this.#edge.point(at ? { loaded: l!, channel: on.channel, at: on.at!, x: p.x } : null);
  }

  get #high(): number {
    return byFinger() ? HIGH_BY_FINGER : HIGH;
  }

  get #traceTop(): number {
    return TOP + this.#deep * (this.#high + GAP) - 1;
  }

  get #traceHigh(): number {
    return this.#deep > 1 ? TRACE_UNDER : TRACE;
  }

  #stands(): Stands | null {
    const { plot } = this.#host;
    const line = plot.layout?.lines.find(({ row }) => row.kind === "levels");
    const { channel } = this.#on!;
    for (const row of plot.layout?.rows ?? []) {
      const own = row.overlay?.traces.find((t) => t.track.index === channel);
      if (!line || !(row.overlay ? own : row.track.index === channel)) continue;
      const slid = (at: ListLine) => (plot.drawnTop(at.id) ?? at.top) - at.top;
      return { line, row, range: (own ?? row).range ?? null, slid: { line: slid(line), row: slid(row.line!) } };
    }
    return null;
  }

  #edgePlace(): EdgePlace | null {
    const s = this.#on && this.#stands();
    if (!s?.range) return null;
    const { range } = s;
    const y = (value: number) => s.row.top + s.slid.row + placeIn(value, range, s.row.height);
    return { y, trace: { top: s.line.top + s.slid.line + this.#traceTop, height: this.#traceHigh } };
  }

  #put(part: HTMLElement, of: number): void {
    const { head, plotBox } = this.#host;
    const into = of >= 0 && head.holds(of) ? head.rows : plotBox;
    if (part.parentNode !== into) into.insertBefore(part, into.querySelector(":scope > .hint"));
  }

  /** The channel's own levels, or for one at one value alone the middle of what its row shows. */
  async #starts(on: On, scale: LevelScale): Promise<void> {
    on.asked = true;
    const { source } = this.#host.loaded()!;
    try {
      const rests = await source.rests!(on.channel, scale.step, on.stop.signal);
      if (this.#on !== on || on.at) return;
      const middle = onStep((scale.lo + scale.hi) / 2, scale);
      const focused = (this.el.getRootNode() as ShadowRoot).activeElement === this.el;
      this.#to(rests ? { low: rests.low, high: rests.high } : { low: middle, high: middle });
      if (focused) this.#lines.focus("high");
    } catch (e) {
      if (!isAbort(e)) this.#refuse(e instanceof Error ? e.message : String(e));
    }
  }

  #to(at: Thresholds): void {
    const on = this.#on!;
    if (on.at?.low === at.low && on.at.high === at.high) return;
    on.at = at;
    this.#changed();
  }

  #changed(): void {
    this.#edge.point(null);
    this.#rest();
    this.#show();
  }

  /** The levels, the fields and the trace as the levels are. */
  #show(): void {
    const [on, scale, l, s] = [this.#on, this.#scale, this.#host.loaded(), this.#stands()];
    if (!on || !scale || !l || !s) return;
    const { plotLeft: left, plotRight: right } = this.#host.plot.layout!;
    const values = [onStep(scale.lo, scale), onStep(scale.hi, scale), ...(on.at ? [on.at.low, on.at.high] : [])];
    this.#widest = Math.max(this.#widest, ...values.map((v) => levelSays(v, scale).length));
    this.#lines.show(on.at && { at: on.at, scale, widest: this.#widest, height: s.row.height, left, right });
    for (const end of ["high", "low"] as const) {
      const field = this.#fields[end];
      const says = on.at ? levelSays(on.at[end], scale) : "";
      field.style.width = `calc(${this.#widest}ch + 20px)`;
      if (!this.#typed.has(field) && field.value !== says) field.value = says;
    }
    this.#add.disabled = this.#busy || on.at === null;
    this.#trace.show(on.at && { loaded: l, channel: on.channel, at: on.at }, this.#traceHigh);
  }

  /** Counts the edges once the levels rest. */
  #rest(): void {
    this.#still();
    this.#refuse(null);
    this.#counted(null);
    const on = this.#on!;
    const stop = new AbortController();
    const count = async () => {
      try {
        const n = await this.#host.loaded()!.source.crossingCount!(on.channel, on.at!, stop.signal);
        if (!stop.signal.aborted) this.#counted(n);
      } catch (e) {
        if (!stop.signal.aborted && !isAbort(e)) this.#refuse(e instanceof Error ? e.message : String(e));
      }
    };
    this.#resting = { stop, timer: setTimeout(() => void count(), REST_MS) };
  }

  #still(): void {
    clearTimeout(this.#resting?.timer);
    this.#resting?.stop.abort();
    this.#resting = null;
  }

  /** How many edges there are; null while that isn't known. */
  #counted(n: number | null): void {
    this.#number.textContent = n === null ? WAITS : formatCount(n);
    this.#count.replaceChildren(this.#number, held(trN(n ?? 0, "edge", "edges"), [trN(1, "edge", "edges"), trN(2, "edge", "edges")]));
  }

  /** Says why something can't be, in the place of the count. */
  #refuse(why: string | null): void {
    this.#why.textContent = why ?? "";
    this.#why.hidden = why === null;
    this.#count.hidden = why !== null;
  }

  #pressed(): void {
    this.#edge.point(null);
    this.#host.hideProbe();
  }

  #field(end: End): HTMLInputElement {
    const field = el("input", null);
    Object.assign(field, { type: "text", spellcheck: false, autocomplete: "off" });
    field.addEventListener("input", () => void this.#read(end, field));
    field.addEventListener("blur", () => this.#set(field));
    return field;
  }

  /** The level moves to what is typed as soon as that reads as one, and no further than the other. */
  async #read(end: End, field: HTMLInputElement): Promise<void> {
    const [on, scale] = [this.#on!, this.#scale];
    const { source } = this.#host.loaded()!;
    if (!on.at || !scale || !source.level) return;
    this.#typed.add(field);
    const text = field.value;
    const level = await source.level(on.channel, text.trim(), levelSays(on.at[end], scale));
    if (this.#on !== on || field.value !== text || !this.#typed.has(field) || this.#busy) return;
    const to = level?.value ?? null;
    if (to === null) return field.setAttribute("aria-invalid", "true");
    field.removeAttribute("aria-invalid");
    this.#to(levelTo(on.at, end, to));
  }

  /** The field says the level as it is. */
  #set(field: HTMLInputElement): void {
    this.#typed.delete(field);
    field.removeAttribute("aria-invalid");
    this.#show();
  }

  #make(): void {
    const { high, low } = this.#fields;
    const said = { role: "group", tabindex: "-1", part: "levels-row" };
    for (const [name, value] of Object.entries(said)) this.el.setAttribute(name, value);
    Object.assign(this.#name, { type: "text", spellcheck: false, autocomplete: "off", ariaLabel: tr("Name") });
    this.#add.type = "button";
    this.#count.setAttribute("role", "status");
    this.#why.setAttribute("role", "alert");
    const label = (word: string, field: HTMLInputElement) => {
      const of = el("label", null, word);
      of.append(field);
      return of;
    };
    const [fields, acts] = [el("div", "fields"), el("div", "acts")];
    fields.append(label(tr("High from"), high), label(tr("and low from"), low));
    acts.append(this.#count, this.#why, this.#add, this.#close);
    this.#says.append(fields, acts);
    this.el.append(this.#name, this.#says, this.#trace.el);
    // The plot takes no gesture that begins on them, nor its menu.
    for (const part of [this.#name, this.#says]) for (const type of ["pointerdown", "dblclick", "contextmenu"]) part.addEventListener(type, (e) => e.stopPropagation());
    this.#name.addEventListener("input", () => this.#refuse(null));
    this.#add.addEventListener("click", () => void this.#submit());
    this.el.addEventListener("keydown", (e) => {
      if (browserKey(e)) return;
      e.stopPropagation();
      if (e.key === "Escape") {
        e.preventDefault();
        this.shut(true);
      } else if (e.key === "Enter" && !e.isComposing && e.target instanceof HTMLInputElement) {
        e.preventDefault();
        if (e.target === this.#name) void this.#submit();
        else this.#set(e.target);
      }
    });
  }

  async #submit(): Promise<void> {
    const [on, l, page] = [this.#on, this.#host.loaded(), this.#host.page()];
    if (!on?.at || !l || !page || this.#busy) return;
    const { channels } = l.info;
    this.#name.value = this.#name.value.trim() || on.instead || digitalName(this.#host.plot.shownName(channels[on.channel]), page.names());
    this.#holds(true);
    this.#refuse(null);
    let why: string | null;
    try {
      why = await page.add({ name: this.#name.value, from: channels[on.channel].name, ...on.at }, on.instead);
    } catch (e) {
      why = e instanceof Error ? e.message : String(e);
    }
    if (this.#on !== on) return;
    this.#holds(false);
    if (why === null) return void this.shut(true);
    this.#refuse(why);
    this.#add.focus({ preventScroll: true });
  }

  /** All of it holds still while its channel is on the way. */
  #holds(busy: boolean): void {
    this.#busy = busy;
    for (const field of [this.#name, ...Object.values(this.#fields)]) field.readOnly = busy;
    this.#close.disabled = busy;
    this.#show();
  }

  #end(): void {
    this.#still();
    this.#on?.stop.abort();
    this.#edge.point(null);
    this.#trace.show(null, 0);
    this.#on = this.#scale = null;
    this.#widest = 0;
    this.#typed.clear();
    for (const field of Object.values(this.#fields)) {
      field.value = "";
      field.removeAttribute("aria-invalid");
    }
    this.#counted(null);
    this.#refuse(null);
    this.#lines.show(null);
    this.#lines.el.remove();
    this.el.remove();
  }
}
