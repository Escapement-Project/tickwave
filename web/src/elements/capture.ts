// A capture that isn't saved, in the view of the page that makes a recording of it: the view's rows
// are the table of what is taken. The page gives what stands at each row, over them and under them,
// and the view the places. What is kept is cut at the strip's two ends (trim-ends.ts), or for one channel
// in its own row (shaping.ts).

import type { Plot } from "../render/plot.ts";
import type { Loaded } from "./base.ts";
import { el } from "./dom.ts";
import type { ShapingEditor } from "./shaping.ts";

/** `view[CAPTURE](own)` puts the page's own at the rows, and gives the page what it tells the view of
 * them; with null it takes them out. As `CORNER` (corner.ts), a registered symbol, not for pages. */
export const CAPTURE: unique symbol = Symbol.for("tickwave-view/capture/1");

/** Children of the view that the page puts at its rows. */
export interface CaptureOwn {
  /** In the names' column, by the channel's name in the recording. */
  readonly rows: ReadonlyMap<string, HTMLElement>;
  /** In the band over a group's rows, by the group's name. */
  readonly heads: ReadonlyMap<string, HTMLElement>;
  /** Over the names, beside the time axis. */
  readonly all: HTMLElement;
  /** Under the rows. */
  readonly under: HTMLElement;
  /** What long names add to the names' column, CSS px. */
  readonly wider: number;
}

export interface CaptureView {
  /** The channels taken: the others are drawn pale, and what is kept is what these keep. */
  take(names: ReadonlySet<string>): void;
  /** The channel whose own ends stand in its row, null for none. */
  cut(name: string | null): void;
  /** How many edges the digital channel `name` has, null where its recording can't say. */
  edges(name: string): Promise<number | null>;
}

/** The height of a group's head band with the page's fields in it, and without. */
const HEAD_PX = 30;
const HEADS_PX = 22;

export const CAPTURE_CSS = `.row-name > slot { display: block; left: 16px; }
.making .grip { left: 2px; width: 12px; }
/* Save clear of the strip's first end. */
.making:not(.narrow) .corner .file { padding-right: 16px; }
.narrow .row-name > slot { left: 10px; }
/* A digital row's reading takes the place of its count of edges, an analog one's stands under its fields. */
.row-name[data-given] > .row-reading.says { z-index: 1; min-width: 76px; background: var(--surface, Canvas); }
.row-name[data-given=analog] > .row-reading { margin: 16px 58px 0 0; min-width: 0; background: none; }
.group-head { position: absolute; z-index: 1; display: flex; align-items: center; padding-left: 8px; background: var(--surface, Canvas); }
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
  /** The pointer is off the plot. */
  left(): void;
  loaded(): Loaded | null;
  settled(): Promise<unknown>;
  layout(): void;
}

export class Capture implements CaptureView {
  readonly #host: CaptureHost;
  readonly #foot = el("div", "capture-foot");
  readonly #past = el("div", "capture-past");
  readonly #sized: ResizeObserver;
  #own: CaptureOwn | null = null;
  #rows = new Map<string, HTMLSlotElement>();
  #heads = new Map<string, HTMLSlotElement>();
  #others: readonly HTMLElement[] = [];
  #taken: ReadonlySet<string> = new Set();
  /** The height of what stands under the rows, `+ Row` with it. */
  #under = 0;

  constructor(host: CaptureHost) {
    this.#host = host;
    this.#sized = new ResizeObserver(() => {
      const height = this.#foot.offsetHeight + this.#past.offsetHeight;
      if (height === this.#under) return;
      this.#under = height;
      host.layout();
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
    this.#host.layout();
  }

  take(names: ReadonlySet<string>): void {
    this.#taken = names;
    this.#paled();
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
    plot.headHeight = this.#own ? HEAD_PX : HEADS_PX;
    plot.invalidate();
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
    for (const [name, s] of this.#heads) {
      const h = l.heads.find((h) => h.group === name);
      if (!h) {
        s.remove();
        continue;
      }
      if (s.parentNode !== plotBox) plotBox.append(s);
      Object.assign(s.style, { top: `${h.top}px`, height: `${h.height}px`, ...(plot.list!.band > 0 ? { left: "16px", right: "10px" } : { left: `${l.plotLeft}px`, right: "" }) });
    }
    const drawn = new Set(l.rows.map((r) => r.track.channel.name));
    const past = [...this.#rows].flatMap(([name, s]) => (drawn.has(name) ? [] : [s]));
    if (past.length !== this.#past.childElementCount || past.some((s, i) => s !== this.#past.children[i])) this.#past.replaceChildren(...past);
  }
}

const childrenOf = (own: CaptureOwn): HTMLElement[] => [...own.rows.values(), ...own.heads.values(), own.all, own.under];
