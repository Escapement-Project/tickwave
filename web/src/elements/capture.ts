// A capture that isn't saved, in the view of the page that makes a recording of it: the view's rows
// are the table of what is taken. The page gives what stands at each row, over them and under them,
// and the view the places. What is kept is cut at the strip's two ends (trim-ends.ts), or for one channel
// in its own row (shaping.ts).

import type { Plot } from "../render/plot.ts";
import { DRAG_PX, type Loaded } from "./base.ts";
import { SmallCapture, type CapturePictures } from "./capture-pictures.ts";
import { el } from "./dom.ts";
import type { Listing } from "./listing.ts";
import type { Met } from "../shape-rules.ts";
import type { ShapingEditor } from "./shaping.ts";

/** `view[CAPTURE](own)` puts the page's own at the rows, and gives the page what it tells the view of
 * them; with null it takes them out. As `CORNER` (corner.ts), a registered symbol, not for pages. */
export const CAPTURE: unique symbol = Symbol.for("tickwave-view/capture/1");

/** Children of the view that the page puts at its rows. */
export interface CaptureOwn {
  /** In the names' column, by the channel's name in the recording. One has `data-levels` while the flags of
   * two levels stand over all but its name there. */
  readonly rows: ReadonlyMap<string, HTMLElement>;
  /** Across the band over a group's rows, by the group's name. The band drags the group, under a field
   * of the page's too, where that lets a press through until it has the focus. */
  readonly heads: ReadonlyMap<string, HTMLElement>;
  /** Over the names, beside the time axis. */
  readonly all: HTMLElement;
  /** Under the rows. */
  readonly under: HTMLElement;
  /** What long names add to the names' column, CSS px. */
  readonly wider: number;
  /** Has the reader type another name for channel `name` in its row. */
  rename(name: string): void;
  /** By a group's name, the edges that met as it was let go, in ticks of its recording, and `met` as
   * two do or those lie on each other no more. */
  readonly mets: ReadonlyMap<string, Met>;
  met(group: string, met: Met | null): void;
}

export interface CaptureView {
  /** The channels taken: the others are drawn pale, what is kept is what these keep, and a note goes
   * by these. */
  take(names: ReadonlySet<string>): void;
  /** The ticks a note on `channels`, none for every one, that measures `measure` is drawn moved by. */
  movedBy(channels: readonly string[], measure?: string): number;
  /** The groups whose rows are put away under their heads. */
  fold(names: ReadonlySet<string>): void;
  /** The channel whose own ends stand in its row, null for none. */
  cut(name: string | null): void;
  /** How many edges the digital channel `name` has, null where its recording can't say. */
  edges(name: string): Promise<number | null>;
  readonly pictures: CapturePictures;
}

/** The height of a group's head band with the page's fields in it, on a phone in two lines, and without. */
const HEAD_PX = { wide: 32, narrow: 48 } as const;
const HEADS_PX = 22;

export const CAPTURE_CSS = `.row-name > slot { display: block; left: 16px; }
.making .grip { left: 2px; width: 12px; }
/* A finger that pans would take hold of it: a channel's time is in its sheet too. */
@media (pointer: coarse) { .making .grip:not(.head) { display: none; } }
/* A recording's band across the plot, which moves all of it. */
.making .grip.head { left: var(--column, 0px); right: 10px; width: auto; box-sizing: border-box; border: solid var(--hair, GrayText); border-width: 1px 0; border-radius: 0; touch-action: pan-y; }
.making .grip.head::after { inset: 0; height: auto; margin: 0; opacity: .45; background: radial-gradient(circle, var(--ink-2, GrayText) .8px, transparent 1.1px) 0 0 / 5px 5px; }
.making .grip.head:is(:hover, .dragging)::after { opacity: .8; }
/* Save clear of the strip's first end. */
.making:not(.narrow) .corner .file { padding-right: 16px; }
.narrow .row-name > slot { left: 10px; }
/* A digital row's reading takes the place of its count of edges, an analog one's stands under its fields. */
.row-name[data-given] > .row-reading.says { z-index: 1; min-width: 76px; background: var(--surface, Canvas); }
.row-name[data-given=analog] > .row-reading { margin: 16px 58px 0 0; min-width: 0; background: none; }
.group-head { position: absolute; z-index: 1; display: block; left: 0; right: 10px; pointer-events: none; }
.capture-all { position: absolute; left: 0; top: 100%; width: var(--column); height: 24px; box-sizing: border-box; padding-left: 16px; display: flex; align-items: center; }
.narrow .capture-all, .viewer.persisting :is(.capture-all, .capture-foot > slot, .capture-past) { display: none; }
.capture-foot { flex: none; display: flex; flex-wrap: wrap; align-items: center; }
.capture-foot > slot { display: block; flex: 1 1 320px; min-width: 0; padding: 4px 12px; }
/* The rows a canvas has no room for. */
.capture-past { flex: none; display: grid; gap: 6px; padding: 6px 16px; }
.capture-past > slot { display: block; height: 28px; max-width: 440px; }
.capture-past:empty { display: none; }
@media print { .capture-foot, .capture-past, .capture-all { display: none; } }
`;

