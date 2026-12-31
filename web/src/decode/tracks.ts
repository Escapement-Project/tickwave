// A view's decode, on the page's side: the recording's analyses bound in the decode worker, the
// tracks they lay out, and the window answers the tracks draw. A window asked while another is out
// goes at once, and the worker drops the one it supersedes, so a pan that outruns the worker keeps
// drawing what came last, shifted, until the worker catches up.

import type { Analysis, Waiting } from "../annotations.ts";
import { isAbort, named } from "../source.ts";
import type { Answered, DecodedPaint, KeptAnswers, TrackAnswer, TrackSpec } from "../render/decoded.ts";
import { sourceFor } from "../registry.ts";
import { isRegistered, registeredFile, WasmSource, type FileTail } from "../wasm/client.ts";
import { Decoding, type BindOptions, loadedModules, takeModules } from "./client.ts";
import {
  withChanged,
  type Aliases,
  type AliasState,
  type Analyses,
  type AnalysisInfo,
  type Bound,
  type Change,
  type Cited,
  type Columns,
  type DecodePush,
  type Errors,
  type Expected,
  type Finding,
  type FootEntry,
  type FoundPage,
  type GroupKey,
  type ItemAt,
  type ItemKey,
  type Keeps,
  type LaneAnswer,
  type ListAsk,
  type ListPage,
  type Listed,
  type MomentAnswer,
  type Narrowed,
  type PlacedKey,
  type RowsOf,
  type RowsRead,
  type Shape,
  type Progress,
  type RecordLine,
  type Selected,
  type Stretch,
  type TextPage,
  type Values,
} from "./protocol.ts";

/** The most windows a citation's item is looked for in, each the decode's answer to the last. */
export const CITE_ROUNDS = 3;

/** The most answers kept under the last through an ease. */
export const KEPT_AT_MOST = 4;

/** A window an element shows, in ticks, over a plot `width` points wide. */
export interface Shown {
  readonly start: number;
  readonly end: number;
  readonly width: number;
}

interface Asked {
  readonly window: { readonly start: number; readonly end: number };
  readonly width: number;
  readonly columns: Columns;
  readonly bit: number;
  /** Whether the element draws the answer (`DecodeWindow.drawn`). */
  readonly drawn: boolean;
  readonly around: Range | null;
}

type Range = readonly [number, number];

/** Whether `window` shows some of `span`. */
const shows = (window: Asked["window"], span: Range): boolean => span[0] < window.end && window.start < span[1];

/** Who waits for a window whose answer is as `at` says. */
interface Waiter {
  readonly at: (asked: Asked, lanes: readonly LaneAnswer[]) => boolean;
  readonly resolve: () => void;
}

/** Whether `a` asks for `window`, whose ends can lie between ticks. */
const asksFor = (a: Asked, window: { start: number; end: number }): boolean =>
  Math.floor(window.start) === Math.floor(a.window.start) && Math.ceil(window.end) === Math.ceil(a.window.end);

/** The recording a view reads, as the decode worker takes it: a local file, or a URL, with the
 * viewer's copy of its end where the page has one. */
export type DecodeTarget = { readonly url: string; readonly tail?: FileTail } | { readonly file: File };

export interface DecodeHooks {
  /** What the tracks draw changed. */
  changed(): void;
  /** The recipe or the shape changed (`changed`), or every pass is over. */
  decoders?(changed: boolean): void;
  /** The passes' progress, or the line on the decode record, changed. */
  progressed?(): void;
  /** An alias's state changed. */
  aliased?(): void;
  /** A problem to show: the decode goes on with what it has, and with `again` reads again what
   * failed until it lands. */
  failed(e: Error, again: boolean): void;
  /** A problem `failed` told of with `again` is over. */
  recovered(message: string): void;
  /** What the worker sent unasked, for those listening. */
  pushed?(p: DecodePush): void;
}

