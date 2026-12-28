// The strip over a view's time axis: the whole recording (render/whole.ts draws it), with the window
// as a piece of it to take hold of, and beside it the window before, the one after, and all of it.

import { browserKey } from "../keys.ts";
import { formatInterval } from "../readouts.ts";
import { canvasRatio, clear } from "../render/canvas.ts";
import type { Plot } from "../render/plot.ts";
import { EDGES_AT_MOST, TOGETHER_AT_MOST, type DigitalTile } from "../render/track.ts";
import { drawPiece, drawStripMarks, drawWhole, pieceOf, type Line, type Marks } from "../render/whole.ts";
import { readingStep, type RecordingInfo } from "../source.ts";
import type { Window } from "../trail.ts";
import { DRAG_PX } from "./base.ts";
import { FLAGS_CSS, FLAGS_HTML, type Flags } from "./flags.ts";

/** The strip's height, that of the room under it, which the window opens onto the plot through, and
 * that of the cursors' flags there: on a page of its own and in an article, and with the names over
 * their rows. */
const SIZES = { page: [40, 30, 22], article: [28, 24, 22], narrowPage: [36, 38, 28], narrowArticle: [26, 22, 22] } as const;

/** How near an end of the piece a pointer takes hold of it, and a finger, CSS px. At the whole
 * recording, whose ends are the strip's, it is `ALL_PX`. */
const HOLD_PX = 7;
const FINGER_PX = 16;
const ALL_PX = 20;

const icon = (d: string) => `<svg viewBox="0 0 16 16" aria-hidden="true"><path d="${d}"/></svg>`;

export const OVER_HTML = `<div class="over" hidden>
  <div class="moves" role="group" aria-label="Window">
    <button type="button" class="back" part="button" aria-label="Back to what was shown before" title="Back to what was shown before (Backspace)" aria-keyshortcuts="Backspace">${icon("M6.5 3 3 6.5 6.5 10M3 6.5h6.2a3.6 3.6 0 0 1 0 7.2H7")}</button>
    <button type="button" class="forward" part="button" aria-label="Forward again" title="Forward again (Shift+Backspace)" aria-keyshortcuts="Shift+Backspace">${icon("M9.5 3 13 6.5 9.5 10M13 6.5H6.8a3.6 3.6 0 0 0 0 7.2H9")}</button>
    <button type="button" class="whole" part="button">${icon("M2 3v10M14 3v10M4.5 8h7M6.7 5.7 4.4 8l2.3 2.3M9.3 5.7 11.6 8l-2.3 2.3")}</button>
  </div>
  <div class="strip" part="strip" tabindex="0" role="slider" aria-label="Window in the whole capture" aria-valuemin="0" aria-valuemax="100"><canvas aria-hidden="true"></canvas></div>
  ${FLAGS_HTML}
</div>`;

export const STRIP_CSS = `.over { position: relative; z-index: 3; flex: none; }
.over.kept { position: sticky; }
.strip { position: absolute; top: 0; border-radius: 3px; box-shadow: inset 0 0 0 1px var(--hair, GrayText); touch-action: pan-y; cursor: pointer; }
.strip canvas { position: absolute; left: 0; top: 0; pointer-events: none; }
.moves { display: flex; gap: 2px; }
.over > .moves { position: absolute; left: 8px; }
.moves button { display: grid; place-items: center; width: 28px; height: 26px; min-height: 0; padding: 0; border: 0; background: none; color: var(--ink, CanvasText); }
.moves button:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.moves button[aria-disabled=true] { opacity: .35; cursor: default; background: none; }
.moves svg { width: 16px; height: 16px; fill: none; stroke: currentColor; stroke-width: 1.5; stroke-linecap: round; stroke-linejoin: round; }
@media (pointer: coarse) { .moves button { width: 34px; height: 34px; } }
@media print { .moves { display: none; } }
${FLAGS_CSS}`;

/** What the strip asks of its view. */
export interface StripHost {
  readonly plot: Plot;
  /** The edges of the plot in sight: the timeline's, or a persistence view's. */
  edges(): { readonly plotLeft: number; readonly plotRight: number };
  info(): RecordingInfo | null;
  /** The recording's span, which the window is held to. */
  whole(): Window;
  marks(): Marks;
  /** Whether the window is the strip's to move: a persistence view showing has none. */
  holds(): boolean;
  /** Shows `to`, held to the recording: at once, or `glide`, eased there. */
  go(to: Window, glide: boolean): void;
  zoom(factor: number): void;
  /** A wheel over the strip, on `tick`. */
  wheeled(e: WheelEvent, tick: number): void;
  /** Whether there is a window to go back to, and one to go forward to. */
  leads(): readonly [boolean, boolean];
  travel(way: "back" | "forward"): void;
  /** Shows all there is, and what that is. */
  fit(): void;
  all(): string;
}

