// How long the pairs of a list last, drawn over it: a bar for each stretch of times, as high as it
// has pairs, the times along them, and the limit, a line the reader drags, types or moves by keys.
// What it draws comes from the list (pair-list.ts); only where things stand is worked out here.

import { SIDES, type PairsPast, type Side } from "../pairs.ts";
import { formatCount } from "../readouts.ts";
import { needs, places, type Spread } from "../spread.ts";
import { el } from "./dom.ts";
import { eitherSide, tr, trParts } from "../tr.ts";

/** A bar's width with the gap after it, and the room between the marks along them, CSS pixels. */
const BAR = 5;
const MARKS = 76;
/** The room under the bars, for the marks, and over the highest. */
const UNDER = 17;
const OVER = 3;
/** How far from a bar a press still takes it, and with a finger. */
const REACH = 4;
const TOUCH_REACH = 12;
/** How far from its right end a limit dragged there goes, and one that isn't set stands. */
const END = 8;
/** The most characters of a limit that its field shows at once. */
const LONG = 14;
/** One pair has at least one in this many parts of the height, however many the highest bar has. */
const PARTS = 10;
const SVG = "http://www.w3.org/2000/svg";

/** The pairs of a list, counted. */
export interface Bars {
  readonly scale: Spread;
  /** Each bar's first time, then the end of the last, in ticks, and how many pairs are shorter than
   * each; null where they can't be told apart. */
  readonly bounds: readonly number[];
  readonly under: ArrayLike<number> | null;
  /** Ticks of the pairs' unit in a second. */
  readonly rate: number;
}

export interface LimitShown {
  /** In ticks, for its place. */
  readonly at: number;
  readonly says: string;
  /** How many are on either side of it, null until that is counted. */
  readonly past: Pick<PairsPast, Side> | null;
  readonly title: string;
  /** The side of it that is wrong, and the one whose pairs alone the list has. */
  readonly wrong: Side;
  readonly alone: Side | null;
}

export interface SpreadHost {
  /** The first pair of bar `i` was asked for. */
  press(i: number): void;
  /** What bar `i` has, in words. */
  says(i: number): string;
  /** The limit is at `at` of the scale now, 0 to 1, or off its end; `held` while the reader has it
   * in hand. */
  drag(at: number | null, held: boolean): void;
  /** Takes the limit typed, or none: why it can't, where it can't. */
  type(text: string): string | null;
  /** Moves the limit by the least a drag does. */
  step(by: 1 | -1): void;
  /** The pairs on `side` of the limit are wrong, and the list is to have them alone, or all again. */
  narrow(side: Side): void;
  /** It is as wide as another number of bars takes. */
  sized(): void;
}

