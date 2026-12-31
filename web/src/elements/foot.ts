// The line at a view's foot: what its recording holds, each kind with its mark, how many there are
// and its name. Pressed, one opens its list in the shelf over the foot, and pressed again shuts it.

import type { Name } from "../render/names.ts";
import { el, sayName } from "./dom.ts";
import { FADE, fade } from "./fades.ts";
import { icon, type IconName } from "./icons.ts";
import { tr } from "../tr.ts";

/** What stands in the foot. */
export interface Entry {
  readonly key: string;
  readonly icon: IconName;
  readonly name: string;
  /** Its name where it stands under the count. */
  readonly short?: string;
  /** Each word that `name` is beside one count or another, where the count changes it. */
  readonly forms?: readonly string[];
  /** The first wire of a decoder, where another has its name. */
  readonly wire?: Name | null;
  /** How many there are, and the widest that may come to say. */
  readonly count: { readonly says: string; readonly widest: string; readonly grows: boolean } | null;
  /** Whether there are any errors in it, which its mark and its count then say in their colour. */
  readonly fault: boolean;
  /** How much of what it counts has been looked at, while its count grows. */
  readonly done: number | null;
  /** Where its decoder stopped and why, where it did. */
  readonly stopped?: string | null;
  /** Said of it on hover, besides its count and its name. */
  readonly more?: string | null;
  /** For one that opens no list: whether what it shows is shown. */
  readonly on?: boolean;
}

/** One whose list is open, or which is on. */
const PRESSED = ":is([aria-expanded=true], [aria-pressed=true])";

export const FOOT_CSS = `
.foot { flex: none; display: flex; align-items: center; gap: 4px; height: 42px; box-sizing: border-box; padding: 0 10px;
  border-top: 1px solid var(--hair, GrayText); background: var(--page, Canvas); border-radius: 0 0 10px 10px; font-size: 14px; white-space: nowrap; }
.foot.scrolls { overflow: auto hidden; scrollbar-width: none; }
.foot .entry { flex: none; display: grid; justify-items: end; }
.foot .entry > * { grid-area: 1 / 1; display: flex; align-items: center; gap: 7px; box-sizing: border-box; padding: 0 11px 0 9px; }
.foot button { position: relative; min-height: 30px; height: 30px; border: 0; border-radius: 6px; background: none; color: inherit; font: inherit; cursor: pointer; overflow: hidden; }
/* A count is drawn anew as it grows. Firefox makes no click of a press on what went away meanwhile. */
.foot button > * { pointer-events: none; }
.foot button:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.foot button:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -2px; }
.foot b { display: flex; align-items: center; gap: 7px; font: 500 13px var(--font-figures, inherit); font-variant-numeric: tabular-nums; }
/* The room its count may still need lies before the button, which is as wide as what it says. */
.foot .room { visibility: hidden; height: 0; overflow: hidden; }
.foot .name { color: var(--ink-2, GrayText); }
.foot .name:has(> .wire) { display: flex; align-items: baseline; gap: 6px; }
.foot .wire { max-width: 11em; overflow: hidden; text-overflow: ellipsis; font-size: 12px; }
.foot:not(.under) .short, .foot.under .full { display: none; }
.foot .fault .ic, .foot .fault b { color: var(--fault-ink, var(--attention-ink, CanvasText)); }
.foot button${PRESSED} { background: var(--ink, CanvasText); color: var(--page, Canvas); }
.foot button${PRESSED} .name { color: inherit; }
.foot button${PRESSED}:is(.fault) :is(.ic, b) { color: var(--fault-fill, inherit); }
.foot button${PRESSED}:focus-visible { outline-color: var(--page, Canvas); outline-offset: -4px; }
.foot .halt { display: flex; color: var(--attention-ink, CanvasText); }
.foot button${PRESSED} .halt { color: inherit; }
.foot kbd { font: 500 11px/1 var(--font-figures, inherit); padding: 3px 5px; border: 1px solid var(--rule, GrayText); border-radius: 4px; color: var(--ink-2, GrayText); }
.foot button${PRESSED} kbd { color: inherit; }
/* A count still going up: how far the look has come, under it. */
.foot .grows::after, .meter::after { content: ""; position: absolute; left: 8px; right: 8px; bottom: 1px; height: 3px; border-radius: 2px;
  background: linear-gradient(var(--ink, CanvasText) 0 0) 0 0 / var(--done, 0%) 100% no-repeat,
    repeating-linear-gradient(-45deg, var(--rule, GrayText) 0 2px, transparent 2px 5px); }
.foot button.grows${PRESSED}::after { background: linear-gradient(var(--page, Canvas) 0 0) 0 0 / var(--done, 0%) 100% no-repeat,
    repeating-linear-gradient(-45deg, var(--rule, GrayText) 0 2px, transparent 2px 5px); }
.foot.closer kbd { display: none; }
.foot.closer .entry > * { padding: 0 7px 0 6px; }
/* Under its count, each name takes less of the line, which the buttons share. */
.foot.under { height: 58px; padding: 0; gap: 0; }
.foot.under .entry { flex: 1 0 auto; height: 100%; justify-items: stretch; }
.foot.under .entry > * { min-width: 48px; padding: 0 6px; display: grid; justify-items: center; align-content: center; gap: 3px; }
.foot.under button { height: 100%; border-radius: 0; }
.foot.under .name { font-size: 11.5px; line-height: 14px; text-align: center; }
.foot.under .name:has(> .wire) { gap: 4px; }
.foot.under .wire { font-size: 11px; }
.foot.under kbd { display: none; }
.foot.under .halt { position: absolute; top: 4px; right: 4px; }
.narrow > .foot { border-radius: 0; }
@media print { .foot { display: none; } }
`;

