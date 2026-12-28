// The card of the item, the note or the pair of edges selected, in the shelf over a view's foot: at
// its left what it is, when, and what can be done with it, and beside that its cells (cells.ts),
// joined to the stretch of the plot they were read from, its figures, and what else happened then
// (moment.ts). An item's words come from the decode worker's answer, a pair's from its list.

import type { GroupKey, ItemAt, MomentAnswer, Selected } from "../decode/protocol.ts";
import { Ask } from "./ask.ts";
import { Cells, CELLS_CSS, saysItself, type CellsHost } from "./cells.ts";
import { CUT_WORDS } from "./ends.ts";
import { el } from "./dom.ts";
import { icon, iconButton, type IconName } from "./icons.ts";
import { itemOf, type ItemOf } from "./item-menu.ts";
import { asksForMenu, placeAt, type Point } from "./menu.ts";
import { Moment, MOMENT_CSS, type MomentHost } from "./moment.ts";
import { NOTE_FORM_CSS, type NoteForm } from "./note-form.ts";
import type { NoteSpan } from "./note-moment.ts";
import type { PairShown } from "./pair-list.ts";

/** An annotation as its card shows it: its label, or its id where it has none, when it starts and
 * how long it lasts, and its text. */
export interface NoteShown {
  readonly id: string;
  /** It is in the hand-written file, where a reader can change it. */
  readonly own: boolean;
  readonly heading: string;
  readonly when: readonly [string, string | null];
  readonly span: NoteSpan;
  readonly text: string | null;
  /** Its id where that isn't its heading, its kind, its channels, and the program that wrote it. */
  readonly about: readonly (readonly [string, string])[];
  /** What it measures, and where: another is read again. Null where it measures nothing. */
  readonly measures: string | null;
}

/** A note on the item: its words, and what it measures there, as `NoteShown.measures`. */
export interface NoteOf {
  readonly id: string;
  readonly words: string;
  readonly measures: string | null;
}

/** What a card asks of the view it stands in. */
export interface CardHost extends MomentHost, Omit<CellsHost, "go" | "lit" | "rest" | "palette" | "measure" | "driver"> {
  /** The mark and the name of analysis `k`. */
  analysis(k: number): { readonly icon: IconName; readonly name: string };
  /** Selects the item, bringing it into view where the window doesn't show it whole. */
  go(at: ItemAt): void;
  /** Selects the item a citation names, wherever it lies, bringing it into view. */
  follow(citation: string): void;
  /** Zooms the plot to the selected item, so its label shows. */
  frame(): void;
  /** Gives the focus back to the plot. */
  back(): void;
  /** Shows the item's or the note's neighbour, and whether it can. */
  step(which: "previous" | "next"): void;
  canStep(which: "previous" | "next"): boolean;
  /** Its place in the list open, where that holds it. */
  place(): readonly [number, number] | null;
  /** Opens its decoder's list at `at`, where the parts without a cell begin. */
  rest(at: ItemAt | null): void;
  /** Puts A and B on its ends, or takes them away where they are there. */
  measure(start: number, end: number): void;
  measured(start: number, end: number): boolean;
  /** Has the errors of group `of` expected, or no more. */
  expect(of: GroupKey, expects: boolean): void;
  /** The notes that lie in the item, those that name it first. */
  notesOn(s: Selected): readonly NoteOf[];
  /** What note `id` measures, in words. */
  readsOf(id: string): Promise<string | null>;
  openNote(id: string): void;
  /** Whether a reader can write notes. */
  mayWrite(): boolean;
  /** Begins a note about note `id`, or with null about the item or the pair selected. */
  writeNote(id: string | null): void;
  editNote(id: string): void;
  removeNote(id: string): void;
  /** Opens the menu of an item at a point on screen, `back` giving the focus back. */
  menu(of: ItemOf, at: Point, back: () => void): void;
  /** The left edge of the plot's box on screen. */
  plotAt(): number;
  /** The width of the names' column over it, CSS pixels. */
  column(): number;
  /** The pointer is on a cell that was read from [start, end), or on none. */
  light(stretch: readonly [number, number] | null): void;
  /** Keeps the card beside the next one, or lets it go. */
  pin(): void;
  shut(): void;
  /** Goes back to the list it was opened from. */
  toList(): void;
}

/** The card's width from which its two halves stand side by side, CSS pixels. */
const BESIDE = 620;
/** How long a heading stands before a screen reader is told it, longer than a held key's repeat:
 * milliseconds. */
const TOLD_AFTER = 400;
/** How high the lines from the plot to the cells are, and the band a cell's stay in. */
const BEAM = 18;
/** The narrowest item on the plot whose cells are joined to it one by one, CSS pixels. */
const JOINED = 40;
const SVG = "http://www.w3.org/2000/svg";

