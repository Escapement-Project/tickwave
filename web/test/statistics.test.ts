// What a span of an analog channel holds: how many samples, their least, mean and greatest, and their
// integral over time. Every figure is worked by hand, from the rules of
// crates/format/examples/energy.rs or from four values over and over in a made-up Logic 2 export.
// The conversion and the merges run through the CLI, the reading through the WASM module and the
// page's own sources over it.

import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openTickwave } from "../scripts/node-wasm.ts";
import { MergedSource } from "../src/merged-source.ts";
import { ShapedSource } from "../src/shaped-source.ts";
import { isAbort, type RecordingInfo, type Source, type SpanStatistics } from "../src/source.ts";
import { MemoryBytes } from "../src/wasm/bytes.ts";
import { fours, saleaeAnalog } from "./saleae.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const OUT = mkdtempSync(join(tmpdir(), "tickwave-statistics-"));
after(() => rmSync(OUT, { recursive: true, force: true }));
const tickwave = (...args: string[]) => execFileSync("cargo", ["run", "-q", "--release", "-p", "escapement-tickwave-cli", "--", ...args], { cwd: REPO, stdio: ["ignore", "ignore", "pipe"] });

/** As many samples as a test's span could hold, and more. */
const ANY = 1e9;

/** A current of `FOUR` over and over, a sample every tick of 100 us. */
mkdirSync(join(OUT, "export"));
writeFileSync(join(OUT, "export/analog_0.bin"), saleaeAnalog(10_000, fours(1_000_000)));
const FLOATS = join(OUT, "floats.tickwave");
tickwave("convert", "saleae", join(OUT, "export"), "--channel", "analog_0=load", "--unit", "load=A", "-o", FLOATS);

type Opened = Awaited<ReturnType<typeof openTickwave>>;
const asSource = (r: Opened): Source => ({
  info: async () => r.info,
  edges: (c, s, e, signal) => r.edges(c, s, e, signal),
  overview: (c, s, e, b, signal) => r.overview(c, s, e, b, signal),
  samples: (c, s, e, signal) => r.samples(c, s, e, signal),
  statistics: (c, s, e, atMost, signal) => r.statistics(c, s, e, atMost, signal),
  prefetch: async () => {},
});
const input = (r: Opened, stem: string) => ({ source: asSource(r), info: r.info, stem });

/** Equal, but for the last places of an f64. */
function same(got: SpanStatistics, want: SpanStatistics, at = ""): void {
  assert.deepEqual([got.samples, got.min, got.max], [want.samples, want.min, want.max], at);
  for (const k of ["mean", "integral"] as const) assert.ok(Math.abs(got[k]! / want[k]! - 1) < 1e-14, `${at} ${k}: ${got[k]}, not ${want[k]}`);
}

// energy's samples 997 to 999, whose time ends at 960,000 where 50 were lost, then 1,000 and 1,001
// from 1,008,000: each 960 ticks, 10 us. V's codes there are 3286, 3287, 3285, 3301 and 3302 mV,
// 16,461 together, and I's 1,750,243, 1,750,162, 1,750,081, 1,000,000 and 1,000,919 nA, 7,251,405.
// P is each pair's product: 23,859,131,615 pW of it together.
const SPAN = [957_120, 1_009_920] as const;
const V = { samples: 5, min: 3.285, mean: 3.2922, max: 3.302, integral: 1.6461e-4 };
const I = { samples: 5, min: 1e-3, mean: 1.450_281e-3, max: 1.750_243e-3, integral: 7.251_405e-8 };
const P = { samples: 5, min: 3.301e-3, mean: 4.771_826_323e-3, max: 5.752_782_494e-3, integral: 2.385_913_161_5e-7 };

test("over a loss, the figures are the samples' own: the time lost counts in neither the mean nor the integral", async () => {
  const r = await openTickwave("fixtures/energy.tickwave");
  same(await r.statistics(0, ...SPAN, ANY), V, "V");
  same(await r.statistics(1, ...SPAN, ANY), I, "I");
  same(await r.statistics(5, ...SPAN, ANY), P, "P");
  // Inside the loss, nothing: no mean, and no charge.
  assert.deepEqual(await r.statistics(1, 970_000, 980_000, ANY), { samples: 0, min: null, mean: null, max: null, integral: 0 });
  // From halfway through sample 997, which counts, at half its weight.
  same(await r.statistics(0, 957_600, SPAN[1], ANY), { ...V, mean: (16.461 - 1.643) / 4.5, integral: 14.818e-5 });
});

