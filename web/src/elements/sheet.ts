// A sheet that drops down at what opens it, a view's or the Open page's, or on a phone comes up from
// the window's foot. The same control shuts it, as do its ×, Escape, and a press or the focus going
// elsewhere. One with no control of its own is opened by a key or from a menu.

import { deepActiveElement, el, keep, sayWhole } from "./dom.ts";
import { icon, type IconName } from "./icons.ts";
import { keepBy, type Placement } from "./keep-by.ts";
import type { MenuItem } from "./menu.ts";
import { tr } from "../tr.ts";

export const SHEET_CSS = `
/* Over a page's own header, which has 10 on the project's. */
.pop { position: fixed; z-index: 11; box-sizing: border-box; width: 340px; max-width: calc(100vw - 16px); overflow: auto; overscroll-behavior: contain; display: flex; flex-direction: column; gap: 12px; padding: 14px 16px 16px;
  font-size: 13.5px; line-height: 1.4; color: var(--ink, CanvasText); background: var(--raised, Canvas); border-radius: 8px; box-shadow: 0 0 0 1px var(--rule, GrayText), var(--lift, 0 6px 24px rgb(0 0 0 / .18)); scrollbar-width: thin; }
.pop[hidden] { display: none; }
.pop:focus { outline: none; }
.pop > * { flex: none; }
.pop p { margin: 0; }
.pop .top { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
.pop .top h2 { margin: 0; font-family: inherit; letter-spacing: 0; font-size: 15px; font-weight: 600; overflow-wrap: anywhere; }
.close { flex: none; display: grid; place-items: center; width: 28px; height: 28px; min-height: 0; padding: 0; border: 0; border-radius: 6px; background: none; color: var(--ink, CanvasText); cursor: pointer; }
.close:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.entries .group { display: grid; border-top: 1px solid var(--hair, GrayText); margin: 0 -8px; padding: 6px 0; }
.entries .group:last-child { padding-bottom: 0; }
.entries button { display: flex; align-items: center; gap: 9px; min-height: 32px; padding: 4px 8px; border: 0; border-radius: 6px; background: none; color: var(--ink, CanvasText); font: inherit; text-align: left; cursor: pointer; }
.entries button:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.entries button[aria-disabled="true"] > :not(.more) { opacity: .45; }
.entries button:focus-visible { outline-offset: -2px; }
.entries .ic { color: var(--ink-2, GrayText); }
.entries .more { margin-left: auto; color: var(--ink-2, GrayText); font-size: 12.5px; }
.entries button[aria-disabled="true"] { flex-wrap: wrap; row-gap: 0; cursor: default; background: none; }
.entries span.more { flex: 0 0 100%; box-sizing: border-box; padding-left: 25px; }
.entries kbd.more { padding: 1px 5px; border: 1px solid var(--rule, GrayText); border-radius: 4px; font: 500 11px/14px var(--font-figures, monospace); }
@media (max-width: 640px) {
  /* The one sheet there is: it covers a view's own at half, with the foot under that. */
  .pop { left: 0; right: 0; bottom: 0; width: auto; max-width: none; min-height: calc(48svh + 58px); max-height: 82dvh; border-radius: 14px 14px 0 0; padding: 16px 16px 20px; font-size: 15px; }
  .close { width: 40px; height: 40px; }
}
@media (max-width: 640px), (pointer: coarse) { .entries button { min-height: 44px; } }
@media print { .pop { display: none; } }
`;

export function closeButton(shut: () => void): HTMLButtonElement {
  const b = Object.assign(document.createElement("button"), { type: "button", className: "close", title: tr("Shut"), ariaLabel: tr("Shut") });
  b.append(icon("close"));
  b.addEventListener("click", shut);
  return b;
}

/** An element, or what finds the one that stands for it now. */
type Found = HTMLElement | (() => HTMLElement);
const now = (e: Found) => (typeof e === "function" ? e() : e);

/** What a sheet does beside opening and shutting. */
export interface SheetMore {
  /** Whether a press on what lies along `path`, or the focus going there, leaves it open. */
  readonly keeps?: (path: readonly EventTarget[]) => boolean;
  /** What takes the focus as it opens, in place of the sheet itself. */
  readonly first?: () => HTMLElement | null;
  /** What the focus goes to with no button, where what had it can't take it again. */
  readonly home?: () => HTMLElement;
  /** Escape was pressed in it, before it shuts. */
  readonly onEscape?: () => void;
  /** Put away, with `focus` the focus back on what opened it. */
  readonly onShut?: (focus: boolean) => void;
}

export class Sheet {
  readonly el: HTMLElement;
  #button: Found | null;
  #at: Found;
  /** What had the focus as it opened, for one with no button. */
  #back: Element | null = null;
  readonly #placement: Placement;
  readonly #fill: () => void;
  readonly #more: SheetMore;
  #stop: (() => void) | null = null;
  /** What it stands by while it is open. */
  #by: HTMLElement | null = null;

