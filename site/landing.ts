// Where what is on a recording lies once others are merged with it. The merge leaves each source's own
// ticks as they are, so a tick is placed by them, as the core places the notes it takes along
// (`Landing`, crates/import/src/merge.rs). Apart from the page, so tests run it without the elements.

import { citesItem, type Analysis, type DeclaredPersistence } from "../web/src/annotations.ts";
import { axisTick, channelStart, firstAt, mapOf, mulDivFloor, product, type Channel, type Mapping, type RecordingInfo } from "../web/src/source.ts";
import type { Fields } from "../web/src/convert/protocol.ts";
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

/** A source on the recording's axis, and on the merge's. */
type Carrier = readonly [here: Mapping, there: Mapping];

/** Where tick `t` lies on the merge's axis: at its source's tick. Between two of those, as far past
 * the earlier as it is here, and never on the later one or beyond it. */
function landing(t: number, [here, there]: Carrier): number {
  const next = firstAt(here, t);
  if (axisTick(here, next) === t) return axisTick(there, next);
  const last = next - 1;
  const { num, den } = product(there.m, { num: here.m.den, den: here.m.num });
  const past = mulDivFloor(t - axisTick(here, last), num, den);
  return Math.min(axisTick(there, last) + Math.max(past, 1), axisTick(there, next));
}

/** Where a span from `start` to tick `end` ends there: past every one of its source's ticks that it
 * holds, where a tick of that axis can hold two. */
function ending(start: number, end: number, by: Carrier): number {
  const [here, there] = by;
  const [next, tick] = [firstAt(here, end), landing(end, by)];
  return firstAt(here, start) < next ? Math.max(tick, axisTick(there, next - 1) + 1) : tick;
}

/** The channel that analysis `id` of `decode` reads, by itself or through those it reads. */
function wireOf(id: string, decode: readonly Analysis[]): string | null {
  const reads = Object.values(decode.find((a) => a.id === id)?.inputs ?? {})[0];
  return reads === undefined ? null : typeof reads === "string" ? reads : wireOf(reads.analysis, decode);
}

/** `notes` and `laid`, of the recording `own`, in `merge`, where its channels are named as `named`
 * says. */
export function landed({ notes, laid }: Pick<Landed, "notes" | "laid">, own: RecordingInfo, merge: RecordingInfo, named: ReadonlyMap<string, string>): Landed {
  const both = new Map<string, readonly [here: Channel, there: Channel]>();
  for (const [name, now] of named) {
    const [here, there] = [own.channels.find((c) => c.name === name), merge.channels.find((c) => c.name === now)];
    if (here && there) both.set(name, [here, there]);
  }
  const map = (c: Channel) => (c.kind === "unavailable" ? mapOf({}) : mapOf(c));
  const past = (ticks: number) => rescale(ticks, own.timebase, merge.timebase);
  /** What a note on the channels `on` that measures `measure` goes by, as the core's `carriers`: the
   * channel it measures, else its channels' source, each moved as the merge moves it. Else each of
   * their sources, unmoved: no place is right for two channels moved apart. */
  const carriers = (on: readonly string[] | null, measure?: Fields["measure"]): Carrier[] => {
    const measured = measure && both.get(measure.channel);
    const of = measured ? [measured] : (on?.length ? on : [...both.keys()]).map((c) => both.get(c)).filter((c) => c !== undefined);
    const by = of.map(([own, now]) => ({ source: own.source ?? 0, here: map(own), there: map(now) }));
    const move = (c: (typeof by)[number]) => c.there.offset - c.here.offset;
    const alike = by.every((c) => c.source === by[0].source && move(c) === move(by[0]));
    return [...new Map(by.map((c) => [c.source, [{ ...c.here, offset: 0 }, { ...c.there, offset: alike ? move(c) : 0 }] as const])).values()];
  };
  /** The span from `start` to `end`, null for an instant, of a note that goes by those. */
  const at = <E extends number | null>(start: number, end: E, on: readonly string[] | null, measure?: Fields["measure"]) => {
    const by = carriers(on, measure);
    if (by.length === 0) return { start, end };
    return {
      start: Math.min(...by.map((c) => landing(start, c))),
      end: (end === null ? null : Math.max(...by.map((c) => ending(start, end, c)))) as E,
    };
  };
  return {
    notes: notes.map((n) => ({ ...n, ...at(n.start, n.end, n.channels, n.fields.measure) })),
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
