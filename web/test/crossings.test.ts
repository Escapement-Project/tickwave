// The digital channel that two levels give of an analog one, as the page's sources read it for the form
// that makes one, beside the channel that the converter makes at the same levels.

import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openTickwave } from "../scripts/node-wasm.ts";
import { MergedSource } from "../src/merged-source.ts";
import { BUSY, digitalFromEdges, HIGH, LOW } from "../src/render/columns.ts";
import { ShapedSource } from "../src/shaped-source.ts";
import type { DigitalChannel, RecordingInfo, Source } from "../src/source.ts";
import { MemoryBytes, type Bytes } from "../src/wasm/bytes.ts";
import { tickwaveCommand } from "./cli.ts";
import { saleaeAnalog } from "./saleae.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const OUT = mkdtempSync(join(tmpdir(), "tickwave-crossings-"));
after(() => rmSync(OUT, { recursive: true, force: true }));

function made(name: string, volts: Float32Array, ...options: string[]): string {
  const [dir, to] = [join(OUT, name), join(OUT, `${name}.tickwave`)];
  mkdirSync(dir);
  writeFileSync(join(dir, "analog_0.bin"), saleaeAnalog(1_000_000, volts));
  execFileSync(...tickwaveCommand("convert", "saleae", dir, "--channel", "analog_0=V", "--unit", "V=V", ...options, "-o", to), { cwd: REPO, stdio: ["ignore", "ignore", "pipe"] });
  return to;
}

/** 0 V and 3 V with noise on them, for 5 to 260 samples each and every seventh ten times as long. In
 * every tenth it goes to the other and back to 1.5 V, between the two levels. */
const N = 400_000;
let state = 1;
const drawn = (n: number) => ((state = Math.imul(state, 1_103_515_245) + 12_345) >>> 16) % n;
const VOLTS = new Float32Array(N);
for (let at = 0, k = 0; at < N; k++) {
  const long = (5 + drawn(256)) * (k % 7 === 0 ? 10 : 1);
  for (let i = 0; i < long && at < N; i++, at++) {
    const near = k % 10 === 9 && i >= 4 ? 1.5 : (k + (k % 10 === 9 && i >= 2 ? 1 : 0)) % 2 === 0 ? 0 : 3;
    VOLTS[at] = near + drawn(200) / 1000;
  }
}
const AT = { low: 0.8, high: 2 };
const FILE = made("noisy", VOLTS, "--digital", "D=V:0.8V..2V");
/** The channels: V, then D. */
const [V, D] = [0, 1];

type Opened = Awaited<ReturnType<typeof openTickwave>>;
const asSource = (r: Opened): Source => ({
  info: async () => r.info,
  edges: (c, s, e) => r.edges(c, s, e),
  overview: (c, s, e, b) => r.overview(c, s, e, b),
  samples: (c, s, e) => r.samples(c, s, e),
  rests: (c, apart) => r.rests(c, apart),
  crossingTrace: (c, at, grid) => r.crossingTrace(c, at, grid),
  crossingNear: (c, at, tick, within) => r.crossingNear(c, at, tick, within),
  crossingCount: (c, at) => r.crossingCount(c, at),
  prefetch: async () => {},
});

test("the trace is the one of the channel made at its levels, and wide columns say no more than that has", async () => {
  const r = await openTickwave(FILE);
  for (const [x0, per] of [[1000, 0.25], [70_000.5, 1], [200_000, 0.9]]) {
    const grid = { x0, per, count: 800 };
    const { before, unknown, ...columns } = await r.crossingTrace(V, AT, grid);
    const to = Math.ceil(x0 + 800 * per);
    assert.deepEqual(columns, digitalFromEdges(grid, await r.edges(D, Math.ceil(x0), to), Math.ceil(x0), to));
    assert.deepEqual([before, unknown.length], [(await r.edges(D, Math.ceil(x0), to)).level === 1, 0]);
  }
  const grid = { x0: 0, per: N / 900, count: 900 };
  const wide = await r.crossingTrace(V, AT, grid);
  const exact = digitalFromEdges(grid, await r.edges(D, 0, N), 0, N);
  let settled = 0;
  wide.state.forEach((s, k) => {
    assert.ok(s === BUSY || s === LOW || s === HIGH);
    assert.ok(s !== BUSY || exact.edges[k] + (exact.edges[k + 1] ?? 0) + (exact.edges[k - 1] ?? 0) > 0, `${k}`);
    if (s !== BUSY && exact.edges[k] === 0) settled++;
    if (exact.edges[k] === 0 && s !== BUSY) assert.equal(s, exact.state[k], `${k}`);
  });
  assert.ok(settled > 50, `${settled}`);
});

