// The flags of a view's cursors, on their rules over the time axis: each carries its time in a
// field, to drag along or to type over. Beside the two stands how long it is from one to the other,
// with what can be done with that stretch, and beside one alone what can be done there.

import { formatInterval } from "../readouts.ts";
import type { Palette } from "../palette.ts";
import type { Marked } from "../render/marks.ts";
import { readingStep, type RecordingInfo } from "../source.ts";
import { el } from "./dom.ts";
import { byFinger } from "./finger.ts";
import { icon, type IconName } from "./icons.ts";
import { Menu, type MenuItem } from "./menu.ts";
import { NO_TIME, tickTyped, timeIn, timeWidth } from "./time-field.ts";
import { of, tr } from "../tr.ts";

type Which = "a" | "b";
const BOTH = ["a", "b"] as const;

const FONT_PX = 12;
/** What a flag is wider than its time by: its letter and the room around the two, CSS px. */
const LETTER = 27;
/** What it is wider by with the arrow to a cursor out of sight. */
const ARROW = 10;
/** What a field is wider than its time by, the room for its caret among it. */
const FIELD = 6;
/** What the length from A to B is wider than its text by. */
const APART = 12;
/** The least room between a flag and what stands beside it: a finger's button has its own around its mark. */
const GAP = { mouse: 8, finger: 2 } as const;
/** How much of what stands beside the flags shows, the most first: the length with each tool's mark
 * and words, with the marks, with one mark for them all, and that mark alone. */
const FORMS = ["words", "marks", "one", "alone"] as const;

export const FLAGS_HTML = `<div class="flags">${BOTH.map((which) => `<div class="flag" part="cursor-flag" data-cursor="${which}" hidden>
    <span class="letter" aria-hidden="true">${which.toUpperCase()}</span><input class="time" part="cursor-time" type="text" spellcheck="false" autocomplete="off" aria-describedby="flag-why">
  </div>`).join("")}<div class="beside" part="cursor-tools" role="group" aria-label="From A to B" hidden><span class="apart"></span></div><div class="why" id="flag-why" role="alert"></div></div>`;

export const FLAGS_CSS = `.flags { position: absolute; bottom: 0; height: 22px; pointer-events: none; font: 600 ${FONT_PX}px var(--font-figures, ui-monospace, monospace); font-variant-numeric: tabular-nums; }
.flags > * { position: absolute; left: 0; top: 0; height: 100%; box-sizing: border-box; display: flex; align-items: center; white-space: pre; }
.flags > [hidden] { display: none; }
.flag { justify-content: space-between; padding: 0 5px; border-top: var(--reach, 0) solid transparent; pointer-events: auto; touch-action: none; cursor: ew-resize; border-radius: 2px;
  background: var(--ink, CanvasText) padding-box; color: var(--page, Canvas); print-color-adjust: exact; }
.flag.left::before { content: "‹"; }
.flag.right::after { content: "›"; }
.flag .time { flex: none; height: calc(100% + var(--reach, 0px)); margin: calc(-1 * var(--reach, 0px)) 0 0; padding: var(--reach, 0) 2px 0; min-height: 0; box-sizing: border-box; border: 0; border-radius: 0; background: none; color: inherit; font: inherit;
  text-align: right; cursor: inherit; }
.flag .time:focus { outline: none; cursor: text; }
.flag:focus-within { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 2px; }
.flag .time[aria-invalid] { text-decoration: underline wavy; }
.flags > .beside { gap: 1px; border-radius: 4px; color: var(--ink, CanvasText); }
.beside .apart { padding: var(--reach, 0) ${APART / 2}px 0; }
.beside button { display: inline-flex; align-items: center; gap: 6px; height: 100%; min-height: 0; margin: 0; padding: 0 7px; border: 0; border-top: var(--reach, 0) solid transparent; border-radius: 4px; background: none padding-box;
  font: 13px/1 var(--font-text, inherit); pointer-events: auto; }
.beside button:is(:hover, [aria-pressed=true], [aria-expanded=true]) { background-color: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.beside button:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -2px; }
.beside.words .menu-button, .beside.marks :is(.menu-button, .tool > span), .beside:is(.one, .alone) .tool, .beside.alone .apart { display: none; }
@media print { .beside button { display: none; } }
.flags > .why { top: calc(100% + 5px); height: auto; padding: 3px 8px; border-radius: 4px; background: var(--ink, CanvasText); color: var(--page, Canvas); font: 12px/16px var(--font-text, inherit); }
.flags > .why:empty { display: none; }
`;

