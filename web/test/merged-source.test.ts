// The merge's preview: several recordings on one axis at the least common multiple of their tick
// rates, or the fastest where that has a term past 2^53, each input's ticks mapped by its ratio
// plus its alignment. Expected values are worked by hand; testdata/import/merge.json's cases, which
// import's tests hold the merge to as well, are too.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { MemorySource } from "../src/memory-source.ts";
import { mergeAxis, MergedSource, mergedTimebase, type MergeInput } from "../src/merged-source.ts";
import { channelSampleTick, channelStart, readingStep, sourceEdges, type Channel, type DigitalChannel, type RecordingInfo, type Source, type SourceHeader } from "../src/source.ts";
import { openTickwave } from "../scripts/node-wasm.ts";
import { formatInterval, periodStats } from "../src/readouts.ts";
import { periodsOf } from "./sorted-periods.ts";

/** An analyser at 500 MHz: CLK rises at 100 and falls at 200, its ticks. */
const analyser = {
  title: "analyser",
  timebase: { num: 500_000_000, den: 1 },
  length: 1_000,
  channels: [{ kind: "digital" as const, name: "CLK", end: 1_000, initial: 0 as const, ticks: Float64Array.from([100, 200]) }],
};

/** A probe at 96 MHz: its own CLK, and a current sampled every 3/2 of its ticks. */
const probe = {
  title: "probe",
  timebase: { num: 96_000_000, den: 1 },
  length: 300,
  channels: [
    { kind: "digital" as const, name: "CLK", end: 300, initial: 1 as const, ticks: Float64Array.from([10, 20, 30]) },
    { kind: "analog" as const, name: "I", end: 300, unit: "A", first: 0, period: { num: 3, den: 2 }, resolution: null, values: Float64Array.from({ length: 200 }, (_, i) => i) },
  ],
};

async function input(rec: typeof analyser | typeof probe, stem: string, sources?: SourceHeader[]) {
  const source = new MemorySource(rec, { levels: [16, 64] });
  const info: RecordingInfo = { ...(await source.info()), ...(sources && { sources }) };
  return { source, info, stem };
}

test("the axis ticks at the least common multiple of the rates", () => {
  // 500 MHz = 2^8 · 5^9, 96 MHz = 2^11 · 3 · 5^6: the multiple is 2^11 · 3 · 5^9 = 12 GHz.
  assert.deepEqual(mergedTimebase([{ num: 500e6, den: 1 }, { num: 96e6, den: 1 }]), { num: 12e9, den: 1 });
  // Rates with denominators: 3/2 and 5/4 ticks a second have 15/2 as their least common multiple.
  assert.deepEqual(mergedTimebase([{ num: 3, den: 2 }, { num: 5, den: 4 }]), { num: 15, den: 2 });
  // Unreduced terms reduce first: 6/4 is 3/2.
  assert.deepEqual(mergedTimebase([{ num: 6, den: 4 }]), { num: 3, den: 2 });
  assert.throws(() => mergedTimebase([{ num: 2 ** 52 + 1, den: 1 }, { num: 2 ** 52 - 1, den: 1 }]), /no common rate/);
});

test("each input's ticks scale by its ratio, and a later input's clashing name takes its stem", async () => {
  const s = new MergedSource([await input(analyser, "analyser"), await input(probe, "probe")]);
  // 12 GHz over 500 MHz is 24; over 96 MHz, 125.
  assert.deepEqual(s.ratios, [
    { num: 24, den: 1 },
    { num: 125, den: 1 },
  ]);
  const info = s.mergedInfo;
  assert.deepEqual(info.timebase, { num: 12e9, den: 1 });
  assert.deepEqual(
    info.channels.map((c) => [c.name, c.source]),
    [
      ["CLK", 0],
      ["probe/CLK", 1],
      ["I", 1],
    ],
  );
  // The analyser's 1,000 ticks are 24,000; the probe's 300 are 37,500, the longer.
  assert.equal(info.length, 37_500);
  assert.deepEqual([...(await s.edges(0, 0, 24_000)).ticks], [2_400, 4_800]);
  assert.deepEqual([...(await s.edges(1, 0, 37_500)).ticks], [1_250, 2_500, 3_750]);
  // The current keeps its period of 3/2 of its own ticks, each 125 merged ones: sample 1's place,
  // source tick 1.5, lies at merged tick 187.5, so 187 (FORMAT.md, "Times": the place maps, not
  // the whole tick before it).
  const i = info.channels[2];
  assert.ok(i.kind === "analog");
  assert.deepEqual([i.period, i.map?.m], [
    { num: 3, den: 2 },
    { num: 125, den: 1 },
  ]);
  assert.deepEqual([1, 2, 199].map((k) => channelSampleTick(i, k)), [187, 375, 37_312]);
});

