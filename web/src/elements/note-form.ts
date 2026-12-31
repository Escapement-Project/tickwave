// The form a note is written in, on the card in place of what that shows: at its left what it is,
// the stretch it lies over and the two ways out, and beside that its words, its channels, its kind
// and, behind More, the rest of a note's fields. Its ends are the view's cursors, which its host
// has (writer.ts), as it has the file. A new one may have no place yet: it waits for a cursor then.

import { idFrom } from "../note-id.ts";
import { swatch, type Look, type Role } from "../roles.ts";
import { Ask, ASK_CSS } from "./ask.ts";
import type { Name } from "../render/names.ts";
import { cutChosen, el, optionOf } from "./dom.ts";
import { icon } from "./icons.ts";
import { NoteFigures, NOTE_FIGURES_CSS } from "./note-figures.ts";
import { NoteRole, NOTE_ROLE_CSS } from "./note-role.ts";
import type { WrittenNote } from "./writing.ts";
import { of, tr, trIn, trMark, trParts } from "../tr.ts";

/** What a note can name, and what it takes from it then. */
export interface Named {
  readonly ref: string;
  readonly start: number;
  readonly end: number | null;
  readonly channels: readonly string[];
  readonly label: string;
  readonly kind: string;
  readonly text: string;
  /** Whether it gives its own figure, so a note that names it measures none. */
  readonly measures: boolean;
}

/** What a note holds besides its ends. */
export type Written = Omit<WrittenNote, "start" | "end">;

export interface NoteFormHost {
  time(tick: number): string;
  /** The recording's channels, by their names in it and as they're shown. */
  channels(): readonly { readonly name: string; readonly says: Name; readonly digital: boolean }[];
  roles(): readonly Role[];
  look(role: string | Role): { readonly look: Look; readonly line: number } | null;
  /** The kinds the notes there are have. */
  kinds(): readonly string[];
  /** The ids that are taken, its own aside. */
  taken(): ReadonlySet<string>;
  /** Where the cursors have it; null while it has no place. */
  ends(): readonly [start: number, end: number | null] | null;
  setEnds(start: number, end: number | null): void;
  /** The figure `what` of a channel's edges over a span: null where they give none, and "" where
   * they are too many to say it while it's written. */
  figure(measure: { readonly channel: string; readonly what: string }, start: number, end: number): Promise<string | null>;
  /** Something of it changed. */
  changed(): void;
  put(note: WrittenNote): void;
  /** Escape was pressed in it. */
  escape(): void;
  /** It is let go, with what is in it. */
  drop(): void;
}

const MEASURES = [trMark("duration"), trMark("rate"), trMark("period")] as const;

