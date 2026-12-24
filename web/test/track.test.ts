// What a row draws while its next tile is on the way: a view that outruns its fetch keeps every
// column drawn, from the tile it has and the coarse base, rather than going blank.

import { test } from "node:test";
import assert from "node:assert/strict";
import { digitalFromEdges, digitalFromLevels, NONE } from "../src/render/columns.ts";
import { EDGES_AT_MOST, Track } from "../src/render/track.ts";
import { MemorySource } from "../src/memory-source.ts";
import { ShapedSource } from "../src/shaped-source.ts";
import type { AnalogChannel, Channel, DigitalChannel, RecordingInfo, Source } from "../src/source.ts";

// A clock edge every 1,000 ticks over 2^24 ticks: overview levels of 4,096 and 65,536 ticks.
const LENGTH = 2 ** 24;
const COLUMNS = 1000;

test("a track asks for its coarsest level when it is made, before any draw asks for a view", () => {
  const asked: number[] = [];
  const source = new MemorySource({ title: "c", timebase: { num: 1e9, den: 1 }, length: LENGTH, channels: [{ kind: "digital", name: "CLK", end: LENGTH, initial: 0, ticks: new Float64Array([10]) }] });
  const overview = source.overview.bind(source);
  source.overview = (c, s, e, maxBucket, signal) => {
    asked.push(maxBucket);
    return overview(c, s, e, maxBucket, signal);
  };
  new Track(source, 0, { kind: "digital", name: "CLK", end: LENGTH }, () => {}, () => {});
  assert.deepEqual(asked, [Infinity]);
});

function clockTrack(): Track {
  const ticks = new Float64Array(Math.floor(LENGTH / 1000) - 1).map((_, i) => (i + 1) * 1000);
  const source = new MemorySource({
    title: "clock",
    timebase: { num: 1e9, den: 1 },
    length: LENGTH,
    channels: [{ kind: "digital", name: "CLK", end: LENGTH, initial: 0, ticks }],
  });
  return new Track(source, 0, { kind: "digital", name: "CLK", end: LENGTH }, () => {}, (e) => assert.fail(String(e)));
}

/** Lets every answer the source owes arrive. */
const arrive = () => new Promise((r) => setTimeout(r, 0));

/** How many of the view's columns no layer draws. */
function blank(track: Track, start: number, end: number): number {
  const g = { x0: start, per: (end - start) / COLUMNS, count: COLUMNS };
  const drawn = new Uint8Array(COLUMNS);
  for (const { tile, start: from, end: to } of track.layers()) {
    if (tile.kind !== "edges" && tile.kind !== "digital-overview") assert.fail(tile.kind);
    const cols = tile.kind === "edges" ? digitalFromEdges(g, tile.data, from, to) : digitalFromLevels(g, tile.data, from, to);
    cols.state.forEach((s, c) => {
      if (s !== NONE) drawn[c] = 1;
    });
  }
  return drawn.filter((d) => d === 0).length;
}

test("zooming in draws the coarser tile until the finer one arrives", async () => {
  const track = clockTrack();
  track.need(0, LENGTH, LENGTH / COLUMNS);
  await arrive();
  assert.equal(track.tile?.kind, "digital-overview");
  // A hundredth of the capture: 168 ticks a column, finer than any overview level.
  const [start, end] = [8_000_000, 8_000_000 + LENGTH / 100];
  track.need(start, end, (end - start) / COLUMNS);
  assert.ok(track.busy);
  assert.equal(blank(track, start, end), 0);
  await arrive();
  assert.equal(track.tile?.kind, "edges");
  assert.equal(blank(track, start, end), 0);
});

test("zooming out draws the base where the tile does not reach", async () => {
  const track = clockTrack();
  const [start, end] = [8_000_000, 8_000_000 + LENGTH / 100];
  track.need(start, end, (end - start) / COLUMNS);
  await arrive();
  assert.equal(track.tile?.kind, "edges");
  // The edges cover three hundredths of the capture. The base is the coarsest level, asked for
  // on the first need.
  track.need(0, LENGTH, LENGTH / COLUMNS);
  assert.ok(track.busy);
  assert.equal(blank(track, 0, LENGTH), 0);
  const base = track.layers().find((l) => l.tile !== track.tile);
  assert.ok(base && base.tile.kind === "digital-overview");
  assert.equal(base.tile.data.bucket, 65536);
  await arrive();
  // The full view's tile covers the channel, and replaces the coarser base.
  assert.equal(track.tile?.kind, "digital-overview");
  assert.deepEqual(
    track.layers().map((l) => l.tile),
    [track.tile],
  );
});