export class Foot {
  readonly el = el("div", "foot fades");
  readonly #press: (key: string) => void;
  #shown = "";
  /** The entries seen counting: they keep the room of their widest count. */
  readonly #grew = new Set<string>();
  #open: string | null = null;
  #narrow = false;
  /** The width it was last fitted to, and what stood in it. */
  #fitted = "";

  constructor(press: (key: string) => void) {
    this.#press = press;
    this.el.setAttribute("part", "foot");
    this.el.setAttribute("role", "group");
    this.el.setAttribute("aria-label", tr("What the recording holds"));
    this.el.addEventListener("scroll", () => fade(this.el), { passive: true });
    this.el.addEventListener("wheel", (e) => {
      if (!this.el.classList.contains("scrolls") || e.deltaX !== 0) return;
      e.preventDefault();
      this.el.scrollLeft += e.deltaY;
    }, { passive: false });
  }

  /** Another recording's counts have not grown yet. */
  reset(): void {
    this.#grew.clear();
  }

  button(key: string): HTMLButtonElement | null {
    return [...this.el.querySelectorAll("button")].find((b) => b.dataset.key === key) ?? null;
  }

  /** Shows `entries`, that of `open` pressed: where that is another, it comes into sight. */
  show(entries: readonly Entry[], open: string | null): void {
    const keys = entries.map((e) => e.key).join("\n");
    if (keys !== this.#shown) {
      this.#shown = keys;
      const was = new Map([...this.el.querySelectorAll("button")].map((b) => [b.dataset.key, b.parentElement!]));
      const focused = (this.el.getRootNode() as ShadowRoot).activeElement;
      this.el.replaceChildren(...entries.map((e) => was.get(e.key) ?? this.#made(e)));
      if (focused instanceof HTMLElement && this.el.contains(focused)) focused.focus({ preventScroll: true });
    }
    for (const e of entries) this.#say(this.button(e.key)!, e, e.key === open);
    this.fit();
    if (open === this.#open) return;
    this.#open = open;
    const entry = open !== null && this.el.classList.contains("scrolls") ? this.button(open)?.parentElement : null;
    if (!entry) return;
    const [from, to] = [entry.offsetLeft - this.el.offsetLeft, entry.offsetLeft - this.el.offsetLeft + entry.offsetWidth];
    const { scrollLeft, clientWidth } = this.el;
    this.el.scrollLeft = Math.min(Math.max(scrollLeft, to + FADE - clientWidth), Math.max(0, from - FADE));
  }

  #made(e: Entry): HTMLElement {
    const b = el("button", null);
    b.type = "button";
    b.dataset.key = e.key;
    b.setAttribute("part", "foot-button");
    if (e.on === undefined) b.setAttribute("aria-controls", "shelf");
    b.addEventListener("click", () => this.#press(e.key));
    const entry = el("span", "entry");
    entry.append(b);
    return entry;
  }

  #say(b: HTMLButtonElement, e: Entry, open: boolean): void {
    b.setAttribute(e.on === undefined ? "aria-expanded" : "aria-pressed", String(e.on ?? open));
    const done = e.done === null ? "0%" : `${Math.round(e.done * 100)}%`;
    b.classList.toggle("grows", e.count?.grows === true);
    b.classList.toggle("fault", e.fault);
    if (b.style.getPropertyValue("--done") !== done) b.style.setProperty("--done", done);
    if (e.count?.grows) this.#grew.add(e.key);
    const room = e.count && (e.key === "notes" || this.#grew.has(e.key)) ? e.count.widest : null;
    const says = [e.icon, e.name, e.wire?.shown, e.wire?.whole, e.count?.says, e.stopped, e.more, room].join("\n");
    if (b.dataset.says === says) return;
    b.dataset.says = says;
    const parts = (count: string | undefined, name: string): Node[] => {
      const mark = icon(e.icon);
      const counted = count === undefined ? null : el("b", null, count);
      counted?.prepend(mark);
      const named = el("span", "name", e.short ? "" : name);
      if (e.short) named.append(el("span", "full", name), el("span", "short", e.short));
      if (e.wire) {
        const wire = el("span", "wire");
        sayName(wire, e.wire.shown);
        named.append(wire);
      }
      const all: Element[] = [counted ?? mark, named];
      if (e.key === "find") all.push(el("kbd", null, "/"));
      if (e.stopped) {
        const halt = el("span", "halt");
        halt.append(icon("stopped"));
        all.push(halt);
      }
      return all;
    };
    b.replaceChildren(...parts(e.count?.says, e.name));
    while (b.nextSibling) b.nextSibling.remove();
    for (const name of room === null ? [] : e.forms?.length ? e.forms : [e.name]) {
      const held = el("span", "room");
      held.setAttribute("aria-hidden", "true");
      held.append(...parts(room!, name));
      b.after(held);
    }
    const named = `${e.count ? `${e.count.says} ` : ""}${e.name}${e.wire ? ` ${e.wire.whole}` : ""}${e.stopped ? `: ${e.stopped}` : ""}${e.more ? `, ${e.more}` : ""}`;
    b.setAttribute("aria-label", named);
    b.title = e.key === "find" ? tr("Find in the recording (/)") : named;
  }

  /** Where the line doesn't hold them, its entries stand closer, then have their names under their
   * counts, as they do on a phone, and then it scrolls. */
  fit(narrow = this.#narrow): void {
    this.#narrow = narrow;
    const { classList, clientWidth } = this.el;
    const now = `${narrow} ${clientWidth} ${[...this.el.querySelectorAll("button")].map((b) => b.dataset.says).join()}`;
    if (now === this.#fitted || clientWidth === 0) return;
    this.#fitted = now;
    const at = this.el.scrollLeft;
    const over = () => this.el.scrollWidth > this.el.clientWidth;
    classList.remove("closer", "under", "scrolls");
    classList.toggle("under", narrow);
    if (over() && !narrow) classList.add("closer");
    if (over()) classList.replace("closer", "under");
    if (over()) classList.add("scrolls");
    if (at > 0) this.el.scrollLeft = at;
    fade(this.el);
  }
}
