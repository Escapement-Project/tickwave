// What the corner at the left of a view's strip (over.ts) has besides what moves the window, where
// the view has the full tools: what writes a note, and behind a ⋯ what the view itself can do. A page that is the view puts the recording's name and what sends
// it there instead of the ⋯, and has the view's entries in a sheet of its own (`CORNER`).

import type { StoredView } from "../annotations.ts";
import type { RecordLine, Values } from "../decode/protocol.ts";
import type { CapturePictures } from "./capture-pictures.ts";
import { el } from "./dom.ts";
import { icon } from "./icons.ts";
import { Menu, type MenuItem } from "./menu.ts";
import type { PageRows } from "./row-setup.ts";
import type { Ticks } from "./showing.ts";
import type { Stand } from "./stands.ts";
import { tr } from "../tr.ts";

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
  /** In what `+ Row` drops down. */
  readonly rows: PageRows;
  /** The view shows other notes than before: the recording's own come after it. */
  noted(): void;
  /** More is decoded: what `stays` says may be otherwise. */
  progressed(): void;
  /** The reader is about to change which rows there are, or where, as `arranged` has them. */
  arranges(): void;
}

/** Which rows there are, and where, whatever the recording's stored view has. */
export interface RowsStand {
  /** The channels hidden by name, and the decoders by id. */
  readonly hidden: readonly string[];
  readonly decoders: readonly string[];
  /** The channels kept at the top. */
  readonly kept: readonly string[];
  /** The order the reader gave the rows, null for their own; and the channels shown, in it. */
  readonly order: readonly string[] | null;
  readonly shown: readonly string[];
}

/** What a reader is to see: a note or a decoder, by its id, or a channel's row, there from one tick to
 * another. */
export type Sight = { readonly note: string } | { readonly decoder: string } | { readonly channel: string; readonly stretch?: Ticks };

/** What the view can do, for a menu or a sheet; null for what it can't with this recording. */
export interface CornerEntries {
  readonly reset: MenuItem | null;
  /** On a phone, whose corner has no room for its button. */
  readonly note: MenuItem | null;
  readonly picture: MenuItem;
  readonly export: MenuItem | null;
  readonly settings: MenuItem;
  readonly page: MenuItem;
  readonly keys: MenuItem;
}

/** How the page's reader has the view work. */
export interface Ways {
  /** What a plain wheel does: zooms as soon as it turns, or scrolls the rows, in the view or with the
   * page, whichever has them. */
  readonly wheel: "zoom" | "scroll";
  readonly values: Values;
  /** Each analog row fits the values in view, or once that is let go has its whole scale. */
  readonly fit: boolean;
  /** How many items of a decoder's list stay decoded at most. */
  readonly listAtMost: number;
}

/** What stays decoded of the list open, or with none open of the longest: about so many `rows` of `all`,
 * those from tick `at[0]` to `at[1]`, of a recording `length` ticks long. `columns` has how many rows
 * start in each of so many equal spans of it. */
export interface Decoded {
  readonly name: string;
  readonly all: number;
  readonly rows: number;
  readonly at: Ticks;
  readonly window: Ticks;
  readonly length: number;
  readonly columns: readonly number[];
}

