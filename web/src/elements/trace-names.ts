// What stands at the names of a row that several traces share, a line each (render/plot.ts draws them):
// a press on one opens the row's sheet, or where each has a scale of its own and there are more than two,
// puts its scale at the row's right; and what takes one out of the row again. Under a finger they are too
// near each other: a press on any is the row's name's, whose sheet has the rest.

import type { Plot, Row } from "../render/plot.ts";
import { NAME_X } from "../render/listed.ts";
import { el, keep } from "./dom.ts";
import { byFinger } from "./finger.ts";
import { icon } from "./icons.ts";
import { ownRow, type Sharing } from "./sharing.ts";
import { tr } from "../tr.ts";

export const TRACE_NAMES_CSS = `.row-name > .traces { left: 0; width: 100%; height: 0; pointer-events: none; }
.traces > div { position: absolute; left: 0; width: 100%; height: 0; }
.traces button { position: absolute; box-sizing: border-box; min-width: 0; min-height: 0; margin: 0; padding: 0; border: 0; border-radius: 4px; background: none; color: var(--ink-2, GrayText); cursor: pointer; pointer-events: auto; }
.traces .trace-name { left: ${NAME_X - 4}px; height: 20px; margin-top: -10px; }
.traces .trace-out { width: 20px; height: 20px; margin-top: -10px; display: grid; place-items: center; }
.traces .trace-out .ic { width: 12px; height: 12px; }
.traces button:is(:hover, [aria-pressed=true]) { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.traces button:focus-visible { outline-offset: -2px; }
`;

export interface TraceNamesHost {
  readonly plot: Plot;
  readonly sharing: Sharing;
  article(): boolean;
  edit(row: { readonly channel: number }, opener: () => HTMLElement): void;
  layout(): void;
}

export class TraceNames {
  readonly el = el("div", "traces");
  readonly #host: TraceNamesHost;

  constructor(host: TraceNamesHost) {
    this.#host = host;
  }

  /** At the lines of row `r`; none for one that has its name alone. */
  place(r: Row | undefined): void {
    const { plot, sharing } = this.#host;
    const lines = r && plot.traceLines(r);
    const traces = lines ? r.overlay!.traces : [];
    const right = traces.length > 2 ? plot.traceRight(r!) : null;
    const pressed = (k: number) => right !== null && k > 0;
    const names = !this.#host.article() && !byFinger();
    const outs = sharing.can && !byFinger();
    const says = traces.map(({ track }, k) => [track.index, plot.wholeName(track.channel), names || pressed(k), pressed(k), outs && k > 0]);
    keep(this.el, says, (k) => this.#line(traces[k].track.index, plot.wholeName(traces[k].track.channel), { name: names || pressed(k), scales: pressed(k), out: outs && k > 0 }));
    if (!lines) return;
    const { from, to } = plot.traceNames(r);
    for (const [k, y] of lines.traces.entries()) {
      const line = this.el.children[k] as HTMLElement;
      line.style.top = `${y - r.height / 2}px`;
      const [name, out] = [line.querySelector<HTMLElement>(".trace-name"), line.querySelector<HTMLElement>(".trace-out")];
      if (name) name.style.width = `${Math.min(to, from + plot.nameWidth(plot.shownName(traces[k].track.channel))) + 8 - NAME_X}px`;
      if (name && pressed(k)) name.setAttribute("aria-pressed", String(k === right));
      if (out) out.style.left = `${to + 2}px`;
    }
  }

  #line(channel: number, name: string, { name: named, scales, out }: { readonly name: boolean; readonly scales: boolean; readonly out: boolean }): HTMLElement {
    const { plot, sharing } = this.#host;
    const line = el("div", null);
    const button = (cls: string, part: string, says: string, title: string, press: (b: HTMLElement) => void) => {
      const b = Object.assign(el("button", cls), { type: "button", title });
      b.setAttribute("part", `button ${part}`);
      b.setAttribute("aria-label", says);
      // The plot's own handlers pan, measure and place cursors.
      for (const on of ["pointerdown", "dblclick"]) b.addEventListener(on, (e) => e.stopPropagation());
      b.addEventListener("click", () => press(b));
      line.append(b);
      return b;
    };
    if (scales) {
      button("trace-name", "trace-name", name, tr("{name}: its scale at the row's right", { name }), () => {
        const row = plot.layout!.rows.find((r) => r.overlay?.traces.some((t) => t.track.index === channel));
        if (row) plot.scaledRight.set(plot.overlayKey(row.overlay!.index), channel);
        this.#host.layout();
      });
    } else if (named) {
      button("trace-name", "trace-name", name, tr("{name}: its scale and place", { name }), (b) => this.#host.edit({ channel }, () => b)).setAttribute("aria-haspopup", "dialog");
    }
    if (out) button("trace-out", "trace-out", ownRow(name), ownRow(name), () => sharing.share(channel, null)).append(icon("close"));
    return line;
  }
}