export const CARD_CSS = `
.card { position: relative; flex: 1 1 0; display: grid; grid-template-columns: var(--names, 240px) minmax(0, 1fr); min-width: 0; min-height: 0; overflow: hidden; font-size: 13px; line-height: 18px; background: var(--page, Canvas); }
.card:focus-visible { outline-offset: -2px; }
.card .quiet { color: var(--ink-2, GrayText); }
.card > .who { display: flex; flex-direction: column; align-items: flex-start; gap: 6px; min-width: 0; min-height: 0; box-sizing: border-box; padding: 20px 10px 8px 14px; overflow: hidden auto; scrollbar-width: thin; }
.card .named { display: flex; gap: 7px; align-items: flex-start; align-self: stretch; margin: 0; min-height: 40px; font-size: 15px; line-height: 20px; font-weight: 500; font-family: var(--font-figures, monospace); }
.card .named .ic { margin-top: 2px; }
.card .named.wrong .ic { color: var(--fault-ink, CanvasText); }
.card .named .heading { flex: 0 1 auto; min-width: 0; overflow: hidden; overflow-wrap: anywhere; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; border-radius: 3px; }
.card .named .heading:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 1px; }
/* The words go round what stands beside them, whose room they need below it. */
.card .named.is-expected { display: flow-root; max-height: 40px; overflow: hidden; }
.card .named.is-expected .ic { float: left; margin-right: 7px; }
.card .named.is-expected > .ic { margin-bottom: 22px; }
.card .named.is-expected .heading { display: block; overflow: clip; max-height: 40px; }
.card .expects { float: right; margin-left: 8px; }
.card .spans { display: flex; flex-wrap: wrap; gap: 0 10px; font-size: 11.5px; font-family: var(--font-figures, monospace); white-space: nowrap; }
.card .spans .long { color: var(--ink-2, GrayText); }
.card button { font: inherit; color: inherit; cursor: pointer; }
.card button.link { min-height: 0; margin: 0; padding: 0; border: 0; background: none; text-align: left; text-decoration: underline; text-underline-offset: .2em; }
.card button.link:hover { background: var(--wash, transparent); }
.card .spans .link { font-family: inherit; }
.card .stepper { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; align-self: stretch; max-width: 216px; }
.card .stepper button { display: inline-flex; align-items: center; gap: 3px; height: 28px; min-height: 0; padding: 0 6px; }
.card .stepper button:disabled { opacity: .35; cursor: default; }
.card .stepper kbd { font: 500 11px/16px var(--font-figures, monospace); min-width: 14px; text-align: center; border: 1px solid var(--hair, GrayText); border-radius: 3px; color: var(--ink-2, GrayText); }
.card .stepper .place { text-align: center; white-space: nowrap; font-size: 12px; font-family: var(--font-figures, monospace); font-variant-numeric: tabular-nums; }
.card .stepper.long .place { font-size: 10.5px; line-height: 13px; white-space: normal; }
.card .stepper.long kbd { display: none; }
.card .stepper .place .of { white-space: nowrap; }
.card .stepper .place b { font-weight: 600; }
.card .acts { display: flex; flex-wrap: wrap; gap: 4px; align-items: center; }
.card .acts button:not(.sq) { display: inline-flex; align-items: center; gap: 5px; height: 28px; min-height: 0; padding: 0 8px 0 6px; }
.card .acts button[aria-pressed=true], .card .expects { background: var(--ink, CanvasText); color: var(--page, Canvas); }
.card .expects { display: inline-flex; align-items: center; gap: 4px; min-height: 0; height: 22px; padding: 0 8px 0 5px; border-radius: 11px; font-size: 12px; }
.card .named .expects .ic { float: none; width: 13px; height: 13px; margin: 0; color: inherit; }
.card .parent { display: inline-flex; align-items: center; gap: 4px; max-width: 100%; height: 26px; min-height: 0; padding: 0 8px 0 3px; margin-left: -4px; border-color: transparent; background: none; }
.card .parent span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-family: var(--font-figures, monospace); }
.card > .what { display: flex; flex-direction: column; gap: 9px; min-width: 0; min-height: 0; box-sizing: border-box; padding: ${BEAM}px 42px 8px 0; overflow: hidden auto; scrollbar-width: thin; }
.card > .told { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
.card.of-note .figures { order: 1; }
.card.of-note .moment { order: 2; }
.card.of-note .named { font-family: inherit; }
.card > .shut { position: absolute; right: 7px; top: 14px; z-index: 3; }
.card > .to-list { position: absolute; left: 6px; top: 12px; z-index: 3; }
.card:has(> .to-list:not([hidden])) > .who { padding-left: 40px; }
.card > .beam { position: absolute; left: 0; top: 0; width: 100%; height: ${BEAM + 1}px; overflow: hidden; pointer-events: none; }
.card > .beam path { fill: var(--raised, Canvas); stroke: var(--rule, GrayText); }
.card > .beam path.lit { fill: var(--wash, transparent); stroke: var(--ink-2, GrayText); }
.card .figures dl { display: flex; flex-wrap: wrap; gap: 3px 18px; margin: 0; }
.card .figures dl > div { display: flex; gap: 6px; min-width: 0; }
.card .figures dt { color: var(--ink-2, GrayText); }
.card .figures dd { margin: 0; font-family: var(--font-figures, monospace); overflow-wrap: anywhere; user-select: text; }
.card .prose { display: flex; flex-direction: column; gap: 2px; }
.card .prose:empty, .card .linked:empty, .card .notes:empty { display: none; }
.card .prose p { margin: 0; max-width: 72ch; color: var(--ink-2, GrayText); }
.card .prose p.text { color: inherit; font-size: 14px; line-height: 20px; white-space: pre-line; overflow-wrap: anywhere; }
.card .prose p.reads { color: inherit; min-height: 18px; }
.card .prose p.marked { color: var(--attention-ink, CanvasText); }
.card .linked { display: flex; flex-wrap: wrap; gap: 3px 16px; }
.card .notes { display: flex; flex-direction: column; align-items: flex-start; gap: 3px; }
.card .linked > span { display: inline-flex; gap: 5px; min-width: 0; }
.card .notes button { position: relative; padding-left: 20px; }
.card .notes .ic { position: absolute; left: 0; top: 2px; width: 14px; height: 14px; }
.card .notes b { margin-left: 6px; }
.card .notes b, .card .reads b { font-family: var(--font-figures, monospace); font-weight: 500; }
.card.narrowed { grid-template-columns: minmax(0, 1fr); grid-template-rows: auto minmax(0, 1fr); overflow: hidden auto; }
.card.narrowed > .who { flex-flow: row wrap; align-items: center; gap: 4px 10px; padding: 14px 40px 6px 14px; overflow: visible; }
.card.narrowed .named { flex: 1 1 100%; min-height: 0; }
.card.narrowed .stepper { flex: 0 0 200px; }
.card.narrowed > .what { padding: 0 14px 8px; overflow: visible; }
.card.kept { border-left: 1px solid var(--rule, GrayText); background: color-mix(in srgb, var(--page, Canvas) 70%, var(--sunken, Canvas)); }
.in-article .card > .who { padding: 14px 8px 6px 12px; gap: 4px; }
.in-article .card .stepper kbd, .narrow .card .stepper kbd { display: none; }
.in-article .card > .what { gap: 6px; padding-bottom: 4px; }
.in-article .card .cells .cell:not(.plain) { min-height: 38px; padding-block: 2px; }
.in-article .card.narrowed > .who { padding-right: 40px; }
.narrow .card { display: flex; flex-direction: column; overflow: hidden auto; }
.narrow .card > .who, .narrow .card > .what { display: contents; }
.narrow .card > .who > *, .narrow .card > .what > * { flex: none; margin-left: 14px; margin-right: 14px; }
.narrow .card .stepper { order: -2; margin: 2px 52px 6px 8px; min-height: 40px; }
.narrow .card > .to-list { top: 2px; left: 4px; }
.narrow .card:has(> .to-list:not([hidden])) .stepper { margin-left: 48px; }
.narrow .card > .shut { top: 2px; right: 4px; }
.narrow .card .stepper button { height: 40px; min-width: 42px; justify-content: center; }
.narrow .card .named { order: -1; min-height: 0; margin-bottom: 2px; }
.narrow .card .spans { margin-bottom: 8px; font-size: 14px; }
.narrow .card .acts { order: 3; margin-top: 10px; margin-bottom: 14px; gap: 6px; }
.narrow .card .acts button:not(.sq) { height: 42px; padding: 0 14px 0 11px; }
.narrow .card .parent { order: 4; height: 38px; margin-bottom: 12px; align-self: flex-start; }
.narrow .card > .what > :not(.moment) { margin-bottom: 8px; }
.narrow .card .acts .pin { display: none; }
.narrow .card .acts .sq { width: 42px; height: 42px; border-color: var(--rule, GrayText); }
/* On a phone what a reader writes with stands beside the arrows, the first line of a card. */
.narrow .card .acts :is([data-key=note], [data-key=edit], [data-key=remove]) { position: absolute; top: 2px; right: 48px; height: 40px; }
.narrow .card .acts :is([data-key=edit], [data-key=remove]) { width: 38px; border-color: transparent; }
.narrow .card .acts [data-key=edit] { right: 88px; }
.narrow .card.takes-note .stepper { margin-right: 132px; }
/* The way back to a list and these marks leave the narrowest phone no room for it in one line. */
.narrow .card .stepper .place { white-space: normal; line-height: 14px; }
.card.writing > :is(.who, .what):not(.of-form), .card.writing > :is(.shut, .to-list) { display: none; }
${CELLS_CSS}${MOMENT_CSS}${NOTE_FORM_CSS}`;

