// The shelf over a view's foot: the list the foot opened at its left and the item or the note
// selected at its right, side by side where the view is wide enough and else one at a time. It
// stands in the view's own column, so the rows give it their room and stay where they stood.

import type { GroupKey, ItemAt, MomentAnswer, Selected } from "../decode/protocol.ts";
import type { ViewDecode } from "../decode/tracks.ts";
import { sameKey } from "../render/decoded.ts";
import { DRAG_PX } from "./base.ts";
import type { Beside } from "./beside.ts";
import { Card, CARD_CSS, type CardHost, type NoteShown } from "./card.ts";
import { el } from "./dom.ts";
import { Foot, FOOT_CSS, type Entry } from "./foot.ts";
import { decoderIcon, ICON_CSS } from "./icons.ts";
import { List, LIST_CSS } from "./list.ts";
import type { NoteSpan } from "./note-moment.ts";
import type { NoteForm } from "./note-form.ts";
import { DecoderList, ErrorsList, FindList, Measures, NotesList, type AnyList, type ListsHost } from "./lists.ts";
import { MEASURE_CSS, type MeasureList } from "./measure-list.ts";
import { PairsList, PAIRS_CSS, type PairsHost, type PairShown } from "./pair-list.ts";
import { SPREAD_CSS } from "./pair-spread.ts";
import { halted } from "./pass-line.ts";

/** The view's width from which the list and what is selected stand side by side, CSS pixels. */
const WIDE = 900;
/** The least height the reader can drag it to, and how far under that a drag shuts it. */
const LEAST = 180;
const SHUT_UNDER = 70;
/** How much of it a reader needs on screen to see what it says. */
const SEEN = 90;
/** What its pull takes over it on a phone. */
const PULL = 14;
/** What an arrow key moves its edge by. */
const STEP = 27;

/** What the shelf asks of its view, besides what its list and its details do. */
export interface ShelfHost extends Omit<ListsHost, "changed">, Omit<CardHost, "analysis" | "canStep" | "pin" | "place" | "rest" | "shut" | "step" | "toList"> {
  /** The recording's length as a time reads, at its finest step. */
  widestTime(): string | null;
  /** The recording, for what stands beside each of the list's rows. */
  beside(): Beside | null;
  /** Shows the item's or the note's neighbour in its row, whether it can, and the note's place. */
  step(which: "previous" | "next"): void;
  canStep(which: "previous" | "next"): boolean;
  notePlace(): readonly [number, number] | null;
  /** The name of the list of what each channel does at the cursors; null while none is set. */
  marksName(): string | null;
  /** What the list of the time between two wires asks of the view. */
  readonly pairs: Omit<PairsHost, "selected" | "letGo">;
  /** Another pair is selected, or none, the plot as it is drawn. */
  paired(): void;
  /** Runs `then` once the note being written is let go, asking first where that loses words. */
  leaving(then: () => void): void;
  /** Whether more notes than those read may be in the recording. */
  partial(): boolean;
  /** What stands for the persistence views; null without any. */
  folds(): Entry | null;
  /** Goes to the persistence view, or back to the timeline. */
  pressFolds(): void;
  copy(text: string | Promise<string>): void;
  /** A time known to `within` ticks. */
  about(tick: number, within: number): string;
  /** Nothing is selected any more: no item, no note and no pair. */
  letGo(): void;
  /** Makes the change `make` to what stands over the foot: the rows stay where they are, and
   * `pressed`, where it is one, under the pointer. */
  changing(make: () => void, pressed: HTMLElement | null): void;
  /** The reader sees note `of` in it, or none: what happened meanwhile comes to `setMoment`. */
  noteShown(of: NoteSpan | null): void;
  /** Its height changed. */
  sized(): void;
  /** What its list lists changed: the marks over the recording follow. */
  marked(): void;
  /** The reader opened list `key`, or shut it. */
  listed(key: string, open: boolean): void;
}

/** The foot's entry that opens no list (folds.ts). */
export const FOLDS = "persistence";