export const NOTE_FORM_CSS = `
.card .who.of-form { gap: 8px; }
.card .of-form h3 { display: flex; gap: 7px; align-items: center; margin: 0; font-size: 14px; line-height: 20px; font-weight: 600; }
/* Two lines, as a stretch has: one that a point becomes moves nothing under it. */
.card .of-form .ends { margin: 0; min-height: 36px; font: 500 12.5px/18px var(--font-figures, monospace); font-variant-numeric: tabular-nums; }
.card .of-form .ends span { white-space: nowrap; }
.card .of-form .ends.none { font-family: var(--font-text, inherit); }
.card .of-form .acts button { padding: 0 9px; }
.card .of-form .acts .primary { background: var(--ink, CanvasText); color: var(--page, Canvas); border-color: var(--ink, CanvasText); }
.card .of-form .acts .primary[aria-disabled=true] { opacity: .5; cursor: default; }
.card .of-form .wrong { font-size: 13px; line-height: 17px; color: var(--fault-ink, CanvasText); overflow-wrap: anywhere; }
.card .of-form .wrong:empty { display: none; }
.card > .what.of-form { flex-flow: row wrap; align-content: flex-start; align-items: flex-start; gap: 10px 34px; padding-left: 6px; }
/* The fields keep their width as More opens: its room is beside them, or where that is too little,
   under them. */
.card .of-form .fields { display: flex; flex-direction: column; gap: 8px; flex: 0 1 max(min(760px, 100% - 334px), (714px - 100%) * 999); max-width: 100%; min-width: 0; }
.card .of-form .rest { display: grid; gap: 9px; align-content: start; flex: 1 1 300px; max-width: 460px; min-width: 0; }
.card .of-form .rest[hidden] { display: none; }
.card .of-form :where(input:not([type]), textarea, select) { box-sizing: border-box; margin: 0; min-width: 0; font: inherit; color: inherit; background: var(--raised, Canvas); border: 1px solid var(--rule, GrayText); border-radius: 6px; padding: 4px 9px; }
.card .of-form ::placeholder { color: var(--ink-2, GrayText); opacity: 1; }
.card .of-form .label { height: 38px; font-size: 16px; font-weight: 500; }
.card .of-form textarea { height: 58px; font-size: 14px; line-height: 19px; resize: vertical; }
.card .of-form .chips { display: flex; flex-wrap: wrap; min-width: 0; gap: 5px; align-items: center; }
.card .of-form .chip { position: relative; display: inline-flex; align-items: center; gap: 5px; box-sizing: border-box; min-height: 0; height: 24px; margin: 0; padding: 0 9px; border: 1px solid var(--hair, GrayText); border-radius: 20px; background: none; font-size: 12.5px; line-height: 18px; font-weight: 500; cursor: pointer; }
.card .of-form .chip:hover { background: var(--wash, transparent); }
.card .of-form .chip input { position: absolute; inset: 0; margin: 0; opacity: 0; cursor: inherit; }
.card .of-form .chip:is([aria-pressed=true], :has(input:checked)) { background: var(--ink, CanvasText); color: var(--page, Canvas); border-color: var(--ink, CanvasText); }
.card .of-form .chip:is(:disabled, :has(input:disabled)) { cursor: default; opacity: .5; }
.card .of-form .chip:is(:focus-visible, :has(input:focus-visible)) { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 2px; }
/* A line in a role's colour is read on the card's ground, on a chip that is pressed too. */
.card .of-form .chip svg { box-sizing: content-box; border-radius: 3px; }
.card .of-form .chip[aria-pressed=true] svg:not(.ic) { background: var(--page, Canvas); padding: 2px; margin: -2px; }
.card .of-form .kind { width: 160px; height: 26px; font-size: 13px; }
.card .of-form .more { display: inline-flex; align-items: center; gap: 3px; height: 26px; min-height: 0; padding: 0 8px 0 4px; font-size: 13px; background: none; border-color: transparent; }
.card .of-form .f { display: grid; gap: 4px; min-width: 0; }
.card .of-form .f > .quiet { font-size: 12.5px; line-height: 16px; }
.card .of-form .f[hidden] { display: none; }
.card .of-form .id { height: 30px; font: 500 12.5px var(--font-figures, monospace); }
.card .of-form .f .chip.names { justify-self: start; max-width: 100%; font-family: var(--font-figures, monospace); }
.card .of-form .chip.names span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.card .of-form select { justify-self: start; height: 26px; padding: 0 6px; font-size: 13px; }
/* Its figure is in the chip, which is as wide as what it says: the room a longer one needs is
   beside it. */
.card .of-form .figure { min-width: 178px; }
.card .of-form .figure b { font: 500 12px var(--font-figures, monospace); white-space: nowrap; }
.narrow .card.writing { display: block; }
.narrow .card > .who.of-form { display: flex; flex-flow: row wrap; align-items: center; justify-content: space-between; gap: 2px 8px; padding: 0 14px 8px; overflow: visible; }
.narrow .card > .who.of-form > * { margin: 0; }
.narrow .card .of-form .ends { flex: 1 0 100%; order: 1; min-height: 0; font-size: 14px; }
.narrow .card .of-form :is(.wrong, .ask) { flex: 1 0 100%; order: 2; }
.narrow .card .who.of-form .acts { order: 0; flex-wrap: nowrap; }
.narrow .card > .what.of-form { display: flex; gap: 12px; padding: 0 14px 14px; overflow: visible; }
.narrow .card > .what.of-form > * { flex: 1 0 100%; max-width: none; margin: 0; }
.narrow .card .of-form .label { height: 44px; }
.narrow .card .of-form :is(textarea, .kind, .id, select) { font-size: 16px; }
.narrow .card .of-form .chips { gap: 8px 6px; }
.narrow .card .of-form .chip { height: 36px; padding: 0 12px; font-size: 13.5px; }
.narrow .card .of-form .kind { width: 100%; height: 40px; }
.narrow .card .of-form .more, .narrow .card .of-form .id { height: 40px; }
.narrow .card .of-form select { height: 36px; }
${NOTE_FIGURES_CSS}${NOTE_ROLE_CSS}${ASK_CSS}`;

