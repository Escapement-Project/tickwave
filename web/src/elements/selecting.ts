// What a page hears once A and B are set: `tickwave-select`, with the stretch between them and what
// each channel does in it.

import { formatClockPeriod, formatClockRate, formatInterval } from "../readouts.ts";
import type { Plot } from "../render/plot.ts";
import { channelM, isAbort, readingStep } from "../source.ts";
import type { Loaded } from "./base.ts";
import { cyclesOver, edgesIn, Measuring, selectedPeriods, type Between, type Measured, type Span } from "./measured.ts";

/** What tells the page needs of the view. */
export interface SelectingHost {
  plot(): Plot;
  loaded(): Loaded | null;
  emit(name: string, detail: unknown): void;
  fail(e: unknown): void;
}

/** Nothing the list A to B has read of a stretch. */
const NONE_READ: ReadonlyMap<number, Promise<Between | null>> = new Map();

export class Selecting {
  readonly #host: SelectingHost;
  readonly #measuring = new Measuring();
  /** The cursors it is still owed for: whichever reading has their figures first tells the page,
   * once, and none does once they have moved. */
  #owed: string | null = null;

  constructor(host: SelectingHost) {
    this.#host = host;
  }

  get #cursors(): string {
    const { a, b } = this.#host.plot().cursors;
    return `${a} ${b}`;
  }

  /** From the first cursor to the second, where both are set apart. */
  get span(): Span | null {
    const { a, b } = this.#host.plot().cursors;
    return a === null || b === null || a === b ? null : { start: Math.min(a, b), end: Math.max(a, b) };
  }

  /** Whether the page is to hear of the cursors where they are: it is with `announces`, and while
   * it is owed that from before. */
  owes(announces: boolean): boolean {
    const owes = announces || this.#owed === this.#cursors;
    this.#owed = owes ? this.#cursors : null;
    return owes;
  }

  /** Has the figures of `span` read that may take every sample of it. */
  measured(l: Loaded, span: Span): Measured {
    const analog = this.#host.plot().tracks.filter((t) => t.channel.kind === "analog" && t.channel.statistics && l.source.statistics);
    return this.#measuring.of(l, span, analog);
  }

  stop(): void {
    this.#measuring.stop();
  }

  /** Nothing is read or owed any more. */
  clear(): void {
    this.#owed = null;
    this.stop();
  }

  /** The cursors are moving. */
  follow(): void {
    this.#owed = null;
  }

  rest(announce = false): void {
    void this.render(announce);
  }

  async render(announces = false): Promise<void> {
    const [l, span, owes] = [this.#host.loaded(), this.span, this.owes(announces)];
    if (!l || !span || !owes) return this.clear();
    const cursors = this.#cursors;
    try {
      await this.tell(l, span, this.measured(l, span));
    } catch (e) {
      if (this.#owed === cursors && !isAbort(e)) this.#host.fail(e);
    }
  }

  /** Tells the page of `span`, where it is owed that, from the figures `measured` and what `read`
   * has of its channels by index, counted from rise to rise. */
  async tell(l: Loaded, span: Span, measured: Measured | null, read = NONE_READ, fromRise = true): Promise<void> {
    const owed = () => this.#owed === this.#cursors && this.span?.start === span.start && this.span.end === span.end;
    if (!owed()) return;
    const digital = this.#host.plot().drawn.filter((t) => t.channel.kind === "digital");
    const first = digital.at(0);
    const [counts, cycles] = await Promise.all([
      Promise.all(digital.map(async (t) => (await read.get(t.index))?.edges ?? edgesIn(l, t.index, span))),
      // The event gives the first's periods, from rise to rise however the list counts them.
      first && (fromRise && read.has(first.index) ? read.get(first.index)!.then((r) => r?.cycles) : cyclesOver(l, first.index, span, "rise")),
    ]);
    const tb = l.info.timebase;
    const stats = cycles?.periods;
    const m = first && channelM(first.channel);
    const statistics = await measured?.all;
    if (!statistics || !owed()) return;
    this.#owed = null;
    this.#host.emit("tickwave-select", {
      ...span,
      duration: formatInterval(span.end - span.start, tb, readingStep(l.info)),
      edges: Object.fromEntries(digital.map((t, i) => [t.channel.name, counts[i]])),
      periods: stats && m ? { channel: first.channel.name, ...selectedPeriods(stats, m), rate: formatClockRate(stats, tb, m), period: formatClockPeriod(stats, tb, m) } : null,
      statistics,
    });
  }
}
