// A view's decoding: the decode bound over its recording's `[[decode]]` tables, the recipe and the
// reader's changes, the aliases among its annotations and what a reference asks of them, the item
// selected and the seek past the window, the decoded tracks' names' controls,
// and the washes over what the pointer is on. It asks the view for what label.ts, readout.ts and
// shaping.ts ask; the view's stepper asks it for the item selected.

import { citesItem, fromCore, indexAnnotations, type Analysis, type Resolved } from "../annotations.ts";
import { reducedMotion } from "../face.ts";
import { EASE_MS, type Plot } from "../render/plot.ts";
import { isAbort, named } from "../source.ts";
import { expectedIn, expectedKey } from "../expected.ts";
import type { Loaded } from "./base.ts";
import { CITE_ROUNDS, decodeTarget, ViewDecode, type DecodeTarget, type Shown } from "../decode/tracks.ts";
import { sameKey, countedAt, stoppedAt, NOTHING_DECODED, type Box, type Picked } from "../render/decoded.ts";
import type { AliasAnnotation, AliasState, Analyses, AnalysisInfo, Expected, GroupKey, ItemAt, RecordLine, Selected, Shape } from "../decode/protocol.ts";
import { Seek } from "../decode/seek.ts";
import { isMergePreview } from "../merge-preview.ts";
import type { Decoded, Ways } from "./corner.ts";
import type { DecoderSheet } from "./decoders.ts";
import { scroller } from "./dom.ts";
import { NoteMoment, type NoteSpan } from "./note-moment.ts";
import type { Under } from "./card-shelf.ts";
import type { KeptHead } from "./kept-head.ts";
import type { Shelf } from "./shelf.ts";
import type { DecoderState, SelectedItem } from "./view.ts";
import type { Writer } from "./writer.ts";

/** What the plot says when a tap opens the details under the screen's foot. */
const DETAILS_BELOW = "The item's details are below";

/** Why nothing is selected where a decoder change, or a change of the moves the recording is read
 * with, left the selected item undecoded. */
const GONE = "The change leaves no such item here.";

/** The view's CSS for what the decoding draws over and beside the plot. */
export const DECODING_CSS = `.column-wash, .item-wash, .cell-wash, .figure-wash, .kept-wash { position: absolute; left: 0; top: 0; width: 1px; pointer-events: none; transform-origin: 0 0; will-change: transform; background: var(--wash, color-mix(in srgb, var(--ink, CanvasText) 12%, transparent)); }
.box-wash { position: absolute; left: 0; top: 0; pointer-events: none; background: var(--wash, color-mix(in srgb, var(--ink, CanvasText) 12%, transparent)); }
.outline { position: absolute; left: 0; top: 0; box-sizing: border-box; pointer-events: none; will-change: transform; border: 2px solid var(--ink, CanvasText); }
.outline.open { border-right: 0; }
/* What there is of its right side, over and under a gap. */
.outline.open::before, .outline.open::after { content: ""; position: absolute; right: 0; top: 0; width: 2px; height: calc(50% - 3px); background: var(--ink, CanvasText); }
.outline.open::after { top: auto; bottom: 0; }
.outline.solid { border: 0; background: var(--ink, CanvasText); }
`;

/** What the decoding needs of the view it decodes for. */
export interface DecodingHost {
  /** The view itself, which the page's scroll is measured by. */
  readonly element: HTMLElement;
  readonly root: ShadowRoot;
  readonly plot: Plot;
  readonly head: KeptHead;
  /** What stands under the rows. */
  under(): Under;
  /** What shows and changes the decoders where the view has the full tools. */
  tools(): { readonly shelf: Shelf; readonly setup: { readonly decoders: DecoderSheet }; readonly writer: Writer } | null;
  loaded(): Loaded | null;
  /** The same, while it is the recording the attributes name. */
  current(): Loaded | null;
  /** The channels the view shows moved or trimmed, which the decode reads so too. */
  shape(): Shape;
  open(): boolean;
  /** The column a crowded track counts under the pointer, its analysis and ticks, if any. */
  hoverColumn(): { readonly analysis: number; readonly start: number; readonly end: number } | null;
  layout(force: boolean): void;
  /** Shows the row at `lane` of analysis `id`, with what a page's article shows around an item it
   * cites there; or only opens the analysis where the row is folded away. */
  cite(id: string, lane: number): void;
  /** A page asks for an item of analysis `id`. */
  asked(id: string): void;
  reach(id: string, lane: number): void;
  viewChanged(): void;
  /** `w` kept inside the recording, as the view's own moves keep it. */
  clamped(w: { start: number; end: number }): { start: number; end: number };
  /** A span about `start` to `end`, as `show` opens an annotation. */
  around(start: number, end: number | null, length: number): { start: number; end: number };
  setWindow(start: number, end: number): void;
  settled(): Promise<void>;
  placeCursorAt(tick: number): void;
  /** The analyses were bound again, by a change or by the worker's word that they changed. */
  decodersChanged(): void;
  /** Another item is selected, or none, and the plot stays as it is drawn. */
  reselected(): void;
  /** The passes went on. */
  progressed(): void;
  /** The pair of edges selected. */
  pair(): { readonly start: number; readonly end: number } | null;
  say(text: string): void;
  emit(name: string, detail: unknown): void;
  fail(e: unknown): void;
  /** A problem `fail` told of has gone. */
  recovered(message: string): void;
}

/** `v` as JSON with each object's keys in order, so tables that hold the same read the same. */
function ordered(v: unknown): string {
  return JSON.stringify(v, (_, x: unknown) =>
    x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))) : x,
  );
}

/** What selecting `s` shows the reader, as JSON: all of it but `frameEnd`, `provisional` and what
 * its moment `lacks`. */
function shownOf(s: Selected): string {
  return ordered({ ...s, frameEnd: 0, provisional: false, moment: s.moment && { ...s.moment, lacks: null } });
}

/** How long an item is selected before what lies further around it is decoded, ms: not as a reader
 * steps through many. */
const REST_MS = 150;

/** A step to the item before or after the one selected, in its row. */
type Which = "previous" | "next";

/** A look past the window for an item (`#seek`). */
interface Look {
  readonly for: Which;
  /** The window it began from. */
  readonly from: { readonly start: number; readonly end: number };
  /** Whether it goes on: the view stands where it last put it, with the same item selected. */
  on(): boolean;
}

/** How wide the light over a figure is that is of one sample, CSS pixels. */
const POINT_PX = 9;

/** A wash over a stretch of the plot: an element over it, so that moving it draws no plot. It is a
 * pixel wide, placed and stretched by its transform alone, so it lays nothing out and paints
 * nothing. */
class Wash {
  readonly el: HTMLElement;
  readonly #plot: Plot;
  /** Its transform and height as last written. */
  #at = "";
  #height = -1;

