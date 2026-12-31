// A view's menus of actions over the page, each behind a ⋯ button that opens and closes it and
// keeps its place. A menu is placed inside the view, on the side of its button with room, so the
// view's edge never cuts it. A menu of what a right click is on has no button: it opens at the
// pointer. The arrows move, Enter takes, Escape closes and gives the focus back to the button.

import { autoUpdate, computePosition, flip, offset, shift, size, type ReferenceElement } from "@floating-ui/dom";
import type { Name } from "../render/names.ts";
import { el, named, sayWhole } from "./dom.ts";

/** A place on screen. */
export interface Point {
  readonly x: number;
  readonly y: number;
}

/** An action in a menu, with the key that does the same where one does, by its name as
 * `aria-keyshortcuts` takes it ("ArrowUp") and as the menu shows it ("↑"), or the gesture. */
export interface MenuItem {
  readonly label: string;
  /** That with each channel's name whole, where it has one: over it, and for a screen reader. */
  readonly whole?: string;
  readonly keys?: string;
  readonly shows?: string;
  readonly gesture?: string;
  /** Beside a choice, what it comes to. That changes while the menu is open, so its room is kept. */
  readonly says?: string;
  readonly disabled?: boolean;
  /** Beside one that is disabled, in place of its key or gesture: what to do first, or why. */
  readonly why?: string;
  /** Said on hover: more of what it does. */
  readonly title?: string;
  /** It is a choice, on or off as this has it: pressed, it turns and its menu stays. */
  readonly ticked?: boolean;
  /** What it and those after it are of, said over it, where that isn't what the menu is of. */
  readonly of?: string | Name;
  /** Is given its element, to put more in it. */
  made?(e: HTMLElement): void;
  run(): void;
}

export const MENU_CSS = `
.menu-list { position: fixed; z-index: 4; display: grid; min-width: 12em; max-width: min(28em, 90vw); box-sizing: border-box;
  padding: 4px; overflow: hidden auto; background: var(--raised, Canvas); border: 1px solid var(--hair, GrayText); border-radius: 6px;
  font-size: 13px; line-height: 18px; color: var(--ink, CanvasText); }
.menu-list[hidden] { display: none; }
.menu-list [role^=menuitem] { display: flex; justify-content: space-between; align-items: baseline; gap: 18px;
  padding: 3px 8px; border-radius: 4px; cursor: pointer; white-space: nowrap; }
@media (pointer: coarse) { .menu-list [role^=menuitem] { box-sizing: border-box; align-items: center; } }
.menu-list [role=menuitem][aria-disabled=true] { cursor: default; }
.menu-list [role=menuitem][aria-disabled=true] > :not(.why) { opacity: .45; }
.menu-list .lit { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.menu-list [role=menuitem] > svg { flex: none; align-self: center; }
.menu-list input { flex: none; align-self: center; width: 14px; height: 14px; margin: 0; pointer-events: none; accent-color: var(--ink, CanvasText); }
.menu-list .keys, .menu-list .why { color: var(--ink-2, GrayText); }
.menu-list .says { flex: none; width: 9.5em; margin-left: auto; overflow: hidden; text-overflow: ellipsis; text-align: right; color: var(--ink-2, GrayText); font-variant-numeric: tabular-nums; }
.menu-list .label { flex: 1 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.menu-list .of { padding: 3px 8px 5px; max-width: 26em; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
.menu-list [role^=menuitem] + .of { margin-top: 4px; padding-top: 8px; border-top: 1px solid var(--hair, GrayText); }
.menu-button { min-width: 30px; letter-spacing: 1px; }
`;

/** Where a list opens: under its button, or over it where under has no room, or beside it, inside `boundary`,
 * where one longer than that scrolls.
 * Unseen until first placed, so it never shows where it would jump from. */
