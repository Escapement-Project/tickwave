// The corner at the left of a view's strip: what moves the window, what writes a note, and behind a
// ⋯ what the view itself can do. A page that is the view puts the recording's name and what sends
// it there instead of the ⋯, and has the view's entries in a sheet of its own (`CORNER`).

import type { RecordLine } from "../decode/protocol.ts";
import { icon } from "./icons.ts";
import { Menu, type MenuItem } from "./menu.ts";

/** `view[CORNER](own)` puts the page's own in the view's corner, and gives the page what the view
 * can do; with null it takes them out. The page and the view are built into different modules, so
 * they meet through a registered symbol. Not for pages. */
export const CORNER: unique symbol = Symbol.for("tickwave-view/corner/1");

/** Children of the view that the page puts in its corner, and takes out of the view itself. */
export interface CornerOwn {
  /** At the strip's side. */
  readonly name: HTMLElement;
  /** After the note. */
  readonly send: HTMLElement;
}

/** What the view can do, for a menu or a sheet; null for what it can't with this recording. */
export interface CornerEntries {
  readonly reset: MenuItem | null;
  /** On a phone, whose corner has no room for its button. */
  readonly note: MenuItem | null;
  readonly picture: MenuItem;
  readonly export: MenuItem | null;
  readonly hidden: MenuItem | null;
  readonly settings: MenuItem;
  readonly page: MenuItem;
  readonly keys: MenuItem;
}

export interface CornerView {
  /** As they stand now, a form that one opens giving the focus to `back` once it closes. */
  entries(back: () => HTMLElement): CornerEntries | null;
  /** What the decode record gives of the decoders, where that isn't all. */
  decoded(): RecordLine | null;
  /** How many notes there are, as the foot says it. */
  notes(): string;
  /** What `hand`, the text of the sidecar's file `name`, includes of the files beside it. */
  included(name: string, hand: string): Promise<File[]>;
}

export const CORNER_HTML = `<div class="corner" part="corner">
  <div class="file"></div>
  <div class="acts">
    <div class="moves" role="group" aria-label="Window">
      <button type="button" class="back" part="button" aria-label="Back to what was shown before" title="Back to what was shown before (Backspace)" aria-keyshortcuts="Backspace"></button>
      <button type="button" class="forward" part="button" aria-label="Forward again" title="Forward again (Shift+Backspace)" aria-keyshortcuts="Shift+Backspace"></button>
      <button type="button" class="whole" part="button"></button>
    </div>
    <span class="gap"></span>
    <button type="button" class="note" part="button note-button" aria-pressed="false" aria-label="Write a note" title="Write a note, from A to B where they are set" hidden></button>
  </div>
</div>`;

/** Its two lines stand level with the strip, `--high` tall, and with the room under it. With the names
 * over their rows it is one line over the strip. */
export const CORNER_CSS = `.corner { position: absolute; left: 0; top: var(--bar); bottom: 0; width: var(--column); box-sizing: border-box; display: flex; flex-direction: column; }
.corner .file { flex: none; display: flex; align-items: center; min-width: 0; height: var(--high); box-sizing: border-box; padding: 0 8px; }
.corner .acts { flex: 1 1 0; display: flex; align-items: center; gap: 2px; min-width: 0; padding: 0 8px; }
.corner .gap { flex: 1 1 0; }
.moves { display: flex; gap: 2px; }
.corner button { flex: none; display: inline-flex; align-items: center; justify-content: center; gap: 6px; min-width: 28px; height: 26px; min-height: 0; padding: 0; border: 0; border-radius: 6px;
  background: none; color: var(--ink, CanvasText); }
.corner button:is(:hover, [aria-pressed=true], [aria-expanded=true]) { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.corner button[aria-disabled=true] { opacity: .35; cursor: default; background: none; }
.corner .note { padding: 0 8px 0 6px; font-size: 13px; }
.corner.tight .note { padding: 0; }
.corner.tight .note > span { display: none; }
@media (pointer: coarse) { .corner button { min-width: 34px; height: 34px; } }
.narrow .corner { top: 0; bottom: auto; width: 100%; height: var(--bar); flex-direction: row; align-items: center; }
.narrow .corner .file { flex: 1 1 0; height: 100%; }
.narrow .corner .acts { flex: none; padding-left: 0; }
.narrow .corner :is(.forward, .note) { display: none; }
.narrow .corner button { width: 42px; height: 42px; }
.narrow.in-article .corner button { width: 38px; height: 34px; }
@media print { .corner { display: none; } }
`;

