// What stands over a view's time axis: the corner beside it, with what moves the window, and the
// cursors' flags. With the full tools the strip (strip.ts) and the room under it are over the axis.
// Where a view is for reading the corner stands beside the axis itself, over the names, with the
// recording's errors; on a phone it has a line of its own, once there is anything in it.

import { el } from "./dom.ts";
import { FLAGS_CSS, FLAGS_HTML, type Flags } from "./flags.ts";
import { icon } from "./icons.ts";

/** The strip's height, that of the room under it, which the window opens onto the plot through, that
 * of the cursors' flags there, and that of what is over the strip, the corner's line with the names
 * over their rows. */
const SIZES = { page: [40, 30, 22, 8], narrow: [36, 38, 28, 50] } as const;
/** In an article: the flags', on the axis; the corner's line on a phone; and a persistence view's key. */
const [FLAG, LINE, KEY] = [22, 34, 30];

export const OVER_HTML = `<div class="over" hidden>
  <div class="corner" part="corner"><div class="acts">
    <div class="moves" role="group" aria-label="Window">
      <button type="button" class="back" part="button" aria-label="Back to what was shown before" title="Back to what was shown before (Backspace)" aria-keyshortcuts="Backspace"></button>
      <button type="button" class="forward" part="button" aria-label="Forward again" title="Forward again (Shift+Backspace)" aria-keyshortcuts="Shift+Backspace"></button>
      <button type="button" class="whole" part="button"></button>
    </div>
    <span class="gap"></span>
  </div></div>
  ${FLAGS_HTML}
</div>`;

/** The scroll margin is where `stop` reads the page's property, in px whatever unit it is in. The
 * corner's two lines stand level with the strip, `--high` tall, and with the room under it. With the
 * names over their rows it is one line over the strip. */
export const OVER_CSS = `.over { position: relative; z-index: 3; flex: none; scroll-margin-top: var(--tickwave-toolbar-top, 0px); }
.over.kept { position: sticky; }
.corner { position: absolute; left: 0; top: var(--bar); bottom: 0; width: var(--column); box-sizing: border-box; display: flex; flex-direction: column; }
.corner .acts { flex: 1 1 0; display: flex; align-items: center; gap: 2px; min-width: 0; padding: 0 8px; }
.corner .gap { flex: 1 1 0; }
.moves { display: flex; gap: 2px; }
.corner button { flex: none; display: inline-flex; align-items: center; justify-content: center; gap: 6px; min-width: 28px; height: 26px; min-height: 0; padding: 0; border: 0; border-radius: 6px;
  background: none; color: var(--ink, CanvasText); }
.corner button:is(:hover, [aria-pressed=true], [aria-expanded=true]) { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.corner button[aria-disabled=true] { opacity: .35; cursor: default; background: none; }
@media (pointer: coarse) { .corner button { min-width: 34px; height: 34px; } }
.narrow .corner { top: 0; bottom: auto; width: 100%; height: var(--bar); flex-direction: row; align-items: center; }
.narrow:not(.in-article) .corner button { width: 42px; height: 42px; }
.in-article:not(.narrow) .corner { bottom: auto; height: ${FLAG + 4}px; }
.in-article .flags { top: 100%; bottom: auto; }
/* It hangs over the axis there, and stops with the axis at the plot's foot. */
.in-article .over { margin-bottom: ${FLAG + 4}px; }
.in-article .scroll { margin-top: -${FLAG + 4}px; }
.corner .errs { padding: 0 6px; font-size: 13px; white-space: nowrap; color: var(--fault-ink, var(--attention-ink, CanvasText)); }
.corner .errs b { display: flex; align-items: center; gap: 5px; font: 500 13px var(--font-figures, inherit); font-variant-numeric: tabular-nums; }
.corner.tight .errs > span { display: none; }
@media print { .corner { display: none; } }
${FLAGS_CSS}`;

/** The column's width that the corner's words need beside its buttons, CSS px. */
const WORDED = 200;

export interface OverHost {
  /** The edges of the plot in sight: the timeline's, or a persistence view's. */
  edges(): { readonly plotLeft: number; readonly plotRight: number };
  /** Whether a persistence view shows, whose key stands here. */
  folds(): boolean;
  /** Whether there is a window to go back to, and one to go forward to. */
  leads(): readonly [boolean, boolean];
  travel(way: "back" | "forward"): void;
  /** Shows all there is, and what that is. */
  fit(): void;
  all(): string;
  /** How many errors a view for reading says there are, and a press on that. */
  errors(): number;
  toError(): void;
  /** Its height changes with what it now has. */
  resized(): void;
}

export class Over {
  readonly el: HTMLElement;
  readonly corner: HTMLElement;
  readonly #host: OverHost;
  readonly #back: HTMLButtonElement;
  readonly #forward: HTMLButtonElement;
  readonly #all: HTMLButtonElement;
  #errs: HTMLButtonElement | null = null;
  #said = "";
  #size: readonly [strip: number, under: number, flags: number, line: number] = SIZES.page;
  #article = false;
  #narrow = false;
  /** How wide the plot in sight is. */
  wide = 0;