export const SPREAD_CSS = `
/* As wide with a card beside its list as without: what is pressed on it stays there. */
.spread { position: relative; flex: none; box-sizing: border-box; width: min(560px, var(--panel) - 28px); max-width: calc(100% - 28px); height: 66px; margin: 2px 14px; font-size: 12.5px; }
.spread svg.bars { position: absolute; inset: 0; width: 100%; height: 100%; overflow: visible; }
.spread .bars .some { fill: var(--ink-2, GrayText); }
.spread .bars .wrong { fill: var(--fault-fill, var(--attention-fill, CanvasText)); }
.spread .bars .lit { fill: var(--ink, CanvasText); }
.spread .bars .base { stroke: var(--rule, GrayText); fill: none; }
.spread .bars text { font: 500 10.5px var(--font-figures, monospace); fill: var(--ink-2, GrayText); text-anchor: middle; }
.spread .many { position: absolute; left: 0; top: 14px; color: var(--ink-2, GrayText); }
.spread .limit { position: absolute; top: 0; bottom: ${UNDER - 3}px; left: 0; width: 0; border-left: 1.5px dashed var(--rule, GrayText); cursor: ew-resize; touch-action: none; }
.spread .limit::after { content: ""; position: absolute; inset: 0 -7px; }
.spread .limit.set { border-left: 2px solid var(--fault-fill, var(--attention-fill, CanvasText)); }
.spread .limit input { position: absolute; z-index: 1; top: -1px; box-sizing: border-box; width: max(84px, calc(var(--chars, 0) * 1ch + 16px)); height: 22px; min-height: 0; padding: 0 6px; text-align: center; cursor: ew-resize;
  font: 500 12px var(--font-figures, inherit); color: inherit; border: 1px solid var(--rule, GrayText); border-radius: 0 4px 4px 0; background: var(--surface, Canvas); }
.spread .limit input::placeholder { color: var(--ink-2, GrayText); opacity: 1; }
.spread .limit.set input { border-color: var(--fault-fill, var(--attention-fill, CanvasText)); }
.spread .limit.west input { border-radius: 4px 0 0 4px; }
.spread .limit input:focus { cursor: text; }
.spread .limit input:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -1px; }
.spread .limit input[aria-invalid] { text-decoration: underline wavy; }
.spread .limit .chip { position: absolute; top: -1px; z-index: 1; height: 22px; min-width: 0; white-space: nowrap; cursor: pointer; }
.spread .limit .chip[hidden], .spread .limit.few .chip span { display: none; }
.spread .limit .chip.wrong[aria-pressed=false] { color: var(--fault-ink, var(--attention-ink, CanvasText)); }
.spread .limit .chip:disabled { opacity: 1; border-color: transparent; background: var(--page, Canvas); color: var(--ink-2, GrayText); cursor: inherit; }
.spread .why { position: absolute; z-index: 2; top: 24px; right: 0; padding: 2px 8px; border-radius: 4px; background: var(--ink, CanvasText); color: var(--page, Canvas); }
.spread .why:empty { display: none; }
.narrow .spread { width: auto; max-width: none; height: 72px; }
.narrow .spread .limit input { width: max(92px, calc(var(--chars, 0) * 1ch + 16px)); height: 32px; font-size: 16px; }
.narrow .spread .limit .chip { height: 32px; }
.narrow .spread .why { top: 34px; }
`;

function shape<K extends "path" | "g" | "svg">(name: K, cls: string): SVGElementTagNameMap[K] {
  const e = document.createElementNS(SVG, name);
  e.setAttribute("class", cls);
  return e;
}

export class SpreadView {
  readonly el = el("div", "spread");
  readonly #host: SpreadHost;
  readonly #svg = shape("svg", "bars");
  readonly #some = shape("path", "some");
  readonly #wrong = shape("path", "wrong");
  readonly #lit = shape("path", "lit");
  readonly #base = shape("path", "base");
  readonly #marks = shape("g", "marks");
  readonly #many = el("div", "many", tr("Too many different times to draw"));
  readonly #line = el("div", "limit");
  readonly #field = el("input", null);
  /** How many are under the limit and over it, each a press that lists them alone. */
  readonly #sides: Readonly<Record<Side, HTMLButtonElement>>;
  readonly #why = el("div", "why");
  #width = 0;
  #height = 0;
  /** How wide the limit's field is, and what is under it and over it. */
  #fieldWidth = 0;
  #sidesWidth: readonly [number, number] = [0, 0];
  #bars: Bars | null = null;
  #limit: LimitShown | null = null;
  /** The ticks of the pair selected. */
  #selected: number | null = null;
  #marked = "";

