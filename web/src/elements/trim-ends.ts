// The two ends of what is kept of a capture, at the strip's: a bar each to drag, with its time in a
// field to type over. The strip shows what goes hatched. shaping.ts holds what each channel keeps.

import { browserKey } from "../keys.ts";
import type { Plot } from "../render/plot.ts";
import { keyStep, snap, type Span } from "../shape-rules.ts";
import type { RecordingInfo } from "../source.ts";
import type { Window } from "../trail.ts";
import type { Capture } from "./capture.ts";
import { el } from "./dom.ts";
import { byFinger, FINGER_PX } from "./finger.ts";
import type { Over } from "./over.ts";
import type { ShapingEditor, Stood } from "./shaping.ts";
import type { Strip } from "./strip.ts";
import { NO_TIME, tickTyped, timeIn, timeWidth } from "./time-field.ts";
import { of, tr } from "../tr.ts";

const SIDES = ["first", "last"] as const;
export type Side = (typeof SIDES)[number];

/** A bar's width, which is the room beside the strip on a phone, CSS px. */
const BAR = 10;
/** What a field is wider than its time by, and how far it stands from its bar: clear of the handle
 * that the strip's window has there, or of the room a finger has to take hold of the bar. */
const FIELD = 14;
const APART = { mouse: 12, finger: FINGER_PX - BAR } as const;
const FONT_PX = 12;

export const ENDS_CSS = `.trim-ends { position: absolute; left: var(--from); width: var(--wide); top: calc(var(--bar) - 4px); height: calc(var(--high) + 8px); pointer-events: none; }
.trim-ends > * { position: absolute; top: 0; bottom: 0; box-sizing: border-box; }
.trim-ends .gone { top: 4px; bottom: 4px; background: repeating-linear-gradient(-45deg, var(--rule, GrayText) 0 1px, transparent 1px 6px), color-mix(in srgb, var(--page, Canvas) 78%, transparent); }
.trim-ends .held { border: solid var(--ink, CanvasText); border-width: 2.5px 0; }
.trim-ends .bar { width: ${BAR}px; background: var(--ink, CanvasText); pointer-events: auto; touch-action: none; cursor: ew-resize; }
.trim-ends .bar.first { margin-left: -${BAR}px; border-radius: 5px 0 0 5px; }
.trim-ends .bar.last { border-radius: 0 5px 5px 0; }
.trim-ends .bar::before { content: ""; position: absolute; left: 4px; top: 30%; bottom: 30%; width: 2px; border-radius: 1px; background: var(--page, Canvas); }
.trim-ends .bar:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 2px; }
@media (pointer: coarse) { .trim-ends .bar::after { content: ""; position: absolute; inset: 0 ${BAR - FINGER_PX}px 0 0; } .trim-ends .bar.last::after { inset: 0 0 0 ${BAR - FINGER_PX}px; } }
.trim-ends input { top: 50%; bottom: auto; height: 22px; min-height: 0; margin: 0; translate: 0 -50%; padding: 0 5px; border: 1px solid var(--rule, GrayText); border-radius: 4px; background: var(--raised, Canvas); color: var(--ink, CanvasText);
  font: 600 ${FONT_PX}px var(--font-figures, ui-monospace, monospace); font-variant-numeric: tabular-nums; text-align: center; pointer-events: auto; }
.trim-ends input:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 1px; }
.trim-ends input[aria-invalid] { text-decoration: underline wavy; }
/* Where the two would lie over each other, the one in use shows. */
.trim-ends.close input:not(.used) { opacity: 0; pointer-events: none; }
.trim-ends .why { top: calc(100% + 2px); bottom: auto; padding: 3px 8px; border-radius: 4px; background: var(--ink, CanvasText); color: var(--page, Canvas); font: 12px/16px var(--font-text, inherit); white-space: nowrap; }
.trim-ends .why:empty, .viewer.persisting .trim-ends { display: none; }
@media print { .trim-ends { display: none; } }
`;

export interface EndsHost {
  readonly plot: Plot;
  readonly editor: ShapingEditor;
  readonly strip: Strip;
  readonly capture: Capture;
  info(): RecordingInfo | null;
  /** The strip's span. */
  whole(): Window;
}

/** How near an edge an end lands on it, CSS px of the strip. */
const SNAP_PX = 6;

export class Ends {
  readonly #host: EndsHost;
  readonly #el = el("div", "trim-ends");
  readonly #held = el("div", "held");
  readonly #why = el("div", "why");
  readonly #over: Over;
  readonly #parts: Record<Side, { readonly gone: HTMLElement; readonly bar: HTMLElement; readonly field: HTMLInputElement; tick: number; shown: string }>;
  #sized: readonly unknown[] = [];
  #field = 0;
  #used: Side | null = null;