  constructor(root: ShadowRoot, host: OverHost) {
    this.#host = host;
    this.el = root.querySelector(".over")!;
    this.corner = root.querySelector(".corner")!;
    [this.#back, this.#forward, this.#all] = this.corner.querySelectorAll<HTMLButtonElement>(".moves button");
    const press = (b: HTMLButtonElement, name: "back" | "forward" | "whole", f: () => void) => {
      b.append(icon(name));
      b.addEventListener("click", () => b.ariaDisabled !== "true" && f());
    };
    press(this.#back, "back", () => host.travel("back"));
    press(this.#forward, "forward", () => host.travel("forward"));
    press(this.#all, "whole", () => host.fit());
  }

  /** The strip's height and that of the room under it. */
  get strip(): readonly [number, number] {
    return [this.#size[0], this.#size[1]];
  }

  /** What a persistence view's key takes over it that the timeline has no use for. */
  get keyed(): number {
    return this.#article ? KEY : 0;
  }

  /** Takes its room, before what is under it is measured. */
  room(article: boolean, narrow: boolean): void {
    [this.#article, this.#narrow] = [article, narrow];
    this.#size = article ? [0, this.#host.folds() ? KEY : 0, FLAG, narrow && this.#holds() ? LINE : 0] : SIZES[narrow ? "narrow" : "page"];
    const [strip, under, , line] = this.#size;
    this.el.hidden = false;
    this.el.style.height = `${line + strip + under}px`;
    this.el.style.setProperty("--under", `${under}px`);
    this.corner.hidden = article && narrow && line === 0;
  }

  /** Whether an article's corner has anything a reader could press. */
  #holds(): boolean {
    return this.#host.leads().includes(true) || this.#host.errors() > 0;
  }

  /** Puts the corner and `flags` beside and on the plot's edges, the plot laid out. */
  place(plotLeft: number, plotRight: number, ground: string, flags: Flags): void {
    const [strip, , flag, line] = this.#size;
    this.el.style.backgroundColor = ground;
    this.stand();
    flags.place(plotLeft, plotRight - plotLeft, flag, ground);
    const { style } = this.el;
    style.setProperty("--column", `${plotLeft}px`);
    style.setProperty("--high", `${strip}px`);
    style.setProperty("--bar", `${line}px`);
    this.corner.classList.toggle("tight", !this.#narrow && plotLeft < WORDED);
  }

  /** Puts what stands over the plot in sight on its edges, and gives how wide that is. */
  stand(): number {
    const { plotLeft, plotRight } = this.#host.edges();
    this.el.style.setProperty("--from", `${plotLeft}px`);
    this.el.style.setProperty("--wide", `${plotRight - plotLeft}px`);
    return (this.wide = plotRight - plotLeft);
  }

  /** How far under the window's top the page has it stop, for a header of its own there. */
  get stop(): number {
    return parseFloat(getComputedStyle(this.el).scrollMarginTop) || 0;
  }

  /** Keeps it in sight as the page scrolls, or leaves it in its place. Gives how far under the
   * window's top what follows it then stops. The corner's line on a phone goes with the page. */
  keep(on: boolean): number {
    const top = this.stop - (this.#narrow ? this.#size[3] : 0);
    this.el.classList.toggle("kept", on);
    this.el.style.top = on ? `${top}px` : "";
    return on ? top + this.el.offsetHeight : 0;
  }

  /** Says what the buttons do and which has anywhere to go, and how many errors there are. */
  follow(): void {
    const [back, forward] = this.#host.leads();
    const all = this.#host.all();
    const errors = this.#article ? this.#host.errors() : 0;
    const said = `${back} ${forward} ${errors} ${all}`;
    if (said === this.#said) return;
    this.#said = said;
    this.#back.ariaDisabled = String(!back);
    this.#forward.ariaDisabled = String(!forward);
    Object.assign(this.#all, { ariaLabel: all, title: `${all} (Home)` });
    this.#sayErrors(errors);
    if (this.#article && this.#narrow && this.#holds() !== this.#size[3] > 0) this.#host.resized();
  }

  #sayErrors(n: number): void {
    if (n === 0 && !this.#errs) return;
    if (!this.#errs) {
      this.#errs = el("button", "errs");
      this.#errs.type = "button";
      this.#errs.setAttribute("part", "button errors-button");
      this.#errs.title = "Go to the first";
      this.#errs.addEventListener("click", () => this.#host.toError());
      this.corner.querySelector(".gap")!.after(this.#errs);
    }
    this.#errs.hidden = n === 0;
    const count = el("b", null, n.toLocaleString("en-US"));
    count.prepend(icon("errors"));
    this.#errs.replaceChildren(count, el("span", null, n === 1 ? "error" : "errors"));
  }
}
