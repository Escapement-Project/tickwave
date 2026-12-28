// The shelf over a view's foot: the list the foot opened at its left and the item or the note
// selected at its right, side by side where the view is wide enough and else one at a time. It
// stands in the view's own column, so the rows give it their room and stay where they stood.

import type { ItemAt, Selected } from "../decode/protocol.ts";
import type { ViewDecode } from "../decode/tracks.ts";
import { sameKey } from "../render/decoded.ts";
import { DRAG_PX } from "./base.ts";
import type { Beside } from "./beside.ts";
import { Details, DETAILS_CSS, type DetailsHost, type NoteShown } from "./details.ts";
import { el } from "./dom.ts";
import { Foot, FOOT_CSS, type Entry } from "./foot.ts";
import { decoderIcon, ICON_CSS } from "./icons.ts";
import { List, LIST_CSS } from "./list.ts";
import { DecoderList, ErrorsList, FindList, MarksList, NotesList, type AnyList, type ListsHost } from "./lists.ts";
import { MANY_CSS } from "./many.ts";
import { halted } from "./pass-line.ts";

/** The view's width from which the list and what is selected stand side by side, CSS pixels. */
const WIDE = 900;
/** The least height the reader can drag it to, and how far under that a drag shuts it. */
const LEAST = 180;
const SHUT_UNDER = 70;
/** How much of it a reader needs on screen to see what it says. */
const SEEN = 90;
/** What an arrow key moves its edge by. */
const STEP = 27;

/** What the shelf asks of its view, besides what its list and its details do. */
export interface ShelfHost extends Omit<ListsHost, "changed">, Omit<DetailsHost, "analysis" | "shut" | "toList"> {
  /** The recording's length as a time reads, at its finest step. */
  widestTime(): string | null;
  /** The recording, for what stands beside each of the list's rows. */
  beside(): Beside | null;
  /** The entry for the readout, by what is set: null while nothing is. */
  marksName(): string | null;
  /** Whether a reader can write notes here, so the foot counts them before there are any. */
  mayWrite(): boolean;
  /** Whether more notes than those read may be in the recording. */
  partial(): boolean;
  /** Nothing is selected any more, neither an item nor a note. */
  letGo(): void;
  /** Makes the change `make` to what stands over the foot: the rows stay where they are, and
   * `pressed`, where it is one, under the pointer. */
  changing(make: () => void, pressed: HTMLElement | null): void;
  /** Its height changed. */
  sized(): void;
  /** What its list lists changed: the marks over the recording follow. */
  marked(): void;
  /** The readout came into sight. */
  readoutShown(): void;
}

export const SHELF_CSS = `
.shelf { position: relative; flex: none; display: flex; box-sizing: border-box; min-width: 0; background: var(--page, Canvas); color: var(--ink, CanvasText);
  border-top: 1px solid var(--rule, GrayText); animation: shelf-rise .16s ease-out; }
.shelf[hidden], .shelf > [hidden] { display: none; }
@keyframes shelf-rise { from { transform: translateY(24px); opacity: 0; } }
@media (prefers-reduced-motion: reduce) { .shelf { animation: none; } }
.shelf > .list, .shelf > .details { flex: 1 1 0; }
.shelf.both > .list { flex: none; width: clamp(600px, 47%, 900px); }
.shelf.both.marks > .list { width: clamp(660px, 52%, 960px); }
.shelf.both > .details { border-left: 1px solid var(--hair, GrayText); }
.shelf > .pull { position: absolute; left: 50%; top: -6px; width: 80px; height: 11px; margin-left: -40px; z-index: 3; cursor: ns-resize; touch-action: none; }
.shelf > .pull::after { content: ""; position: absolute; left: 22px; right: 22px; top: 4px; height: 3px; border-radius: 2px; background: var(--rule, GrayText); }
.shelf > .pull:hover::after, .shelf > .pull:focus-visible::after { background: var(--ink, CanvasText); }
.shelf > .pull:focus-visible { outline-offset: -1px; }
.in-article > .foot { height: 38px; }
.narrow > .shelf { border-radius: 14px 14px 0 0; padding-top: 14px; }
.narrow > .shelf > .pull { top: 0; height: 24px; width: 140px; margin-left: -70px; }
.narrow > .shelf > .pull::after { left: 48px; right: 48px; top: 6px; height: 4px; }
@media print { .shelf { display: none; } }
${FOOT_CSS}${ICON_CSS}${LIST_CSS}${DETAILS_CSS}${MANY_CSS}`;