/** An item's time in its two words: when it starts, and how long it lasts where its end is known. */
export function timesOf(when: string): readonly [string, string | null] {
  // `present::when` writes them, a no-break space inside each figure.
  const at = when.indexOf(" for ");
  return at < 0 ? [when, null] : [when.slice(0, at), when.slice(at + 5)];
}

export class Card {
  readonly el = el("section", "card");
  readonly #host: CardHost;
  /** Whether it is the one kept beside the next: it stands still, and has neither steps nor lines
   * from the plot. */
  readonly #kept: boolean;
  readonly #who = el("div", "who");
  readonly #what = el("div", "what");
  readonly #title = el("h3", "named");
  readonly #heading = el("span", "heading");
  readonly #expects = el("button", "expects");
  readonly #start = el("button", "link");
  readonly #long = el("span", "long");
  readonly #steps: { readonly previous: HTMLButtonElement; readonly next: HTMLButtonElement };
  readonly #place = el("span", "place");
  /** The heading of what is selected, for a screen reader. */
  readonly #told = el("span", "told");
  #telling: ReturnType<typeof setTimeout> | undefined;
  readonly #stepsBox = el("div", "stepper");
  readonly #note: HTMLButtonElement;
  readonly #edit: HTMLButtonElement;
  readonly #remove: HTMLButtonElement;
  readonly #measure: HTMLButtonElement;
  readonly #ask: Ask;
  readonly #pin: HTMLButtonElement;
  readonly #parent = el("button", "parent");
  readonly #back: HTMLButtonElement;
  readonly #cells: Cells;
  readonly #figures = el("div", "figures");
  readonly #notes = el("div", "notes");
  readonly #words = el("div", "prose");
  readonly #linked = el("div", "linked");
  readonly #moment: Moment;
  readonly #beam = document.createElementNS(SVG, "svg");
  readonly #spread = document.createElementNS(SVG, "path");
  readonly #one = document.createElementNS(SVG, "path");
  #selected: Selected | null = null;
  /** The note shown since an item was last selected, which stands in the item's place. */
  #noted: NoteShown | null = null;
  /** The pair selected, in place of either. */
  #pair: PairShown | null = null;
  /** The form of the note being written, which stands in place of what is selected. */
  #form: NoteForm | null = null;
  /** What happened while the note or the pair lasted, as far as that has been said. */
  #meanwhile: MomentAnswer | null = null;
  /** Why nothing is selected, where a selection asked for found nothing: Rust's words. */
  #why: string | null = null;
  /** What it last showed, so that an answer equal to it changes nothing. */
  #shown = "";
  /** The cell the pointer or the focus is on. */
  #lit: number | null = null;
  /** Where the cells stand in the card, for the lines to them: their left edge and their width, and
   * how far right of the card's left edge the plot's is. */
  #box: { readonly left: number; readonly width: number; readonly off: number } | null = null;
  #drawn = "";
  #column = 0;
  /** How far what stands on it is scrolled, as the last scroll said. */
  #down = 0;
  readonly #fits = new ResizeObserver(() => this.#fit());