export class NoteForm {
  /** Its two halves, which stand where the card's do. */
  readonly who = el("div", "who of-form");
  readonly what = el("div", "what of-form");
  readonly #host: NoteFormHost;
  readonly #fresh: boolean;
  readonly #was: Written;
  /** What it can name, if anything, and whether it does. */
  readonly #names: Named | null;
  #named: boolean;
  readonly fields = el("div", "fields");
  readonly #ends = el("p", "ends");
  readonly #add: HTMLButtonElement;
  readonly #ask: Ask;
  readonly #wrong = el("div", "wrong");
  readonly #label = el("input", "label");
  readonly #text = el("textarea", null);
  readonly #kind = el("input", "kind");
  readonly #id = el("input", "id");
  readonly #rest = el("div", "rest");
  readonly #more: HTMLButtonElement;
  readonly #every = el("input", null);
  readonly #on: ReadonlyMap<string, HTMLInputElement>;
  readonly #naming: HTMLButtonElement;
  readonly #paint = el("div", "f");
  /** The role it adds, in place of `#painted` while that is on. */
  readonly #role: NoteRole;
  readonly #figures = el("div", "f");
  readonly #wire = el("select", null);
  readonly #stated: NoteFigures;
  readonly #figure: ReadonlyMap<string, { readonly chip: HTMLButtonElement; readonly says: HTMLElement }>;
  #painted: string;
  #measured: string;
  /** The wire of the figures is one the reader chose, not the first it is on. */
  #wireChosen: boolean;
  /** What it held as it was opened, and as `#holds` says it. */
  readonly #opened: { readonly note: WrittenNote | null; readonly holds: string };
  #busy = false;
  /** The figures' reading under way, and one more is wanted. */
  #reading = false;
  #readAgain = false;