interface Hold {
  readonly id: number;
  readonly x: number;
  /** The end it moves; null for the whole piece. */
  readonly end: "start" | "end" | null;
  /** The window at the press; null until a finger's press beside the piece has shown it is no
   * scroll of the page, and brought the window there. */
  from: Window | null;
  moved: boolean;
}

interface Layer {
  readonly canvas: HTMLCanvasElement;
  /** What it was last drawn from. */
  from: readonly unknown[];
}

const differ = (a: readonly unknown[], b: readonly unknown[]) => a.length !== b.length || a.some((v, i) => v !== b[i]);

export class Strip {
  readonly #host: StripHost;
  /** The strip, the room under it and what stands beside it. */
  readonly over: HTMLElement;
  readonly #moves: HTMLElement;
  readonly #el: HTMLElement;
  readonly #back: HTMLButtonElement;
  readonly #forward: HTMLButtonElement;
  readonly #all: HTMLButtonElement;
  /** The recording and the marks over it, kept as they are drawn, and the strip in sight, which a
   * window that moves draws from the two. */
  readonly #layers: { readonly [K in "recording" | "marks" | "shown"]: Layer };
  #led: readonly unknown[] = [];
  #size: (typeof SIZES)[keyof typeof SIZES] = SIZES.page;
  #width = 0;
  #hold: Hold | null = null;
  #saying = 0;

