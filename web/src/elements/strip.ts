// The strip over a view's time axis: the whole recording (render/whole.ts draws it), with the window
// as a piece of it to take hold of, or the part of it that a persistence view looks at.

import { browserKey } from "../keys.ts";
import { formatInterval } from "../readouts.ts";
import { canvasRatio, clear } from "../render/canvas.ts";
import type { Plot } from "../render/plot.ts";
import { EDGES_AT_MOST, TOGETHER_AT_MOST, type DigitalTile, type Track } from "../render/track.ts";
import { drawPiece, drawStripMarks, drawWhole, pieceOf, type Line, type Marks } from "../render/whole.ts";
import { readingStep, type RecordingInfo } from "../source.ts";
import type { Window } from "../trail.ts";
import { DRAG_PX } from "./base.ts";
import { el } from "./dom.ts";
import type { Over } from "./over.ts";
import { tr } from "../tr.ts";

/** How near an end of the piece a pointer takes hold of it, and a finger, CSS px. At the whole
 * recording, whose ends are the strip's, it is `ALL_PX`. */
const HOLD_PX = 7;
const FINGER_PX = 16;
const ALL_PX = 20;

export const STRIP_CSS = `.strip { position: absolute; left: var(--from); top: var(--bar); width: var(--wide); height: var(--high); border-radius: 3px; box-shadow: inset 0 0 0 1px var(--hair, GrayText); touch-action: pan-y; cursor: pointer; }
.strip canvas { position: absolute; left: 0; top: 0; pointer-events: none; }
`;

/** The piece to take hold of: as it is drawn, where it is going, and the least it is, in ticks. */
export interface Piece {
  /** What it is, for its accessible name. */
  readonly name: string;
  readonly view: Window;
  readonly target: Window;
  readonly least: number;
}

/** What the strip asks of its view. */
export interface StripHost {
  readonly plot: Plot;
  info(): RecordingInfo | null;
  /** The recording's span, which the piece is held to. */
  whole(): Window;
  piece(): Piece;
  marks(): Marks;
  /** Whether the piece is the strip's to move. */
  holds(): boolean;
  /** Has the piece be `to`, held to the recording: at once, or `glide`, eased there. */
  go(to: Window, glide: boolean): void;
  zoom(factor: number): void;
  /** A wheel over the strip, on `tick`. */
  wheeled(e: WheelEvent, tick: number): void;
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
  readonly #over: Over;
  readonly #el = el("div", "strip");
  /** The recording and the marks over it, kept as they are drawn, and the strip in sight, which a
   * window that moves draws from the two. */
  readonly #layers: { readonly [K in "recording" | "marks" | "shown"]: Layer };
  #width = 0;
  #hold: Hold | null = null;
  #saying = 0;
  #name = "";

  constructor(over: Over, host: StripHost) {
    this.#over = over;
    this.#host = host;
    const layer = (canvas = document.createElement("canvas")): Layer => ({ canvas, from: [] });
    this.#layers = { recording: layer(), marks: layer(), shown: layer() };
    const said = { part: "strip", tabindex: "0", role: "slider", "aria-valuemin": "0", "aria-valuemax": "100" };
    for (const [name, value] of Object.entries(said)) this.#el.setAttribute(name, value);
    const { canvas } = this.#layers.shown;
    canvas.setAttribute("aria-hidden", "true");
    this.#el.append(canvas);
    over.corner.after(this.#el);
    this.#listen();
  }

  /** Whether a press on it is under way. */
  get held(): boolean {
    return this.#hold !== null;
  }

  /** Puts the strip on the edges of the plot in sight, and what stands under it. */
  stand(): void {
    this.#width = this.#over.stand();
  }

  /** Draws what has changed since the last draw: the plot has just drawn its window. */
  follow(): void {
    const p = this.#host.plot.palette;
    if (!p || this.#width <= 0) return;
    const [h, under] = this.#over.strip;
    const w = this.#width;
    const whole = this.#host.whole();
    if (!(whole.end > whole.start)) return;
    const face = [p, w, h, globalThis.devicePixelRatio, whole.start, whole.end];

    const { recording, marks, shown } = this.#layers;
    const [digital, analog] = this.#tiles(whole);
    if (digital) this.#draw(recording, [...face, analog?.tile, analog?.range.lo, analog?.range.hi, ...digital], h, (ctx) => drawWhole(ctx, p, whole, w, h, digital, analog));
    const m = this.#host.marks();
    this.#draw(marks, [...face, m.errors, m.searched, m.listed, m.laid, m.picked, m.cursors.a, m.cursors.b, ...m.pins], h, (ctx) =>
      drawStripMarks(ctx, p, m, whole, w, h));

    const { view, name } = this.#host.piece();
    if (name !== this.#name) this.#el.ariaLabel = this.#name = name;
    const drew = this.#draw(shown, [recording.from, marks.from, view.start, view.end], h + under, (ctx) => {
      ctx.drawImage(recording.canvas, 0, 0, w, h);
      drawPiece(ctx, p, pieceOf(view, whole, w), w, h, under);
      ctx.drawImage(marks.canvas, 0, 0, w, h);
    });
    if (drew) this.#sayWindow(view, whole);
  }