export class ViewDecode {
  readonly #hooks: DecodeHooks;
  #decoding: Decoding | null = null;
  /** Until the decode worker has bound the analyses, or refused to. */
  #binding = true;
  #closed = false;
  #bound: Bound | null = null;
  #analyses: Analyses | null = null;
  #aliases: Aliases | null = null;
  #progress: readonly Progress[] = [];
  #line: RecordLine | null = null;
  #listing: Listed | null = null;
  #finding: Finding | null = null;
  #errors: Errors | null = null;
  #foot: readonly FootEntry[] | null = null;
  /** The change count the foot was told at. */
  #footEpoch = 0;
  #answers: (TrackAnswer | null)[] = [];
  /** The answers drawn before the last window answered, newest first, while the view may still
   * show what they drew outside it; none once the analyses change. */
  #kept: { readonly window: Answered; readonly answers: readonly (TrackAnswer | null)[] }[] = [];
  /** Each change of the analyses, their bindings or their settings counts one: answers asked for
   * before the last change, and those the decode held then, stand for a decode that is gone. */
  #epoch = 0;
  #changes = 0;
  #awaitingRedraw = false;
  /** The count `#answers` were asked at. */
  #answersEpoch = 0;
  /** The window last answered, and the one asked for and not yet answered. */
  #answered: Asked | null = null;
  #asking: Asked | null = null;
  /** The change count and the window count the window out was asked for at. */
  #askingEpoch = 0;
  #askingSent = 0;
  /** Each window sent counts one; the count of the one answered last. An answer older than it,
   * which the worker would have refused as superseded, is not taken. */
  #sent = 0;
  #answeredAt = 0;
  /** Pushed before the bind's answer came, as the worker's first steps push: taken in once it
   * has, as they are newer than it. */
  #early: DecodePush[] = [];
  /** What the reads that failed and wait to be made again said (`DecodePush`'s `failed`). */
  readonly #failing = new Set<string>();
  /** Lets the bind go, where the view closes first. */
  readonly #stop = new AbortController();
  /** No longer takes the decoders of the modules the page loads. */
  #leaveModules = (): void => {};
  /** Who waits for a window answered as `decodedAt` or `reach` says. */
  readonly #decoded = new Set<Waiter>();
  /** What `reach` decodes with each window, and who waits for it. */
  #around: Range | null = null;
  #reached: Waiter | null = null;
  readonly ready: Promise<Bound | null>;
  /** The ids of the recording's tables, as it was bound: a page writes a reader's decoders into the
   * sidecar's text as they're added. */
  readonly tabled: ReadonlySet<string>;

