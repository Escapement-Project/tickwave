// The note a reader is writing: its form on the card (note-form.ts), cursors A and B as its ends,
// itself on the plot as it is so far, and its way into the page's file (writing.ts).

import type { Annotation, PendingAlias, Resolved } from "../annotations.ts";
import { kindsIn } from "../annotations.ts";
import type { Expected, Selected } from "../decode/protocol.ts";
import type { Name } from "../render/names.ts";
import type { Look, Role } from "../roles.ts";
import type { Loaded } from "./base.ts";
import { NoteForm, type Named, type Written } from "./note-form.ts";
import type { NoteSpan } from "./note-moment.ts";
import type { Shelf } from "./shelf.ts";
import type { NoteWriter, NoteWriting, WrittenNote } from "./writing.ts";

/** Where the cursors stand. */
export interface Marks {
  readonly a: number | null;
  readonly b: number | null;
}

export interface WriterHost {
  loaded(): Loaded | null;
  /** The notes as they are drawn, the aliases of decoded items among them. */
  notes(): Resolved | null;
  /** The note `id`, one that can't be drawn too. */
  note(id: string): Annotation | null;
  selected(): Selected | null;
  /** Where the pair of edges selected lies. */
  pair(): NoteSpan | null;
  /** The channels analysis `k` reads, itself or through another. */
  wiresOf(k: number): readonly string[];
  shelf(): Shelf;
  time(tick: number): string;
  nameOf(channel: string): Name;
  look(role: string | Role): { readonly look: Look; readonly line: number } | null;
  marks(): Marks;
  setMarks(m: Marks): void;
  /** Takes the cursors away, or has the note let go where it can't do without them. */
  takeMarksAway(): void;
  /** Brings [start, end) into sight where nothing of it is. */
  see(start: number, end: number): void;
  /** The ticks a note on `channels` that measures `measure` is drawn moved by, while the view shapes. */
  movedBy(channels: readonly string[], measure?: string): number;
  figure(measure: { readonly channel: string; readonly what: string }, start: number, end: number): Promise<string | null>;
  /** Draws `note` as it is so far, in place of the annotations `instead`, and with it the role it adds;
   * nothing of null. */
  draw(note: Annotation | null, instead: readonly string[], role: Role | null): void;
  /** Resolves once the notes are those of the file as it is now. */
  landed(): Promise<void>;
  /** Has the notes read again, for other ones to be left out of them. */
  again(): void;
  /** Shows note `id` on its card, the window as it is, or about it with `go`. */
  open(id: string, go: boolean): Promise<void>;
  /** Gives the focus to the plot. */
  back(): void;
  fail(e: unknown): void;
}

/** What a note begins as. */
interface Begun {
  /** With null for its start it has no place, until a cursor is put on one. */
  readonly note: Written & { readonly start: number | null; readonly end: number | null };
  readonly fresh: boolean;
  readonly names: Named | null;
  /** The item stays on the card once the note is written. */
  readonly onItem: boolean;
}

const BLANK = { id: "", label: "", kind: "", text: "", paint: "", role: null, measure: null, values: {}, ref: null } as const;

export class Writer implements NoteWriting {
  readonly #host: WriterHost;
  #page: NoteWriter | null = null;
  #form: NoteForm | null = null;
  #begun: Begun | null = null;
  /** The marks as they stood before the note. */
  #before: Marks | null = null;
  /** The marks as they stood when it was sent to the file: its ends there. */
  #sent: Marks | null = null;
  #moved = 0;
  #drawing = 0;
  /** The programs' notes that the page has taken out. */
  gone: ReadonlySet<string> = new Set();

  constructor(host: WriterHost) {
    this.#host = host;
  }

  /** The page's file takes notes, or no longer. */
  give(page: NoteWriter | null): void {
    if (page === null) this.#end();
    this.#page = page;
    this.without([]);
  }

  without(ids: readonly string[]): void {
    if (ids.length === 0 && this.gone.size === 0) return;
    this.gone = new Set(ids);
    this.#host.again();
  }

