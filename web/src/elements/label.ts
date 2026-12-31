// A view's label at the pointer: what the prober reads of the row under it, a decoded box's label,
// or where a decoder stopped, placed by placement.ts's rule inside the part of the plot on screen.

import { place, tall, type Rect } from "../placement.ts";
import { saidRead, type Probed } from "../prober.ts";
import type { Box } from "../render/decoded.ts";
import { AXIS_HEIGHT } from "../render/marks.ts";
import { swatchLength } from "../render/overlay.ts";
import { KEY_SWATCH, type Plot } from "../render/plot.ts";
import type { KeptHead } from "./kept-head.ts";
import { tr } from "../tr.ts";

/** A trace's look in an overlaid row's reading. */
type TraceLook = NonNullable<Extract<Probed, { kind: "text" }>["traces"]>[number];

/** Between the hover label and the row it reads, in CSS pixels. */
const LABEL_GAP = 6;
/** How far from the middle of a finger what it reads keeps, CSS pixels. */
const CLEAR_PX = 34;
/** The lines of a digital row's tallest reading: a measured pulse's level and width, period, duty,
 * frequency and 1/width, and its edges lost on one side. An analog row's is its one value, an
 * overlaid row's a value a trace. */
const TALLEST_DIGITAL = 6;

/** What the label needs of the view it labels. */
export interface LabelHost {
  readonly plot: Plot;
  readonly plotBox: HTMLElement;
  readonly root: ShadowRoot;
  /** What stays in sight over the rows. */
  readonly head: KeptHead;
  /** Whether it is a finger that reads, which hides what is under it. */
  finger(): boolean;
  /** Where the pointer is in the plot's box, as the prober has it; and forgetting it. */
  pointer(): { x: number; y: number } | null;
  forgetPointer(): void;
  hideProbe(): void;
  /** The decoded box under the pointer, if any. */
  hoverBox(): Box | null;
  /** The track of the column of counts under the pointer, which a click zooms in on, if any. */
  hoverColumn(): { top: number; height: number } | null;
  /** Past where a track's decoder stopped: the track, and what the tip says of it. */
  hoverStop(): { top: number; height: number; said: string } | null;
  /** The pulse whose dot is under the pointer, in a row of how long each lasts: about the dot, and what it
   * reads. */
  hoverPulse(): { top: number; height: number; said: string } | null;
  /** The note under the pointer, if any: the lane's room, its time and label, and its text. */
  hoverNote(): { top: number; height: number; said: string; text: string | null } | null;
}

/** The tip over a column of counts. */
export const ZOOM_TIP = "Click to zoom in";

/** Puts the label's box at (x, y) in the plot by its transform alone, as the column's wash is
 * placed, so a label that follows the pointer lays nothing out as it moves. On whole device pixels,
 * where left and top would have put it: text translated by a fraction rasterises off the grid. */
function putAt(box: HTMLElement, x: number, y: number): void {
  const px = (v: number) => Math.round(v * devicePixelRatio) / devicePixelRatio;
  box.style.transform = `translate(${px(x)}px, ${px(y)}px)`;
}

export class PointerLabel {
  readonly #host: LabelHost;

  constructor(host: LabelHost) {
    this.#host = host;
  }

  /** Forgets what it measured of the view's size and the page around it. */
  forget(): void {
    this.#clippers = null;
    this.#tallestOf.clear();
  }