/** Whether list `key` measures: it takes more of the shelf's width than the others, and holds its
 * height as what it finds comes and goes. */
const measures = (key: string | null): boolean => key === "marks" || key === "pairs";

export const SHELF_CSS = `
.shelf { position: relative; flex: none; display: flex; box-sizing: border-box; min-width: 0; background: var(--page, Canvas); color: var(--ink, CanvasText);
  border-top: 1px solid var(--rule, GrayText); animation: shelf-rise .16s ease-out; }
.shelf[hidden], .shelf > [hidden] { display: none; }
@keyframes shelf-rise { from { transform: translateY(24px); opacity: 0; } }
/* As far as it rises: a page that scrolls to it meanwhile has all of it in sight in the end. */
.shelf, .shelf .who { scroll-margin-top: 24px; }
@media (prefers-reduced-motion: reduce) { .shelf { animation: none; } }
.shelf > .list { flex: 1 1 0; }
.shelf.both > .list { flex: none; width: clamp(600px, 47%, 900px); }
.shelf.both.marks > .list { width: clamp(660px, 52%, 960px); }
.shelf.both > .card { border-left: 1px solid var(--hair, GrayText); }
.shelf > .pull { position: absolute; left: 50%; top: -6px; width: 80px; height: 11px; margin-left: -40px; z-index: 3; cursor: ns-resize; touch-action: none; }
.shelf > .pull::after { content: ""; position: absolute; left: 22px; right: 22px; top: 4px; height: 3px; border-radius: 2px; background: var(--rule, GrayText); }
.shelf > .pull:hover::after, .shelf > .pull:focus-visible::after { background: var(--ink, CanvasText); }
.shelf > .pull:focus-visible { outline-offset: -1px; }
.in-article > .foot { height: 38px; }
.narrow > .shelf { border-radius: 14px 14px 0 0; padding-top: ${PULL}px; }
.narrow > .shelf > .pull { top: 0; height: 24px; width: 140px; margin-left: -70px; }
.narrow > .shelf > .pull::after { left: 48px; right: 48px; top: 6px; height: 4px; }
@media print { .shelf { display: none; } }
${FOOT_CSS}${ICON_CSS}${LIST_CSS}${CARD_CSS}${MEASURE_CSS}${SPREAD_CSS}${PAIRS_CSS}`;

export class Shelf {
  readonly el = el("div", "shelf");
  readonly foot: Foot;
  readonly #host: ShelfHost;
  readonly #list: List;
  readonly #card: Card;
  /** The one kept beside it, and what the reader keeps: the item selected, or one before it. */
  readonly #kept: Card;
  #pinned: Selected | null = null;
  /** The last item that was in the list open: N and P go on from there where it has left it, as one
   * just marked as expected does. */
  #listedItem: string | null = null;
  readonly #pull = el("div", "pull");
  readonly #lists: ListsHost;
  /** What each channel does from A to B, which lists its rows itself. */
  readonly #marks: MeasureList;
  /** What each list lists, kept as the reader left it while the recording is shown. */
  readonly #sources = new Map<string, AnyList>();
  /** The list open, by its entry in the foot. */
  #open: string | null = null;
  #detailed = false;
  /** The form of the note being written, and which of the two stood in front before it. */
  #form: { readonly form: NoteForm; readonly front: "list" | "details" } | null = null;
  /** Where there is room for one of them alone, whether that is what is selected. */
  #front: "list" | "details" = "list";
  #wide = true;
  #narrow = false;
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

