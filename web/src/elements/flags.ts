// The flags of a view's cursors, on their rules over the time axis: each carries its time in a field,
// to drag along or to type over, and between the two stands how long it is from one to the other.

import { formatInterval } from "../readouts.ts";
import type { Plot } from "../render/plot.ts";
import { readingStep, type RecordingInfo } from "../source.ts";
import { toTicks, typedTime, type TimeSpec } from "../time.ts";

type Which = "a" | "b";
const BOTH = ["a", "b"] as const;

const FONT_PX = 12;
/** What a flag is wider than its time by: its letter and the room around the two, CSS px. */
const LETTER = 27;
/** What it is wider by with the arrow to a cursor out of sight. */
const ARROW = 10;
/** What a field is wider than its time by, the room for its caret among it. */
const FIELD = 6;
/** The least room between a flag and what stands beside it. */
const GAP = 8;

export const FLAGS_HTML = `<div class="flags">${BOTH.map((which) => `<div class="flag" part="cursor-flag" data-cursor="${which}" hidden>
    <span class="letter" aria-hidden="true">${which.toUpperCase()}</span><input class="time" part="cursor-time" type="text" spellcheck="false" autocomplete="off" aria-label="Time of cursor ${which.toUpperCase()}" aria-describedby="flag-why">
  </div>`).join("")}<div class="between" aria-hidden="true" hidden></div><div class="why" id="flag-why" role="alert"></div></div>`;

export const FLAGS_CSS = `.flags { position: absolute; bottom: 0; height: 22px; pointer-events: none; font: 600 ${FONT_PX}px var(--font-figures, ui-monospace, monospace); font-variant-numeric: tabular-nums; }
.flags > * { position: absolute; left: 0; top: 0; height: 100%; box-sizing: border-box; display: flex; align-items: center; white-space: pre; }
.flags > [hidden] { display: none; }
.flag { justify-content: space-between; padding: 0 5px; pointer-events: auto; touch-action: none; cursor: ew-resize; border-radius: 2px;
  background: var(--ink, CanvasText); color: var(--page, Canvas); print-color-adjust: exact; }
.flag.left::before { content: "‹"; }
.flag.right::after { content: "›"; }
.flag .time { flex: none; height: 100%; margin: 0; padding: 0 2px; min-height: 0; box-sizing: border-box; border: 0; border-radius: 0; background: none; color: inherit; font: inherit;
  text-align: right; cursor: inherit; }
.flag .time:focus { outline: none; cursor: text; }
.flag:focus-within { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 2px; }
.flag .time[aria-invalid] { text-decoration: underline wavy; }
.flags > .between { padding: 0 6px; color: var(--ink, CanvasText); }
.flags > .why { top: calc(100% + 5px); height: auto; padding: 3px 8px; border-radius: 4px; background: var(--ink, CanvasText); color: var(--page, Canvas); font: 12px/16px var(--font-text, inherit); }
.flags > .why:empty { display: none; }
`;

/** Where a flag stands: its left edge and its width, and the side its cursor is out of sight on. */
export interface FlagPlace {
  readonly left: number;
  readonly width: number;
  readonly past: "left" | "right" | null;
}

/** Where the flags of cursors `a` and `b` stand, their rules at those places on a plot `room` wide,
 * each flag `width` wide: of two, outside what lies between them, and one alone after its rule, or
 * before it where it has no room there. A cursor out of sight leaves its flag at that edge, and
 * neither covers the other. `between` is where the time from one to the other stands, `gap` wide:
 * between them, else after them, else before them; null where it has no room. */
export function placeFlags(a: number | null, b: number | null, room: number, width: number, gap: number): { a: FlagPlace | null; b: FlagPlace | null; between: number | null } {
  const of = (x: number, before: boolean) => {
    const past = x < 0 ? ("left" as const) : x > room ? ("right" as const) : null;
    const w = width + (past ? ARROW : 0);
    return { left: Math.max(0, Math.min(room - w, before ? x + 1 - w : x)), width: w, past };
  };
  if (a === null || b === null) {
    const alone = (x: number | null) => (x === null ? null : of(x, x + width > room && x <= room));
    return { a: alone(a), b: alone(b), between: null };
  }
  const [first, last] = [of(Math.min(a, b), true), of(Math.max(a, b), false)];
  if (first.left + first.width + 2 > last.left) {
    last.left = Math.min(first.left + first.width + 2, room - last.width);
    first.left = Math.min(first.left, last.left - first.width - 2);
  }
  const [end, start] = [first.left + first.width, last.left + last.width];
  const between =
    last.left - end >= gap + 2 * GAP ? (end + last.left - gap) / 2 : start + GAP + gap <= room ? start + GAP : first.left - GAP - gap >= 0 ? first.left - GAP - gap : null;
  return a <= b ? { a: first, b: last, between } : { a: last, b: first, between };
}

