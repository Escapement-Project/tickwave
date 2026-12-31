// The rows of how long each of a digital channel's pulses lasts, one under the channel's own: which
// channels have one, their dots as the view moves, and the pulse at the pointer.

import { formatInterval, formatSourceInterval } from "../readouts.ts";
import type { LengthDots, LengthRow, Pulse } from "../render/lengths.ts";
import type { Plot } from "../render/plot.ts";
import { channelM, isAbort, readingStep, type RecordingInfo } from "../source.ts";
import type { Loaded } from "./base.ts";
import { tr } from "../tr.ts";

/** How far from a dot the pointer may be, and a finger, in CSS pixels. */
const REACH = 7;
const TOUCH_REACH = 16;

export interface LengthRowsHost {
  readonly plot: Plot;
  loaded(): Loaded | null;
  layout(): void;
  /** Another pulse is at the pointer. */
  found(): void;
}

/** A place in a channel's row, in the plot's box. */
export interface RowSpot {
  readonly channel: number;
  readonly x: number;
  readonly y: number;
}

interface Row extends LengthRow {
  dots: LengthDots | null;
  says: string | null;
  at: Pulse | null;
  /** What the dots were asked for by last, of which recording as it was shaped then. */
  asked: string;
  of: RecordingInfo | null;
  /** The read under way. */
  reading: { readonly abort: AbortController; readonly done: Promise<void> } | null;
}

export class LengthRows {
  readonly #host: LengthRowsHost;
  readonly #rows = new Map<number, Row>();
  /** The place the pointer is at, and what the pulse there was looked for by. */
  #spot: RowSpot | null = null;
  #sought = "";
  #seeking = false;

  constructor(host: LengthRowsHost) {
    this.#host = host;
    host.plot.lengths = this.#rows;
  }