  /** `el`, whose `.top` gets its ×, opened by `button`, where one does, and standing by `at`. `fill` puts
   * in it what it says now, each time it opens. */
  constructor(el: HTMLElement, button: Found | null, at: Found, placement: Placement, fill: () => void, more: SheetMore = {}) {
    [this.el, this.#button, this.#at, this.#placement, this.#fill, this.#more] = [el, button, at, placement, fill, more];
    el.querySelector(".top")!.append(closeButton(() => this.shut(true)));
    const left = (path: readonly EventTarget[]) => {
      if (this.open && !path.includes(el) && !(this.#button && path.includes(now(this.#button))) && !more.keeps?.(path)) this.shut(false);
    };
    el.addEventListener("focusout", (e) => {
      const to: EventTarget[] = [];
      for (let n = e.relatedTarget as Node | null; n; n = n.parentNode) to.push(n);
      if (to.length > 0) left(to);
    });
    // The click as well, for a button pressed with a key; a script's own opens a file chooser.
    for (const type of ["pointerdown", "click"]) document.addEventListener(type, (e) => e.isTrusted && left(e.composedPath()), true);
    // Caught on its way down: what is open in the view stays, which leaves a key taken be.
    document.addEventListener("keydown", (e) => {
      if (e.key !== "Escape" || !this.open || document.querySelector("dialog[open]")) return;
      e.preventDefault();
      more.onEscape?.();
      this.shut(true);
    }, true);
  }

  get open(): boolean {
    return !this.el.hidden;
  }

  /** Opened by `button` from now on, and standing by `at`. */
  move(button: Found, at: Found): void {
    this.shut(false);
    [this.#button, this.#at] = [button, at];
  }

  toggle(): void {
    if (this.open) this.shut(true);
    else this.show();
  }

  show(): void {
    if (this.open) return this.#fill();
    this.#fill();
    this.#back = this.#button ? null : deepActiveElement();
    this.el.hidden = false;
    this.el.scrollTop = 0;
    if (this.#button) now(this.#button).setAttribute("aria-expanded", "true");
    this.follow();
    (this.#more.first?.() ?? this.el).focus({ preventScroll: true });
  }

  /** Stands by what it is to stand by now. */
  follow(): void {
    const at = this.open ? now(this.#at) : null;
    if (at === this.#by) return;
    this.#stop?.();
    this.#by = at;
    this.#stop = at && keepBy(at, this.el, this.#placement);
  }

  /** Put away, with `focus` the focus back on its button, or on what had it. */
  shut(focus: boolean): void {
    if (!this.open) return;
    const button = this.#button && now(this.#button);
    if (focus) {
      const back = button ?? this.#back;
      if (back instanceof HTMLElement) back.focus({ preventScroll: true });
      // What had it may be gone, or was the page itself.
      if (!button && this.el.contains(document.activeElement)) this.#more.home?.().focus({ preventScroll: true });
    }
    this.el.hidden = true;
    button?.setAttribute("aria-expanded", "false");
    this.follow();
    this.#more.onShut?.(focus);
  }
}

/** A line of a sheet that does something, with its mark; `on` for one that shows or puts away
 * what it names. */
export interface Entry extends MenuItem {
  readonly icon: IconName;
  readonly id?: string;
  readonly on?: boolean;
}

/** What a press on each entry's button does now: the button outlasts a list drawn again. */
const does = new WeakMap<Element, () => void>();

/** `groups` of entries in `into`, a rule between them. `before` is told before one runs. */
export function putEntries(into: HTMLElement, groups: readonly (readonly (Entry | null)[])[], before: () => void): void {
  const given = groups.map((group) => group.filter((e) => e !== null)).filter((g) => g.length > 0);
  keep(into, given.map(() => "group"), () => el("div", "group"));
  for (const [k, group] of given.entries()) {
    const div = into.children[k];
    keep(div, group, (i) => button(group[i]));
    for (const [i, e] of group.entries()) {
      does.set(div.children[i], () => {
        before();
        e.run();
      });
    }
  }
}

function button(e: Entry): HTMLButtonElement {
  const b = Object.assign(el("button", null), { type: "button", id: e.id ?? "", title: e.title ?? "" });
  const why = e.disabled ? e.why : undefined;
  const more = why ?? e.shows ?? e.keys;
  b.append(icon(e.icon), el("span", null, e.label));
  sayWhole(b, e.label, e.whole);
  if (more) b.append(el(why === undefined ? "kbd" : "span", "more", more));
  if (e.on !== undefined) b.setAttribute("aria-expanded", String(e.on));
  if (e.disabled) b.setAttribute("aria-disabled", "true");
  else b.addEventListener("click", () => does.get(b)!());
  return b;
}
