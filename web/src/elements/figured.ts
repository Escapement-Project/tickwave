// The figure over each row of the shelf's list, where an analog channel stands beside the rows: how
// it reads, its column in a file of the rows, and of one that adds up, a charge say, what they all
// come to together.

import type { PairsAsk, TotalsRead, TotalsReading } from "../pairs.ts";
import { formatValue } from "../readouts.ts";
import { isAbort, type AnalogChannel, type RecordingInfo, type Source } from "../source.ts";
import type { ListSource } from "./list.ts";
import { figureColumn, NONE } from "./measure-rows.ts";
import { SAMPLES_AT_MOST } from "./measured.ts";
import { tr } from "../tr.ts";

/** One of a channel's figures, over each row. */
export interface Figured {
  readonly source: Source;
  /** Another each time the view shapes it otherwise. */
  readonly info: RecordingInfo;
  readonly index: number;
  readonly channel: AnalogChannel;
  /** The name the channel shows under. */
  readonly name: string;
  /** Its place in the channel's `statistics.figures`, and its word there. */
  readonly figure: number;
  readonly word: string;
  /** It is the total: what the most and the least of it are called. */
  readonly orders: readonly [most: string, least: string] | null;
}

/** `v` of `of` as it is shown: as the list A to B has it over the same stretch. */
export function saysFigure({ channel: c, orders }: Figured, v: number | null): string {
  if (v === null || !Number.isFinite(v)) return NONE.says;
  // A code step is no total's resolution.
  return (orders ? formatValue(v, null, c.statistics!.unit, c.significant) : formatValue(v, c.resolution, c.unit, c.significant)).trimEnd();
}

/** `of` over the first of `spans`, two ticks each, as many as a turn takes, as they are shown. */
export async function readFigures(of: Figured, spans: Float64Array, signal: AbortSignal): Promise<string[]> {
  const got = await of.source.figures!(of.index, of.figure, spans, SAMPLES_AT_MOST, signal);
  return Array.from(got, (v) => saysFigure(of, v));
}

/** The figure as the last column of a file of the rows: in the largest unit shown in what comes first
 * of it, which the heading names. */
export class Column {
  readonly #of: Figured;
  #column: ReturnType<typeof figureColumn> | null = null;

  constructor(of: Figured) {
    this.#of = of;
  }