  /** The channels with a row. */
  get channels(): ReadonlySet<number> {
    return new Set(this.#rows.keys());
  }

  /** Whether `channel` can have one: a digital channel of a recording that one file holds. */
  can(channel: number): boolean {
    const l = this.#host.loaded();
    return l?.source.lengthDots !== undefined && l.info.channels[channel]?.kind === "digital";
  }

  /** Gives `channel` one, or takes it away. */
  show(channel: number, on: boolean): void {
    if (!on) this.#drop(channel);
    else if (!this.#rows.has(channel)) this.#rows.set(channel, { dots: null, says: null, at: null, asked: "", of: null, reading: null });
    this.#host.layout();
  }

  forget(): void {
    for (const channel of [...this.#rows.keys()]) this.#drop(channel);
    this.#host.plot.lengthHeights.clear();
  }

  #drop(channel: number): void {
    const row = this.#rows.get(channel);
    row?.reading?.abort.abort();
    row?.dots?.masks.close();
    this.#rows.delete(channel);
  }

  /** The names of the channels that have one, each with the height the reader gave it. */
  get stand(): readonly (readonly [string, number | null])[] {
    const channels = this.#host.loaded()?.info.channels ?? [];
    return [...this.#rows.keys()].sort((a, b) => a - b).map((c) => [channels[c].name, this.#host.plot.lengthHeights.get(c) ?? null]);
  }

  set stand(to: readonly (readonly [string, number | null])[]) {
    this.forget();
    const names = this.#host.loaded()?.info.channels.map((c) => c.name) ?? [];
    for (const [name, height] of to) {
      const channel = names.indexOf(name);
      if (!this.can(channel)) continue;
      this.show(channel, true);
      if (height !== null) this.#host.plot.lengthHeights.set(channel, height);
    }
  }

  /** The plot has drawn: reads the dots of each row it laid out, where the view goes elsewhere. */
  follow(): void {
    const l = this.#host.loaded();
    if (!l || this.#rows.size === 0) return;
    for (const line of this.#host.plot.layout?.lines ?? []) {
      const row = line.row.kind === "lengths" ? this.#rows.get(line.row.of) : undefined;
      if (!row || row.reading || line.row.kind !== "lengths") continue;
      const ask = this.#host.plot.dotsAsk(line);
      const asked = [ask.start, ask.end, ask.wide, ask.tall, ask.ratio].join();
      if (row.asked === asked && row.of === l.info) continue;
      const abort = new AbortController();
      Object.assign(row, { asked, of: l.info });
      row.reading = { abort, done: this.#read(row, l.source.lengthDots!(line.row.of, ask, abort.signal), abort.signal) };
    }
  }

  async #read(row: Row, dots: Promise<LengthDots | null>, signal: AbortSignal): Promise<void> {
    try {
      const got = await dots;
      // Too late to stop it, for a row taken away.
      if (signal.aborted) return got?.masks.close();
      row.dots?.masks.close();
      row.dots = got;
      row.says = got ? null : tr("no pulses");
    } catch (e) {
      if (isAbort(e)) return;
      row.says = e instanceof Error ? e.message : String(e);
    }
    row.reading = null;
    this.#host.plot.invalidate();
  }

  /** Waits for the dots of where the view is; whether there were any to wait for. */
  async settled(): Promise<boolean> {
    const under = [...this.#rows.values()].flatMap(({ reading }) => (reading ? [reading.done] : []));
    await Promise.all(under);
    return under.length > 0;
  }

  /** The pulse at the pointer, and its channel. */
  get found(): { readonly channel: number; readonly pulse: Pulse } | null {
    const at = this.#spot && this.#rows.get(this.#spot.channel)?.at;
    return at ? { channel: this.#spot!.channel, pulse: at } : null;
  }

  /** What the pointer reads of it. */
  get says(): string | null {
    const [found, info] = [this.found, this.#host.loaded()?.info];
    if (!found || !info) return null;
    const { high, ticks, from } = found.pulse;
    const long = formatSourceInterval(ticks, info.timebase, channelM(info.channels[found.channel]));
    const said = { time: long, from: formatInterval(from, info.timebase, readingStep(info)) };
    return high ? tr("high for {time}, from {from}", said) : tr("low for {time}, from {from}", said);
  }

  /** The pointer is at `spot` in a row, or in none. Looks for the pulse there, one search at a time. */
  point(spot: RowSpot | null): void {
    if (this.#spot && this.#spot.channel !== spot?.channel) this.#put(this.#spot.channel, null);
    this.#spot = spot;
    if (!spot) this.#sought = "";
    if (!spot || this.#seeking) return;
    const { start, end } = this.#host.plot.view;
    const sought = [spot.channel, spot.x, spot.y, start, end].join();
    if (sought === this.#sought) return;
    this.#sought = sought;
    this.#seeking = true;
    void this.pulseAt(spot, false).then((pulse) => {
      this.#seeking = false;
      if (this.#spot?.channel === spot.channel) this.#put(spot.channel, pulse);
      this.point(this.#spot);
    });
  }

  #put(channel: number, pulse: Pulse | null): void {
    const row = this.#rows.get(channel);
    if (!row || (row.at?.from === pulse?.from && row.at?.y === pulse?.y)) return;
    row.at = pulse;
    this.#host.plot.invalidate();
    this.#host.found();
  }

  /** The pulse whose dot is nearest to `spot`, and near it: for a `finger`, further than for the pointer. */
  async pulseAt(spot: RowSpot, finger: boolean): Promise<Pulse | null> {
    const { plot } = this.#host;
    const source = this.#host.loaded()?.source;
    const line = plot.layout?.lines.find(({ row }) => row.kind === "lengths" && row.of === spot.channel);
    if (!line || !this.#rows.get(spot.channel)?.dots || !source?.pulseNear) return null;
    const { start, end, wide, tall } = plot.dotsAsk(line, plot.view);
    const [x, y] = [spot.x - plot.xAt(start), spot.y - line.top - (plot.list?.band ?? 0)];
    // A row that can't be read says why itself.
    return source.pulseNear(spot.channel, { start, end, wide, tall, x, y, reach: finger ? TOUCH_REACH : REACH }).catch(() => null);
  }
}
