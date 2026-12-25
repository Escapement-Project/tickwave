// A canvas a figure draws on: sized to its column in device pixels, redrawn once a frame when
// something changed, in the page's own colours and faces.

export interface Colours {
  readonly ink: string;
  readonly ink2: string;
  readonly surface: string;
  readonly raised: string;
  readonly hair: string;
  readonly rule: string;
  readonly lume: string;
  readonly onLume: string;
  /** What tickwave reads, in every figure. */
  readonly read: string;
  /** What the target drives on a shared wire. */
  readonly target: string;
  /** Three wires told apart, in their order. */
  readonly wires: readonly [string, string, string];
}

const stages = new Set<Stage>();
let colours: Colours | null = null;

/** The page's colours as its face has them now. */
export function palette(): Colours {
  if (colours) return colours;
  const s = getComputedStyle(document.documentElement);
  const v = (name: string) => s.getPropertyValue(name).trim();
  colours = { ink: v("--ink"), ink2: v("--ink-2"), surface: v("--surface"), raised: v("--raised"), hair: v("--hair"), rule: v("--rule"), lume: v("--lume"), onLume: v("--on-lume"), read: v("--series-verge"), target: v("--series-nxp"), wires: [v("--series-verge"), v("--series-nxp"), v("--series-context")] };
  return colours;
}

/** Redraws every stage in the colours the page has now: its face changed, or its fonts came. */
function recolour(): void {
  colours = null;
  for (const s of stages) s.invalidate();
}

let watching = false;
function watch(): void {
  if (watching) return;
  watching = true;
  new MutationObserver(recolour).observe(document.documentElement, { attributes: true, attributeFilter: ["data-face"] });
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", recolour);
  void document.fonts.ready.then(recolour);
}

/** The page's faces for words and for figures, which are tabular and set narrow. */
const face = (token: string, size: number) => `500 ${size}px ${getComputedStyle(document.documentElement).getPropertyValue(token).trim()}`;
export const TEXT = face("--font-text", 13);
export const FIGURES = face("--font-code", 11);

export class Stage {
  readonly canvas: HTMLCanvasElement;
  readonly ctx: CanvasRenderingContext2D;
  /** CSS pixels. */
  width = 0;
  height: number;
  dpr = 1;
  #frame = 0;
  readonly #draw: (s: Stage, c: Colours) => void;

  constructor(canvas: HTMLCanvasElement, height: number, draw: (s: Stage, c: Colours) => void) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d")!;
    this.height = height;
    this.#draw = draw;
    canvas.style.height = `${height}px`;
    stages.add(this);
    watch();
    new ResizeObserver(() => this.invalidate()).observe(canvas);
  }

  invalidate(): void {
    this.#frame ||= requestAnimationFrame(() => {
      this.#frame = 0;
      this.width = this.canvas.clientWidth;
      if (this.width === 0) return;
      this.dpr = window.devicePixelRatio || 1;
      const [w, h] = [Math.round(this.width * this.dpr), Math.round(this.height * this.dpr)];
      if (this.canvas.width !== w || this.canvas.height !== h) [this.canvas.width, this.canvas.height] = [w, h];
      this.ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
      this.ctx.clearRect(0, 0, this.width, this.height);
      this.#draw(this, palette());
    });
  }

  /** `text` at `x`, `y` (its middle), in `colour`. */
  text(text: string, x: number, y: number, colour: string, align: CanvasTextAlign = "left", font = TEXT): void {
    const { ctx } = this;
    [ctx.font, ctx.fillStyle, ctx.textAlign, ctx.textBaseline] = [font, colour, align, "middle"];
    ctx.fillText(text, x, y + 0.5);
  }

  /** `text` clear of the lines it crosses: on an edge of `ground`. */
  label(text: string, x: number, y: number, colour: string, ground: string, align: CanvasTextAlign = "left", font = TEXT): void {
    const { ctx } = this;
    [ctx.font, ctx.strokeStyle, ctx.lineWidth, ctx.lineJoin, ctx.textAlign, ctx.textBaseline] = [font, ground, 5, "round", align, "middle"];
    ctx.strokeText(text, x, y + 0.5);
    this.text(text, x, y, colour, align, font);
  }

  measure(text: string, font = TEXT): number {
    this.ctx.font = font;
    return this.ctx.measureText(text).width;
  }
}

/** The flags over a trace, where the page holds the edges themselves: from `foot` up, each a pole,
 * or a bar once its spot is wide enough to show as one. `x` places a tick. */
export function flags(s: Stage, spots: readonly { from: number; to: number }[], x: (tick: number) => number, foot: number, colour: string): void {
  const { ctx } = s;
  ctx.fillStyle = colour;
  for (const spot of spots) {
    const [a, b] = [x(spot.from), x(spot.to)];
    if (b < 0 || a > s.width) continue;
    if (b - a > 14) {
      ctx.fillRect(Math.max(0, a), foot - 5, Math.min(s.width, b) - Math.max(0, a), 3);
      continue;
    }
    const at = Math.min(s.width - 7, Math.max(1, (a + b) / 2));
    const top = foot - 16;
    ctx.fillRect(at - 0.75, top, 1.5, 16);
    ctx.beginPath();
    ctx.moveTo(at, top);
    ctx.lineTo(at + 8, top + 4);
    ctx.lineTo(at, top + 8);
    ctx.fill();
  }
}