  constructor(el: HTMLElement, plot: Plot) {
    [this.el, this.#plot] = [el, plot];
  }

  /** Over ticks `stretch` as the plot draws them now, or none, from `top` on, `height` high, and
   * about its middle where it is narrower than `least`. */
  place(stretch: readonly [number, number] | null, top: number, height: number, least = 1): void {
    const { el } = this;
    const l = this.#plot.layout;
    const [a, b] = stretch && l ? stretch.map((t) => this.#plot.xAt(t)) : [0, 0];
    const x0 = a - Math.floor(Math.max(0, least - (b - a)) / 2);
    const x1 = stretch && l ? Math.max(b, x0 + least) : 0;
    const [from, to] = l ? [Math.max(l.plotLeft, x0), Math.min(l.plotRight, x1)] : [0, 0];
    if (to <= from || height <= 0) {
      if (!el.hidden) el.hidden = true;
      return;
    }
    if (el.hidden) el.hidden = false;
    const at = `translate(${from}px, ${top}px) scaleX(${to - from})`;
    if (at !== this.#at) el.style.transform = this.#at = at;
    if (height !== this.#height) el.style.height = `${(this.#height = height)}px`;
  }
}

/** A wash down all rows: over the rows kept at the top one of its own, where they stay. */
class RowsWash {
  readonly #rest: Wash;
  readonly #kept: Wash;
  readonly #plot: Plot;
  readonly #head: KeptHead;

  constructor(el: HTMLElement, plot: Plot, head: KeptHead) {
    [this.#plot, this.#head] = [plot, head];
    this.#rest = new Wash(el, plot);
    const kept = Object.assign(document.createElement("div"), { className: "kept-wash", hidden: true, ariaHidden: "true" });
    this.#kept = new Wash(kept, plot);
    head.rows.append(kept);
  }

  place(stretch: readonly [number, number] | null, least = 1): void {
    const l = this.#plot.layout;
    const foot = Math.max(this.#head.foot, l?.rowsTop ?? 0);
    this.#kept.place(stretch, l?.rowsTop ?? 0, foot - (l?.rowsTop ?? 0), least);
    this.#rest.place(stretch, foot, (l?.height ?? 0) - foot, least);
  }
}

/** What of a page's `Ways` the decode is told. */
type DecodeWays = Pick<Ways, "values" | "listAtMost">;

export class Decoding {
  readonly #host: DecodingHost;
  readonly #root: ShadowRoot;
  readonly #plot: Plot;
  /** The wash over the host's `hoverColumn`, across its track. */
  readonly #columnWash: Wash;
  /** The washes down all rows over the item selected, and over the stretch one of its cells was read
   * from. */
  readonly #itemWash: RowsWash;
  readonly #cellWash: RowsWash;
  /** The wash over where a figure pressed in the list A to B is. */
  readonly #figureWash: RowsWash;
  #figureAt: readonly [number, number] | null = null;
  #cellAt: readonly [number, number] | null = null;
  /** The wash over the box under the pointer, an element over the plot as the column's is, so
   * moving onto a box draws no plot. */
  readonly #boxWash: HTMLElement;
  /** The outline of the item selected, and where it was last put. */
  readonly #outline: HTMLElement;
  #outlineAt = "";
  /** Its place and size as last written. */
  #boxWashAt = "";
  /** The item under the pointer, which it lies over. */
  #hoverItem: Picked | null = null;
  /** The recording's decode where its sidecar has `[[decode]]` tables, and the recording and tables
   * it binds. */
  #decode: ViewDecode | null = null;
  #decodeKey = "";
  /** The recording and the aliases the decode was bound for, apart from its tables. */
  #decodeAt = "";
  /** The address of the recording `#decode` reads. */
  #decoded = "";
  /** The tables of each `tickwave-recipe` the decode has fired, `ordered`, from the first that no
   * sidecar's text has named since. */
  #recipes: string[] = [];
  /** The recording with no tables to decode that "Add decoder…" or a recipe set bound a decode of
   * none over, which the reader's decoders join. */
  #bareFor: string | null = null;
  /** The item selected on a track. */
  #selectedItem: SelectedItem | null = null;
  /** The selected item in full, as its card shows it. */
  #selectedFull: Selected | null = null;
  /** The steps looked past the window for and found nothing, for the item selected. */
  #seekedNone = new Set<Which>();
  /** The look past the window under way (`#seek`). */
  #look: Look | null = null;
  #selectSeq = 0;
  /** A citation `selectedItem` was set to before the decode bound, applied once it has. */
  #pendingCite: string | null = null;
  /** The id of the analysis each track drew, by its place, as last laid out. */
  #trackIds: readonly string[] = [];
  /** Tables `recipe` was set to before the decode bound, taken once it has. */
  #pendingRecipe: string | null = null;
  /** The sidecar's annotations with the decode's aliases at their places, by what they came from. */
  #merged: { readonly from: Resolved; readonly aliases: readonly AliasAnnotation[]; readonly out: Resolved } | null = null;
  /** How many of the references' asks for an alias's state (`ALIAS`) are out. */
  #asked = 0;
  /** The reader's changes under way. */
  readonly #changing = new Set<Promise<void>>();
  /** What a reference has asked to hear of alias changes (`WATCH`). */
  readonly #watchers = new Set<() => void>();
  /** Why each analysis left out of the decode was, as last said. */
  #leftOut: readonly string[] = [];
  /** The shape the decode reads the recording with, as bound or last given, as JSON. */
  #shapeKey = "[]";
  /** The errors the reader expects in a recording otherwise than its sidecar has it, by its address,
   * for as long as the page is open: `all` of them, and what the sidecar said, `but`. Null of that
   * while a page is writing `all` into the sidecar, which then says so itself. */
  readonly #expected = new Map<string, { readonly all: Expected; readonly but: string | null }>();
  /** What the decode was last told that the reader expects, by `expectedKey`. */
  #expecting = "";
  /** How the page's reader has values written and how much of a list stays decoded, and what of that
   * the decode was last told. */
  #ways: DecodeWays | null = null;
  #told: DecodeWays | null = null;
  /** The item kept beside the one selected, where its words are old: the window doesn't hold it. */
  #keptBehind: Selected | null = null;

  constructor(host: DecodingHost) {
    this.#host = host;
    this.#root = host.root;
    this.#plot = host.plot;
    const mark = (of: string) => this.#root.querySelector<HTMLElement>(of)!;
    const down = (of: string) => new RowsWash(mark(of), this.#plot, host.head);
    this.#columnWash = new Wash(mark(".column-wash"), this.#plot);
    [this.#itemWash, this.#cellWash, this.#figureWash] = [down(".item-wash"), down(".cell-wash"), down(".figure-wash")];
    this.#boxWash = this.#root.querySelector(".box-wash")!;
    this.#outline = this.#root.querySelector(".outline")!;
    this.#plot.trackSource = {
      need: (w, width, columns, bit) => this.#decode?.ask(w, width, columns, bit),
      prune: (drawn) => {
        const d = this.#decode;
        if (!d) return { kept: null };
        return d.prune(drawn) ? { kept: d.kept, paint: d.paint } : { kept: d.kept };
      },
      // The tracks for the window, no alias's item still deriving from a record's checkpoint, and
      // each reference told where its alias stands, which describes it.
      settled: () => this.#asked === 0 && (this.#decode?.settled(this.#plot.view) ?? true) && !(this.#decode?.aliases?.annotations ?? []).some((a) => a.deriving),
    };
  }

  get #under(): Under {
    return this.#host.under();
  }

  get #shelf(): Shelf | undefined {
    return this.#host.tools()?.shelf;
  }

  get #sheet(): DecoderSheet | undefined {
    return this.#host.tools()?.setup.decoders;
  }

  /** The decode bound, if any. */
  get decode(): ViewDecode | null {
    return this.#decode;
  }

  /** The item selected in full, as its card shows it, if any. */
  get selectedFull(): Selected | null {
    return this.#selectedFull;
  }

  /** Whether there may be an item to step to in the row of the one selected. */
  canStep(which: Which): boolean {
    const s = this.#selectedFull;
    // Where the window's items hold no other, the step looks past the window, if the decode's tally
    // of the whole recording says its row has one there.
    return !!s && (s.inRow[which] !== null || (s.beyond[which] && !this.#seekedNone.has(which)));
  }

  /**
   * The recording's decode, bound once its sidecar's `[[decode]]` tables are known, and again for
   * another recording or other tables. Until it binds, the plot holds its layout, so its first
   * frame lays every track out with its rows. Tables that are the decode's own as the reader has
   * them, as an editor writes a reader's change back into the sidecar, bind nothing: the decode
   * goes on, its passes, selection and lists as they are. Nor do the tables of a change the reader
   * has made another since: the view can read the text written for one after the next is made.
   * Off the page nothing binds; back on it, a decode closed meanwhile is bound again.
   */
  decodeFor(l: Loaded): void {
    if (!this.#host.element.isConnected) return;
    const d = l.annotations.decode;
    // No tables decode nothing, unless a decode of none was asked for, or a recipe waits for one.
    if (d.analyses.length === 0 && this.#pendingRecipe !== null) this.#bareFor = l.src.href;
    const none = d.analyses.length === 0 && this.#bareFor !== l.src.href;
    // The aliases without their places, which move as more of a bundled sidecar is read and bind
    // nothing: the lane takes them from the annotations as read (`annotationsOf`). With them, the
    // generators' names, which the session holds for an analysis a reader adds.
    const aliasesAndGenerators = `${JSON.stringify(d.pending.map((w) => w.alias))}\n${JSON.stringify(d.generators)}`;
    const key = none ? "" : `${l.src.href}\n${JSON.stringify(d.analyses)}\n${aliasesAndGenerators}`;
    const at = `${l.src.href}\n${aliasesAndGenerators}`;
    const had = this.#decode;
    let same = key === this.#decodeKey;
    const own = had?.analyses;
    if (!same && key !== "" && at === this.#decodeAt && own) {
      const tables = ordered(d.analyses);
      const k = this.#recipes.indexOf(tables);
      same = k >= 0 || tables === ordered(own.tables);
      if (same) this.#recipes.splice(0, k + 1);
    }
    this.#decodeKey = key;
    if (same && !had?.closed) return this.#expectSaid(l);
    this.#decodeAt = at;
    this.#recipes = [];
    const target = key ? decodeTarget(l.src) : null;
    if (same && target && own) {
      if (ordered(own.tables) !== ordered(d.analyses)) this.#pendingRecipe ??= own.recipe;
      this.#bind(l, target, true);
      return;
    }
    had?.close();
    this.#clear(l);
    if (had) this.#shelf?.decodeChanged();
    this.#plot.decodeHeld = target !== null;
    if (target) this.#bind(l, target, false);
  }

  /** Nothing decoded over `l`. */
  #clear(l: Loaded): void {
    this.#decode = null;
    this.#sayLeftOut([]);
    this.#plot.decoded = NOTHING_DECODED;
    this.#trackIds = [];
    this.hover(null);
    this.selectItem(null);
    this.#merged = null;
    this.#plot.annotate(l.annotations);
  }

  /** Binds `l`'s analyses. `again` where the view shows what a decode of them that is closed held:
   * its tracks, its item selected and its lists stay, and go over to this one. */
  #bind(l: Loaded, target: DecodeTarget, again: boolean): void {
    const expected = this.#expectedIn(l);
    this.#expecting = expectedKey(expected);
    const d = l.annotations.decode;
    const plot = this.#plot;
    const shape = this.#host.shape();
    this.#shapeKey = JSON.stringify(shape);
    const decode = new ViewDecode(target, d.analyses, d.pending, {
      changed: () => {
        if (this.#decode !== decode) return;
        const picked = plot.selectedItem;
        if (picked && decode.answers[picked.analysis] && decode.answers[picked.analysis] !== plot.decoded.answers[picked.analysis]) void this.#refreshSelected(decode);
        plot.decoded = { ...plot.decoded, answers: decode.answers, kept: decode.kept, paint: decode.paint, counted: decode.counted };
        plot.invalidate();
        this.noted.wentOn();
        if (this.#keptBehind) void this.#keptAgain(decode);
      },
      progressed: () => {
        if (this.#decode !== decode) return;
        this.#shelf?.progressed();
        this.#sheet?.refresh();
        this.#host.progressed();
        if (decode.errors?.ticks === plot.decoded.errors) return;
        plot.decoded = { ...plot.decoded, errors: decode.errors?.ticks };
        plot.invalidate();
      },
      decoders: (changed) => {
        if (this.#decode === decode) this.#decodersChanged(decode, changed);
      },
      aliased: () => {
        if (this.#decode === decode) this.aliased();
      },
      failed: (e, again) => {
        if (this.#decode !== decode) return;
        this.#host.fail(e);
        // The rows wait for no bind whose reads fail: its tracks join them once it lands.
        if (!again || !plot.decodeHeld) return;
        plot.decodeHeld = false;
        this.#host.layout(true);
      },
      recovered: (message) => this.#host.recovered(message),
    }, { generators: d.generators, shape, errors: true, expected, ...this.#ways });
    this.#told = this.#ways;
    this.#decode = decode;
    this.#decoded = l.src.href;
    // What lies around the card's item was asked of the decode before.
    this.#stopResting();
    void decode.ready.then(async (bound) => {
      if (this.#decode !== decode) return;
      if (again && bound) {
        if (!(await this.#applyRecipe())) this.#decodersChanged(decode, true);
        if (this.#decode !== decode) return;
        this.#shelf?.decodeChanged();
        this.aliased();
        void this.#applyCite();
        void this.#applyShape();
        void this.#applyWays();
        if (plot.shownNames.size > 0) void this.#applyNames();
        this.#host.layout(true);
        return;
      }
      if (again) this.#clear(l);
      if (bound) {
        plot.decoded = { ...plot.decoded, specs: decode.specs, order: decode.order, answers: decode.answers };
        this.#trackIds = bound.analyses.analyses.map((a) => a.id);
        this.#under.tracksChanged(() => null);
      } else this.#shelf?.foots();
      plot.decodeHeld = false;
      this.#host.layout(true);
      if (bound) {
        this.#sayLeftOut(bound.analyses.leftOut);
        this.aliased();
        this.noted.stale();
        this.#host.emit("tickwave-decode", this.decoders);
        void this.#applyRecipe();
        void this.#applyCite();
        void this.#applyShape();
        void this.#applyWays();
        if (plot.shownNames.size > 0) void this.#applyNames();
      }
    });
  }

  #decodersChanged(decode: ViewDecode, changed: boolean): void {
    const plot = this.#plot;
    if (changed) this.#sayLeftOut(decode.analyses?.leftOut ?? []);
    // What was drawn before a change of the analyses stands for none of them now.
    plot.decoded = { ...plot.decoded, kept: decode.kept, paint: decode.paint, counted: decode.counted };
    this.#tracksOf(decode, changed);
    void this.#reselect(decode);
    this.noted.stale();
    this.#sheet?.refresh();
    this.#host.emit("tickwave-decode", this.decoders);
    this.#host.decodersChanged();
    for (const w of this.#watchers) w();
  }

  /** Says why each analysis was left out that wasn't before, and no more of each that no longer is:
   * a module loaded can have the decoder one lacked. */
  #sayLeftOut(now: readonly string[]): void {
    const was = this.#leftOut;
    this.#leftOut = now;
    for (const why of was) if (!now.includes(why)) this.#host.recovered(why);
    for (const why of now) if (!was.includes(why)) this.#host.fail(new Error(why));
  }

  /** The view's shape has settled (`ShapingHost.shapeSettled`): where it differs from the one the
   * decode reads with, it binds again in place over the recording moved and trimmed as the view
   * shows it. The shelf, the sheets and the record line stay, and the selection is read again
   * (`decoders` hook, `#reselect`): an item on a moved channel goes, as its id moves with it, and
   * so does one the trims leave out. */
  shapeSettled(): void {
    void this.#applyShape();
  }

  /** The view shows its channels under other names: what `+ Row` can add starts its
   * ports by them. */
  namesChanged(): void {
    void this.#applyNames();
  }

  async #applyNames(): Promise<void> {
    const decode = this.#decode;
    if (!decode?.bound) return;
    try {
      await decode.setNames(this.#plot.shownNames);
    } catch (e) {
      if (this.#decode === decode && !isAbort(e)) this.#host.fail(e);
      return;
    }
    if (this.#decode === decode) this.#sheet?.refresh();
  }

  async #applyShape(): Promise<void> {
    const decode = this.#decode;
    if (!decode?.bound) return;
    const shape = this.#host.shape();
    const key = JSON.stringify(shape);
    const was = this.#shapeKey;
    if (key === was) return;
    this.#shapeKey = key;
    try {
      await decode.setShape(shape);
    } catch (e) {
      if (this.#decode !== decode || isAbort(e)) return;
      if (this.#shapeKey === key) this.#shapeKey = was;
      this.#host.fail(e);
    }
  }

  /** Values are written so, and so much of a list stays decoded, in this decode and those after it. */
  works(ways: DecodeWays): Promise<void> {
    this.#ways = ways;
    return this.#underWay(this.#applyWays());
  }

  async #applyWays(): Promise<void> {
    const [decode, ways, was] = [this.#decode, this.#ways, this.#told];
    if (!decode?.bound || !ways) return;
    this.#told = ways;
    const [limited, said] = [ways.listAtMost !== was?.listAtMost, ways.values !== was?.values];
    try {
      // Both are asked at once, so that a later change's come after them.
      await Promise.all([limited && decode.setListAtMost(ways.listAtMost), said && decode.setValues(ways.values)]);
      if (this.#decode !== decode) return;
      if (limited) this.#shelf?.limited();
      if (!said) return;
      this.#shelf?.resaid();
      this.noted.stale();
      await this.#cardsAgain(decode, (s) => ({ ...s, provisional: true }));
    } catch (e) {
      if (this.#decode === decode && !isAbort(e)) this.#host.fail(e);
    }
  }

  /** What stays decoded of the list open, or of the longest, in so many `columns`. */
  async stays(columns: number): Promise<Decoded | null> {
    const [decode, l, { start, end }] = [this.#decode, this.#host.loaded(), this.#plot.view];
    const keeps = l && (await decode?.keeps(this.#shelf?.decoder ?? null, [start, end], columns));
    const of = keeps && decode?.analyses?.analyses[keeps.analysis];
    return of ? { ...keeps, name: of.label, window: [start, end], length: l.info.length } : null;
  }

  /** The tracks laid out again where the analyses changed: one added, left out or bound afresh,
   * as `recipe` can make them. The selection and the shelf's list keep what they stood for,
   * at its place now, where it is still bound. */
  #tracksOf(decode: ViewDecode, changed: boolean): void {
    const plot = this.#plot;
    const specs = decode.specs;
    if (JSON.stringify([specs, decode.order]) === JSON.stringify([plot.decoded.specs, plot.decoded.order])) {
      if (!changed) return;
      this.#shelf?.decodeChanged();
      // Its wires may be others now, and its place with them.
      this.#host.layout(true);
      return;
    }
    const ids = (decode.analyses?.analyses ?? []).map((a) => a.id);
    const was = this.#trackIds;
    const place = (k: number): number | null => {
      const at = ids.indexOf(was[k] ?? "");
      return at < 0 ? null : at;
    };
    plot.decoded = { ...plot.decoded, specs, order: decode.order, answers: decode.answers, kept: decode.kept, paint: decode.paint, counted: decode.counted };
    this.#trackIds = ids;
    const s = plot.selectedItem;
    const at = s ? place(s.analysis) : null;
    if (s && at === null) this.selectItem(null);
    else if (s && at !== null) plot.selectedItem = { ...s, analysis: at };
    this.#under.tracksChanged(place);
    this.#host.layout(true);
  }

  /** `l`'s annotations with the decode's aliases of decoded items among them, each at its place
   * in sidecar order: annotations like any other, for the lane, the stepper, `window=` and
   * `show()`. */
  annotationsOf(l: Loaded): Resolved {
    const aliases = this.#decode?.aliases?.annotations ?? [];
    if (aliases.length === 0) return l.annotations;
    const m = this.#merged;
    if (m && m.from === l.annotations && m.aliases === aliases) return m.out;
    const list = [...l.annotations.list];
    // Each at its place among the annotations as now read, which moves as more are: the decode
    // keeps the place it was bound with.
    const places = new Map(l.annotations.decode.pending.map((w) => [w.alias.id, w.place]));
    const place = (a: AliasAnnotation) => places.get(a.annotation.id) ?? a.place;
    for (const a of [...aliases].sort((x, y) => place(x) - place(y))) list.splice(Math.min(place(a), list.length), 0, fromCore(a.annotation));
    const r = l.annotations;
    const out = indexAnnotations(list, r.errors, r.partial, r.declared, r.notes, r.decode);
    this.#merged = { from: r, aliases, out };
    return out;
  }

  /** How far along the recording every error is found: null once it is searched whole, or where
   * nothing searches it. */
  get searched(): number | null {
    const errors = this.#decode?.errors;
    return errors && (!errors.over || errors.full) ? errors.at : null;
  }

  /** Each alias among the annotations, by id: its anchor and its look. */
  aliasNotes(): Map<string, { anchor: number; look: AliasAnnotation["look"] }> {
    const aliases = this.#decode?.aliases?.annotations ?? [];
    return new Map(aliases.map((a) => [a.annotation.id, { anchor: a.anchor, look: a.look }]));
  }

  /** An alias's state changed: the lane, the card and a reference listening take it in. */
  aliased(): void {
    const l = this.#host.loaded();
    if (l) {
      const shown = this.annotationsOf(l);
      const others = this.#plot.annotations !== shown;
      this.#plot.annotate(shown, this.aliasNotes());
      if (others) this.#under.notesChanged();
      this.#plot.invalidate();
      this.#shelf?.stepsChanged();
    }
    this.#sheet?.refresh();
    for (const w of this.#watchers) w();
  }

  /** The view's `recipe`. */
  get recipe(): string | null {
    return this.#decode?.analyses?.recipe ?? null;
  }

  set recipe(text: string) {
    this.#pendingRecipe = String(text);
    // Over a recording with no tables and nothing decoded yet, a decode of none to take it.
    const l = this.#host.current();
    if (l && !this.#decode) this.#bareDecode(l);
    void this.#applyRecipe();
  }

  /** The view's `recipe`, or the one it is to take, where a change of it isn't in `tables`, a
   * sidecar's; else null. */
  changedRecipe(tables: readonly Analysis[]): string | null {
    if (this.#pendingRecipe !== null) return this.#pendingRecipe;
    const own = this.#decode?.analyses;
    return own?.differs && ordered(own.tables) !== ordered(tables) ? own.recipe : null;
  }

  /** Another recording is asked for: the recipe and the item that waited were for the last one. */
  otherRecording(): void {
    this.#pendingRecipe = null;
    this.#pendingCite = null;
  }

  /** Binds a decode of no tables over `l`, a recording with none, where none is bound, as a recipe
   * set or a decoder added needs one. */
  #bareDecode(l: Loaded): void {
    if (this.#decode || l.annotations.decode.analyses.length > 0) return;
    this.#bareFor = l.src.href;
    this.decodeFor(l);
  }

  /** Whether a recipe waited and was taken. */
  async #applyRecipe(): Promise<boolean> {
    const text = this.#pendingRecipe;
    const decode = this.#decode;
    if (text === null || !decode?.bound || !this.#host.current()) return false;
    this.#pendingRecipe = null;
    try {
      const taken = decode.setRecipe(text);
      void this.#underWay(taken.catch(() => {}));
      await taken;
      return true;
    } catch (e) {
      if (this.#decode === decode && !isAbort(e)) this.#host.fail(named("TickwaveRecipeError", e instanceof Error ? e.message : String(e)));
      return false;
    }
  }

  /** The view's `[ALIAS]`. */
  async alias(id: string): Promise<AliasState | null> {
    const l = this.#host.loaded();
    const decode = this.#decode;
    if (!l || !decode?.bound) return null;
    const alias = l.annotations.decode.pending.some((w) => w.alias.id === id);
    if (!alias && (l.annotations.byId.has(id) || !citesItem(id, l.annotations.decode.analyses))) return null;
    this.#asked++;
    try {
      // A decoded item cited directly: watched, as an alias with no fields of its own.
      if (!alias) await decode.watch(id);
      return await decode.aliasState(id);
    } finally {
      this.#asked--;
      // The next frame looks again at whether the view has settled, the reference described by then.
      this.#plot.invalidate();
    }
  }

  /** A reader's change, from a decoder's form or a track's name: fires `tickwave-recipe` once
   * made. One refused changes nothing; the form says why of a change it sent. Nor does one of an
   * analysis gone meanwhile, as where Remove is pressed again before the first press is answered.
   * The shelf keeps its place on screen: the page scrolls by what a track added grew above it. */
  readerChange(make: (d: ViewDecode) => Promise<boolean>): Promise<void> {
    return this.#underWay(this.#readerChange(make));
  }

  /** The view's `[CHANGING]`. */
  async changing(): Promise<void> {
    await Promise.all(this.#changing);
  }

  #underWay(change: Promise<void>): Promise<void> {
    const made = change.finally(() => this.#changing.delete(made));
    this.#changing.add(made);
    return made;
  }

  async #readerChange(make: (d: ViewDecode) => Promise<boolean>): Promise<void> {
    const decode = this.#decode;
    if (!decode?.bound) return;
    const { el } = this.#under;
    const place = () => (el.hidden ? 0 : this.#under.top);
    const top = place();
    let made: boolean;
    try {
      made = await make(decode);
    } catch (e) {
      if (this.#decode === decode && !isAbort(e)) this.#host.fail(e);
      return;
    } finally {
      const grew = place() - top;
      if (!el.hidden && top !== 0 && grew !== 0) scroller(this.#host.element)?.scrollBy(0, grew);
    }
    if (made && this.#decode === decode && decode.analyses?.refused === null) this.#fireRecipe(decode.analyses);
  }

  /** The view's `[USE_RECORDING]`: a reader's change, from a reference's control. */
  useRecording(id: string, on: boolean): Promise<void> {
    return this.#underWay(this.#useRecording(id, on));
  }

  async #useRecording(id: string, on: boolean): Promise<void> {
    const decode = this.#decode;
    if (!decode?.bound) return;
    try {
      await decode.useRecording(id, on);
    } catch (e) {
      if (this.#decode === decode && !isAbort(e)) this.#host.fail(e);
      return;
    }
    if (this.#decode === decode && decode.analyses) this.#fireRecipe(decode.analyses);
  }

  #fireRecipe(analyses: Analyses): void {
    this.#recipes.push(ordered(analyses.tables));
    this.#host.emit("tickwave-recipe", { recipe: analyses.recipe });
  }

  /** The view's `[WATCH]`. */
  watch(f: () => void): () => void {
    this.#watchers.add(f);
    return () => this.#watchers.delete(f);
  }

  /** The line on the decode record; null where it gives every analysis whole. */
  get recordLine(): RecordLine | null {
    return this.#decode?.line ?? null;
  }

  /** The view's `decoders`. */
  get decoders(): DecoderState[] {
    return (this.#decode?.analyses?.analyses ?? []).map((a) => ({
      id: a.id,
      decoder: a.decoder,
      settings: Object.fromEntries(a.settings.map((s) => [s.name, s.value])),
      from: a.from,
      why: a.why,
    }));
  }

  /** The view's `selectedItem`. */
  get selectedItem(): SelectedItem | null {
    return this.#selectedItem;
  }

  set selectedItem(citation: string | null) {
    this.#pendingCite = citation;
    if (citation === null) this.selectItem(null);
    else void this.#applyCite();
  }

  /** Selects the item a card names, whose row stays hidden where it is. */
  follow(citation: string): void {
    this.#pendingCite = citation;
    void this.#applyCite(false);
  }

  /** The selection kept across a change of the analyses, read again once the change has decoded
   * its analysis over a window holding it: the item as the change leaves it, or none, with why,
   * where it leaves no such item. Until then, as where the change leaves the window counted
   * rather than decoded, it stays as it was. */
  async #reselect(decode: ViewDecode): Promise<void> {
    const seq = this.#selectSeq;
    const kept = this.#plot.selectedItem;
    if (!kept) return;
    await decode.decodedAt(kept.analysis, kept.start);
    // A later change waits for its own answer, where it moved the selection to another place.
    const s = this.#plot.selectedItem;
    const info = s && decode.analyses?.analyses[s.analysis];
    if (this.#decode !== decode || seq !== this.#selectSeq || !s || !info || s.analysis !== kept.analysis) return;
    try {
      const again = await decode.select(s.analysis, s.key);
      if (this.#decode !== decode || seq !== this.#selectSeq) return;
      if (again) this.#picked(again, info, false);
      else {
        ++this.#selectSeq;
        this.#none(GONE, false);
      }
    } catch (e) {
      if (!isAbort(e)) this.#host.fail(e);
    }
  }

  /** Why the view can't decode what it shows, which `+ Row` says; null where it can, or
   * shows nothing. The decode worker reads one file, and a merge's preview is in none. */
  get cannot(): string | null {
    const src = this.#host.loaded()?.src;
    if (!src || decodeTarget(src)) return null;
    return isMergePreview(src) ? "save the merge first" : "not for this recording";
  }

  /** `+ Row`: the sheet on the list of what can be added, the focus going back to `back` once it
   * shuts. Over a recording with nothing decoded, it binds a decode of no tables meanwhile, which has
   * the decoders to offer. */
  addRow(back: () => HTMLElement): void {
    this.#sheet?.openAdd(back);
    const l = this.#host.loaded();
    if (l && this.cannot === null && this.#sheet?.open) this.#bareDecode(l);
  }

  /** Clears the selection, or selects the item in `box`, which stays where it is drawn: where the
   * details it opens lie under the screen's foot, the plot says they are below, and the page stays
   * where it is. */
  selectItem(box: Box | null): void {
    if (box) {
      const at = { analysis: box.analysis, key: box.key, start: box.start, end: null, frameEnd: box.end };
      void this.select(at, false).then(() => {
        if (this.#selectedFull && this.#under.below) this.#host.say(DETAILS_BELOW);
      });
      return;
    }
    ++this.#selectSeq;
    this.#none(null, false);
  }

  /** Outlines `item` where the plot drew it, or none. */
  #outlines(item: Picked | null): void {
    this.#plot.selectedItem = item;
    this.placeSelected();
    this.#host.reselected();
  }

  /** Nothing selected, with `why` in the shelf; `tickwave-item` null where an item was selected,
   * or `always`. */
  #none(why: string | null, always: boolean): void {
    const plot = this.#plot;
    if (plot.selectedItem) this.#outlines(null);
    this.#under.setSelected(null, why);
    const was = this.#selectedItem;
    this.#selectedItem = null;
    if (this.#selectedFull) {
      this.#selectedFull = null;
      this.#reachItem();
      this.#seekedNone.clear();
    }
    if (was || always) this.#host.emit("tickwave-item", null);
  }

  /** What a later answer can still add to the selected item, its end or what came before a window
   * decoded ahead of the pass: a read in flight, and the decode of one more asked for meanwhile,
   * which the next frame sends. */
  #readingMore = false;
  #pendingMore: { readonly decode: ViewDecode; readonly always: boolean } | null = null;
  #moreFrame = 0;

  async #refreshSelected(decode: ViewDecode, always = false): Promise<void> {
    const s = this.#selectedFull;
    const picked = this.#plot.selectedItem;
    if (this.#decode !== decode || !s || (!always && !s.provisional && (s.end !== null || s.cut !== null)) || !picked || s.analysis !== picked.analysis || !sameKey(s.key, picked.key)) return;
    if (this.#readingMore || this.#moreFrame) {
      this.#pendingMore = { decode, always: always || this.#pendingMore?.always === true };
      return;
    }
    const info = decode.analyses?.analyses[s.analysis];
    if (!info) return;
    const seq = this.#selectSeq;
    this.#readingMore = true;
    try {
      const again = await decode.select(s.analysis, s.key);
      if (this.#decode !== decode || seq !== this.#selectSeq || this.#selectedFull !== s || this.#plot.selectedItem !== picked) return;
      if (again && again.citation === s.citation) {
        // An answer that shows what the last did changes nothing; its extent only frames the item.
        if (shownOf(again) === shownOf(s)) this.#selectedFull = again;
        else this.#picked(again, info, false);
      }
    } catch (e) {
      if (!isAbort(e) && this.#decode === decode && seq === this.#selectSeq) this.#host.fail(e);
    } finally {
      this.#readingMore = false;
      if (this.#pendingMore) {
        this.#moreFrame = requestAnimationFrame(() => {
          this.#moreFrame = 0;
          const pending = this.#pendingMore;
          this.#pendingMore = null;
          if (pending) void this.#refreshSelected(pending.decode, pending.always);
        });
      }
    }
  }

  /** The errors the reader expects in `l`. */
  #expectedIn(l: Loaded): Expected {
    const says = expectedIn(l.annotations.declared.view);
    const own = this.#expected.get(l.src.href);
    return own && (own.but === null || own.but === expectedKey(says)) ? own.all : says;
  }

  /** Has the decode expect the errors that the sidecar of `l`, read again, says. */
  #expectSaid(l: Loaded): void {
    const [decode, all] = [this.#decode, this.#expectedIn(l)];
    if (!decode || expectedKey(all) === this.#expecting) return;
    this.#expecting = expectedKey(all);
    void this.#expects(decode, decode.expectOnly(all));
  }

  /** The reader expects the errors of group `of`, or no more. */
  expect(of: GroupKey, expects: boolean): Promise<void> {
    return this.#underWay(this.#expect(of, expects));
  }

  async #expect(of: GroupKey, expects: boolean): Promise<void> {
    const decode = this.#decode;
    if (!decode) return;
    this.#shelf?.expected(of, expects);
    const asked = decode.expect(of, expects);
    const all = await this.#expects(decode, asked);
    if (all) void this.#keepExpected(this.#decoded, all);
  }

  /** Keeps `all`, the errors the reader now expects in the recording at `src`: in the page's file, or
   * here where no page has one or it doesn't take them. */
  async #keepExpected(src: string, all: Expected): Promise<void> {
    const says = () => expectedKey(expectedIn(this.#host.loaded()?.annotations.declared.view));
    const written = this.#host.tools()?.writer.expects(all) ?? null;
    const own = { all, but: written ? null : says() };
    this.#expected.set(src, own);
    if (!written) return;
    const took = await written;
    // They have changed again since.
    if (this.#expected.get(src) !== own) return;
    if (!took) return void this.#expected.set(src, { all, but: says() });
    this.#expected.delete(src);
    const l = this.#host.loaded();
    if (l?.src.href === src && this.#decoded === src) this.#expectSaid(l);
  }

  /** The decode expects what `asked` answers, all of them: the list, the strip and the foot hear it
   * from the search, and the cards here. Null where that has failed, or the decode is another now. */
  async #expects(decode: ViewDecode, asked: Promise<Expected | null>): Promise<Expected | null> {
    try {
      const all = await asked;
      if (this.#decode !== decode || !all) return null;
      this.#expecting = expectedKey(all);
      this.noted.stale();
      void this.#cardsExpect(decode, all).catch((e) => this.#decode === decode && !isAbort(e) && this.#host.fail(e));
      return all;
    } catch (e) {
      if (this.#decode === decode && !isAbort(e)) this.#host.fail(e);
      return null;
    }
  }

  #cardsExpect(decode: ViewDecode, all: Expected): Promise<void> {
    return this.#cardsAgain(decode, (s) => {
      if (!s.error) return s;
      const { of, says } = s.error;
      const kindOf = of !== "notes" && "kind" in of ? decode.analyses?.analyses[of.kind.analysis]?.id : null;
      const expected = all.some((e) => ("words" in e ? kindOf === null && e.words === says : e.kind.analysis === kindOf && e.kind.kind === says));
      return { ...s, error: { ...s.error, expected }, cells: s.cells.map((c) => ({ ...c, error: c.error && !expected })), provisional: true };
    });
  }

  /** The cards' items read again. One that the window doesn't hold can't be until it is shown: it is as
   * `meanwhile` has it, provisional where it is to be read then. */
  async #cardsAgain(decode: ViewDecode, meanwhile: (s: Selected) => Selected): Promise<void> {
    const again = async (s: Selected) => (await decode.select(s.analysis, s.key)) ?? meanwhile(s);
    const s = this.#selectedFull;
    const now = s && (await again(s));
    const info = now && decode.analyses?.analyses[now.analysis];
    if (now && info && this.#decode === decode && this.#selectedFull === s) this.#picked(now, info, false);
    const shelf = this.#shelf;
    const kept = shelf?.kept;
    const keep = kept && (await again(kept));
    if (!shelf || !keep || this.#decode !== decode || shelf.kept !== kept) return;
    shelf.kept = keep;
    this.#keptBehind = keep.provisional ? keep : null;
  }

  /** The item kept read again, once the window holds it. */
  async #keptAgain(decode: ViewDecode): Promise<void> {
    const [kept, shelf] = [this.#keptBehind, this.#shelf];
    if (!kept || !shelf || shelf.kept !== kept) return void (this.#keptBehind = null);
    const now = await decode.select(kept.analysis, kept.key).catch(() => null);
    if (now && this.#decode === decode && shelf.kept === kept) [shelf.kept, this.#keptBehind] = [now, null];
  }

  /** Waits for the reader to rest on what is selected, whose card lacks what lies around it. */
  #resting: ReturnType<typeof setTimeout> | null = null;
  /** The item, by its citation, or the note last waited for. */
  #rested: string | null = null;
  #aroundCame: Promise<void> = Promise.resolve();
  #stopWaiting = (): void => {};

  /** Resolves once the card has what lies around its item or its note, or waits for it no more. */
  get whole(): Promise<void> {
    return this.noted.asked.then(() => this.#aroundCame);
  }

  /** Has what lies `around` the item or the note `of` decoded too, for its card, once the reader
   * has rested on it, and then reads its card `again`. None of null. */
  #reachAround(of: string | null, around: readonly [number, number] | null, again: () => Promise<void>): void {
    const decode = this.#decode;
    if (of !== this.#rested) {
      this.#stopResting();
      void decode?.reach(null);
    }
    if (!decode || of === null || !around || this.#rested !== null) return;
    this.#rested = of;
    this.#aroundCame = new Promise((resolve) => (this.#stopWaiting = resolve));
    const waited = this.#stopWaiting;
    this.#resting = setTimeout(() => {
      this.#resting = null;
      void decode.reach(around).then(again).finally(waited);
    }, REST_MS);
  }

  /** What lies around the item selected, while no note stands on the card in its place: with the full
   * tools the card says what else happened then. */
  #reachItem(): void {
    if (!this.#shelf || this.noted.on) return;
    const [s, decode] = [this.#selectedFull, this.#decode];
    this.#reachAround(s?.citation ?? null, s && !s.provisional ? (s.moment?.lacks ?? null) : null, () => this.#refreshSelected(decode!, true));
  }

  /** What happened while the note on the card lasted. */
  readonly noted = new NoteMoment({
    decode: () => this.#decode,
    sees: (n) => n.start < this.#plot.view.end && n.end >= this.#plot.view.start,
    show: (m) => this.#shelf?.setMoment(m),
    reach: (of, around, again) => this.#reachAround(of, around, again),
    fail: (e) => this.#host.fail(e),
  });

  /** The card shows note `n` in the item's place, or none any more. */
  noteShown(n: NoteSpan | null): void {
    if (this.noted.of(n) && n === null) this.#reachItem();
  }

  /** Waits for the reader to rest no more. Whether it did. */
  #stopResting(): boolean {
    const resting = this.#resting !== null;
    if (this.#resting !== null) clearTimeout(this.#resting);
    [this.#resting, this.#rested] = [null, null];
    this.#stopWaiting();
    return resting;
  }

  /** Item `s` is selected: with `emit`, afresh, in place of a note shown. */
  #picked(s: Selected, info: AnalysisInfo, emit: boolean): void {
    const previous = this.#selectedFull;
    const learned = previous?.citation === s.citation && previous.end === null && s.end !== null;
    // The plot outlines the item by these alone: an answer that keeps them draws nothing new.
    const outlined = this.#plot.selectedItem;
    if (!outlined || outlined.analysis !== s.analysis || !sameKey(outlined.key, s.key) || outlined.start !== s.start) {
      this.#outlines({ analysis: s.analysis, key: s.key, start: s.start });
    }
    this.#selectedItem = { citation: s.citation, analysis: info.id, kind: s.kind, start: s.start, end: s.end, label: s.heading };
    if (this.#selectedFull?.citation !== s.citation) this.#seekedNone.clear();
    this.#selectedFull = s;
    const lane = previous?.citation === s.citation ? undefined : this.#laneOf(info.id, s.kind);
    const reach = () => lane !== undefined && this.#host.reach(info.id, lane);
    // The row is to stand over the shelf: once that has its room, or before anything is written
    // where it has it already, as the rows are measured for it.
    const stands = previous !== null && this.#under.shown;
    if (stands) reach();
    this.#under.setSelected(s, null, emit);
    if (!stands) reach();
    this.#reachItem();
    if (emit || learned) this.#host.emit("tickwave-item", this.#selectedItem);
  }

  /** The previous or next in the selected item's row, where the window's items hold none, as at a
   * narrow window. The view jumps, at its own width, to the nearest stretch past it where the
   * row's counts (the record's overview, or the pass's tally) say items start, and lists them,
   * halving the width where the track counts its items there rather than drawing them. Within a
   * stretch wider than the window, as counts a bucket coarser than the view give, and past where
   * the pass has come, which its tally can't say, each window is twice as wide as the last.
   * `SEEK_MOVES` moves at most. The one found is selected, at the view's width; where none turns
   * up, the view goes back and the plot says so. A window or an item the reader chooses meanwhile
   * ends the look where it is. The same step pressed again leaves it going, and the other one looks
   * from where it began. */
  async #seek(which: Which): Promise<boolean> {
    const sel = this.#selectedItem;
    const picked = this.#plot.selectedItem;
    const decode = this.#decode;
    const length = this.#host.loaded()?.info.length;
    if (!sel || !picked || !decode || length === undefined) return false;
    const k = picked.analysis;
    const { kinds = [], kindLanes = [] } = decode.analyses?.analyses[k] ?? {};
    const kind = kinds.indexOf(sel.kind);
    const hidden = [...kinds.keys()].filter((i) => kindLanes[i] !== kindLanes[kind]);
    const what = kinds.length - hidden.length > 1 ? "item" : sel.kind;
    const next = which === "next";
    const going = this.#look;
    if (going?.for === which && going.on()) return true;
    let shown = this.#plot.target;
    const from = going?.on() ? going.from : shown;
    const look: Look = {
      for: which,
      from,
      on: () => {
        const at = this.#plot.target;
        return this.#look === look && at.start === shown.start && at.end === shown.end && this.#selectedItem?.citation === sel.citation && this.#plot.selectedItem?.analysis === k;
      },
    };
    this.#look = look;
    const show = (to: { start: number; end: number }) => {
      this.#host.setWindow(to.start, to.end);
      shown = this.#plot.target;
    };
    const seek = new Seek(which, from, length, sel.start);
    let items: readonly ItemAt[] = [];
    // Each window it shows is settled without the card of an item it leaves.
    const resting = this.#stopResting();
    try {
      for (let step = seek.begin(); ; ) {
        if ("none" in step) {
          show(step);
          this.#host.say(`No ${which} ${what} found past this one`);
          return false;
        }
        if ("found" in step) {
          show(step);
          await this.select(items[step.found], true);
          return true;
        }
        if (step.ask === "stretch") {
          const counted = kind < 0 ? null : await decode.stretch(k, kind, step.at, next);
          if (!look.on()) return true;
          step = seek.stretched(counted);
        } else if (step.ask === "show") {
          show(step);
          await this.#host.settled();
          if (!look.on()) return true;
          step = seek.shown(!!this.#plot.decoded.answers[k]?.lane.density);
        } else {
          items = await decode.items(k, hidden);
          if (!look.on()) return true;
          step = seek.listed(items.map((i) => ({ start: i.start!, end: i.frameEnd! })));
        }
      }
    } finally {
      if (this.#look === look) this.#look = null;
      if (resting) this.#reachItem();
    }
  }

  /**
   * Selects item `at` and opens its details. With `move`, as a row of a list does, an item the window
   * doesn't show whole is brought into view, and shown again from the window it is then in, as is
   * one its track there only counts, zoomed in on; a click on a track doesn't move the plot.
   * `known` is the item in full where it is.
   */
  async select(at: ItemAt, move: boolean, known: Selected | null = null): Promise<void> {
    const seq = ++this.#selectSeq;
    const decode = this.#decode;
    // The analyses as they stand, not as bound: a recipe may have added one since.
    const info = decode?.analyses?.analyses[at.analysis];
    if (!decode || !info) {
      this.#none(null, false);
      return;
    }
    const start = at.start ?? known?.start ?? null;
    this.#outlines({ analysis: at.analysis, key: at.key, start: start ?? 0 });
    try {
      // An item the window doesn't hold, as a row of a span the list decoded for itself, is
      // brought into view first: the decode finds it in the window it then shows.
      if (move && !known && at.start !== null && at.frameEnd !== null) {
        if (this.#counts(at)) await this.#zoomIn(at.analysis, at.start, at.frameEnd);
        else if (this.bringIntoView(at.start, at.frameEnd)) await this.#plot.whenSettled();
        if (seq !== this.#selectSeq) return;
      }
      const s = known ?? (await decode.select(at.analysis, at.key));
      if (seq !== this.#selectSeq) return;
      if (!s) {
        this.#none("The item selected is not decoded here.", false);
        return;
      }
      this.#picked(s, info, true);
      if (!move || !this.bringIntoView(s.start, s.frameEnd)) return;
      await this.#plot.whenSettled();
      if (seq !== this.#selectSeq) return;
      const again = await decode.select(at.analysis, at.key);
      if (seq === this.#selectSeq && again) this.#picked(again, info, false);
    } catch (e) {
      if (seq !== this.#selectSeq) return;
      this.#none(null, false);
      if (!isAbort(e)) this.#host.fail(e);
    }
  }

  /** Shows the capture's first error as a citation of it does. */
  async toFirstError(): Promise<void> {
    try {
      const first = (await this.#decode?.found(true, { group: null }, [0, 1], null))?.rows[0];
      if (first && "citation" in first) await this.showCited(first.citation);
    } catch (e) {
      if (!isAbort(e)) this.#host.fail(e);
    }
  }

  /** Selects the item the citation set last names, once the decode has bound: from the window as
   * it is, else from the windows the decode answers for it at the view's width, shown and decoded
   * in turn (`ViewDecode.follow`). Missing only then. */
  async #applyCite(byPage = true): Promise<void> {
    const citation = this.#pendingCite;
    const decode = this.#decode;
    if (citation === null || !decode?.bound || !this.#host.current()) return;
    this.#pendingCite = null;
    if (byPage) this.#host.asked(citation.split("/")[0]);
    const seq = ++this.#selectSeq;
    try {
      const c = await decode.follow(
        citation,
        () => this.#shownForCite(),
        async (start, end) => {
          this.#plot.view = { start, end };
          this.#host.viewChanged();
          await this.#plot.whenSettled();
          return seq === this.#selectSeq;
        },
      );
      if (seq !== this.#selectSeq) return;
      if (!c || c.analysis === undefined || !c.selected) {
        this.#none(c?.why ?? null, true);
        return;
      }
      await this.select({ analysis: c.analysis, key: c.key, start: c.selected.start, end: c.selected.end, frameEnd: c.selected.frameEnd }, true, c.selected);
    } catch (e) {
      if (seq !== this.#selectSeq) return;
      this.#none(null, true);
      if (!isAbort(e)) this.#host.fail(e);
    }
  }

  /** The window the view is going to and the plot's width, as the decode asks for windows: what a
   * citation's window narrows from. None before the first layout. */
  #shownForCite(): Shown | undefined {
    const l = this.#plot.layout;
    const t = this.#plot.target;
    return l ? { start: t.start, end: t.end, width: l.plotRight - l.plotLeft } : undefined;
  }

  /** Whether item `at`'s track counts its items in the window drawn, rather than drawing it. */
  #counts(at: ItemAt): boolean {
    const lane = this.#plot.decoded.answers[at.analysis]?.lane;
    return !!lane?.density && !lane.items?.some((i) => sameKey(i.key, at.key));
  }

  /** Zooms to ticks [start, end] of track `k`, as `frame` does, and on in where that window still
   * counts the items there or they have no length. */
  async #zoomIn(k: number, start: number, end: number): Promise<void> {
    if (end > start) {
      this.frame(start, end);
      await this.#plot.whenSettled();
      if (!this.#plot.decoded.answers[k]?.lane.density) return;
    }
    if (this.bringIntoView(start, start)) await this.#plot.whenSettled();
    await this.zoomTo(k, { start, end: start });
  }

  /** The channels analysis `k` reads, itself or through the one it reads. */
  wiresOf(k: number): string[] {
    const all = this.#decode?.analyses?.analyses ?? [];
    const read = (all[k]?.inputs ?? []).flatMap(([, from]) => (typeof from === "string" ? [from] : this.wiresOf(all.findIndex((a) => a.id === from.analysis))));
    return [...new Set(read)];
  }

  /** Brings ticks [start, end] into view where the window doesn't show them whole: the window
   * keeps its span with them in its middle, or fits a span longer than it with a quarter of its
   * length either side. Whether the window moved. */
  bringIntoView(start: number, end: number): boolean {
    const v = this.#plot.target;
    if (start >= v.start && end <= v.end) return false;
    const span = v.end - v.start;
    const length = end - start;
    const mid = (start + end) / 2;
    this.#plot.view = length <= span ? { start: mid - span / 2, end: mid + span / 2 } : { start: start - length / 4, end: end + length / 4 };
    this.#host.viewChanged();
    return true;
  }

  /** Shows a decoded item a page cites directly: selected, as `selectedItem` selects it, and over
   * `span`, else about it as an annotation shows. One the citation names none of stays unselected,
   * with why in the shelf. */
  async showCited(citation: string, span?: { start: number; end: number } | null): Promise<void> {
    const over = async (window: { start: number; end: number }) => {
      this.#plot.view = { start: window.start, end: window.end };
      this.#host.viewChanged();
      await this.#plot.whenSettled();
    };
    await this.#decode?.ready;
    this.cite(citation);
    // An item is looked for past the window only where that hasn't decoded it.
    if (span) await over(span);
    this.#pendingCite = citation;
    await this.#applyCite();
    const s = this.#selectedFull;
    const loaded = this.#host.loaded();
    if (loaded && s?.citation === citation) await over(span ?? this.#host.around(s.start, s.frameEnd, loaded.info.length));
  }

  /** Whether `id` cites an item of a decoder that runs: the reader's and the page's own are in no sidecar. */
  async decodes(id: string): Promise<boolean> {
    if (!id.includes("/")) return false;
    await this.#decode?.ready;
    await this.changing();
    return citesItem(id, this.#decode?.analyses?.analyses ?? []);
  }

  /** Shows the rows of the item `citation` names, as `DecodingHost.cite` does. */
  cite(citation: string): void {
    const [id, kind] = citation.split("/");
    const lane = this.#laneOf(id, kind);
    if (lane !== undefined) this.#host.cite(id, lane);
  }

  /** The first lane of the row analysis `id` draws its items of `kind` in. */
  #laneOf(id: string, kind: string): number | undefined {
    const info = this.#decode?.analyses?.analyses.find((a) => a.id === id);
    return info?.kindLanes[info.kinds.indexOf(kind)];
  }

  /** The step on its way to a neighbour, and the one asked for meanwhile. */
  #step: { readonly seq: number; then: Which | null } | null = null;

  /** The previous or next in the selected item's row: among the window's items, else looked for
   * past the window (`#seek`). Where that finds none, the step is disabled for this item. */
  async stepItem(which: Which): Promise<void> {
    const s = this.#selectedFull;
    if (!s) return;
    const at = s.inRow[which];
    if (at) {
      // A held key asks faster than a slow machine shows: asked again, the step on its way would
      // begin anew. One more waits for it.
      if (this.#step !== null && this.#step.seq === this.#selectSeq) {
        this.#step.then = which;
        return;
      }
      const step: { seq: number; then: Which | null } = (this.#step = { seq: this.#selectSeq + 1, then: null });
      await this.select(at, true);
      if (this.#step === step) this.#step = null;
      if (step.then !== null && step.seq === this.#selectSeq) await this.stepItem(step.then);
      return;
    }
    if (!s.beyond[which] || this.#seekedNone.has(which)) return;
    const found = await this.#seek(which);
    if (found || this.#selectedFull?.citation !== s.citation) return;
    this.#seekedNone.add(which);
    this.#shelf?.stepsChanged();
  }

  /** Ends the look past the window under way, where it is. Whether there was one. */
  stopLook(): boolean {
    const looked = this.#look !== null;
    this.#look = null;
    return looked;
  }

  /** The item under the pointer, if any. */
  get hoverItem(): Picked | null {
    return this.#hoverItem;
  }

  /** The pointer is on `item`, or on none. */
  hover(item: Picked | null): void {
    this.#hoverItem = item;
    this.placeBoxWash();
  }

  /** The wash over the item under the pointer, where the plot drew its box last. */
  placeBoxWash(): void {
    const el = this.#boxWash;
    const item = this.#hoverItem;
    const b = item && this.#plot.boxOf(item);
    if (!b) {
      if (!el.hidden) el.hidden = true;
      return;
    }
    if (el.hidden) el.hidden = false;
    this.#host.head.hold(el, b.y0);
    const at = `${b.x0} ${b.y0} ${b.x1 - b.x0} ${b.y1 - b.y0}`;
    if (at === this.#boxWashAt) return;
    this.#boxWashAt = at;
    Object.assign(el.style, { transform: `translate(${b.x0}px, ${b.y0}px)`, width: `${b.x1 - b.x0}px`, height: `${b.y1 - b.y0}px` });
  }

  /** The wash over the host's `hoverColumn`, across its track, where the plot draws them now. */
  placeWash(): void {
    const c = this.#host.hoverColumn();
    const track = c && this.#plot.trackAt(c.analysis);
    if (track) this.#host.head.hold(this.#columnWash.el, track.top);
    this.#columnWash.place(track ? [c.start, c.end] : null, track?.top ?? 0, track?.height ?? 0);
  }

  /** A cell on the card is pointed at, which was read from `stretch`, or none is. */
  light(stretch: readonly [number, number] | null): void {
    this.#cellAt = stretch;
    this.placeSelected();
  }

  /** Lights where a figure is, a stretch or one tick, or nothing. */
  lightFigure(stretch: readonly [number, number] | null): void {
    this.#figureAt = stretch;
    this.placeSelected();
  }

  /** The washes over the item or the pair selected, the stretch of its cell and a figure's place,
   * where the plot draws them now. An item longer than the window has none: it would tell nothing
   * apart. */
  placeSelected(): void {
    const [s, p] = [this.#under.noted ? null : this.#selectedFull, this.#host.pair()];
    const on: readonly [number, number] | null = p ? [p.start, p.end] : s && [s.start, s.frameEnd];
    const { start, end } = this.#plot.view;
    const whole = on && on[0] <= start && on[1] >= end;
    this.#itemWash.place(whole ? null : on, p ? POINT_PX : 1);
    this.#cellWash.place(on ? this.#cellAt : null);
    this.#figureWash.place(this.#figureAt, POINT_PX);
    this.#placeOutline();
  }

  /** The outline of the item selected, over its box as the plot drew it last, or where its track
   * draws counts, a line where it starts. */
  #placeOutline(): void {
    const el = this.#outline;
    const item = this.#plot.selectedItem;
    const b = item && this.#plot.boxOf(item);
    const box = b?.outline ? { x: b.x0, y: b.y0, width: b.x1 - b.x0, height: b.y1 - b.y0, open: b.outline === "open" } : item && !b ? this.#plot.countedAt(item) : null;
    if (box) this.#host.head.hold(el, box.y);
    const at = box ? Object.values(box).join(" ") : "";
    if (at === this.#outlineAt) return;
    this.#outlineAt = at;
    el.hidden = box === null;
    if (!box) return;
    const solid = box.width < 4;
    el.classList.toggle("solid", solid);
    el.classList.toggle("open", box.open && !solid);
    Object.assign(el.style, { transform: `translate(${box.x}px, ${box.y}px)`, width: `${box.width}px`, height: `${box.height}px` });
  }

  /**
   * Enter on the plot: with a decode, selects the decoded item under cursor A, highest first,
   * placing A at the view's middle where none is, and opens its details, whose previous and next go
   * on from it; where a track counts its items there, zooms in on them first (`zoomTo`). Without
   * one, places cursor A, then B, at the view's middle.
   */
  async enter(): Promise<void> {
    const middle = Math.round((this.#plot.view.start + this.#plot.view.end) / 2);
    const tracks = this.#plot.layout?.decoded ?? [];
    if (tracks.length === 0) {
      this.#host.placeCursorAt(middle);
      return;
    }
    if (this.#plot.cursors.a === null) this.#host.placeCursorAt(middle);
    const a = this.#plot.cursors.a!;
    let box = this.#plot.boxOver(a);
    if (!box) {
      const x = this.#plot.xAt(a);
      const counted = tracks.map((t) => ({ k: t.analysis, column: this.countedAt(t.analysis, x) })).find((t) => t.column);
      if (counted?.column) {
        await this.zoomTo(counted.k, counted.column);
        box = this.#plot.boxOver(a);
      }
    }
    if (box) this.selectItem(box);
    else this.#host.say("No decoded item at cursor A");
  }

  /** The column track `k` counts items in at `x`, in the plot, as a crowded track draws them. */
  countedAt(k: number, x: number): { start: number; end: number } | null {
    const l = this.#plot.layout;
    if (!l || x < l.plotLeft || x > l.plotRight) return null;
    return countedAt(this.#plot.decoded.answers[k] ?? null, x, (t) => this.#plot.xAt(t));
  }

  /** What a tip at `x`, in the plot, says of where track `k`'s decoder stopped, past there. */
  stoppedAt(k: number, x: number): string | null {
    const l = this.#plot.layout;
    if (!l || x < l.plotLeft || x > l.plotRight) return null;
    return stoppedAt(this.#plot.decoded.answers[k] ?? null, x, (t) => this.#plot.xAt(t));
  }

  /**
   * Zooms in on the items track `k` counts in `column`: to the window in which the decode draws
   * them apart, as boxes, and again where its answer there still counts them, `CITE_ROUNDS` at
   * most. A move of the reader's in the meantime ends it.
   */
  async zoomTo(k: number, column: { start: number; end: number }): Promise<void> {
    const decode = this.#decode;
    const at = (column.start + column.end) / 2;
    for (let round = 0; round < CITE_ROUNDS; round++) {
      const shown = this.#shownForCite();
      if (!decode || !shown) return;
      const to = await decode.apart(k, at, shown);
      const now = this.#plot.target;
      if (!to || this.#decode !== decode || now.start !== shown.start || now.end !== shown.end) return;
      const eased = this.#host.clamped({ start: to[0], end: to[1] });
      if (eased.start === now.start && eased.end === now.end) return;
      if (reducedMotion()) this.#plot.view = eased;
      else this.#plot.easeTo(eased, EASE_MS);
      this.#host.viewChanged();
      const went = { ...this.#plot.target };
      await this.#plot.whenSettled();
      const after = this.#plot.target;
      if (after.start !== went.start || after.end !== went.end) return;
      if (!this.countedAt(k, this.#plot.xAt(at))) return;
    }
  }

  /** Zooms to the selected item, eased there as a zoom step is: its span with a quarter of its
   * length either side, so its label has most of the plot's width. An item with no length keeps
   * the window's span, about its start. */
  frameSelected(): void {
    const s = this.#selectedFull;
    if (s) this.frame(s.start, s.frameEnd);
  }

  /** Zooms to ticks [start, end], eased there as a zoom step is, as `frameSelected` does an
   * item's: a double click on an item's box. */
  frame(start: number, end: number): void {
    const now = this.#plot.target;
    const length = end - start;
    const span = length > 0 ? Math.max(this.#plot.minSpan, length * 1.5) : now.end - now.start;
    const mid = (start + end) / 2;
    const to = this.#host.clamped({ start: mid - span / 2, end: mid + span / 2 });
    if (reducedMotion()) this.#plot.view = to;
    else this.#plot.easeTo(to, EASE_MS);
    this.#host.viewChanged();
  }
}
