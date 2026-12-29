// What stays in sight over a view's rows while they scroll, in the view or with the page: the time
// axis, the notes' lane, and the rows the reader keeps at the top. It is a copy of the plot's top,
// and over that a layer with the controls of the rows in it.

import type { Plot } from "../render/plot.ts";
import { el } from "./dom.ts";

/** The most of what the rows scroll in that kept rows take. With less left for the others, they
 * scroll with them. */
const MOST = 0.6;

export interface KeptHeadHost {
  plot(): Plot;
  readonly plotBox: HTMLElement;
  readonly scroll: HTMLElement;
  readonly viewer: HTMLElement;
  open(): boolean;
  /** What stands over the plot, kept in sight itself where the page scrolls: how far under the
   * window's top it ends. */
  over(kept: boolean): number;
  /** Where that ends on screen now. */
  overEnds(): number;
}

export const KEPT_CSS = `
/* A copy of the time axis, the notes' lane and the rows kept, which stay in sight while the others
   scroll, in the view or with the page. */
.kept-axis, .kept-rows { position: absolute; inset: 0; z-index: 2; pointer-events: none; }
.kept-axis canvas { position: sticky; top: 0; box-shadow: 0 1px 0 var(--hair, GrayText); }
.kept-rows > div { position: sticky; top: 0; }
.kept-rows > div > * { pointer-events: auto; }
.kept-rows > div > :is(.row-name, [aria-hidden]) { pointer-events: none; }
/* In sight already, where the rows' scroll padding would have a focus on one scroll the others. */
.kept-rows button { scroll-margin-top: calc(-1 * var(--strip, 0px)); }
/* The plot's focus ring, where it would lie under the copy. */
.plot:focus-visible > .kept-axis canvas { box-shadow: 0 1px 0 var(--hair, GrayText), inset 0 var(--focus-width, 2px) var(--ink, CanvasText),
  inset var(--focus-width, 2px) 0 var(--ink, CanvasText), inset calc(-1 * var(--focus-width, 2px)) 0 var(--ink, CanvasText); }
`;

export class KeptHead {
  readonly #host: KeptHeadHost;
  readonly #layer: HTMLElement;
  readonly #canvas = el("canvas", null);
  readonly #over = el("div", "kept-rows");
  /** Holds the controls of the rows kept, by their places in the plot. */
  readonly rows = el("div", null);
  /** How many of what the reader moves whole are kept, from the first. */
  #kept = 0;
  /** Where the last of them ends in the plot. */
  #foot = 0;

  constructor(layer: HTMLElement, host: KeptHeadHost) {
    [this.#layer, this.#host] = [layer, host];
    this.#over.append(this.rows);
    layer.after(this.#over);
  }

  /** How far down the plot what stays in sight goes. */
  get foot(): number {
    return this.#foot;
  }

  /** Whether what stands at place `of` among what the reader moves stays in sight. */
  holds(of: number): boolean {
    return of < this.#kept;
  }

  /** How far down the plot it stands; 0 where it is in its own place. */
  get at(): number {
    if (this.#layer.hidden) return 0;
    return Math.max(0, this.#canvas.getBoundingClientRect().top - this.#host.plotBox.getBoundingClientRect().top);
  }

  /** Where a place in the plot is in its box: on the copy, where that shows it. */
  seen(y: number): number {
    return y < this.#foot ? y + this.at : y;
  }

  /** Puts `mark`, which lies over the plot at `y`, on the copy where that shows what is there. */
  hold(mark: HTMLElement, y: number): void {
    const kept = this.#kept > 0 && y < this.#foot;
    if (kept !== (mark.parentNode === this.rows)) kept ? this.rows.append(mark) : this.#over.after(mark);
  }

  /** The plot is laid out, with the first `kept` of what the reader moves to stay in sight. */
  laid(kept: number): void {
    const { scroll } = this.#host;
    const l = this.#host.plot().layout!;
    const foot = l.lines.reduce((y, line) => (line.of < kept ? Math.max(y, line.top + line.height) : y), l.rowsTop);
    const fits = foot - l.rowsTop <= MOST * Math.min(scroll.clientHeight || innerHeight, innerHeight);
    [this.#kept, this.#foot] = fits ? [kept, foot] : [0, l.rowsTop];
    scroll.style.setProperty("--strip", `${this.#foot}px`);
    // As high as the copy, so that both stop at the plot's end together.
    this.rows.style.height = `${this.#foot}px`;
    this.place();
  }

  /** Shown while the rows can pass under it: at the top of what scrolls them, under what stands
   * over the plot where that is the page. */
  place(): void {
    const { scroll, plotBox } = this.#host;
    const open = this.#host.open();
    const within = scroll.classList.contains("capped");
    const top = `${this.#host.over(open && !within)}px`;
    this.#canvas.style.top = this.rows.style.top = top;
    const under = within ? scroll.scrollHeight > scroll.clientHeight + 1 : plotBox.getBoundingClientRect().top < this.#host.overEnds() - 0.5;
    const shown = open && under;
    if (shown === !this.#layer.hidden) return;
    this.#layer.hidden = !shown;
    this.#layer.replaceChildren(...(shown ? [this.#canvas] : []));
    this.draw();
  }

  /** Copies it off the plot, whose frame has just drawn it. */
  draw(): void {
    const { viewer } = this.#host;
    const plot = this.#host.plot();
    const l = plot.layout;
    if (this.#layer.hidden || !l) return;
    const from = plot.canvas;
    const to = this.#canvas;
    const scale = from.width / l.width;
    const height = Math.round(this.#foot * scale);
    if (to.width !== from.width || to.height !== height) {
      Object.assign(to, { width: from.width, height });
      Object.assign(to.style, { width: `${l.width}px`, height: `${this.#foot}px`, backgroundColor: getComputedStyle(viewer).backgroundColor });
    } else to.getContext("2d")!.clearRect(0, 0, to.width, to.height);
    if (height > 0 && from.width > 0) to.getContext("2d")!.drawImage(from, 0, 0, from.width, height, 0, 0, from.width, height);
  }

  /** A place in the plot of `y` in its box: over what is kept, of what that shows. */
  local(y: number): number {
    const { at } = this;
    return at > 0 && y >= at && y < at + this.#foot ? y - at : y;
  }
}
