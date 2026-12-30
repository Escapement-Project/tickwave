// Where what is on a recording lies once others are merged with it. The merge leaves each source's own
// ticks as they are, so a tick is placed by them, as the core places the notes it takes along
// (`Landing`, crates/import/src/merge.rs). Apart from the page, so tests run it without the elements.

import { citesItem, type Analysis, type DeclaredPersistence } from "../web/src/annotations.ts";
import { axisTick, channelStart, firstAt, mapOf, type Channel, type Mapping, type RecordingInfo } from "../web/src/source.ts";
import { axisOf, rescale, type Axis, type Kept, type Note } from "./carry.ts";

/** What was on a recording, on the axis of the recording Save wrote with it in, as `carry` takes it. */
export interface Landed {
  readonly notes: readonly Note[];
  readonly laid: readonly DeclaredPersistence[];
  readonly channels: ReadonlyMap<string, Kept>;
  readonly from: Axis;
  /** Whether the decoded item that `ref` cites, of one of `decode`, is there. Absent where the items'
   * citations are others there. */
  readonly holds?: (ref: string, decode: readonly Analysis[]) => boolean;
}

/** Where tick `t` lies on the axis that `there` maps its source to, `here` mapping that to its own:
 * at its source's tick. Between two of those, as far past the earlier as it is here, `past` of that
 * many ticks, and never on the later one or beyond it. */
function landing(t: number, here: Mapping, there: Mapping, past: (ticks: number) => number): number {
  const next = firstAt(here, t);
  if (axisTick(here, next) === t) return axisTick(there, next);
  const last = next - 1;
  return Math.min(axisTick(there, last) + Math.max(past(t - axisTick(here, last)), 1), axisTick(there, next));
}

/** Where a span from `start` to tick `end` ends there: past every one of its source's ticks that it
 * holds, where a tick of that axis can hold two. */
function ending(start: number, end: number, here: Mapping, there: Mapping, past: (ticks: number) => number): number {
  const [next, tick] = [firstAt(here, end), landing(end, here, there, past)];
  return firstAt(here, start) < next ? Math.max(tick, axisTick(there, next - 1) + 1) : tick;
}

/** The channel that analysis `id` of `decode` reads, by itself or through those it reads. */
function wireOf(id: string, decode: readonly Analysis[]): string | null {
  const reads = Object.values(decode.find((a) => a.id === id)?.inputs ?? {})[0];
  return reads === undefined ? null : typeof reads === "string" ? reads : wireOf(reads.analysis, decode);
}

/** `notes` and `laid`, of the recording `own`, in `merge`, where its channels are named as `named`
 * says. A note on one channel moves with it, and one on none or several with the recording. */
export function landed({ notes, laid }: Pick<Landed, "notes" | "laid">, own: RecordingInfo, merge: RecordingInfo, named: ReadonlyMap<string, string>): Landed {
  const both = new Map<string, readonly [here: Channel, there: Channel]>();
  for (const [name, now] of named) {
    const [here, there] = [own.channels.find((c) => c.name === name), merge.channels.find((c) => c.name === now)];
    if (here && there) both.set(name, [here, there]);
  }
  const map = (c: Channel) => (c.kind === "unavailable" ? mapOf({}) : mapOf(c));
  const past = (ticks: number) => rescale(ticks, own.timebase, merge.timebase);
  /** The span from `start` to `end`, null for an instant, of a note on the channels `on`. */
  const at = <E extends number | null>(start: number, end: E, on: readonly string[] | null) => {
    const by = (on?.length ? on : [...both.keys()]).find((c) => both.has(c));
    if (by === undefined) return { start, end };
    const [own, now] = both.get(by)!.map(map);
    const [here, there] = [{ ...own, offset: 0 }, { ...now, offset: on?.length === 1 ? now.offset - own.offset : 0 }];
    return { start: landing(start, here, there, past), end: (end === null ? null : ending(start, end, here, there, past)) as E };
  };
  return {
    notes: notes.map((n) => ({ ...n, ...at(n.start, n.end, n.channels) })),
    laid: laid.map((v) => ({
      ...v,
      around: [past(v.around[0]), past(v.around[1])] as const,
      span: v.span?.by === "ticks" ? { by: "ticks" as const, ...at(v.span.start, v.span.end, null) } : v.span,
    })),
    channels: new Map([...both].map(([name, [, c]]) => [name, { name: c.name, moved: 0, from: channelStart(c), to: c.end }])),
    from: axisOf(merge),
    holds(ref, decode) {
      if (!citesItem(ref, decode)) return false;
      const [id, , anchor] = ref.split("/");
      const c = merge.channels.find((c) => c.name === wireOf(id, decode));
      const tick = c && axisTick(map(c), Number.parseInt(anchor, 10));
      return tick !== undefined && tick >= channelStart(c!) && tick < c!.end;
    },
  };
}
