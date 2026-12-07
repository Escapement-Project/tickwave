// The convert flow's preview of a move: each channel's data at its tick plus its offset, read from the
// recording as converted.

import { test } from "node:test";
import assert from "node:assert/strict";
import { MemorySource } from "../src/memory-source.ts";
import { periodStats } from "../src/readouts.ts";
import { ShapedSource, shaped } from "../src/shaped-source.ts";
import { channelStart, type DigitalChannel, type RecordingInfo, type Source } from "../src/source.ts";

const rec = {
  title: "",
  timebase: { num: 1e9, den: 1 },
  length: 1_000,
  channels: [
    { kind: "digital" as const, name: "CLK", end: 1_000, initial: 0 as const, ticks: Float64Array.from([100, 200, 300, 400]) },
    { kind: "analog" as const, name: "V", end: 1_000, unit: "V", first: 0, period: { num: 10, den: 1 }, resolution: null, values: Float64Array.from({ length: 100 }, (_, i) => i) },
  ],
};

async function moved(offsets: number[]): Promise<{ s: ShapedSource; info: RecordingInfo }> {
  const inner = new MemorySource(rec, { levels: [16, 64] });
  const s = new ShapedSource(inner, await inner.info());
  offsets.forEach((d, i) => s.setOffset(i, d));
  return { s, info: await s.info() };
}

test("a channel moved later: its edges and its data's start move with it, and the length reaches its end", async () => {
  const { s, info } = await moved([50, 0]);
  assert.deepEqual(info.channels[0], { kind: "digital", name: "CLK", end: 1_050, start: 50 });
  assert.equal(info.length, 1_050);
  assert.deepEqual([...(await s.edges(0, 0, 400)).ticks], [150, 250, 350]);
  const e = await s.edges(0, 260, 1_050);
  // Moved, CLK rises at 150 and falls at 250: low at 260.
  assert.deepEqual([e.level, [...e.ticks]], [0, [350, 450]]);
  // The other channel stays where it was.
  assert.equal((await s.samples(1, 0, 30)).first, 0);
});

test("a channel moved earlier reaches before the capture's start, and its overview's buckets move with it", async () => {
  const { s, info } = await moved([0, -25]);
  const v = info.channels[1];
  // Its samples keep their own ticks; the source's tick 0 moves to -25.
  assert.equal(v.kind === "analog" && v.first, 0);
  assert.equal(channelStart(v), -25);
  assert.equal(v.end, 975);
  // Samples 0 and 1 sit at -25 and -15: a read from -30 to -10 takes both, by index.
  const got = await s.samples(1, -30, -10);
  assert.deepEqual([got.first, [...got.values]], [0, [0, 1]]);
  const ov = await s.overview(1, -25, 975, 64);
  assert.equal(ov?.start, -25);
  assert.throws(() => s.setOffset(0, 1.5), /whole number of ticks/);
});

test("a moved channel's periods are its source's over the span moved back, asked of the source where it measures them", async () => {
  const { s } = await moved([50, 0]);
  // Moved, CLK rises at 150 and 350: one period of 200. From 160 only the rise at 350.
  assert.deepEqual(await s.periods(0, 0, 1_050), { count: 1, median: 200, min: 200, max: 200, used: 1, runs: 1, span: 200 });
  assert.equal(await s.periods(0, 160, 1_050), null);
  // A source that measures them is asked over the span in its own ticks.
  class Measuring extends MemorySource {
    asked: [number, number, number][] = [];
    async periods(channel: number, start: number, end: number) {
      this.asked.push([channel, start, end]);
      const e = await this.edges(channel, start, end);
      return periodStats(e.level, e.ticks, []);
    }
  }
  const inner = new Measuring(rec, { levels: [16, 64] });
  const shaped = new ShapedSource(inner, await inner.info());
  shaped.setOffset(0, 50);
  assert.equal((await shaped.periods(0, 100, 1_050))?.median, 200);
  assert.deepEqual(inner.asked, [[0, 50, 1_000]]);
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
  const out = shaped(info, [-150, 0]);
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
  assert.equal((inner as Source).periods, undefined);
  const info = await inner.info();
  const gaps = [{ from: 200, to: 300, level: 1 as const }];
  const s = new ShapedSource(inner, { ...info, channels: [{ ...(info.channels[0] as DigitalChannel), gaps }] });
  s.setOffset(0, 50);
  assert.deepEqual(await s.periods(0, 0, length + 50), { count: 28, median: 10, min: 10, max: 10, used: 28, runs: 2, span: 280 });
  // From inside the gap: the 9 after it alone.
  assert.deepEqual(await s.periods(0, 300, length + 50), { count: 9, median: 10, min: 10, max: 10, used: 9, runs: 1, span: 90 });
});
