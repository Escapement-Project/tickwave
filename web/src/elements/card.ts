// The card of the item, the note or the pair of edges selected, under a view's rows: at its left what
// it is, when, and with the full tools what can be done with it (card-acts.ts), and beside that its
// cells (cells.ts), joined to the stretch of the plot they were read from, and its figures. An item's
// words come from the decode worker's answer, a pair's from its list.

import type { ItemAt, MomentAnswer, Selected } from "../decode/protocol.ts";
import type { Plot } from "../render/plot.ts";
import { ACTS_CSS, CardActs, type ActsHost } from "./card-acts.ts";
import { Cells, CELLS_CSS, saysItself, type CellsHost } from "./cells.ts";
import { FADES_CSS } from "./fades.ts";
import { CUT_WORDS } from "./ends.ts";
import { el } from "./dom.ts";
import { icon, iconButton, type IconName } from "./icons.ts";
import { itemOf, type ItemOf } from "./item-menu.ts";
import { asksForMenu, placeAt, type Point } from "./menu.ts";
import { NOTE_FORM_CSS, type NoteForm } from "./note-form.ts";
import type { NoteSpan } from "./note-moment.ts";
import type { PairShown } from "./pair-list.ts";
import { of, tr } from "../tr.ts";

/** An annotation as its card shows it: its label, or its id where it has none, when it starts and
 * how long it lasts, and its text. */