/** Where a flag stands: its left edge and its width, and the side its cursor is out of sight on. */
export interface FlagPlace {
  readonly left: number;
  readonly width: number;
  readonly past: "left" | "right" | null;
}

/** Where the flags of cursors `a` and `b` stand, their rules at those places on a plot `room`
 * wide, each flag `width` wide: of two, outside what lies between them, and one alone after its
 * rule, or before it where it has no room there. A cursor out of sight leaves its flag at that
 * edge, and neither covers the other. `beside` is where what goes with them stands: between the
 * two, else after them, else before them, as the first of its forms, `gaps` wide each, that has
 * the room; null where none has. */
export function placeFlags(a: number | null, b: number | null, room: number, width: number, gaps: readonly number[], apart: number = GAP.mouse): { a: FlagPlace | null; b: FlagPlace | null; beside: { readonly left: number; readonly form: number } | null } {
  const of = (x: number, before: boolean) => {
    const past = x < 0 ? ("left" as const) : x > room ? ("right" as const) : null;
    const w = width + (past ? ARROW : 0);
    return { left: Math.max(0, Math.min(room - w, before ? x + 1 - w : x)), width: w, past };
  };
  if (a === null || b === null) {
    const x = a ?? b;
    if (x === null) return { a: null, b: null, beside: null };
    const alone = of(x, x + width > room && x <= room);
    return { a: a === null ? null : alone, b: b === null ? null : alone, beside: stood(alone, alone, room, gaps, apart) };
  }
  const [first, last] = [of(Math.min(a, b), true), of(Math.max(a, b), false)];
  if (first.left + first.width + 2 > last.left) {
    last.left = Math.min(first.left + first.width + 2, room - last.width);
    first.left = Math.min(first.left, last.left - first.width - 2);
  }
  const beside = stood(first, last, room, gaps, apart);
  return a <= b ? { a: first, b: last, beside } : { a: last, b: first, beside };
}

/** Where what goes with flags `first` to `last` stands. */
function stood(first: FlagPlace, last: FlagPlace, room: number, gaps: readonly number[], apart: number): { readonly left: number; readonly form: number } | null {
  const [end, start] = [first.left + first.width, last.left + last.width];
  const fits = (gap: number) =>
    last.left - end >= gap + 2 * apart ? (end + last.left - gap) / 2 : start + apart + gap <= room ? start + apart : first.left - apart - gap >= 0 ? first.left - apart - gap : null;
  const form = gaps.findIndex((gap) => fits(gap) !== null);
  return form < 0 ? null : { left: fits(gaps[form])!, form };
}

/** What can be done with the stretch from A to B, or at the one cursor there is. */
export interface FlagTool {
  readonly key: string;
  readonly icon: IconName;
  /** Beside its mark, where there is room; null for one whose mark says it. */
  readonly words: string | null;
  readonly title: string;
  readonly keys?: string;
  /** Whether it stands pressed, and what a press then does; null for one that doesn't. */
  readonly on: { readonly is: boolean; readonly undoes: string } | null;
  press(): void;
}

/** `t` as an entry of a menu. */
export function entryOf(t: FlagTool): MenuItem {
  return { label: t.on?.is ? t.on.undoes : t.title, keys: t.keys, run: () => t.press() };
}

/** The plot in sight, whose cursors the flags are. */
export interface FlagPlot extends Marked {
  readonly palette: Palette | null;
  readonly layout: { readonly plotLeft: number } | null;
}

/** What has the cursors: the timeline, or a persistence view. */
export interface Cursored {
  readonly plot: FlagPlot | null;
  /** The first and the last tick a cursor may be at. */
  readonly reach: readonly [number, number];
  /** The pointer took hold of a cursor's flag, moved with it, and let it go: whether it had moved. */
  grab(which: Which, e: PointerEvent): void;
  drag(e: PointerEvent): void;
  drop(e: PointerEvent): boolean;
  /** Puts a cursor at `tick` and brings it into sight, or says why it can't be there. */
  put(which: Which, tick: number): string | null;
}

/** What the flags ask of their view. */
export interface FlagsHost {
  /** What shows. */
  of(): Cursored;
  info(): RecordingInfo | null;
  /** What stands beside them as the view is now, from the left. */
  tools(): readonly FlagTool[];
  boundary(): Element | null;
  /** Gives the focus back to the plot. */
  back(): void;
}

