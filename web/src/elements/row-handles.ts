// The handles on the rows' lower edges, in the names' column, where a view has the full tools: each
// gives its row a height.

import { browserKey } from "../keys.ts";
import { LENGTHS_LIMITS } from "../render/lengths.ts";
import type { Plot } from "../render/plot.ts";
import type { KeptHead } from "./kept-head.ts";
import { tr } from "../tr.ts";

/** The heights a reader can give a row, in CSS pixels. */
const LIMITS = { digital: [24, 400], analog: [40, 600], unavailable: [24, 400] } as const;
/** The least width of a handle, where names stand over their rows. */
const LEAST_PX = 96;
/** The arrow keys move one this far, or the second with Shift. */
const STEP = [4, 16] as const;

export const ROW_HANDLES_CSS = `.row-handle { position: absolute; left: 0; height: 8px; margin-top: -4px; cursor: row-resize; touch-action: none; }
/* A finger there reads the trace, or scrolls: the row's sheet gives it a height. */
@media (pointer: coarse) { .row-handle { pointer-events: none; } }
.row-handle::after { content: ""; position: absolute; left: 4px; right: 4px; top: 50%; height: 2px; margin-top: -1px;
  border-radius: 1px; background: var(--ink, CanvasText); opacity: 0; }
/* Past the last row it would have its page scroll. */
.row-handle.last { margin-top: -8px; }
.row-handle.last::after { top: 100%; }
.row-handle:hover::after, .row-handle:focus-visible::after, .row-handle.dragging::after { opacity: 1; }
`;

/** A row a reader can give a height. */
interface Sizable {
  readonly top: number;
  readonly height: number;
  readonly name: string;
  /** The place of what holds it among the rows, where the view lists them. */
  readonly of: number | undefined;
  readonly limits: readonly [number, number];
  /** Where the height it was given is kept: an overlaid row's is the overlay's, whichever of its channels
   * the view shows. */
  readonly kept: readonly [Map<number, number>, number];
}

export interface RowHandlesHost {
  readonly plot: Plot;
  readonly plotBox: HTMLElement;
  /** What stays in sight over the rows, the handles of the rows in it too. */
  readonly head: KeptHead;
  layout(): void;
  hideProbe(): void;
}

export class RowHandles {
  readonly #host: RowHandlesHost;
  readonly #els: HTMLElement[] = [];

  constructor(host: RowHandlesHost) {
    this.#host = host;
  }

  /** The row whose handle `on` is, or -1. */
  rowOf(on: EventTarget | null): number {
    const at = this.#els.indexOf(on as HTMLElement);
    return at < (this.#host.plot.layout?.rows.length ?? 0) ? at : -1;
  }

  /** The plot's rows, then those of pulse lengths. Each kind has limits, and an overlaid row no less than
   * its names column needs. */
  #sizable(): Sizable[] {
    const { plot } = this.#host;
    const l = plot.layout;
    const rows = (l?.rows ?? []).map((r, i): Sizable => {
      const [least, most] = LIMITS[r.track.channel.kind];
      const kept = r.overlay ? ([plot.overlayHeights, plot.overlayKey(r.overlay.index)] as const) : ([plot.heights, r.track.index] as const);
      return { top: r.top, height: r.height, name: plot.rowName(r).whole, of: r.line?.of, limits: [Math.max(least, plot.rowLeast(i) ?? 0), most], kept };
    });
    const band = plot.list?.band ?? 0;
    const lengths = (l?.lines ?? []).flatMap(({ row, top, height, of }): Sizable[] => {
      if (row.kind !== "lengths") return [];
      const name = tr("the pulse lengths of {name}", { name: plot.wholeName(plot.info!.channels[row.of]) });
      return [{ top: top + band, height: height - band, name, of, limits: LENGTHS_LIMITS, kept: [plot.lengthHeights, row.of] }];
    });
    return [...rows, ...lengths];
  }

