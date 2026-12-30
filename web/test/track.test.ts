// What a row draws while its next tile is on the way: a view that outruns its fetch keeps every
// column drawn, from the tile it has and the coarse base, rather than going blank.

import { test } from "node:test";
import assert from "node:assert/strict";
import { digitalFromEdges, digitalFromLevels, NONE } from "../src/render/columns.ts";
import { drawn } from "./overlay-fixture.ts";
import { counts } from "../src/render/shade.ts";
import { EDGES_AT_MOST, shareOf, TOGETHER_AT_MOST, Track, type Want } from "../src/render/track.ts";
import { MemorySource } from "../src/memory-source.ts";
import { placing, ShapedSource } from "../src/shaped-source.ts";
import { ALIKE } from "../src/two-clocks.ts";
import type { AnalogChannel, Channel, DigitalChannel, RecordingInfo, Source } from "../src/source.ts";

// A clock edge every 1,000 ticks over 2^24 ticks: overview levels of 4,096 and 65,536 ticks.
const LENGTH = 2 ** 24;
const COLUMNS = 1000;

test("a track asks for its coarsest level as its row is laid out, before any draw asks for a view", () => {
  const asked: number[] = [];
  const source = new MemorySource({ title: "c", timebase: { num: 1e9, den: 1 }, length: LENGTH, channels: [{ kind: "digital", name: "CLK", end: LENGTH, initial: 0, ticks: new Float64Array([10]) }] });
  const overview = source.overview.bind(source);
  source.overview = (c, s, e, maxBucket, signal) => {
    asked.push(maxBucket);
    return overview(c, s, e, maxBucket, signal);
  };
  begun(new Track(source, 0, { kind: "digital", name: "CLK", end: LENGTH }, () => {}, () => {}));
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
  return begun(new Track(source, 0, { kind: "digital", name: "CLK", end: LENGTH }, () => {}, (e) => assert.fail(String(e))));
}

/** `track` as a plot that lays its row out has it: reading its base. */
function begun(track: Track): Track {
  track.begin();
  return track;
}

/** Lets every answer the source owes arrive. */
const arrive = () => new Promise((r) => setTimeout(r, 0));

const kindOf = (track: Track) => track.tile?.kind;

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
  const track = begun(new Track(source, 0, { kind: "digital", name: "D", end: BURST.length }, () => {}, (e) => assert.fail(String(e))));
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
  const channel: DigitalChannel = { kind: "digital", name: "D", end: BURST.length };
  track.lay(channel, placing(channel, { align: 0, stretch: ALIKE }), placing(channel, { align: 1000, stretch: ALIKE }));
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
  const track = begun(new Track(source, 0, { kind: "digital", name: "CLK", end: LENGTH }, () => {}, (e) => assert.fail(String(e))));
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
  const track = begun(new Track(source, 0, info.channels[0], () => {}, (e) => assert.fail(String(e))));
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
  const track = begun(new Track(source, 0, info.channels[0], () => {}, (e) => assert.fail(String(e))));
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

// An analog channel whose finest level is far too coarse for the view, as another writer may pick
// it: 2^22 samples 10 ticks apart, under levels of 2^20 and 2^24 ticks.
const LONG = { count: 2 ** 22, period: 10, length: 10 * 2 ** 22 };

function longTrack(levels: number[]): { track: Track; asked: { samples: number[]; overviews: number } } {
  const channel = { kind: "analog" as const, name: "A", end: LONG.length, unit: "V", first: 0, period: { num: LONG.period, den: 1 }, resolution: null, values: new Float64Array(LONG.count) };
  const source = new MemorySource({ title: "long", timebase: { num: 1e9, den: 1 }, length: LONG.length, channels: [channel] }, { levels });
  const asked = { samples: [] as number[], overviews: 0 };
  const [samples, overview] = [source.samples.bind(source), source.overview.bind(source)];
  source.samples = async (...a) => {
    const got = await samples(...a);
    asked.samples.push(got.values.length);
    return got;
  };
  source.overview = (...a) => {
    asked.overviews++;
    return overview(...a);
  };
  const track = begun(new Track(source, 0, { ...channel, count: LONG.count }, () => {}, (e) => assert.fail(String(e))));
  return { track, asked };
}

test("an analog row whose read would hold more samples than it reads at most draws its finest overview level, and reads none", async () => {
  const { track, asked } = longTrack([2 ** 20, 2 ** 24]);
  await arrive();
  const per = LONG.length / COLUMNS;
  track.need(0, LONG.length, per);
  await landed(track);
  assert.deepEqual(asked.samples, []);
  assert.equal(track.tile?.kind, "analog-overview");
  assert.equal(track.tile.data.bucket, 2 ** 20);
  assert.ok(track.settled(0, LONG.length, per));
  // Drawn again, it asks for nothing more.
  const asks = asked.overviews;
  track.need(0, LONG.length, per);
  assert.ok(!track.busy);
  assert.equal(asked.overviews, asks);
  // A view of a tenth of it reads three tenths: 1,258,292 samples, under the bound.
  const [start, end] = [0.4 * LONG.length, 0.5 * LONG.length];
  track.need(start, end, (end - start) / COLUMNS);
  await landed(track);
  assert.equal(track.tile?.kind, "samples");
  assert.ok(asked.samples.length === 1 && asked.samples[0] <= EDGES_AT_MOST, String(asked.samples));
  // Given less, it draws the level again; and back out, the same.
  track.need(start, end, (end - start) / COLUMNS, 2 ** 20);
  await landed(track);
  assert.equal(kindOf(track), "analog-overview");
  assert.ok(track.settled(start, end, (end - start) / COLUMNS, 2 ** 20));
  assert.ok(!track.settled(start, end, (end - start) / COLUMNS));
});

test("an analog row reads a level finer than the one it holds before it settles for its finest", async () => {
  const { track } = longTrack([2 ** 18, 2 ** 20, 2 ** 24]);
  await arrive();
  // Zoomed out on a narrow plot, a column takes a bucket of 2^20.
  track.need(0, LONG.length, 2 ** 21);
  await landed(track);
  assert.equal(track.tile?.kind === "analog-overview" && track.tile.data.bucket, 2 ** 20);
  // On a wide one no level is as fine as a column: the finest is 2^18.
  const wide = async () => {
    track.need(0, LONG.length, 2 ** 16);
    await landed(track);
    return track.tile?.kind === "analog-overview" && track.tile.data.bucket;
  };
  assert.equal(await wide(), 2 ** 18);
  // Narrow and wide again, with the finest level known by now.
  track.need(0, LONG.length, 2 ** 21);
  await landed(track);
  assert.equal(track.tile?.kind === "analog-overview" && track.tile.data.bucket, 2 ** 20);
  assert.equal(await wide(), 2 ** 18);
});

test("a source with no overview at all is read as it is, however many samples, and once", async () => {
  const { track, asked } = longTrack([]);
  await arrive();
  for (let i = 0; i < 3; i++) {
    track.need(0, LONG.length, LONG.length / COLUMNS);
    await landed(track);
  }
  assert.deepEqual(asked.samples, [LONG.count]);
  assert.ok(track.settled(0, LONG.length, LONG.length / COLUMNS));
});

/** What a row that knows how much it wants reads of it, and one that knows only a bound on it. */
const exactly = (n: number): Want => (most) => (n <= most ? n : 0);
const upTo = (n: number): Want => (most) => Math.min(n, most);

test("rows that want more between them than they may read each have less, alike for those that want alike", () => {
  // Each its own bound while they fit together, whatever one that can't have its own wants.
  assert.equal(shareOf([]), EDGES_AT_MOST);
  assert.equal(shareOf(new Array(16).fill(exactly(EDGES_AT_MOST))), EDGES_AT_MOST);
  assert.equal(shareOf([1000, EDGES_AT_MOST + 1, Infinity, 0].map(exactly)), EDGES_AT_MOST);
  // Seventeen don't fit, and none reads; the few that want little do.
  assert.equal(shareOf([...new Array(17).fill(EDGES_AT_MOST), 5000].map(exactly)), EDGES_AT_MOST / 2);
  // Those that may want more than they can read may read as much.
  assert.equal(shareOf(new Array(16).fill(upTo(Infinity))), EDGES_AT_MOST);
  assert.equal(shareOf(new Array(64).fill(upTo(3_000_000))), EDGES_AT_MOST / 4);
  // Whatever the rows want, those that read hold no more than the bound between them.
  for (const kind of [exactly, upTo]) {
    for (let n = 1; n < 5000; n = Math.ceil(n * 1.7)) {
      const wants = Array.from({ length: n }, (_, i) => kind(((i * 7919) % 1000) * 4000));
      const most = shareOf(wants);
      const read = (m: number) => wants.reduce((sum, want) => sum + want(m), 0);
      assert.ok(read(most) <= TOGETHER_AT_MOST, `${n} rows`);
      assert.ok(most === EDGES_AT_MOST || read(2 * most) > TOGETHER_AT_MOST, `${n} rows could have more`);
    }
  }
});

/** The length of `even`'s channels, and their one overview level's bucket. */
const EVEN = { length: 2 ** 40, bucket: 2 ** 34 };

/** A row of an edge every `1 / rate` ticks, whose overview says no more than how many a bucket has
 * at most, up to twice as many as it has. What it reads has a length and no ticks. */
function even(rate: number): { track: Track } {
  const count = (a: number, b: number) => Math.floor(b * rate) - Math.floor(a * rate);
  const each = count(0, EVEN.bucket);
  let code = 1;
  while (code < 255 && Number(counts(code)?.[1] ?? 0) < each) code++;
  const source = {
    edgeCount: async (_: number, a: number, b: number) => count(a, b),
    edges: async (_: number, a: number, b: number) => ({ level: 0, ticks: { length: count(a, b) } }),
    overview: async (_: number, a: number, b: number, bucket: number) => {
      if (bucket < EVEN.bucket) return null;
      const from = Math.floor(a / EVEN.bucket);
      return { kind: "digital", start: from * EVEN.bucket, bucket: EVEN.bucket, density: new Uint8Array(Math.ceil(b / EVEN.bucket) - from).fill(code) };
    },
  };
  return { track: begun(new Track(source as unknown as Source, 0, { kind: "digital", name: "D", end: EVEN.length }, () => {}, (e) => assert.fail(String(e)))) };
}

/** Has `rows` read for a view as a plot's do, until they are done. Gives how many edges they hold
 * between them then, a tile and the base under it each, and the most they held on the way. */
async function together(rows: readonly { track: Track }[], start: number, end: number, columns = COLUMNS): Promise<{ held: number; peak: number }> {
  const per = (end - start) / columns;
  let peak = 0;
  for (let round = 0; round < 50; round++) {
    const tiles = rows.flatMap((r) => [...new Set(r.track.layers().map((l) => l.tile))]);
    const held = tiles.reduce((sum, t) => sum + (t.kind === "edges" ? t.data.ticks.length : 0), 0);
    peak = Math.max(peak, held);
    const most = shareOf(rows.map((r) => r.track.wants(start, end, per)));
    for (const r of rows) r.track.need(start, end, per, most);
    if (rows.every((r) => r.track.settled(start, end, per, most))) return { held, peak };
    await arrive();
  }
  return assert.fail("the rows never settle");
}

const reading = (rows: readonly { track: Track }[]) => rows.filter((r) => kindOf(r.track) === "edges").length;

/** Rows that read `edges` for a view of a third of a bucket, `n` of them, their bases in. */
async function evens(n: number, edges: (row: number) => number): Promise<{ track: Track }[]> {
  const rows = Array.from({ length: n }, (_, i) => even(edges(i) / EVEN.bucket));
  await arrive();
  return rows;
}

test("digital rows whose overview says too many edges, and whose count says few enough, keep to the bound between them", async () => {
  const [start, width] = [EVEN.length / 2, EVEN.bucket / 3];
  for (const [n, edges, all] of [
    [16, EDGES_AT_MOST - 10, true],
    // Together under the bound by their counts, though their overviews say twice as many.
    [20, 1_500_000, true],
    [64, EDGES_AT_MOST - 10, false],
  ] as const) {
    const { held, peak } = await together(await evens(n, () => edges), start, start + width);
    assert.ok(peak <= TOGETHER_AT_MOST, `${n} rows hold ${peak}`);
    assert.ok(all ? held > 0.99 * n * edges : held === 0, `${n} rows hold ${held}`);
  }
});

test("rows let go of what they read for a wider view where the others then want more than is left", async () => {
  // Each eight twice as dense as the eight before, so each zoom has more of them read.
  const rows = await evens(64, (i) => 0.9 * EDGES_AT_MOST * 2 ** Math.floor(i / 8));
  for (let zoom = 0; zoom < 10; zoom++) {
    const width = EVEN.bucket / 3 / 2 ** zoom;
    const { held, peak } = await together(rows, EVEN.length / 2 - width / 2, EVEN.length / 2 + width / 2);
    assert.ok(held <= TOGETHER_AT_MOST, `zoomed in ${2 ** zoom} times, they hold ${held}`);
    // On the way, what each held before draws until what it reads instead lands.
    assert.ok(peak <= 2 * TOGETHER_AT_MOST, `zoomed in ${2 ** zoom} times, they held ${peak}`);
    if (zoom === 7) assert.ok(reading(rows) >= 48, `${reading(rows)} rows read`);
  }
});

test("a row's whole channel, kept to draw from beside its tile, counts too, and goes where there is no room", async () => {
  // Sixteen channels a row can read whole, and sixteen twice as long.
  const channel = EVEN.length / EVEN.bucket;
  const rows = await evens(32, (i) => ((i < 16 ? 0.9 : 1.8) * EDGES_AT_MOST) / channel);
  const view = (share: number, columns = COLUMNS) => together(rows, (EVEN.length / 2) * (1 - share), (EVEN.length / 2) * (1 + share), columns);
  assert.ok((await view(0.5)).held > 0.8 * TOGETHER_AT_MOST);
  assert.equal(reading(rows), 16);
  // Out, in a plot narrow enough for the overview, and in again: the tile is another, the base still
  // the whole channel.
  await view(1, 32);
  assert.equal(reading(rows), 0);
  for (const share of [0.1, 0.05, 0.15, 0.01]) {
    const { held } = await view(share);
    assert.ok(held <= TOGETHER_AT_MOST, `at ${share} of it they hold ${held}`);
  }
});

test("a read on its way as the row's share falls below it is made again", async () => {
  // Its read lies in one bucket, whose overview says it holds few enough: no count goes first.
  const [{ track }] = await evens(1, () => 1_200_000);
  const width = EVEN.bucket / 3.01;
  const [start, end] = [EVEN.length / 2 + EVEN.bucket / 3, EVEN.length / 2 + EVEN.bucket / 3 + width];
  const per = (end - start) / COLUMNS;
  let out = 0;
  let release = () => {};
  const gate = new Promise<void>((r) => (release = r));
  const edges = track.source.edges.bind(track.source);
  track.source.edges = async (...a) => {
    out++;
    await gate;
    return edges(...a);
  };
  track.need(start, end, per);
  for (let i = 0; i < 10 && out === 0; i++) await arrive();
  assert.equal(out, 1);
  assert.ok(track.wants(start, end, per)(EDGES_AT_MOST) < EDGES_AT_MOST);
  track.need(start, end, per, 2 ** 20);
  release();
  await landed(track);
  assert.equal(kindOf(track), "digital-overview");
  assert.ok(track.settled(start, end, per, 2 ** 20));
});

test("a row laid out no more lets go of what it read, and one not laid out yet reads nothing", async () => {
  const [{ track }] = await evens(1, () => 1_500_000);
  const [start, end] = [EVEN.length / 2, EVEN.length / 2 + EVEN.bucket / 3];
  track.need(start, end, (end - start) / COLUMNS);
  await landed(track);
  assert.equal(kindOf(track), "edges");
  track.rest();
  assert.deepEqual(track.layers().map((l) => l.tile.kind), ["digital-overview"]);
  // Stopped while it reads, it stays without.
  track.need(start, end, (end - start) / COLUMNS);
  track.rest();
  await arrive();
  assert.deepEqual(track.layers().map((l) => l.tile.kind), ["digital-overview"]);
  let asked = 0;
  const overview = track.source.overview.bind(track.source);
  track.source.overview = (...a) => (asked++, overview(...a));
  track.begin();
  assert.equal(asked, 0, "it begins once");
  const idle = new Track(track.source, 0, track.channel, () => {}, (e) => assert.fail(String(e)));
  await arrive();
  assert.equal(asked, 0);
  idle.begin();
  assert.equal(asked, 1);
});

test("a digital row given less than it wants counts its edges, draws its finest level, and reads them once given more", async () => {
  const { track, asked } = burstTrack();
  await arrive();
  const [start, end] = [BURST.at + 2 ** 20, BURST.at + 2 ** 21];
  const per = (end - start) / COLUMNS;
  assert.equal(track.wants(start, end, per)(EDGES_AT_MOST), EDGES_AT_MOST);
  track.need(start, end, per, 2 ** 20);
  await landed(track);
  assert.equal(asked.edges, 0);
  assert.equal(track.tile?.kind, "digital-overview");
  assert.ok(track.settled(start, end, per, 2 ** 20));
  track.need(start, end, per);
  await landed(track);
  assert.equal(asked.edges, 1);
  assert.equal(track.tile?.kind, "edges");
});

test("a plot's rows hold no more between them than the bound, however many there are", async (t) => {
  const values = new Float64Array(EDGES_AT_MOST);
  const read = async (rows: number) => {
    const channels = Array.from({ length: rows }, (_, i) => ({ kind: "analog" as const, name: `A${i}`, end: values.length, unit: "V", first: 0, period: { num: 1, den: 1 }, resolution: null, values }));
    const source = new MemorySource({ title: "rows", timebase: { num: 1e9, den: 1 }, length: values.length, channels }, { levels: [2 ** 18] });
    const { plot } = await drawn(t, channels.map((_, i) => i), undefined, [], source);
    assert.ok(plot.settled);
    return plot.tracks.map((t) => (t.tile?.kind === "samples" ? t.tile.data.values.length : 0));
  };
  const together = (held: number[]) => held.reduce((a, b) => a + b, 0);
  assert.equal(together(await read(16)), TOGETHER_AT_MOST);
  assert.equal(together(await read(17)), 0);
});

/** A track of `channel`, whose reads `answers` gives, on [2,000, 3,000), its tile and its base in, and
 * what it holds once the channel has moved by 250 ticks with what the moved source answers there. */
async function movedTrack(channel: Channel, per: number, answers: Partial<Source>) {
  const none = async () => null;
  const source = { edges: none, samples: none, overview: none, prefetch: async () => {}, ...answers } as unknown as Source;
  const shaped = new ShapedSource(source, { timebase: { num: 1e9, den: 1 }, length: 10_000, channels: [channel] } as unknown as RecordingInfo);
  const track = begun(new Track(shaped, 0, channel, () => {}, (e) => assert.fail(String(e))));
  track.need(2000, 3000, per);
  await arrive();
  const { kind, start, end } = track.tile!;
  const was = placing(channel, shaped.lie(0));
  shaped.setOffset(0, 250);
  track.lay(shaped.shapedInfo.channels[0], was, placing(channel, shaped.lie(0)));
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

test("the channel whole comes from its overview where that is as fine as a column or its edges are too many, and the row's own tiles stay", async () => {
  const levels = [4096, 65_536, 2 ** 20];
  const asked: number[] = [];
  const source = {
    overview: async (_c: number, start: number, end: number, most: number) => {
      asked.push(most);
      const bucket = levels.filter((b) => b <= most).at(-1);
      const n = bucket && Math.ceil((end - start) / bucket);
      return bucket ? { kind: "digital", start, bucket, density: new Uint8Array(n!).fill(3), duty: new Uint8Array(n!) } : null;
    },
    edgeCount: async () => 5000,
    edges: () => assert.fail("it read edges"),
  } as unknown as Source;
  const track = new Track(source, 0, { kind: "digital", name: "CLK", end: LENGTH }, () => {}, (e) => assert.fail(String(e)));
  const bucket = (per: number, most = EDGES_AT_MOST) => {
    const tile = track.whole(per, most);
    return tile?.kind === "digital-overview" ? tile.data.bucket : tile;
  };
  assert.equal(bucket(100_000), null, "nothing is in hand");
  begun(track);
  await arrive();
  assert.equal(bucket(100_000), 2 ** 20, "the base, meanwhile");
  await arrive();
  assert.equal(bucket(100_000), 65_536);
  assert.deepEqual(asked, [Infinity, 100_000]);
  assert.deepEqual(track.layers().map((l) => (l.tile.kind === "digital-overview" ? l.tile.data.bucket : 0)), [2 ** 20], "the row draws its base");
  track.need(0, LENGTH, 5000);
  await landed(track);
  assert.equal(track.tile?.kind === "digital-overview" && track.tile.data.bucket, 4096);
  assert.equal(bucket(100_000), 65_536, "a finer one that the row reads changes nothing here");
  asked.length = 0;
  // No level is as fine as 1,000 ticks, and 5,000 edges are more than it may read: the finest there
  // is, asked for once.
  bucket(1000, 4000);
  for (let i = 0; i < 10; i++) await arrive();
  assert.equal(bucket(1000, 4000), 4096);
  await arrive();
  assert.deepEqual(asked, [1000, 2000, 4000, 4096]);
});

test("a quiet channel whole is its edges: those the row read there, or once it has read its own, the same ones asked for", async () => {
  const ticks = new Float64Array(40).map((_, i) => 100_000 * (i + 1));
  const per = LENGTH / COLUMNS;
  const opened = async (start: number, end: number) => {
    const source = new MemorySource(
      { title: "quiet", timebase: { num: 1e9, den: 1 }, length: LENGTH, channels: [{ kind: "digital", name: "IRQ", end: LENGTH, initial: 0, ticks }] },
      { levels: [2 ** 20] },
    );
    const reads: number[][] = [];
    const edges = source.edges.bind(source);
    source.edges = (c, a, b, signal) => {
      reads.push([a, b]);
      return edges(c, a, b, signal);
    };
    const track = begun(new Track(source, 0, { kind: "digital", name: "IRQ", end: LENGTH }, () => {}, (e) => assert.fail(String(e))));
    await arrive();
    track.need(start, end, (end - start) / COLUMNS);
    assert.equal(track.whole(per, EDGES_AT_MOST)?.kind, "digital-overview", "the base, while the row reads");
    await landed(track);
    track.whole(per, EDGES_AT_MOST);
    await arrive();
    await arrive();
    return { track, reads, whole: track.whole(per, EDGES_AT_MOST) };
  };
  const far = await opened(0, LENGTH);
  assert.equal(far.whole?.kind === "edges" && far.whole.data.ticks.length, 40);
  assert.equal(far.whole, far.track.tile);
  assert.deepEqual(far.reads, [[0, LENGTH]]);
  // Folded away, the row lets go of it, and the channel whole stays.
  far.track.rest();
  assert.equal(far.track.tile, null);
  assert.equal(far.track.whole(per, EDGES_AT_MOST), far.whole);
  const near = await opened(1_000_000, 1_001_000);
  assert.deepEqual(near.reads, [[999_000, 1_002_000], [0, LENGTH]]);
  assert.deepEqual(near.whole, far.whole);
  assert.equal(near.track.tile?.start, 999_000, "the row's own tile stays");
});

test("an analog channel whole is its samples where a column holds few, and else an overview, its finest where the samples are more than it may read", async () => {
  const levels = [4096, 65_536];
  const reads: number[][] = [];
  const source = {
    overview: async (_c: number, start: number, _end: number, most: number) => {
      const bucket = levels.filter((b) => b <= most).at(-1);
      return bucket ? { kind: "analog", start, bucket, min: Float64Array.of(1), max: Float64Array.of(2) } : null;
    },
    samples: async (_c: number, start: number, end: number) => {
      reads.push([start, end]);
      return { first: 0, values: new Float64Array(16_777) };
    },
  } as unknown as Source;
  const trace: AnalogChannel = { ...TRACE, end: LENGTH, period: { num: 1000, den: 1 }, count: 16_777 };
  const whole = async (per: number, most = EDGES_AT_MOST) => {
    const track = begun(new Track(source, 0, trace, () => {}, (e) => assert.fail(String(e))));
    await arrive();
    track.whole(per, most);
    for (let i = 0; i < 5; i++) await arrive();
    const tile = track.whole(per, most);
    return tile?.kind === "analog-overview" ? tile.data.bucket : tile?.kind;
  };
  // 32 samples a column, and as many as 16,000 at most: a row of it reads the levels there.
  assert.equal(await whole(32_000), 4096);
  assert.equal(await whole(5000, 16_000), 4096);
  assert.deepEqual(reads, []);
  assert.equal(await whole(31_000), "samples");
  assert.deepEqual(reads, [[0, LENGTH]]);
});