// A burst far denser than the channel's average: EDGES_AT_MOST + 100,000 edges two ticks apart
// from 2^29, in 2^30 ticks whose levels are 2^24 and 2^28 ticks, so the whole view's columns are
// already finer than the finest level.
const BURST = { length: 2 ** 30, at: 2 ** 29, edges: EDGES_AT_MOST + 100_000 };

function burstTrack(): { track: Track; asked: { edges: number; overviews: number[] } } {
  const ticks = new Float64Array(BURST.edges).map((_, i) => BURST.at + 2 * i);
  const source = new MemorySource(
    { title: "burst", timebase: { num: 1e9, den: 1 }, length: BURST.length, channels: [{ kind: "digital", name: "D", end: BURST.length, initial: 0, ticks }] },
    { levels: [2 ** 24, 2 ** 28] },
  );
  const asked = { edges: 0, overviews: [] as number[] };
  const [edges, overview] = [source.edges.bind(source), source.overview.bind(source)];
  source.edges = (...a) => {
    asked.edges++;
    return edges(...a);
  };
  source.overview = (c, s, e, maxBucket, signal) => {
    asked.overviews.push(maxBucket);
    return overview(c, s, e, maxBucket, signal);
  };
  const track = new Track(source, 0, { kind: "digital", name: "D", end: BURST.length }, () => {}, (e) => assert.fail(String(e)));
  return { track, asked };
}

/** Lets the track's read under way, and every read it leads to, land. */
async function landed(track: Track): Promise<void> {
  for (let i = 0; i < 100 && track.busy; i++) await arrive();
  assert.ok(!track.busy);
}

test("a row whose read would hold more edges than it reads at most draws its finest overview level, and reads none", async () => {
  const { track, asked } = burstTrack();
  await arrive();
  track.need(0, BURST.length, BURST.length / COLUMNS);
  await landed(track);
  assert.equal(asked.edges, 0);
  assert.equal(track.tile?.kind, "digital-overview");
  assert.equal(track.tile.data.bucket, 2 ** 24);
  assert.ok(track.settled(0, BURST.length, BURST.length / COLUMNS));
  // The view holds every column: the burst's buckets across the columns they span.
  assert.equal(blank(track, 0, BURST.length), 0);
  // A view less than twice as fine, whose read lies inside that one, asks for nothing more.
  const asks = asked.overviews.length;
  const [start, end] = [0.2 * BURST.length, 0.8 * BURST.length];
  track.need(start, end, (end - start) / COLUMNS);
  assert.ok(!track.busy);
  assert.equal(asked.overviews.length, asks);
});

test("zoomed in until its read holds few enough edges, the row reads them", async () => {
  const { track, asked } = burstTrack();
  await arrive();
  track.need(0, BURST.length, BURST.length / COLUMNS);
  await landed(track);
  // A view of 2^20 ticks in the burst reads three times that: 1,572,864 edges.
  const [start, end] = [BURST.at + 2 ** 20, BURST.at + 2 ** 21];
  track.need(start, end, (end - start) / COLUMNS);
  await landed(track);
  assert.equal(asked.edges, 1);
  assert.equal(track.tile?.kind, "edges");
  assert.equal(track.tile.data.ticks.length, (3 * 2 ** 20) / 2);
});

test("a row moved forgets where its edges were too many, and counts them again", async () => {
  const { track } = burstTrack();
  await arrive();
  track.need(0, BURST.length, BURST.length / COLUMNS);
  await landed(track);
  assert.equal(track.tile?.kind, "digital-overview");
  // Moved a little, the tile moves with it and still covers a view inside what was read: the row
  // reads again rather than taking the tile for what that view wants.
  track.moveBy({ kind: "digital", name: "D", end: BURST.length }, 1000);
  const [start, end] = [0.2 * BURST.length, 0.8 * BURST.length];
  track.need(start, end, (end - start) / COLUMNS);
  assert.ok(track.busy);
});