  /** Puts one on each row, where the plot laid them out. */
  place(): void {
    const { plot, plotBox, head } = this.#host;
    const l = plot.layout;
    if (!l) return;
    const all = this.#sizable();
    while (this.#els.length > all.length) this.#els.pop()!.remove();
    while (this.#els.length < all.length) {
      this.#els.push(this.#handle(this.#els.length));
    }
    all.forEach((r, i) => {
      const h = this.#els[i];
      const into = r.of !== undefined && head.holds(r.of) ? head.rows : plotBox;
      if (h.parentNode !== into) into.append(h);
      const [min, max] = r.limits;
      h.style.top = `${r.top + r.height}px`;
      h.classList.toggle("last", r.top + r.height > l.height - 2);
      h.style.width = `${Math.max(LEAST_PX, l.plotLeft)}px`;
      h.setAttribute("aria-label", tr("Height of {name}", { name: r.name }));
      h.setAttribute("aria-valuenow", String(Math.round(r.height)));
      h.setAttribute("aria-valuemin", String(min));
      h.setAttribute("aria-valuemax", String(max));
    });
  }

  /**
   * The handle on row `row`'s lower edge: a drag sets the row's height, as do the arrow keys; Home
   * and End give it its least and greatest, and Enter or a double click its default.
   */
  #handle(row: number): HTMLElement {
    const h = Object.assign(document.createElement("div"), { className: "row-handle", tabIndex: 0 });
    h.setAttribute("part", "row-handle");
    h.setAttribute("role", "separator");
    h.setAttribute("aria-orientation", "horizontal");
    let drag: { id: number; y: number; height: number } | null = null;
    // The plot's own handlers pan, measure and place cursors: none of that while on a handle.
    h.addEventListener("pointerdown", (e) => {
      e.stopPropagation();
      const r = this.#sizable()[row];
      if (e.button !== 0 || !r) return;
      drag = { id: e.pointerId, y: e.clientY, height: r.height };
      h.setPointerCapture(e.pointerId);
      h.classList.add("dragging");
      this.#host.hideProbe();
    });
    h.addEventListener("pointermove", (e) => {
      e.stopPropagation();
      if (drag?.id === e.pointerId) this.#setHeight(row, drag.height + e.clientY - drag.y);
    });
    const end = (e: PointerEvent) => {
      e.stopPropagation();
      if (drag?.id !== e.pointerId) return;
      drag = null;
      h.classList.remove("dragging");
    };
    h.addEventListener("pointerup", end);
    h.addEventListener("pointercancel", end);
    h.addEventListener("dblclick", (e) => {
      e.stopPropagation();
      this.#setHeight(row, null);
    });
    h.addEventListener("keydown", (e) => {
      const r = this.#sizable()[row];
      if (!r || browserKey(e)) return;
      const [min, max] = r.limits;
      const step = STEP[e.shiftKey ? 1 : 0];
      let to: number | null;
      if (e.key === "ArrowUp") to = r.height - step;
      else if (e.key === "ArrowDown") to = r.height + step;
      else if (e.key === "Home") to = min;
      else if (e.key === "End") to = max;
      else if (e.key === "Enter") to = null;
      else return;
      e.preventDefault();
      e.stopPropagation();
      this.#setHeight(row, to);
    });
    return h;
  }

  /** What makes row `row` of the plot's taller or lower by a step, `by` 1 or -1; null at its end. */
  sizes(row: number, by: 1 | -1): (() => void) | null {
    const r = this.#sizable()[row];
    if (!r) return null;
    const [min, max] = r.limits;
    const to = Math.round(Math.max(min, Math.min(max, r.height + by * STEP[1])));
    return to === Math.round(r.height) ? null : () => this.#setHeight(row, to);
  }

  /** Gives row `row` a height, within its limits, or its default for null. */
  #setHeight(row: number, height: number | null): void {
    const r = this.#sizable()[row];
    if (!r) return;
    const [min, max] = r.limits;
    const [heights, key] = r.kept;
    const over = this.#sizable().map((o, i) => [o, i] as const).filter(([o]) => o.top < r.top);
    if (height === null) heights.delete(key);
    else heights.set(key, Math.round(Math.max(min, Math.min(max, height))));
    this.#host.layout();
    if (height === null) return;
    // Rows that share the plot's spare height share it anew. Those over this one are held as they
    // were, so that its edge follows the pointer.
    const now = this.#sizable();
    const moved = over.filter(([o, i]) => Math.abs(now[i].height - o.height) > 0.01);
    if (moved.length === 0) return;
    for (const [{ kept: [its, name], height }] of moved) its.set(name, height);
    this.#host.layout();
  }
}
