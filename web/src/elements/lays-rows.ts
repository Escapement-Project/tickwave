// The rows of a persistence view that a reader sets up: the × at each name, which takes its row away,
// and "+ Row" under them with the channels that have none, each as it looks laid over itself.

import type { Name } from "../render/names.ts";
import { CROSS, type PersistencePlot } from "../render/persistence.ts";
import { el, sayName, sayWhole } from "./dom.ts";
import { FINGER_PX } from "./finger.ts";
import { icon } from "./icons.ts";
import type { LayPictures } from "./lay-pictures.ts";
import type { Lays } from "./lays.ts";
import { ownGestures } from "./lays-line.ts";
import { Sheet } from "./sheet.ts";
import { tr, trN } from "../tr.ts";

export interface LaysRowsHost {
  readonly root: ShadowRoot;
  readonly plotBox: HTMLElement;
  readonly pictures: LayPictures;
  /** The plot of the view that shows. */
  plot(): PersistencePlot | null;
  nameOf(channel: string): Name;
}

/** `TRACES_AT_MOST`, crates/format/src/annotations/persistence.rs. */
const MOST = 16;
/** What the names keep of a line of the list, and how high its picture is, CSS px. */
const NAME = 74;
const PICTURE = 24;

export const LAYS_ROWS_CSS = `
/* Over an analog row's scale, which takes the presses at its names. */
.crosses { position: absolute; inset: 0; z-index: 2; pointer-events: none; }
/* With a pointer, only that of the name it is at. */
.cross { position: absolute; opacity: 0; display: grid; place-items: center; width: ${CROSS}px; height: ${CROSS}px; min-height: 0; margin: ${-CROSS / 2}px; padding: 0; border: 0; color: var(--ink-2, GrayText); pointer-events: auto; }
.cross:is(:hover, :focus-visible) { color: var(--ink, CanvasText); }
.cross:is(.near, :focus-visible), .narrow .cross { opacity: 1; }
@media (hover: none) { .cross { opacity: 1; } }
.cross .ic { width: 12px; height: 12px; }
.narrow .cross .ic { background: var(--surface, Canvas); }
@media (pointer: coarse) { .cross { width: ${FINGER_PX}px; height: ${FINGER_PX}px; margin: ${-FINGER_PX / 2}px; } }
.viewer:not(.persisting) .lay-row { display: none; }
.lay-row:disabled { background: none; }
.lay-dialog { width: 344px; max-height: 420px; }
.lay-dialog .channels { display: grid; margin: 0 -8px; }
.lay-dialog .channels button { display: flex; align-items: center; gap: 9px; height: 34px; min-height: 0; padding: 0 8px; border: 0; background: none; text-align: left; }
.lay-dialog .channels button:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.lay-dialog .channels button:focus-visible { outline-offset: -2px; }
.lay-dialog b { flex: none; width: ${NAME}px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
.lay-dialog canvas { flex: 1; min-width: 0; height: ${PICTURE}px; }
@media (max-width: 640px) { .lay-dialog { width: auto; } .lay-dialog .channels button { height: 44px; } }
`;

export class LaysRows {
  readonly add = el("button", "add-row lay-row", tr("Row"));
  /** The ×s, over the plot. */
  readonly crosses = el("div", "crosses");
  readonly #el = el("div", "pop lay-dialog");
  readonly #channels = el("div", "channels");
  readonly #sheet: Sheet;
  readonly #lays: Lays;
  readonly #host: LaysRowsHost;

