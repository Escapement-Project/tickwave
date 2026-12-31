// What an analog channel comes to over a list's rows, as the page's module works it out: each row's
// figure, and all of them together with those that come to the most. Held to what the same stretch
// reads by itself, which A to B shows and test/statistics.test.ts works by hand.

import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openTickwave } from "../scripts/node-wasm.ts";
import { MergedSource } from "../src/merged-source.ts";
import type { ChannelShape, PairsAsk, TotalsAsk, TotalsRead } from "../src/pairs.ts";
import { ShapedSource } from "../src/shaped-source.ts";
import type { Source } from "../src/source.ts";
import { MemoryBytes } from "../src/wasm/bytes.ts";
import { tickwaveCommand } from "./cli.ts";

const OUT = mkdtempSync(join(tmpdir(), "tickwave-totals-"));
after(() => rmSync(OUT, { recursive: true, force: true }));
const ANY = 1e9;
const [WAKE, I] = [0, 1];

/** 12,000 wakes, each 1 to 5 samples long and 7 from the next, of a current that goes by no rule: more
 * than either order lists. */
const WAKES = 12_000;
const FILE = join(OUT, "wakes.tickwave");
{
  let seed = 1;
  const next = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
  const rows: string[] = [];
  for (let w = 0; w < WAKES; w++) {
    const long = 1 + next(5);
    for (let i = 0; i < 7; i++) rows.push(`${((7 * w + i) / 1e6).toFixed(6)},${i > 0 && i <= long ? 1 : 0},${(next(30_000) / 1e6).toFixed(6)}`);
  }
  writeFileSync(join(OUT, "wakes.csv"), `Time [s],WAKE,I [A]\n${rows.join("\n")}\n`);
  execFileSync(...tickwaveCommand("convert", "csv", join(OUT, "wakes.csv"), "--block-kib", "16", "-o", FILE), { stdio: ["ignore", "ignore", "pipe"] });
}

type Opened = Awaited<ReturnType<typeof openTickwave>>;
const asSource = (r: Opened): Source => ({
  info: async () => r.info,
  edges: (...ask) => r.edges(...ask),
  overview: (...ask) => r.overview(...ask),
  samples: (...ask) => r.samples(...ask),
  statistics: (...ask) => r.statistics(...ask),
  figures: (...ask) => r.figures(...ask),
  totals: async (ask) => {
    const n = await r.totals(ask);
    return { on: (signal) => r.totalsOn(n, signal), close: () => r.totalsClose(n) };
  },
  prefetch: async () => {},
});

const ends: PairsAsk["ends"] = [{ channel: WAKE, kind: "rise" }, { channel: WAKE, kind: "fall" }];
const paired = (shape: readonly ChannelShape[] = [], lasting?: readonly [number, number]): PairsAsk => ({ ends, start: Number.MIN_SAFE_INTEGER, end: Number.MAX_SAFE_INTEGER, shape, ...(lasting && { lasting }) });

/** Goes on with what `ask` wants to its end, `edges` edges and one turn at a time. */
async function toEnd(r: Opened, ask: TotalsAsk, edges = 700): Promise<{ read: TotalsRead; parts: number[] }> {
  const n = await r.totals(ask, edges);
  const parts: number[] = [];
  for (;;) {
    const read = await r.totalsOn(n, undefined, 0);
    parts.push(read.part);
    if (read.done) return { read, parts };
    assert.equal(read.most.length, 0);
  }
}

/** Each pair of `WAKE` with its charge, read by itself in `s` where it stands. */
async function oneByOne(r: Opened, s: Pick<Source, "statistics">, by = 0): Promise<{ from: number; to: number; charge: number }[]> {
  const { ticks } = await r.edges(WAKE, 0, r.info.length);
  const all = [];
  for (let i = 0; i < ticks.length; i += 2) {
    const [from, to] = [ticks[i] + by, ticks[i + 1] + by];
    all.push({ from, to, charge: (await s.statistics!(I, from, to, ANY)).integral! });
  }
  return all;
}