test("a merge that closes closes its inputs, those that can", async () => {
  const [one, two] = [await input(analyser, "analyser"), await input(probe, "probe")];
  let closed = 0;
  const s = new MergedSource([one, { ...two, source: Object.assign(two.source, { close: () => void closed++ }) }]);
  s.close();
  assert.equal(closed, 1);
});

test("the level at a span's start counts the edges of the input tick it starts inside", async () => {
  const s = new MergedSource([await input(analyser, "analyser"), await input(probe, "probe")]);
  const info = s.mergedInfo;
  assert.deepEqual(
    info.channels.map((c) => [channelStart(c), c.end]),
    [
      [0, 24_000],
      [0, 37_500],
      [0, 37_500],
    ],
  );
  // The probe's CLK starts high, falls at 1,250 and rises at 2,500: low just before 2,500.
  const e = await s.edges(1, 2_500, 5_000);
  assert.deepEqual([e.level, [...e.ticks]], [0, [2_500, 3_750]]);
  // From 2,501, inside the input tick whose rise lands at 2,500: the rise is behind, so high.
  const after = await s.edges(1, 2_501, 5_000);
  assert.deepEqual([after.level, [...after.ticks]], [1, [3_750]]);
  // Its overview's buckets: 16 input ticks are 2,000 merged ones.
  const ov = await s.overview(1, 0, 37_500, 2_000);
  assert.deepEqual([ov?.bucket, ov?.start], [2_000, 0]);
});

test("sources join the list, restated in merged ticks", async () => {
  const header = (rate: number, origin = 0, align?: number): SourceHeader => ({ format: "vcd", files: [], timebase: [rate, 1], origin, ...(align !== undefined && { align }) });
  // The probe's input is itself merged at its own rate: its source sits 3 of its ticks in, moved 2.
  const s = new MergedSource([await input(analyser, "analyser", [header(500e6)]), await input(probe, "probe", [header(96e6, 3, 2)])]);
  assert.deepEqual(
    s.mergedInfo.sources?.map((x) => [x.timebase, x.origin, x.align]),
    [
      [[500e6, 1], 0, undefined],
      [[96e6, 1], 375, 250],
    ],
  );
});

test("a reading keeps to its sources' ticks, never the merged one", async () => {
  const header = (rate: number): SourceHeader => ({ format: "vcd", files: [], timebase: [rate, 1], origin: 0 });
  const s = new MergedSource([await input(analyser, "analyser", [header(500e6)]), await input(probe, "probe", [header(96e6)])]);
  const info = s.mergedInfo;
  // One channel: its source's m. Both sources: the coarser. None: the finer.
  const [a, p] = [
    { num: 24, den: 1 },
    { num: 125, den: 1 },
  ];
  assert.deepEqual([readingStep(info, [0]), readingStep(info, [1]), readingStep(info, [0, 2]), readingStep(info)], [a, p, p, a]);
  // 2,400 ticks at 12 GHz are 200 ns. The merged tick is 83 ps, but the analyser's is 2 ns.
  assert.equal(formatInterval(2_400, info.timebase), "200.00\u00a0ns");
  assert.equal(formatInterval(2_400, info.timebase, a), "200\u00a0ns");
  // A recording of one source reads at its own tick.
  assert.deepEqual(readingStep(analyser as unknown as RecordingInfo, [0]), { num: 1, den: 1 });
});

test("rates whose multiple is past 2^53 merge at the fastest, a slower input's tick a ratio of its", async () => {
  // 3^33 and 2^52 ticks a second: their multiple has a term past 2^53, so the axis ticks at 3^33,
  // and each of the 2^52 input's ticks is 3^33 / 2^52 of its, about 1.234.
  const fast = { title: "fast", timebase: { num: 3 ** 33, den: 1 }, length: 200, channels: [{ kind: "digital" as const, name: "F", end: 200, initial: 0 as const, ticks: Float64Array.from([5]) }] };
  const slow = { title: "slow", timebase: { num: 2 ** 52, den: 1 }, length: 200, channels: [{ kind: "digital" as const, name: "S", end: 200, initial: 0 as const, ticks: Float64Array.from([10, 100]) }] };
  const sources = [new MemorySource(fast), new MemorySource(slow)];
  const s = new MergedSource(await Promise.all(sources.map(async (source, k) => ({ source, info: await source.info(), stem: ["fast", "slow"][k] }))));
  assert.deepEqual(s.mergedInfo.timebase, { num: 3 ** 33, den: 1 });
  assert.deepEqual(s.ratios[1], { num: 3 ** 33, den: 2 ** 52 });
  // floor(10 × 1.2343...) and floor(100 × 1.2343...); its end, floor(200 × 1.2343...).
  assert.deepEqual([...(await s.edges(1, 0, 1_000)).ticks], [12, 123]);
  assert.equal(s.mergedInfo.channels[1].end, 246);
  // From merged tick 13 the edge at 12 is behind: the level is high.
  const e = await s.edges(1, 13, 1_000);
  assert.deepEqual([e.level, [...e.ticks]], [1, [123]]);
  // Its buckets are no whole number of merged ticks: none.
  assert.equal(await s.overview(1, 0, 246, 1_000), null);
});