  /** Whether note `id`, which a program wrote, can be taken out. */
  removes(id: string): boolean {
    return this.#page?.removes(id) === true;
  }

  /** Whether a reader can write notes. */
  get can(): boolean {
    return this.#page !== null;
  }

  /** Puts in the page's file that the reader expects the errors `all` and no others: whether it took
   * them, once the view has read them there. Null where no page keeps one. */
  expects(all: Expected): Promise<boolean> | null {
    const taken = this.#page?.expects(all);
    return taken ? taken.then((took) => (took ? this.#host.landed().then(() => true) : false)) : null;
  }

  /** Whether note `id` is only on the page yet. */
  added(id: string): boolean {
    return this.#page?.added(id) === true;
  }

  /** Whether the page's file keeps which analog channels share a row. */
  get shares(): boolean {
    return this.#page?.share != null;
  }

  /** Has channel `from` share the row of `onto`, or none: what takes it back once the view shows it so,
   * null where the file didn't take it. */
  async share(from: string, onto: string | null): Promise<(() => void) | null> {
    const back = await this.#page!.share!(from, onto);
    if (back) await this.#host.landed();
    return back;
  }

  /** Whether one is being written. */
  get on(): boolean {
    return this.#form !== null;
  }

  get unfinished(): boolean {
    return this.#form?.unfinished === true;
  }

  /** What of the note being written isn't in the page's file; null where there is nothing. */
  get unwritten(): string | null {
    if (!this.unfinished) return null;
    return this.#begun!.fresh ? "The note you're writing isn't in it: add it first" : "Your change to the note isn't in it: make it first";
  }

  /** Whether a note is being written that has no place yet. */
  get waits(): boolean {
    return this.#form?.ends === null;
  }

  /** Whether A and B can be taken from the note being written: one begun without them goes on with
   * none, unless it is on its way into the file. */
  get spares(): boolean {
    return this.#begun?.note.start === null && !this.waits && !this.#sent;
  }

  /** Begins a note from A to B, or at A alone, else about the item selected, else with no place yet. */
  write(): void {
    this.#begin(() => {
      const { a, b } = this.#host.marks();
      const s = this.#host.selected();
      const on = s && a === s.start && b === s.frameEnd;
      if (s && (a === null || on)) return this.#onItem(s);
      const p = this.#host.pair();
      if (p && a === null) return this.#onPair(p);
      const [start, end] = a === null || b === null ? [a, null] : [Math.min(a, b), Math.max(a, b)];
      return { note: { ...BLANK, start, end: end === start ? null : end, channels: [] }, fresh: true, names: null, onItem: false };
    });
  }