test("another level over the same columns reads nothing more of the file", async () => {
  const bytes = new MemoryBytes(readFileSync(FILE), "noisy");
  let reads = 0;
  const counted: Bytes = { name: bytes.name, tail: (n) => bytes.tail(n), read: (from, to) => (reads++, bytes.read(from, to)) };
  const r = await openTickwave(FILE, counted);
  const grid = { x0: 0, per: N / 900, count: 900 };
  await r.crossingTrace(V, AT, grid);
  assert.ok(reads > 0);
  reads = 0;
  const other = await r.crossingTrace(V, { low: 0.1, high: 3.1 }, grid);
  assert.equal(reads, 0);
  assert.notDeepEqual(other, await r.crossingTrace(V, AT, grid));
});

test("the edges are counted a stretch at a time, until they are asked to stop", async () => {
  const r = await openTickwave(FILE);
  const { ticks } = await r.edges(D, 0, N);
  assert.ok(ticks.length > 1000);
  for (const samples of [777, 50_000, undefined]) assert.equal(await r.crossingCount(V, AT, undefined, samples), ticks.length);
  const stop = new AbortController();
  const counting = r.crossingCount(V, AT, stop.signal, 10);
  setTimeout(() => stop.abort(), 5);
  await assert.rejects(counting, { name: "AbortError" });
});

test("the edge nearest a place is at the sample that makes it", async () => {
  const r = await openTickwave(FILE);
  const { level, ticks } = await r.edges(D, 0, N);
  for (const k of [0, 1, 500]) {
    const high = (level + k) % 2 === 0;
    assert.deepEqual(await r.crossingNear(V, AT, ticks[k] + 1, 1), { tick: ticks[k], value: VOLTS[ticks[k]], high });
  }
  const apart = ticks.findIndex((t, k) => ticks[k + 1] - t > 20);
  assert.equal(await r.crossingNear(V, AT, ticks[apart] + 10, 9), null);
});

test("the levels to start on lie between the two values it rests at, and one value alone has none", async () => {
  const r = await openTickwave(FILE);
  const { rests: [least, most], low, high } = (await r.rests(V, 0.01))!;
  assert.ok(Math.abs(least - 0.1) < 0.06 && Math.abs(most - 3.1) < 0.06, `${least} ${most}`);
  assert.deepEqual([low, high], [1.1, 2.1]);
  const flat = await openTickwave(made("flat", new Float32Array(5000).fill(1)));
  assert.equal(await flat.rests(0, 0.01), null);
});

test("a moved channel's and a merge's are where they are drawn", async () => {
  const r = await openTickwave(FILE);
  // The level isn't known until the noise is at its least.
  const at = { low: 0.005, high: 2 };
  const count = await r.crossingCount(V, at);
  const own = await r.crossingTrace(V, at, { x0: -50, per: 2, count: 500 });
  assert.ok(count > 100 && own.unknown.length === 2, `${count} ${own.unknown}`);
  const edge = (await r.crossingNear(V, at, 5000, 1000))!;
  const moved = new ShapedSource(asSource(r), r.info);
  moved.setOffset(V, 700);
  assert.deepEqual(await moved.crossingTrace(V, at, { x0: 650, per: 2, count: 500 }), { ...own, unknown: own.unknown.map((t) => t + 700) });
  assert.deepEqual(await moved.crossingNear(V, at, 5700, 1000), { ...edge, tick: edge.tick + 700 });
  assert.equal(await moved.crossingCount(V, at), count);
  // energy's ticks are 96 to one of these.
  const energy = await openTickwave("fixtures/energy.tickwave");
  const merged = new MergedSource([{ source: asSource(energy), info: energy.info, stem: "energy" }, { source: asSource(r), info: r.info, stem: "noisy" }]);
  const c = energy.info.channels.length + V;
  const longer = (ticks: Float64Array) => ticks.map((t) => t * 96);
  assert.deepEqual(await merged.crossingTrace(c, at, { x0: -50 * 96, per: 2 * 96, count: 500 }), { ...own, high: longer(own.high), known: longer(own.known), unknown: longer(own.unknown) });
  assert.deepEqual(await merged.crossingNear(c, at, 5000 * 96, 1000 * 96), { ...edge, tick: edge.tick * 96 });
  assert.equal(await merged.crossingCount(c, at), count);
  assert.deepEqual(await merged.rests(c, 0.01), await r.rests(V, 0.01));
});

test("the channel made at the levels states them and what it is from, by that one's name in a merge", async () => {
  const r = await openTickwave(FILE);
  const levels = ({ channels }: RecordingInfo, c: number) => (channels[c] as DigitalChannel).levels;
  assert.deepEqual(levels(r.info, D), { of: "V", low: "0.8", high: "2" });
  const two = ["a", "b"].map((stem) => ({ source: asSource(r), info: r.info, stem }));
  const { mergedInfo } = new MergedSource(two);
  assert.deepEqual([1, 3].map((c) => levels(mergedInfo, c)?.of), ["V", "b/V"]);
});