test("a merge whose length passes 2^53 at the multiple of the rates merges at the fastest", async () => {
  // 24 MHz and a tick of 1 fs, their multiple 3 PHz: 2^53 of its ticks are 3.002 s.
  const wire = async (rate: number, end: number, stem: string, sources?: SourceHeader[]) => {
    const source = new MemorySource({ title: stem, timebase: { num: rate, den: 1 }, length: end, channels: [{ kind: "digital" as const, name: stem, end, initial: 0 as const, ticks: Float64Array.from([24]) }] });
    return { source, info: { ...(await source.info()), ...(sources && { sources }) }, stem };
  };
  const simulated = await wire(1e15, 5_000_000_000, "simulated");
  const s = new MergedSource([await wire(24e6, 24e6 * 5, "capture"), simulated]);
  assert.deepEqual(s.mergedInfo.timebase, { num: 1e15, den: 1 });
  assert.equal(s.mergedInfo.length, 5e15);
  // 24 ticks of 24 MHz are a microsecond.
  assert.deepEqual([...(await s.edges(0, 0, 5e15)).ticks], [1e9]);
  // 3 s of it fit, and an origin past 2^53 doesn't.
  const [short, late] = [await wire(24e6, 24e6 * 3, "short"), await wire(24e6, 24, "late", [{ origin: 24e6 * 4 } as SourceHeader])];
  assert.deepEqual(mergeAxis([short.info, simulated.info]), { num: 3e15, den: 1 });
  assert.deepEqual(mergeAxis([late.info, simulated.info]), { num: 1e15, den: 1 });
});

test("a merge counts a span's edges from its input's count, and gives its periods, which are in its source's ticks", async () => {
  /** A clock with jitter, `n` edges 5 ticks apart. */
  const clockInput = async (rate: number, stem: string, n: number) => {
    const ticks = Float64Array.from({ length: n }, (_, i) => 5 * i + (i % 7 === 3 ? 1 : 0) + 3);
    const length = 5 * n + 100;
    const source = new MemorySource({ title: stem, timebase: { num: rate, den: 1 }, length, channels: [{ kind: "digital", name: stem, end: length, initial: 0, ticks }] });
    return { source, info: await source.info(), stem };
  };
  // At the multiple, 12 GHz: 24 merged ticks to each of a 500 MHz input's. At 3^33 and 2^52 ticks
  // a second, the slower input's tick is about 1.234 merged ticks.
  for (const rates of [
    [500e6, 96e6],
    [3 ** 33, 2 ** 52],
  ]) {
    const inputs = [await clockInput(rates[0], "A", 4_000), await clockInput(rates[1], "B", 4_000)];
    const s = new MergedSource(inputs);
    let seed = 3;
    const next = () => (seed = (seed * 1103515245 + 12345) % 2 ** 31) / 2 ** 31;
    for (const [c, input] of inputs.entries()) {
      const mc = s.mergedInfo.channels[c];
      assert.ok(mc.kind === "digital");
      const all = (await input.source.edges(0, 0, input.info.length)).ticks;
      const { num, den } = s.ratios[c];
      for (let i = 0; i < 40; i++) {
        const from: number = Math.floor(next() * mc.end);
        const to: number = from + Math.floor(next() * (mc.end - from));
        // A span between whole ticks holds the edges of the whole ticks inside it.
        for (const [a, b] of [
          [from, to],
          [from + 0.5, to + 0.5],
        ]) {
          const at = `${rates} channel ${c} [${a}, ${b})`;
          // The input's own edges whose merged ticks the span holds, their level by their count.
          const on = Array.from(all, (t) => Number((BigInt(t) * BigInt(num)) / BigInt(den)));
          const first = on.filter((t) => t < a).length;
          const ticks = all.filter((_, k) => on[k] >= a && on[k] < b);
          const own = { level: (first & 1) as 0 | 1, ticks, gapEnds: [], m: s.ratios[c] };
          assert.equal(await s.edgeCount(c, a, b), ticks.length, at);
          assert.deepEqual(await periodsOf(s, c, a, b), periodStats(own), at);
          // And the merged channel's edges work back to the same.
          const read = await sourceEdges(s, c, mc, Math.ceil(a), Math.ceil(b));
          assert.deepEqual({ ...read, ticks: Array.from(read.ticks) }, { ...own, ticks: Array.from(ticks) }, at);
        }
      }
    }
  }
});

