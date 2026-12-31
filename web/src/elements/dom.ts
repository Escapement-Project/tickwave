// Small DOM pieces: an element with a class and its text, a word set as wide as the widest of its
// forms, so it holds its place as it changes, a list drawn again under a press, a file saved as a download, the element that scrolls
// one into view, and the element with the focus.

import type { Name } from "../render/names.ts";
import { elideName, isPath } from "../render/fit.ts";

export function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls: string | null, text?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

/** `name` both ways: one that isn't a channel's is whole as it is. */
export const named = (name: string | Name): Name => (typeof name === "string" ? { shown: name, whole: name } : name);

/** Has `on`, which shows `shown`, give the `whole` of it where that's longer: over it, and to a screen
 * reader. */
export function sayWhole(on: HTMLElement, shown: string, whole = shown): void {
  if (whole !== shown) [on.title, on.ariaLabel] = [whole, whole];
}

/** The choice of a channel by its `name`, `value` in its list. */
export function optionOf({ shown, whole }: Name, value: string): HTMLOptionElement {
  const o = new Option(shown, value);
  sayWhole(o, shown, whole);
  return o;
}

/** Has the list of channels `s` say the whole name of the one chosen over it, or else what it is for, `says`. */
export function titleChosen(s: HTMLSelectElement, says: string): void {
  s.title = s.selectedOptions[0]?.title || says;
}

let arrowWidth: number | null = null;

/** What the browser's own arrow takes of a list, as one without words is wide. */
function arrow(): number {
  if (arrowWidth !== null) return arrowWidth;
  const bare = el("select", null);
  bare.append(new Option(""));
  bare.style.cssText = "position: fixed; visibility: hidden; width: auto; min-width: 0; padding: 0; border: 0";
  document.body.append(bare);
  arrowWidth = bare.offsetWidth;
  bare.remove();
  return arrowWidth;
}

/** The choice that each list shows as chosen, and all its words. */
const chosen = new WeakMap<HTMLSelectElement, readonly [HTMLOptionElement | undefined, string]>();
let sized: ResizeObserver | null = null;

/** Has the list of channels `s` show the one chosen as the names' column does: cut where it's longer
 * than its field, a path at its start. The others keep their names. */
export function cutChosen(s: HTMLSelectElement): void {
  if (chosen.has(s) && chosen.get(s)![0] === s.selectedOptions[0]) return;
  fitChosen(s);
  sized ??= new ResizeObserver((all) => {
    for (const s of all.map((a) => a.target as HTMLSelectElement)) {
      fitChosen(s);
      if (s.isConnected) continue;
      sized!.unobserve(s);
      chosen.delete(s);
    }
  });
  // Again where it was already: a list that isn't laid out yet is fitted once it is.
  sized.observe(s);
}

function fitChosen(s: HTMLSelectElement): void {
  const [last, all] = chosen.get(s) ?? [];
  // Whole for as long as it is measured, as its field may be as wide as its words.
  if (last) last.text = all!;
  Object.assign(s.style, { width: "", maxWidth: "" });
  const own = s.selectedOptions[0] as HTMLOptionElement | undefined;
  const words = own?.text ?? "";
  chosen.set(s, [own, words]);
  const { font, paddingLeft, paddingRight } = getComputedStyle(s);
  const room = s.clientWidth - parseFloat(paddingLeft) - parseFloat(paddingRight) - arrow();
  const pen = document.createElement("canvas").getContext("2d")!;
  pen.font = font;
  const wide = (t: string) => pen.measureText(t).width;
  // A field as wide as its words says its width in whole pixels.
  const cut = wide(words) < room + 1 ? words : elideName(words, room, wide, 1);
  if (!own || cut === null || cut === words) return;
  const was = s.offsetWidth;
  s.style.width = "max-content";
  const whole = s.offsetWidth;
  s.style.width = "";
  own.text = cut;
  // A field as wide as its words goes on by the whole ones, or it would leave the room they had.
  if (s.offsetWidth !== was) Object.assign(s.style, { width: `${whole}px`, maxWidth: "100%" });
  own.title ||= words;
  own.ariaLabel ||= words;
  s.title = own.title;
}