export interface NoteShown {
  readonly id: string;
  /** It is in the hand-written file, where a reader can change it. */
  readonly own: boolean;
  /** Whether it can be taken out. */
  readonly removes: boolean;
  /** The program that wrote it writes it again each time it runs. */
  readonly again: boolean;
  readonly heading: string;
  readonly when: readonly [string, string | null];
  readonly span: NoteSpan;
  readonly text: string | null;
  /** The figures it states, by name; then its id where that isn't its heading, its kind, its channels,
   * and the program that wrote it. */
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
export interface CardHost extends Omit<CellsHost, "go" | "lit" | "rest" | "palette" | "measure" | "driver"> {
  plot(): Plot;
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
  /** Opens its decoder's list at `at`, where the parts without a cell begin; null without lists. */
  readonly rest: ((at: ItemAt | null) => void) | null;
  /** The notes that lie in the item, those that name it first. */
  notesOn(s: Selected): readonly NoteOf[];
  /** What note `id` measures, in words. */
  readsOf(id: string): Promise<string | null>;
  openNote(id: string): void;
  /** Opens the menu of an item at a point on screen, `back` giving the focus back. */
  menu(of: ItemOf, at: Point, back: () => void): void;
  /** Opens that of note `id`. */
  noteMenu(id: string, at: Point, back: () => void): void;
  /** The left edge of the plot's box on screen. */
  plotAt(): number;
  /** The width of the names' column over it, CSS pixels. */
  column(): number;
  /** The pointer is on a cell that was read from [start, end), or on none. */
  light(stretch: readonly [number, number] | null): void;
  shut(): void;
  fail(e: unknown): void;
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
.card .spans { display: flex; flex-wrap: wrap; gap: 0 10px; font-size: 11.5px; font-family: var(--font-figures, monospace); white-space: nowrap; }
.card .spans .long { color: var(--ink-2, GrayText); }
.card button { font: inherit; color: inherit; cursor: pointer; }
.card button.link { min-height: 0; margin: 0; padding: 0; border: 0; background: none; text-align: left; text-decoration: underline; text-underline-offset: .2em; }
.card button.link:hover { background: var(--wash, transparent); }
.card .spans .link { font-family: inherit; }
.card .parent { display: inline-flex; align-items: center; gap: 4px; max-width: 100%; height: 26px; min-height: 0; padding: 0 8px 0 3px; margin-left: -4px; border-color: transparent; background: none; }
.card .parent span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-family: var(--font-figures, monospace); }
.card > .what { display: flex; flex-direction: column; gap: 9px; min-width: 0; min-height: 0; box-sizing: border-box; padding: ${BEAM}px 42px 8px 0; overflow: hidden auto; scrollbar-width: thin; }
.card > .told { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
.card.of-note .figures { order: 1; }
.card.of-note .named { font-family: inherit; }
.card > .shut { position: absolute; right: 7px; top: 14px; z-index: 3; display: flex; align-items: center; justify-content: center; width: 28px; height: 28px; min-height: 0; padding: 0; border: 0; border-radius: 6px; background: none; }
@media (pointer: coarse) { .card > .shut { right: 1px; } }
.card > .shut:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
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
.card.narrowed > .what { padding: 0 14px 8px; overflow: visible; }
.card.kept { border-left: 1px solid var(--rule, GrayText); background: color-mix(in srgb, var(--page, Canvas) 70%, var(--sunken, Canvas)); }
.narrow .card { display: flex; flex-direction: column; overflow: hidden auto; }
.narrow .card > .who, .narrow .card > .what { display: contents; }
.narrow .card > .who > *, .narrow .card > .what > * { flex: none; margin-left: 14px; margin-right: 14px; }
.narrow .card > .shut { top: 2px; right: 4px; width: 40px; height: 40px; }
.narrow .card .named { order: -1; min-height: 0; margin-bottom: 2px; }
.narrow .card .spans { margin-bottom: 8px; font-size: 14px; }
.narrow .card .parent { order: 4; max-width: calc(100% - 28px); height: 38px; margin-bottom: 12px; align-self: flex-start; }
.narrow .card > .what > :not(.moment) { margin-bottom: 8px; }
.card.writing > :is(.who, .what):not(.of-form), .card.writing > .shut { display: none; }
${CELLS_CSS}${FADES_CSS}`;

/** What it needs besides with the full tools. */
export const CARD_TOOLS_CSS = `${ACTS_CSS}${NOTE_FORM_CSS}`;

/** An item's time in its two words: when it starts, and how long it lasts where its end is known. */
export function timesOf(when: string): readonly [string, string | null] {
  // `present::when` writes them, a no-break space inside each figure.
  const at = when.indexOf(" for ");
  return at < 0 ? [when, null] : [when.slice(0, at), when.slice(at + 5)];
}

export class Card {
  readonly el = el("section", "card");
  readonly #host: CardHost;
  readonly #acts: CardActs | null;
  /** Whether it is the one kept beside the next: it stands still, and has neither steps nor lines
   * from the plot. */
  readonly #kept: boolean;
  readonly #who = el("div", "who");
  readonly #what = el("div", "what");
  readonly #title = el("h3", "named");
  readonly #heading = el("span", "heading");
  readonly #start = el("button", "link");
  readonly #long = el("span", "long");
  /** The heading of what is selected, for a screen reader. */
  readonly #told = el("span", "told");
  #telling: ReturnType<typeof setTimeout> | undefined;
  readonly #parent = el("button", "parent");
  readonly #cells: Cells;
  readonly #figures = el("div", "figures");
  readonly #notes = el("div", "notes");
  readonly #words = el("div", "prose");
  readonly #linked = el("div", "linked");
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

  constructor(host: CardHost, acts: ActsHost | null, kept = false) {
    [this.#host, this.#kept] = [host, kept];
    const { el: card } = this;
    card.setAttribute("part", kept ? "details kept" : "details");
    card.setAttribute("aria-label", kept ? tr("Kept beside") : tr("Selected"));
    card.classList.toggle("kept", kept);
    card.tabIndex = -1;
    this.#heading.tabIndex = 0;
    this.#heading.setAttribute("aria-haspopup", "menu");
    asksForMenu(this.#title, (at) => {
      const [s, n] = [this.selected, this.#noted];
      const where = [at ?? placeAt(this.#heading), () => this.#heading.focus({ preventScroll: true })] as const;
      if (n) host.noteMenu(n.id, ...where);
      else if (s) host.menu(itemOf(s), ...where);
      return n !== null || s !== null;
    });
    this.#title.append(this.#heading);
    this.#start.type = "button";
    this.#start.dataset.key = "start";
    this.#start.title = tr("Zoom to it");
    this.#start.addEventListener("click", () => (kept ? this.#selected && host.go(itemOf(this.#selected).at) : host.frame()));
    const when = el("div", "spans");
    when.append(this.#start, this.#long);
    const of = this;
    this.#acts = acts && new CardActs(acts, card, {
      get noted() {
        return of.#noted;
      },
      get selected() {
        return of.selected;
      },
      get ends() {
        return of.#ends;
      },
    }, kept);
    this.#parent.type = "button";
    this.#parent.dataset.key = "parent";
    this.#parent.addEventListener("click", () => this.#selected?.parent && host.go(this.#selected.parent.at));
    const own = this.#acts;
    this.#who.append(this.#title, when, ...(own ? [own.stepper, own.el, own.ask.el] : []), this.#parent);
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
      rest: host.rest,
      lit: (i) => this.#light(i),
    });
    this.#cells.onScroll(() => this.follow());
    this.#what.append(this.#cells.el, this.#figures, this.#notes, this.#words, this.#linked, ...(own ? [own.moment.el] : []));
    this.#what.addEventListener("scroll", () => {
      this.#down = this.#what.scrollTop;
      this.follow();
    }, { passive: true });
    this.#beam.setAttribute("aria-hidden", "true");
    this.#beam.classList.add("beam");
    this.#one.classList.add("lit");
    this.#beam.append(this.#spread, this.#one);
    const shut = iconButton("close", tr("Shut"), "shut", () => host.shut());
    shut.classList.add("shut");
    this.#told.setAttribute("role", "status");
    card.append(this.#beam, ...(own ? [own.back] : []), this.#who, this.#what, ...(kept ? [] : [shut, this.#told]));
    for (const part of [card, this.#who, this.#what, this.#cells.el, ...(own ? [own.moment.el] : [])]) this.#fits.observe(part);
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
    this.#acts?.ask.shut();
    this.el.classList.toggle("writing", f !== null);
    this.el.setAttribute("aria-label", f ? tr("A note") : tr("Selected"));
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
    if (this.#acts) this.#acts.back.hidden = !list;
  }

  /** Whether it is the one to be kept beside the next. */
  set pinned(is: boolean) {
    if (this.#acts) this.#acts.pinned = is;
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
    if (this.#noted?.id !== n?.id) this.#acts?.ask.shut();
    [this.#noted, this.#meanwhile] = [n, null];
    if (n) this.#pair = null;
    this.render();
  }

  /** The pair selected, or none. The same one, said otherwise, keeps what happened meanwhile. */
  setPair(p: PairShown | null): void {
    if (JSON.stringify(p) === JSON.stringify(this.#pair)) return;
    if (p) {
      this.#acts?.ask.shut();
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
    this.#acts?.moment.drawn();
  }

  /** The analyses as bound changed: the item's is at another place, or gone. */
  moved(place: (k: number) => number | null): void {
    this.#selected = this.#selected && moved(this.#selected, place);
    this.#shown = "";
    this.render();
  }

  empty(): void {
    this.#acts?.ask.shut();
    this.#selected = this.#noted = this.#pair = this.#why = null;
    this.#shown = "";
    this.render();
  }

  /** What steps from it can do changed, or its place, or the cursors. */
  steps(): void {
    this.#acts?.steps();
    if (this.#form) this.follow();
  }

  /** The cursors changed: whether A and B are on its ends. */
  marksChanged(): void {
    this.#acts?.marks();
    if (this.#form) this.follow();
  }

  /** The ends of what it shows, where that lasts. */
  get #ends(): readonly [number, number] | null {
    const s = this.selected;
    const { span } = this;
    if (span) return span.end > span.start ? [span.start, span.end] : null;
    return s && [s.start, s.frameEnd];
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
    const heading = (n ?? p ?? s)?.heading ?? tr("Not here");
    if (this.#title.dataset.mark !== mark) {
      this.#title.dataset.mark = mark;
      // The heading stays where it is: moved, it would drop the focus.
      this.#title.querySelector(":scope > .ic")?.remove();
      this.#title.prepend(icon(mark));
    }
    this.#title.classList.toggle("wrong", wrong);
    write(this.#heading, heading, s ? [heading, this.#host.analysis(s.analysis).name, s.citation].join("\n") : (p?.whole ?? heading));
    const expected = s?.error?.expected ? s.error : null;
    const [start, long] = (n ?? p)?.when ?? timesOf(s?.when ?? "");
    write(this.#start, start);
    write(this.#long, long ?? "");
    for (const [part, shows] of [[this.#start, start !== ""], [this.#parent, !!s?.parent]] as const) {
      if (part.hidden === shows) part.hidden = !shows;
    }
    this.#acts?.render(p !== null, this.#heading);
    this.#put(this.#parent, s?.parent?.says, () => (s?.parent ? [icon("up"), el("span", null, s.parent.says)] : []));
    if (s?.parent) this.#parent.title = tr("Part of {name}", { name: s.parent.says });
    this.#body(s, n, p);
    this.steps();
    // What it holds is drawn for the room it had: where that changes, its observer says so before
    // the frame is painted.
    this.#acts?.moment.drawn();
    this.follow();
    clearTimeout(this.#telling);
    const tell = n || p || s || this.#why !== null ? [p?.whole ?? heading, ...(expected ? [tr("expected")] : [])].join(", ") : "";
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
      if (s.cut) words.push(["status", of(CUT_WORDS[s.cut])]);
      else if (s.status !== "complete") words.push(["status", s.status]);
      if (s.marked) words.push(["marked", s.marked]);
      for (const u of s.unknowns) words.push(["unknown", u]);
      if (s.reading) words.push([null, tr("Still reading the decode: its neighbours and readers may be missing.")]);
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
    const moment = this.#acts?.moment;
    if (!moment) return;
    const [s, on] = [this.selected, this.span];
    const m = on ? this.#meanwhile : (s?.moment ?? null);
    const span: readonly [number, number] = on ? [on.start, on.end] : s ? [s.start, s.frameEnd] : [0, 0];
    const wrong = s?.error != null;
    if (this.#differs(moment.el, [m, span, wrong])) moment.show(m, span, wrong);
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
    const box = joined.getBoundingClientRect();
    const at = card.getBoundingClientRect().left;
    this.#box = beamed ? { left: box.left + 1 - at, width: this.#form ? box.width - 2 : room - 2, off: this.#host.plotAt() - at } : null;
    const moment = this.#acts?.moment;
    if (moment) {
      moment.el.style.minHeight = "";
      moment.fit(room, moment.el.clientHeight, narrow);
    }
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
    this.#acts?.moment.redraw();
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
    const ends = this.#form ? this.#form.ends : this.#noted ? null : (this.#cells.span ?? this.#ends);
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

/** Has `e` say `text`, and `title` on hover, touching neither where it does already. */
function write(e: HTMLElement, text: string, title = ""): void {
  if (e.textContent !== text) e.textContent = text;
  if (e.title !== title && title !== "") e.title = title;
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