  constructor(target: DecodeTarget, tables: readonly Analysis[], aliases: readonly Waiting[], hooks: DecodeHooks, options: BindOptions = {}) {
    this.#hooks = hooks;
    this.tabled = new Set(tables.map((t) => t.id));
    const modules = loadedModules();
    this.ready = withTail(target).then((t) => Decoding.bind(t, tables, aliases, (p) => this.#push(p), { ...options, signal: this.#stop.signal })).then(
      (d) => {
        this.#binding = false;
        if (this.#closed) {
          void d.close();
          return null;
        }
        this.#decoding = d;
        this.#bound = d.bound;
        this.#analyses = d.bound.analyses;
        this.#aliases = d.bound.aliases;
        this.#progress = d.bound.progress;
        this.#line = d.bound.line;
        this.#answers = d.bound.analyses.analyses.map(() => null);
        for (const p of this.#early.splice(0)) this.#push(p);
        this.#leaveModules = takeModules(modules, () => this.#changed(d.takeDecoders()));
        return d.bound;
      },
      (e) => {
        this.#binding = false;
        if (!this.#closed) hooks.failed(e, false);
        return null;
      },
    );
  }

  /** The recording's analyses in the decode worker, once bound: what a persistence view's fold is
   * fed from. */
  get decoding(): Decoding | null {
    return this.#decoding;
  }

  /** The analyses as bound; null before the bind, and once closed. */
  get bound(): Bound | null {
    return this.#closed ? null : this.#bound;
  }

  /** Whether the worker has neither bound the analyses nor refused to. */
  get binding(): boolean {
    return this.#binding;
  }

  /** Whether `close` let it go: it says what it last held, and asks for nothing more. */
  get closed(): boolean {
    return this.#closed;
  }

  /** The analyses as last told: as bound, then as the record's use of them changes. */
  get analyses(): Analyses | null {
    return this.#analyses;
  }

  /** The sidecar's aliases of decoded items as last told: as bound, then as each resolves. */
  get aliases(): Aliases | null {
    return this.#aliases;
  }

  /** The view's line on the decode record, with the passes' progress; null where the record gives
   * every analysis whole. */
  get line(): RecordLine | null {
    return this.#line;
  }

  /** How far each analysis's pass has gone, and its items, as last told. */
  get progress(): readonly Progress[] {
    return this.#progress;
  }

  /** Where the list stands, as last told; null where there is none. */
  get listing(): Listed | null {
    return this.#listing;
  }

  /** Where the List's find stands, as last told; null where it looks for nothing. */
  get finding(): Finding | null {
    return this.#finding;
  }

  /** Where the search for the capture's errors stands, as last told; null where none runs. */
  get errors(): Errors | null {
    return this.#errors;
  }

  /** Whether every analysis's pass is over, or the record gives it whole. */
  get over(): boolean {
    return this.#progress.length > 0 && this.#progress.every((p) => p.over);
  }

  /** Each analysis's track as it lays out, by the analysis's place. */
  get specs(): TrackSpec[] {
    return (this.#analyses?.analyses ?? []).map(specOf);
  }

  /** The analyses' places in the order their tracks show: each under the one it reads. */
  get order(): readonly number[] {
    return this.#analyses?.order ?? [];
  }

  get answers(): readonly (TrackAnswer | null)[] {
    return this.#answers;
  }

  /** The answers drawn before the last, newest first, to draw under it outside the windows of
   * those newer than each, until the window drawn lies inside a newer one's (`prune`). */
  get kept(): KeptAnswers | null {
    const a = this.#answered;
    return this.#kept.length > 0 && a ? { layers: this.#kept, under: a.window } : null;
  }

  /** Lets go of each answer kept whose window a newer answer's holds `drawn`, the window the view
   * draws: it shows nothing of it. Whether any went. */
  prune(drawn: { start: number; end: number }): boolean {
    const a = this.#answered;
    if (!a || this.#kept.length === 0) return false;
    const inside = (w: Answered) => drawn.start >= w.start && drawn.end <= w.end;
    const newer: Answered[] = [a.window];
    const kept = this.#kept.filter((layer) => {
      const shows = !newer.some(inside);
      newer.push(layer.window);
      return shows;
    });
    if (kept.length === this.#kept.length) return false;
    this.#kept = kept;
    return true;
  }

  /** Asks for what the tracks draw over `window`, `width` CSS pixels counted in `columns`, a
   * sequence's values where every cell is `bit` pixels wide. Asked while another window is out, it
   * goes at once: the worker drops the one it supersedes, so a run of pans decodes where the view
   * went, not each window it passed. Not `drawn` where it is asked only to find an item: its answer
   * then neither keeps the lanes the last drawn one took nor changes them. */
  ask(window: { start: number; end: number }, width: number, columns: Columns, bit: number, drawn = true): void {
    const near = this.#around;
    const around = near && shows(window, near) ? near : null;
    const asked: Asked = { window: { start: window.start, end: window.end }, width, columns, bit, drawn, around };
    const same = (a: Asked | null) =>
      a !== null &&
      a.window.start === asked.window.start &&
      a.window.end === asked.window.end &&
      a.width === asked.width &&
      a.bit === asked.bit &&
      a.drawn === asked.drawn &&
      // One that has more around it does as well.
      (around === null || a.around === around);
    if (same(this.#asking) || (this.#asking === null && same(this.#answered))) return;
    this.#send(asked);
  }

  #send(asked: Asked): void {
    const d = this.#decoding;
    if (!d || this.#closed) return;
    this.#asking = asked;
    const [epoch, sent] = [this.#epoch, ++this.#sent];
    [this.#askingEpoch, this.#askingSent] = [epoch, sent];
    d.window({ start: Math.floor(asked.window.start), end: Math.ceil(asked.window.end), width: asked.width, columns: asked.columns, bit: asked.bit, drawn: asked.drawn, around: asked.around }).then(
      (lanes) => this.#answer(asked, lanes, epoch, sent),
      (e) => {
        if (this.#asking === asked) this.#asking = null;
        if (isAbort(e) || this.#closed) return;
        if (asked.around) this.#reached?.resolve();
        this.#hooks.failed(e, false);
      },
    );
  }

  /** Takes in `lanes`, the answer for `asked`, asked for at change count `epoch` as window `sent`;
   * `partial` while some lanes still derive it, holding only those that have taken it, which leaves
   * it asked for. One that comes while a newer window is out is drawn until that one's answer
   * comes. */
  #answer(asked: Asked, lanes: readonly LaneAnswer[], epoch: number, sent = this.#answeredAt, partial = false): void {
    if (this.#closed || sent < this.#answeredAt) return;
    this.#answeredAt = sent;
    if (this.#asking === asked && !partial) this.#asking = null;
    const was = this.#answered?.window;
    // What was drawn for another window is kept under this one, unless the analyses changed since
    // it was asked for.
    if (was && (was.start !== asked.window.start || was.end !== asked.window.end) && this.#answersEpoch === this.#epoch && this.#answers.some((a) => a !== null)) {
      this.#kept = [{ window: was, answers: this.#answers }, ...this.#kept];
      if (this.#kept.length > KEPT_AT_MOST) {
        // During successive zooms only the widest answer may still cover the edges: the oldest that
        // another covers goes, else the oldest.
        const covered = this.#kept.findLastIndex(({ window: w }, i) =>
          this.#kept.some(({ window: other }, j) => i !== j && other.start <= w.start && other.end >= w.end),
        );
        this.#kept.splice(covered < 0 ? this.#kept.length - 1 : covered, 1);
      }
    }
    this.#answersEpoch = epoch;
    this.#answered = asked;
    // A partial answer holds the lanes that have taken the window: the others keep what they drew.
    const before = this.#answers;
    this.#answers = (this.#analyses?.analyses ?? []).map((_, k) => {
      const lane = lanes.find((l) => l.analysis === k);
      return lane ? { lane, columns: asked.columns } : partial ? (before[k] ?? null) : null;
    });
    if (partial) {
      this.#hooks.changed();
      return;
    }
    this.#awaitingRedraw = false;
    for (const w of [...this.#decoded]) {
      if (!w.at(asked, lanes)) continue;
      this.#decoded.delete(w);
      w.resolve();
    }
    // A pass can have come far enough while the window was out.
    this.#askAgain();
    this.#hooks.changed();
  }

  /** Resolves at the next window answered over tick `at` with no chain still deriving it and
   * analysis `analysis`'s items derived there, not counted and not ahead of the pass, and settled
   * past `at`, or as far as its decoder came: where the decode holds its item at `at` as it now is,
   * or holds none. A window decoded ahead of the pass starts without what came before it, so its
   * items can start elsewhere than the pass's do and be keyed otherwise; it is decoded again once
   * the pass is past it. An analysis of summaries alone derives no window: its pass hands each item
   * over as it closes. */
  decodedAt(analysis: number, at: number): Promise<void> {
    return new Promise((resolve) =>
      this.#decoded.add({
        at: (asked, lanes) => {
          const lane = lanes.find((l) => l.analysis === analysis);
          return asked.window.start <= at && at < asked.window.end && !!lane && !lane.skipped && !lane.provisional && (lane.settled === null || lane.settled > at || lane.stopped !== null) && lanes.every((l) => !l.deriving);
        },
        resolve,
      }),
    );
  }

  /** Has the decode hold what lies `around` an item too, with the window shown and each that shows
   * some of it, until told otherwise: resolves once one is answered with it, or shows none of it.
   * Null has none held. */
  reach(around: Range | null): Promise<void> {
    if (this.#reached) this.#decoded.delete(this.#reached);
    [this.#around, this.#reached] = [around, null];
    const last = this.#asking ?? this.#answered;
    if (!around || !last || !shows(last.window, around)) return Promise.resolve();
    return new Promise((resolve) => {
      this.#reached = { at: (asked) => asked.around === around || !shows(asked.window, around), resolve };
      this.#decoded.add(this.#reached);
      this.ask(last.window, last.width, last.columns, last.bit, last.drawn);
    });
  }

  /** Asks again for the window answered where the decode skipped it ahead of a pass that has since
   * gone as far as it waits for: its answer then waits for that pass no more. egui's view asks for
   * its window every frame. */
  #askAgain(): void {
    if (!this.#answered || this.#asking || this.#answersEpoch !== this.#epoch) return;
    const reached = this.#answers.some((x, k) => {
      const [waits, p] = [x?.lane.waits ?? null, this.#progress[k]];
      return waits !== null && p !== undefined && (p.over || p.settled === null || p.settled >= waits);
    });
    if (reached) this.#send(this.#answered);
  }

  #push(p: DecodePush): void {
    if (this.#closed) return;
    if (!this.#decoding && p.push !== "failed" && p.push !== "recovered") {
      this.#early.push(p);
      return;
    }
    // Pushed while the window asked for derives, a lane at a time: drawn so far, still asked for.
    if (p.push === "window" && this.#asking) this.#answer(this.#asking, p.lanes, this.#askingEpoch, this.#askingSent, true);
    // Pushed after the answer to any change it follows: decoded as the analyses now are.
    else if (p.push === "window" && this.#answered) this.#answer(this.#answered, p.lanes, this.#epoch);
    else if (p.push === "failed") {
      if (p.again) this.#failing.add(p.message);
      this.#hooks.failed(named(p.name, p.message), p.again);
    } else if (p.push === "recovered") {
      this.#recovered();
      this.#hooks.changed();
    }
    else if (p.push === "progress") {
      const was = this.over;
      this.#progress = p.progress;
      this.#line = p.line;
      this.#listing = p.listing;
      this.#finding = p.finding;
      this.#errors = p.errors;
      // Pushed while a change is under way, its places may be those of the analyses still to come.
      if (p.foot) [this.#foot, this.#footEpoch] = [p.foot, this.#changes > 0 ? -1 : this.#epoch];
      this.#hooks.progressed?.();
      if (!was && this.over) this.#hooks.decoders?.(false);
      this.#askAgain();
    } else if (p.push === "decoders") {
      this.#setAnalyses(p.analyses);
      this.#hooks.decoders?.(true);
    } else if (p.push === "aliases") {
      if (this.#aliases) this.#aliases = withChanged(this.#aliases, p.changed);
      this.#hooks.aliased?.();
    }
    this.#hooks.pushed?.(p);
  }

  #recovered(): void {
    for (const m of this.#failing) this.#hooks.recovered(m);
    this.#failing.clear();
  }

  /** Whether the tracks hold their answer for `window`: none is out, none is still deriving, and
   * no read that failed waits to be made again. Without a decode, as where the bind was refused,
   * there is none to wait for. */
  settled(window: { start: number; end: number }): boolean {
    if (this.#failing.size > 0) return false;
    if (!this.#decoding) return !this.#binding;
    const a = this.#answered;
    if (this.#changes) return false;
    if (!this.#analyses?.analyses.length) return true;
    if (this.#awaitingRedraw || this.#asking || !a || !asksFor(a, window)) return false;
    return this.#answers.every((x) => x === null || !x.lane.deriving);
  }

  /** Whether analysis `k`'s track holds its answer for `window`, whatever the others wait for. */
  holds(k: number, window: { start: number; end: number }): boolean {
    const [a, own] = [this.#answered, this.#answers[k]];
    // One that hasn't taken the window yet still has the columns of the window it draws.
    return !this.#changes && !!a && !!own && asksFor(a, window) && own.columns === a.columns && !own.lane.deriving;
  }

  /** The paint over the window last answered of each channel the decode paints, by channel: each
   * analysis's that paints it, in the decode's order, from its answer, with its roles, provisional
   * where its window is. An analysis that answered no items there, as in a crowded window, gives
   * none. */
  get paint(): ReadonlyMap<string, readonly DecodedPaint[]> {
    const paint = new Map<string, DecodedPaint[]>();
    const analyses = this.#analyses;
    const under = this.#answered?.window;
    for (const [channel, k] of analyses?.painted ?? []) {
      const lane = this.#answers[k]?.lane;
      const info = analyses?.analyses[k];
      if (!info) continue;
      // What each answer kept painted outside the windows of those newer than it, oldest first,
      // so a newer one's paint is drawn over an older one's where they meet.
      const kept: ArrayLike<number>[] = [];
      const newer: Answered[] = under ? [under] : [];
      for (const layer of this.#kept) {
        const spans = layer.answers[k]?.lane.paint;
        if (spans) kept.push(outside(spans, newer));
        newer.push(layer.window);
      }
      const spans = [...kept.reverse(), lane?.paint ?? []].filter((s) => s.length > 0);
      if (spans.length > 0) paint.set(channel, [...(paint.get(channel) ?? []), { roles: info.roles, spans, provisional: lane?.provisional ?? false }]);
    }
    return paint;
  }

  /** The painted channels whose analysis only counts its items in the window last answered, where
   * nothing says who drives them. */
  get counted(): ReadonlySet<string> {
    return new Set((this.#analyses?.painted ?? []).flatMap(([channel, k]) => (this.#answers[k]?.lane.density ? [channel] : [])));
  }

  select(analysis: number, key: ItemKey): Promise<Selected | null> {
    return this.#decoding ? this.#decoding.select(analysis, key) : Promise.resolve(null);
  }

  noteMoment(start: number, end: number, channels: readonly string[]): Promise<MomentAnswer | null> {
    return this.#decoding ? this.#decoding.noteMoment(start, end, channels) : Promise.resolve(null);
  }

  aliasState(alias: string): Promise<AliasState | null> {
    return this.#decoding ? this.#decoding.aliasState(alias) : Promise.resolve(null);
  }

  /** Resolves the item `citation` names as an alias, drawn nowhere, for a page that cites it
   * directly: `aliasState` and `useRecording` then take the citation. */
  async watch(citation: string): Promise<void> {
    await this.#decoding?.watch(citation);
  }

  /** Takes what `text`'s tables give: settings, analyses added, and analyses left out or bound
   * otherwise; rejects with why not, the decode as it was. */
  async setRecipe(text: string): Promise<void> {
    if (!this.#decoding) return;
    await this.#changed(this.#decoding.setRecipe(text));
  }

  /** Alias `alias`'s chain on the recording's settings, or back on the reader's. */
  async useRecording(alias: string, on: boolean): Promise<void> {
    if (!this.#decoding) return;
    await this.#changed(this.#decoding.useRecording(alias, on));
  }

  /** Every analysis on the recording's settings, as the tables bound it, or back on the
   * reader's. */
  async useRecordingAll(on: boolean): Promise<boolean> {
    return !!this.#decoding && this.#changed(this.#decoding.useRecordingAll(on));
  }

  /** A reader's change: made, or refused with why in the analyses' `refused`. False, and nothing
   * changed, where the decode no longer holds the analysis it is of. */
  async change(change: Change): Promise<boolean> {
    return !!this.#decoding && this.#changed(this.#decoding.change(change));
  }

  /** The recording read with `shape`'s channels moved and trimmed, in place of the shape it had, the
   * analyses bound afresh over it as the reader has them; rejects with why not, the decode as it
   * was. */
  async setShape(shape: Shape): Promise<void> {
    if (!this.#decoding) return;
    await this.#changed(this.#decoding.setShape(shape));
  }

  /** The names the view shows its channels under: what the decoder dialog can add starts its ports
   * by them. Nothing drawn changes. */
  async setNames(names: ReadonlyMap<string, string>): Promise<void> {
    if (!this.#decoding) return;
    const [epoch, analyses] = [this.#epoch, await this.#decoding.setNames(Object.fromEntries(names))];
    if (epoch === this.#epoch) this.#analyses = analyses;
  }

  async #changed(reply: Promise<Analyses | null>): Promise<boolean> {
    this.#changes++;
    try {
      const analyses = await reply;
      if (!analyses) return false;
      this.#setAnalyses(analyses);
      // The settings arrive before the worker pushes the window it decoded with them.
      this.#awaitingRedraw = true;
      this.#hooks.decoders?.(true);
      return true;
    } finally {
      this.#changes--;
      this.#hooks.changed();
    }
  }

  /** The analyses as now bound: where they are others than before, added, left out or bound
   * afresh, no answer drawn stands for them until the window is answered for them. */
  #setAnalyses(a: Analyses): void {
    const ids = (x: Analyses | null) => x?.analyses.map((y) => `${y.id}\n${y.decoder}`).join("\n");
    if (ids(a) !== ids(this.#analyses)) this.#answers = a.analyses.map(() => null);
    // A change of the analyses, their bindings or their settings: what was drawn before it stands
    // for a decode that is gone.
    this.#epoch++;
    this.#kept = [];
    this.#analyses = a;
  }

  /** The item `citation` names (`Decoding.cite`), its window narrowed from `shown`, the window
   * and width the element shows, where given. */
  cite(citation: string, shown?: Shown): Promise<Cited | null> {
    if (!this.#decoding) return Promise.resolve(null);
    return this.#decoding.cite(citation, shown && { start: Math.floor(shown.start), end: Math.ceil(shown.end), width: shown.width });
  }

  /** The item `citation` names, looked for as an element finds it: asked with the window and width
   * `shown` gives, and where the decode holds no such item there, in the window it answers for
   * it, which `show` shows and has decoded, then asked again; so on while it answers another
   * window, `CITE_ROUNDS` at most. The last answer, or null where `show` says the element has
   * moved on. */
  async follow(citation: string, shown: () => Shown | undefined, show: (start: number, end: number) => Promise<boolean>): Promise<Cited | null> {
    let c = await this.cite(citation, shown());
    let last: readonly [number, number] | null = null;
    for (let round = 0; round < CITE_ROUNDS && c?.analysis !== undefined && !c.selected && c.window; round++) {
      const [start, end] = c.window;
      if (last && last[0] === start && last[1] === end) break;
      last = c.window;
      if (!(await show(start, end))) return null;
      c = await this.cite(citation, shown());
    }
    return c;
  }

  /** The window in which analysis `analysis` draws its items about tick `at` apart, as boxes,
   * narrowed from `shown`, the window and width the element shows; null before the bind. */
  apart(analysis: number, at: number, shown: Shown): Promise<readonly [number, number] | null> {
    if (!this.#decoding) return Promise.resolve(null);
    return this.#decoding.apart(analysis, Math.round(at), { start: Math.floor(shown.start), end: Math.ceil(shown.end), width: shown.width });
  }

  /** The nearest stretch past `at`, or before it where not `next`, where analysis `analysis`'s
   * row of kind `kind` counts items; null before the bind. */
  stretch(analysis: number, kind: number, at: number, next: boolean): Promise<Stretch | null> {
    return this.#decoding ? this.#decoding.stretch(analysis, kind, Math.round(at), next) : Promise.resolve(null);
  }

  /** The items of analysis `analysis` that meet the window, its kinds `hidden` left out. */
  items(analysis: number, hidden: readonly number[]): Promise<ItemAt[]> {
    return this.#decoding ? this.#decoding.items(analysis, hidden) : Promise.resolve([]);
  }

  /** Has a list as `ask` says, or with null none: where it stands once its rows are there; null where
   * another was asked for since, and before the bind. */
  async listOn(ask: ListAsk | null): Promise<Listed | null> {
    if (!this.#decoding) return null;
    const of = ask && ([Math.floor(ask.of[0]), Math.ceil(ask.of[1])] as const);
    const got = await this.#decoding.listOn(ask && { ...ask, of: of!, seen: Math.ceil(ask.seen) });
    if (got || !ask) this.#listing = got;
    return got;
  }

  /** Rows of part `n` of the list, and the row of `item`; null where it has no such part. */
  list(n: number, rows: readonly [number, number], item: ItemKey | null): Promise<ListPage | null> {
    return this.#decoding ? this.#decoding.list(n, rows, item) : Promise.resolve(null);
  }

  /** By the counts, how many of the list's rows come before each edge of `columns` equal spans of the
   * recording. */
  listCounts(columns: number): Promise<Float64Array> {
    return this.#decoding ? this.#decoding.listCounts(columns) : Promise.resolve(new Float64Array());
  }

  /** The next of all the list's rows for a file, from its first with "begin". */
  listAll(go: "begin" | "on" | "stop"): Promise<RowsRead | null> {
    return this.#decoding ? this.#decoding.listAll(go) : Promise.resolve(null);
  }

  /** Finds what `typed` spells among every analysis's items, in place of the last find, its rows
   * holding `notes`, by where each starts and ends: whether it looks for anything; false before the
   * bind. */
  find(typed: string, notes: readonly number[]): Promise<boolean> {
    return this.#decoding ? this.#decoding.find(typed, notes.map(Math.floor)) : Promise.resolve(false);
  }

  /** Rows of the errors, or of what the find has found so far. */
  found(errors: boolean, narrowed: Narrowed, rows: readonly [number, number], item: PlacedKey | null): Promise<FoundPage | null> {
    return this.#decoding ? this.#decoding.found(errors, narrowed, rows, item) : Promise.resolve(null);
  }

  /** A reader `expects` the errors of group `of`, or does no longer: all they expect now, for the
   * next bind; null before the bind. */
  expect(of: GroupKey, expects: boolean): Promise<Expected | null> {
    return this.#decoding ? this.#decoding.expect(of, expects) : Promise.resolve(null);
  }

  /** A reader expects the errors `all` and no others, once it is bound; null where it never is. */
  async expectOnly(all: Expected): Promise<Expected | null> {
    await this.ready;
    return this.#decoding ? this.#decoding.expectOnly(all) : null;
  }

  /** Values are written otherwise: every answer from here on is in those words, the window's first. */
  async setValues(values: Values): Promise<void> {
    if (!this.#decoding) return;
    this.#changes++;
    try {
      await this.#decoding.setValues(values);
    } finally {
      this.#changes--;
      this.#hooks.changed();
    }
  }

  async setListAtMost(items: number): Promise<void> {
    await this.#decoding?.setListAtMost(items);
  }

  /** What stays decoded of the list of `analysis`, or of the longest, while `window` is in sight; null
   * before the bind, and with nothing decoded. */
  keeps(analysis: string | null, window: readonly [number, number], columns: number): Promise<Keeps | null> {
    return this.#decoding ? this.#decoding.keeps(analysis, window, columns) : Promise.resolve(null);
  }

  /** Where each row of the list `of` starts, in their order, and then where each ends. */
  spans(of: RowsOf): Promise<Float64Array> {
    return this.#decoding ? this.#decoding.spans(of) : Promise.resolve(new Float64Array());
  }

  /** What stands at the view's foot, as last told; null before the bind. */
  get foot(): readonly FootEntry[] | null {
    return this.#foot;
  }

  /** Whether the foot was told since the analyses last changed: its places are theirs only then. */
  get footStands(): boolean {
    return this.#footEpoch === this.#epoch;
  }

  /** Has the foot count `notes` notes, which a reader may add to where they `mayWrite`. */
  async askFoot(notes: number, mayWrite: boolean): Promise<void> {
    const epoch = this.#epoch;
    const foot = await this.#decoding?.foot(notes, mayWrite);
    if (foot && !this.#closed && epoch === this.#epoch) [this.#foot, this.#footEpoch] = [foot, epoch];
  }

  /** Rows of the text of part `n` of the list, `columns` characters at most to each; null where it has
   * no such part. */
  text(n: number, rows: readonly [number, number], columns: number): Promise<TextPage | null> {
    return this.#decoding ? this.#decoding.text(n, rows, columns) : Promise.resolve(null);
  }

  close(): void {
    this.#leaveModules();
    this.#recovered();
    this.#closed = true;
    this.#stop.abort();
    const d = this.#decoding;
    this.#decoding = null;
    if (d) void d.close().catch(() => {});
  }
}

/** The parts of `paint` (`LaneAnswer.paint`) outside every window of `windows`, as it is written. */
function outside(paint: ArrayLike<number>, windows: readonly Answered[]): number[] {
  const cuts = [...windows].sort((a, b) => a.start - b.start);
  const out: number[] = [];
  for (let i = 0; i < paint.length; i += 3) {
    const [role, end] = [paint[i], paint[i + 2]];
    let from = paint[i + 1];
    for (const w of cuts) {
      if (w.end <= from) continue;
      if (w.start >= end) break;
      if (w.start > from) out.push(role, from, w.start);
      from = Math.max(from, w.end);
    }
    if (from < end) out.push(role, from, end);
  }
  return out;
}

/** `target` with the viewer worker's copy of the file's end, where the page's source for it has
 * read one: the decode worker takes it in place of reading the tail again. */
export async function withTail(target: DecodeTarget): Promise<DecodeTarget> {
  if (!("url" in target)) return target;
  const source = await sourceFor(new URL(target.url)).catch(() => null);
  const tail = source instanceof WasmSource ? await source.tail().catch(() => null) : null;
  return tail ? { ...target, tail } : target;
}

/** The recording at `src` as the decode worker reads it: a local file the page registered, or a
 * `.tickwave` URL; null for any other source, which decodes nothing. */
export function decodeTarget(src: URL): DecodeTarget | null {
  const file = isRegistered(src) ? registeredFile(src) : null;
  if (file) return { file };
  return src.pathname.toLowerCase().endsWith(".tickwave") ? { url: src.href } : null;
}

/** An analysis's track as the plot lays it out. */
export function specOf(a: AnalysisInfo): TrackSpec {
  const rows = a.listed.flatMap(([lane, , name]) => (name === null ? [] : [[lane, name] as const]));
  const spans = a.listed.flatMap(([lane, lanes]) => (lanes > 1 ? [[lane, lanes] as const] : []));
  return { id: a.id, label: a.label, lanes: a.lanes, bits: a.bits, rows, spans, lead: a.listed[a.lead]?.[0] ?? 0, roles: a.roles };
}
