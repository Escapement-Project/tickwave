// What a reader sets persistence views up with in a view of the Open page (laying.ts): the foot's
// entry, which is there wherever there is something to lay over itself, and every change to the
// view that shows. The page holds the views. The view's `persistence` attribute says which of them
// shows. Before the page has loaded what sets them up, those of the sidecar show as they are.

import type { Annotation, DeclaredPersistence, PersistenceAnchor } from "../annotations.ts";
import type { PersistState, Usual } from "../decode/protocol.ts";
import type { ViewDecode } from "../decode/tracks.ts";
import { formatCount } from "../readouts.ts";
import type { Name } from "../render/names.ts";
import { isAbort } from "../source.ts";
import type { Loaded } from "./base.ts";
import type { Entry } from "./foot.ts";
import { edgesOf, NOWHERE, someOf, spread, USUAL_OF, type Along } from "./lays-edges.ts";
import { LAYS } from "./shelf.ts";
import { anchorKey, HOLDS_NOTHING, type Ask, type Holds, type Laying, type LayingPage, type Setup, type Stand, type Stood } from "./laying.ts";
import type { TableShown } from "./persistence.ts";
import { wholeTicks, type Ticks } from "./showing.ts";

export interface LaysHost {
  loaded(): Loaded | null;
  /** Whether the recording's sidecar is read, in part or whole. */
  annotated(): boolean;
  /** The notes read so far, and having the rest read. */
  notes(): readonly Annotation[];
  readNotes(): Promise<void>;
  decode(): ViewDecode | null;
  nameOf(channel: string): Name;
  /** What a table of the sidecar's is taken at, "every rise of SCL", or `several`, "SCL rises". */
  called(table: DeclaredPersistence, several: boolean, whole?: boolean): string;
  /** The view that shows, by its id; and showing another, or with null the timeline. */
  shown(): string | null;
  show(id: string | null): void;
  /** The one that shows has another table or window. */
  moved(): void;
  /** What stands around it says something else. */
  said(): void;
  /** From A to B on the timeline, where both are set. */
  stretch(): Ticks | null;
  say(text: string, ms: number, undo?: () => void): void;
  fail(e: unknown): void;
}

/** Between two looks at what a decode under way has found, ms. */
const AGAIN_MS = 1000;

/** Of what a view is taken at: what is usual, once known, and where along the recording it is; and
 * the read that finds that. */
interface Found {
  usual: Usual | null;
  along: Along;
  reading: Promise<void> | null;
}

/** How many occurrences a view is of, as far as they are counted, and how many it will be: whether
 * its fold is done, and whether they are all counted. */
interface Count {
  readonly n: number;
  readonly total: number;
  readonly done: boolean;
  readonly all: boolean;
}

/** The least part of the recording that a view looks at, as a share of it. */
const PIECES = 200;

const FULL = "A recording holds no more persistence views: take one away first";

export class Lays implements Laying {
  readonly #host: LaysHost;
  #page: LayingPage | null = null;
  #setup: Setup | null = null;
  #stand: Stand | null = null;
  #loading: Promise<Setup | null> | null = null;
  /** Which recording it is all of: what an earlier one was asked is dropped. */
  #of = 0;
  #holds: Holds = HOLDS_NOTHING;
  #edges: Promise<readonly number[]> | null = null;
  #declared: readonly DeclaredPersistence[] = [];
  #again = 0;
  /** By what they are taken at. */
  readonly #found = new Map<string, Found>();
  /** By the view's id, how many it is of, what it was taken at then; null where the fold was refused
   * before it counted any. */
  readonly #counted = new Map<string, { readonly of: string; readonly count: Count | null }>();
  /** The decoders and the notes that what is found and counted is of. */
  #recipe: string | null = null;
  #notes: readonly Annotation[] = [];
  /** The view that showed last, before the page says so. */
  #last: string | null = null;
  /** The foot's entry has had a view's name. */
  #named = false;
  /** The foot's entry was pressed before the first view could be set up. */
  #waits = false;