test("a merged channel's periods end their run at its input's gaps, the level from a gap's end", async () => {
  // A at 500 MHz, so 24 merged ticks a tick at 12 GHz: rising every 10 ticks from 0 to 190, then
  // not known from 200 to 300 and high after, so 305 falls and 310 to 400 rise. 19 periods before
  // the gap and 9 after, each 10 of A's ticks, in two runs. Joined, 305 would rise.
  const before = Array.from({ length: 20 }, (_, k) => [10 * k, 10 * k + 5]).flat();
  const after = Array.from({ length: 10 }, (_, j) => [305 + 10 * j, 310 + 10 * j]).flat();
  const ticks = Float64Array.from([...before, ...after]);
  const length = 500;
  const memory = new MemorySource({ title: "A", timebase: { num: 500e6, den: 1 }, length, channels: [{ kind: "digital", name: "A", end: length, initial: 0, ticks }] });
  const info = await memory.info();
  const gaps = [{ from: 200, to: 300, level: 1 as const }];
  const withGap: RecordingInfo = { ...info, channels: [{ ...(info.channels[0] as DigitalChannel), gaps }] };
  const other = new MemorySource({ title: "B", timebase: { num: 96e6, den: 1 }, length: 10, channels: [{ kind: "digital", name: "B", end: 10, initial: 0, ticks: Float64Array.from([1, 2]) }] });
  const s = new MergedSource([
    { source: memory, info: withGap, stem: "A" },
    { source: other, info: await other.info(), stem: "B" },
  ]);
  const q = 24;
  assert.deepEqual(await periodsOf(s, 0, 0, length * q), { count: 28, sourceMedian: 10, sourceMin: 10, sourceMax: 10, used: 28, runs: 2, sourceSpan: 280 });
  // The merged channel states the gap, scaled, and its edges with that gap's end give the same.
  const mc = s.mergedInfo.channels[0];
  assert.deepEqual(mc.kind === "digital" && mc.gaps, [{ from: 200 * q, to: 300 * q, level: 1 }]);
  assert.deepEqual(await periodsOf(s, 0, 0, length * q), periodStats(await sourceEdges(s, 0, mc, 0, length * q)));
});

test("a merged channel's periods, where its input works out none, end their run at its gaps", async () => {
  // As above, with an input that gives its edges alone.
  const before = Array.from({ length: 20 }, (_, k) => [10 * k, 10 * k + 5]).flat();
  const after = Array.from({ length: 10 }, (_, j) => [305 + 10 * j, 310 + 10 * j]).flat();
  const length = 500;
  const memory = new MemorySource({ title: "A", timebase: { num: 500e6, den: 1 }, length, channels: [{ kind: "digital", name: "A", end: length, initial: 0, ticks: Float64Array.from([...before, ...after]) }] });
  const plain: Source = {
    info: () => memory.info(),
    edges: (c, s, e, signal) => memory.edges(c, s, e, signal),
    overview: (c, s, e, b, signal) => memory.overview(c, s, e, b, signal),
    samples: (c, s, e, signal) => memory.samples(c, s, e, signal),
    prefetch: async () => {},
  };
  const info = await memory.info();
  const gaps = [{ from: 200, to: 300, level: 1 as const }];
  const withGap: RecordingInfo = { ...info, channels: [{ ...(info.channels[0] as DigitalChannel), gaps }] };
  const other = new MemorySource({ title: "B", timebase: { num: 96e6, den: 1 }, length: 10, channels: [{ kind: "digital", name: "B", end: 10, initial: 0, ticks: Float64Array.from([1, 2]) }] });
  const s = new MergedSource([
    { source: plain, info: withGap, stem: "A" },
    { source: other, info: await other.info(), stem: "B" },
  ]);
  const q = 24;
  assert.deepEqual(await periodsOf(s, 0, 0, length * q), { count: 28, sourceMedian: 10, sourceMin: 10, sourceMax: 10, used: 28, runs: 2, sourceSpan: 280 });
});

