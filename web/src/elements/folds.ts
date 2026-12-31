// The line under a persistence view's axis: at its left which view it is, or for a reader who can set
// one up what sets it up (lays-line.ts), and at its right what its shades stand for.

import { fitParts } from "../render/fit.ts";
import { AXIS_HEIGHT } from "../render/marks.ts";
import { el } from "./dom.ts";
import { byFinger, FINGER_PX } from "./finger.ts";
import { tr } from "../tr.ts";

export interface FoldsHost {
  /** What there is to show, by its id and in words. */
  tables(): readonly { readonly id: string; readonly label: string }[];
  /** The one shown, by its id; null while the timeline is. */
  shown(): string | null;
  show(id: string): void;
  /** What sets the one shown up, in place of its words; null where the reader can't. */
  controls(): HTMLElement | null;
  /** Of `controls`, the list of several views, `apart` from the rest or back in it; null for one view. */
  which(apart: boolean): HTMLElement | null;
}

/** The line's height, and what it has more with the key under what it is of. */
const LINE = 42;
const MORE = 26;
/** And with the list of views there too. */
const second = () => (byFinger() ? FINGER_PX + 2 : 32);
/** Its height in a plot no higher than that of two channels, which holds no more: with one row the
 * plot then stays as high as the timeline was, and the foot where it was pressed. */
const LOW = { line: 28, plot: 140 } as const;
const WORDS = 20;
/** Between the two, and at its ends. */
const GAP = 14;
const [FROM, TO] = [8, 13];
/** How wide the key's shades are, and where the names stand over their rows. */
const SHADES = { wide: 110, narrow: 26 } as const;

export const FOLDS_CSS = `
.folds { position: absolute; top: ${AXIS_HEIGHT}px; display: flex; flex-wrap: wrap; align-items: center; gap: 0 ${GAP}px; box-sizing: border-box; padding: 0 ${TO}px 0 ${FROM}px; font-size: 13px; pointer-events: none; }
.folds > * { flex: 0 1 auto; min-width: 0; height: ${LINE}px; display: flex; align-items: center; }
.folds > .key { margin-left: auto; gap: ${GAP}px; overflow: hidden; white-space: nowrap; }
.folds.low > * { height: ${LOW.line}px; }
.folds.tall > .key { height: ${MORE}px; align-items: start; }
/* On a phone the list of views stands at the left of the second line, however many parts the first has. */
.folds.two > .lays { flex: 0 0 100%; }
.folds.two > .lays-which { flex: 0 1 auto; margin: 1px 0; pointer-events: auto; }
.folds.two > .key { height: var(--second); }
.folds .which { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; pointer-events: auto; }
/* As high as its text, for the rule at the anchor to go on over and under it. */
.folds > b.which { display: block; height: ${WORDS}px; margin: ${(LINE - WORDS) / 2}px 0; line-height: ${WORDS}px; background: var(--ground); }
/* A name longer than the line stands on two. */
.folds.long > b.which { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; height: ${2 * WORDS}px; margin: ${(LINE - 2 * WORDS) / 2}px 0; white-space: normal; }
.folds.low > b.which { margin: ${(LOW.line - WORDS) / 2}px 0; }
.folds > select.which { height: 28px; min-height: 0; margin: ${(LINE - 28) / 2}px 0; padding: 0 2px 0 6px; }
.folds.low > select.which { margin: 0; }
@media (pointer: coarse) { .folds > select.which { margin: ${(LINE - FINGER_PX) / 2}px 0; } }
/* Off the axis over it. */
.folds.low :is(select, .tool) { height: 24px; margin-block: ${(LOW.line - 24) / 2}px; }
.folds .key > * { flex: none; display: flex; align-items: center; pointer-events: auto; }
.folds .key > [hidden] { display: none; }
.folds .key .counted, .folds .key .one { font-family: var(--font-figures, inherit); font-variant-numeric: tabular-nums; }
.folds .key .one { font-size: 13px; }
.folds .key canvas { margin: 0 7px; }
.folds .key .counted.words { font-family: inherit; color: var(--ink-2, GrayText); }
`;