  constructor(host: LaysHost) {
    this.#host = host;
  }

  /** The page holds the views of what is shown from now on, or with null none can be set up. */
  give(page: LayingPage | null): void {
    this.#page = page;
    this.forget();
  }

  /** Another recording. */
  forget(): void {
    this.#of++;
    [this.#setup, this.#stand, this.#loading, this.#edges, this.#last] = [null, null, null, null, null];
    [this.#holds, this.#declared, this.#waits, this.#named] = [HOLDS_NOTHING, [], false, false];
    this.#found.clear();
    this.#counted.clear();
    clearTimeout(this.#again);
    this.#again = 0;
  }

  /** Whether the reader can set views up here. */
  get given(): boolean {
    return this.#page !== null;
  }

  /** What sets up the view that shows; null until it can be. */
  get stand(): Stand | null {
    return this.#stand;
  }

  get stood(): Stood | null {
    return this.#stand?.views.find((v) => v.table.id === this.#stand!.shown) ?? null;
  }

  /** The view that shows, by its id, and what it is taken at; null while the timeline does. */
  get shown(): string | null {
    return this.#host.shown();
  }

  get at(): PersistenceAnchor | null {
    const id = this.shown;
    return id === null ? null : (this.table(id)?.table.anchor ?? null);
  }

  /** Whether a view may be taken at `at`: an edge of a digital channel, or a kind that there are
   * several of, as far as that is known. */
  offers(at: PersistenceAnchor): boolean {
    if (!this.#page) return false;
    if (at.by !== "edge") return this.#stand === null || this.#stand.kinds.some((k) => anchorKey(k) === anchorKey(at));
    return this.#host.loaded()?.info.channels.some((c) => c.name === at.channel && c.kind === "digital") === true;
  }

  /** "every rise of SCL", or by the wire's `whole` name: of what isn't one of the sidecar's views before
   * they can be set up, nothing. */
  every(at: PersistenceAnchor, whole = false): string {
    const said = this.#setup?.every(at, whole);
    const table = said === undefined && this.#tables.find((t) => anchorKey(t.anchor) === anchorKey(at));
    return said ?? (table ? this.#host.called(table, false, whole) : "");
  }

  get setup(): Setup | null {
    return this.#setup;
  }

  get holds(): Holds {
    return this.#holds;
  }

  table(id: string): TableShown | null {
    if (!this.#stand) {
      const table = this.#tables.find((t) => t.id === id);
      return table ? { table, laid: null } : null;
    }
    const v = this.#stand.views.find((v) => v.table.id === id);
    return v ? { table: v.table, laid: { home: v.home, reach: v.reach, waits: v.waits } } : null;
  }

  /** Each view there is, by its id and in words. */
  get names(): readonly { readonly id: string; readonly label: string }[] {
    if (this.#stand) return this.#stand.views.map(({ table, name }) => ({ id: table.id, label: name }));
    return this.#tables.map((t) => ({ id: t.id, label: t.label ?? this.#host.called(t, true) }));
  }

  get #tables(): readonly DeclaredPersistence[] {
    return this.#host.loaded()?.annotations.declared.persistences ?? [];
  }

  // The page's side ------------------------------------------------------------------------------

  /** Loads what sets views up, once; null where it can't be. */
  load(): Promise<Setup | null> {
    const l = this.#host.loaded();
    if (!this.#page || !l || !this.#host.annotated()) return Promise.resolve(null);
    return (this.#loading ??= this.#start(this.#page, l));
  }

  async #start(page: LayingPage, l: Loaded): Promise<Setup | null> {
    const of = this.#of;
    try {
      const [setup, holds] = await Promise.all([page.load(), this.#read(l)]);
      if (of !== this.#of) return null;
      this.#setup = setup;
      this.#holds = holds;
      setup.ask({ holds });
      this.#declared = this.#tables;
      setup.ask({ read: this.#declared });
      this.#took(setup.ask({ show: this.#host.shown() }));
      return setup;
    } catch (e) {
      if (of === this.#of) {
        this.#loading = null;
        this.#host.fail(e);
      }
      return null;
    }
  }

  follow(): void {
    if (this.#setup) this.#took(this.#setup.ask("stand"));
  }

  #ask(asked: Ask): Stand | null {
    if (!this.#setup) return null;
    const stand = this.#setup.ask(asked);
    this.#took(stand);
    return stand;
  }

  /** Takes in how the views stand, and shows it. */
  #took(stand: Stand): void {
    this.#stand = stand;
    this.#measured();
    this.#page?.changed(this.#stand);
    if (this.#stand.shown !== this.#host.shown()) this.#host.show(this.#stand.shown);
    else if (this.#stand.shown !== null) this.#host.moved();
    this.#host.said();
    this.#findShown();
  }

  // What the view tells it -----------------------------------------------------------------------

  /** The `persistence` attribute names view `id`, or with null none. */
  asked(id: string | null): void {
    if (this.#stand && this.#stand.shown !== id) {
      this.#stand = this.#setup!.ask({ show: id });
      this.#measured();
      this.#page?.changed(this.#stand);
      this.#findShown();
    }
    if (this.#waits) void this.#first();
    if (id === null) return;
    this.#last = id;
    void this.load();
    void this.#host.readNotes().catch((e) => isAbort(e) || this.#host.fail(e));
  }

  /** The recording's annotations, its decoders or what they found may be others. */
  changed(): void {
    const [recipe, notes] = [this.#host.decode()?.analyses?.recipe ?? null, this.#host.notes()];
    if (recipe !== this.#recipe) this.#others("decoded");
    if (notes !== this.#notes) this.#others("kind");
    [this.#recipe, this.#notes] = [recipe, notes];
    if (!this.#setup) return;
    if (this.#tables !== this.#declared) {
      this.#declared = this.#tables;
      this.#ask({ read: this.#declared });
    }
    this.#again ||= window.setTimeout(() => {
      this.#again = 0;
      void this.#hold();
    }, AGAIN_MS);
  }

  /** Lets go of where what is taken `by` its kind is, and of how many there are, as they are others
   * now. The view that shows folds them anew, and its count stands until then. */
  #others(by: "decoded" | "kind"): void {
    for (const key of this.#found.keys()) if ((JSON.parse(key) as string[])[0] === by) this.#found.delete(key);
    for (const id of this.#counted.keys()) if (id !== this.shown && this.table(id)?.table.anchor.by === by) this.#counted.delete(id);
    if (this.at?.by === "kind") this.#findShown();
  }

  /** What view `id` is taken at, over which part. */
  #takenAt(id: string): string {
    const t = this.table(id)?.table;
    return JSON.stringify([t?.anchor, t?.span]);
  }

  /** How many view `id` is of, where that was counted of what it's taken at now. */
  #countOf(id: string): Count | null | undefined {
    const counted = this.#counted.get(id);
    return counted?.of === this.#takenAt(id) ? counted.count : undefined;
  }

  /** The fold of the view that shows, by its id, went on. */
  folded(id: string, state: PersistState): void {
    const [folded, total] = [state.folded[0] ?? 0, state.total[0] ?? null];
    const count = state.refused === null ? { n: total ?? folded, total: total ?? folded, done: state.complete, all: state.complete || total !== null } : (this.#countOf(id) ?? null);
    this.#counted.set(id, { of: this.#takenAt(id), count });
    const v = this.stood;
    if (v?.table.anchor.by === "decoded" && v.table.id === id) {
      const f = this.#foundOf(v.table.anchor);
      f.usual ??= state.usual;
      const had = new Set(f.along.starts as number[]);
      const more = state.starts.filter((t) => !had.has(t));
      if (more.length > 0) f.along = { starts: [...had, ...more].sort((a, b) => a - b), part: 0 };
      if (f.usual && v.unmeasured) return this.#took(this.#stand!);
    }
    this.#host.said();
  }

  // What the recording holds ---------------------------------------------------------------------

  async #hold(): Promise<void> {
    const [l, of] = [this.#host.loaded(), this.#of];
    if (!l || !this.#setup) return;
    try {
      const holds = await this.#read(l);
      if (of !== this.#of || JSON.stringify(holds) === JSON.stringify(this.#holds)) return;
      this.#holds = holds;
      this.#ask({ holds });
    } catch (e) {
      if (of === this.#of && !isAbort(e)) this.#host.fail(e);
    }
  }

  async #read({ info, source }: Loaded): Promise<Holds> {
    const vd = this.#host.decode();
    this.#edges ??= Promise.all(info.channels.map((c, i) => (c.kind === "digital" && source.edgeCount ? source.edgeCount(i, 0, info.length).catch(() => 0) : 0)));
    const [edges, bound] = await Promise.all([this.#edges, vd?.ready.catch(() => null)]);
    const noted = new Map<string, { count: number; channels: Set<string> }>();
    for (const a of this.#host.notes()) {
      if (a.kind === null) continue;
      const of = noted.get(a.kind) ?? { count: 0, channels: new Set<string>() };
      of.count++;
      for (const c of a.channels ?? []) of.channels.add(c);
      noted.set(a.kind, of);
    }
    return {
      channels: info.channels.flatMap((c, i) =>
        c.kind === "unavailable" ? [] : [{ name: c.name, ...this.#host.nameOf(c.name), digital: c.kind === "digital", unit: c.kind === "analog" ? c.unit : null, edges: edges[i] }]),
      decoders: bound && vd!.decoding ? await vd!.decoding.laid() : [],
      noted: [...noted].map(([kind, { count, channels }]) => ({ kind, count, channels: [...channels] })),
    };
  }

  /** Whether there is anything to lay over itself. */
  get #any(): boolean {
    const l = this.#host.loaded();
    if (!l) return false;
    const counts = this.#host.decode()?.foot?.some((f) => f.analysis != null && f.count !== null && f.count.says !== "0");
    return this.#tables.length > 0 || counts === true || l.info.channels.some((c) => c.kind === "digital") || this.#host.notes().some((a) => a.kind !== null);
  }

  // What is usual of what a view is taken at, and where it is ------------------------------------

  #foundOf(at: PersistenceAnchor): Found {
    const key = anchorKey(at);
    const found = this.#found.get(key) ?? { usual: null, along: NOWHERE, reading: null };
    this.#found.set(key, found);
    return found;
  }

  /** Where along the recording is what the view that shows is taken at. */
  get marks(): ArrayLike<number> {
    const { at } = this;
    return ((at && this.#found.get(anchorKey(at))?.along) ?? NOWHERE).starts;
  }

  /** Tells the views what is usual where they wait for it and that is known. */
  #measured(): void {
    const v = this.stood;
    const usual = v?.unmeasured && this.#found.get(anchorKey(v.table.anchor))?.usual;
    if (usual) this.#stand = this.#setup!.ask({ measured: usual });
  }

  #findShown(): void {
    const at = this.#stand && this.at;
    if (at) void this.#find(at).catch((e) => isAbort(e) || this.#host.fail(e));
  }

  /** Finds it for `at`, once; a decoded kind's comes from its fold (`folded`). */
  #find(at: PersistenceAnchor): Promise<void> {
    const found = this.#foundOf(at);
    if (at.by === "decoded") return Promise.resolve();
    return (found.reading ??= this.#look(at, found).catch((e) => {
      this.#found.delete(anchorKey(at));
      throw e;
    }));
  }

  async #look(at: PersistenceAnchor & { by: "edge" | "kind" }, found: Found): Promise<void> {
    const [l, of] = [this.#host.loaded()!, this.#of];
    const usual = (spans: readonly Ticks[]) => {
      if (of !== this.#of || !this.#setup) return;
      found.usual = this.#setup.usual(spans, l.info.length);
      if (this.stood?.unmeasured) this.follow();
    };
    if (at.by === "kind") {
      await this.#host.readNotes();
      const notes = this.#host.notes().filter((a) => a.kind === at.kind).sort((a, b) => a.start - b.start);
      found.along = { starts: notes.map((a) => a.start), part: 0 };
      usual(notes.slice(0, USUAL_OF).map((a) => [a.start, Math.max(0, (a.end ?? a.start) - a.start)]));
    } else found.along = await edgesOf(l, at, (starts) => usual(starts.map((t) => [t, 0])));
    if (of === this.#of) this.#host.said();
  }

  /** Some of what `table` is taken at, for a small picture (`LayPicturesHost.turns`). */
  async turns({ anchor, span }: DeclaredPersistence, most: number): Promise<readonly number[] | null> {
    const l = this.#host.loaded()!;
    if (anchor.by === "decoded") return null;
    await this.#find(anchor);
    const { start, end } = this.#part(span);
    const { along } = this.#foundOf(anchor);
    if (anchor.by === "edge") return someOf(l, anchor, along, [start, end], most);
    return spread(Array.from(along.starts).filter((t) => t >= start && t < end), most);
  }

  /** The view that laying `at` over itself would open, as a small picture of it is drawn; null where
   * there is none. */
  async offered(at: PersistenceAnchor, usual: (at: PersistenceAnchor & { by: "decoded" }, channel: string) => Promise<Usual | null>): Promise<DeclaredPersistence | null> {
    const setup = await this.load();
    if (!setup) return null;
    const found = this.#foundOf(at);
    if (at.by === "decoded") {
      const [channel] = setup.rows(at);
      if (channel !== undefined) found.usual ??= await usual(at, channel);
    } else await this.#find(at);
    const table = found.usual && setup.alone(this.#holds, at, found.usual);
    const within = this.#stretch();
    return table && within ? { ...table, span: { by: "ticks", start: within[0], end: within[1] } } : table;
  }

  // What the reader does -------------------------------------------------------------------------

  show(id: string | null): void {
    if (!this.#ask({ show: id })) this.#host.show(id);
  }

  /** The foot's entry: the view that showed last, or back from it to the timeline. The first there
   * is opens on a clock. */
  async press(): Promise<void> {
    if (this.shown !== null) return this.show(null);
    const id = this.#stand ? this.#stand.latest : (this.#last ?? this.#tables[0]?.id ?? null);
    if (id !== null) return this.show(id);
    this.#waits = !this.#waits;
    this.#host.said();
    if (this.#waits) await this.#first();
  }

  /** Has the press that waits for it, once the annotations are read too. */
  async #first(): Promise<void> {
    await this.load();
    if (!this.#waits || !this.#host.annotated()) return;
    this.#waits = false;
    const { latest = null, first = null } = this.#stand ?? {};
    if (latest !== null) this.show(latest);
    else if (first) await this.lay(first);
    else this.#host.said();
  }

  /** Shows the view taken at `at`: the one there is, else a new one; from A to B alone where they
   * are set. */
  async lay(at: PersistenceAnchor): Promise<void> {
    if ((await this.load()) && this.#ask({ lay: [at, this.#stretch()] })?.did === false) this.#host.say(FULL, 5000);
  }

  /** From A to B, where they are set, and that isn't the whole recording. */
  #stretch(): Ticks | null {
    const s = this.#host.stretch();
    const { length } = this.#host.loaded()!.info;
    return s && (s[0] > 0 || s[1] < length) ? [Math.max(0, s[0]), Math.min(length, s[1])] : null;
  }

  takeAway(): void {
    const name = this.stood?.name;
    if (this.#ask("takeAway")?.did) this.#host.say(`${name}: taken away`, 8000, () => this.#ask("undo"));
  }

  takeAt(at: PersistenceAnchor): void {
    this.#ask({ takeAt: at });
  }

  withRow(channel: string): void {
    this.#ask({ withRow: channel });
  }

  withoutRow(trace: number): void {
    this.#ask({ withoutRow: [trace] });
  }

  looked(around: Ticks): void {
    this.#ask({ look: around });
  }

  /** Has the view look at ticks `start` to `end` alone, or at the whole recording where that is all
   * of it. */
  lookAt(start: number, end: number): void {
    const length = this.#host.loaded()!.info.length;
    const [from, to] = [Math.max(0, Math.round(start)), Math.min(length, Math.round(end))];
    this.#ask({ lookAt: from <= 0 && to >= length ? null : [from, Math.max(from + 1, to)] });
  }

  /** Has it look at `to`, which keeps its length inside the recording. */
  slideTo({ start, end }: { readonly start: number; readonly end: number }): void {
    const { length } = this.#host.loaded()!.info;
    const from = Math.max(0, Math.min(start, length - (end - start)));
    this.lookAt(from, Math.min(length, from + (end - start)));
  }

  /** `factor` times as much of it, about `at`, or its middle. */
  widen(factor: number, at: number | null): void {
    const { length } = this.#host.loaded()!.info;
    const { start, end } = this.within;
    const [span, about] = [Math.min(length, Math.max(length / PIECES, (end - start) * factor)), at ?? (start + end) / 2];
    const from = about - ((about - start) / (end - start)) * span;
    this.slideTo({ start: from, end: from + span });
  }

  /** The least of the recording that it can look at. */
  get least(): number {
    return (this.#host.loaded()?.info.length ?? 0) / PIECES;
  }

  /** The part of the recording that the view that shows looks at. */
  get within(): { readonly start: number; readonly end: number } {
    const { shown } = this;
    return this.#part((shown === null ? null : this.table(shown)?.table.span) ?? null);
  }

  /** The same in whole ticks; null where a decoded item names it, whose place the notes don't have. */
  get part(): Ticks | null {
    const span = this.shown === null ? null : this.table(this.shown)?.table.span;
    return span?.by === "annotation" && !this.#host.loaded()?.annotations.byId.has(span.id) ? null : wholeTicks(this.within);
  }

  #part(span: DeclaredPersistence["span"]): { readonly start: number; readonly end: number } {
    const l = this.#host.loaded();
    const whole = { start: 0, end: l?.info.length ?? 0 };
    if (span?.by === "ticks") return { start: span.start, end: span.end };
    const named = span && l?.annotations.byId.get(span.id);
    return named ? { start: named.start, end: Math.max(named.start + 1, named.end ?? named.start) } : whole;
  }

  // The foot's entry -----------------------------------------------------------------------------

  /** What stands for them in the foot; null where nothing can be laid over itself. */
  entry(): Entry | null {
    if ((!this.#page && this.#tables.length === 0) || !this.#any) return null;
    const shown = this.shown ?? this.#stand?.shown ?? null;
    const on = shown !== null || this.#waits;
    const id = shown ?? (this.#stand ? this.#stand.latest : (this.#last ?? this.#tables[0]?.id ?? null));
    const table = id === null ? null : (this.table(id)?.table ?? null);
    const none = { key: LAYS, icon: "fold", count: null, fault: false, done: null, on } as const;
    const count = id === null ? undefined : this.#countOf(id);
    if (count === null) return { ...none, name: "persistence" };
    // One left before all were counted says none.
    const counted = (on || count?.all ? count : null) ?? (on ? { n: 0, total: 0, done: false } : null);
    // The first one's name comes with its count: what stands beside it moves once.
    if (!table || (counted?.n === 0 && !counted.done && !this.#named)) return { ...none, name: "persistence" };
    this.#named = true;
    return {
      ...none,
      name: table.label ?? this.#setup?.many(table.anchor, counted?.n ?? 0) ?? this.#host.called(table, true),
      count: counted && { says: formatCount(counted.n), widest: formatCount(counted.total), grows: !counted.done },
    };
  }
}
