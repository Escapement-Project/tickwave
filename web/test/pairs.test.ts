// The pairs of two channels' edges as the page's module reads them: a stretch at a time, from bytes
// fetched ahead, on a capture as it is and as a view shapes it. Held to the rule worked out over
// every edge here; crates/view/tests/pairs.rs holds the reader itself to it on drawn channels.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { MemoryBytes } from "../src/wasm/bytes.ts";
import { Opened } from "../src/wasm/opened.ts";
import { formatPair, pairLimit, type ChannelShape, type EdgeKind, type PairEnd, type PairsRead } from "../src/pairs.ts";
import { parseTime } from "../src/time.ts";
import { wasm } from "../scripts/node-wasm.ts";

const NINE = readFileSync(new URL("../fixtures/identify-swd.4k.tickwave", import.meta.url));
const open = () => Opened.open(wasm(), new MemoryBytes(NINE, "identify-swd.4k.tickwave"));
const [SWCLK, SWDIO] = [0, 1];
const LENGTH = 523583100;

interface Told {
  readonly pairs: [number, number][];
  /** How many of the edges are in no pair. */
  none: number;
}

/** The rule over every edge of the two channels in [start, end), as `shape` has them. No edge is of
 * both kinds in these. */
async function byTheRule(r: Opened, ends: readonly [PairEnd, PairEnd], start: number, end: number, shape: readonly ChannelShape[]): Promise<Told> {
  const edges: { at: number; first: boolean; second: boolean }[] = [];
  for (const channel of new Set(ends.map((e) => e.channel))) {
    const s = shape.find((s) => s.channel === channel);
    const [by, keep] = [s?.by ?? 0, s?.keep ?? [0, LENGTH]];
    const { level, ticks } = await r.edges(channel, 0, LENGTH);
    ticks.forEach((t, i) => {
      const rise = (level + i) % 2 === 0;
      const takes = (e: PairEnd) => e.channel === channel && (e.kind === "edge" || (e.kind === "rise") === rise);
      const at = t + by;
      if (t >= keep[0] && t < keep[1] && at >= start && at < end) edges.push({ at, first: takes(ends[0]), second: takes(ends[1]) });
    });
  }
  const told: Told = { pairs: [], none: 0 };
  let from: number | null = null;
  for (const e of edges.filter((e) => e.first || e.second).sort((a, b) => a.at - b.at || Number(b.first) - Number(a.first))) {
    if (e.second && from !== null) told.pairs.push([from, e.at]);
    else if (e.second || from !== null) told.none++;
    from = e.first ? e.at : null;
  }
  if (from !== null) told.none++;
  return told;
}

/** Reads pairs to their end, a stretch a turn. */
async function readAll(r: Opened, ends: readonly [PairEnd, PairEnd], [start, end] = [0, LENGTH], shape: readonly ChannelShape[] = [], edges = 700): Promise<{ n: number; turns: number; read: PairsRead }> {
  const n = await r.pairs({ ends, start, end, shape }, edges);
  let read = await r.pairsOn(n, undefined, 0);
  let turns = 1;
  for (; !read.done; turns++) read = await r.pairsOn(n, undefined, 0);
  return { n, turns, read };
}

const end = (channel: number, kind: EdgeKind): PairEnd => ({ channel, kind });

test("each pair is an edge of the first kind and the next of the second, with none of either between", async () => {
  const r = await open();
  const shapes: ChannelShape[][] = [
    [],
    [{ channel: SWDIO, by: -400, keep: null }],
    [
      { channel: SWCLK, by: 90, keep: [318_000_000, 523_000_000] },
      { channel: SWDIO, by: 0, keep: [100_000_000, 400_000_000] },
    ],
  ];
  let counted = 0;
  for (const shape of shapes) {
    for (const span of [[0, LENGTH], [317_900_000, 318_400_000], [-1000, LENGTH + 1000]] as [number, number][]) {
      for (const ends of [
        [end(SWDIO, "edge"), end(SWCLK, "rise")],
        [end(SWCLK, "rise"), end(SWDIO, "fall")],
        [end(SWCLK, "rise"), end(SWCLK, "fall")],
      ] as [PairEnd, PairEnd][]) {
        const { read } = await readAll(r, ends, span, shape);
        const want = await byTheRule(r, ends, span[0], span[1], shape);
        const at = JSON.stringify({ shape, span, ends });
        assert.equal(read.count, want.pairs.length, at);
        assert.equal(read.alone[0].count + read.alone[1].count + read.unsure.count, want.none, at);
        // Only an edge at either end of what is known can be uncertain, as nothing is lost between.
        assert.ok(read.unsure.count <= 2, at);
        const least = want.pairs.map(([a, b]) => b - a).sort((a, b) => a - b);
        assert.deepEqual([...read.shortest].filter((_, i) => i % 3 === 2), least.slice(0, 1000), at);
        assert.equal(read.median, least.length === 0 ? null : least[(least.length - 1) >> 1], at);
        counted += read.count;
      }
    }
  }
  assert.ok(counted > 10_000, `${counted} pairs`);
});