  constructor(host: NoteFormHost, note: Written, fresh: boolean, names: Named | null) {
    [this.#host, this.#was, this.#fresh, this.#names] = [host, note, fresh, names];
    this.#named = note.ref !== null;
    [this.#painted, this.#measured] = [note.paint, note.measure?.what ?? ""];
    this.#wireChosen = note.measure !== null;
    const head = el("h3", null);
    head.append(icon(fresh ? "addnote" : "edit"), el("span", "heading", fresh ? tr("A new note") : tr("The note")));
    this.#add = button(fresh ? tr("Add the note") : tr("Change the note"), "add", () => this.done());
    this.#add.classList.add("primary");
    const cancel = button(tr("Cancel"), "cancel", () => {
      if (!this.#busy) host.drop();
    });
    cancel.title = "Escape";
    const acts = el("div", "acts");
    acts.append(this.#add, cancel);
    this.#ask = new Ask(acts);
    this.#wrong.setAttribute("role", "alert");
    this.who.append(head, this.#ends, acts, this.#ask.el, this.#wrong);

    this.what.setAttribute("role", "group");
    this.what.setAttribute("aria-label", fresh ? tr("A new note") : tr("The note"));
    this.#every.type = "checkbox";
    this.#every.addEventListener("change", () => {
      for (const c of this.#on.values()) c.checked = false;
      this.#channelsChanged();
    });
    this.#on = new Map(host.channels().map((c) => [c.name, el("input", null)]));
    this.#more = button(tr("More"), "more", () => this.#open(this.#rest.hidden !== false));
    this.#more.className = "more";
    this.#more.title = tr("Its id, what it names, who drives a wire, figures it measures or states");
    this.#rest.id = "note-rest";
    this.#more.setAttribute("aria-controls", this.#rest.id);
    this.#naming = button(names?.ref ?? "", "names", () => this.#name(!this.#named));
    this.#naming.className = "chip names";
    this.#figure = new Map(
      [...MEASURES, ...(note.measure && !this.#knows(note.measure) ? [note.measure.what] : [])].map((what) => {
        const chip = button(of(what), `figure ${what}`, () => this.#measure(this.#measured === what ? "" : what));
        chip.className = "chip";
        const says = el("b", null);
        chip.append(says);
        return [what, { chip, says }];
      }),
    );
    this.#role = new NoteRole(host, () => this.#paints(this.#painted, !this.#role.on), () => this.#wrote());
    this.#stated = new NoteFigures(note.values, () => this.#wrote());
    this.#fill(note);
    this.what.append(this.fields, this.#rest);
    this.#restOf(note);
    this.#every.checked = note.channels.length === 0;
    for (const [name, c] of this.#on) c.checked = note.channels.includes(name);
    this.#sayNamed();
    this.#open(note.ref !== null || note.paint !== "" || note.measure !== null || Object.keys(note.values).length > 0);
    this.moved();
    this.#opened = { note: this.note, holds: this.#holds() };
    for (const half of [this.who, this.what]) half.addEventListener("keydown", (e) => this.#key(e));
  }

  /** Whether the reader has put something in it, or changed something of it. */
  get unfinished(): boolean {
    return this.#holds() !== this.#opened.holds;
  }

  /** Where it starts and ends as it is now, a point at one tick; null while it has no place. */
  get ends(): readonly [number, number] | null {
    const ends = this.#host.ends();
    return ends && [ends[0], ends[1] ?? ends[0]];
  }

  /** The channels it is on, none for every one. */
  get channels(): readonly string[] {
    return (this.#named ? this.#names : null)?.channels ?? [...this.#on].flatMap(([name, c]) => (c.checked ? [name] : []));
  }

  /** The channel it measures. */
  get measured(): string | undefined {
    return this.#written.measure?.channel;
  }

  /** Whether it names what it can, and takes its span and its channels. */
  get names(): boolean {
    return this.#named;
  }

  /** The focus goes to its first field, and the page to it where it isn't in sight. */
  focus(): void {
    this.who.scrollIntoView({ block: "nearest" });
    this.#label.focus();
  }

  /** The note as the form has it; null while it has no place. */
  get note(): WrittenNote | null {
    const at = this.#at;
    return at && { ...this.#written, start: at[0], end: at[1] };
  }

  get #at(): readonly [number, number | null] | null {
    return this.#named ? [this.#names!.start, this.#names!.end] : this.#host.ends();
  }

  get #written(): Written {
    const n = this.#named ? this.#names : null;
    const wire = this.#wire.value;
    const { role } = this.#role;
    const at = this.#at;
    // A point measures nothing; one with no place may get a stretch yet.
    const measures = this.#measured !== "" && (at === null || at[1] !== null) && !n?.measures;
    return {
      id: this.#id.value.trim() || this.#idFrom(),
      channels: this.channels,
      label: this.#label.value.trim(),
      kind: this.#kind.value.trim(),
      text: this.#text.value.trim(),
      paint: role?.name ?? this.#painted,
      role,
      measure: measures ? { channel: wire, what: this.#measured } : null,
      values: this.#stated.values,
      ref: n?.ref ?? null,
    };
  }

  /** The note as the form had it when it was opened, so only what the reader changed differs from
   * it: null for a new one. */
  get was(): WrittenNote | null {
    return this.#fresh ? null : this.#opened.note;
  }

  /** Its cursors moved: one that names something has its span no more. */
  moved(): void {
    const ends = this.#host.ends();
    if (this.#named && (ends?.[0] !== this.#names!.start || ends[1] !== this.#names!.end)) {
      this.#named = false;
      this.#sayNamed();
    }
    const says = (ends ?? []).flatMap((t) => (t === null ? [] : [el("span", null, this.#host.time(t))]));
    const both = () => trParts("{first} to {second}").map((part) => ("text" in part ? part.text : says[part.name === "first" ? 0 : 1]));
    this.#ends.replaceChildren(...(ends ? (says.length === 2 ? both() : says) : [tr("click where it happens")]));
    this.#ends.title = ends ? tr("Its ends are A and B: drag them, or type a time in their flags") : "";
    this.#ends.classList.toggle("none", ends === null);
    this.#sayReady();
    this.#figuresChanged();
  }

  #sayReady(): void {
    this.#add.setAttribute("aria-disabled", String(this.#busy || this.#host.ends() === null));
  }

  done(): void {
    const n = this.note;
    if (this.#busy || this.#ask.open || !n) return;
    if (this.#fresh && n.ref === null && !this.unfinished) {
      this.#wrong.textContent = tr("Write what happens here first");
      return this.focus();
    }
    const unready = this.#role.unready() ?? this.#stated.twice();
    if (unready) return this.#goTo(unready);
    this.#host.put(n);
  }

  /** It is on its way into the file: nothing of it changes until that has said how it went. */
  set busy(is: boolean) {
    this.#busy = is;
    if (is && this.what.contains((this.what.getRootNode() as ShadowRoot).activeElement)) this.#add.focus({ preventScroll: true });
    this.what.inert = is;
    this.#sayReady();
    if (is) this.#wrong.replaceChildren();
  }

  /** Why the file didn't take it. */
  refused([lead, ...why]: readonly string[]): void {
    const { rest, first } = this.#stated.refused(why);
    if (first === null || rest.length > 0) this.#wrong.replaceChildren(...[lead, ...rest].map((line) => el("div", null, line)));
    if (first) this.#goTo(first);
    else this.focus();
  }

  /** Lets it go, then runs `then`: what is in it only once the reader has said so. */
  leave(then: () => void = () => {}): void {
    if (this.#busy) return;
    const go = () => {
      this.#host.drop();
      then();
    };
    if (!this.unfinished) return go();
    const at = (this.what.getRootNode() as ShadowRoot).activeElement;
    this.#ask.ask(
      this.#fresh ? tr("Drop the note you're writing?") : tr("Drop your changes to the note?"),
      { says: tr("Drop it"), run: go },
      { says: tr("Keep writing"), run: () => (at instanceof HTMLElement && this.what.contains(at) ? at.focus({ preventScroll: true }) : this.focus()) },
    );
  }

  /** What the reader wrote. A new one's ends aren't: they are the cursors' as they stood. */
  #holds(): string {
    const { id: _, ...n } = this.#written;
    return JSON.stringify([this.#fresh || this.#named ? null : this.#at, n, this.#id.value]);
  }

  #knows(m: { readonly channel: string; readonly what: string }): boolean {
    return (MEASURES as readonly string[]).includes(m.what);
  }

  #idFrom(): string {
    const n = this.#named ? this.#names : null;
    return this.#fresh ? idFrom(this.#label.value || n?.label || this.#kind.value, this.#host.taken()) : this.#was.id;
  }

  // Its parts -------------------------------------------------------------------------------------

  #fill(note: Written): void {
    this.#label.value = note.label;
    this.#label.setAttribute("aria-label", tr("What happens here"));
    this.#label.autocomplete = "off";
    this.#text.value = note.text;
    this.#text.setAttribute("aria-label", tr("More, if it needs more"));
    const on = el("div", "chips");
    on.setAttribute("role", "group");
    on.setAttribute("aria-label", tr("The channels it is on"));
    const chip = (box: HTMLInputElement, says: string, title: string) => {
      const c = el("label", "chip");
      box.type = "checkbox";
      c.title = title;
      c.append(box, el("span", null, says));
      return c;
    };
    on.append(el("span", "quiet", trIn("before the channels of a note", "on")), chip(this.#every, tr("all"), tr("Every channel")));
    for (const c of this.#host.channels()) {
      const box = this.#on.get(c.name)!;
      box.addEventListener("change", () => this.#channelsChanged());
      const { shown, whole } = c.says;
      on.append(chip(box, shown, shown === c.name ? "" : c.name));
      if (whole !== shown) box.ariaLabel = whole;
    }
    this.#kind.value = note.kind;
    this.#kind.setAttribute("aria-label", tr("Kind"));
    this.#kind.autocomplete = "off";
    this.#kind.spellcheck = false;
    const kinds = el("datalist", null);
    kinds.id = "note-kinds";
    kinds.append(...this.#host.kinds().map((k) => new Option(k, k)));
    this.#kind.setAttribute("list", kinds.id);
    on.append(this.#kind, kinds, this.#more);
    for (const f of [this.#label, this.#text, this.#kind]) f.addEventListener("input", () => this.#wrote());
    this.fields.append(this.#label, this.#text, on);
  }

  #restOf(note: Written): void {
    const labelled = (says: string, ...holds: HTMLElement[]) => {
      const f = el("label", "f");
      f.append(el("span", "quiet", says), ...holds);
      return f;
    };
    this.#id.value = this.#fresh ? "" : note.id;
    this.#id.autocomplete = "off";
    this.#id.spellcheck = false;
    this.#id.title = tr("What a page cites it by: no spaces or /");
    this.#rest.append(labelled(tr("id, for a link to it"), this.#id));
    if (this.#names) {
      const f = el("div", "f");
      this.#naming.replaceChildren(el("span", null, this.#names.ref));
      const given = { names: this.#names.ref };
      this.#naming.title = this.#names.measures
        ? tr("{names}\nIt then takes the span, the channels and the figure of what it names, and any field left empty", given)
        : tr("{names}\nIt then takes the span, the channels of what it names, and any field left empty", given);
      f.append(el("span", "quiet", tr("what it names")), this.#naming);
      this.#rest.append(f);
    }
    const roles = this.#host.roles();
    const own = note.paint !== "" && !roles.some((r) => r.name === note.paint) ? [{ name: note.paint, label: note.paint }] : [];
    const chips = el("div", "chips");
    for (const { name, label } of [...roles, ...own]) {
      const c = button(label || name, `paint ${name}`, () => this.#paints(this.#pressed === name ? "" : name, false));
      c.className = "chip";
      c.dataset.paint = name;
      const look = this.#host.look(name);
      if (look) c.prepend(swatch(look.look, look.line));
      chips.append(c);
    }
    chips.append(this.#role.chip);
    this.#paint.append(el("span", "quiet"), chips, this.#role.el);
    const wires = this.#host.channels().filter((c) => c.digital);
    this.#wire.setAttribute("aria-label", tr("Of which wire"));
    this.#wire.append(...wires.map((c) => optionOf(c.says, c.name)));
    const of = note.measure?.channel;
    if (of !== undefined && !wires.some((c) => c.name === of)) this.#wire.append(new Option(of, of));
    if (of !== undefined) this.#wire.value = of;
    this.#wire.addEventListener("change", () => {
      this.#wireChosen = true;
      this.#figuresChanged();
      this.#host.changed();
    });
    const figures = el("div", "chips");
    figures.append(this.#wire, ...[...this.#figure.values()].map(({ chip }) => {
      const f = el("span", "figure");
      f.append(chip);
      return f;
    }));
    this.#figures.append(el("span", "quiet", tr("a figure it measures")), figures);
    const stated = el("div", "f");
    stated.append(el("span", "quiet", tr("figures of its own")), this.#stated.el);
    this.#rest.append(this.#paint, this.#figures, stated);
    this.#sayPaint();
  }

  #open(more: boolean): void {
    this.#rest.hidden = !more;
    this.#more.setAttribute("aria-expanded", String(more));
    this.#more.replaceChildren(icon(more ? "down" : "right"), tr("More"));
    if (more) this.#figuresChanged();
  }

  /** The focus goes to `field` under More, which is to be put right. */
  #goTo(field: HTMLElement): void {
    this.#open(true);
    field.focus();
  }

  // What the reader does --------------------------------------------------------------------------

  #key(e: KeyboardEvent): void {
    if (e.defaultPrevented || e.isComposing) return;
    const { target } = e;
    if (e.key === "Escape") this.#host.escape();
    else if (e.key === "Enter" && ((target instanceof HTMLInputElement && target.type !== "checkbox") || (target === this.#text && (e.ctrlKey || e.metaKey)))) this.done();
    else return;
    e.preventDefault();
  }

  #wrote(): void {
    this.#wrong.replaceChildren();
    this.#id.placeholder = this.#idFrom();
    this.#host.changed();
  }

  #channelsChanged(): void {
    const on = this.channels;
    this.#every.checked = on.length === 0;
    this.#sayPaint();
    this.#figuresChanged();
    this.#host.changed();
  }

  /** Has it name what it can, over that one's span, or be a note of its own. */
  #name(names: boolean): void {
    this.#named = names;
    if (names) this.#host.setEnds(this.#names!.start, this.#names!.end);
    this.#sayNamed();
    this.#host.changed();
  }

  #sayNamed(): void {
    const n = this.#named ? this.#names : null;
    this.#naming.setAttribute("aria-pressed", String(n !== null));
    if (n) for (const [name, c] of this.#on) c.checked = n.channels.includes(name);
    this.#every.checked = this.channels.length === 0;
    for (const c of [this.#every, ...this.#on.values()]) c.disabled = n !== null;
    this.#label.placeholder = n?.label || tr("What happens here");
    this.#text.placeholder = n?.text || tr("More, if it needs more");
    this.#kind.placeholder = n?.kind || tr("kind, such as fault");
    this.#id.placeholder = this.#idFrom();
    this.#figures.hidden = this.#wire.options.length === 0 || n?.measures === true;
    this.#sayPaint();
    this.#figuresChanged();
  }

  /** Which of the roles there are drives the wires; "" for none of them. */
  get #pressed(): string {
    return this.#role.on ? "" : this.#painted;
  }

  /** Role `name` drives the wires, "" for nobody it says, or one that is `added` does in its place. */
  #paints(name: string, added: boolean): void {
    this.#painted = name;
    this.#role.on = added;
    this.#sayPaint();
    this.#host.changed();
    if (added) this.#role.focus();
  }

  #sayPaint(): void {
    const on = this.channels;
    const names = this.#host.channels().filter((c) => on.includes(c.name)).map((c) => c.says);
    const says = (is: keyof Name) => (names.length === 0 ? tr("who drives the wires") : tr("who drives {wires}", { wires: names.map((n) => n[is]).join(", ") }));
    const words = this.#paint.firstElementChild as HTMLElement;
    [words.textContent, words.title] = [says("shown"), says("shown") === says("whole") ? "" : says("whole")];
    for (const c of this.#paint.querySelectorAll<HTMLButtonElement>("[data-paint]")) c.setAttribute("aria-pressed", String(c.dataset.paint === this.#pressed));
  }

  #measure(what: string): void {
    this.#measured = what;
    this.#wireChosen ||= what !== "";
    this.#sayFigures();
    this.#host.changed();
  }

  #sayFigures(): void {
    for (const [what, { chip }] of this.#figure) chip.setAttribute("aria-pressed", String(what === this.#measured));
  }

  /** Its span, wire or channels changed: the figures are read again, one reading at a time. */
  #figuresChanged(): void {
    const first = this.#host.channels().find((c) => c.digital && this.#on.get(c.name)!.checked);
    if (!this.#wireChosen && first) this.#wire.value = first.name;
    cutChosen(this.#wire);
    this.#sayFigures();
    if (this.#rest.hidden || this.#figures.hidden) return;
    if (this.#reading) this.#readAgain = true;
    else void this.#readFigures();
  }

  async #readFigures(): Promise<void> {
    this.#reading = true;
    try {
      do {
        this.#readAgain = false;
        const [ends, channel] = [this.#host.ends(), this.#wire.value];
        const read = await Promise.all([...this.#figure.keys()].map((what) => (ends && ends[1] !== null ? this.#host.figure({ channel, what }, ends[0], ends[1]) : null)));
        [...this.#figure].forEach(([what, { chip, says }], i) => {
          says.textContent = read[i] ?? "\u2013";
          const none = read[i] === null && what !== this.#measured;
          // Disabled, it would take the form's keys with it.
          if (none && chip.matches(":focus")) this.#label.focus({ preventScroll: true });
          chip.disabled = none;
        });
      } while (this.#readAgain);
    } finally {
      this.#reading = false;
    }
  }
}

function button(says: string, key: string, press: () => void): HTMLButtonElement {
  const b = el("button", null, says);
  b.type = "button";
  b.dataset.key = key;
  b.addEventListener("click", press);
  return b;
}