/** The tick typed in place of the time `shown`: a time, a number alone in the unit shown, or
 * "1234 ticks". */
function typed(text: string, shown: string): number | TimeSpec | null {
  const ticks = /^(\d+)\s*ticks?$/.exec(text.trim());
  return ticks ? Number(ticks[1]) : typedTime(text, shown);
}

/** What the flags ask of their view. */
export interface FlagsHost {
  readonly plot: Plot;
  info(): RecordingInfo | null;
  /** The pointer took hold of a cursor's flag, moved with it, and let it go: whether it had moved. */
  grab(which: Which, e: PointerEvent): void;
  drag(e: PointerEvent): void;
  drop(e: PointerEvent): boolean;
  /** Puts a cursor at `tick` and brings it into sight, or says why it can't be there. */
  put(which: Which, tick: number): string | null;
  /** Gives the focus back to the plot. */
  back(): void;
}

export class Flags {
  readonly el: HTMLElement;
  readonly #host: FlagsHost;
  readonly #flags: Record<Which, { readonly el: HTMLElement; readonly field: HTMLInputElement; tick: number | null; shown: string }>;
  readonly #between: HTMLElement;
  readonly #why: HTMLElement;
  /** The room there is, the width of a flag in sight, and what the two were worked out for. */
  #room = 0;
  #width = 0;
  #sized: readonly unknown[] = [];
  #apart = { from: 0, to: 0, width: 0 };
  /** The flag whose field the reader types in. */
  #typing: Which | null = null;

  constructor(root: ShadowRoot, host: FlagsHost) {
    this.#host = host;
    this.el = root.querySelector(".flags")!;
    this.#between = this.el.querySelector(".between")!;
    this.#why = this.el.querySelector(".why")!;
    const flag = (which: Which) => {
      const el = this.el.querySelector<HTMLElement>(`[data-cursor=${which}]`)!;
      return { el, field: el.querySelector("input")!, tick: null, shown: "" };
    };
    this.#flags = { a: flag("a"), b: flag("b") };
    for (const which of BOTH) this.#listen(which);
  }

  /** The flags over the plot from `left` on, `room` wide, `height` high, on `ground`. */
  place(left: number, room: number, height: number, ground: string): void {
    Object.assign(this.el.style, { left: `${left}px`, width: `${room}px`, height: `${height}px` });
    this.#between.style.backgroundColor = ground;
    this.#room = room;
  }

