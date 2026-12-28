// A view's two kinds of list over the page: a menu of actions behind a ⋯ button, and a list of
// choices filtered as the reader types behind a button that names what is chosen. Each opens and
// closes from its button, and the button keeps its place. Each is placed inside the view, on the
// side of its button with room, so the view's edge never cuts it. A menu of what a right click is on
// has no button: it opens at the pointer. The keys are a menu's: the
// arrows move, Enter takes, Escape closes and gives the focus back to the button.

import { autoUpdate, computePosition, flip, offset, shift, type ReferenceElement } from "@floating-ui/dom";
import { el, held } from "./dom.ts";

/** A place on screen. */
export interface Point {
  readonly x: number;
  readonly y: number;
}

/** An action in a menu, with the key that does the same where one does, by its name as
 * `aria-keyshortcuts` takes it ("ArrowUp") and as the menu shows it ("↑"), or the gesture. */
export interface MenuItem {
  readonly label: string;
  readonly keys?: string;
  readonly shows?: string;
  readonly gesture?: string;
  readonly disabled?: boolean;
  /** Beside one that is disabled, in place of its key or gesture: what to do first, or why. */
  readonly why?: string;
  /** Said on hover: more of what it does. */
  readonly title?: string;
  run(): void;
}

/** A choice in a filtered list: its words, the characters of them the filter matched, words
 * beside it, and, in a list of several choices at once, whether it is chosen. */
export interface Choice {
  readonly id: string;
  readonly label: string;
  readonly matched?: readonly number[];
  readonly hint?: string;
  readonly checked?: boolean;
}

export const MENU_CSS = `
.menu-list { position: fixed; z-index: 4; display: grid; min-width: 12em; max-width: min(28em, 90vw); box-sizing: border-box;
  padding: 4px; background: var(--raised, Canvas); border: 1px solid var(--hair, GrayText); border-radius: 6px;
  font-size: 13px; line-height: 18px; color: var(--ink, CanvasText); }
.menu-list[hidden] { display: none; }
/* A filtered list as wide whatever it holds, so the choices coming or going as the reader types
   never widen it and move it. */
.menu-list.picker { width: min(24em, calc(100vw - 16px)); max-width: none; }
.menu-list [role=menuitem], .menu-list [role=option] { display: flex; justify-content: space-between; align-items: baseline; gap: 18px;
  padding: 3px 8px; border-radius: 4px; cursor: pointer; white-space: nowrap; }
.menu-list [role=menuitem][aria-disabled=true] { cursor: default; }
.menu-list [role=menuitem][aria-disabled=true] > :not(.why) { opacity: .45; }
.menu-list .lit { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.menu-list .keys, .menu-list .why, .menu-list .aside { color: var(--ink-2, GrayText); }
.menu-list .label { flex: 1 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.menu-list .matched { font-weight: 600; }
.menu-list .tick { flex: none; width: 1em; margin-right: -12px; }
.menu-list input { font: inherit; margin: 2px 2px 6px; padding: 3px 6px; min-width: 0;
  border: 1px solid var(--rule, GrayText); border-radius: 4px; background: var(--page, Canvas); color: inherit; }
.menu-list input:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 0; }
.menu-list .options { display: grid; max-height: 18em; overflow-y: auto; }
.menu-list .none { padding: 3px 8px; color: var(--ink-2, GrayText); }
.menu-list .of { padding: 3px 8px 5px; max-width: 26em; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
.menu-button { min-width: 30px; letter-spacing: 1px; }
button.picker-button .held { display: inline-grid; justify-items: start; }
button.picker-button .held > span { grid-area: 1 / 1; }
button.picker-button .held > .widest { visibility: hidden; }
`;

/** Where a list opens: under its button, or over it where under has no room, inside `boundary`.
 * Unseen until first placed, so it never shows where it would jump from. */