test("a row whose overview in hand holds too few edges to pass the bound reads its edges without counting them first", async () => {
  const ticks = new Float64Array(Math.floor(LENGTH / 1000) - 1).map((_, i) => (i + 1) * 1000);
  const source = new MemorySource({ title: "clock", timebase: { num: 1e9, den: 1 }, length: LENGTH, channels: [{ kind: "digital", name: "CLK", end: LENGTH, initial: 0, ticks }] });
  let counted = 0;
  const count = source.edgeCount.bind(source);
  source.edgeCount = (...a) => {
    counted++;
    return count(...a);
  };
  const track = new Track(source, 0, { kind: "digital", name: "CLK", end: LENGTH }, () => {}, (e) => assert.fail(String(e)));
  await arrive();
  // A hundredth of the capture, finer than any level: its read holds about 500 edges.
  const [start, end] = [8_000_000, 8_000_000 + LENGTH / 100];
  track.need(start, end, (end - start) / COLUMNS);
  await landed(track);
  assert.equal(track.tile?.kind, "edges");
  assert.equal(counted, 0);
});

test("an analog row's whole range is its coarsest tile's least and greatest, and none before that tile lands", async () => {
  const values = Float64Array.from({ length: 5_000 }, (_, i) => Math.sin(i / 37) * 3);
  [values[77], values[100], values[4_321]] = [-7, NaN, 12];
  const source = new MemorySource(
    { title: "a", timebase: { num: 1e6, den: 1 }, length: 50_000, channels: [{ kind: "analog", name: "A", end: 50_000, unit: "V", first: 0, period: { num: 10, den: 1 }, resolution: null, values }] },
    { levels: [64, 1024], latency: 5 },
  );
  const info = await source.info();
  const track = new Track(source, 0, info.channels[0], () => {}, (e) => assert.fail(String(e)));
  // The base is on its way: no range to show yet.
  assert.equal(track.wholeRange(), null);
  await new Promise((r) => setTimeout(r, 30));
  let [lo, hi] = [Infinity, -Infinity];
  for (const v of values) {
    if (v < lo) lo = v;
    if (v > hi) hi = v;
  }
  assert.deepEqual(track.wholeRange(), { lo, hi });
  assert.equal(lo, -7);
  assert.equal(hi, 12);
});

test("an analog row with no overview has its whole range once a read covers its channel, from its samples, leaving out any that is not a number", async () => {
  const values = Float64Array.from({ length: 5_000 }, (_, i) => Math.cos(i / 41) * 2);
  [values[0], values[3], values[2_500]] = [NaN, -5, 9];
  const source = new MemorySource(
    { title: "a", timebase: { num: 1e6, den: 1 }, length: 50_000, channels: [{ kind: "analog", name: "A", end: 50_000, unit: "V", first: 0, period: { num: 10, den: 1 }, resolution: null, values }] },
    { levels: [] },
  );
  const info = await source.info();
  const track = new Track(source, 0, info.channels[0], () => {}, (e) => assert.fail(String(e)));
  // A view of part of it reads part of it: no range.
  track.need(10_000, 12_000, 2);
  await new Promise((r) => setTimeout(r, 10));
  assert.equal(track.tile?.kind, "samples");
  assert.equal(track.wholeRange(), null);
  // The whole of it.
  track.need(0, 50_000, 50);
  await new Promise((r) => setTimeout(r, 10));
  assert.deepEqual(track.wholeRange(), { lo: -5, hi: 9 });
});

/** A track of `channel`, whose reads `answers` gives, on [2,000, 3,000), its tile and its base in, and
 * what it holds once the channel has moved by 250 ticks with what the moved source answers there. */