  constructor(over: Over, host: EndsHost) {
    this.#host = host;
    this.#over = over;
    this.#why.setAttribute("role", "alert");
    const part = (side: Side) => {
      const bar = el("div", `bar ${side}`);
      const first = side === "first";
      const said = { part: "trim-end", role: "slider", tabindex: "0", "aria-orientation": "horizontal", "aria-label": first ? tr("Start of what is kept") : tr("End of what is kept"), title: first ? tr("Drag to cut the start off") : tr("Drag to cut the end off") };
      for (const [name, value] of Object.entries(said)) bar.setAttribute(name, value);
      const field = Object.assign(el("input", side), { type: "text", spellcheck: false, autocomplete: "off", ariaLabel: first ? tr("Time of the start of what is kept") : tr("Time of the end of what is kept") });
      field.setAttribute("part", "trim-time");
      return { gone: el("div", "gone"), bar, field, tick: NaN, shown: "" };
    };
    this.#parts = { first: part("first"), last: part("last") };
    const { first, last } = this.#parts;
    this.#el.append(first.gone, last.gone, this.#held, first.bar, first.field, last.field, last.bar, this.#why);
    this.#el.hidden = true;
    over.el.append(this.#el);
    for (const side of SIDES) this.#listen(side);
  }

  set shown(on: boolean) {
    this.#el.hidden = !on;
  }

  /** Puts the ends where they are on the strip. */
  follow(): void {
    const width = this.#over.wide;
    if (this.#el.hidden || width <= 0) return;
    const { plot } = this.#host;
    const [info, span] = [this.#host.info(), this.#span];
    const whole = this.#host.whole();
    if (!info || !plot.palette || !(whole.end > whole.start)) return;
    const sized = [info.length, info.timebase, plot.palette];
    if (sized.some((v, i) => v !== this.#sized[i])) {
      this.#sized = sized;
      this.#field = timeWidth(plot, info, FONT_PX) + FIELD;
      for (const side of SIDES) this.#parts[side].field.style.width = `${this.#field}px`;
    }
    const kept = span?.kept ?? { from: whole.start, to: whole.end };
    const x = (tick: number) => Math.max(0, Math.min(width, Math.round(((tick - whole.start) / (whole.end - whole.start)) * width)));
    const [a, b] = [x(kept.from), x(kept.to)];
    const { first, last } = this.#parts;
    Object.assign(first.gone.style, { left: "0px", width: `${a}px` });
    Object.assign(last.gone.style, { left: `${b}px`, width: `${width - b}px` });
    Object.assign(this.#held.style, { left: `${a}px`, width: `${b - a}px` });
    first.bar.style.left = `${a}px`;
    last.bar.style.left = `${b}px`;
    const need = this.#field + BAR + 4;
    const [before, after] = [a >= need, width - b >= need];
    const apart = byFinger() ? APART.finger : APART.mouse;
    const at = [before ? a - need + 2 : a + apart, after ? b + BAR + 2 : b - apart - this.#field];
    first.field.style.left = `${Math.max(0, Math.min(width - this.#field, at[0]))}px`;
    last.field.style.left = `${Math.max(0, Math.min(width - this.#field, at[1]))}px`;
    // One field inside what is kept may lie over the other bar, and both over each other.
    this.#el.classList.toggle("close", !(before && after) && b - a < (before || after ? 1 : 2) * (this.#field + apart) + apart);
    this.#say("first", kept.from, info);
    this.#say("last", kept.to, info);
  }

  #say(side: Side, tick: number, info: RecordingInfo): void {
    const p = this.#parts[side];
    if (p.tick === tick) return;
    const typed = this.#typing(p.field) && p.field.value !== p.shown;
    p.tick = tick;
    p.shown = timeIn(info, tick);
    p.bar.ariaValueText = p.shown;
    const whole = this.#host.whole();
    Object.assign(p.bar, { ariaValueMin: "0", ariaValueMax: "100", ariaValueNow: String(Math.round((100 * (tick - whole.start)) / (whole.end - whole.start))) });
    if (!typed) p.field.value = p.shown;
  }

  #typing(field: HTMLInputElement): boolean {
    return (field.getRootNode() as ShadowRoot).activeElement === field;
  }

  /** What is kept of the channels taken and all they have; null where none is taken. */
  get #span() {
    return this.#host.editor.span(this.#host.capture.taken);
  }

  /** `tick`, or an edge of a channel taken within `reach` ticks of it, on the strip or in the plot. */
  #snapped(tick: number, reach: number): number {
    const { plot, strip } = this.#host;
    const drawn = plot.drawn.flatMap((t) => (t.tile?.kind === "edges" && !plot.pale.has(t.index) ? [t.tile.data.ticks] : []));
    return tick + (snap([[tick]], [...strip.edges, ...drawn], 0, { from: -Infinity, to: Infinity }, reach) ?? 0);
  }

  /** `tick` where `side` can stand: in what the channels taken have, and a tick from the other end. */
  #able(side: Side, tick: number, { kept, all }: { readonly kept: Span; readonly all: Span }): number {
    return side === "first" ? Math.max(all.from, Math.min(kept.to - 1, tick)) : Math.min(all.to, Math.max(kept.from + 1, tick));
  }

  #listen(side: Side): void {
    const host = this.#host;
    const { editor } = host;
    const { bar, field } = this.#parts[side];
    const edge = () => this.#parts[side].tick;
    const go = (tick: number, from: Stood) => {
      const span = this.#span;
      if (span) editor.trimEnd(side, this.#able(side, tick, span), from);
      this.follow();
    };
    const uses = (is: boolean) => {
      if (is) this.#used = side;
      else if (this.#used === side) this.#used = null;
      for (const s of SIDES) this.#parts[s].field.classList.toggle("used", s === this.#used);
    };
    let drag: { readonly id: number; readonly x: number; readonly edge: number; readonly stood: Stood } | null = null;
    bar.addEventListener("pointerdown", (e) => {
      if (e.button !== 0 || drag || !this.#span) return;
      e.preventDefault();
      bar.setPointerCapture(e.pointerId);
      bar.focus({ preventScroll: true });
      drag = { id: e.pointerId, x: e.clientX, edge: edge(), stood: editor.stood(side, edge(), false) };
    });
    bar.addEventListener("pointermove", (e) => {
      if (drag?.id !== e.pointerId) return;
      const { start, end } = host.whole();
      const per = (end - start) / this.#over.wide;
      const to = Math.round(drag.edge + (e.clientX - drag.x) * per);
      go(e.altKey ? to : this.#snapped(to, SNAP_PX * per), drag.stood);
    });
    const end = (e: PointerEvent) => {
      if (drag?.id !== e.pointerId) return;
      drag = null;
      editor.settled();
    };
    bar.addEventListener("pointerup", end);
    bar.addEventListener("pointercancel", end);
    bar.addEventListener("keydown", (e) => {
      const span = this.#span;
      if (browserKey(e) || !span) return;
      if (e.key === "Escape") {
        if (drag) bar.releasePointerCapture(drag.id);
        drag = null;
        if (!editor.takeBack()) return;
        this.follow();
      } else {
        // The plot's own pixels, so that a window zoomed in moves an end finely.
        const by = keyStep(host.plot.perPx, e.shiftKey);
        const to = { ArrowLeft: edge() - by, ArrowRight: edge() + by, Home: side === "first" ? span.all.from : NaN, End: side === "last" ? span.all.to : NaN }[e.key];
        if (to === undefined || Number.isNaN(to)) return;
        go(to, editor.stood(side, edge(), true));
        editor.settled();
      }
      e.preventDefault();
      e.stopPropagation();
    });
    for (const e of [bar, field]) {
      e.addEventListener("pointerenter", () => uses(true));
      e.addEventListener("pointerleave", () => !drag && !this.#el.querySelector(":focus") && uses(false));
      e.addEventListener("focus", () => uses(true));
      e.addEventListener("blur", () => uses(false));
    }
    const refuse = (why: string | null) => {
      if (why === null) field.removeAttribute("aria-invalid");
      else field.setAttribute("aria-invalid", "true");
      this.#why.textContent = why ?? "";
      this.#why.style.left = side === "first" ? field.style.left : "auto";
      this.#why.style.right = side === "first" ? "auto" : `${this.#over.wide - parseFloat(field.style.left) - this.#field}px`;
    };
    const take = (): boolean => {
      const [info, span] = [host.info(), this.#span];
      if (!info || field.value === this.#parts[side].shown) return true;
      const to = tickTyped(field.value, this.#parts[side].shown, info);
      refuse(to === null ? of(NO_TIME) : span === null ? tr("Take a channel first") : null);
      if (to === null || !span) return false;
      go(to, editor.stood(side, edge(), false));
      editor.settled();
      // The time it came to, which the channels' data may have held short of what was typed.
      field.value = this.#parts[side].shown;
      return true;
    };
    field.addEventListener("focus", () => field.select());
    field.addEventListener("input", () => refuse(null));
    field.addEventListener("keydown", (e) => {
      if (e.key === "Escape") field.value = this.#parts[side].shown;
      else if (e.key !== "Enter") return;
      else if (!take()) return e.preventDefault();
      refuse(null);
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") bar.focus({ preventScroll: true });
      else field.select();
    });
    field.addEventListener("blur", () => {
      if (this.#typing(field)) return;
      if (!take()) field.value = this.#parts[side].shown;
      refuse(null);
    });
  }
}
