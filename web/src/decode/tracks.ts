// A view's decode, on the page's side: the recording's analyses bound in the decode worker, the
// tracks they lay out, and the window answers the tracks draw. One window is asked for at a time:
// one asked meanwhile waits, the latest replacing any before it, so a pan that outruns the worker
// keeps drawing what came last, shifted, until the worker catches up.

import type { Analysis, Waiting } from "../annotations.ts";
import { isAbort } from "../source.ts";
import type { DecodedPaint, TrackAnswer, TrackSpec } from "../render/decoded.ts";
import { Decoding } from "./client.ts";
import type { Analyses, AnalysisInfo, Bound, Cited, Columns, DecodePush, ItemKey, LaneAnswer, ListPage, Progress, Selected, TextPage } from "./protocol.ts";

interface Asked {
  readonly window: { readonly start: number; readonly end: number };
  readonly width: number;
  readonly columns: Columns;
}

/** The recording a view reads, as the decode worker takes it: a local file, or a URL. */
export type DecodeTarget = { readonly url: string } | { readonly file: File };

export interface DecodeHooks {
  /** What the tracks draw changed. */
  changed(): void;
  /** The analyses as bound changed, or every pass has finished. */
  decoders?(): void;
  /** The passes' progress, or the line on the decode record, changed. */
  progressed?(): void;
  /** A problem to show: the decode goes on with what it has. */
  failed(e: unknown): void;
  /** What the worker sent unasked, for those listening. */
  pushed?(p: DecodePush): void;
}

export class ViewDecode {
  readonly #hooks: DecodeHooks;
  #decoding: Decoding | null = null;
  #closed = false;
  #bound: Bound | null = null;
  #analyses: Analyses | null = null;
  #progress: readonly Progress[] = [];
  #line: string | null = null;
  #answers: (TrackAnswer | null)[] = [];
  /** The window last answered, and the one asked for and not yet answered. */
  #answered: Asked | null = null;
  #asking: Asked | null = null;
  /** Asked for while another was out: sent when it comes back. */
  #next: Asked | null = null;
  readonly ready: Promise<Bound | null>;