  constructor(lays: Lays, host: LaysRowsHost) {
    [this.#lays, this.#host] = [lays, host];
    const { add } = this;
    add.type = "button";
    for (const [name, value] of Object.entries({ part: "button lay-row", "aria-haspopup": "dialog", "aria-expanded": "false" })) add.setAttribute(name, value);
    add.prepend(icon("plus"));
    for (const [name, value] of Object.entries({ role: "dialog", part: "lay-dialog", tabindex: "-1", "aria-label": tr("Add a row") })) this.#el.setAttribute(name, value);
    this.#el.hidden = true;
    const top = el("div", "top");
    top.append(el("h2", null, tr("Add a row")));
    this.#el.append(top, this.#channels);
    host.root.append(this.#el);
    this.#sheet = new Sheet(this.#el, add, add, "top-start", () => this.#fill(), { onShut: () => host.pictures.stop() });
    add.addEventListener("click", () => {
      this.#sheet.toggle();
      // Its pictures need their places.
      if (this.#sheet.open) this.#draw();
    });
    ownGestures(this.crosses);
    // Heard over the plot, whose value scale the names of an analog row share their place with.
    host.plotBox.addEventListener("pointermove", (e) => this.#near(e), { capture: true });
    host.plotBox.addEventListener("pointerleave", () => this.#near(null));
  }

  /** The pointer is at `at`, or has left the plot. */
  #near(at: PointerEvent | null): void {
    const l = this.crosses.childElementCount > 0 ? this.#host.plot()?.layout : null;
    if (!l) return;
    const box = this.#host.plotBox.getBoundingClientRect();
    const [x, y] = at ? [at.clientX - box.left, at.clientY - box.top] : [Infinity, 0];
    const row = x < l.plotLeft ? l.rows.find((r) => y >= r.top && y < r.top + r.height) : undefined;
    [...this.crosses.children].forEach((b, k) => b.classList.toggle("near", row?.traces.includes(k) === true));
  }

  /** The channels with no row in the view that shows. */
  get #without(): readonly string[] {
    const traces = this.#lays.stood?.table.traces ?? [];
    return this.#lays.holds.channels.map((c) => c.name).filter((name) => traces.every((t) => t.channel !== name));
  }

  /** The view that shows is another, or has other rows. */
  render(): void {
    const { stood } = this.#lays;
    const rows = stood?.table.traces.length ?? 0;
    const off = !stood ? "" : rows >= MOST ? trN(MOST, "A view holds at most {n} row", "A view holds at most {n} rows", { n: MOST }) : this.#without.length === 0 ? tr("Every channel has a row") : null;
    this.add.disabled = off !== null;
    // What adds a row to the timeline had this place.
    this.add.style.visibility = this.#lays.given ? "" : "hidden";
    this.add.title = off ?? tr("Lay another channel under these");
    if (off !== null) this.#sheet.shut(false);
    this.place();
  }

  /** Has a × at each name, where there is more than one. */
  place(): void {
    const plot = this.#host.plot();
    const places = plot?.crossed && plot.layout ? plot.layout.crosses : [];
    while (this.crosses.children.length > places.length) this.crosses.lastElementChild!.remove();
    places.forEach(({ x, y }, k) => {
      const b = (this.crosses.children[k] as HTMLButtonElement | undefined) ?? this.#cross(k);
      b.ariaLabel = b.title = tr("Take the row of {name} away", { name: this.#host.nameOf(plot!.traces[k].channel).whole });
      Object.assign(b.style, { left: `${x}px`, top: `${y}px` });
    });
  }

  #cross(k: number): HTMLButtonElement {
    const b = el("button", "cross");
    b.type = "button";
    b.append(icon("close"));
    b.addEventListener("click", () => {
      this.#lays.withoutRow(k);
      // The last one has none.
      if (!b.isConnected) ((this.crosses.lastElementChild as HTMLElement | null) ?? this.#host.plotBox).focus({ preventScroll: true });
    });
    this.crosses.append(b);
    return b;
  }

  #fill(): void {
    this.#channels.replaceChildren(...this.#without.map((channel) => {
      const b = el("button", null);
      b.type = "button";
      b.dataset.channel = channel;
      const canvas = el("canvas", null);
      canvas.setAttribute("aria-hidden", "true");
      const name = el("b", null);
      const { shown, whole } = this.#host.nameOf(channel);
      sayName(name, shown);
      b.append(name, canvas);
      b.title = whole;
      sayWhole(b, shown, whole);
      b.addEventListener("click", () => {
        this.#sheet.shut(true);
        this.#lays.withRow(channel);
      });
      return b;
    }));
  }

  #draw(): void {
    const table = this.#lays.stood?.table;
    const all = [...this.#channels.children].map((b) => ({ channel: (b as HTMLElement).dataset.channel!, canvas: b.querySelector("canvas")!, top: 0, height: PICTURE }));
    if (table) void this.#host.pictures.draw(table, all);
  }
}