  /** Puts the flags where the plot has just drawn the cursors. */
  follow(): void {
    const { plot } = this.#host;
    const info = this.#host.info();
    const l = plot.layout;
    if (!info || !l || this.#room <= 0) return;
    const { a, b } = plot.cursors;
    if (a !== null || b !== null) this.#measure(info);
    this.#say("a", a, info);
    this.#say("b", b, info);
    const at = (t: number | null) => (t === null ? null : Math.round(plot.xAt(t)) - l.plotLeft);
    this.#sayBetween(a, b, info);
    const placed = placeFlags(at(a), at(b), this.#room, this.#width, this.#apart.width);
    for (const which of BOTH) {
      const p = placed[which];
      const { el } = this.#flags[which];
      if (!p) continue;
      el.style.width = `${p.width}px`;
      el.style.transform = `translateX(${p.left}px)`;
      el.classList.toggle("left", p.past === "left");
      el.classList.toggle("right", p.past === "right");
    }
    this.#between.hidden = placed.between === null;
    if (placed.between !== null) this.#between.style.transform = `translateX(${placed.between}px)`;
    const said = this.#typing && placed[this.#typing];
    if (said && this.#why.textContent) this.#why.style.transform = `translateX(${Math.max(0, Math.min(said.left, this.#room - this.#why.offsetWidth))}px)`;
  }

  /** The width every time of the recording fits in: a flag's stays as its time changes. */
  #measure(info: RecordingInfo): void {
    const { plot } = this.#host;
    const p = plot.palette;
    const now = [info, p, this.#room];
    if (!p || now.every((v, i) => v === this.#sized[i])) return;
    this.#sized = now;
    const time = (t: number) => formatInterval(Math.round(t), info.timebase, readingStep(info));
    // The most digits before the point are just short of a second, a millisecond and so on.
    const second = info.timebase.num / info.timebase.den;
    const most = [info.length, ...[1, 1e-3, 1e-6, 1e-9].map((s) => s * second * 0.999).filter((t) => t >= 1 && t < info.length)];
    const times = most.map(time);
    const field = (px: number) => Math.ceil(Math.max(...times.map((t) => plot.measure(t, `600 ${px}px ${p.fontFigures}`)))) + FIELD;
    // Two side by side on the narrowest plot set their times smaller, by whole pixels: a browser may
    // round a figure's width, so what fits is what it measures.
    let px = FONT_PX;
    while (px > 6 && 2 * (field(px) + LETTER) + 2 > this.#room) px--;
    this.#width = field(px) + LETTER;
    this.el.style.fontSize = px < FONT_PX ? `${px}px` : "";
    for (const which of BOTH) this.#flags[which].field.style.width = `${field(px)}px`;
  }

  #say(which: Which, tick: number | null, info: RecordingInfo): void {
    const f = this.#flags[which];
    if (f.tick === tick) return;
    f.tick = tick;
    f.el.hidden = tick === null;
    if (tick === null) return;
    const typed = this.#typing === which && f.field.value !== f.shown;
    f.shown = formatInterval(tick, info.timebase, readingStep(info));
    if (typed) return;
    f.field.value = f.shown;
    if (this.#typing === which) f.field.select();
  }

  #sayBetween(a: number | null, b: number | null, info: RecordingInfo): void {
    if (a === null || b === null || (this.#apart.from === a && this.#apart.to === b)) return;
    this.#between.textContent = `Δ ${formatInterval(Math.abs(b - a), info.timebase, readingStep(info))}`;
    this.#between.hidden = false;
    this.#apart = { from: a, to: b, width: this.#between.offsetWidth };
  }

  #listen(which: Which): void {
    const f = this.#flags[which];
    const { el, field } = f;
    const host = this.#host;
    let held = false;
    // A press takes hold of the flag, and only one that moved nothing goes to its field.
    el.addEventListener("mousedown", (e) => this.#typing !== which && e.preventDefault());
    el.addEventListener("pointerdown", (e) => {
      if (e.button !== 0 || held || this.#typing === which) return;
      el.setPointerCapture(e.pointerId);
      held = true;
      host.grab(which, e);
    });
    el.addEventListener("pointermove", (e) => held && host.drag(e));
    const end = (e: PointerEvent) => {
      if (!held) return;
      held = false;
      if (host.drop(e) || e.type === "pointercancel" || f.tick === null) return;
      if (el.classList.contains("left") || el.classList.contains("right")) host.put(which, f.tick);
      else {
        field.focus({ preventScroll: true });
        field.select();
      }
    };
    el.addEventListener("pointerup", end);
    el.addEventListener("pointercancel", end);

    field.addEventListener("focus", () => (this.#typing = which));
    field.addEventListener("input", () => this.#refuse(which, null));
    field.addEventListener("keydown", (e) => {
      if (e.key === "Escape") field.value = f.shown;
      else if (e.key !== "Enter" || !this.#take(which)) {
        if (e.key === "Enter") e.preventDefault();
        return;
      }
      e.preventDefault();
      e.stopPropagation();
      host.back();
    });
    // A phone's keyboard put away takes the time as Enter does. The focus going to something else
    // leaves the cursor where it is: a press on the plot has its own place in mind.
    field.addEventListener("blur", (e) => {
      // The window lost the focus, and gives it back here.
      if ((field.getRootNode() as ShadowRoot).activeElement === field) return;
      if (e.relatedTarget === null && field.value !== f.shown) this.#take(which);
      this.#typing = null;
      this.#refuse(which, null);
      field.value = f.shown;
    });
  }

  /** Puts the cursor where its field says, or says at the flag why not: whether it is there. */
  #take(which: Which): boolean {
    const f = this.#flags[which];
    const info = this.#host.info();
    if (!info || f.tick === null) return false;
    const to = f.field.value === f.shown ? f.tick : typed(f.field.value, f.shown);
    const why = to === null ? 'Write a time as "12.4 ms"' : this.#host.put(which, typeof to === "number" ? to : toTicks(to, info.timebase));
    this.#refuse(which, why);
    return why === null;
  }

  #refuse(which: Which, why: string | null): void {
    const { field } = this.#flags[which];
    if (why === null) field.removeAttribute("aria-invalid");
    else field.setAttribute("aria-invalid", "true");
    if (this.#why.textContent === (why ?? "")) return;
    this.#why.textContent = why ?? "";
    if (why !== null) this.follow();
  }
}