/** Has `on`, whose style cuts what is wider than it, say a channel's name: a path through a simulator's
 * scopes is cut at its start, and keeps the end that says which it is. */
export function sayName(on: HTMLElement, name: string): void {
  if (!isPath(name)) {
    on.append(name);
    return;
  }
  Object.assign(on.style, { display: "block", direction: "rtl", textAlign: "left", overflow: "hidden", textOverflow: "ellipsis" });
  // Its own letters go from left to right.
  const own = el("bdi", null, name);
  own.dir = "ltr";
  on.append(own);
}

/** A word set as wide as the widest of `forms`, showing `shown`. */
export function held(shown: string, forms: readonly string[], cls = ""): HTMLSpanElement {
  const h = el("span", `held ${cls}`.trim());
  const widest = forms.map((f) => {
    const w = el("span", "widest", f);
    w.setAttribute("aria-hidden", "true");
    return w;
  });
  h.append(el("span", null, shown), ...widest);
  return h;
}

/** What each child that `keep` made says. */
const says = new WeakMap<Element, string>();

/** Has `into` hold a child for each of `what`, made by `make` where the one there says another. A child
 * replaced while it's held down does nothing when it's let go. */
export function keep(into: Element, what: readonly unknown[], make: (i: number) => HTMLElement): void {
  for (const [i, said] of what.entries()) {
    const now = JSON.stringify(said);
    const there = into.children[i];
    if (there && says.get(there) === now) continue;
    const made = make(i);
    says.set(made, now);
    if (there) there.replaceWith(made);
    else into.append(made);
  }
  while (into.children.length > what.length) into.lastElementChild!.remove();
}

/** Saves `body` as a file named `name`, as a download, from a link put in `into` for the click. */
export function download(into: ParentNode, name: string, body: Blob): void {
  const a = Object.assign(document.createElement("a"), { href: URL.createObjectURL(body), download: name });
  into.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(a.href), 0);
}

/** The element that scrolls `from` into view: its nearest ancestor, across shadow roots, whose
 * content overflows it, else the page. */
export function scroller(from: Element): Element | null {
  for (let e: Element | null = from.parentElement ?? ((from.getRootNode() as ShadowRoot).host ?? null); e; ) {
    const y = getComputedStyle(e).overflowY;
    if ((y === "auto" || y === "scroll") && e.scrollHeight > e.clientHeight) return e;
    e = e.parentElement ?? ((e.getRootNode() as ShadowRoot).host ?? null);
  }
  return document.scrollingElement;
}

/** Scrolls `el` into sight under the page's header, once: a page that has its own scrolling stop there
 * as well says so by its scroll padding, and the browser would add that to `el`'s scroll margin. */
export function intoSight(el: HTMLElement, options: ScrollIntoViewOptions): void {
  const page = scroller(el);
  const said = page ? getComputedStyle(page).scrollPaddingTop : "auto";
  const padding = said.endsWith("%") ? (parseFloat(said) / 100) * page!.clientHeight : parseFloat(said) || 0;
  const own = el.style.scrollMarginTop;
  if (padding > 0) el.style.scrollMarginTop = `${Math.max(0, parseFloat(getComputedStyle(el).scrollMarginTop) - padding)}px`;
  el.scrollIntoView(options);
  el.style.scrollMarginTop = own;
}

/** The element with the focus, inside whatever shadow roots hold it. */
export function deepActiveElement(): Element | null {
  let a = document.activeElement;
  while (a?.shadowRoot?.activeElement) a = a.shadowRoot.activeElement;
  return a;
}

/** A readout line of `parts`, a space between each, which the flex gap draws: without it, the
 * live region reads them run together. */
export function lineOf(parts: (string | Node)[]): HTMLElement {
  const div = document.createElement("div");
  div.className = "line";
  div.append(...parts.flatMap((part, i) => (i > 0 ? [" ", part] : [part])));
  return div;
}
