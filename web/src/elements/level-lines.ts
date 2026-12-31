// The two levels that a digital channel is made at, on the trace of the analog one it is from: a line
// each, a wash between them, and at the scale a flag each with what it reads.

import { PADDING } from "../render/row-trace.ts";
import type { ValueRange } from "../render/scale.ts";
import type { Thresholds } from "../source.ts";
import { dragged, levelSays, onStep, stepped, type End, type LevelScale } from "../two-levels.ts";
import { browserKey } from "../keys.ts";
import { el, held } from "./dom.ts";
import { byFinger } from "./finger.ts";
import { tr } from "../tr.ts";

/** How high a flag is, CSS pixels. */
const FLAG = 21;
/** How far apart two flags stay, and for a finger, which has all of that to press. */
const [APART, APART_BY_FINGER] = [22, 44];
/** How far from a line the pointer is still on it. */
const REACH = 6.5;
const KEYS: Readonly<Record<string, number>> = { ArrowUp: 1, ArrowDown: -1, PageUp: 10, PageDown: -10 };

export const LEVEL_LINES_CSS = `
.levels-over { position: absolute; left: 0; width: 100%; }
.plot .levels-over { pointer-events: none; }
.levels-over .between { position: absolute; background: var(--ink, CanvasText); opacity: .1; }
.level-line { position: absolute; z-index: 1; height: ${2 * REACH}px; margin-top: ${-REACH}px; pointer-events: auto; cursor: ns-resize; touch-action: none; outline: none; }
.level-line::before { content: ""; position: absolute; left: 0; right: 0; top: ${REACH - 0.75}px; height: 1.5px; background: var(--ink, CanvasText); box-shadow: 0 0 0 1px var(--page, Canvas); }
.level-line:is(:hover, :focus-visible, .held)::before { top: ${REACH - 1.25}px; height: 2.5px; }
.level-line.past::before { display: none; }
.levels-over.still .level-line { cursor: default; }
.level-flag { position: absolute; right: 100%; top: calc(${REACH - FLAG / 2}px + var(--off, 0px)); display: flex; align-items: center; box-sizing: border-box; height: ${FLAG}px; margin-right: 7px; padding: 0 7px;
  border-radius: 4px; background: var(--ink, CanvasText); color: var(--page, Canvas); font-size: 12px; font-weight: 500; line-height: 1; white-space: nowrap; }
.level-flag .word { min-width: 2.6em; opacity: .8; }
.level-flag .figures { text-align: right; }
.level-flag .to { position: absolute; left: 100%; top: 50%; width: 5px; height: 9px; margin-top: -4.5px; background: inherit; clip-path: polygon(0 0, 100% 50%, 0 100%); }
.level-line:focus-visible .level-flag { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 2px; }
/* Over a phone's row the names have no column, and the flags lie on the trace, in its ink. */
.narrow .level-flag { right: 4px; margin-right: 0; box-shadow: 0 0 0 2px var(--page, Canvas); }
.narrow .level-flag .to { display: none; }
@media (pointer: coarse) {
  /* A finger beside the flags moves along the capture. */
  .plot .level-line { pointer-events: none; }
  .level-flag { pointer-events: auto; touch-action: none; }
  .level-flag::after { content: ""; position: absolute; inset: ${(FLAG - APART_BY_FINGER) / 2}px -8px; }
}
`;

/** The levels as they stand, on the row they are of. */
export interface LevelsAt {
  readonly at: Thresholds;
  readonly scale: LevelScale;
  /** The room for what each reads, in characters. */
  readonly widest: number;
  /** The row's height, and where its trace is drawn, CSS pixels. */
  readonly height: number;
  readonly left: number;
  readonly right: number;
}

export interface LevelLinesHost {
  /** Whether they hold still. */
  still(): boolean;
  /** One was taken hold of. */
  pressed(): void;
  moved(at: Thresholds): void;
}

/** A level's line, which has the flag, and what the flag says. */
interface Line {
  readonly line: HTMLElement;
  readonly word: HTMLElement;
  readonly says: HTMLElement;
}

/** Where `value` is in a row `height` high that shows `lo` to `hi`. */
export const placeIn = (value: number, { lo, hi }: ValueRange, height: number): number => PADDING + ((hi - value) / (hi - lo)) * (height - 2 * PADDING);

/** That in the row of `s`, or the end of its scale that `value` lies past. */
const placeOf = (value: number, { scale, height }: LevelsAt) => placeIn(Math.max(scale.lo, Math.min(scale.hi, value)), scale, height);

/** Where the middles of the flags are, for lines at `high` and `low`: apart, and in the row. */
function flagsAt(high: number, low: number, height: number): readonly [number, number] {
  const apart = Math.min(byFinger() ? APART_BY_FINGER : APART, height - FLAG);
  if (low - high >= apart) return [high, low];
  const top = Math.max(FLAG / 2, Math.min(height - FLAG / 2 - apart, (high + low - apart) / 2));
  return [top, top + apart];
}

export class LevelLines {
  readonly el = el("div", "levels-over");
  readonly #host: LevelLinesHost;
  readonly #between = el("div", "between");
  readonly #ends: Readonly<Record<End, Line>>;
  #shown: LevelsAt | null = null;
  /** The high flag says that both levels are at it. */
  #one = false;
  /** The one held, the levels as it was taken, and how far from its line. */
  #drag: { readonly id: number; readonly held: End; readonly was: Thresholds; readonly from: number; readonly off: number } | null = null;