export interface CornerView {
  /** The view works as `ways` says from here on. */
  works(ways: Ways): void;
  /** What stays decoded under the last `ways`, in so many `columns`; null with nothing decoded. */
  stays(columns: number): Promise<Decoded | null>;
  /** As they stand now, a form that one opens giving the focus to `back` once it closes. */
  entries(back: () => HTMLElement): CornerEntries | null;
  /** What the decode record gives of the decoders, where that isn't all. */
  decoded(): RecordLine | null;
  /** How many notes there are, as the foot says it. */
  notes(): string;
  /** How many of them agents wrote, and whether there can be more, not read yet. */
  agents(): { readonly count: number; readonly more: boolean };
  /** What `hand`, the text of the sidecar's file `name`, includes of the files beside it, or in the
   * recording. */
  included(name: string, hand: string): Promise<File[]>;
  /** The channels shown, in their rows' order, and the window; and how the recording's sidecar has it
   * open. Null until that is read. */
  opens(): { readonly shown: readonly string[]; readonly window: Ticks; readonly stored: StoredView | null } | null;
  /** The decoders without a row, by their ids. */
  hiddenDecoders(): readonly string[];
  /** These alone have none from now on. */
  hideDecoders(ids: readonly string[]): void;
  /** How the reader has it, and the channels shown in their rows' order. */
  stands(): ViewStands | null;
  /** Takes up `to`, from the first it draws where its recording isn't in yet. */
  stand(to: ViewStands): void;
  /** The rows as they are, null before the recording is in; and as they were. */
  arranged(): RowsStand | null;
  arrange(to: RowsStand): void;
  /** Resolves once the view shows the annotations it was given last. */
  landed(): Promise<void>;
  /** Shows `what`, where it's out of sight. */
  see(what: Sight): void;
  /** Says for a while what was taken away, with an Undo beside it; with null, no more. */
  took(said: { readonly text: string; undo(): void } | null): void;
  /** What a decoder is called that has no label of its own; null where the view doesn't know it. */
  decoderName(decoder: string, version: number): string | null;
  readonly pictures: CapturePictures;
  /** Opens the form that makes a digital channel (`PageRows.digital`): on the analog channel `name`, or for
   * one made so, as it was made. */
  digital(name: string): void;
}

export interface ViewStands {
  readonly view: Stand;
  readonly cursors: { readonly a: number | null; readonly b: number | null };
  readonly shown: readonly string[];
}

export const CORNER_CSS = `.corner .file { flex: none; display: flex; align-items: center; min-width: 0; height: var(--high); box-sizing: border-box; padding: 0 8px; }
.corner .note { padding: 0 8px 0 6px; font-size: 13px; }
.corner.tight .note { padding: 0; }
.corner.tight .note > span { display: none; }
@media (pointer: coarse) { .corner.tight .acts :is(.forward, .note) { display: none; } }
.narrow .corner .file { flex: 1 1 0; height: 100%; }
.narrow .corner .file + .acts { flex: none; padding-left: 0; }
.narrow .corner :is(.file + .acts .forward, .note) { display: none; }
`;

export interface CornerHost extends CornerView {
  boundary(): Element | null;
  /** Whether a reader can write notes here, whether one is being written, and whether one can be
   * begun now. */
  note(): { readonly may: boolean; readonly on: boolean; readonly can: boolean };
  /** Begins a note, or lets the one being written go. */
  pressNote(): void;
}

export class Corner {
  readonly #el: HTMLElement;
  readonly #file = el("div", "file");
  readonly #note = el("button", "note");
  readonly #more: Menu;
  readonly #host: CornerHost;
  #slots: HTMLSlotElement[] = [];
  #own: CornerOwn | null = null;

  constructor(root: ShadowRoot, corner: HTMLElement, host: CornerHost) {
    this.#host = host;
    this.#el = corner;
    const said = { type: "button", part: "button note-button", "aria-pressed": "false", "aria-label": tr("Write a note"), title: tr("Write a note, from A to B where they are set") };
    for (const [name, value] of Object.entries(said)) this.#note.setAttribute(name, value);
    this.#note.hidden = true;
    this.#note.append(icon("addnote"), el("span", null, tr("Note")));
    this.#note.addEventListener("click", () => this.#note.ariaDisabled !== "true" && host.pressNote());
    this.#more = new Menu("corner", tr("More for the view"), () => {
      const e = host.entries(() => this.#more.button);
      return e ? [e.picture, e.export, e.settings, e.keys].filter((i) => i !== null) : [];
    }, () => host.boundary());
    corner.prepend(this.#file);
    corner.querySelector(".acts")!.append(this.#note, this.#more.button);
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
    this.#file.append(name);
    this.#el.querySelector(".acts")!.append(send);
    (this.#el.getRootNode() as ShadowRoot).host.append(own.name, own.send);
  }

  noted(): void {
    this.#own?.noted();
  }

  progressed(): void {
    this.#own?.progressed();
  }

  arranges(): void {
    this.#own?.arranges();
  }

  /** Whether its note button is in sight; what the corner has no room for is in the page's sheet. */
  get noting(): boolean {
    return this.#note.checkVisibility();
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