test("a merged channel's periods start where its input channel's level is first known", async () => {
  // leading-gap.tickwave's A, merged alone: unknown until 300 µs and high there, falling at 400,
  // 410 and 420 µs and rising at 405 and 415 µs. From the start, one period by 422 µs: read from
  // 0, the level there would be the one before the gap, and 400 µs would rise.
  const l = await openTickwave("fixtures/leading-gap.tickwave");
  const source: Source = {
    info: async () => l.info,
    edges: (c, s, e, signal) => l.edges(c, s, e, signal),
    edgeCount: (c, s, e, signal) => l.edgeCount(c, s, e, signal),
    overview: (c, s, e, b, signal) => l.overview(c, s, e, b, signal),
    samples: (c, s, e, signal) => l.samples(c, s, e, signal),
    prefetch: async () => {},
  };
  const s = new MergedSource([{ source, info: l.info, stem: "leading-gap" }]);
  assert.deepEqual(s.ratios, [{ num: 1, den: 1 }]);
  assert.equal(await periodsOf(s, 0, 0, 412_000), null);
  assert.equal((await periodsOf(s, 0, 0, 422_000))?.count, 1);
});

/** An input as testdata/import/merge.json gives it. */
interface TableInput {
  stem: string;
  timebase: [number, number];
  length: number;
  channels: { name: string; kind: "digital" | "analog" | "derived"; unit?: string; operands?: string[]; source?: number; end?: number }[];
  sources?: { timebase: [number, number]; origin: number; align: number | null }[];
}

interface Axis {
  timebase: [number, number];
  ratios: [number, number][];
  length: number;
  channels: [string, number][];
  sources: [[number, number], number, number | null][];
  derived: [string, string[]][];
}

/** The input a merge.json row describes, as the page has it once the recording is open. */
async function tableInput(i: TableInput): Promise<MergeInput> {
  const timebase = { num: i.timebase[0], den: i.timebase[1] };
  const source = new MemorySource({
    title: i.stem,
    timebase,
    length: i.length,
    channels: i.channels.map((c) => {
      const end = c.end ?? i.length;
      if (c.kind === "digital") return { kind: "digital", name: c.name, end, initial: 0, ticks: Float64Array.of(1) };
      return { kind: "analog", name: c.name, end, unit: c.unit ?? "", first: 0, period: { num: 1, den: 1 }, resolution: null, values: new Float64Array(end) };
    }),
  });
  const opened = await source.info();
  const channels = opened.channels.map((c, k): Channel => {
    const row = i.channels[k];
    const derived = row.kind === "derived" && c.kind === "analog" ? { derived: { op: "multiply", operands: row.operands ?? [] } } : {};
    return { ...c, source: row.source ?? 0, ...derived };
  });
  const sources: SourceHeader[] = (i.sources ?? [{ timebase: i.timebase, origin: 0, align: null }]).map((s) => ({ format: "table", files: [], timebase: s.timebase, origin: s.origin, ...(s.align !== null && { align: s.align }) }));
  return { source, info: { ...opened, channels, sources }, stem: i.stem };
}

const byName = <T extends [string, unknown]>(rows: T[]): T[] => [...rows].sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));

const mergeCases = (JSON.parse(readFileSync(new URL("../../testdata/import/merge.json", import.meta.url), "utf8")) as { cases: { name: string; inputs: TableInput[]; expect: Axis }[] }).cases;

for (const c of mergeCases) {
  test(`the preview puts merge.json's inputs on the merge's axis: ${c.name}`, async () => {
    const s = new MergedSource(await Promise.all(c.inputs.map(tableInput)));
    const info = s.mergedInfo;
    const got: Axis = {
      timebase: [info.timebase.num, info.timebase.den],
      ratios: s.ratios.map((r) => [r.num, r.den]),
      length: info.length,
      channels: byName(info.channels.map((ch, k): [string, number] => [ch.name, s.origin(k).input])),
      sources: (info.sources ?? []).map((x) => [[x.timebase[0], x.timebase[1]], x.origin, x.align ?? null]),
      derived: byName(info.channels.flatMap((ch): [string, string[]][] => (ch.kind === "analog" && ch.derived ? [[ch.name, [...ch.derived.operands]]] : []))),
    };
    assert.deepEqual(got, { ...c.expect, channels: byName(c.expect.channels), derived: byName(c.expect.derived) });
  });
}