  /** Every edge of the digital channels it draws edge by edge, a channel's at a time. */
  get edges(): ArrayLike<number>[] {
    return (this.#tiles(this.#host.whole())[0] ?? []).flatMap((t) => (t.kind === "edges" ? [t.data.ticks] : []));
  }

  /** The digital channels' tiles and the first analog one's: null until every channel has one, so the
   * columns don't grow as they land. */
  #tiles(whole: Window): [DigitalTile[] | null, Line | null] {
    const { plot } = this.#host;
    const per = (whole.end - whole.start) / plot.columns;
    const digital: DigitalTile[] = [];
    let analog: Line | null = null;
    let landed = true;
    const l = plot.layout;
    const taken = (t: Track) => !plot.pale.has(t.index);
    const analogs = [...(l?.rows.map((r) => r.track) ?? []), ...plot.drawn].filter((t) => t.channel.kind === "analog");
    const first = analogs.find(taken);
    // A wire folded into its decoder's row counts as any other; the rows past those a canvas holds
    // read nothing.
    const counted = (l && l.rows.length < l.of ? plot.drawn : plot.tracks).filter(taken);
    const most = Math.min(EDGES_AT_MOST, TOGETHER_AT_MOST / counted.length);
    for (const t of counted) {
      if (t.channel.kind === "unavailable" || (t.channel.kind === "analog" && t !== first)) continue;
      t.begin();
      const tile = t.whole(per, most);
      landed &&= tile !== null || t.baseSettled;
      if (tile?.kind === "edges" || tile?.kind === "digital-overview") digital.push(tile);
      const range = t.wholeRange();
      if (t.channel.kind === "analog" && (tile?.kind === "samples" || tile?.kind === "analog-overview") && range) analog = { channel: t.channel, tile, range };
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
      this.#el.ariaValueText = tr("{from} to {to} of {end}", { from: time(start), to: time(end), end: time(info.length) });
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
    const [left, right] = pieceOf(this.#host.piece().target, this.#host.whole(), this.#width);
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
    const { start, end } = this.#host.piece().target;
    const middle = this.#host.whole().start + x * this.#per;
    this.#host.go({ start: middle - (end - start) / 2, end: middle + (end - start) / 2 }, false);
    return { ...this.#host.piece().target };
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
      const from = at ? { ...host.piece().target } : finger ? null : this.#bring(x);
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
    const { least } = this.#host.piece();
    const whole = this.#host.whole();
    let to = { start: from.start + by, end: from.end + by };
    if (end === "start") to = { start: Math.min(Math.max(whole.start, to.start), from.end - least), end: from.end };
    else if (end === "end") to = { start: from.start, end: Math.max(Math.min(whole.end, to.end), from.start + least) };
    this.#host.go(to, false);
  }

  #key(e: KeyboardEvent): void {
    const host = this.#host;
    if (browserKey(e) || !host.holds()) return;
    const { start, end } = host.piece().target;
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