test("a merged recording's channel, on an axis 125 times as fine, gives the figures it gave alone, in the file and in the page's preview", async () => {
  const merged = join(OUT, "merged.tickwave");
  tickwave("merge", "web/fixtures/identify-swd.tickwave", "web/fixtures/energy.tickwave", "-o", merged);
  const file = await openTickwave(merged);
  const page = new MergedSource([input(await openTickwave("fixtures/identify-swd.tickwave"), "swd"), input(await openTickwave("fixtures/energy.tickwave"), "energy")]);
  const span = [SPAN[0] * 125, SPAN[1] * 125] as const;
  for (const [name, want] of Object.entries({ V, I, P })) {
    const c = file.info.channels.findIndex((c) => c.name === name);
    assert.equal(page.mergedInfo.channels[c].name, name);
    assert.deepEqual(file.info.timebase, page.mergedInfo.timebase);
    same(await file.statistics(c, ...span, ANY), want, `${name}, the file`);
    same(await page.statistics(c, ...span, ANY), want, `${name}, the preview`);
  }
});

test("a merge's preview counts the samples the merged file does, each end to the input's own tick", async () => {
  // 96 MHz over 10 kHz: 9,600 of the merge's ticks to a sample. From halfway through sample 1 to
  // sample 5's start: the file weighs sample 1 by half, and the preview, whose input's tick is a
  // whole sample, by all of it.
  const merged = join(OUT, "floats-merged.tickwave");
  tickwave("merge", "web/fixtures/energy.tickwave", FLOATS, "-o", merged);
  const file = await openTickwave(merged);
  const page = new MergedSource([input(await openTickwave("fixtures/energy.tickwave"), "energy"), input(await openTickwave(FLOATS), "floats")]);
  // A file keeps its derived channels after all it stores, and the preview after their own input's.
  const load = (info: RecordingInfo) => info.channels.findIndex((c) => c.name === "load");
  const span = [1.5 * 9600, 5 * 9600] as const;
  const four = { samples: 4, min: 0, max: 2.5 };
  same(await file.statistics(load(file.info), ...span, ANY), { ...four, mean: (3.5 + 2 ** -21) / 3.5, integral: (3.5 + 2 ** -21) / 1e4 });
  same(await page.statistics(load(page.mergedInfo), ...span, ANY), { ...four, mean: (3.5 + 2 ** -20) / 4, integral: (3.5 + 2 ** -20) / 1e4 });
});

test("a moved channel's figures are those of the span it was moved from", async () => {
  const r = await openTickwave("fixtures/energy.tickwave");
  const moved = new ShapedSource(asSource(r), r.info);
  moved.setOffset(0, 5000);
  same(await moved.statistics(0, SPAN[0] + 5000, SPAN[1] + 5000, ANY), V);
  same(await moved.statistics(1, ...SPAN, ANY), I);
});

test("a span of more samples than were asked for reads none of them, and says how many it holds; one of a channel whose overview keeps sums reads the few its buckets leave", async () => {
  const bytes = new MemoryBytes(readFileSync(FLOATS), "floats");
  const r = await openTickwave(FLOATS, bytes);
  bytes.reads.length = 0;
  assert.deepEqual(await r.statistics(0, 0, r.info.length, 999_999), { samples: 1_000_000, min: null, mean: null, max: null, integral: null });
  assert.deepEqual(bytes.reads, []);
  same(await r.statistics(0, 0, r.info.length, 1_000_000), { samples: 1_000_000, min: 0, mean: (3.5 + 2 ** -20) / 4, max: 2.5, integral: 250_000 * (3.5 + 2 ** -20) * 1e-4 });
  assert.notDeepEqual(bytes.reads, []);
  // energy's 2,600 in three runs: a bucket at each run's end and the span's two are read.
  const energy = await openTickwave("fixtures/energy.tickwave");
  const all = await energy.statistics(0, 0, energy.info.length, 600);
  assert.equal(all.samples, 2600);
  assert.ok(all.integral !== null);
});

test("an abort stops a span's reads", async () => {
  const r = await openTickwave(FLOATS);
  const stop = new AbortController();
  const asked = r.statistics(0, 0, 1000, ANY, stop.signal);
  stop.abort();
  await assert.rejects(asked, isAbort);
});

test("the line's words: what a channel's unit adds up to over time", async () => {
  const r = await openTickwave("fixtures/energy.tickwave");
  const words = r.info.channels.map((c) => (c.kind === "analog" ? [c.name, c.statistics?.names.join(" "), c.statistics?.unit] : [c.name]));
  assert.deepEqual(words, [["V", "samples min mean max integral", "V·s"], ["I", "samples min mean max charge", "C"], ["range"], ["under_range"], ["DIO0"], ["P", "samples min mean max energy", "J"]]);
});