export class Shelf {
  readonly el = el("div", "shelf");
  readonly foot: Foot;
  readonly #host: ShelfHost;
  readonly #list: List;
  readonly #details: Details;
  readonly #pull = el("div", "pull");
  readonly #lists: ListsHost;
  readonly #readout: HTMLElement;
  /** What each list lists, kept as the reader left it while the recording is shown. */
  readonly #sources = new Map<string, AnyList>();
  /** The list open, by its entry in the foot. */
  #open: string | null = null;
  #detailed = false;
  /** Where there is room for one of them alone, whether that is what is selected. */
  #front: "list" | "details" = "list";
  #wide = true;
  /** The view's width, and its height where its page gives it one. */
  #view: readonly [number, number | null] = [0, null];
  /** The height the reader dragged it to; the tallest it has stood since it opened, in a view this
   * size. */
  #set: number | null = null;
  #tall = 0;
  /** What it may take: by itself, and at a drag. */
  #most = 0;
  #room = 0;
  /** An ask for the foot's counts is under way, and one more is wanted. */
  #asking = false;
  #askAgain = false;
  /** What the foot was last asked for. */
  #asks = "";
  /** What the foot shows. */
  #entered: readonly Entry[] = [];
  /** Whether only a part of the notes was read when the foot first counted them. */
  #parted = false;