function place(button: ReferenceElement, list: HTMLElement, boundary: Element | null): () => void {
  list.style.opacity = "0";
  const within = boundary ? { boundary, padding: 4 } : {};
  const at = () =>
    void computePosition(button, list, {
      strategy: "fixed",
      placement: "bottom-start",
      middleware: [
        offset(4),
        flip({ ...within, crossAxis: false, fallbackPlacements: ["top-start", "right-start", "left-start"] }),
        shift(within),
        size({ ...within, apply: ({ availableHeight }) => void (list.style.maxHeight = `${availableHeight}px`) }),
      ],
    }).then(({ x, y }) => {
      list.style.left = `${x}px`;
      list.style.top = `${y}px`;
      list.style.opacity = "";
    });
  return autoUpdate(button, list, at);
}

/** What a button and its list share: opening, closing, the focus given back, and a press off
 * them closing it. */
abstract class Popover {
  readonly button: HTMLButtonElement;
  readonly list: HTMLElement;
  readonly #boundary: () => Element | null;
  #stop: (() => void) | null = null;
  /** Is told once it has shut. */
  onShut: () => void = () => {};
  readonly #outside = (e: Event) => {
    const path = e.composedPath();
    if (!path.includes(this.list) && !path.includes(this.button)) this.close(false);
  };

  constructor(button: HTMLButtonElement, list: HTMLElement, boundary: () => Element | null) {
    this.button = button;
    this.list = list;
    this.#boundary = boundary;
    list.hidden = true;
    button.setAttribute("aria-expanded", "false");
    button.addEventListener("click", () => (this.shown ? this.close(true) : this.open("first")));
    list.addEventListener("focusout", (e) => {
      const to = (e as FocusEvent).relatedTarget as Node | null;
      if (to && !list.contains(to) && to !== button) this.close(false);
    });
  }

  get shown(): boolean {
    return !this.list.hidden;
  }

  /** What the list stands at. */
  protected get anchor(): ReferenceElement {
    return this.button;
  }

  /** Gives the focus back to where it was before the list opened. */
  protected giveBack(): void {
    this.button.focus();
  }

  /** Shown, its first or last entry lit. */
  open(at: "first" | "last"): void {
    if (!this.shown) {
      this.fill();
      this.list.hidden = false;
      this.button.setAttribute("aria-expanded", "true");
      this.#stop = place(this.anchor, this.list, this.#boundary());
      document.addEventListener("pointerdown", this.#outside, true);
    }
    this.focusIn(at);
  }

  /** Put away; the focus back on the button where `focus`, before the button stops saying its list
   * is open: a button shown only while it has the focus, or its list is open, stays shown. */
  close(focus: boolean): void {
    if (!this.shown) return;
    if (focus) this.giveBack();
    this.list.hidden = true;
    this.button.setAttribute("aria-expanded", "false");
    this.#stop?.();
    this.#stop = null;
    document.removeEventListener("pointerdown", this.#outside, true);
    this.onShut();
  }

  protected abstract fill(): void;
  protected abstract focusIn(at: "first" | "last"): void;

  /** The keys on the button: the arrows open the list, and Escape closes it, as where every
   * entry of a menu is disabled and the focus stays on the button. */
  protected buttonKeys(e: KeyboardEvent): void {
    if (e.key === "Escape" && this.shown) {
      e.preventDefault();
      this.close(true);
      return;
    }
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    this.open(e.key === "ArrowDown" ? "first" : "last");
  }
}

/** The button of a ⋯ menu, its words "⋯" and its name `name`, "More for the List" say, with
 * `part` naming its place. */
export class Menu extends Popover {
  readonly #items: () => readonly MenuItem[];
  readonly #of: () => string | Name | null;
  #entries: HTMLElement[] = [];
  readonly #runs = new Map<HTMLElement, () => void>();

  /** `place` names the surface it is on ("corner", "selected", ...): the button's and the list's
   * parts carry it. `of` is what its entries are about, over them. */
  constructor(place: string, name: string, items: () => readonly MenuItem[], boundary: () => Element | null, of: () => string | Name | null = () => null) {
    const button = el("button", "menu-button", "⋯");
    button.type = "button";
    button.setAttribute("part", `button menu-button ${place}-menu-button`);
    button.setAttribute("aria-label", name);
    button.setAttribute("aria-haspopup", "menu");
    const list = el("div", "menu-list");
    list.setAttribute("role", "menu");
    list.setAttribute("part", `menu ${place}-menu`);
    list.setAttribute("aria-label", name);
    super(button, list, boundary);
    this.#items = items;
    this.#of = of;
    button.addEventListener("keydown", (e) => this.buttonKeys(e));
    list.addEventListener("keydown", (e) => this.#keys(e));
  }

  protected fill(): void {
    this.#runs.clear();
    const items = this.#items();
    this.#entries = items.map((item) => {
      const e = el("div", null);
      const tick = item.ticked === undefined ? null : Object.assign(el("input", null), { type: "checkbox", checked: item.ticked, tabIndex: -1, ariaHidden: "true" });
      e.setAttribute("role", tick ? "menuitemcheckbox" : "menuitem");
      e.tabIndex = -1;
      e.append(el("span", "label", item.label));
      if (item.says !== undefined) e.append(el("span", "says", item.says));
      if (tick) {
        e.append(tick);
        e.ariaChecked = String(tick.checked);
      }
      if (item.disabled && item.why) e.append(el("span", "why", item.why));
      else if (item.keys) {
        const k = el("span", "keys", item.shows ?? item.keys);
        k.setAttribute("aria-hidden", "true");
        e.append(k);
        e.setAttribute("aria-keyshortcuts", item.keys);
      } else if (item.gesture) e.append(el("span", "keys", item.gesture));
      if (item.disabled) e.setAttribute("aria-disabled", "true");
      if (item.title) e.title = item.title;
      sayWhole(e, item.label, item.whole);
      item.made?.(e);
      const run = () => {
        if (item.disabled) return;
        if (tick) e.ariaChecked = String((tick.checked = !tick.checked));
        else this.close(true);
        item.run();
      };
      e.addEventListener("click", run);
      e.addEventListener("pointermove", () => e.focus({ preventScroll: true }));
      e.addEventListener("focus", () => this.#light(e));
      this.#runs.set(e, run);
      return e;
    });
    const of = this.#of();
    const head = (of: string | Name) => {
      const { shown, whole } = named(of);
      const h = el("div", "of", shown);
      h.title = whole;
      h.setAttribute("aria-hidden", "true");
      return h;
    };
    this.list.replaceChildren(...(of === null ? [] : [head(of)]), ...this.#entries.flatMap((e, i) => (items[i].of === undefined ? [e] : [head(items[i].of), e])));
    if (of !== null) this.list.setAttribute("aria-label", named(of).whole);
  }

  /** Its entries as they are now, where it's open: the one that has the focus keeps it. */
  update(): void {
    if (!this.shown) return;
    const at = this.#entries.findIndex((e) => e.classList.contains("lit"));
    this.fill();
    this.#entries[at]?.focus({ preventScroll: true });
  }

  protected focusIn(at: "first" | "last"): void {
    const live = this.#entries.filter((e) => e.getAttribute("aria-disabled") !== "true");
    (at === "first" ? live[0] : live.at(-1))?.focus();
  }

  #light(e: HTMLElement): void {
    for (const x of this.#entries) x.classList.toggle("lit", x === e);
  }

  #keys(e: KeyboardEvent): void {
    const live = this.#entries.filter((x) => x.getAttribute("aria-disabled") !== "true");
    const at = live.indexOf(e.target as HTMLElement);
    const go = (i: number) => live[(i + live.length) % live.length]?.focus();
    if (e.key === "ArrowDown") go(at + 1);
    else if (e.key === "ArrowUp") go(at - 1);
    else if (e.key === "Home") go(0);
    else if (e.key === "End") go(live.length - 1);
    else if (e.key === "Enter" || e.key === " ") this.#runs.get(e.target as HTMLElement)?.();
    else if (e.key === "Escape") this.close(true);
    else if (e.key === "Tab") return this.close(false);
    else return;
    // Acted on: prevented, so a page's and the view's own keys leave it be. Never stopped, so a
    // page's handlers still see it.
    e.preventDefault();
  }
}

/** The menu a right click opens on what is under it, a menu's key on what has the focus, or a long
 * press. It names what it is of over its entries. */
export class ContextMenu extends Menu {
  #at: Point = { x: 0, y: 0 };
  #back: () => void = () => {};
  readonly #given: { of: string | Name; items: readonly MenuItem[] };

  constructor(name: string, boundary: () => Element | null) {
    const given = { of: name as string | Name, items: [] as readonly MenuItem[] };
    super("context", name, () => given.items, boundary, () => given.of);
    this.#given = given;
    // Another right click is on what lies under it, or on the page, not on its entries.
    this.list.addEventListener("contextmenu", (e) => e.preventDefault());
  }

  protected override get anchor(): ReferenceElement {
    const { x, y } = this.#at;
    const { button } = this;
    return { getBoundingClientRect: () => new DOMRect(x, y, 0, 0), ...(button.isConnected && { contextElement: button }) };
  }

  protected override giveBack(): void {
    this.#back();
  }

  /** Opens at a point on screen, over `items` of what `of` names, `back` giving the focus back. */
  openAt(at: Point, of: string | Name, items: readonly MenuItem[], back: () => void): void {
    this.close(false);
    [this.#at, this.#back] = [at, back];
    Object.assign(this.#given, { of, items });
    this.open("first");
  }
}

/** How long a finger rests before it asks for a menu, ms, and how far it may move meanwhile. */
const LONG_PRESS_MS = 500;
const LONG_PRESS_PX = 8;

/** Where a menu asked for by a key opens: at `el`. */
export function placeAt(el: Element): Point {
  const r = el.getBoundingClientRect();
  return { x: r.left + 12, y: r.bottom };
}

/** Has the finger on `on` do nothing as it lifts, where that would press what is under it and take the
 * focus from the menu. */
function letLift(on: HTMLElement): void {
  const lifted = new AbortController();
  const { signal } = lifted;
  on.addEventListener("touchend", (e) => {
    e.preventDefault();
    lifted.abort();
  }, { signal });
  on.addEventListener("touchcancel", () => lifted.abort(), { signal });
}

/** What a menu has opened of, where one part that asks for its own lies in another. */
const answered = new WeakSet<Event>();

/** Has a right click, the menu's key and a long press on `on` ask for its menu, `ask` told where on
 * screen that was, null for the key. `ask` says whether there is one: where not, the browser's own
 * opens. */
export function asksForMenu(on: HTMLElement, ask: (at: Point | null, e: Event) => boolean): void {
  let pressed: { readonly id: number; readonly x: number; readonly y: number; readonly timer: ReturnType<typeof setTimeout> } | null = null;
  // Where the browser asks for one after a long press too, one menu is enough.
  let asked = -Infinity;
  const drop = () => {
    if (pressed) clearTimeout(pressed.timer);
    pressed = null;
  };
  on.addEventListener("contextmenu", (e) => {
    drop();
    if (answered.has(e)) return;
    if (performance.now() - asked < LONG_PRESS_MS) return e.preventDefault();
    // A key's comes with the place of what has the focus, and with no button pressed.
    if (!ask(e.button === 2 ? { x: e.clientX, y: e.clientY } : null, e)) return;
    answered.add(e);
    e.preventDefault();
  });
  on.addEventListener("pointerdown", (e) => {
    drop();
    if (e.pointerType !== "touch" || !e.isPrimary) return;
    const { clientX: x, clientY: y } = e;
    const timer = setTimeout(() => {
      pressed = null;
      if (answered.has(e) || !ask({ x, y }, e)) return;
      answered.add(e);
      asked = performance.now();
      letLift(on);
    }, LONG_PRESS_MS);
    pressed = { id: e.pointerId, x, y, timer };
  });
  on.addEventListener("pointermove", (e) => {
    if (pressed?.id === e.pointerId && Math.hypot(e.clientX - pressed.x, e.clientY - pressed.y) > LONG_PRESS_PX) drop();
  });
  for (const type of ["pointerup", "pointercancel", "pointerleave"] as const) on.addEventListener(type, drop);
}