const near = (got: number | null, want: number) => assert.ok(got !== null && Math.abs(got / want - 1) < 1e-9, `${got}, not ${want}`);

test("a row's figure is what its stretch reads by itself, in the recording, moved and merged, and none without samples", async () => {
  const r = await openTickwave("fixtures/energy.tickwave");
  const moved = new ShapedSource(asSource(r), r.info);
  moved.setOffset(1, 5000);
  const swd = await openTickwave("fixtures/identify-swd.tickwave");
  const merged = new MergedSource([{ source: asSource(swd), info: swd.info, stem: "swd" }, { source: asSource(r), info: r.info, stem: "energy" }]);
  const V = merged.mergedInfo.channels.findIndex((c) => c.name === "V");
  // Over a loss, inside it, from halfway through a sample, over nothing, and over everything.
  const spans = [957_120, 1_009_920, 970_000, 980_000, 957_600, 1_009_920, 957_600, 957_600, 0, r.info.length];
  for (const [s, c, k] of [[r, 0, 1], [r, 1, 1], [r, 5, 1], [moved, 1, 1], [merged, V, 125]] as [Pick<Source, "statistics" | "figures"> & { info: unknown }, number, number][]) {
    const info = s === merged ? merged.mergedInfo : r.info;
    const channel = info.channels[c];
    assert.ok(channel.kind === "analog" && channel.statistics);
    const [, least, most, mean, total] = channel.statistics.figures;
    const at = Float64Array.from(spans, (t) => t * k);
    for (const [word, of] of [[least, "min"], [most, "max"], [mean, "mean"], [total, "integral"]] as const) {
      const got = await s.figures!(c, word, at, ANY);
      for (let i = 0; i < got.length; i++) {
        const { samples, [of]: want } = await s.statistics!(c, at[2 * i], at[2 * i + 1], ANY);
        assert.equal(got[i], samples === 0 ? NaN : want, `${channel.name} ${word} ${i}`);
      }
      assert.equal(got.length, 5);
    }
  }
  await assert.rejects(r.figures(1, "energy", Float64Array.of(0, 9600), ANY), /no figure/);
});

test("the words a channel's figures and their orders go by are its unit's", async () => {
  const r = await openTickwave("fixtures/energy.tickwave");
  const words = r.info.channels.flatMap((c) => (c.kind === "analog" ? [[...c.statistics!.figures, ...c.statistics!.orders].join(", ")] : []));
  assert.deepEqual(words, [
    "as it starts, least, most, mean, integral, largest integral, smallest integral",
    "as it starts, least, most, mean, charge, most charge, least charge",
    "as it starts, least, most, mean, energy, most energy, least energy",
  ]);
});

test("all pairs come to what each does alone, and those with the most and the least come first, a stretch of edges at a time", async () => {
  const r = await openTickwave(FILE);
  const each = await oneByOne(r, r);
  const { read, parts } = await toEnd(r, { channel: I, over: paired(), atMost: ANY });
  near(read.sum, each.reduce((sum, p) => sum + p.charge, 0));
  const triples = (all: typeof each) => all.slice(0, 10_000).flatMap((p) => [p.from, p.to, p.to - p.from]);
  assert.deepEqual([...read.most], triples(each.toSorted((a, b) => b.charge - a.charge || a.from - b.from)));
  assert.deepEqual([...read.least], triples(each.toSorted((a, b) => a.charge - b.charge || a.from - b.from)));
  assert.ok(parts.length > 3 && parts.every((p, i) => p >= (parts[i - 1] ?? 0)), `${parts}`);
  assert.equal(parts.at(-1), 1);
  // Those that last so long alone, and stretches given one by one, which are listed in no order.
  const lasting = [3 * Math.min(...each.map((p) => p.to - p.from)), Infinity] as const;
  const some = each.filter((p) => p.to - p.from >= lasting[0]);
  assert.ok(some.length > 0 && some.length < each.length);
  for (const over of [paired([], lasting), Float64Array.from(some.flatMap((p) => [p.from, p.to]))]) {
    const { read } = await toEnd(r, { channel: I, over, atMost: ANY });
    near(read.sum, some.reduce((sum, p) => sum + p.charge, 0));
    assert.equal(read.most.length, over instanceof Float64Array ? 0 : 3 * some.length);
  }
});