  constructor(host: CardHost, kept = false) {
    [this.#host, this.#kept] = [host, kept];
    const { el: card } = this;
    card.setAttribute("part", kept ? "details kept" : "details");
    card.setAttribute("aria-label", kept ? "Kept beside" : "Selected");
    card.classList.toggle("kept", kept);
    card.tabIndex = -1;
    this.#heading.tabIndex = 0;
    this.#heading.setAttribute("aria-haspopup", "menu");
    asksForMenu(this.#title, (at) => {
      const s = this.selected;
      if (!s) return false;
      host.menu(itemOf(s), at ?? placeAt(this.#heading), () => this.#heading.focus({ preventScroll: true }));
      return true;
    });
    this.#title.append(this.#heading);
    this.#expects.type = "button";
    this.#expects.dataset.key = "expects";
    this.#expects.setAttribute("aria-pressed", "true");
    this.#expects.append(icon("expected"), "expected");
    this.#expects.addEventListener("click", () => this.#selected?.error && host.expect(this.#selected.error.of, false));
    this.#start.type = "button";
    this.#start.dataset.key = "start";
    this.#start.title = "Zoom to it";
    this.#start.addEventListener("click", () => (kept ? this.#selected && host.go(itemOf(this.#selected).at) : host.frame()));
    const when = el("div", "spans");
    when.append(this.#start, this.#long);
    const step = (which: "previous" | "next", key: string) => {
      const b = iconButton(which === "previous" ? "left" : "right", which === "previous" ? "Previous" : "Next", which, () => host.step(which));
      b.className = "";
      b.setAttribute("aria-keyshortcuts", key);
      const k = el("kbd", null, key);
      k.setAttribute("aria-hidden", "true");
      if (which === "previous") b.prepend(k);
      else b.append(k);
      return b;
    };
    this.#steps = { previous: step("previous", "P"), next: step("next", "N") };
    this.#stepsBox.append(this.#steps.previous, this.#place, this.#steps.next);
    this.#note = act("addnote", "Note", "note", "", () => host.writeNote(this.#noted?.id ?? null));
    this.#edit = iconButton("edit", "Change the note", "edit", () => this.#noted && host.editNote(this.#noted.id));
    this.#remove = iconButton("bin", "Remove the note", "remove", () => this.#askRemove());
    this.#measure = act("marks", "Measure", "measure", "Put A and B on its ends", () => this.#ends && host.measure(...this.#ends));
    this.#pin = iconButton("pin", kept ? "Let it go" : "Keep it beside the next one", "pin", () => host.pin());
    this.#pin.classList.add("pin");
    this.#pin.setAttribute("aria-pressed", String(kept));
    const acts = el("div", "acts");
    acts.append(this.#note, this.#edit, this.#remove, this.#measure, this.#pin);
    this.#ask = new Ask(acts);
    this.#parent.type = "button";
    this.#parent.dataset.key = "parent";
    this.#parent.addEventListener("click", () => this.#selected?.parent && host.go(this.#selected.parent.at));
    this.#who.append(this.#title, when, this.#stepsBox, acts, this.#ask.el, this.#parent);
    this.#cells = new Cells({
      palette: () => host.plot().palette,
      measure: (text, font) => host.plot().measure(text, font),
      driver: (name) => {
        const plot = host.plot();
        const look = plot.lookOf(name);
        return look && { colour: look.colour, weight: plot.palette!.lineWeight + look.weight, dash: look.dash };
      },
      go: (at) => host.go(at),
      bring: (start, end) => host.bring(start, end),
      rest: (at) => host.rest(at),
      lit: (i) => this.#light(i),
    });
    this.#cells.onScroll(() => this.follow());
    this.#moment = new Moment(host);
    this.#what.append(this.#cells.el, this.#figures, this.#notes, this.#words, this.#linked, this.#moment.el);
    this.#what.addEventListener("scroll", () => {
      this.#down = this.#what.scrollTop;
      this.follow();
    }, { passive: true });
    this.#beam.setAttribute("aria-hidden", "true");
    this.#beam.classList.add("beam");
    this.#one.classList.add("lit");
    this.#beam.append(this.#spread, this.#one);
    this.#back = iconButton("left", "Back to the list", "list", () => host.toList());
    this.#back.classList.add("to-list");
    this.#back.hidden = true;
    const shut = iconButton("close", "Shut", "shut", () => host.shut());
    shut.classList.add("shut");
    this.#told.setAttribute("role", "status");
    if (kept) this.#stepsBox.hidden = true;
    card.append(this.#beam, this.#back, this.#who, this.#what, ...(kept ? [] : [shut, this.#told]));
    for (const part of [card, this.#who, this.#what, this.#cells.el, this.#moment.el]) this.#fits.observe(part);
  }

  /** Whether anything stands on it. */
  get full(): boolean {
    return this.#selected !== null || this.#noted !== null || this.#pair !== null || this.#why !== null;
  }

  get selected(): Selected | null {
    return this.#noted || this.#pair ? null : this.#selected;
  }

  get pair(): PairShown | null {
    return this.#pair;
  }

  /** The citation of the item selected, if any. */
  get citation(): string | null {
    return this.#selected?.citation ?? null;
  }

  /** Whether it shows a note. */
  get noted(): boolean {
    return this.#noted !== null;
  }

  /** When the note or the pair it shows lies, if it shows one. */
  get span(): NoteSpan | null {
    return (this.#noted ?? this.#pair)?.span ?? null;
  }

  shows(id: string): boolean {
    return this.#noted?.id === id;
  }

  /** Has form `f` stand in place of what is selected, or with null, that again. */
  set form(f: NoteForm | null) {
    if (this.#form) {
      this.#fits.unobserve(this.#form.fields);
      this.#form.who.remove();
      this.#form.what.remove();
    }
    this.#form = f;
    this.#ask.shut();
    this.el.classList.toggle("writing", f !== null);
    this.el.setAttribute("aria-label", f ? "A note" : "Selected");
    this.#down = f ? 0 : this.#what.scrollTop;
    if (f) {
      f.what.addEventListener("scroll", () => {
        this.#down = f.what.scrollTop;
        this.follow();
      }, { passive: true });
      this.el.append(f.who, f.what);
      this.#fits.observe(f.fields);
    }
    this.#fit();
  }

  /** Where a list lies behind it, as on a phone, it says the way back to it. */
  set behind(list: boolean) {
    this.#back.hidden = !list;
  }

  /** Whether it is the one to be kept beside the next. */
  set pinned(is: boolean) {
    press(this.#pin, is);
  }

  setSelected(s: Selected | null, why: string | null): void {
    this.#selected = s;
    this.#why = s ? null : why;
    // Why an item asked for isn't there is said over a note, too.
    if (this.#why !== null) this.#noted = null;
    if (s !== null || this.#why !== null) this.#pair = null;
    if (JSON.stringify([s, this.#why]) !== this.#shown) this.render();
    else this.steps();
  }

  /** The note shown on the plot, in the selected item's place, or none. */
  setNote(n: NoteShown | null): void {
    if (JSON.stringify(n) === JSON.stringify(this.#noted)) return;
    if (this.#noted?.id !== n?.id) this.#ask.shut();
    [this.#noted, this.#meanwhile] = [n, null];
    if (n) this.#pair = null;
    this.render();
  }

  /** The pair selected, or none. The same one, said otherwise, keeps what happened meanwhile. */
  setPair(p: PairShown | null): void {
    if (JSON.stringify(p) === JSON.stringify(this.#pair)) return;
    if (p) {
      this.#ask.shut();
      this.#noted = this.#why = null;
    }
    if (p?.start !== this.#pair?.start || p?.end !== this.#pair?.end) this.#meanwhile = null;
    this.#pair = p;
    this.render();
  }

  setMoment(m: MomentAnswer | null): void {
    this.#meanwhile = m;
    if (!this.#noted && !this.#pair) return;
    this.#sayMoment();
    this.#moment.drawn();
  }

  /** The analyses as bound changed: the item's is at another place, or gone. */
  moved(place: (k: number) => number | null): void {
    this.#selected = this.#selected && moved(this.#selected, place);
    this.#shown = "";
    this.render();
  }

  empty(): void {
    this.#ask.shut();
    this.#selected = this.#noted = this.#pair = this.#why = null;
    this.#shown = "";
    this.render();
  }

  /** Previous, next and its place as they are now, and whether A and B are on its ends. */
  steps(): void {
    const { previous, next } = this.#steps;
    const focused = (this.el.getRootNode() as ShadowRoot).activeElement;
    previous.disabled = !this.#host.canStep("previous");
    next.disabled = !this.#host.canStep("next");
    if (focused === previous && previous.disabled) (next.disabled ? this.el : next).focus({ preventScroll: true });
    else if (focused === next && next.disabled) (previous.disabled ? this.el : previous).focus({ preventScroll: true });
    const s = this.selected;
    const place = this.#host.place() ?? s?.nth ?? null;
    const says = place ? `${place[0].toLocaleString("en-US")} of ${place[1].toLocaleString("en-US")}` : "";
    // By how many there are, so that a step moves neither arrow.
    this.#stepsBox.classList.toggle("long", place !== null && place[1] > 9999);
    if (this.#place.textContent !== says) {
      const [n, of] = says.split(" of ");
      this.#place.replaceChildren(...(place ? [el("b", null, n), " ", el("span", "of", `of ${of}`)] : []));
    }
    this.marksChanged();
  }

  /** The cursors changed: whether A and B are on its ends. */
  marksChanged(): void {
    const ends = this.#ends;
    press(this.#measure, ends !== null && this.#host.measured(...ends));
    if (this.#form) this.follow();
  }

  /** The ends of what it shows, where that lasts. */
  get #ends(): readonly [number, number] | null {
    const s = this.selected;
    const { span } = this;
    if (span) return span.end > span.start ? [span.start, span.end] : null;
    return s && [s.start, s.frameEnd];
  }

  #askRemove(): void {
    const n = this.#noted;
    if (!n) return;
    this.#ask.ask(
      "Remove this note?",
      { says: "Remove it", run: () => this.#host.removeNote(n.id) },
      { says: "Keep it", run: () => this.#remove.focus({ preventScroll: true }) },
    );
  }

  /** What stands on it, drawn again: the control the focus is on keeps it, by its name. */
  render(): void {
    const [n, p] = [this.#noted, this.#pair];
    const s = this.selected;
    const active = (this.el.getRootNode() as ShadowRoot | Document).activeElement as HTMLElement | null;
    const focused = active && this.el.contains(active) ? (active.dataset.key ?? null) : null;
    this.#shown = JSON.stringify([s, this.#why]);
    this.el.classList.toggle("of-note", n !== null);
    const wrong = s?.error != null && !s.error.expected;
    const mark: IconName = n ? "notes" : p ? "pairs" : wrong ? "errors" : s ? this.#host.analysis(s.analysis).icon : "find";
    const heading = (n ?? p ?? s)?.heading ?? "Not here";
    if (this.#title.dataset.mark !== mark) {
      this.#title.dataset.mark = mark;
      // The heading stays where it is: moved, it would drop the focus.
      this.#title.querySelector(":scope > .ic")?.remove();
      this.#title.prepend(icon(mark));
    }
    this.#title.classList.toggle("wrong", wrong);
    write(this.#heading, heading, s ? [heading, this.#host.analysis(s.analysis).name, s.citation].join("\n") : heading);
    const expected = s?.error?.expected ? s.error : null;
    if (expected) {
      this.#expects.title = `You expect these: ${expected.says}. Press to count them as errors again.`;
      this.#heading.before(this.#expects);
    } else this.#expects.remove();
    this.#title.classList.toggle("is-expected", expected !== null);
    const [start, long] = (n ?? p)?.when ?? timesOf(s?.when ?? "");
    write(this.#start, start);
    write(this.#long, long ?? "");
    const writes = this.#host.mayWrite();
    const [notes, changes] = [writes && (s !== null || p !== null || n?.own === false), writes && n?.own === true];
    this.el.classList.toggle("takes-note", notes || changes);
    const about = n ? "Write one of your own about it: its program writes this one again each time it runs" : "Write a note about it";
    if (this.#note.title !== about) this.#note.title = about;
    for (const [part, shows] of [[this.#start, start !== ""], [this.#note, notes], [this.#edit, changes], [this.#remove, changes], [this.#measure, this.#ends !== null], [this.#pin, s !== null], [this.#parent, !!s?.parent]] as const) {
      if (part.hidden === shows) part.hidden = !shows;
    }
    this.#put(this.#parent, s?.parent?.says, () => (s?.parent ? [icon("up"), el("span", null, s.parent.says)] : []));
    if (s?.parent) this.#parent.title = `Part of ${s.parent.says}`;
    this.#body(s, n, p);
    this.steps();
    // What it holds is drawn for the room it had: where that changes, its observer says so before
    // the frame is painted.
    this.#moment.drawn();
    this.follow();
    clearTimeout(this.#telling);
    const tell = n || p || s || this.#why !== null ? [heading, ...(expected ? ["expected"] : [])].join(", ") : "";
    this.#telling = setTimeout(() => this.#told.textContent !== tell && (this.#told.textContent = tell), TOLD_AFTER);
    // One that isn't here any more gives the focus to the card, not to the page.
    if (focused === null) return;
    const now = (this.el.getRootNode() as ShadowRoot | Document).activeElement;
    if (now && this.el.contains(now)) return;
    const again = [...this.el.querySelectorAll<HTMLElement>("[data-key]")].find((e) => e.dataset.key === focused && e.checkVisibility());
    (again ?? this.el).focus({ preventScroll: true });
  }

  #body(s: Selected | null, n: NoteShown | null, p: PairShown | null): void {
    // A cell that says only what the heading does gives way to the figures.
    const cells = p ? { citation: "", cells: p.cells, moreCells: 0, after: null, start: p.start, frameEnd: p.end } : s && !(saysItself(s) && s.fields.length > 0) ? s : null;
    this.#cells.el.hidden = cells === null;
    if (cells) this.#cells.show(cells);
    const fields = s?.fields ?? n?.about ?? [];
    this.#figures.hidden = fields.length === 0;
    this.#put(this.#figures, fields, () => (fields.length > 0 ? [figuresOf(fields)] : []));
    const notes = s ? this.#host.notesOn(s) : [];
    this.#put(this.#notes, notes, () => notes.map((note) => {
      const b = el("button", "link");
      b.type = "button";
      b.dataset.key = `note ${note.id}`;
      b.append(icon("notes"), note.words);
      if (note.measures !== null) b.append(this.#reads(note.id));
      b.addEventListener("click", () => this.#host.openNote(note.id));
      return b;
    }));
    const words: [cls: string | null, text: string][] = [];
    if (n && n.measures !== null) words.push(["reads", n.measures]);
    if (n?.text) words.push(["text", n.text]);
    if (this.#why !== null) words.push(["why", this.#why]);
    if (s) {
      if (s.cut) words.push(["status", CUT_WORDS[s.cut]]);
      else if (s.status !== "complete") words.push(["status", s.status]);
      if (s.marked) words.push(["marked", s.marked]);
      for (const u of s.unknowns) words.push(["unknown", u]);
      if (s.reading) words.push([null, "Still reading the decode: its neighbours and readers may be missing."]);
    }
    this.#put(this.#words, words, () => words.map(([cls, text]) => {
      if (cls !== "reads") return el("p", cls, text);
      const p = el("p", cls);
      p.append(this.#reads(n!.id));
      return p;
    }));
    this.#put(this.#linked, s && [s.links, s.readers, s.moreReaders], () => (s ? this.#links(s) : []));
    this.#sayMoment();
  }

  #sayMoment(): void {
    const [s, on] = [this.selected, this.span];
    const m = on ? this.#meanwhile : (s?.moment ?? null);
    const span: readonly [number, number] = on ? [on.start, on.end] : s ? [s.start, s.frameEnd] : [0, 0];
    const wrong = s?.error != null;
    if (this.#differs(this.#moment.el, [m, span, wrong])) this.#moment.show(m, span, wrong);
  }

  /** What each part was last drawn from. */
  readonly #from = new Map<HTMLElement, string>();

  #differs(part: HTMLElement, from: unknown): boolean {
    const is = JSON.stringify(from) ?? "";
    if (this.#from.get(part) === is) return false;
    this.#from.set(part, is);
    return true;
  }

  /** Has `part` hold what `make` makes of `from`, left as it is where it was made of the same. */
  #put(part: HTMLElement, from: unknown, make: () => Element[]): void {
    if (this.#differs(part, from)) part.replaceChildren(...make());
  }

  /** What note `id` measures, filled in once its edges are read. */
  #reads(id: string): HTMLElement {
    const reads = el("b", null);
    this.#host.readsOf(id).then((r) => (reads.textContent = r ?? ""), (e: unknown) => this.#host.fail(e));
    return reads;
  }

  /** What it names, and what reads it. */
  #links(s: Selected): HTMLElement[] {
    const link = (role: string | null, says: string, title: string, key: string, go: (() => void) | null) => {
      const box = el("span", null);
      if (role !== null) box.append(el("span", "quiet", role));
      if (!go) {
        box.append(says);
        box.title = title;
        return box;
      }
      const b = el("button", "link", says);
      b.type = "button";
      b.dataset.key = key;
      b.title = title;
      b.addEventListener("click", go);
      box.append(b);
      return box;
    };
    return [
      ...s.links.map((l) => {
        const { target } = l;
        // One the window's decode doesn't hold says no start: looked for by its citation.
        const go = target === null ? null : () => (target.start === null ? this.#host.follow(l.citation) : this.#host.go(target));
        return link(l.role, l.name ?? l.citation, l.citation, `link ${l.role} ${l.citation}`, go);
      }),
      ...s.readers.map((r) => link(null, r.title, r.fields.map(([name, v]) => `${name}: ${v}`).join("\n"), `reader ${r.title}`, () => this.#host.go(r.at))),
      ...(s.moreReaders ? [el("span", "quiet", s.moreReaders)] : []),
    ];
  }

  // Where it stands -----------------------------------------------------------------------------

  /** The room it has changed, or what stands in it. */
  #fit(): void {
    const { el: card } = this;
    const width = card.clientWidth;
    if (width === 0) {
      this.#box = null;
      return;
    }
    const narrow = card.closest(".narrow") !== null;
    const narrowed = !narrow && (this.#kept || this.el.classList.contains("beside-kept") || width < BESIDE);
    card.classList.toggle("narrowed", narrowed);
    card.style.setProperty("--names", `${(this.#column = this.#names())}px`);
    // What the lines from the plot go to: the form's fields, or an item's cells.
    const joined = this.#form?.fields ?? this.#cells.el;
    const beamed = !narrow && !narrowed && !joined.hidden;
    card.classList.toggle("beamed", beamed);
    const inner = this.#what.checkVisibility() && !narrow ? this.#what : card;
    const style = getComputedStyle(this.#what);
    const pad = narrow ? 28 : parseFloat(style.paddingLeft) + parseFloat(style.paddingRight);
    const room = Math.max(0, inner.clientWidth - pad);
    this.#cells.fit(room - 2);
    this.#moment.el.style.minHeight = "";
    const box = joined.getBoundingClientRect();
    const at = card.getBoundingClientRect().left;
    this.#box = beamed ? { left: box.left + 1 - at, width: this.#form ? box.width - 2 : room - 2, off: this.#host.plotAt() - at } : null;
    this.#moment.fit(room, this.#moment.el.clientHeight, narrow);
    this.follow();
  }

  /** How wide its left column is: as the names' over it, where those have the room for it. */
  #names(): number {
    return Math.max(200, Math.round(this.#host.column()));
  }

  /** The colours, the fonts, the rows' scales or the channels shown changed. */
  recoloured(): void {
    if (this.selected || this.#pair) this.#cells.recoloured();
    else if (!this.#noted) return;
    this.#moment.redraw();
  }

  #light(i: number | null): void {
    if (i === this.#lit) return;
    this.#lit = i;
    const c = i === null ? undefined : (this.selected ?? this.#pair)?.cells[i];
    this.#host.light(c ? [c.start, c.end] : null);
    this.follow();
  }

  /** The plot drew: the lines from the item's ends to the cells follow it. */
  follow(): void {
    if (this.#box && this.#names() !== this.#column) return this.#fit();
    const ends = this.#form?.ends ?? (this.#noted ? null : this.#ends);
    const box = this.#box;
    const [spread, one] = ends && box ? this.#lines(ends, box) : ["", ""];
    const says = `${spread}|${one}`;
    if (says === this.#drawn) return;
    this.#drawn = says;
    this.#spread.setAttribute("d", spread);
    this.#one.setAttribute("d", one);
  }

  #lines(ends: readonly [number, number], box: { readonly left: number; readonly width: number; readonly off: number }): [string, string] {
    const plot = this.#host.plot();
    const l = plot.layout;
    if (!l) return ["", ""];
    const [left, right] = [l.plotLeft + box.off, l.plotRight + box.off];
    const down = this.#down;
    const x = (tick: number) => plot.xAt(tick) + box.off;
    const [x0, x1] = [x(ends[0]), x(ends[1])];
    if (x1 < left || x0 > right || down >= BEAM) return ["", ""];
    const within = (v: number) => Math.max(left, Math.min(right, v));
    const beam = (from: number, to: number, l: number, r: number) => {
      const d = BEAM - down;
      const [f, t] = [n(within(from)), n(within(to))];
      return `M${f} 0C${f} ${n(d * 0.7)} ${n(l)} ${n(d * 0.3)} ${n(l)} ${n(d)}H${n(r)}C${n(r)} ${n(d * 0.3)} ${t} ${n(d * 0.7)} ${t} 0Z`;
    };
    const spread = beam(x0, Math.max(x1, x0 + 1), box.left, box.left + box.width);
    const edge = this.#lit === null || this.#form ? undefined : this.#cells.edges().get(this.#lit);
    if (!edge || x1 - x0 < JOINED) return [spread, ""];
    return [spread, beam(x(edge.start), x(edge.end), box.left + edge.x0, box.left + edge.x1)];
  }
}

const n = (v: number): string => String(Math.round(v * 10) / 10);

function press(b: HTMLButtonElement, is: boolean): void {
  if (b.getAttribute("aria-pressed") !== String(is)) b.setAttribute("aria-pressed", String(is));
}

/** Has `e` say `text`, and `title` on hover, touching neither where it does already. */
function write(e: HTMLElement, text: string, title = ""): void {
  if (e.textContent !== text) e.textContent = text;
  if (e.title !== title && title !== "") e.title = title;
}

/** A button that is a mark and its word. */
function act(mark: IconName, says: string, key: string, title: string, press: () => void): HTMLButtonElement {
  const b = el("button", null);
  b.type = "button";
  b.dataset.key = key;
  b.title = title;
  b.append(icon(mark), says);
  b.addEventListener("click", press);
  return b;
}

function figuresOf(fields: readonly (readonly [string, string])[]): HTMLElement {
  const dl = el("dl", null);
  for (const [name, value] of fields) {
    const pair = el("div", null);
    pair.append(el("dt", null, name), el("dd", null, value));
    dl.append(pair);
  }
  return dl;
}

/** An error whose kind is of the analysis now at `analysis`. */
function errorAt(e: NonNullable<Selected["error"]>, analysis: number): Selected["error"] {
  return typeof e.of === "object" && "kind" in e.of ? { ...e, of: { kind: { ...e.of.kind, analysis } } } : e;
}

/** `s` with each analysis it names at `place` of its place: none where its own is left out, and
 * no target where a link's is. */
function moved(s: Selected, place: (k: number) => number | null): Selected | null {
  const analysis = place(s.analysis);
  if (analysis === null) return null;
  const at = <A extends ItemAt | null>(a: A): A | null => {
    const k = a && place(a.analysis);
    return a && k !== null ? { ...a, analysis: k } : null;
  };
  const parent = at(s.parent?.at ?? null);
  return {
    ...s,
    analysis,
    cells: s.cells.map((c) => ({ ...c, part: at(c.part) })),
    after: at(s.after),
    parent: parent && s.parent && { ...s.parent, at: parent },
    error: s.error && errorAt(s.error, analysis),
    moment: s.moment && {
      ...s.moment,
      wires: s.moment.wires.map((w) => {
        const by = w.paint && place(w.paint.by);
        return { ...w, paint: w.paint && by !== null ? { ...w.paint, by } : null };
      }),
      beside: s.moment.beside.flatMap((b) => {
        const k = place(b.analysis);
        return k === null ? [] : [{ ...b, analysis: k, at: at(b.at) }];
      }),
    },
    links: s.links.map((l) => ({ ...l, target: at(l.target) })),
    readers: s.readers.flatMap((r) => {
      const to = at(r.at);
      return to ? [{ ...r, at: to }] : [];
    }),
    previous: at(s.previous),
    next: at(s.next),
    inRow: { previous: at(s.inRow.previous), next: at(s.inRow.next) },
  };
}