async function movedTrack(channel: Channel, per: number, answers: Partial<Source>) {
  const none = async () => null;
  const source = { edges: none, samples: none, overview: none, prefetch: async () => {}, ...answers } as unknown as Source;
  const shaped = new ShapedSource(source, { timebase: { num: 1e9, den: 1 }, length: 10_000, channels: [channel] } as unknown as RecordingInfo);
  const track = new Track(shaped, 0, channel, () => {}, (e) => assert.fail(String(e)));
  track.need(2000, 3000, per);
  await arrive();
  const { kind, start, end } = track.tile!;
  shaped.setOffset(0, 250);
  track.moveBy(shaped.shapedInfo.channels[0], 250);
  // It still covers the view, moved: nothing reads it again.
  assert.ok(track.settled(2250, 3250, per));
  assert.deepEqual([track.tile!.kind, track.tile!.start, track.tile!.end], [kind, start + 250, end + 250]);
  return { tile: track.tile!, layers: track.layers(), shaped };
}

const GAPS = { gaps: [{ from: 2100, to: 2200, level: 1 as const, sourceTicks: [2101, 2201] as const }], start: 1000, sourceStart: 1001 };
const GAPS_MOVED = { gaps: [{ from: 2350, to: 2450, level: 1, sourceTicks: [2101, 2201] }], start: 1250, sourceStart: 1001 };
const LANE: DigitalChannel = { kind: "digital", name: "D", end: 10_000, paged: true };
const BREAKS = { breaks: [{ index: 200, tick: 2400, lost: 3 }], end: 9000 };
const BREAKS_MOVED = { breaks: [{ index: 200, tick: 2400, lost: 3 }], end: 9250 };
const TRACE: AnalogChannel = { kind: "analog", name: "A", unit: "V", end: 10_000, first: 0, period: { num: 10, den: 1 }, count: 900, resolution: null, paged: true };

test("a row's edges moved take their gaps with them, and keep their source's ticks", async () => {
  const answer = { level: 0 as const, ticks: Float64Array.of(2250, 2300), sourceTicks: Float64Array.of(2251, 2301), listed: GAPS };
  const { tile, shaped } = await movedTrack(LANE, 1, { edges: async () => answer });
  assert.deepEqual(tile.data, { level: 0, ticks: Float64Array.of(2500, 2550), sourceTicks: Float64Array.of(2251, 2301), listed: GAPS_MOVED });
  assert.deepEqual(tile.data, await shaped.edges(0, tile.start, tile.end));
});

test("a digital row's buckets moved take their gaps with them, the coarse ones under them too", async () => {
  const answer = { kind: "digital" as const, bucket: 16, start: 0, density: new Uint8Array(625), duty: new Uint8Array(625), listed: GAPS };
  const { tile, layers, shaped } = await movedTrack(LANE, 16, { overview: async () => answer });
  assert.deepEqual(tile.data, { ...answer, start: 250, listed: GAPS_MOVED });
  assert.deepEqual(tile.data, await shaped.overview(0, tile.start, tile.end, 16));
  for (const l of layers) assert.deepEqual(l.tile.data.listed, GAPS_MOVED);
});

test("an analog row's samples and buckets moved keep their breaks, in the source's ticks, and move where its data ends", async () => {
  const values = new Float64Array(900);
  const one = await movedTrack(TRACE, 1, { samples: async () => ({ first: 0, values, listed: BREAKS }) });
  assert.deepEqual(one.tile.data, { first: 0, values, listed: BREAKS_MOVED });
  assert.deepEqual(one.tile.data, await one.shaped.samples(0, one.tile.start, one.tile.end));
  const answer = { kind: "analog" as const, bucket: 640, start: 0, min: new Float64Array(16), max: new Float64Array(16), listed: BREAKS };
  const two = await movedTrack(TRACE, 640, { overview: async () => answer });
  assert.deepEqual(two.tile.data, { ...answer, start: 250, listed: BREAKS_MOVED });
  assert.deepEqual(two.tile.data, await two.shaped.overview(0, two.tile.start, two.tile.end, 640));
});

test("a row that lists nothing moves as it did, with nothing listed", async () => {
  const { tile } = await movedTrack({ ...LANE, paged: undefined }, 1, { edges: async () => ({ level: 1 as const, ticks: Float64Array.of(2250) }) });
  assert.deepEqual(tile.data, { level: 1, ticks: Float64Array.of(2500) });
  // Samples are the same object, which what is worked out from them is kept by.
  const answer = { first: 0, values: new Float64Array(900) };
  const samples = await movedTrack({ ...TRACE, paged: undefined }, 1, { samples: async () => answer });
  assert.equal(samples.tile.data, answer);
});