  /** `text`, which ends in a line for each of `spans`, with the figure at the end of each. Says how
   * many of them are read, from 0 to 1, where that takes more than a turn. */
  async onto(text: string, spans: ArrayLike<number>, signal: AbortSignal, read: (part: number) => void): Promise<string> {
    const n = spans.length / 2;
    if (n === 0) return text;
    const over = Float64Array.from(spans);
    const figures: string[] = [];
    while (figures.length < n) {
      figures.push(...(await readFigures(this.#of, over.subarray(2 * figures.length), signal)));
      if (figures.length < n) read(figures.length / n);
    }
    const { name, word, orders, channel: c } = this.#of;
    const { plain } = (this.#column ??= figureColumn(`${name} ${word}`, orders ? c.statistics!.unit : c.unit, figures));
    const lines = text.split("\n");
    const first = lines.length - 1 - n;
    return lines.map((line, i) => (i >= first && i < first + n ? `${line}\t${plain(figures[i - first])}` : line)).join("\n");
  }

  /** `text`, whose first line is the heading, with the column's own in it. */
  headed(text: string): string {
    return this.#column ? text.replace("\n", () => `\t${this.#column!.head}\n`) : text;
  }
}

/** How long the rows are added up before it is said how far that is, ms: what comes and goes in less
 * only moves what stands beside it. */
const SAID_MS = 1000;

type Over = Float64Array | PairsAsk;

const same = (a: Over, b: Over): boolean =>
  a instanceof Float64Array && b instanceof Float64Array ? a === b || (a.length === b.length && a.every((v, i) => v === b[i])) : JSON.stringify(a) === JSON.stringify(b);

/** What a list's rows come to together, read a turn at a time. */
export class Totals {
  readonly #changed: () => void;
  readonly #fail: (e: unknown) => void;
  #of: { readonly figured: Figured; readonly over: Over } | null = null;
  #reading: TotalsReading | null = null;
  #read: TotalsRead | null = null;
  /** The turn under way; the reader stopped it; it can't be read. */
  #run: AbortController | null = null;
  #stopped = false;
  #failed = false;
  /** Runs until it has taken so long that how far it is is said. */
  #soon: ReturnType<typeof setTimeout> | undefined;
  #long = false;
  #waiting: ((read: TotalsRead | null) => void)[] = [];

  constructor(changed: () => void, fail: (e: unknown) => void) {
    [this.#changed, this.#fail] = [changed, fail];
  }

  /** Reads `figured` over each of `over`: goes on with that where it does already. */
  take(figured: Figured, over: Over): void {
    if (this.#of?.figured === figured && same(this.#of.over, over)) return;
    this.#close();
    const of = (this.#of = { figured, over });
    this.#soon = setTimeout(() => ((this.#long = true), this.#changed()), SAID_MS);
    figured.source.totals!({ channel: figured.index, over, atMost: SAMPLES_AT_MOST }).then(
      (reading) => {
        if (of !== this.#of) return reading.close();
        this.#reading = reading;
        void this.#go();
      },
      (e: unknown) => of === this.#of && this.#fails(e),
    );
  }

  /** Nothing is to be added up any more. */
  letGo(): void {
    this.#close();
    this.#of = null;
    this.#answer(null);
  }

  #close(): void {
    this.#run?.abort();
    this.#reading?.close();
    clearTimeout(this.#soon);
    this.#run = this.#reading = this.#read = null;
    this.#stopped = this.#failed = this.#long = false;
  }

  async #go(): Promise<void> {
    const reading = this.#reading;
    if (!reading || this.#run || this.#stopped) return;
    const run = (this.#run = new AbortController());
    try {
      while (!this.#read?.done) {
        const read = await reading.on(run.signal);
        if (run !== this.#run) return;
        this.#read = read;
        if (read.done) this.#answer(read);
        this.#changed();
      }
    } catch (e) {
      if (run === this.#run) this.#fails(e);
    } finally {
      if (run === this.#run) this.#run = null;
    }
  }

  #fails(e: unknown): void {
    if (isAbort(e)) return;
    this.#failed = true;
    this.#answer(null);
    this.#changed();
    this.#fail(e);
  }

  #answer(read: TotalsRead | null): void {
    for (const answer of this.#waiting.splice(0)) answer(read);
  }

  /** What was asked for last once all of it is read; null where that is let go, or can't be read. */
  whole(): Promise<TotalsRead | null> {
    if (this.#read?.done || this.#failed) return Promise.resolve(this.#read);
    return new Promise((answer) => this.#waiting.push(answer));
  }

  /** They all together, as that is shown, and why there is none; undefined until all are read. */
  get sum(): { readonly says: string; readonly why: string | null } | undefined {
    const r = this.#read;
    if (this.#failed) return { says: NONE.says, why: tr("It can't be read") };
    if (!r?.done) return undefined;
    const why = r.sum === null ? tr("None of them holds a sample") : Number.isFinite(r.sum) ? null : tr("One of them holds too many samples to read");
    return { says: saysFigure(this.#of!.figured, r.sum), why };
  }

  /** How much of it is read, where that takes long. */
  get part(): number | null {
    return this.#of && (this.#long || this.#stopped) && !this.#failed && !this.#read?.done ? (this.#read?.part ?? 0) : null;
  }

  get halt(): ListSource["halt"] {
    if (this.part === null) return null;
    return {
      stopped: this.#stopped,
      press: () => {
        this.#stopped = !this.#stopped;
        if (this.#stopped) {
          this.#run?.abort();
          this.#run = null;
        } else void this.#go();
        this.#changed();
      },
    };
  }
}
