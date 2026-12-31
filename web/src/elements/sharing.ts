// Which analog channels share a row, as a reader has them where the page keeps a sidecar's file: one row
// put into another, and a channel given a row of its own again.

import type { Plot, Row } from "../render/plot.ts";
import type { RecordingInfo } from "../source.ts";
import type { IconName } from "./icons.ts";
import type { Writer } from "./writer.ts";

export interface SharingHost {
  readonly plot: Plot;
  info(): RecordingInfo | null;
  writer(): Writer | null;
  /** Whether the rows shown are the recording's, and no persistence view's. */
  can(): boolean;
  say(text: string, ms: number, undo: () => void): void;
  fail(e: unknown): void;
}

/** What a row's sheet and its menu offer of it. */
export interface Shares {
  readonly icon: IconName;
  readonly label: string;
  /** `label` with the whole names, where it has shorter ones. */
  readonly whole: string;
  readonly run: () => void;
}

/** What takes channel `name` out of the row it shares. */
export const ownRow = (name: string): string => `Give ${name} a row of its own`;

/** Whether row `r` is of analog channels that others can join. */
const analog = (r: Row) => r.track.channel.kind === "analog" && r.line?.row.kind === "channel";

export class Sharing {
  readonly #host: SharingHost;

  constructor(host: SharingHost) {
    this.#host = host;
  }

  get can(): boolean {
    return this.#host.writer()?.shares === true && this.#host.can();
  }

  /** Puts channel `from`, with those it shares a row with, into the row of `onto`; without one, gives
   * `from` a row of its own. */
  share(from: number, onto: number | null): void {
    const { plot, say, fail } = this.#host;
    const { channels } = this.#host.info()!;
    const name = (c: number) => plot.shownName(channels[c]);
    const says = onto === null ? `${name(from)} has a row of its own` : `${name(from)} is in one row with ${name(onto)}`;
    const made = this.#host.writer()!.share(channels[from].name, onto === null ? null : channels[onto].name);
    void made.then((back) => back && say(says, 8000, back), fail);
  }

  /** The row that one dragged from among `of`, let go at `y`, joins: over its middle, as nearer an edge
   * it goes between the rows. */
  under(of: number, y: number, holds: (of: number) => boolean): Row | null {
    const rows = this.#host.plot.layout?.rows ?? [];
    const mine = rows.find((r) => r.line?.of === of);
    if (!this.can || !mine || !analog(mine)) return null;
    return rows.find((r) => r !== mine && analog(r) && holds(r.line!.of) === holds(of) && Math.abs((y - r.top) / r.height - 0.5) < 0.28) ?? null;
  }

  /** For row `at`: the nearest over it and under it to be in one row with, and each further channel that
   * is in it to be taken out. */
  offers(at: number): readonly Shares[] {
    const { plot } = this.#host;
    const rows = plot.layout!.rows;
    const row = rows[at];
    if (!this.can || !analog(row)) return [];
    const near = [rows.slice(0, at).findLast(analog), rows.slice(at + 1).find(analog)].filter((r) => r !== undefined);
    const join = (name: string) => `Put it in one row with ${name}`;
    return [
      ...near.map((r): Shares => {
        const { shown, whole } = plot.rowName(r);
        return { icon: "together", label: join(shown), whole: join(whole), run: () => this.share(row.track.index, r.track.index) };
      }),
      ...(row.overlay?.traces.slice(1) ?? []).map(({ track: { channel, index } }): Shares => ({ icon: "apart", label: ownRow(plot.shownName(channel)), whole: ownRow(plot.wholeName(channel)), run: () => this.share(index, null) })),
    ];
  }
}
