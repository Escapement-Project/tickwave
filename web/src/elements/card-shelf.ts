// What stands under the rows of a view for reading: the card of the item or the note selected, as
// high as what it says. With the full tools the shelf (shelf.ts) stands there instead.

import type { Selected } from "../decode/protocol.ts";
import type { ViewDecode } from "../decode/tracks.ts";
import { Card, CARD_CSS, type CardHost, type NoteShown } from "./card.ts";
import { el } from "./dom.ts";
import { FINGER_PX } from "./finger.ts";
import { decoderIcon, ICON_CSS, type IconName } from "./icons.ts";

/** What the view and its decoding have of what stands under the rows, whichever that is. */
export interface Under {
  readonly el: HTMLElement;
  readonly shown: boolean;
  /** Whether what is selected is a note. */
  readonly noted: boolean;
  /** Its upper edge on screen; while it still rises, where that comes to stand. */
  readonly top: number;
  /** Whether it lies under the screen's foot, or nearly all of it. */
  readonly below: boolean;
  readonly height: number;
  /** Whether the reader sees note `id` in it. */
  showsNote(id: string): boolean;
  /** The item selected, in full, or why there is none: either opens its card. With `instead`, the
   * item comes in place of the note shown. */
  setSelected(s: Selected | null, why?: string | null, instead?: boolean): void;
  /** The note shown on the plot, which stands in the selected item's place, or none. */
  setNote(n: NoteShown | null): void;
  /** Opens the card of what is selected, as a press on a note does. */
  openDetails(): void;
  /** The analyses were added, left out or bound afresh: what stands here keeps what it stood for at
   * `place` of its place before, which is null for one left out. */
  tracksChanged(place: (k: number) => number | null): void;
  /** The notes read, or their words, are others. */
  notesChanged(): void;
  /** The colours, the rows' scales or the channels shown changed. */
  recoloured(): void;
  /** The plot drew: the lines to the card's cells follow it. */
  follow(): void;
  /** Nothing stands in it, nor will as it did: another recording. */
  reset(): void;
}

/** How much of it a reader needs on screen to see what it says. */
const SEEN = 90;

/** Whether `under` lies under the screen's foot, or nearly all of it. */
export const isBelow = (under: Under): boolean => under.shown && under.top + SEEN > (window.visualViewport?.height ?? window.innerHeight);

/** The mark and the name of analysis `k`. */
export function analysisOf(decode: ViewDecode | null, k: number): { readonly icon: IconName; readonly name: string } {
  const a = decode?.analyses?.analyses[k];
  return a ? { icon: decoderIcon(a.decoder, a.reads !== null), name: a.label } : { icon: "stack", name: "" };
}

export const UNDER_CSS = `
.shelf { position: relative; flex: none; display: flex; box-sizing: border-box; min-width: 0; background: var(--page, Canvas); color: var(--ink, CanvasText);
  border-top: 1px solid var(--rule, GrayText); animation: rise .16s ease-out; }
.shelf[hidden], .shelf > [hidden] { display: none; }
@keyframes rise { from { transform: translateY(24px); opacity: 0; } }
/* As far as it rises: a page that scrolls to it meanwhile has all of it in sight in the end. */
.shelf, .shelf .who { scroll-margin-top: 24px; }
@media (prefers-reduced-motion: reduce) { .shelf { animation: none; } }
@media print { .shelf { display: none; } }
/* As high as half the window at most: the rest of it comes as the page is scrolled to the view's end.
   Its round corners stand under the window's foot, as rows show past them. */
.shelf.held { position: sticky; z-index: 2; bottom: min(-10px, 50svh - var(--tall, 0px)); }
.in-article > .shelf { border-radius: 0 0 10px 10px; overflow: hidden; }
/* The last row's line keeps off the view's round corners. */
.in-article > .stage:has(~ .shelf[hidden]) { padding-bottom: 6px; border-radius: 0 0 9px 9px; }
/* A persistence view's rows are drawn into the room there is, and don't scroll. */
.in-article .scroll:has(> .persisting) { min-height: 0; }
.in-article .card { padding-bottom: 12px; }
.in-article .card > .who { padding: 14px 8px 6px 12px; gap: 4px; }
.in-article .card > .what { gap: 6px; padding-bottom: 4px; }
.in-article .card .cells .cell:not(.plain) { min-height: 38px; padding-block: 2px; }
@media (pointer: coarse) { .in-article .card .cells .cell:not(.plain) { min-height: ${FINGER_PX}px; } }
/* It is as tall as it comes. */
.in-article .card .named .heading { display: block; overflow: visible; }
.in-article .card.narrowed > .who { padding-right: 40px; }
.in-article.narrow .card { padding-top: 14px; }
.in-article.narrow .card .named { margin-right: 48px; }
${ICON_CSS}${CARD_CSS}`;