export class Folds {
  readonly el = el("div", "folds");
  readonly key = el("div", "key");
  readonly #host: FoldsHost;
  #left: HTMLElement | null = null;
  #which: HTMLElement | null = null;
  #said = "";
  #narrow = false;
  #room = 0;
  #tall = false;
  #low = false;

  constructor(host: FoldsHost) {
    this.#host = host;
    this.key.setAttribute("part", "key");
    this.el.append(this.key);
  }

  /** How wide the key shades from the first count to the last, CSS px. */
  get shades(): number {
    return this.#narrow ? SHADES.narrow : SHADES.wide;
  }

  /** Its height in a plot `high` CSS px high; NaN for one as high as it needs. Whether its key goes under
   * its words is as `place` last found: found here too, by a width that isn't the plot's yet, the two
   * would undo each other without end. */
  height(high: number, narrow: boolean): number {
    this.#narrow = narrow;
    this.#render();
    this.#low = high <= LOW.plot && !byFinger();
    this.el.classList.toggle("low", this.#low);
    return (this.#low ? LOW.line : LINE) + (this.#which ? second() : this.#tall ? MORE : 0);
  }

  /** Stands on the edges of the plot laid out, over its `ground`. Whether that leaves it another height. */
  place(left: number, right: number, ground: string): boolean {
    this.#room = right - left;
    const other = this.fit();
    this.el.style.setProperty("--ground", ground);
    Object.assign(this.el.style, { left: `${left}px`, width: `${right - left}px` });
    return other;
  }

  /** What it says may be another: whether that leaves it another height. */
  say(): boolean {
    this.#render();
    return this.fit();
  }

  #render(): void {
    const id = this.#host.shown();
    if (id === null) return;
    const controls = this.#host.controls();
    const tables = controls ? [] : this.#host.tables();
    const said = JSON.stringify(tables);
    if (!controls && said !== this.#said) this.#left = null;
    this.#said = said;
    const left = controls ?? this.#left ?? this.#words(tables);
    const which = controls ? this.#host.which(this.#narrow) : null;
    if (left !== this.#left || which !== this.#which || !left.isConnected) this.el.replaceChildren(...[(this.#left = left), (this.#which = which), this.key].filter((e) => e !== null));
    this.el.classList.toggle("two", which !== null);
    this.el.style.setProperty("--second", `${second()}px`);
    if (left instanceof HTMLSelectElement) left.value = id;
  }

  #words(tables: readonly { readonly id: string; readonly label: string }[]): HTMLElement {
    if (tables.length < 2) {
      const words = el("b", "which", tables[0]?.label);
      words.title = words.textContent!;
      return words;
    }
    const s = el("select", "which");
    s.setAttribute("part", "persistence-select");
    s.ariaLabel = s.title = tr("Which persistence view");
    s.append(...tables.map((t) => new Option(t.label, t.id)));
    s.addEventListener("change", () => this.#host.show(s.value));
    s.addEventListener("pointerdown", (e) => e.stopPropagation());
    return s;
  }

  /** Shows the parts of the key its place holds whole, under what it is of where there isn't the room
   * for all of them beside. Whether the line's height is another for it. */
  fit(): boolean {
    // Hidden, nothing in it has a width.
    if (!this.#left || this.#room <= 0 || this.el.clientWidth === 0) return false;
    const was = this.#tall;
    const wide = (e: HTMLElement) => {
      e.style.flex = "none";
      const { width } = e.getBoundingClientRect();
      e.style.flex = "";
      return Math.ceil(width);
    };
    const parts = [...this.key.children] as HTMLElement[];
    for (const p of parts) p.hidden = false;
    const key = parts.reduce((w, p) => w + GAP + wide(p), 0);
    const named = FROM + wide(this.#left) + TO;
    this.#tall = this.#which === null && key > 0 && named + key > this.#room;
    this.el.classList.toggle("tall", this.#tall);
    this.el.classList.toggle("long", !this.#low && named > this.#room);
    fitParts(this.key, this.key.children as HTMLCollectionOf<HTMLElement>);
    return was !== this.#tall;
  }
}