  constructor(host: ShelfHost, readout: HTMLElement) {
    this.#host = host;
    this.#readout = readout;
    this.#lists = {
      ...host,
      go: (at) => this.#go(at),
      goToNote: (id) => host.goToNote(id),
      changed: () => this.#list.reload(true),
    };
    this.foot = new Foot((key) => this.press(key));
    this.#list = new List({
      window: () => host.window(),
      widestTime: () => host.widestTime(),
      beside: () => host.beside(),
      time: (ticks) => host.time(ticks),
      back: () => host.back(),
      shut: () => this.shutList(),
      copy: (text) => host.copy(text),
      marked: () => host.marked(),
      fail: (e) => host.fail(e),
    });
    this.#details = new Details({
      ...host,
      go: (at) => host.go(at),
      analysis: (k) => {
        const a = host.decode()?.analyses?.analyses[k];
        return a ? { icon: decoderIcon(a.decoder, a.reads !== null), name: a.label } : { icon: "stack", name: "" };
      },
      shut: () => this.shutDetails(),
      toList: () => {
        this.#front = "list";
        this.#stand(null);
        this.#list.focus();
      },
    });
    this.el.id = "shelf";
    this.el.setAttribute("part", "shelf");
    this.el.hidden = true;
    this.el.append(this.#pull, this.#list.el, this.#details.el);
    this.#listenPull();
    this.#details.el.addEventListener("keydown", (e) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      e.preventDefault();
      host.back();
    });
    new ResizeObserver(() => host.sized()).observe(this.el);
  }

  // What stands in it ----------------------------------------------------------------------------

  get shown(): boolean {
    return !this.el.hidden;
  }

  get detailed(): boolean {
    return this.#detailed;
  }

  get noted(): boolean {
    return this.#details.noted;
  }

  /** The list open, by its key. */
  get listed(): string | null {
    return this.#open;
  }

  /** Where the open list's rows start. */
  get starts(): ArrayLike<number> | null {
    return this.#list.starts;
  }

  /** Its upper edge on screen; while it still rises, where that comes to stand. */
  get top(): number {
    return this.foot.el.getBoundingClientRect().top - this.height;
  }

  /** Whether it lies under the screen's foot, or nearly all of it. */
  get below(): boolean {
    return this.shown && this.top + SEEN > (window.visualViewport?.height ?? window.innerHeight);
  }

  /** Whether the reader sees note `id` in it. */
  showsNote(id: string): boolean {
    return this.#detailed && !this.#details.el.hidden && this.#details.shows(id);
  }

  /** An entry of the foot was pressed: its list opens, or shuts where it is the one in sight. */
  press(key: string): void {
    const inSight = this.#open === key && !this.#list.el.hidden;
    if (inSight) this.shutList(this.foot.button(key));
    else this.openList(key, this.foot.button(key));
  }

  openList(key: string, pressed: HTMLElement | null = null): void {
    const source = this.#sourceOf(key);
    if (!source) return;
    this.#open = key;
    this.#front = "list";
    this.#stand(pressed, () => this.#list.open(source));
    if (key === "marks") this.#host.readoutShown();
    if (key === "find") this.#list.focus();
    this.foots();
  }

  shutList(pressed: HTMLElement | null = null): void {
    const key = this.#open;
    if (key === null) return;
    const focused = this.el.contains((this.el.getRootNode() as ShadowRoot).activeElement);
    this.#open = null;
    this.#front = "details";
    this.#stand(pressed, () => this.#list.open(null));
    this.foots();
    if (focused) (this.foot.button(key) ?? this.foot.el.querySelector("button"))?.focus({ preventScroll: true });
  }

  /** Opens `/`: the find, the caret in its field. */
  find(): void {
    if (this.#open !== "find" || this.#list.el.hidden) this.openList("find");
    this.#list.focus();
    this.#list.source?.field?.select();
  }

  #sourceOf(key: string): AnyList | null {
    const had = this.#sources.get(key);
    if (had) return had;
    const h = this.#lists;
    const id = /^decoder (.*)$/s.exec(key)?.[1];
    const made = key === "find" ? new FindList(h)
      : key === "errors" ? new ErrorsList(h)
      : key === "notes" ? new NotesList(h)
      : key === "marks" ? new MarksList(h, this.#readout)
      : id !== undefined ? new DecoderList(h, id)
      : null;
    if (made) this.#sources.set(key, made);
    return made;
  }

  /** Takes the plot to an item from the list: where that is the one selected already, what it is
   * comes back in front. */
  #go(at: ItemAt): void {
    const s = this.#host.selected();
    if (this.#detailed && s && s.analysis === at.analysis && sameKey(s.key, at.key)) {
      this.#front = "details";
      this.#stand(null);
    }
    this.#host.go(at);
  }

  /** The item selected, in full, or why there is none: either opens the details. With `instead`, the
   * item comes in place of the note shown. */
  setSelected(s: Selected | null, why: string | null = null, instead = false): void {
    const d = this.#details;
    const another = s !== null && s.citation !== d.citation;
    if (instead) d.setNote(null);
    d.setSelected(s, why);
    if (s !== null || why !== null) {
      if (another || instead || why !== null) this.#front = "details";
      this.#detailed = true;
    } else this.#detailed &&= d.full;
    this.#stand(null);
    this.#list.selectionMoved();
  }

  /** The note shown on the plot, which stands in the selected item's place, or none. */
  setNote(n: NoteShown | null): void {
    this.#details.setNote(n);
    this.#detailed &&= this.#details.full;
    this.#stand(null);
    this.#details.steps();
    this.#list.selectionMoved();
  }

  /** Opens what is selected, as a press on a note does. */
  openDetails(): void {
    if (!this.#details.full) return;
    this.#detailed = true;
    this.#front = "details";
    this.#stand(null);
  }

  /** Shuts the details: nothing is selected then. */
  shutDetails(): void {
    this.#detailed = false;
    this.#front = "list";
    this.#details.close();
    this.#stand(null, () => this.#host.letGo());
    if (this.#open !== null) this.#list.focus();
    else this.#host.back();
  }

  shut(): void {
    if (this.#open !== null) this.shutList();
    if (this.#detailed) this.shutDetails();
  }

  /** Nothing stands in it, nor will as it did: another recording. */
  reset(): void {
    this.#open = null;
    this.#detailed = false;
    this.#front = "list";
    this.#set = null;
    this.#parted = false;
    this.#details.empty();
    this.#stand(null, () => this.#list.open(null));
    this.#sources.clear();
    this.foot.reset();
    this.foots();
  }

  /** Has the parts stand as the state is: `pressed` is what the reader pressed for it. The focus goes
   * over from a part that gives its place to the other. */
  #stand(pressed: HTMLElement | null, make: () => void = () => {}): void {
    const listed = this.#open !== null;
    const both = this.#wide && listed && this.#detailed;
    const list = listed && (both || !this.#detailed || (!this.#wide && this.#front === "list"));
    const details = this.#detailed && (both || !list);
    const now = [list, details, listed, this.#open === "marks"].join();
    if (now === this.el.dataset.as) {
      make();
      return;
    }
    this.el.dataset.as = now;
    const focused = (this.el.getRootNode() as ShadowRoot).activeElement;
    this.#host.changing(() => {
      this.#list.el.hidden = !list;
      this.#details.el.hidden = !details;
      this.#details.behind = listed && !both;
      this.el.classList.toggle("both", both);
      this.el.classList.toggle("marks", this.#open === "marks");
      this.el.hidden = !list && !details;
      if (this.el.hidden) this.#tall = 0;
      make();
    }, pressed);
    if (details && focused && this.#list.el.contains(focused) && !list) this.#details.el.focus({ preventScroll: true });
    this.foot.show(this.#entries(), list ? this.#open : null);
  }

  // What the decode and the view tell it -----------------------------------------------------------

  /** What the foot says, as the decode and the view are now, and once the decode has counted for the
   * notes and the analyses there are now: what it counts from there on comes with its progress. */
  foots(): void {
    this.#showFoot();
    const d = this.#host.decode();
    if (!d?.bound) return;
    const [notes, mayWrite] = [this.#host.notes().length, this.#host.mayWrite()];
    const asks = `${notes} ${mayWrite}`;
    if (d.foot && d.footStands && asks === this.#asks) return;
    if (this.#asking) {
      this.#askAgain = true;
      return;
    }
    this.#asking = true;
    this.#asks = asks;
    void d.askFoot(notes, mayWrite).catch(() => {}).then(() => {
      this.#asking = false;
      this.#showFoot();
      if (this.#list.source && this.#open?.startsWith("decoder")) this.#list.render();
      if (this.#askAgain) {
        this.#askAgain = false;
        this.foots();
      }
    });
  }

  #showFoot(): void {
    const entries = this.#entries();
    this.foot.show(entries, this.#list.el.hidden ? null : this.#open);
    // What the open list lists is gone: its decoder, or the last one that finds errors.
    const d = this.#host.decode();
    if (this.#open !== null && (!d || (d.foot && d.footStands && !d.binding)) && !entries.some((e) => e.key === this.#open)) this.shutList();
  }

  #entries(): readonly Entry[] {
    // Until the foot is told of the analyses as they are now, it stays as it was.
    const d = this.#host.decode();
    if (!d?.foot || d.footStands) this.#entered = this.#entriesOf(d);
    return this.#entered;
  }

  #entriesOf(d: ViewDecode | null): Entry[] {
    const h = this.#host;
    const notes = h.notes().length;
    const [n, partial] = [notes.toLocaleString("en-US"), h.partial()];
    this.#parted ||= partial;
    const own = { fault: false, done: null };
    const find: Entry = { key: "find", icon: "find", name: "find", count: null, ...own };
    const noted: Entry[] = notes > 0 || h.mayWrite() ? [{ key: "notes", icon: "notes", name: "notes", count: { says: partial ? `${n}+` : n, widest: this.#parted ? `${n}+` : n, grows: false }, ...own }] : [];
    const name = h.marksName();
    const marks: Entry[] = name === null ? [] : [{ key: "marks", icon: "marks", name, count: null, ...own }];
    const foot = d?.foot;
    // The decoders stand before the notes: neither is shown until both are known.
    if (d && !foot && (d.binding || d.bound)) return [find, ...marks];
    if (!d || !foot) return [find, ...noted, ...marks];
    const errors = d.errors;
    const analyses = d.analyses?.analyses ?? [];
    return [
      ...foot.flatMap((f): Entry[] => {
        if (f.opens === "find") return [find];
        if (f.opens === "notes") return noted;
        if (f.opens === "errors") {
          const done = errors && !errors.over ? Math.min(1, errors.at / h.length()) : null;
          return [{ key: "errors", icon: "errors", name: f.name, count: f.count, fault: (errors?.found ?? 0) > 0, done }];
        }
        const a = analyses[f.analysis ?? -1];
        // One that reads text says what it holds in its lines, not how many bytes: but for none.
        const count = f.text && f.count?.says !== "0" ? null : f.count;
        const p = d.progress[f.analysis!];
        return a ? [{ key: `decoder ${a.id}`, icon: decoderIcon(a.decoder, a.reads !== null), name: f.name, count, fault: false, done: p?.done ?? null, stopped: halted(p) }] : [];
      }),
      ...marks,
    ];
  }

  /** The passes and the searches went on. */
  progressed(): void {
    this.foots();
    const s = this.#list.source as AnyList | null;
    if (s?.went()) this.#list.reload();
    // Its last state too, once it has stopped going.
    else if (s) this.#list.render();
  }

  /** The analyses were added, left out or bound afresh: what stands here keeps what it stood for at
   * `place` of its place before, which is null for one left out. */
  tracksChanged(place: (k: number) => number | null): void {
    this.#details.moved(place);
    if (!this.#details.full) this.#detailed = false;
    this.decodeChanged();
    this.#stand(null);
  }

  /** The recipe or the shape changed, or another decode holds the same analyses: what was asked of
   * it is asked again. */
  decodeChanged(): void {
    for (const s of this.#sources.values()) s.stale();
    this.#list.changed();
    this.foots();
  }

  /** The notes read, or their words, are others. */
  notesChanged(): void {
    if (this.#open === "notes") this.#list.reload();
    if (this.#open === "find") {
      this.#sources.get("find")?.stale();
      this.#list.reload();
    }
    this.foots();
  }

  /** The cursors, the selection or the trims changed: the foot has an entry while there are any. */
  marksChanged(): void {
    const name = this.#host.marksName();
    if (name === null && this.#open === "marks") this.shutList();
    const s = this.#sources.get("marks") as MarksList | undefined;
    if (s && name !== null && s.name !== name) {
      s.name = name;
      if (this.#open === "marks") this.#list.render();
    }
    this.#showFoot();
  }

  /** What steps from the item or the note selected can do changed. */
  stepsChanged(): void {
    this.#details.steps();
  }

  /** The plot drew: a list of the window's rows follows it. */
  follow(): void {
    this.#list.follow();
  }

  /** N, or P with -1: the next row of the list open, else the next of the kind selected. */
  step(by: 1 | -1): void {
    void this.#list.step(by).then((stepped) => {
      if (!stepped && this.#detailed) this.#host.step(by > 0 ? "next" : "previous");
    }, (e: unknown) => this.#host.fail(e));
  }

  /** Whether N and P have anything to step through. */
  get steps(): boolean {
    return this.#detailed || (this.#open !== null && this.#list.source?.stand === null);
  }

  // Its height -----------------------------------------------------------------------------------

  /** The view is `width` wide, `height` high where its page says so, and as narrow as a phone where
   * `narrow`. */
  fit(width: number, height: number | null, narrow: boolean): void {
    this.#list.narrow = narrow;
    if (width !== this.#view[0] || height !== this.#view[1]) this.#tall = 0;
    this.#view = [width, height];
    const wide = width >= WIDE;
    if (wide !== this.#wide) {
      this.#wide = wide;
      this.#stand(null);
    }
    this.foot.fit();
  }

  /** Holds it to `share` by itself, and to `room` where the reader drags it; its height then. In a
   * view that stays as it is, one that is open gives up none of its height. */
  limit(share: number, room: number): number {
    const most = Math.max(share, Math.min(this.#tall, room));
    [this.#most, this.#room] = [most, room];
    if (this.el.hidden) return 0;
    const { style } = this.el;
    const set = this.#set === null ? null : Math.round(Math.max(LEAST, Math.min(this.#set, room)));
    style.height = set === null ? "" : `${set}px`;
    style.maxHeight = set === null ? `${Math.round(most)}px` : "";
    // A list that gets shorter as it is narrowed leaves what is under the pointer where it is, and
    // one that grows, as it is used or as the decode goes on, has its room at once.
    const grows = this.#open === "find" || this.#open === "marks" || (this.#open !== null && this.#list.source?.done !== null);
    const least = grows ? most : this.#tall;
    style.minHeight = set === null ? `${Math.min(least, most)}px` : "";
    const height = this.el.offsetHeight;
    if (set === null) this.#tall = Math.max(this.#tall, height);
    this.#pull.setAttribute("aria-valuenow", String(height));
    this.#pull.setAttribute("aria-valuemax", String(Math.round(Math.max(LEAST, room))));
    return height;
  }

  get height(): number {
    return this.el.offsetHeight;
  }

  #drag(to: number | null): void {
    this.#set = to;
    this.limit(this.#most, this.#room);
    this.#host.sized();
  }

  #listenPull(): void {
    const p = this.#pull;
    p.tabIndex = 0;
    p.setAttribute("role", "separator");
    p.setAttribute("aria-orientation", "horizontal");
    p.setAttribute("aria-label", "Height of the shelf");
    p.setAttribute("aria-valuemin", String(LEAST));
    let drag: { readonly id: number; readonly y: number; readonly from: number; moved: boolean; to: number } | null = null;
    p.addEventListener("pointerdown", (e) => {
      if (e.button !== 0) return;
      drag = { id: e.pointerId, y: e.clientY, from: this.height, moved: false, to: this.height };
      p.setPointerCapture(e.pointerId);
    });
    p.addEventListener("pointermove", (e) => {
      if (drag?.id !== e.pointerId || (!drag.moved && Math.abs(e.clientY - drag.y) < DRAG_PX)) return;
      drag.moved = true;
      drag.to = drag.from + drag.y - e.clientY;
      this.#drag(drag.to);
    });
    p.addEventListener("pointerup", (e) => {
      if (drag?.id !== e.pointerId) return;
      const { moved, to } = drag;
      drag = null;
      if (moved && to < LEAST - SHUT_UNDER) {
        this.#set = null;
        this.shut();
      }
    });
    p.addEventListener("pointercancel", () => (drag = null));
    p.addEventListener("dblclick", () => this.#drag(null));
    p.addEventListener("keydown", (e) => {
      const by = e.key === "ArrowUp" ? STEP : e.key === "ArrowDown" ? -STEP : null;
      if (by === null && e.key !== "Enter") return;
      e.preventDefault();
      this.#drag(by === null ? null : Math.max(LEAST, Math.min(this.#room, this.height + by)));
    });
  }
}