  constructor(target: DecodeTarget, tables: readonly Analysis[], aliases: readonly Waiting[], hooks: DecodeHooks) {
    this.#hooks = hooks;
    this.ready = Decoding.bind(target, tables, aliases, (p) => this.#push(p)).then(
      (d) => {
        if (this.#closed) {
          void d.close();
          return null;
        }
        this.#decoding = d;
        this.#bound = d.bound;
        this.#analyses = d.bound.analyses;
        this.#progress = d.bound.progress;
        this.#line = d.bound.line;
        this.#answers = d.bound.analyses.analyses.map(() => null);
        return d.bound;
      },
      (e) => {
        if (!this.#closed) hooks.failed(e);
        return null;
      },
    );
  }

  get bound(): Bound | null {
    return this.#bound;
  }

  /** The analyses as last told: as bound, then as the record's use of them changes. */
  get analyses(): Analyses | null {
    return this.#analyses;
  }

  /** The view's line on the decode record, with the passes' progress; null where the record gives
   * every analysis whole. */
  get line(): string | null {
    return this.#line;
  }

  /** Whether every analysis's pass has finished, or the record gives it whole. */
  get finished(): boolean {
    return this.#progress.length > 0 && this.#progress.every((p) => p.finished !== null);
  }

  /** Each analysis's track as it lays out. */
  get specs(): TrackSpec[] {
    return (this.#bound?.analyses.analyses ?? []).map(specOf);
  }

  get answers(): readonly (TrackAnswer | null)[] {
    return this.#answers;
  }

  /** Asks for what the tracks draw over `window`, `width` CSS pixels counted in `columns`. */
  ask(window: { start: number; end: number }, width: number, columns: Columns): void {
    const asked: Asked = { window: { start: window.start, end: window.end }, width, columns };
    const same = (a: Asked | null) => a !== null && a.window.start === asked.window.start && a.window.end === asked.window.end && a.width === asked.width;
    if (same(this.#asking) || (this.#asking === null && same(this.#answered))) return;
    if (this.#asking) {
      this.#next = asked;
      return;
    }
    this.#send(asked);
  }

  #send(asked: Asked): void {
    const d = this.#decoding;
    if (!d || this.#closed) return;
    this.#asking = asked;
    d.window({ start: Math.floor(asked.window.start), end: Math.ceil(asked.window.end), width: asked.width, columns: asked.columns }).then(
      (lanes) => this.#answer(asked, lanes),
      (e) => {
        this.#asking = null;
        if (!isAbort(e) && !this.#closed) this.#hooks.failed(e);
        this.#sendNext();
      },
    );
  }

  #answer(asked: Asked, lanes: readonly LaneAnswer[]): void {
    if (this.#closed) return;
    this.#asking = null;
    this.#answered = asked;
    this.#answers = this.#answers.map((_, k) => {
      const lane = lanes.find((l) => l.analysis === k);
      return lane ? { lane, columns: asked.columns } : null;
    });
    this.#hooks.changed();
    this.#sendNext();
  }

  #sendNext(): void {
    const next = this.#next;
    this.#next = null;
    if (next) this.#send(next);
  }

  #push(p: DecodePush): void {
    if (this.#closed) return;
    if (p.push === "window" && this.#answered && !this.#asking) this.#answer(this.#answered, p.lanes);
    else if (p.push === "failed") this.#hooks.failed(Object.assign(new Error(p.message), { name: p.name }));
    else if (p.push === "progress" && this.#decoding) {
      const was = this.finished;
      this.#progress = p.progress;
      this.#line = p.line;
      this.#hooks.progressed?.();
      if (!was && this.finished) this.#hooks.decoders?.();
    } else if (p.push === "decoders" && this.#decoding) {
      this.#analyses = p.analyses;
      this.#hooks.decoders?.();
    }
    this.#hooks.pushed?.(p);
  }

  /** Whether the tracks hold their answer for `window`: none is out, and none is still deriving. */
  settled(window: { start: number; end: number }): boolean {
    if (!this.#decoding) return true;
    const a = this.#answered;
    if (this.#asking || this.#next || !a) return false;
    if (Math.floor(window.start) !== Math.floor(a.window.start) || Math.ceil(window.end) !== Math.ceil(a.window.end)) return false;
    return this.#answers.every((x) => x === null || !x.lane.deriving);
  }

  /** The paint over the window last answered of each channel the decode paints, by channel: from
   * its own analysis's answer, with that analysis's roles. A channel whose analysis answered no
   * items, as in a crowded window, has none. */
  get paint(): ReadonlyMap<string, DecodedPaint> {
    const paint = new Map<string, DecodedPaint>();
    const analyses = this.#bound?.analyses;
    for (const [channel, k] of analyses?.painted ?? []) {
      const spans = this.#answers[k]?.lane.paint;
      const info = analyses?.analyses[k];
      if (spans && info) paint.set(channel, { roles: info.roles, spans });
    }
    return paint;
  }

  select(analysis: number, key: ItemKey): Promise<Selected | null> {
    return this.#decoding ? this.#decoding.select(analysis, key) : Promise.resolve(null);
  }

  cite(citation: string): Promise<Cited | null> {
    return this.#decoding ? this.#decoding.cite(citation) : Promise.resolve(null);
  }

  list(analysis: number, hidden: readonly number[], conditions: boolean, rows: readonly [number, number], item: ItemKey | null): Promise<ListPage | null> {
    return this.#decoding ? this.#decoding.list(analysis, hidden, conditions, rows, item) : Promise.resolve(null);
  }

  text(analysis: number, lines: readonly [number, number]): Promise<TextPage | null> {
    return this.#decoding ? this.#decoding.text(analysis, lines) : Promise.resolve(null);
  }

  close(): void {
    this.#closed = true;
    const d = this.#decoding;
    this.#decoding = null;
    if (d) void d.close().catch(() => {});
  }
}

/** An analysis's track as the plot lays it out. */
export function specOf(a: AnalysisInfo): TrackSpec {
  return { label: a.label, lanes: a.lanes, parts: a.parts, rows: a.rows, roles: a.roles };
}