/** The column's width that `Note` needs for its word, CSS px. */
const WORDED = 200;

export interface CornerHost extends CornerView {
  boundary(): Element | null;
  /** Whether a reader can write notes here, whether one is being written, and whether one can be
   * begun now. */
  note(): { readonly may: boolean; readonly on: boolean; readonly can: boolean };
  /** Begins a note, or lets the one being written go. */
  pressNote(): void;
}

export class Corner {
  readonly el: HTMLElement;
  readonly #note: HTMLButtonElement;
  readonly #more: Menu;
  readonly #host: CornerHost;
  #slots: HTMLSlotElement[] = [];
  #own: CornerOwn | null = null;

  constructor(root: ShadowRoot, host: CornerHost) {
    this.#host = host;
    this.el = root.querySelector(".corner")!;
    for (const name of ["back", "forward", "whole"] as const) this.el.querySelector(`.${name}`)!.append(icon(name));
    this.#note = this.el.querySelector(".note")!;
    this.#note.append(icon("addnote"), Object.assign(document.createElement("span"), { textContent: "Note" }));
    this.#note.addEventListener("click", () => this.#note.ariaDisabled !== "true" && host.pressNote());
    this.#more = new Menu("corner", "More for the view", () => {
      const e = host.entries(() => this.#more.button);
      return e ? [e.picture, e.export, e.hidden, e.settings, e.keys].filter((i) => i !== null) : [];
    }, () => host.boundary());
    this.el.querySelector(".acts")!.append(this.#more.button);
    root.append(this.#more.list);
  }

  /** What a page has of it. */
  get view(): CornerView {
    return this.#host;
  }

  /** The page's own in its places, or with null the ⋯. */
  take(own: CornerOwn | null): void {
    for (const s of this.#slots) s.remove();
    this.#own?.name.remove();
    this.#own?.send.remove();
    this.#own = own;
    this.#more.close(false);
    this.#more.button.hidden = own !== null;
    this.#slots = own ? (["name", "send"] as const).map((key) => Object.assign(document.createElement("slot"), { name: `corner-${key}` })) : [];
    if (!own) return;
    const [name, send] = this.#slots;
    [own.name.slot, own.send.slot] = [name.name, send.name];
    this.el.querySelector(".file")!.append(name);
    this.el.querySelector(".acts")!.append(send);
    (this.el.getRootNode() as ShadowRoot).host.append(own.name, own.send);
  }

  /** Has it stand beside a plot `column` px from the view's left, the strip `high` px high and `bar`
   * from the top, or with the names over their rows, on the line `bar` high over the strip. */
  place(column: number, high: number, bar: number): void {
    const { style, classList } = this.el;
    style.setProperty("--column", `${column}px`);
    style.setProperty("--high", `${high}px`);
    style.setProperty("--bar", `${bar}px`);
    classList.toggle("tight", column < WORDED);
  }

  /** Says whether a note is being written, or can be. */
  follow(): void {
    const { may, on, can } = this.#host.note();
    const b = this.#note;
    if (b.hidden === may) b.hidden = !may;
    if (b.ariaPressed !== String(on)) b.ariaPressed = String(on);
    if (b.ariaDisabled !== String(!can)) b.ariaDisabled = String(!can);
  }
}