  /** Begins a note about a decoded item, a note that a program wrote, or with null what the card shows. */
  about(what: Selected | string | null): void {
    this.#begin(() => {
      if (what === null) {
        const [s, p] = [this.#host.selected(), this.#host.pair()];
        return s ? this.#onItem(s) : p && this.#onPair(p);
      }
      if (typeof what !== "string") return this.#onItem(what);
      const names = this.#named(what);
      return names && { note: { ...BLANK, ...names, label: "", kind: "", text: "", ref: names.ref }, fresh: true, names, onItem: false };
    });
  }

  read(id: string): void {
    this.leave(() => void this.#host.open(id, true));
  }

  /** Opens note `id` to be changed. */
  edit(id: string): void {
    this.#begin(() => {
      const a = this.#host.note(id);
      if (!a) return null;
      const alias = this.#host.loaded()?.annotations.decode.pending.find((w) => w.alias.id === id)?.alias;
      const names = a.ref === null ? null : alias ? this.#item(a, alias) : this.#its(a);
      // What it has as the one it names does may be that one's: it is offered as that.
      const own = (k: "label" | "kind" | "text" | "paint") => (alias ? alias[k] : names && k !== "paint" && a[k] === names[k] ? null : a[k]) ?? "";
      const theirs = a.ref !== null && !alias ? this.#host.notes()!.byId.get(a.ref) : undefined;
      const paint = theirs && theirs.paint === a.paint ? "" : own("paint");
      const values = (alias ? alias.values : theirs && JSON.stringify(theirs.values) === JSON.stringify(a.values) ? null : a.values) ?? {};
      const measure = alias || (theirs && JSON.stringify(theirs.measure) === JSON.stringify(a.measure)) ? null : (a.measure ?? this.#page!.measure(id));
      return {
        note: { id, start: a.start, end: a.end, channels: a.channels ?? [], label: own("label"), kind: own("kind"), text: own("text"), paint, role: null, measure, values, ref: a.ref },
        fresh: false,
        names,
        onItem: false,
      };
    });
  }

  /** Takes note `id` out of the file. */
  async remove(id: string): Promise<void> {
    const here = this.#host.shelf().focused;
    const why = await this.#page?.remove(id);
    if (why) return this.#host.fail(new Error(why.join("\n")));
    await this.#host.landed();
    if (here && !this.#host.shelf().left) this.#host.shelf().focusCard();
  }

  /** Lets the note go, asking first where the reader has written something, then runs `then`. */
  leave(then?: () => void): void {
    if (!this.#form) return then?.();
    this.#host.shelf().showForm();
    this.#form.leave(then);
  }

  /** Another recording is shown: nothing of it stays. */
  reset(): void {
    this.#before = null;
    this.#end();
  }

  /** The cursors moved. */
  marked(): void {
    if (this.#sent) return;
    this.#form?.moved();
    this.#changed();
  }

  /** The view's channels moved: a note goes with its own, as those that are drawn do. */
  shaped(): void {
    const form = this.#form;
    if (!form) return;
    const by = this.#host.movedBy(form.channels, form.measured);
    const d = by - this.#moved;
    this.#moved = by;
    const { a, b } = this.#host.marks();
    if (d !== 0 && a !== null) this.#host.setMarks({ a: a + d, b: b === null ? null : b + d });
  }

  // How it goes -----------------------------------------------------------------------------------

  #onItem(s: Selected): Begun {
    const [start, end] = [s.start, s.frameEnd > s.start ? s.frameEnd : null];
    const channels = this.#host.wiresOf(s.analysis);
    const names: Named = { ref: s.citation, start, end, channels, label: s.heading, kind: s.kind, text: "", measures: true };
    return { note: { ...BLANK, start, end, channels }, fresh: true, names, onItem: true };
  }

  #onPair({ start, end, channels }: NoteSpan): Begun {
    return { note: { ...BLANK, start, end: end > start ? end : null, channels }, fresh: true, names: null, onItem: false };
  }

  /** What an alias takes of the annotation `id`. */
  #named(id: string): Named | null {
    const a = this.#host.notes()?.byId.get(id);
    return a ? { ref: id, start: a.start, end: a.end, channels: a.channels ?? [], label: a.label ?? "", kind: a.kind ?? "", text: a.text ?? "", measures: false } : null;
  }

  /** What note `a` takes of the one it names: not the channels it has of its own, nor a field it
   * has as empty. */
  #its(a: Annotation): Named | null {
    const names = this.#named(a.ref!);
    const taken = (k: "label" | "kind" | "text") => (a[k] === "" ? "" : names![k]);
    return names && { ...names, channels: a.channels ?? [], label: taken("label"), kind: taken("kind"), text: taken("text") };
  }

  /** What `alias` takes of the decoded item it names, read from `a`, the two together: that has
   * the item's label behind the alias's own. */
  #item(a: Annotation, alias: PendingAlias): Named {
    const both = a.label ?? "";
    const label = !alias.label ? both : both.startsWith(`${alias.label}: `) ? both.slice(alias.label.length + 2) : "";
    return { ref: a.ref!, start: a.start, end: a.end, channels: a.channels ?? [], label, kind: alias.kind ? "" : (a.kind ?? ""), text: "", measures: true };
  }

  #begin(what: () => Begun | null): void {
    if (!this.can) return;
    if (this.#form) return this.leave(() => this.#begin(what));
    const begun = what();
    const l = this.#host.loaded();
    if (!begun || !l) return;
    const { note } = begun;
    this.#begun = begun;
    this.#before = this.#host.marks();
    this.#moved = this.#host.movedBy(note.channels, note.measure?.channel);
    if (note.start !== null) this.#host.see(note.start, note.end ?? note.start);
    this.#host.setMarks({ a: note.start, b: note.end });
    const notes = this.#host.notes();
    this.#form = new NoteForm(
      {
        time: (t) => this.#host.time(t),
        channels: () => l.info.channels.map((c) => ({ name: c.name, says: this.#host.nameOf(c.name), digital: c.kind === "digital" })),
        roles: () => l.annotations.declared.roles,
        look: (role) => this.#host.look(role),
        kinds: () => kindsIn(notes?.list ?? []),
        taken: () => new Set([...(notes?.list ?? []), ...(l.annotations.unread ?? [])].flatMap((a) => (a.id === note.id ? [] : [a.id]))),
        ends: () => {
          const { a, b } = this.#host.marks();
          if (a === null) return note.start === null ? null : [note.start, note.end];
          return b === null || a === b ? [a, null] : [Math.min(a, b), Math.max(a, b)];
        },
        setEnds: (a, b) => this.#host.setMarks({ a, b }),
        figure: (m, start, end) => this.#host.figure(m, start, end),
        changed: () => this.#changed(),
        put: (n) => void this.#put(n),
        escape: () => this.#host.takeMarksAway(),
        drop: () => {
          this.#end();
          this.#host.back();
        },
      },
      note,
      begun.fresh,
      begun.names,
    );
    this.#host.shelf().setForm(this.#form);
    this.#form.focus();
    this.#changed();
  }

  /** Something of it changed: the plot draws it so with its next frame. */
  #changed(): void {
    const form = this.#form;
    if (!form || this.#drawing !== 0) return;
    this.#moved = this.#host.movedBy(form.channels, form.measured);
    this.#drawing = requestAnimationFrame(() => {
      this.#drawing = 0;
      if (this.#form !== form) return;
      const { note: n } = form;
      if (!n) return this.#host.draw(null, [], null);
      const names = form.names ? this.#begun!.names : null;
      const word = (k: "label" | "kind" | "text") => n[k] || names?.[k] || null;
      const both = names?.measures && n.label && names.label ? `${n.label}: ${names.label}` : null;
      this.#host.draw({
        id: "",
        source: null,
        start: n.start,
        end: n.end,
        channels: n.channels.length === 0 ? null : n.channels,
        label: both ?? word("label") ?? "\u2026",
        kind: word("kind"),
        text: word("text"),
        measure: null,
        paint: n.paint || null,
        values: null,
        ref: null,
      }, [form.was?.id, n.ref].filter((id) => id != null), n.role);
    });
  }

  async #put(note: WrittenNote): Promise<void> {
    const [form, page, begun] = [this.#form!, this.#page!, this.#begun!];
    form.busy = true;
    const sent = (this.#sent = this.#host.marks());
    const why = await page.put(note, form.was).catch((e: unknown) => [e instanceof Error ? e.message : String(e)]);
    if (this.#form !== form) return;
    form.busy = false;
    if (why) {
      this.#sent = null;
      this.marked();
      this.#host.shelf().showForm();
      return form.refused(why);
    }
    await this.#host.landed();
    if (this.#form !== form) return;
    // What the reader went on to meanwhile stays: cursors they placed, and the list they are at, which
    // the card can come over.
    const now = this.#host.marks();
    if (now.a !== sent.a || now.b !== sent.b) this.#before = null;
    const shelf = this.#host.shelf();
    const [here, left] = [shelf.focused, shelf.left];
    this.#end();
    if (here && left) return;
    if (!begun.onItem) await this.#host.open(note.id, false);
    if (here && !shelf.left) shelf.focusCard();
  }

  /** Puts the form away, and the cursors where they stood. */
  #end(): void {
    if (!this.#form) return;
    this.#form = this.#begun = this.#sent = null;
    cancelAnimationFrame(this.#drawing);
    this.#drawing = 0;
    this.#host.shelf().setForm(null);
    this.#host.draw(null, [], null);
    if (this.#before) this.#host.setMarks(this.#before);
    this.#before = null;
  }
}