export interface CaptureHost {
  readonly plot: Plot;
  readonly plotBox: HTMLElement;
  /** What the rows scroll in, `+ Row` under them, and what stands over the time axis. */
  readonly scroll: HTMLElement;
  readonly addRow: HTMLElement;
  readonly over: HTMLElement;
  readonly editor: ShapingEditor;
  /** Where the form that makes a digital channel stands, while there is one. */
  levels(): Listing["levels"];
  /** The pointer is off the plot. */
  left(): void;
  loaded(): Loaded | null;
  settled(): Promise<unknown>;
  layout(): void;
  fail(e: unknown): void;
}

export class Capture implements CaptureView {
  readonly pictures: CapturePictures;
  readonly #host: CaptureHost;
  readonly #foot = el("div", "capture-foot");
  readonly #past = el("div", "capture-past");
  readonly #sized: ResizeObserver;
  #own: CaptureOwn | null = null;
  #rows = new Map<string, HTMLSlotElement>();
  #heads = new Map<string, HTMLSlotElement>();
  #others: readonly HTMLElement[] = [];
  #taken: ReadonlySet<string> = new Set();
  #shut: ReadonlySet<string> = new Set();
  /** The height of what stands under the rows, `+ Row` with it. */
  #under = 0;

  constructor(host: CaptureHost) {
    this.#host = host;
    this.pictures = new SmallCapture(() => {
      const [l, { palette }] = [host.loaded(), host.plot];
      return l && palette && { source: l.source, info: l.info, palette };
    }, (e) => host.fail(e));
    this.#fieldsOnBands();
    this.#sized = new ResizeObserver(() => {
      const height = this.#foot.offsetHeight + this.#past.offsetHeight;
      if (height === this.#under) return;
      this.#under = height;
      host.layout();
    });
  }

  /** A press on a field the page has over a group's band is the band's, to drag it from there too;
   * let go with nothing moved, it is the field's. Enter there gives the focus to the band, whose
   * arrows go on from what was typed. */
  #fieldsOnBands(): void {
    const { plotBox } = this.#host;
    let [x, y, on, was] = [0, 0, null as HTMLInputElement | null, ""];
    plotBox.addEventListener("pointerdown", (e) => {
      [x, y, on] = [e.clientX, e.clientY, null];
      if (!(e.target as Element).matches(".grip.head")) return;
      const labels = [...(this.#own?.heads.values() ?? [])].flatMap((head) => [...head.querySelectorAll("label")]);
      const at = labels.find((f) => {
        const r = f.getBoundingClientRect();
        return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
      });
      on = at?.querySelector("input") ?? null;
      was = on?.value ?? "";
    }, true);
    plotBox.addEventListener("click", (e) => {
      if (on?.value === was && Math.hypot(e.clientX - x, e.clientY - y) <= DRAG_PX) on.select();
      on = null;
    });
    plotBox.addEventListener("keydown", (e) => {
      const head = e.key === "Enter" && !e.isComposing ? [...(this.#own?.heads ?? [])].find(([, head]) => head.contains(e.target as Node)) : undefined;
      if (!head || !(e.target instanceof HTMLInputElement)) return;
      e.preventDefault();
      plotBox.querySelector<HTMLElement>(`.grip.head[data-group="${CSS.escape(head[0])}"]`)?.focus();
    });
  }

  /** What the page gave, null for a view of a recording. */
  get own(): CaptureOwn | null {
    return this.#own;
  }

  get taken(): ReadonlySet<string> {
    return this.#taken;
  }

  /** What stands under the rows takes, null for a view of a recording. */
  get under(): number | null {
    return this.#own && this.#under;
  }

  give(own: CaptureOwn | null, view: HTMLElement): void {
    const { scroll, addRow, over } = this.#host;
    for (const s of [...this.#rows.values(), ...this.#heads.values(), ...this.#others]) s.remove();
    for (const e of this.#own ? childrenOf(this.#own) : []) if (e.parentNode === view) e.remove();
    this.#sized.disconnect();
    this.#own = own;
    this.#rows.clear();
    this.#heads.clear();
    this.#host.editor.cut = own ? null : undefined;
    if (!own) {
      this.#host.editor.taken = null;
      scroll.append(addRow);
      this.#foot.remove();
      this.#past.remove();
      this.#paled();
      this.#host.layout();
      return;
    }
    let n = 0;
    const slot = (e: HTMLElement, cls: string) => {
      const s = el("slot", cls);
      e.slot = s.name = `capture-${n++}`;
      // The plot's handlers read, place cursors, pan, zoom and open menus: none of that on what the page put here.
      for (const type of ["pointerdown", "pointermove", "dblclick", "contextmenu"]) s.addEventListener(type, (e) => e.stopPropagation());
      s.addEventListener("pointerenter", () => this.#host.left());
      return s;
    };
    this.#rows = new Map([...own.rows].map(([name, e]) => [name, slot(e, "")]));
    this.#heads = new Map([...own.heads].map(([name, e]) => [name, slot(e, "group-head")]));
    const [all, under] = [slot(own.all, "capture-all"), slot(own.under, "")];
    this.#others = [all, under];
    over.append(all);
    this.#foot.replaceChildren(addRow, under);
    scroll.append(this.#past, this.#foot);
    view.append(...childrenOf(own));
    for (const e of [this.#foot, this.#past]) this.#sized.observe(e);
    this.#under = this.#foot.offsetHeight;
    this.take(this.#taken);
    this.#host.editor.mets = own.mets;
    this.#host.layout();
  }

  /** Before the plot is laid out. */
  room(narrow: boolean): void {
    const { plot } = this.#host;
    plot.headHeight = this.#own ? HEAD_PX[narrow ? "narrow" : "wide"] : HEADS_PX;
    plot.headsGiven = this.#own !== null;
  }

  take(names: ReadonlySet<string>): void {
    this.#taken = this.#host.editor.taken = names;
    this.#paled();
  }

  movedBy(channels: readonly string[], measure?: string): number {
    return this.#host.editor.movedBy(channels, measure);
  }

  fold(names: ReadonlySet<string>): void {
    this.#shut = names;
    this.#host.layout();
  }

  /** The groups whose rows are put away. */
  get shut(): ReadonlySet<string> {
    return this.#shut;
  }

  cut(name: string | null): void {
    this.#host.editor.cut = name === null ? null : this.#index(name);
  }

  async edges(name: string): Promise<number | null> {
    // Once the rows are drawn, which it would hold up.
    await this.#host.settled();
    const [l, c] = [this.#host.loaded(), this.#index(name)];
    return l && c >= 0 ? ((await l.source.edgeCount?.(c, 0, l.info.length).catch(() => null)) ?? null) : null;
  }

  /** -1 for a name that no channel has. */
  #index(name: string): number {
    return this.#host.loaded()?.info.channels.findIndex((c) => c.name === name) ?? -1;
  }

  /** Has the plot leave out the names the page writes itself, and draw what isn't taken pale. */
  #paled(): void {
    const { plot } = this.#host;
    const channels = this.#host.loaded()?.info.channels ?? [];
    const those = (is: (name: string) => boolean) => new Set(channels.flatMap(({ name }, i) => (this.#own && is(name) ? [i] : [])));
    plot.given = those((name) => this.#own!.rows.has(name));
    plot.pale = those((name) => !this.#taken.has(name));
    plot.invalidate();
  }

  /** Has channel `c` named otherwise, null where the page has no field for its name. */
  rename(c: number): (() => void) | null {
    const name = this.#host.loaded()?.info.channels[c].name;
    return name !== undefined && this.#own?.rows.has(name) ? () => this.#own?.rename(name) : null;
  }

  /** What stands at channel `c`'s row. */
  row(c: number): HTMLSlotElement | null {
    const name = this.#host.loaded()?.info.channels[c].name;
    return (name !== undefined && this.#rows.get(name)) || null;
  }

  /** The groups' heads where the plot laid them out, and the rows it had no room for. */
  place(): void {
    const { plot, plotBox } = this.#host;
    const l = plot.layout;
    if (!this.#own || !l) return;
    this.#paled();
    plotBox.style.setProperty("--column", `${l.plotLeft}px`);
    for (const [name, s] of this.#heads) {
      const h = l.heads.find((h) => h.group === name);
      if (!h) {
        s.remove();
        continue;
      }
      if (s.parentNode !== plotBox) plotBox.append(s);
      Object.assign(s.style, { top: `${h.top}px`, height: `${h.height}px` });
    }
    const drawn = new Set(l.rows.map((r) => r.track.channel.name));
    // Those of a group that is shut are put away, not left over.
    const { channels } = this.#host.loaded()!.info;
    for (const [i, group] of plot.groups) if (this.#shut.has(group)) drawn.add(channels[i].name);
    // Nor is the one that the form of two levels stands in the place of.
    const levels = this.#host.levels();
    if (levels?.instead != null) drawn.add(channels[levels.instead].name);
    for (const [name, e] of this.#own.rows) e.toggleAttribute("data-levels", plot.list!.band === 0 && levels !== null && name === channels[levels.of].name);
    const past = [...this.#rows].flatMap(([name, s]) => (drawn.has(name) ? [] : [s]));
    if (past.length !== this.#past.childElementCount || past.some((s, i) => s !== this.#past.children[i])) this.#past.replaceChildren(...past);
  }
}

const childrenOf = (own: CaptureOwn): HTMLElement[] => [...own.rows.values(), ...own.heads.values(), own.all, own.under];