export interface CardShelfHost extends Omit<CardHost, "analysis" | "rest" | "shut"> {
  decode(): ViewDecode | null;
  /** Nothing is selected any more: no item and no note. */
  letGo(): void;
  /** Makes the change `make` to what stands under the rows, which stay where they are. */
  changing(make: () => void, pressed: HTMLElement | null): void;
}

export class CardShelf implements Under {
  readonly el = el("div", "shelf");
  readonly #host: CardShelfHost;
  readonly #card: Card;
  #detailed = false;
  readonly #grows = new ResizeObserver(() => this.#tall());

  constructor(host: CardShelfHost) {
    this.#host = host;
    this.#card = new Card({ ...host, analysis: (k) => analysisOf(host.decode(), k), rest: null, shut: () => this.#shut() }, null);
    this.el.setAttribute("part", "shelf");
    this.el.hidden = true;
    this.el.append(this.#card.el);
    this.el.addEventListener("keydown", (e) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      e.preventDefault();
      host.back();
    });
  }

  get shown(): boolean {
    return !this.el.hidden;
  }

  get noted(): boolean {
    return this.#card.noted;
  }

  get top(): number {
    const foot = this.el.parentElement!.getBoundingClientRect().bottom;
    const { bottom } = getComputedStyle(this.el);
    return (this.#held ? Math.min(foot, innerHeight - parseFloat(bottom)) : foot) - this.height;
  }

  get below(): boolean {
    return isBelow(this);
  }

  get height(): number {
    return this.el.offsetHeight;
  }

  get #held(): boolean {
    return this.el.classList.contains("held");
  }

  /** At most as high as `high` CSS px, in a view the page gives a height: what it says scrolls in that. */
  limit(high: number | null): void {
    this.el.style.maxHeight = high === null ? "" : `${high}px`;
  }

  /** Has it stand over the rows' lower part, where the window has no room for it under them, until it
   * is shut: its head stays in sight. The height of what does. */
  hold(on: boolean): number {
    if (on !== this.#held) {
      this.el.classList.toggle("held", on);
      if (on) this.#grows.observe(this.el);
      else this.#grows.disconnect();
    }
    if (!on) return this.height;
    this.#tall();
    return this.height + parseFloat(getComputedStyle(this.el).bottom);
  }

  #tall(): void {
    this.el.style.setProperty("--tall", `${this.height}px`);
  }

  showsNote(id: string): boolean {
    return this.shown && this.#card.shows(id);
  }

  setSelected(s: Selected | null, why: string | null = null, instead = false): void {
    if (instead) this.#card.setNote(null);
    this.#card.setSelected(s, why);
    this.#stand(s !== null || why !== null || this.#detailed);
  }

  setNote(n: NoteShown | null): void {
    this.#card.setNote(n);
    this.#stand(this.#detailed);
  }

  openDetails(): void {
    this.#stand(true);
  }

  tracksChanged(place: (k: number) => number | null): void {
    this.#card.moved(place);
    this.#stand(this.#detailed);
  }

  notesChanged(): void {
    this.#card.render();
  }

  recoloured(): void {
    this.#card.recoloured();
  }

  follow(): void {
    if (this.shown) this.#card.follow();
  }

  reset(): void {
    this.#card.empty();
    this.#stand(false);
  }

  #shut(): void {
    this.#card.empty();
    this.#stand(false, () => this.#host.letGo());
    this.#host.back();
  }

  /** Has the card stand where it is to and anything is on it. */
  #stand(detailed: boolean, make: () => void = () => {}): void {
    this.#detailed = detailed && this.#card.full;
    if (this.#detailed === this.shown) return make();
    this.#host.changing(() => {
      this.el.hidden = !this.#detailed;
      if (!this.#detailed) this.hold(false);
      make();
    }, null);
  }
}
