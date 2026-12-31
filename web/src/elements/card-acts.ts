// What a card (card.ts) has where its view has the full tools: the arrows to what stands before and
// after, what can be done with what is selected, the way back to a list, and what else happened then
// (moment.ts).

import type { GroupKey, Selected } from "../decode/protocol.ts";
import { Ask } from "./ask.ts";
import type { NoteShown } from "./card.ts";
import { el } from "./dom.ts";
import { icon, iconButton, type IconName } from "./icons.ts";
import { Moment, MOMENT_CSS, type MomentHost } from "./moment.ts";
import { eitherSide, tr, trParts } from "../tr.ts";

/** What they ask of the view. */
export interface ActsHost extends MomentHost {
  /** Shows the item's or the note's neighbour, and whether it can. */
  step(which: "previous" | "next"): void;
  canStep(which: "previous" | "next"): boolean;
  /** Its place in the list open, where that holds it. */
  place(): readonly [number, number] | null;
  /** Puts A and B on its ends, or takes them away where they are there. */
  measure(start: number, end: number): void;
  measured(start: number, end: number): boolean;
  /** Has the errors of group `of` expected, or no more. */
  expect(of: GroupKey, expects: boolean): void;
  /** Whether a reader can write notes. */
  mayWrite(): boolean;
  /** Begins a note about note `id`, or with null about the item or the pair selected. */
  writeNote(id: string | null): void;
  editNote(id: string): void;
  removeNote(id: string): void;
  /** Keeps the card beside the next one, or lets it go. */
  pin(): void;
  /** Goes back to the list it was opened from. */
  toList(): void;
}

/** What the card shows. */
export interface ActsOf {
  readonly noted: NoteShown | null;
  readonly selected: Selected | null;
  /** The ends of what it shows, where that lasts. */
  readonly ends: readonly [number, number] | null;
}

export const ACTS_CSS = `
/* The words go round what stands beside them, whose room they need below it. */
.card .named.is-expected { display: flow-root; max-height: 40px; overflow: hidden; }
.card .named.is-expected .ic { float: left; margin-right: 7px; }
.card .named.is-expected > .ic { margin-bottom: 22px; }
.card .named.is-expected .heading { display: block; overflow: clip; max-height: 40px; }
.card .expects { float: right; margin-left: 8px; }
.card .stepper { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; align-self: stretch; max-width: 216px; }
.card .stepper button { display: inline-flex; align-items: center; justify-content: center; gap: 3px; height: 28px; min-height: 0; padding: 0 6px; }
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
.card.of-note .moment { order: 2; }
.card > .to-list { position: absolute; left: 6px; top: 12px; z-index: 3; }
.card:has(> .to-list:not([hidden])) > .who { padding-left: 40px; }
.card.narrowed .stepper { flex: 0 0 200px; }
.narrow .card .stepper { order: -2; margin: 2px 52px 6px 8px; min-height: 40px; }
/* Beside the way back to a list there is less room for it. */
:is(.narrow .card, .card:has(> .to-list:not([hidden]))) .stepper kbd { display: none; }
.narrow .card > .to-list { top: 2px; left: 4px; }
.narrow .card:has(> .to-list:not([hidden])) .stepper { margin-left: 48px; }
.narrow .card .stepper button { height: 40px; min-width: 42px; }
.narrow .card .acts { order: 3; margin-top: 10px; margin-bottom: 14px; gap: 6px; }
.narrow .card .acts button:not(.sq) { height: 42px; padding: 0 14px 0 11px; }
.narrow .card .acts .pin { display: none; }
.narrow .card .acts .sq { width: 42px; height: 42px; border-color: var(--rule, GrayText); }
/* On a phone what a reader writes with stands beside the arrows, the first line of a card. */
.narrow .card .acts :is([data-key=note], [data-key=edit], [data-key=remove]) { position: absolute; top: 2px; right: 48px; height: 40px; }
.narrow .card .acts :is([data-key=edit], [data-key=remove]) { width: 38px; border-color: transparent; }
.narrow .card .acts [data-key=edit] { right: 88px; }
.narrow .card.agents .acts [data-key=note] { right: 88px; width: 38px; padding: 0; gap: 0; justify-content: center; border-color: transparent; font-size: 0; }
.narrow .card.takes-note .stepper { margin-right: 132px; }
:is(.narrow .card, .card:has(> .to-list:not([hidden]))) .stepper .place { white-space: normal; line-height: 14px; }
.card.writing > .to-list { display: none; }
${MOMENT_CSS}`;

export class CardActs {
  readonly stepper = el("div", "stepper");
  readonly el = el("div", "acts");
  readonly ask: Ask;
  readonly back: HTMLButtonElement;
  readonly moment: Moment;
  readonly #host: ActsHost;
  readonly #card: HTMLElement;
  readonly #of: ActsOf;
  readonly #previous: HTMLButtonElement;
  readonly #next: HTMLButtonElement;
  readonly #place = el("span", "place");
  readonly #expects = el("button", "expects");
  readonly #note: HTMLButtonElement;
  readonly #edit: HTMLButtonElement;
  readonly #remove: HTMLButtonElement;
  readonly #measure: HTMLButtonElement;
  readonly #pin: HTMLButtonElement;