export class Flags {
  readonly el: HTMLElement;
  readonly #host: FlagsHost;
  readonly #flags: Record<Which, { readonly el: HTMLElement; readonly field: HTMLInputElement; tick: number | null; shown: string }>;
  readonly #beside: HTMLElement;
  readonly #lasts: HTMLElement;
  readonly #menu: Menu;
  readonly #why: HTMLElement;
  /** The tools there are, by their keys, the width they take in each of `FORMS`, and which it is
   * in. */
  #tools: readonly FlagTool[] = [];
  #toolKeys = "";
  #widths: readonly number[] = [];
  #form = -1;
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
    this.#beside = this.el.querySelector(".beside")!;
    this.#lasts = this.el.querySelector(".apart")!;
    this.#why = this.el.querySelector(".why")!;
    this.#menu = new Menu(
      "cursor-tools",
      tr("From A to B"),
      () => this.#tools.map(entryOf),
      () => host.boundary(),
      () => (this.#lasts.hidden ? BOTH.filter((w) => this.#flags[w].tick !== null).map((w) => `${w.toUpperCase()}, ${this.#flags[w].shown}`).join() : tr("A to B, {length}", { length: this.#lasts.textContent!.slice(2) })),
    );
    this.#beside.append(this.#menu.button);
    root.append(this.#menu.list);
    const flag = (which: Which) => {
      const el = this.el.querySelector<HTMLElement>(`[data-cursor=${which}]`)!;
      return { el, field: el.querySelector("input")!, tick: null, shown: "" };
    };
    this.#flags = { a: flag("a"), b: flag("b") };
    for (const which of BOTH) {
      this.#flags[which].field.setAttribute("aria-label", tr("Time of cursor {name}", { name: which.toUpperCase() }));
      this.#listen(which);
    }
  }

  /** The flags over the plot from `left` on, `room` wide, `height` high, on `ground`. */
  place(left: number, room: number, height: number, ground: string): void {
    Object.assign(this.el.style, { left: `${left}px`, width: `${room}px`, height: `${height}px` });
    this.#beside.style.backgroundColor = ground;
    this.#room = room;
  }