export const still = (): boolean => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Runs `step` a frame at a time from 0 to 1 over `ms`; returns what stops it. A reader who asked
 * for less motion gets the end at once. */
export function animate(ms: number, step: (t: number) => void, done?: () => void): () => void {
  if (still()) {
    step(1);
    done?.();
    return () => {};
  }
  let [frame, from] = [0, -1];
  const go = (now: number) => {
    if (from < 0) from = now;
    const t = Math.min(1, (now - from) / ms);
    step(t);
    if (t < 1) frame = requestAnimationFrame(go);
    else done?.();
  };
  frame = requestAnimationFrame(go);
  return () => cancelAnimationFrame(frame);
}

export const ease = (t: number): number => (t < 0.5 ? 2 * t * t : 1 - 2 * (1 - t) * (1 - t));

const whole = new Intl.NumberFormat("en-GB");
/** A count, its thousands apart. */
export const count = (n: number): string => whole.format(Math.round(n));

/** `ns` nanoseconds to three figures, in the unit that suits it. */
export function duration(ns: number): string {
  const [unit, per] = ns < 999.5 ? ["ns", 1] : ns < 999.5e3 ? ["µs", 1e3] : ns < 999.5e6 ? ["ms", 1e6] : ["s", 1e9];
  return `${figures(ns / Number(per))} ${unit}`;
}

/** `x` to three figures, without an exponent. */
export function figures(x: number): string {
  if (x === 0) return "0";
  const places = Math.max(0, 2 - Math.floor(Math.log10(Math.abs(x) * 1.0005)));
  return x.toFixed(Math.min(3, places));
}

/** Pan and zoom on a stage as the viewer has them: a drag pans, Ctrl or Cmd with the wheel, or a
 * pinch, zooms, and Shift with the wheel, or a sideways swipe, pans. A plain wheel scrolls the page. */
export function navigate(
  stage: Stage,
  on: {
    /** Pans by `dx` CSS pixels. */
    pan(dx: number): void;
    /** Zooms by `factor`, above 1 to a narrower window, about `x`. */
    zoom(factor: number, x: number): void;
    hover?(x: number | null, y: number): void;
    tap?(x: number, y: number): void;
    /** Whether a press at `x`, `y` is this stage's to drag. */
    grabs?(x: number, y: number): boolean;
  },
): void {
  const el = stage.canvas;
  el.style.touchAction = "pan-y";
  const held = new Map<number, { x: number; y: number }>();
  let moved = 0;
  const at = (e: PointerEvent | WheelEvent) => {
    const r = el.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };
  el.addEventListener("wheel", (e) => {
    const { x } = at(e);
    const unit = e.deltaMode === 1 ? 16 : 1;
    if (e.ctrlKey || e.metaKey) on.zoom(Math.exp(-e.deltaY * unit * (e.deltaMode === 0 && Math.abs(e.deltaY) < 40 ? 0.01 : 0.002)), x);
    else if (e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) on.pan(-(e.shiftKey && e.deltaX === 0 ? e.deltaY : e.deltaX) * unit);
    else return;
    e.preventDefault();
  }, { passive: false });
  el.addEventListener("pointerdown", (e) => {
    const p = at(e);
    if (e.button !== 0 || (held.size === 0 && on.grabs && !on.grabs(p.x, p.y))) return;
    held.set(e.pointerId, p);
    moved = 0;
    el.setPointerCapture(e.pointerId);
  });
  el.addEventListener("pointermove", (e) => {
    const p = at(e);
    const was = held.get(e.pointerId);
    if (e.pointerType === "mouse") on.hover?.(p.x, p.y);
    if (!was) return;
    moved += Math.abs(p.x - was.x) + Math.abs(p.y - was.y);
    if (held.size === 1) {
      if (moved > 3) on.pan(p.x - was.x);
    } else {
      const other = [...held.entries()].find(([id]) => id !== e.pointerId)![1];
      const [before, after] = [Math.abs(was.x - other.x), Math.abs(p.x - other.x)];
      on.pan((p.x - was.x) / 2);
      if (before > 8 && after > 8) on.zoom(after / before, (p.x + other.x) / 2);
    }
    held.set(e.pointerId, p);
  });
  const up = (e: PointerEvent) => {
    const p = held.get(e.pointerId);
    if (!held.delete(e.pointerId)) return;
    if (e.type === "pointerup" && moved <= 3 && held.size === 0 && p) on.tap?.(p.x, p.y);
  };
  el.addEventListener("pointerup", up);
  el.addEventListener("pointercancel", up);
  el.addEventListener("pointerleave", (e) => e.pointerType === "mouse" && on.hover?.(null, 0));
}