  /** Those of `card`, which shows `of` as it now is; or of the one `kept` beside it. */
  constructor(host: ActsHost, card: HTMLElement, of: ActsOf, kept: boolean) {
    [this.#host, this.#card, this.#of] = [host, card, of];
    this.#expects.type = "button";
    this.#expects.dataset.key = "expects";
    this.#expects.setAttribute("aria-pressed", "true");
    this.#expects.append(icon("expected"), tr("expected"));
    this.#expects.addEventListener("click", () => of.selected?.error && host.expect(of.selected.error.of, false));
    const step = (which: "previous" | "next", key: string) => {
      const b = iconButton(which === "previous" ? "left" : "right", which === "previous" ? tr("Previous") : tr("Next"), which, () => host.step(which));
      b.className = "";
      b.setAttribute("aria-keyshortcuts", key);
      const k = el("kbd", null, key);
      k.setAttribute("aria-hidden", "true");
      if (which === "previous") b.prepend(k);
      else b.append(k);
      return b;
    };
    [this.#previous, this.#next] = [step("previous", "P"), step("next", "N")];
    this.stepper.append(this.#previous, this.#place, this.#next);
    this.stepper.hidden = kept;
    this.#note = act("addnote", tr("Note"), "note", "", () => host.writeNote(of.noted?.id ?? null));
    this.#edit = iconButton("edit", tr("Change the note"), "edit", () => of.noted && host.editNote(of.noted.id));
    this.#remove = iconButton("bin", tr("Remove the note"), "remove", () => this.#askRemove());
    this.#measure = act("marks", tr("Measure"), "measure", tr("Put A and B on its ends"), () => of.ends && host.measure(...of.ends));
    this.#pin = iconButton("pin", kept ? tr("Let it go") : tr("Keep it beside the next one"), "pin", () => host.pin());
    this.#pin.classList.add("pin");
    this.#pin.setAttribute("aria-pressed", String(kept));
    this.el.append(this.#note, this.#edit, this.#remove, this.#measure, this.#pin);
    this.ask = new Ask(this.el);
    this.moment = new Moment(host);
    this.back = iconButton("left", tr("Back to the list"), "list", () => host.toList());
    this.back.classList.add("to-list");
    this.back.hidden = true;
  }

  /** Whether the card is the one to be kept beside the next. */
  set pinned(is: boolean) {
    press(this.#pin, is);
  }

  /** Previous, next and its place as they are now, and whether A and B are on its ends. */
  steps(): void {
    const [previous, next, card] = [this.#previous, this.#next, this.#card];
    const focused = (card.getRootNode() as ShadowRoot).activeElement;
    previous.disabled = !this.#host.canStep("previous");
    next.disabled = !this.#host.canStep("next");
    if (focused === previous && previous.disabled) (next.disabled ? card : next).focus({ preventScroll: true });
    else if (focused === next && next.disabled) (previous.disabled ? card : previous).focus({ preventScroll: true });
    const place = this.#host.place() ?? this.#of.selected?.nth ?? null;
    // By how many there are, so that a step moves neither arrow.
    this.stepper.classList.toggle("long", place !== null && place[1] > 9999);
    const key = place?.join() ?? "";
    if ((this.#place.dataset.says ?? "") !== key) {
      this.#place.dataset.says = key;
      this.#place.replaceChildren();
      if (place) {
        const [n, all] = place.map((v) => v.toLocaleString("en-US"));
        const [before, after] = eitherSide(trParts("{n} of {all}"), "n", { all });
        this.#place.append(before, el("b", null, n), " ", el("span", "of", after.trimStart()));
      }
    }
    this.marks();
  }

  /** The cursors changed: whether A and B are on its ends. */
  marks(): void {
    const { ends } = this.#of;
    press(this.#measure, ends !== null && this.#host.measured(...ends));
  }

  /** Shows what can be done with what the card shows, a pair with `pair`, under `heading`. */
  render(pair: boolean, heading: HTMLElement): void {
    const [n, s] = [this.#of.noted, this.#of.selected];
    const expected = s?.error?.expected ? s.error : null;
    if (expected) {
      this.#expects.title = tr("You expect these: {what}. Press to count them as errors again.", { what: expected.says });
      heading.before(this.#expects);
    } else this.#expects.remove();
    heading.parentElement!.classList.toggle("is-expected", expected !== null);
    const writes = this.#host.mayWrite();
    const [notes, changes] = [writes && (s !== null || pair || n?.own === false), writes && n?.own === true];
    const removes = writes && n?.removes === true;
    this.#card.classList.toggle("takes-note", notes || changes);
    this.#card.classList.toggle("agents", removes && !changes);
    const about = !n ? tr("Write a note about it") : n.again ? tr("Write one of your own about it: its program writes this one again each time it runs") : tr("Write one of your own about it");
    if (this.#note.title !== about) this.#note.title = about;
    for (const [part, shows] of [[this.#note, notes], [this.#edit, changes], [this.#remove, removes], [this.#measure, this.#of.ends !== null], [this.#pin, s !== null]] as const) {
      if (part.hidden === shows) part.hidden = !shows;
    }
  }

  #askRemove(): void {
    const n = this.#of.noted;
    if (!n) return;
    this.ask.ask(
      tr("Remove this note?"),
      { says: tr("Remove it"), run: () => this.#host.removeNote(n.id) },
      { says: tr("Keep it"), run: () => this.#remove.focus({ preventScroll: true }) },
    );
  }
}

function press(b: HTMLButtonElement, is: boolean): void {
  if (b.getAttribute("aria-pressed") !== String(is)) b.setAttribute("aria-pressed", String(is));
}

/** A button that is a mark and its word. */
function act(mark: IconName, says: string, key: string, title: string, run: () => void): HTMLButtonElement {
  const b = el("button", null);
  b.type = "button";
  b.dataset.key = key;
  b.title = title;
  b.append(icon(mark), says);
  b.addEventListener("click", run);
  return b;
}