  constructor(host: LevelLinesHost) {
    this.#host = host;
    this.#ends = { high: this.#end("high"), low: this.#end("low") };
    this.el.append(this.#between, this.#ends.high.line, this.#ends.low.line);
  }

  /** Whether one is being dragged. */
  get held(): boolean {
    return this.#drag !== null;
  }

  /** Whether `y`, in the row, is on a line. */
  on(y: number): boolean {
    const s = this.#shown;
    return s !== null && (["high", "low"] as const).some((end) => Math.abs(placeOf(s.at[end], s) - y) <= REACH);
  }

  focus(end: End): void {
    this.#ends[end].line.focus({ preventScroll: true });
  }

  /** Has them stand as `s` says; with null there are none yet. */
  show(s: LevelsAt | null): void {
    this.#shown = s;
    this.el.hidden = s === null;
    if (!s) return;
    this.el.classList.toggle("still", this.#host.still());
    const { at, scale, widest, height, left, right } = s;
    const y = { high: placeOf(at.high, s), low: placeOf(at.low, s) };
    const one = at.high === at.low;
    const flags = one ? [y.high, y.low] : flagsAt(y.high, y.low, height);
    const wide = `${right - left}px`;
    Object.assign(this.el.style, { height: `${height}px` });
    Object.assign(this.#between.style, { left: `${left}px`, width: wide, top: `${y.high}px`, height: `${y.low - y.high}px` });
    for (const [k, end] of (["high", "low"] as const).entries()) {
      const { line, says } = this.#ends[end];
      const value = at[end];
      const said = levelSays(value, scale);
      Object.assign(line.style, { left: `${left}px`, width: wide, top: `${y[end]}px` });
      line.style.setProperty("--off", `${flags[k] - y[end]}px`);
      line.classList.toggle("past", value < scale.lo || value > scale.hi);
      if (says.textContent !== said) says.textContent = said;
      says.style.minWidth = `${widest}ch`;
      const { min, max } = end === "high" ? { min: one ? scale.lo : at.low, max: scale.hi } : { min: scale.lo, max: at.high };
      for (const [name, v] of [["valuemin", Math.min(min, value)], ["valuemax", Math.max(max, value)], ["valuenow", value], ["valuetext", said]] as const) line.setAttribute(`aria-${name}`, String(v));
    }
    // The one under the other keeps the pointer it was dragged by.
    this.#ends.low.line.style.visibility = one ? "hidden" : "";
    if (this.#one === one) return;
    this.#one = one;
    const name = one ? tr("both") : tr("high");
    this.#ends.high.word.firstElementChild!.textContent = name;
    this.#ends.high.line.setAttribute("aria-label", name);
  }

  #end(end: End): Line {
    const line = el("div", `level-line ${end}`);
    const name = end === "high" ? tr("high") : tr("low");
    const said = { role: "slider", tabindex: "0", "aria-orientation": "vertical", "aria-label": name, part: `level level-${end}` };
    for (const [name, value] of Object.entries(said)) line.setAttribute(name, value);
    const [flag, word, says] = [el("span", "level-flag"), held(name, [tr("high"), tr("low"), tr("both")], "word"), el("span", "figures")];
    flag.append(word, says, el("i", "to"));
    line.append(flag);
    line.addEventListener("pointerdown", (e) => this.#grab(end, line, e));
    line.addEventListener("pointermove", (e) => this.#pull(e));
    for (const type of ["pointerup", "pointercancel"] as const) line.addEventListener(type, (e) => this.#drop(e));
    line.addEventListener("dblclick", (e) => e.stopPropagation());
    line.addEventListener("keydown", (e) => this.#key(end, e));
    return { line, word, says };
  }

  #grab(end: End, line: HTMLElement, e: PointerEvent): void {
    if (e.button !== 0) return;
    e.stopPropagation();
    const s = this.#shown;
    if (!s || this.#drag || this.#host.still()) return;
    line.setPointerCapture(e.pointerId);
    this.#drag = { id: e.pointerId, held: end, was: s.at, from: e.clientY, off: e.clientY - placeOf(s.at[end], s) };
    this.#holds(end);
    this.#host.pressed();
  }

  #pull(e: PointerEvent): void {
    const [d, s] = [this.#drag, this.#shown];
    if (!d) return;
    e.stopPropagation();
    if (d.id !== e.pointerId || !s || this.#host.still()) return;
    const { lo, hi } = s.scale;
    const value = hi - ((e.clientY - d.off - PADDING) / (s.height - 2 * PADDING)) * (hi - lo);
    // From where it was taken: two that started apart stop at each other, however far the drag goes.
    this.#move(d.was, d.held, e.clientY === d.from ? d.was[d.held] : onStep(value, s.scale));
  }

  #drop(e: PointerEvent): void {
    if (this.#drag?.id !== e.pointerId) return;
    e.stopPropagation();
    this.#drag = null;
    for (const { line } of Object.values(this.#ends)) line.classList.remove("held");
  }

  #key(end: End, e: KeyboardEvent): void {
    const [by, s] = [KEYS[e.key], this.#shown];
    if (browserKey(e) || !s || (by === undefined && e.key !== "Enter")) return;
    e.preventDefault();
    e.stopPropagation();
    if (by !== undefined && !this.#host.still()) this.#move(s.at, end, stepped(s.at[end], by, s.scale));
  }

  /** The one `held` goes from where `was` has it to `to`, and has the focus. */
  #move(was: Thresholds, held: End, to: number): void {
    const { held: goes, at } = dragged(was, held, to);
    this.#host.moved(at);
    this.#holds(at.low === at.high ? "high" : goes);
  }

  #holds(end: End): void {
    const { line } = this.#ends[end];
    if (this.#drag) for (const e of Object.values(this.#ends)) e.line.classList.toggle("held", e.line === line);
    if (!line.matches(":focus")) line.focus({ preventScroll: true });
  }
}