test("a stretch at a time gives what the span read whole gives, and says how far it is on the way", async () => {
  const r = await open();
  const ends = [end(SWDIO, "edge"), end(SWCLK, "rise")] as const;
  const whole = await readAll(r, ends, undefined, undefined, Infinity);
  assert.equal(whole.turns, 1);
  const parts = await readAll(r, ends);
  assert.ok(parts.turns > 5, `${parts.turns} turns`);
  assert.deepEqual(parts.read, whole.read);
  const n = await r.pairs({ ends, start: 0, end: LENGTH, shape: [] }, 700);
  const first = await r.pairsOn(n, undefined, 0);
  assert.ok(!first.done && first.count > 0 && first.count < whole.read.count);
  // A limit parts those read so far.
  const middle = first.median!;
  const { under, over } = (await r.pairsPast(n, middle, middle))!;
  const at = [...first.first].filter((t, i) => i % 3 === 2 && t === middle).length;
  assert.deepEqual([under + at + over, at > 0], [first.count, true]);
});

test("the longest and the shortest of those that last so long are listed, a tie by its time", async () => {
  const r = await open();
  const ends = [end(SWDIO, "edge"), end(SWCLK, "rise")] as const;
  const { read } = await readAll(r, ends);
  const told = (await byTheRule(r, ends, 0, LENGTH, [])).pairs.map(([a, b]) => [a, b, b - a]);
  const [least, most] = [read.shortest[2] + 1, read.longest[2]];
  const within = told.filter(([, , t]) => t >= least && t < most);
  assert.ok(within.length > 1000, `${within.length} pairs`);
  for (const [by, way] of [["longest", -1], ["shortest", 1]] as const) {
    const n = await r.pairs({ ends, start: 0, end: LENGTH, shape: [], lasting: [least, most], by }, 700);
    let some = await r.pairsOn(n, undefined, 0);
    while (!some.done) some = await r.pairsOn(n, undefined, 0);
    assert.deepEqual([...some.first], within.toSorted((a, b) => way * (a[2] - b[2]) || a[0] - b[0]).slice(0, 1000).flat(), by);
  }
});

test("the first pairs are in order of time, and those asked for by how long they last alone", async () => {
  const r = await open();
  const ends = [end(SWDIO, "edge"), end(SWCLK, "rise")] as const;
  const { n, read } = await readAll(r, ends);
  const told = (await byTheRule(r, ends, 0, LENGTH, [])).pairs.map(([a, b]) => [a, b, b - a]);
  assert.ok(told.length > 1000 && told.length <= 10_000, `${told.length} pairs`);
  assert.deepEqual([...read.first], told.flat());
  const [least, most] = [read.median!, read.longest[2]];
  const m = await r.pairs({ ends, start: 0, end: LENGTH, shape: [], lasting: [least, most] }, 700);
  let some = await r.pairsOn(m, undefined, 0);
  while (!some.done) some = await r.pairsOn(m, undefined, 0);
  const within = told.filter(([, , t]) => t >= least && t < most);
  assert.ok(within.length > 0 && within.length < told.length);
  assert.deepEqual([[...some.first], some.count], [within.flat(), read.count]);
  // How many are shorter than each time, which bars count them by.
  const times = [0, read.shortest[2], least, least + 0.5, most, most + 1];
  assert.deepEqual([...(await r.pairsUnder(n, Float64Array.from(times)))!], times.map((x) => told.filter(([, , t]) => t < Math.floor(x)).length));
});

test("of many pairs the first ten thousand are given, and all are counted", async () => {
  const file = readFileSync(new URL("../fixtures/identify-swd.tickwave", import.meta.url));
  const r = await Opened.open(wasm(), new MemoryBytes(file, "identify-swd.tickwave"));
  const ends = [end(SWCLK, "edge"), end(SWCLK, "edge")] as const;
  const n = await r.pairs({ ends, start: 0, end: r.info.length, shape: [] });
  let read = await r.pairsOn(n);
  while (!read.done) read = await r.pairsOn(n);
  const { ticks } = await r.edges(SWCLK, 0, r.info.length);
  assert.deepEqual([read.count, read.first.length / 3], [ticks.length - 1, 10_000]);
  assert.deepEqual([...read.first.slice(-3)], [ticks[9999], ticks[10_000], ticks[10_000] - ticks[9999]]);
});