function place(button: ReferenceElement, list: HTMLElement, boundary: Element | null): () => void {
  list.style.opacity = "0";
  const at = () =>
    void computePosition(button, list, {
      strategy: "fixed",
      placement: "bottom-start",
      middleware: [offset(4), flip(boundary ? { boundary, padding: 4 } : {}), shift(boundary ? { boundary, padding: 4 } : {})],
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
  #entries: HTMLElement[] = [];
  readonly #runs = new Map<HTMLElement, () => void>();

  /** `place` names the surface it is on ("toolbar", "selected", ...): the button's and the list's
   * parts carry it. */
  constructor(place: string, name: string, items: () => readonly MenuItem[], boundary: () => Element | null) {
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
    button.addEventListener("keydown", (e) => this.buttonKeys(e));
    list.addEventListener("keydown", (e) => this.#keys(e));
  }

  protected fill(): void {
    this.#runs.clear();
    this.#entries = this.#items().map((item) => {
      const e = el("div", null);
      e.setAttribute("role", "menuitem");
      e.tabIndex = -1;
      e.append(el("span", "label", item.label));
      if (item.disabled && item.why) e.append(el("span", "why", item.why));
      else if (item.keys) {
        const k = el("span", "keys", item.shows ?? item.keys);
        k.setAttribute("aria-hidden", "true");
        e.append(k);
        e.setAttribute("aria-keyshortcuts", item.keys);
      } else if (item.gesture) e.append(el("span", "keys", item.gesture));
      if (item.disabled) e.setAttribute("aria-disabled", "true");
      if (item.title) e.title = item.title;
      const run = () => {
        if (item.disabled) return;
        this.close(true);
        item.run();
      };
      e.addEventListener("click", run);
      e.addEventListener("pointermove", () => e.focus({ preventScroll: true }));
      e.addEventListener("focus", () => this.#light(e));
      this.#runs.set(e, run);
      return e;
    });
    this.list.replaceChildren(...this.#entries);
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
  readonly #given: { items: readonly MenuItem[] };

  constructor(name: string, boundary: () => Element | null) {
    const given = { items: [] as readonly MenuItem[] };
    super("context", name, () => given.items, boundary);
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
  openAt(at: Point, of: string, items: readonly MenuItem[], back: () => void): void {
    this.close(false);
    [this.#at, this.#back, this.#given.items] = [at, back, items];
    this.open("first");
    const head = el("div", "of", of);
    head.title = of;
    head.setAttribute("aria-hidden", "true");
    this.list.prepend(head);
    this.list.setAttribute("aria-label", of);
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
    if (performance.now() - asked < LONG_PRESS_MS) return e.preventDefault();
    // A key's comes with the place of what has the focus, and with no button pressed.
    if (ask(e.button === 2 ? { x: e.clientX, y: e.clientY } : null, e)) e.preventDefault();
  });
  on.addEventListener("pointerdown", (e) => {
    drop();
    if (e.pointerType !== "touch" || !e.isPrimary) return;
    const { clientX: x, clientY: y } = e;
    const timer = setTimeout(() => {
      pressed = null;
      if (ask({ x, y }, e)) asked = performance.now();
    }, LONG_PRESS_MS);
    pressed = { id: e.pointerId, x, y, timer };
  });
  on.addEventListener("pointermove", (e) => {
    if (pressed?.id === e.pointerId && Math.hypot(e.clientX - pressed.x, e.clientY - pressed.y) > LONG_PRESS_PX) drop();
  });
  for (const type of ["pointerup", "pointercancel", "pointerleave"] as const) on.addEventListener(type, drop);
}

/**
 * A button naming what is chosen, that opens a list of choices filtered as the reader types.
 * `choices` gives them for what is typed, best first; it may answer later, as a worker does.
 * With `multi`, a choice taken is ticked or not and the list stays; else taking one closes it.
 */
export class Picker extends Popover {
  readonly #choices: (typed: string) => readonly Choice[] | Promise<readonly Choice[]>;
  readonly #take: (c: Choice) => void;
  readonly #multi: boolean;
  readonly #field: HTMLInputElement;
  readonly #options: HTMLElement;
  #shown: readonly Choice[] = [];
  #lit = 0;
  #asked = 0;
  /** Settles once the choices shown are those for what is typed. */
  #filtering: Promise<void> = Promise.resolve();

  constructor(
    place: string,
    name: string,
    choices: (typed: string) => readonly Choice[] | Promise<readonly Choice[]>,
    take: (c: Choice) => void,
    boundary: () => Element | null,
    multi = false,
  ) {
    const button = el("button", "picker-button");
    button.type = "button";
    button.setAttribute("part", `button picker-button ${place}-picker-button`);
    button.setAttribute("aria-haspopup", "listbox");
    const list = el("div", "menu-list picker");
    list.setAttribute("part", `picker ${place}-picker`);
    super(button, list, boundary);
    this.#choices = choices;
    this.#take = take;
    this.#multi = multi;
    this.#field = el("input", null);
    this.#field.type = "text";
    this.#field.setAttribute("aria-label", name);
    this.#field.setAttribute("role", "combobox");
    this.#field.setAttribute("aria-autocomplete", "list");
    this.#field.spellcheck = false;
    this.#options = el("div", "options");
    this.#options.setAttribute("role", "listbox");
    this.#options.setAttribute("aria-label", name);
    if (multi) this.#options.setAttribute("aria-multiselectable", "true");
    this.#options.id = `${place}-picker-options`;
    this.#field.setAttribute("aria-controls", this.#options.id);
    list.append(this.#field, this.#options);
    button.addEventListener("keydown", (e) => this.buttonKeys(e));
    this.#field.addEventListener("input", () => this.#filter());
    this.#field.addEventListener("keydown", (e) => this.#keys(e));
  }

  /** The button's words: what is chosen, set as wide as the widest of `forms` where given, so
   * the button holds its width as they change. */
  say(t: string, forms: readonly string[] = []): void {
    const words = (w: string) => `${w} ▾`;
    if (forms.length === 0) {
      this.button.textContent = words(t);
      return;
    }
    this.button.replaceChildren(held(words(t), forms.map(words)));
  }

  /** The choices shown again, as after a choice taken with `multi`. */
  refresh(): void {
    if (this.shown) this.#filter();
  }

  protected fill(): void {
    this.#field.value = "";
    this.#filter();
  }

  protected focusIn(): void {
    this.#field.focus();
  }

  #filter(): void {
    this.#filtering = this.#ask(++this.#asked);
  }

  async #ask(asked: number): Promise<void> {
    const got = await this.#choices(this.#field.value);
    if (asked !== this.#asked) return;
    this.#shown = got;
    this.#lit = Math.min(this.#lit, Math.max(0, got.length - 1));
    if (!this.#multi) this.#lit = 0;
    this.#draw();
  }

  #draw(): void {
    const rows = this.#shown.map((c, i) => {
      const o = el("div", null);
      o.setAttribute("role", "option");
      o.id = `${this.#options.id}-${i}`;
      if (this.#multi) o.setAttribute("aria-selected", String(!!c.checked));
      if (this.#multi) o.append(el("span", "tick", c.checked ? "✓" : ""));
      const label = el("span", "label");
      const hit = new Set(c.matched ?? []);
      [...c.label].forEach((ch, k) => label.append(hit.has(k) ? el("span", "matched", ch) : ch));
      o.append(label);
      if (c.hint) o.append(el("span", "aside", c.hint));
      o.addEventListener("pointerdown", (e) => e.preventDefault());
      o.addEventListener("click", () => this.#pick(i));
      o.addEventListener("pointermove", () => this.#light(i));
      return o;
    });
    this.#options.replaceChildren(...(rows.length > 0 ? rows : [el("div", "none", "Nothing matches")]));
    this.#light(this.#lit);
  }

  /** Choice `i` lit, and brought into the list's sight: the list's own scroll, never the page's,
   * so nothing moves under a pointer that lit it. */
  #light(i: number): void {
    this.#lit = i;
    const rows = [...this.#options.querySelectorAll<HTMLElement>("[role=option]")];
    rows.forEach((r, k) => r.classList.toggle("lit", k === i));
    const lit = rows[i];
    if (!lit) {
      this.#field.removeAttribute("aria-activedescendant");
      return;
    }
    this.#field.setAttribute("aria-activedescendant", lit.id);
    const box = this.#options;
    const top = lit.offsetTop - box.offsetTop;
    if (top < box.scrollTop) box.scrollTop = top;
    else if (top + lit.offsetHeight > box.scrollTop + box.clientHeight) box.scrollTop = top + lit.offsetHeight - box.clientHeight;
  }

  #pick(i: number): void {
    const c = this.#shown[i];
    if (!c) return;
    this.#lit = i;
    if (!this.#multi) this.close(true);
    this.#take(c);
    if (this.#multi) this.refresh();
  }

  /** Takes the choice lit for what is typed, once the filter has answered for it, though the list
   * closed meanwhile. */
  async #enter(): Promise<void> {
    const asked = this.#asked;
    await this.#filtering;
    if (asked === this.#asked) this.#pick(this.#lit);
  }

  #keys(e: KeyboardEvent): void {
    const n = this.#shown.length;
    if (e.key === "ArrowDown" && n > 0) this.#light((this.#lit + 1) % n);
    else if (e.key === "ArrowUp" && n > 0) this.#light((this.#lit + n - 1) % n);
    else if (e.key === "Enter") void this.#enter();
    else if (e.key === "Escape") this.close(true);
    else if (e.key === "Tab") return this.close(false);
    else return;
    // Acted on: prevented, so a page's and the view's own keys leave it be. Never stopped, so a
    // page's handlers still see it.
    e.preventDefault();
  }
}