test("a pair of a moved wire is measured where it stands, and so is a moved current", async () => {
  const r = await openTickwave(FILE);
  for (const [wake, current] of [[3000, 0], [0, 3000], [3000, 1000]]) {
    const s = new ShapedSource(asSource(r), r.info);
    [WAKE, I].forEach((c, i) => s.setOffset(c, [wake, current][i]));
    const each = await oneByOne(r, s, wake);
    const reading = await s.totals({ channel: I, over: paired([{ channel: WAKE, by: wake, keep: null }, { channel: I, by: current, keep: null }]), atMost: ANY });
    let read = await reading.on();
    while (!read.done) read = await reading.on();
    near(read.sum, each.reduce((sum, p) => sum + p.charge, 0));
  }
});

test("one that takes too many samples is not read, and leaves all without a sum; none at all has none", async () => {
  const r = await openTickwave(FILE);
  const bounded = await r.figures(I, "most", Float64Array.of(0, 3, 0, 5), 4);
  assert.deepEqual([...bounded], [(await r.statistics(I, 0, 3, ANY)).max, Infinity]);
  const over = (...spans: number[]): TotalsAsk => ({ channel: I, over: Float64Array.from(spans), atMost: 0 });
  assert.equal((await toEnd(r, { ...over(0, 1), atMost: ANY })).read.sum !== null, true);
  assert.equal(Number.isFinite((await toEnd(r, over(0, 5, 5, 5))).read.sum), false);
  for (const ask of [over(), over(5, 5)]) assert.deepEqual((await toEnd(r, ask)).read, { done: true, part: 1, sum: null, most: new Float64Array(), least: new Float64Array() });
});

test("the total goes on after an abort, and starts over once the recording was let go of", async () => {
  const r = await openTickwave(FILE);
  const ask = { channel: I, over: paired(), atMost: ANY };
  const { read } = await toEnd(r, ask);
  const n = await r.totals(ask, 700);
  await r.totalsOn(n, undefined, 0);
  await assert.rejects(r.totalsOn(n, AbortSignal.abort(), 0), { name: "AbortError" });
  let now = await r.totalsOn(n, undefined, 0);
  r.close();
  assert.equal(r.memory(), 0);
  assert.ok((await r.totalsOn(n, undefined, 0)).part < now.part);
  while (!now.done) now = await r.totalsOn(n, undefined, 0);
  assert.deepEqual(now, read);
  r.totalsClose(n);
  await assert.rejects(r.totalsOn(n), /not being read/);
});

test("rows far apart have their blocks asked for together", async () => {
  const bytes = new MemoryBytes(readFileSync(FILE), "wakes");
  const r = await openTickwave(FILE, bytes, 1024);
  let rounds = 0;
  const read = bytes.read.bind(bytes);
  let waiting = false;
  bytes.read = async (...ask) => {
    if (!waiting) {
      [waiting, rounds] = [true, rounds + 1];
      queueMicrotask(() => (waiting = false));
    }
    return read(...ask);
  };
  const spans = Float64Array.from({ length: 40 }, (_, i) => Math.floor(i / 2) * (r.info.length / 20) + (i % 2) * 3000);
  assert.equal((await r.figures(I, "mean", spans, ANY)).length, 20);
  assert.ok(rounds > 0 && rounds <= 3, `${rounds} rounds`);
});
