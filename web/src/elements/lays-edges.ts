// The edges that a persistence view is taken at: what is usual of them, where along the recording
// they are, and some from all along it.

import type { PersistenceAnchor } from "../annotations.ts";
import type { PairsRead } from "../pairs.ts";
import type { Ticks } from "./showing.ts";
import type { Loaded } from "./base.ts";

/** How many of what a view is taken at say what is usual (`USUAL_OF`,
 * crates/present/src/persistence.rs). */
export const USUAL_OF = 4000;
/** How many parts of the recording the strip marks where there are too many to list. */
const PARTS = 2048;
/** From how many of those a few edges are taken. */
const FROM = 16;

type AtEdge = PersistenceAnchor & { readonly by: "edge" };

/** Where along the recording what a view is taken at is: each one's tick, or with `part`, the middle
 * of each part of the recording, `part` ticks long, that has any. */
export interface Along {
  readonly starts: ArrayLike<number>;
  readonly part: number;
}

export const NOWHERE: Along = { starts: [], part: 0 };

/** Reads the edges `at` takes from `start` to `end`, the pairs from each to the next, as far as `on`
 * wants. */
async function read({ info, source }: Loaded, at: AtEdge, [start, end]: Ticks, on: (read: PairsRead) => boolean): Promise<void> {
  const channel = info.channels.findIndex((c) => c.name === at.channel);
  if (channel < 0 || !source.pairs) return;
  const kind = at.edge === "either" ? "edge" : at.edge;
  const reading = await source.pairs({ ends: [{ channel, kind }, { channel, kind }], start, end, shape: [] });
  try {
    for (;;) {
      const read = await reading.on();
      if (!on(read) || read.done) return;
    }
  } finally {
    reading.close();
  }
}

/** Each edge read, in order: those in a pair, and those beside a gap or by themselves. */
function edgesIn({ first, alone, unsure }: PairsRead): number[] {
  const all = new Set([...alone, unsure].flatMap((l) => [...l.first]));
  for (let i = 0; i < first.length; i += 3) all.add(first[i]).add(first[i + 1]);
  return [...all].sort((a, b) => a - b);
}

/** Where the edges that `at` takes are. `first` is told of the first of them as soon as they are
 * known, however many there are. */
export async function edgesOf(l: Loaded, at: AtEdge, first: (starts: readonly number[]) => void): Promise<Along> {
  let told = false;
  let all: number[] | null = null;
  await read(l, at, [0, l.info.length], (r) => {
    const n = r.first.length / 3;
    if (!told && (r.done || n >= USUAL_OF)) {
      told = true;
      first(n === 0 ? [] : [r.first[0], ...Array.from({ length: Math.min(n, USUAL_OF) }, (_, i) => r.first[3 * i + 1])]);
    }
    const listed = r.count === n && [...r.alone, r.unsure].every((a) => a.count === a.first.length);
    if (listed && r.done) all = edgesIn(r);
    return listed;
  });
  if (all) return { starts: all, part: 0 };
  const channel = l.info.channels.findIndex((c) => c.name === at.channel);
  const parts = channel < 0 ? null : await l.source.overview(channel, 0, l.info.length, Math.ceil(l.info.length / PARTS));
  if (parts?.kind !== "digital") return NOWHERE;
  const starts = Array.from(parts.density, (d, k) => (d > 0 ? parts.start + (k + 0.5) * parts.bucket : -1)).filter((t) => t >= 0);
  return { starts, part: parts.bucket };
}

/** `most` of `all` at most, evenly. */
export function spread(all: readonly number[], most: number): readonly number[] {
  const every = Math.max(1, Math.ceil(all.length / most));
  return every === 1 ? all : all.filter((_, i) => i % every === 0);
}

/** Some of the edges that `at` takes, which are `along` the recording: at most `most`, from all of
 * `within`. */
export async function someOf(l: Loaded, at: AtEdge, along: Along, within: Ticks, most: number): Promise<readonly number[]> {
  const inside = Array.from(along.starts).filter((t) => t >= within[0] && t < within[1]);
  if (along.part === 0) return spread(inside, most);
  const parts = inside.length > 0 ? spread(inside, FROM).map((t): Ticks => [t - along.part / 2, t + along.part / 2]) : [within];
  const each = Math.ceil(most / parts.length);
  const all = await Promise.all(parts.map(async ([from, to]) => {
    let some: number[] = [];
    await read(l, at, [Math.max(within[0], Math.floor(from)), Math.min(within[1], Math.ceil(to))], (r) => (some = edgesIn(r)).length < each);
    return some.slice(0, each);
  }));
  return all.flat().sort((a, b) => a - b);
}