  constructor(host: ShelfHost, marks: MeasureList) {
    [this.#host, this.#marks] = [host, marks];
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
      about: (tick, within) => host.about(tick, within),
      back: () => host.back(),
      shut: () => this.shutList(),
      leaving: (then) => host.leaving(then),
      copy: (text) => host.copy(text),
      marked: () => host.marked(),
      placed: () => {
        if (this.#list.holds) this.#listedItem = this.#card.citation;
        this.#card.steps();
      },
      fail: (e) => host.fail(e),
    });
    const card: CardHost = {
      ...host,
      analysis: (k) => {
        const a = host.decode()?.analyses?.analyses[k];
        return a ? { icon: decoderIcon(a.decoder, a.reads !== null), name: a.label } : { icon: "stack", name: "" };
      },
      step: (which) => this.step(which === "next" ? 1 : -1),
      canStep: (which) => this.#canStep(which),
      place: () => (this.pair ? this.pairs.place : (this.#list.place ?? (this.noted ? host.notePlace() : null))),
      rest: (at) => {
        const s = host.selected();
        const a = s && host.decode()?.analyses?.analyses[s.analysis];
        if (a) this.openList(`decoder ${a.id}`);
        if (a && at?.start != null) this.#list.aim(at.start);
      },
      pin: () => {
        const s = this.#card.selected;
        this.kept = this.#pinned?.citation === s?.citation ? null : s;
      },
      shut: () => this.shutDetails(),
      toList: () => {
        this.#front = "list";
        this.#stand(null);
        this.#list.focus();
      },
    };
    this.#card = new Card(card);
    this.#kept = new Card({
      ...card,
      step() {},
      canStep: () => false,
      mayWrite: () => false,
      place: () => null,
      light() {},
      pin: () => {
        this.kept = null;
        this.#card.el.focus({ preventScroll: true });
      },
    }, true);
    this.el.id = "shelf";
    this.el.setAttribute("part", "shelf");
    this.el.hidden = true;
    this.el.append(this.#pull, this.#list.el, this.#card.el, this.#kept.el);
    this.#listenPull();
    for (const { el: one } of [this.#card, this.#kept]) {
      one.addEventListener("keydown", (e) => {
        if (e.key !== "Escape" || e.defaultPrevented) return;
        e.preventDefault();
        host.back();
      });
    }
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
    return this.#card.noted;
  }

  /** The pair of edges selected. */
  get pair(): PairShown | null {
    return this.#card.pair;
  }

  /** The list of the time between two wires, whether it is open or not. */
  get pairs(): PairsList {
    return this.#sourceOf("pairs") as PairsList;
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
    return this.#detailed && !this.#card.el.hidden && this.#card.shows(id);
  }

  /** Whether list `key` is open, with no card before it. */
  inSight(key: string): boolean {
    return this.#open === key && !this.#list.el.hidden;
  }

  /** An entry of the foot was pressed, or what else opens its list: that opens, or shuts where it
   * is the one in sight. */
  press(key: string, pressed: HTMLElement | null = this.foot.button(key)): void {
    if (key === FOLDS) return this.#host.pressFolds();
    // A persistence view covers it: a press on a list goes back to the timeline, and opens it there.
    const covered = this.#host.folds()?.on === true;
    if (covered) this.#host.pressFolds();
    if (!this.inSight(key)) this.openList(key, pressed);
    else if (!covered) this.shutList(pressed);
  }

  openList(key: string, pressed: HTMLElement | null = null): void {
    const source = this.#sourceOf(key);
    if (!source) return;
    if (key === "pairs") this.pairs.start();
    this.#open = key;
    this.#front = "list";
    this.#stand(pressed, () => this.#list.open(source));
    this.#host.listed(key, true);
    if (key === "find") this.#list.focus();
    this.foots();
  }

  shutList(pressed: HTMLElement | null = null): void {
    const key = this.#open;
    if (key === null) return;
    const { focused } = this;
    this.#open = null;
    this.#front = "details";
    this.#stand(pressed, () => this.#list.open(null));
    this.#card.steps();
    this.#host.listed(key, false);
    this.foots();
    if (!focused) return;
    if (key === "marks") this.#host.back();
    else (this.foot.button(key) ?? this.foot.el.querySelector("button"))?.focus({ preventScroll: true });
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
      : key === "marks" ? new Measures(h, this.#host.marksName() ?? "", this.#marks)
      : key === "pairs" ? this.#pairsList()
      : id !== undefined ? new DecoderList(h, id)
      : null;
    if (made) this.#sources.set(key, made);
    return made;
  }

  #pairsList(): PairsList {
    const list = this.#list;
    const open = (f: () => void) => () => {
      if (list.source === pairs) f();
    };
    const pairs: PairsList = new PairsList(this.#lists, {
      ...this.#host.pairs,
      selected: () => this.pair,
      letGo: () => this.setPair(null),
    }, {
      grew: open(() => list.reload()),
      changed: open(() => list.changed()),
      resaid: open(() => list.resaid()),
      restart: open(() => {
        list.restart();
        this.#host.listed("pairs", true);
      }),
      headed: open(() => list.render()),
      toSelected: () => list.toSelected(),
      said: (p) => this.#card.setPair(p),
      leaving: (then) => this.#host.leaving(then),
    });
    return pairs;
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
    const c = this.#card;
    const another = s !== null && s.citation !== c.citation;
    if (another || instead) this.#list.leaves();
    if (instead) c.setNote(null);
    this.#paired(() => c.setSelected(s, why));
    if (s !== null || why !== null) {
      if (another || instead || why !== null) this.#front = "details";
      this.#detailed = true;
    } else this.#detailed &&= c.full;
    this.#keep();
    this.#list.selectionMoved();
  }

  /** The note shown on the plot, which stands in the selected item's place, or none. */
  setNote(n: NoteShown | null): void {
    if (n !== null && !this.#card.shows(n.id)) this.#list.leaves();
    this.#paired(() => this.#card.setNote(n));
    this.#detailed &&= this.#card.full;
    this.#keep();
    this.#card.steps();
    this.#list.selectionMoved();
  }

  /** The pair of edges selected, in place of an item or a note, or none: it opens the details. */
  setPair(p: PairShown | null): void {
    if (p) this.#list.leaves();
    this.#paired(() => this.#card.setPair(p));
    if (p) [this.#front, this.#detailed] = ["details", true];
    else this.#detailed &&= this.#card.full;
    this.#keep();
    this.#list.selectionMoved();
  }

  /** Does what may select another pair, or none, and tells those that show which one is. */
  #paired(change: () => void): void {
    const was = this.pair;
    change();
    const now = this.pair;
    if (was?.start === now?.start && was?.end === now?.end) return;
    this.pairs.marked();
    this.#host.paired();
  }

  /** What happened while the note on the card lasted. */
  setMoment(m: MomentAnswer | null): void {
    this.#card.setMoment(m);
  }

  /** The item the reader keeps a card of, which may be read again. */
  get kept(): Selected | null {
    return this.#pinned;
  }

  set kept(s: Selected | null) {
    this.#pinned = s;
    this.#keep();
  }

  /** The card the reader keeps stands beside another item's, or alone where none is selected. */
  #keep(): void {
    const kept = this.#pinned;
    const beside = kept !== null && kept.citation !== this.#card.selected?.citation;
    if (beside) this.#kept.setSelected(kept, null);
    this.#card.pinned = kept !== null && !beside;
    this.#stand(null);
    this.#sayNote();
  }

  #sayNote(): void {
    this.#host.noteShown(this.#detailed ? this.#card.span : null);
  }