  /** Puts the flags where the plot has just drawn the cursors. */
  follow(): void {
    const { plot } = this.#host.of();
    const info = this.#host.info();
    const l = plot?.layout;
    if (!info || !l || this.#room <= 0) return;
    const { a, b } = plot.cursors;
    if (a !== null || b !== null) this.#measure(info);
    this.#say("a", a, info);
    this.#say("b", b, info);
    const at = (t: number | null) => (t === null ? null : Math.round(plot.xAt(t)) - l.plotLeft);
    this.#sayApart(a, b, info);
    this.#lasts.hidden = a === null || b === null;
    if (a !== null || b !== null) this.tooled();
    const lasts = this.#lasts.hidden ? 0 : this.#apart.width;
    const gaps = this.#widths.map((w, i) => (FORMS[i] === "alone" ? w : w + lasts));
    const placed = placeFlags(at(a), at(b), this.#room, this.#width, gaps, byFinger() ? GAP.finger : GAP.mouse);
    for (const which of BOTH) {
      const p = placed[which];
      const { el } = this.#flags[which];
      if (!p) continue;
      el.style.width = `${p.width}px`;
      el.style.transform = `translateX(${p.left}px)`;
      el.classList.toggle("left", p.past === "left");
      el.classList.toggle("right", p.past === "right");
    }
    this.#standBeside(placed.beside);
    const said = this.#typing && placed[this.#typing];
    if (said && this.#why.textContent) this.#why.style.transform = `translateX(${Math.max(0, Math.min(said.left, this.#room - this.#why.offsetWidth))}px)`;
  }

  /** The width every time of the recording fits in: a flag's stays as its time changes. */
  #measure(info: RecordingInfo): void {
    const { plot, reach } = this.#host.of();
    const p = plot!.palette;
    const now = [info, p, this.#room, ...reach];
    if (!p || now.every((v, i) => v === this.#sized[i])) return;
    this.#sized = now;
    const field = (px: number) => timeWidth(plot!, info, px, reach) + FIELD;
    // Two side by side on the narrowest plot set their times smaller, by whole pixels: a browser may
    // round a figure's width, so what fits is what it measures.
    let px = FONT_PX;
    while (px > 6 && 2 * (field(px) + LETTER) + 2 > this.#room) px--;
    this.#width = field(px) + LETTER;
    this.el.style.fontSize = px < FONT_PX ? `${px}px` : "";
    for (const which of BOTH) this.#flags[which].field.style.width = `${field(px)}px`;
    // The tools are measured again, and the length set in the size there is now.
    this.#toolKeys = "";
    this.#apart = { from: NaN, to: NaN, width: 0 };
  }

  /** The tools as the view is now. */
  tooled(): void {
    this.#tools = this.#host.tools();
    const keys = this.#tools.map((t) => `${t.key} ${t.title}`).join();
    if (keys !== this.#toolKeys) {
      this.#toolKeys = keys;
      const of = this.#lasts.hidden ? tr("At the cursor") : tr("From A to B");
      for (const e of [this.#beside, this.#menu.button, this.#menu.list]) e.setAttribute("aria-label", of);
      const focused = this.#focused?.dataset.key;
      for (const b of this.#beside.querySelectorAll(".tool")) b.remove();
      this.#menu.button.before(...this.#tools.map((t) => this.#made(t)));
      this.#measureTools();
      if (focused) this.tool(focused)?.focus({ preventScroll: true });
    }
    for (const { key, on } of this.#tools) {
      const b = on && this.tool(key);
      if (b && b.ariaPressed !== String(on.is)) b.ariaPressed = String(on.is);
    }
  }

  /** The button of tool `key`, where it stands. */
  tool(key: string): HTMLButtonElement | null {
    return this.#beside.querySelector(`[data-key=${key}]`);
  }

  /** What beside the flags has the focus. */
  get #focused(): HTMLElement | null {
    const on = (this.el.getRootNode() as ShadowRoot).activeElement as HTMLElement | null;
    return on && this.#beside.contains(on) ? on : null;
  }

  #made(t: FlagTool): HTMLButtonElement {
    const b = el("button", "tool");
    b.type = "button";
    b.dataset.key = t.key;
    b.setAttribute("part", "button cursor-tool");
    b.title = t.keys ? `${t.title} (${t.keys})` : t.title;
    b.setAttribute("aria-label", t.title);
    if (t.keys) b.setAttribute("aria-keyshortcuts", t.keys);
    b.append(icon(t.icon), ...(t.words === null ? [] : [el("span", null, t.words)]));
    b.addEventListener("click", () => this.#tools.find((now) => now.key === t.key)?.press());
    return b;
  }

  /** The room the tools take in each form, the length apart left out. */
  #measureTools(): void {
    const { hidden, className } = this.#beside;
    this.#beside.hidden = false;
    this.#lasts.style.display = "none";
    this.#widths = FORMS.map((form) => {
      this.#beside.className = `beside ${form}`;
      return this.#beside.offsetWidth;
    });
    this.#lasts.style.display = "";
    this.#beside.className = className;
    this.#beside.hidden = hidden;
  }

  #standBeside(to: { readonly left: number; readonly form: number } | null): void {
    const form = to?.form ?? -1;
    if (form !== this.#form) {
      this.#form = form;
      const focused = this.#focused;
      if (form < 2) this.#menu.close(false);
      this.#beside.hidden = to === null;
      if (to) this.#beside.className = `beside ${FORMS[form]}`;
      if (focused?.offsetWidth === 0) this.#host.back();
    }
    if (to) this.#beside.style.transform = `translateX(${to.left}px)`;
  }

  #say(which: Which, tick: number | null, info: RecordingInfo): void {
    const f = this.#flags[which];
    if (f.tick === tick) return;
    f.tick = tick;
    f.el.hidden = tick === null;
    if (tick === null) return;
    const typed = this.#typing === which && f.field.value !== f.shown;
    f.shown = timeIn(info, tick);
    if (typed) return;
    f.field.value = f.shown;
    if (this.#typing === which) f.field.select();
  }

  #sayApart(a: number | null, b: number | null, info: RecordingInfo): void {
    if (a === null || b === null || (this.#apart.from === a && this.#apart.to === b)) return;
    const plot = this.#host.of().plot!;
    const says = `Δ ${formatInterval(Math.abs(b - a), info.timebase, readingStep(info))}`;
    this.#lasts.textContent = says;
    const px = parseFloat(this.el.style.fontSize) || FONT_PX;
    this.#apart = { from: a, to: b, width: Math.ceil(plot.measure(says, `600 ${px}px ${plot.palette!.fontFigures}`)) + APART };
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
      host.of().grab(which, e);
    });
    el.addEventListener("pointermove", (e) => held && host.of().drag(e));
    const end = (e: PointerEvent) => {
      if (!held) return;
      held = false;
      if (host.of().drop(e) || e.type === "pointercancel" || f.tick === null) return;
      if (el.classList.contains("left") || el.classList.contains("right")) host.of().put(which, f.tick);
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
    const to = f.field.value === f.shown ? f.tick : tickTyped(f.field.value, f.shown, info);
    const why = to === null ? of(NO_TIME) : this.#host.of().put(which, to);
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