  constructor(root: ShadowRoot, host: StripHost) {
    this.#host = host;
    this.over = root.querySelector(".over")!;
    this.#moves = root.querySelector(".moves")!;
    this.#el = root.querySelector(".strip")!;
    [this.#back, this.#forward, this.#all] = this.#moves.querySelectorAll("button");
    const layer = (canvas = document.createElement("canvas")): Layer => ({ canvas, from: [] });
    this.#layers = { recording: layer(), marks: layer(), shown: layer(this.#el.querySelector("canvas")!) };
    const press = (b: HTMLButtonElement, f: () => void) => b.addEventListener("click", () => b.ariaDisabled !== "true" && f());
    press(this.#back, () => host.travel("back"));
    press(this.#forward, () => host.travel("forward"));
    press(this.#all, () => host.fit());
    this.#listen();
  }

  /** Takes the strip's room, before what is under it is measured. */
  room(article: boolean, narrow: boolean): void {
    this.#size = SIZES[narrow ? (article ? "narrowArticle" : "narrowPage") : article ? "article" : "page"];
    this.over.hidden = false;
    this.over.style.height = `${this.#size[0] + this.#size[1]}px`;
  }

  /** Puts the strip and `flags` on the plot's edges, the plot laid out, and what moves the window
   * beside them, or without room there, in `bar`. */
  place(ground: string, flags: Flags, bar: HTMLElement | null): void {
    const l = this.#host.plot.layout!;
    const [h, under, flag] = this.#size;
    this.over.style.backgroundColor = ground;
    this.#el.style.height = `${h}px`;
    this.stand();
    flags.place(l.plotLeft, l.plotRight - l.plotLeft, flag, ground);
    if (bar && this.#moves.parentElement !== bar) bar.append(this.#moves);
    else if (!bar && this.#moves.parentElement !== this.over) this.over.prepend(this.#moves);
    this.#moves.style.top = `${h + (under - 26) / 2}px`;
  }

  /** Puts the strip on the edges of the plot in sight. */
  stand(): void {
    const { plotLeft, plotRight } = this.#host.edges();
    this.#width = plotRight - plotLeft;
    Object.assign(this.#el.style, { left: `${plotLeft}px`, width: `${this.#width}px` });
  }

  /** Keeps the strip `top` px under the top of the page as the page scrolls, or where that is null,
   * leaves it in its place. */
  keep(top: number | null): void {
    this.over.classList.toggle("kept", top !== null);
    this.over.style.top = top === null ? "" : `${top}px`;
  }

  /** What the buttons do, and which has anywhere to go. */
  #lead(): void {
    const [back, forward] = this.#host.leads();
    const all = this.#host.all();
    if (!differ(this.#led, [back, forward, all])) return;
    this.#led = [back, forward, all];
    this.#back.ariaDisabled = String(!back);
    this.#forward.ariaDisabled = String(!forward);
    Object.assign(this.#all, { ariaLabel: all, title: `${all} (Home)` });
  }

  /** Draws what has changed since the last draw: the plot has just drawn its window. */
  follow(): void {
    this.#lead();
    const p = this.#host.plot.palette;
    if (!p || this.#width <= 0) return;
    const [h, under] = this.#size;
    const w = this.#width;
    const whole = this.#host.whole();
    if (!(whole.end > whole.start)) return;
    const face = [p, w, h, globalThis.devicePixelRatio, whole.start, whole.end];

    const { recording, marks, shown } = this.#layers;
    const [digital, analog] = this.#tiles(whole);
    if (digital) this.#draw(recording, [...face, analog?.level, analog?.range.lo, analog?.range.hi, ...digital], h, (ctx) => drawWhole(ctx, p, whole, w, h, digital, analog));
    const m = this.#host.marks();
    this.#draw(marks, [...face, m.errors, m.searched, m.listed, m.picked, m.selection?.start, m.selection?.end, m.cursors.a, m.cursors.b], h, (ctx) =>
      drawStripMarks(ctx, p, m, whole, w, h));

    const view = this.#host.holds() ? this.#host.plot.view : whole;
    const drew = this.#draw(shown, [recording.from, marks.from, view.start, view.end], h + under, (ctx) => {
      ctx.drawImage(recording.canvas, 0, 0, w, h);
      drawPiece(ctx, p, pieceOf(view, whole, w), w, h, under);
      ctx.drawImage(marks.canvas, 0, 0, w, h);
    });
    if (drew) this.#sayWindow(view, whole);
  }

  /** The digital channels' tiles and the first analog one's overview: null until every channel has
   * one, so the columns don't grow as they land. */
  #tiles(whole: Window): [DigitalTile[] | null, Line | null] {
    const { plot } = this.#host;
    const per = (whole.end - whole.start) / plot.columns;
    const digital: DigitalTile[] = [];
    let analog: Line | null = null;
    let landed = true;
    const l = plot.layout;
    const first = l?.rows.find((r) => r.track.channel.kind === "analog")?.track ?? plot.drawn.find((t) => t.channel.kind === "analog");
    // A wire folded into its decoder's row counts as any other; the rows past those a canvas holds
    // read nothing.
    const counted = l && l.rows.length < l.of ? plot.drawn : plot.tracks;
    const most = Math.min(EDGES_AT_MOST, TOGETHER_AT_MOST / counted.length);
    for (const t of counted) {
      if (t.channel.kind === "unavailable" || (t.channel.kind === "analog" && t !== first)) continue;
      t.begin();
      const tile = t.whole(per, most);
      landed &&= tile !== null || t.baseSettled;
      if (tile?.kind === "edges" || tile?.kind === "digital-overview") digital.push(tile);
      const range = t.wholeRange();
      if (tile?.kind === "analog-overview" && range) analog = { level: tile.data, range };
    }
    return [landed ? digital : null, analog];
  }

  /** Draws `layer`, `h` px high, where `from` isn't what it was last drawn from. */
  #draw(layer: Layer, from: readonly unknown[], h: number, draw: (ctx: CanvasRenderingContext2D) => void): boolean {
    if (!differ(layer.from, from)) return false;
    layer.from = from;
    const { canvas } = layer;
    const ratio = canvasRatio(this.#width, h);
    const [width, height] = [Math.round(this.#width * ratio), Math.round(h * ratio)];
    if (canvas.width !== width || canvas.height !== height) {
      Object.assign(canvas, { width, height });
      Object.assign(canvas.style, { width: `${this.#width}px`, height: `${h}px` });
    }
    const ctx = canvas.getContext("2d")!;
    clear(ctx);
    ctx.scale(ratio, ratio);
    draw(ctx);
    return true;
  }

  /** The window in words, once it rests: a pan goes through many. */
  #sayWindow({ start, end }: Window, whole: Window): void {
    clearTimeout(this.#saying);
    this.#saying = window.setTimeout(() => {
      const info = this.#host.info();
      if (!info) return;
      const time = (t: number) => formatInterval(Math.round(t), info.timebase, readingStep(info));
      const at = (start + end) / 2 - whole.start;
      this.#el.ariaValueNow = String(Math.round((100 * at) / (whole.end - whole.start)));
      this.#el.ariaValueText = `${time(start)} to ${time(end)} of ${time(info.length)}`;
    }, 150);
  }

  // Taking hold -------------------------------------------------------------------------------------

  #x(e: MouseEvent): number {
    return e.clientX - this.#el.getBoundingClientRect().left;
  }

  /** Ticks a CSS px of the strip. */
  get #per(): number {
    const { start, end } = this.#host.whole();
    return (end - start) / this.#width;
  }

  /** What a press at `x` takes hold of: an end of the piece, the piece, or null beside it. */
  #at(x: number, finger: boolean): "start" | "end" | "piece" | null {
    const [left, right] = pieceOf(this.#host.plot.target, this.#host.whole(), this.#width);
    const all = right - left > this.#width - 2;
    const near = finger ? FINGER_PX : HOLD_PX;
    // Of a piece as narrow as this a press takes the middle, or there would be none to take.
    if (right - left > 3 * near) {
      const [a, b] = [Math.abs(x - left), Math.abs(x - right)];
      if (Math.min(a, b) <= (all ? ALL_PX : near)) return a <= b ? "start" : "end";
    }
    return x >= left - 5 && x <= right + 5 ? "piece" : null;
  }

  #bring(x: number): Window {
    const { start, end } = this.#host.plot.target;
    const middle = this.#host.whole().start + x * this.#per;
    this.#host.go({ start: middle - (end - start) / 2, end: middle + (end - start) / 2 }, false);
    return { ...this.#host.plot.target };
  }

  #listen(): void {
    const el = this.#el;
    const host = this.#host;
    el.addEventListener("pointerdown", (e) => {
      if (e.button !== 0 || this.#hold || !host.holds() || !host.plot.layout) return;
      el.setPointerCapture(e.pointerId);
      const x = this.#x(e);
      const finger = e.pointerType === "touch";
      const at = this.#at(x, finger);
      const from = at ? { ...host.plot.target } : finger ? null : this.#bring(x);
      this.#hold = { id: e.pointerId, x, end: at === "start" || at === "end" ? at : null, from, moved: false };
    });
    el.addEventListener("pointermove", (e) => {
      const x = this.#x(e);
      const h = this.#hold;
      if (!h || h.id !== e.pointerId) {
        const at = host.holds() ? this.#at(x, false) : null;
        el.style.cursor = !host.holds() ? "default" : at === null ? "" : at === "piece" ? "grab" : "ew-resize";
        return;
      }
      if (!h.moved && Math.abs(x - h.x) < DRAG_PX) return;
      h.moved = true;
      h.from ??= this.#bring(h.x);
      this.#drag(h.from, h.end, (x - h.x) * this.#per);
      if (h.end === null) el.style.cursor = "grabbing";
    });
    const end = (e: PointerEvent) => {
      const h = this.#hold;
      if (!h || h.id !== e.pointerId) return;
      this.#hold = null;
      el.style.cursor = "";
      if (e.type === "pointerup" && !h.from) this.#bring(h.x);
    };
    el.addEventListener("pointerup", end);
    el.addEventListener("pointercancel", end);
    el.addEventListener("wheel", (e) => host.holds() && host.wheeled(e, host.whole().start + this.#x(e) * this.#per), { passive: false });
    el.addEventListener("keydown", (e) => this.#key(e));
  }

  /** The window that was at `from` dragged by `by` ticks, or its `end` alone, which stops at the
   * recording's and short of the other. */
  #drag(from: Window, end: Hold["end"], by: number): void {
    const { minSpan } = this.#host.plot;
    const whole = this.#host.whole();
    let to = { start: from.start + by, end: from.end + by };
    if (end === "start") to = { start: Math.min(Math.max(whole.start, to.start), from.end - minSpan), end: from.end };
    else if (end === "end") to = { start: from.start, end: Math.max(Math.min(whole.end, to.end), from.start + minSpan) };
    this.#host.go(to, false);
  }

  #key(e: KeyboardEvent): void {
    const host = this.#host;
    if (browserKey(e) || !host.holds()) return;
    const { start, end } = host.plot.target;
    const span = end - start;
    const whole = host.whole();
    const by = (part: number) => host.go({ start: start + part * span, end: end + part * span }, true);
    switch (e.key) {
      case "ArrowLeft":
        by(e.shiftKey ? -1 : -0.1);
        break;
      case "ArrowRight":
        by(e.shiftKey ? 1 : 0.1);
        break;
      case "Home":
        host.go({ start: whole.start, end: whole.start + span }, true);
        break;
      case "End":
        host.go({ start: whole.end - span, end: whole.end }, true);
        break;
      case "+":
      case "=":
        host.zoom(1 / 1.6);
        break;
      case "-":
      case "_":
      case "−":
        host.zoom(1.6);
        break;
      default:
        return;
    }
    e.preventDefault();
  }
}