test("pairs given up part way go on from there", async () => {
  const r = await open();
  const ends = [end(SWDIO, "edge"), end(SWCLK, "rise")] as const;
  const { read } = await readAll(r, ends);
  const n = await r.pairs({ ends, start: 0, end: LENGTH, shape: [] }, 700);
  const so = await r.pairsOn(n, undefined, 0);
  await assert.rejects(r.pairsOn(n, AbortSignal.abort(), 0), { name: "AbortError" });
  let now = await r.pairsOn(n, undefined, 0);
  assert.ok(so.part < now.part && now.part < 1, `${so.part}, ${now.part}`);
  while (!now.done) now = await r.pairsOn(n, undefined, 0);
  assert.deepEqual(now, read);
});

test("pairs go on, and are counted, as if nothing had been, once the recording was let go of and is asked again", async () => {
  const r = await open();
  const ends = [end(SWDIO, "edge"), end(SWCLK, "rise")] as const;
  const { read } = await readAll(r, ends);
  const n = await r.pairs({ ends, start: 0, end: LENGTH, shape: [] }, 700);
  const times = Float64Array.of(read.shortest[2], read.median!, read.longest[2]);
  const counts = () => Promise.all([r.pairsPast(n, read.median!, read.median!), r.pairsUnder(n, times)]);
  const some = await r.pairsOn(n, undefined, 0);
  const before = await counts();
  r.close();
  assert.equal(r.memory(), 0);
  assert.deepEqual(await counts(), before);
  assert.notEqual(before[0]!.over, 0);
  r.close();
  let now = await r.pairsOn(n, undefined, 0);
  assert.ok(now.part > some.part && !now.done, `${now.part} after ${some.part}`);
  while (!now.done) now = await r.pairsOn(n, undefined, 0);
  assert.deepEqual(now, read);
});

test("a stretch fetches its own blocks and the next one's, and no more", async () => {
  const bytes = new MemoryBytes(NINE, "identify-swd.4k.tickwave");
  const r = await Opened.open(wasm(), bytes, 1024);
  const n = await r.pairs({ ends: [end(SWDIO, "edge"), end(SWCLK, "rise")], start: 0, end: LENGTH, shape: [] }, 700);
  const read = () => bytes.reads.reduce((sum, [from, to]) => sum + to - from, 0);
  const before = read();
  await r.pairsOn(n, undefined, 0);
  const first = read() - before;
  while (!(await r.pairsOn(n, undefined, 0)).done);
  const all = read() - before;
  assert.ok(first > 0 && first < all / 2, `${first} of ${all} bytes`);
});

test("a trimmed channel whose gaps are in pages reads what it needs of them first", async () => {
  // paged-gaps' A rises at 4 j µs and falls 2 µs later, and is not known from 0.5 to 1.5 µs into each
  // odd cycle up to 199 (test/readout.test.ts); kept from 8 to 40 µs, in ns, it has cycles 2 to 9.
  const file = readFileSync(new URL("../fixtures/paged-gaps.tickwave", import.meta.url));
  const r = await Opened.open(wasm(), new MemoryBytes(file, "paged-gaps.tickwave"), 512);
  const shape: ChannelShape[] = [{ channel: 0, by: 1000, keep: [8000, 40_000] }];
  const { read } = await readAll(r, [end(0, "rise"), end(0, "fall")], [0, 1_000_000], shape);
  // An even cycle's rise and fall have no loss between them; an odd one's are either side of one.
  assert.deepEqual([read.count, read.unsure.count], [4, 8]);
  assert.deepEqual([...read.shortest.subarray(0, 3)], [9000, 11_000, 2000]);
});

test("a limit parts the pairs, those at it neither under nor over", async () => {
  const r = await open();
  const { n, read } = await readAll(r, [end(SWCLK, "rise"), end(SWCLK, "fall")]);
  const tb = r.info.timebase;
  assert.equal(formatPair(read.shortest[2], read.unit, tb), "499\u00a0ns");
  const past = async (text: string) => {
    const { under, over } = (await r.pairsPast(n, ...pairLimit(parseTime(text)!, read.unit, tb)))!;
    return [under, over];
  };
  const least = [...read.shortest].filter((_, i) => i % 3 === 2);
  const at = least.filter((t) => t === least[0]).length;
  assert.deepEqual(await past("499 ns"), [0, read.count - at]);
  assert.deepEqual(await past("499.5 ns"), [at, read.count - at]);
  assert.deepEqual(await past("1 s"), [read.count, 0]);
});

test("pairs of a channel that isn't digital are refused, and pairs let go of read no further", async () => {
  const r = await open();
  await assert.rejects(readAll(r, [end(SWCLK, "rise"), end(2, "rise")]), /channel 2/);
  const n = await r.pairs({ ends: [end(SWCLK, "rise"), end(SWDIO, "rise")], start: 0, end: LENGTH, shape: [] });
  r.pairsClose(n);
  await assert.rejects(r.pairsOn(n), /not being read/);
});
