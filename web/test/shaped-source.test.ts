// The convert flow's preview of a move: each channel's data at its tick plus its offset, read from the
// recording as converted. testdata/view/shaped.json holds the reads of its recording moved, which the
// Rust view core's tests read too; the cases after it are the web's source's own.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { MemorySource, type MemoryRecording } from "../src/memory-source.ts";
import { cyclesOf, ONE, type CyclesAsk } from "../src/readouts.ts";
import { ShapedSource, shaped } from "../src/shaped-source.ts";
import { ALIKE } from "../src/two-clocks.ts";
import { channelStart, type DigitalChannel, type RecordingInfo, type Source } from "../src/source.ts";
import { periodsOf } from "./sorted-periods.ts";
import { ratio, runTable, statsRow } from "./tables.ts";

interface Spec {
  timebase: [number, number];
  length: number;
  channels: (
    | { kind: "digital"; name: string; end: number; initial: 0 | 1; ticks: number[] }
    | { kind: "analog"; name: string; end: number; unit: string; first: number; period: [number, number]; values: number[] }
  )[];
}

const spec = (JSON.parse(readFileSync(new URL("../../testdata/view/shaped.json", import.meta.url), "utf8")) as { recording: Spec }).recording;

/** shaped.json's recording, as a MemorySource takes it. */
const rec: MemoryRecording = {
  title: "",
  timebase: ratio(spec.timebase),
  length: spec.length,
  channels: spec.channels.map((c) =>
    c.kind === "digital"
      ? { kind: "digital" as const, name: c.name, end: c.end, initial: c.initial, ticks: Float64Array.from(c.ticks) }
      : { kind: "analog" as const, name: c.name, end: c.end, unit: c.unit, first: c.first, period: ratio(c.period), resolution: null, values: Float64Array.from(c.values) },
  ),
};

async function moved(offsets: number[]): Promise<{ s: ShapedSource; info: RecordingInfo }> {
  const inner = new MemorySource(rec, { levels: [16, 64] });
  const s = new ShapedSource(inner, await inner.info());
  offsets.forEach((d, i) => s.setOffset(i, d));
  return { s, info: await s.info() };
}

runTable("shaped", {
  info: async (a) => {
    const { info } = await moved(a.offsets);
    return { length: info.length, channels: info.channels.map((c) => ({ start: channelStart(c), end: c.end })) };
  },
  edges: async (a) => {
    const e = await (await moved(a.offsets)).s.edges(a.channel, a.from, a.to);
    return { level: e.level, ticks: [...e.ticks] };
  },
  edge_count: async (a) => (await moved(a.offsets)).s.edgeCount(a.channel, a.from, a.to),
  periods: async (a) => statsRow(await periodsOf((await moved(a.offsets)).s, a.channel, a.from, a.to)),
  samples: async (a) => {
    const got = await (await moved(a.offsets)).s.samples(a.channel, a.from, a.to);
    return { first: got.first, values: [...got.values] };
  },
  overview_start: async (a) => (await (await moved(a.offsets)).s.overview(a.channel, a.from, a.to, a.max_bucket))?.start,
});

test("an offset is a whole number of ticks", async () => {
  const { s } = await moved([0, 0]);
  assert.throws(() => s.setOffset(0, 1.5), /whole number of ticks/);
});

test("a moved channel's cycles are asked of the source, where it measures them, over the span in its own ticks", async () => {
  class Measuring extends MemorySource {
    asked: [number, CyclesAsk][] = [];
    async cycles(channel: number, ask: CyclesAsk) {
      this.asked.push([channel, ask]);
      const e = await this.edges(channel, ask.start, ask.closing);
      return cyclesOf({ level: e.level, ticks: e.ticks, gapEnds: [], m: ONE }, ask.from, ask.end);
    }
  }
  const inner = new Measuring(rec, { levels: [16, 64] });
  const shaped = new ShapedSource(inner, await inner.info());
  shaped.setOffset(0, 50);
  assert.equal((await shaped.cycles(0, { from: "fall", start: 100, end: 1_040, closing: 1_050 })).periods?.sourceMedian, 200);
  assert.deepEqual(inner.asked, [[0, { from: "fall", start: 50, end: 990, closing: 1_000 }]]);
});

test("a digital channel moved takes its gaps with it: the ticks it lost are its own", () => {
  const info: RecordingInfo = {
    title: "",
    timebase: { num: 1e9, den: 1 },
    length: 1_000,
    channels: [
      { kind: "digital", name: "CLK", end: 1_000, start: 0, gaps: [{ from: 300, to: 400, level: 1 }] },
      { kind: "digital", name: "DATA", end: 1_000, start: 0, gaps: [{ from: 300, to: 400, level: 0 }] },
    ],
  };
  const out = shaped(info, [-150, 0].map((align) => ({ align, stretch: ALIKE })));
  const gaps = out.channels.map((c) => (c.kind === "digital" ? c.gaps : null));
  assert.deepEqual(gaps, [[{ from: 150, to: 250, level: 1 }], [{ from: 300, to: 400, level: 0 }]]);
});

test("a moved channel's periods, where its source works out none, end their run at its gaps", async () => {
  // Rising every 10 ticks from 0 to 190, then not known from 200 to 300 and high after, so 305
  // falls and 310 to 400 rise: 19 periods before the gap and 9 after, each 10 ticks, in two runs,
  // moved 50 later. Joined, 305 would rise.
  const before = Array.from({ length: 20 }, (_, k) => [10 * k, 10 * k + 5]).flat();
  const after = Array.from({ length: 10 }, (_, j) => [305 + 10 * j, 310 + 10 * j]).flat();
  const length = 500;
  const inner = new MemorySource({ title: "", timebase: { num: 1e9, den: 1 }, length, channels: [{ kind: "digital", name: "A", end: length, initial: 0, ticks: Float64Array.from([...before, ...after]) }] });
  assert.equal((inner as Source).cycles, undefined);
  const info = await inner.info();
  const gaps = [{ from: 200, to: 300, level: 1 as const }];
  const s = new ShapedSource(inner, { ...info, channels: [{ ...(info.channels[0] as DigitalChannel), gaps }] });
  s.setOffset(0, 50);
  assert.deepEqual(await periodsOf(s, 0, 0, length + 50), { count: 28, sourceMedian: 10, sourceMin: 10, sourceMax: 10, used: 28, runs: 2, sourceSpan: 280 });
  // From inside the gap: the 9 after it alone.
  assert.deepEqual(await periodsOf(s, 0, 300, length + 50), { count: 9, sourceMedian: 10, sourceMin: 10, sourceMax: 10, used: 9, runs: 1, sourceSpan: 90 });
});