  #probeBox(): HTMLElement {
    return this.#host.root.querySelector(".reading") as HTMLElement;
  }

  /**
   * What the prober reads: the label, under the pulse it measures or the pointer, with the figures
   * that do not sit on the pulse's spans.
   */
  shown(r: Probed | null): void {
    const box = this.#probeBox();
    const p = this.#host.pointer();
    const l = this.#host.plot.layout;
    const note = r ? null : this.#host.hoverNote();
    // A note's text wraps, where a reading keeps to its lines.
    box.classList.toggle("noted", note !== null);
    box.classList.toggle("held", this.#host.finger());
    const item = this.#host.hoverBox();
    if (!r && item && p && l) {
      this.#showItem(item.hover.split("\n"), p, { top: item.y0, height: item.y1 - item.y0 });
      return;
    }
    const column = this.#host.hoverColumn();
    if (!r && column && p && l) {
      this.#showItem([ZOOM_TIP], p, column);
      return;
    }
    const stop = this.#host.hoverStop() ?? this.#host.hoverPulse();
    if (!r && stop && p && l) {
      this.#showItem(stop.said.split("\n"), p, stop);
      return;
    }
    if (note && p && l) {
      this.#showItem(note.text ? [note.said, note.text] : [note.said], p, note);
      return;
    }
    if (!r || !p || !l) {
      box.hidden = true;
      return;
    }
    const covers = this.#host.finger();
    if (r.kind === "text") {
      // The line over an analog row says its own.
      if (covers && this.#host.plot.list!.band > 0 && r.points && !r.traces) box.hidden = true;
      else this.#showProbe(r.lines.map(saidRead), p, r.row, null, r.traces);
      return;
    }
    const { figures: f, mark, on } = r;
    const lines: string[] = [];
    if (!on.width || covers) lines.push(f.level === "high" ? tr("high {value}", { value: f.width }) : tr("low {value}", { value: f.width }));
    if (f.period) {
      if (!on.period || covers) lines.push(tr("period {period}", { period: f.period }));
      lines.push(tr("duty {duty}", { duty: f.duty! }), f.frequency ?? "–");
    }
    if (f.inverseWidth) lines.push(tr("1/width {inverse}", { inverse: f.inverseWidth }));
    if (r.lost.before) lines.push(tr("edges lost before"));
    if (r.lost.after) lines.push(tr("edges lost after"));
    const span = mark && { x0: this.#host.plot.xAt(mark.start), x1: this.#host.plot.xAt(mark.next ?? mark.end) };
    this.#showProbe(lines, p, r.row, span);
  }

  /** The box `#fill` last wrote and what it wrote there, its lines joined. */
  #filled: { box: HTMLElement; text: string } | null = null;

  /** The label's lines in the box, or on one line, joined. Lines the box holds already stay, so a
   * label read again as the pointer moves, as the zoom tip is, lays nothing out to be measured. An
   * overlaid row's lines each begin with their trace's swatch and name, from `traces`. */
  #fill(box: HTMLElement, lines: readonly string[], one: boolean, traces?: readonly TraceLook[]): void {
    const texts = traces ? lines.map((l, k) => `${traces[k].name} ${l}`) : lines;
    // A single line builds the same box in either form. Keyed on the form, it would be rebuilt
    // at every move where placement measures the one-line form.
    const joined = one && texts.length > 1;
    const text = [joined, ...texts, ...(traces ?? []).map((t) => `${t.colour} ${t.dash}`)].join("\n");
    if (this.#filled?.box === box && this.#filled.text === text) return;
    this.#filled = { box, text };
    const part = (k: number) => [...(traces ? [this.#swatch(traces[k])] : []), texts[k]];
    if (one) {
      const div = document.createElement("div");
      texts.forEach((_, k) => div.append(...(k > 0 ? [", "] : []), ...part(k)));
      box.replaceChildren(div);
    } else {
      box.replaceChildren(...texts.map((_, k) => {
        // An overlaid row's traces read alike; any other reading's first line leads.
        const div = Object.assign(document.createElement("div"), { className: k > 0 && !traces ? "more" : "" });
        div.append(...part(k));
        return div;
      }));
    }
  }

  /** A trace's swatch, a short line as the trace draws, at least one whole period of its dash. */
  #swatch(look: TraceLook): SVGSVGElement {
    const ns = "http://www.w3.org/2000/svg";
    const lw = this.#host.plot.palette?.lineWeight ?? 1.5;
    const w = swatchLength(look.dash, lw, KEY_SWATCH);
    const svg = document.createElementNS(ns, "svg");
    for (const [k, v] of [["width", String(w)], ["height", "8"], ["aria-hidden", "true"], ["class", "swatch"]]) svg.setAttribute(k, v);
    const line = document.createElementNS(ns, "line");
    for (const [k, v] of [["x1", "0"], ["x2", String(w)], ["y1", "4"], ["y2", "4"], ["stroke", look.colour], ["stroke-width", String(lw)]]) line.setAttribute(k, v);
    if (look.dash) line.setAttribute("stroke-dasharray", look.dash.map((d) => d * lw).join(" "));
    svg.append(line);
    return svg;
  }

  /** A decoded box's label and its time at the pointer, inside the plot's width: above the box,
   * or below it where the part of the plot on screen has no room above; where it has room for
   * neither, over the time axis, as a reading with no room beside its row goes. On screen. */
  #showItem(lines: readonly string[], p: { x: number; y: number }, item: { top: number; height: number }): void {
    const box = this.#probeBox();
    this.#fill(box, lines, false);
    box.hidden = false;
    if (this.#host.finger()) return this.#overFinger(box, p, item.top);
    const l = this.#host.plot.layout!;
    const v = this.#visible();
    const [w, h] = [box.offsetWidth, box.offsetHeight];
    const [left, right] = [Math.max(l.plotLeft, v.left), Math.min(l.plotRight, v.right)];
    const x = Math.max(left, Math.min(right - w, p.x - w / 2));
    const { at: kept, foot } = this.#host.head;
    // Clear of what is kept over the rows, where there is room under it.
    const fits = (y: number) => y >= (kept > 0 ? Math.max(v.top, kept + foot) : v.top) && y + h <= v.bottom;
    const top = this.#host.head.seen(item.top);
    const [above, below] = [top - LABEL_GAP - h, top + item.height + LABEL_GAP];
    const y = [above, below].find(fits) ?? kept + l.axisTop + AXIS_HEIGHT / 2 - h / 2;
    putAt(box, x, Math.max(v.top, Math.min(v.bottom - h, y)));
  }

  /** Over the finger at `p` and what it reads, which begins at `top`, and over what stands above the plot
   * too; where the screen ends there, beside the finger, on the side with more room. */
  #overFinger(box: HTMLElement, p: { x: number; y: number }, top: number): void {
    const l = this.#host.plot.layout!;
    const seen = this.#host.head.seen(top);
    box.style.transform = "none";
    const plot = this.#host.plotBox.getBoundingClientRect();
    const own = box.getBoundingClientRect();
    const [left, right] = [Math.max(0, plot.left + l.plotLeft), Math.min(document.documentElement.clientWidth, plot.left + l.plotRight)];
    const x = plot.left + p.x;
    const over = plot.top + Math.min(seen, p.y + seen - top - CLEAR_PX) - LABEL_GAP - own.height;
    const beside = x - left > right - x ? x - CLEAR_PX - own.width : x + CLEAR_PX;
    const at = Math.max(left, Math.min(right - own.width, over >= 0 ? x - own.width / 2 : beside));
    putAt(box, at - own.left, Math.max(0, over) - own.top);
  }

  /** The reading of row `row`, placed by placement.ts's rule under the pulse it measures (`span`)
   * or the pointer. */
  #showProbe(lines: readonly string[], p: { x: number; y: number }, row: number, span: { x0: number; x1: number } | null = null, traces?: readonly TraceLook[]): void {
    const box = this.#probeBox();
    const l = this.#host.plot.layout!;
    const r = l.rows[row];
    box.hidden = false;
    if (this.#host.finger()) {
      this.#fill(box, lines, false, traces);
      return this.#overFinger(box, p, r.line?.top ?? r.top);
    }
    const isTall = tall(r.height, this.#tallest(box, r.track.channel.kind === "digital" ? TALLEST_DIGITAL : (r.overlay?.traces.length ?? 1)));
    this.#fill(box, lines, false, traces);
    const size = { w: box.offsetWidth, h: box.offsetHeight };
    let measured: { w: number; h: number } | null = null;
    const one = () => {
      if (!measured) {
        this.#fill(box, lines, true, traces);
        measured = { w: box.offsetWidth, h: box.offsetHeight };
        this.#fill(box, lines, false, traces);
      }
      return measured;
    };
    const last = l.rows[l.rows.length - 1];
    if (this.#host.plot.tallRow !== (isTall ? row : null)) {
      this.#host.plot.tallRow = isTall ? row : null;
      this.#host.plot.mark();
    }
    const { head } = this.#host;
    const [visible, kept, by] = [this.#visible(), head.at, head.seen(r.top) - r.top];
    // Under one that is kept in sight, whose place among the rows is over them all.
    const top = by > 0 ? kept : l.rows[0].top;
    const where = place({
      size,
      one,
      pointer: { x: p.x, y: p.y + by },
      row: { top: r.top + by, height: r.height },
      tall: isTall,
      rows: { top, bottom: last.top + last.height, count: l.rows.length },
      plot: { left: l.plotLeft, right: l.plotRight, height: l.height },
      axis: { top: kept + l.axisTop, bottom: kept + l.axisTop + AXIS_HEIGHT },
      // Inside a tall row, clear of what is kept over it.
      visible: isTall && kept > 0 && by === 0 ? { ...visible, top: Math.max(visible.top, kept + head.foot) } : visible,
      under: span ? (span.x0 + span.x1) / 2 : null,
      trace: (x0, x1) => this.#host.plot.traceSpans(row, x0, x1).map(([a, b]) => [a + by, b + by] as const),
    });
    if (where.one) this.#fill(box, lines, true, traces);
    putAt(box, where.x, where.y);
  }

  /** The height of a reading of n lines, by n, as the reading's box lays them out: reset with the
   * view's size. */
  #tallestOf = new Map<number, number>();

  /** The height of a reading `lines` lines tall in `box`, which it leaves holding them. */
  #tallest(box: HTMLElement, lines: number): number {
    let h = this.#tallestOf.get(lines);
    if (h === undefined) {
      this.#fill(box, Array.from({ length: lines }, () => "0"), false);
      h = box.offsetHeight;
      this.#tallestOf.set(lines, h);
    }
    return h;
  }

  /** The ancestors that clip the plot, through the shadow roots it sits in: null until asked. */
  #clippers: Element[] | null = null;

  /** The part of the plot on screen, in its own pixels: its box within the viewport and every
   * ancestor that clips, below the strip where that is kept over the rows. */
  #visible(): Rect {
    const plot = this.#host.plotBox.getBoundingClientRect();
    let [left, top, right, bottom] = [plot.left, plot.top, plot.right, plot.bottom];
    const cut = (r: { left: number; top: number; right: number; bottom: number }) => {
      [left, top, right, bottom] = [Math.max(left, r.left), Math.max(top, r.top), Math.min(right, r.right), Math.min(bottom, r.bottom)];
    };
    cut({ left: 0, top: 0, right: document.documentElement.clientWidth, bottom: document.documentElement.clientHeight });
    for (const e of this.#clipping()) cut(e.getBoundingClientRect());
    top = Math.max(top, this.#host.root.querySelector(".over")!.getBoundingClientRect().bottom);
    return { left: left - plot.left, top: top - plot.top, right: right - plot.left, bottom: bottom - plot.top };
  }

  /** The ancestors that clip the plot: they and the page are what scroll it. */
  #clipping(): Element[] {
    if (!this.#clippers) {
      this.#clippers = [];
      const up = (e: Element): Element | null => e.parentElement ?? ((e.getRootNode() as ShadowRoot).host || null);
      for (let e = up(this.#host.plotBox); e && e !== document.documentElement; e = up(e)) {
        const s = getComputedStyle(e);
        if (s.overflowX !== "visible" || s.overflowY !== "visible") this.#clippers.push(e);
      }
    }
    return this.#clippers;
  }

  /** A scroll of the page, or of an ancestor that clips the plot, moves the plot under a still
   * pointer: the reading hides, as a drag hides it, until the pointer moves. Other scrolls, as
   * the view's own panel's, leave it. */
  readonly onScroll = (e: Event): void => {
    if (this.#probeBox().hidden) return;
    const t = e.target;
    if (t !== document && t !== document.documentElement && !this.#clipping().includes(t as Element)) return;
    this.#host.forgetPointer();
    this.#host.hideProbe();
  };
}