  constructor(host: SpreadHost) {
    this.#host = host;
    this.el.setAttribute("part", "spread");
    this.#svg.setAttribute("aria-hidden", "true");
    this.#svg.append(this.#base, this.#some, this.#wrong, this.#lit, this.#marks);
    Object.assign(this.#field, { type: "text", placeholder: tr("a limit"), autocomplete: "off", spellcheck: false });
    this.#field.dataset.key = "limit";
    this.#field.setAttribute("aria-label", tr("Limit"));
    this.#field.setAttribute("part", "limit");
    this.#why.setAttribute("role", "alert");
    this.#many.hidden = true;
    this.#sides = { under: this.#chip("under"), over: this.#chip("over") };
    this.#line.append(this.#sides.under, this.#field, this.#sides.over);
    this.el.append(this.#svg, this.#many, this.#line, this.#why);
    this.#listenBars();
    this.#listenLimit();
    new ResizeObserver(() => {
      const [width, height] = [this.el.clientWidth, this.el.clientHeight];
      if (width === 0 || (width === this.#width && height === this.#height)) return;
      [this.#width, this.#height] = [width, height];
      this.#measure();
      host.sized();
      this.#draw();
      this.#place();
    }).observe(this.el);
  }

  /** How many bars there is room for. */
  get room(): number {
    return Math.max(8, Math.floor(this.#width / BAR));
  }

  /** Draws `bars`, none of null, with the bar of a pair of `selected` ticks lit. */
  show(bars: Bars | null, limit: LimitShown | null, selected: number | null): void {
    [this.#bars, this.#limit, this.#selected] = [bars, limit, selected];
    this.#draw();
    this.#say();
    this.#place();
  }

  /** The limit went to `limit`; the bars follow once they are counted. */
  move(limit: LimitShown | null): void {
    this.#limit = limit;
    this.#say();
    this.#place();
  }

  /** The field takes the focus. */
  focus(): void {
    this.#field.focus({ preventScroll: true });
  }

  /** How high a bar of `n` pairs is, of the highest's `most`: as they are to one another while one
   * can be seen, and beside more the closer, so that one still can. */
  #tall(n: number, most: number): number {
    return (n / most) ** Math.min(1, Math.log(PARTS) / Math.log(most)) * (this.#height - UNDER - OVER);
  }

  /** Bar `i`'s sides. */
  #across(i: number): readonly [number, number] {
    const { scale, bounds } = this.#bars!;
    const [x0, x1] = [scale.at(bounds[i]) * this.#width, scale.at(bounds[i + 1]) * this.#width];
    return [x0, Math.max(x0 + 1, x1 - 1)];
  }

  #count(i: number): number {
    const under = this.#bars?.under;
    return under ? under[i + 1] - under[i] : 0;
  }

  /** The bar that pairs of `ticks` are in. */
  #barOf(ticks: number): number {
    const { bounds } = this.#bars!;
    let i = 0;
    while (i < bounds.length - 2 && bounds[i + 1] <= ticks) i++;
    return i;
  }

  #draw(): void {
    const b = this.#bars;
    this.#many.hidden = b === null || b.under !== null;
    const paths = { some: "", wrong: "", lit: "" };
    const base = this.#height - UNDER;
    if (b?.under && this.#width > 0) {
      const n = b.bounds.length - 1;
      const counts = Array.from({ length: n }, (_, i) => this.#count(i));
      const most = Math.max(...counts);
      const lit = this.#selected === null ? -1 : this.#barOf(this.#selected);
      const limit = this.#limit;
      const over = limit?.wrong === "over";
      // How many come before those on the wrong side, or are they: all go by their lengths.
      const first = !limit?.past ? (over ? Infinity : 0) : over ? b.under[n] - limit.past.over : limit.past.under;
      counts.forEach((count, i) => {
        if (count === 0) return;
        const [x0, x1] = this.#across(i);
        const top = base - this.#tall(count, most);
        const bar = (from: number, to: number) => `M${from.toFixed(1)} ${base}V${top.toFixed(1)}H${to.toFixed(1)}V${base}Z`;
        const before = first - b.under![i];
        const at = before <= 0 ? x0 : before >= count ? x1 : Math.max(x0, Math.min(x1, b.scale.at(limit!.at) * this.#width));
        const [right, wrong] = over ? [[x0, at], [at, x1]] : [[at, x1], [x0, at]];
        if (right[0] < right[1]) paths[i === lit ? "lit" : "some"] += bar(right[0], right[1]);
        if (wrong[0] === wrong[1]) return;
        paths.wrong += bar(wrong[0], wrong[1]);
        // On the wrong side too the bar lit is told from the others: by a foot in ink.
        if (i === lit) paths.lit += `M${x0.toFixed(1)} ${base}h${Math.max(3, x1 - x0).toFixed(1)}v3h${-Math.max(3, x1 - x0).toFixed(1)}z`;
      });
    }
    for (const [path, d] of [[this.#some, paths.some], [this.#wrong, paths.wrong], [this.#lit, paths.lit]] as const) if (path.getAttribute("d") !== d) path.setAttribute("d", d);
    this.#axis();
  }

  /** The line the bars stand on, and the times along it. */
  #axis(): void {
    const [b, base, width] = [this.#bars, this.#height - UNDER, this.#width];
    const says = JSON.stringify([b?.scale, b?.rate, base, width]);
    if (says === this.#marked || width === 0) return;
    this.#marked = says;
    const marks = b?.scale.marks(b.rate, Math.floor(width / MARKS)) ?? [];
    this.#base.setAttribute("d", `M0 ${base + 0.5}H${width}${marks.map((m) => `M${(m.at * width).toFixed(1)} ${base}v4`).join("")}`);
    let end = -Infinity;
    this.#marks.replaceChildren(...marks.flatMap(({ at, says }) => {
      const half = says.length * 3.3;
      const x = Math.max(half, Math.min(width - half, at * width));
      if (x - half < end + 6) return [];
      end = x + half;
      const text = document.createElementNS(SVG, "text");
      text.setAttribute("x", x.toFixed(1));
      text.setAttribute("y", String(base + 14));
      text.textContent = says;
      return [text];
    }));
  }

  /** Where the limit's line stands, from the left. */
  get #x(): number {
    const [b, limit] = [this.#bars, this.#limit];
    return b && limit ? b.scale.at(limit.at) * this.#width : this.#width - END;
  }

  #place(): void {
    if (this.#width === 0) return;
    const x = this.#x;
    this.#line.style.transform = `translateX(${x.toFixed(1)}px)`;
    const at = places(this.#width, x, this.#fieldWidth, this.#sidesWidth);
    this.#line.classList.toggle("west", at.field < x);
    this.#field.style.left = `${(at.field - x).toFixed(1)}px`;
    SIDES.forEach((side, i) => (this.#sides[side].style.left = `${(at.past[i] - x).toFixed(1)}px`));
  }

  #measure(): void {
    const wide = () => [this.#sides.under.offsetWidth, this.#sides.over.offsetWidth] as const;
    this.#line.classList.remove("few");
    [this.#fieldWidth, this.#sidesWidth] = [this.#field.offsetWidth, wide()];
    // The counts stand alone where their words have no room.
    if (needs(this.#fieldWidth, this.#sidesWidth) <= this.#width) return;
    this.#line.classList.add("few");
    this.#sidesWidth = wide();
  }

  /** What stands beside the limit's line. */
  #say(): void {
    const l = this.#limit;
    this.#line.classList.toggle("set", l !== null);
    if (!this.#typed) this.#field.value = l?.says ?? "";
    this.#field.title = l ? l.title : tr("Drag it over the bars, or type a time");
    const says = JSON.stringify([l?.says, l?.past]);
    const other = this.#line.dataset.says !== says;
    this.#line.dataset.says = says;
    for (const side of SIDES) {
      const [b, n] = [this.#sides[side], l?.past?.[side]];
      const alone = l?.alone === side;
      b.hidden = n === undefined;
      if (!l || n === undefined) continue;
      if (other) {
        const said = { n: formatCount(n), limit: l.says };
        const under = side === "under";
        b.replaceChildren(el("b", null, said.n), el("span", null, eitherSide(under ? trParts("{n} under") : trParts("{n} over"), "n")[1].trim()));
        b.setAttribute("aria-label", under ? tr("{n} under {limit}", said) : tr("{n} over {limit}", said));
        b.title = under ? tr("List only the pairs under {limit}", said) : tr("List only the pairs over {limit}", said);
      }
      b.disabled = n === 0 && !alone;
      b.setAttribute("aria-pressed", String(alone));
      b.classList.toggle("wrong", l.wrong === side);
    }
    if (!other) return;
    this.#line.style.setProperty("--chars", String(Math.min(LONG, l?.says.length ?? 0)));
    this.#measure();
  }

  #chip(side: Side): HTMLButtonElement {
    const b = el("button", "chip");
    b.type = "button";
    b.hidden = true;
    b.dataset.key = side;
    b.addEventListener("click", () => this.#host.narrow(side));
    // The line it stands beside is dragged by all else that is on it.
    for (const kind of ["pointerdown", "mousedown"] as const) b.addEventListener(kind, (e) => e.stopPropagation());
    return b;
  }

  /** The bar under a pointer, or the nearest it reaches; null for none. */
  #under(e: PointerEvent | MouseEvent): number | null {
    const b = this.#bars;
    if (!b?.under) return null;
    const x = e.clientX - this.el.getBoundingClientRect().left;
    let [near, far] = [-1, "pointerType" in e && e.pointerType === "touch" ? TOUCH_REACH : REACH];
    for (let i = 0; i < b.bounds.length - 1; i++) {
      if (this.#count(i) === 0) continue;
      const [x0, x1] = this.#across(i);
      const off = Math.max(0, x0 - x, x - x1);
      if (off < far) [near, far] = [i, off];
    }
    return near < 0 ? null : near;
  }

  #listenBars(): void {
    const s = this.#svg;
    s.addEventListener("pointermove", (e) => {
      const i = this.#under(e);
      s.style.cursor = i === null ? "" : "pointer";
      this.el.title = i === null ? "" : this.#host.says(i);
    });
    s.addEventListener("click", (e) => {
      const i = this.#under(e);
      if (i !== null) this.#host.press(i);
    });
  }

  /** The field holds what the reader typed, not taken yet. */
  #typed = false;

  #listenLimit(): void {
    const [line, field, host] = [this.#line, this.#field, this.#host];
    const typing = () => (field.getRootNode() as ShadowRoot).activeElement === field;
    let held: { readonly id: number; readonly off: number; readonly from: number; moved: boolean } | null = null;
    // A press takes hold of the line, and only one that moved nothing goes to its field.
    line.addEventListener("mousedown", (e) => !(typing() && e.target === field) && e.preventDefault());
    line.addEventListener("pointerdown", (e) => {
      if (e.button !== 0 || held || (typing() && e.target === field)) return;
      line.setPointerCapture(e.pointerId);
      const from = this.#x;
      held = { id: e.pointerId, off: from - (e.clientX - this.el.getBoundingClientRect().left), from, moved: false };
    });
    const at = (e: PointerEvent): number | null => {
      const x = e.clientX - this.el.getBoundingClientRect().left + held!.off;
      return x > this.#width - END / 2 ? null : Math.max(0, x / this.#width);
    };
    line.addEventListener("pointermove", (e) => {
      if (held?.id !== e.pointerId) return;
      const x = e.clientX - this.el.getBoundingClientRect().left + held.off;
      if (!held.moved && Math.abs(x - held.from) < 3) return;
      held.moved = true;
      this.#typed = false;
      host.drag(at(e), true);
    });
    const end = (e: PointerEvent) => {
      if (held?.id !== e.pointerId) return;
      const { moved } = held;
      if (moved) host.drag(at(e), false);
      held = null;
      if (moved || e.type === "pointercancel") return;
      field.focus({ preventScroll: true });
      field.select();
    };
    line.addEventListener("pointerup", end);
    line.addEventListener("pointercancel", end);

    field.addEventListener("input", () => {
      this.#typed = true;
      this.#refuse(null);
    });
    field.addEventListener("keydown", (e) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const by = e.key === "ArrowUp" ? 1 : e.key === "ArrowDown" ? -1 : null;
      if (by !== null) {
        if (this.#typed && !this.#take()) return;
        host.step(by);
        field.select();
      } else if (e.key === "Enter") {
        if (this.#take()) field.select();
      } else if (e.key === "Escape" && this.#typed) this.#undo();
      else return;
      e.preventDefault();
      e.stopPropagation();
    });
    // A phone's keyboard put away takes the time as Enter does.
    field.addEventListener("blur", (e) => {
      if (typing()) return;
      if (this.#typed && (e.relatedTarget !== null || !this.#take())) this.#undo();
      this.#refuse(null);
    });
  }

  #undo(): void {
    this.#typed = false;
    this.#field.value = this.#limit?.says ?? "";
    this.#refuse(null);
  }

  #take(): boolean {
    if (!this.#typed) return true;
    const why = this.#host.type(this.#field.value.trim());
    this.#refuse(why);
    if (why !== null) return false;
    this.#typed = false;
    this.#field.value = this.#limit?.says ?? "";
    return true;
  }

  #refuse(why: string | null): void {
    if (why === null) this.#field.removeAttribute("aria-invalid");
    else this.#field.setAttribute("aria-invalid", "true");
    this.#why.textContent = why ?? "";
  }
}