  /** Has the form of a note stand in place of what is selected, or with null, puts it away: what
   * stood there does again. */
  setForm(form: NoteForm | null): void {
    const front = form ? "details" : (this.#form?.front ?? this.#front);
    this.#form = form && { form, front: this.#form?.front ?? this.#front };
    this.#front = front;
    this.#stand(null, () => (this.#card.form = form));
    this.#card.steps();
  }

  /** Brings the form in front of the list, where one of them has the room. */
  showForm(): void {
    this.#front = "details";
    this.#stand(null);
  }

  /** Whether the focus is in it. */
  get focused(): boolean {
    return this.el.contains((this.el.getRootNode() as ShadowRoot).activeElement);
  }

  /** The focus goes to what is selected, or where nothing is, to the list or the plot. */
  focusCard(): void {
    if (!this.#card.el.hidden) this.#card.el.focus({ preventScroll: true });
    else if (this.#open !== null) this.#list.focus();
    else this.#host.back();
  }

  /** Opens what is selected, as a press on a note does. */
  openDetails(): void {
    if (!this.#card.full) return;
    this.#detailed = true;
    this.#front = "details";
    this.#stand(null);
    this.#sayNote();
  }

  /** Shuts the details: nothing is selected then. */
  shutDetails(): void {
    this.#detailed = false;
    this.#front = "list";
    this.#paired(() => this.#card.empty());
    this.#stand(null, () => this.#host.letGo());
    this.#sayNote();
    if (this.#open !== null) this.#list.focus();
    else this.#host.back();
  }

  shut(): void {
    this.#host.leaving(() => {
      if (this.#open !== null) this.shutList();
      this.#pinned = null;
      if (this.#detailed) this.shutDetails();
      else this.#keep();
    });
  }

  /** Nothing stands in it, nor will as it did: another recording. */
  reset(): void {
    this.#open = null;
    this.#detailed = false;
    this.#front = "list";
    this.#set = null;
    this.#parted = false;
    this.#pinned = null;
    this.#card.empty();
    this.#keep();
    this.#stand(null, () => this.#list.open(null));
    for (const s of this.#sources.values()) s.gone();
    this.#sources.clear();
    this.foot.reset();
    this.foots();
  }

  /** Has the parts stand as the state is: `pressed` is what the reader pressed for it. The focus goes
   * over from a part that gives its place to the other. */
  #stand(pressed: HTMLElement | null, make: () => void = () => {}): void {
    const listed = this.#open !== null;
    const writing = this.#form !== null;
    const pinned = this.#pinned !== null && this.#pinned.citation !== this.#card.selected?.citation && !this.#narrow && !writing;
    const detailed = this.#detailed || writing;
    const cards = detailed || pinned;
    const both = this.#wide && listed && cards;
    const list = listed && (both || !cards || (!this.#wide && this.#front === "list"));
    const details = cards && (both || !list);
    const now = [list, details, detailed, pinned, listed, measures(this.#open)].join();
    if (now === this.el.dataset.as) {
      make();
      return;
    }
    this.el.dataset.as = now;
    const focused = (this.el.getRootNode() as ShadowRoot).activeElement;
    this.#host.changing(() => {
      this.#list.el.hidden = !list;
      this.#card.el.hidden = !details || !detailed;
      this.#kept.el.hidden = !details || !pinned;
      this.#card.el.classList.toggle("beside-kept", pinned);
      this.#card.behind = listed && !both;
      this.el.classList.toggle("both", both);
      this.el.classList.toggle("marks", measures(this.#open));
      this.el.hidden = !list && !details;
      if (this.el.hidden) this.#tall = 0;
      make();
    }, pressed);
    if (details && focused && this.#list.el.contains(focused) && !list) this.#card.el.focus({ preventScroll: true });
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
    // What the open list lists is gone: its decoder, or the last one that finds errors. What each
    // channel does at the cursors has its entry beside them.
    const d = this.#host.decode();
    if (this.#open !== null && this.#open !== "marks" && (!d || (d.foot && d.footStands && !d.binding)) && !entries.some((e) => e.key === this.#open)) this.shutList();
  }

  #entries(): readonly Entry[] {
    // Until the foot is told of the analyses as they are now, it stays as it was.
    const d = this.#host.decode();
    if (!d?.foot || d.footStands) this.#entered = this.#entriesOf(d);
    const [find, ...others] = this.#entered;
    const folds = this.#host.folds();
    return folds ? [find, folds, ...others] : this.#entered;
  }

  /** How many notes there are, "511+" where only some were read. */
  get notesSaid(): string {
    return this.#host.notes().length.toLocaleString("en-US") + (this.#host.partial() ? "+" : "");
  }

  #entriesOf(d: ViewDecode | null): Entry[] {
    const h = this.#host;
    const notes = h.notes().length;
    const [n, partial] = [notes.toLocaleString("en-US"), h.partial()];
    this.#parted ||= partial;
    const own = { fault: false, done: null };
    const find: Entry = { key: "find", icon: "find", name: "find", count: null, ...own };
    const noted: Entry[] = notes > 0 || h.mayWrite() ? [{ key: "notes", icon: "notes", name: "notes", one: "note", count: { says: this.notesSaid, widest: this.#parted ? `${n}+` : n, grows: false }, ...own }] : [];
    const digital = h.pairs.loaded()?.info.channels.some((c) => c.kind === "digital") === true;
    const pairs: Entry[] = digital ? [{ key: "pairs", icon: "pairs", name: "time between two wires", short: ["time between", "timing"], count: null, ...own }] : [];
    const foot = d?.foot;
    // The decoders stand before the notes and the pairs: none is shown until all are known.
    if (d && !foot && (d.binding || d.bound)) return [find];
    if (!d || !foot) return [find, ...noted, ...pairs];
    const errors = d.errors;
    const analyses = d.analyses?.analyses ?? [];
    return [
      ...foot.flatMap((f): Entry[] => {
        if (f.opens === "find") return [find];
        if (f.opens === "notes") return noted;
        if (f.opens === "errors") {
          const done = errors && !errors.over ? Math.min(1, errors.at / h.length()) : null;
          const more = errors?.expected ? `${errors.expected.toLocaleString("en-US")} more that you expect` : null;
          return [{ key: "errors", icon: "errors", name: f.name, one: f.one, count: f.count, fault: (errors?.found ?? 0) > 0, done, more }];
        }
        const a = analyses[f.analysis ?? -1];
        // One that reads text says what it holds in its lines, not how many bytes: but for none.
        const count = f.text && f.count?.says !== "0" ? null : f.count;
        const p = d.progress[f.analysis!];
        return a ? [{ key: `decoder ${a.id}`, icon: decoderIcon(a.decoder, a.reads !== null), name: f.name, count, fault: false, done: p?.done ?? null, stopped: halted(p) }] : [];
      }),
      ...pairs,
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
    this.#card.moved(place);
    if (!this.#card.full) this.#detailed = false;
    this.#kept.moved(place);
    this.#pinned &&= this.#kept.selected ?? this.#card.selected;
    this.decodeChanged();
    this.#keep();
  }

  /** The recipe or the shape changed, or another decode holds the same analyses: what was asked of
   * it is asked again. */
  decodeChanged(): void {
    for (const s of this.#sources.values()) s.stale();
    this.#list.changed();
    this.foots();
  }

  /** The reader is having the errors of group `of` expected, or no more. */
  expected(of: GroupKey, expects: boolean): void {
    (this.#sources.get("errors") as ErrorsList | undefined)?.expected(of, expects);
    if (this.#open === "errors") this.#list.render();
  }

  /** The notes read, or their words, are others. */
  notesChanged(): void {
    this.#card.render();
    if (this.#open === "notes") this.#list.reload();
    if (this.#open === "find") {
      this.#sources.get("find")?.stale();
      this.#list.reload();
    }
    this.foots();
  }

  /** The cursors changed: the list of what each channel does there is shut with the last one. */
  marksChanged(): void {
    const name = this.#host.marksName();
    if (name === null && this.#open === "marks") this.shutList();
    if (this.#sources.get("marks")?.name !== name) {
      this.#sources.delete("marks");
      if (this.#open === "marks") this.#list.open(this.#sourceOf("marks"));
    }
    this.#card.marksChanged();
    this.#kept.marksChanged();
  }

  /** The colours, the rows' scales or the channels shown changed. */
  recoloured(): void {
    this.#card.recoloured();
    this.#kept.recoloured();
    this.#marks.recoloured();
    this.pairsChanged();
  }

  /** What the view does to its channels changed, or which are drawn, or their names: the pairs are
   * asked for again where that makes them others. */
  pairsChanged(): void {
    (this.#sources.get("pairs") as PairsList | undefined)?.refresh();
  }

  /** Stops what the list in sight reads. Whether it was reading. */
  halt(): boolean {
    return !this.#list.el.hidden && this.#list.halt();
  }

  /** What steps from the item or the note selected can do changed. */
  stepsChanged(): void {
    this.#card.steps();
  }

  /** The plot drew: a list of the window's rows follows it, as do the lines to a card's cells. */
  follow(): void {
    this.#list.follow();
    if (!this.#card.el.hidden) this.#card.follow();
  }

  /** Whether N and P go through the list open: where what is selected is in it, or was, and where
   * nothing is selected. */
  get #byList(): boolean {
    if (this.#open === null || this.#list.source?.stand !== null) return false;
    if (this.pair) return this.#open === "pairs";
    return !this.#detailed || this.#list.holds || (this.#listedItem !== null && this.#listedItem === this.#card.citation);
  }

  #canStep(which: "previous" | "next"): boolean {
    if (this.pair) return this.pairs.canStep(which === "next" ? 1 : -1);
    if (!this.#byList) return this.#host.canStep(which);
    const place = this.#list.place;
    return !place || (which === "next" ? place[0] < place[1] : place[0] > 1);
  }

  /** N, or P with -1: the next row of the list open, else the next of the kind selected. */
  step(by: 1 | -1): void {
    const row = () => this.#detailed && (this.pair ? void this.pairs.step(by).catch((e: unknown) => this.#host.fail(e)) : this.#host.step(by > 0 ? "next" : "previous"));
    if (!this.#byList) return void row();
    const from = this.#list.holds ? null : ((this.#card.selected ?? this.pair)?.start ?? null);
    void this.#list.step(by, from).then((stepped) => stepped || row(), (e: unknown) => this.#host.fail(e));
  }

  /** Whether N and P have anything to step through. */
  get steps(): boolean {
    return this.#form === null && (this.#detailed || (this.#open !== null && this.#list.source?.stand === null));
  }

  // Its height -----------------------------------------------------------------------------------

  /** The view is `width` wide, `height` high where its page says so, and as narrow as a phone where
   * `narrow`. */
  fit(width: number, height: number | null, narrow: boolean): void {
    this.#list.narrow = this.#marks.narrow = this.#narrow = narrow;
    if (width !== this.#view[0] || height !== this.#view[1]) this.#tall = 0;
    this.#view = [width, height];
    const wide = width >= WIDE;
    this.el.style.setProperty("--panel", `${Math.floor(wide ? width / 2 : width)}px`);
    if (wide !== this.#wide) {
      this.#wide = wide;
      this.#stand(null);
    }
    this.foot.fit();
  }

  /** Holds it to `share` by itself, and to `room` where the reader drags it; its height then. In a
   * view that stays as it is, one that is open gives up none of its height. */
  limit(share: number, room: number): number {
    // What stands over a list's rows may take all of its share.
    const least = this.#list.least + (this.#narrow ? PULL : 0);
    const most = Math.max(share, Math.min(Math.max(this.#tall, least), room));
    [this.#most, this.#room] = [most, room];
    if (this.el.hidden) return 0;
    const { style } = this.el;
    const set = this.#set === null ? null : Math.round(Math.max(LEAST, Math.min(this.#set, room)));
    style.height = set === null ? "" : `${set}px`;
    style.maxHeight = set === null ? `${Math.round(most)}px` : "";
    // A list that gets shorter as it is narrowed leaves what is under the pointer where it is, and
    // one that grows, as it is used or as the decode goes on, has its room at once; so has a card,
    // whose arrows stay where they are from one item to the next.
    const grows = !this.#card.el.hidden || !this.#kept.el.hidden || this.#open === "find" || measures(this.#open) || (this.#open !== null && this.#list.source?.done !== null);
    style.minHeight = set === null ? `${grows ? most : Math.min(this.#tall, most)}px` : "";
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
