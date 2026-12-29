// How an analog channel goes between two levels, as the page's sources give it: of a voltage whose
// slopes are a whole number of samples long, so each figure is worked out by hand, the same as
// crates/viewer/src/capture/tests/rising.rs times.

import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openTickwave } from "../scripts/node-wasm.ts";
import { MergedSource } from "../src/merged-source.ts";
import { ShapedSource } from "../src/shaped-source.ts";
import type { RecordingInfo, Source, Swings } from "../src/source.ts";
import { MemoryBytes, type Bytes } from "../src/wasm/bytes.ts";
import { tickwaveCommand } from "./cli.ts";
import { copiedTable } from "../src/elements/measure-rows.ts";
import { swingCells, swingPlace, swingsCopied, turnedBack, untimed, widestSwing } from "../src/elements/swing-rows.ts";
import type { AnalogChannel } from "../src/source.ts";
import { saleaeAnalog, slopes } from "./saleae.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const OUT = mkdtempSync(join(tmpdir(), "tickwave-swings-"));
after(() => rmSync(OUT, { recursive: true, force: true }));
const tickwave = (...args: string[]) => execFileSync(...tickwaveCommand(...args), { cwd: REPO, stdio: ["ignore", "ignore", "pipe"] });
const ANY = 1e9;
const TENTHS = ["10 %", "90 %"] as const;

function made(name: string, rate: number, volts: Float32Array): string {
  const [dir, to] = [join(OUT, name), join(OUT, `${name}.tickwave`)];
  mkdirSync(dir);
  writeFileSync(join(dir, "analog_0.bin"), saleaeAnalog(rate, volts));
  tickwave("convert", "saleae", dir, "--channel", "analog_0=OUT", "--unit", "OUT=V", "-o", to);
  return to;
}

/** A sample every tick of 1 us. */
const { volts, starts } = slopes();
const SLOPES = made("slopes", 1_000_000, volts);

type Opened = Awaited<ReturnType<typeof openTickwave>>;
const asSource = (r: Opened): Source => ({
  info: async () => r.info,
  edges: (c, s, e) => r.edges(c, s, e),
  overview: (c, s, e, b) => r.overview(c, s, e, b),
  samples: (c, s, e) => r.samples(c, s, e),
  swings: (c, levels, s, e, atMost) => r.swings(c, levels, s, e, atMost),
  level: async (c, text, shown) => r.level(c, text, shown),
  prefetch: async () => {},
});

/** From the last sample at 100 mV to the first at 900 mV: 8 of a slope's 10, 16 of 20 and 32 of 40.
 * A fall of 5 has no sample at either level but at its ends. `per` ticks to a sample, from `from`. */
function timed(per = 1, from = 0): Swings {
  const at = (slope: number, before: number) => from + (starts[slope] + before) * per;
  return {
    samples: volts.length,
    why: null,
    levels: [{ value: 0.1, says: "100\u00a0mV" }, { value: 0.9, says: "900\u00a0mV" }],
    ways: [
      { count: 3, figures: [{ lasts: 8, at: at(2, 1) }, { lasts: 16, at: at(4, 2) }, { lasts: 32, at: at(0, 4) }], back: 1, farthest: { value: Math.fround(0.6), at: from + 35 * per } },
      { count: 3, figures: [{ lasts: 5, at: at(1, 0) }, { lasts: 5, at: at(1, 0) }, { lasts: 8, at: at(3, 1) }], back: 0, farthest: null },
    ],
    open: 0,
    across: 0,
  };
}

test("rises and falls are timed from level to level, and one that turned back is counted apart", async () => {
  const r = await openTickwave(SLOPES);
  assert.deepEqual(await r.swings(0, TENTHS, 0, r.info.length, ANY), timed());
  // To half of the way, the one that turned back at 0.6 V is a rise; the levels are given the other
  // way round.
  const half = await r.swings(0, ["500 mV", "0.1 V"], 0, r.info.length, ANY);
  assert.deepEqual(half.levels?.map((l) => l.says), ["0.1\u00a0V", "500\u00a0mV"]);
  assert.deepEqual([half.ways![0].count, half.ways![0].back], [4, 0]);
  assert.deepEqual(half.ways![0].figures!.map((f) => f.lasts), [4, 4, 16]);
});

test("one that the span cuts off, and one with lost samples in it, is said and not timed", async () => {
  const r = await openTickwave(SLOPES);
  const cut = await r.swings(0, ["0.1 V", "0.9 V"], 0, starts[3] + 5, ANY);
  assert.deepEqual([cut.ways![0].count, cut.ways![1].count, cut.open, cut.across], [2, 1, 1, 0]);
  // crates/format/examples/energy.rs: I goes from 1 mA to 1.75 mA in 100 samples of 10 us and back
  // in one, over and over, and samples are lost twice.
  const energy = await openTickwave("fixtures/energy.tickwave");
  const lost = await energy.swings(1, ["1.05 mA", "1.7 mA"], 0, energy.info.length, ANY);
  assert.deepEqual([lost.ways![0].count, lost.ways![1].count, lost.open, lost.across], [13, 10, 0, 2]);
});

test("where there is nothing to time between, it says why", async () => {
  const r = await openTickwave(SLOPES);
  const why = async (levels: readonly [string, string], start: number, end: number) => {
    const s = await r.swings(0, levels, start, end, ANY);
    assert.deepEqual([s.levels, s.ways], [null, null]);
    return s.why;
  };
  assert.equal(await why(TENTHS, 0, 20), "stays at one value");
  assert.equal(await why(["50 %", "500 mV"], 0, r.info.length), "both levels are the same");
  assert.equal(await why(TENTHS, r.info.length + 10, r.info.length + 20), "no samples here");
});

test("a moved channel's and a merge's are where they are drawn, and take as long", async () => {
  const r = await openTickwave(SLOPES);
  const moved = new ShapedSource(asSource(r), r.info);
  moved.setOffset(0, 700);
  assert.deepEqual(await moved.swings(0, TENTHS, 700, r.info.length + 700, ANY), timed(1, 700));
  // energy's ticks are 96 to one of these.
  const energy = await openTickwave("fixtures/energy.tickwave");
  const merged = new MergedSource([{ source: asSource(energy), info: energy.info, stem: "energy" }, { source: asSource(r), info: r.info, stem: "slopes" }]);
  const out = (info: RecordingInfo) => info.channels.findIndex((c) => c.name === "OUT");
  assert.deepEqual(await merged.swings(out(merged.mergedInfo), TENTHS, 0, r.info.length * 96, ANY), timed(96));
  const file = join(OUT, "merged.tickwave");
  tickwave("merge", "web/fixtures/energy.tickwave", SLOPES, "-o", file);
  const whole = await openTickwave(file);
  assert.deepEqual(await whole.swings(out(whole.info), TENTHS, 0, r.info.length * 96, ANY), timed(96));
  assert.equal(await merged.level(out(merged.mergedInfo), "20", "10 %"), "20\u00a0%");
  assert.equal(await moved.level(0, "half", "10 %"), null);
});

test("a level is read in percent or in the channel's unit, and a number alone is in what stood there", async () => {
  const r = await openTickwave(SLOPES);
  const typed = (text: string, shown: string) => r.level(0, text, shown);
  assert.deepEqual([typed("20", "10\u00a0%"), typed(".8 V", "10\u00a0%"), typed("900", "100\u00a0mV"), typed("0.8 A", "10\u00a0%"), typed("half", "10\u00a0%")], ["20\u00a0%", ".8\u00a0V", "900\u00a0mV", null, null]);
});

test("a span of more samples than were asked for reads none of them, and any other reads all its blocks together", async () => {
  // A table's decimals are kept as codes, so its overview keeps sums, and its statistics read no
  // more than the blocks at the span's ends.
  const [table, path] = [join(OUT, "long.csv"), join(OUT, "long.tickwave")];
  let at = 1;
  const rows = Array.from({ length: 200_000 }, (_, i) => `${(i / 1e6).toFixed(6)},${((at = Math.imul(at, 1_103_515_245) + 12_345) >>> 24) / 100}\n`);
  writeFileSync(table, `Time (s),OUT (V)\n${rows.join("")}`);
  tickwave("convert", "csv", table, "--block-kib", "16", "-o", path);
  const bytes = new MemoryBytes(readFileSync(path), "long");
  let [out, rounds] = [0, 0];
  const counted: Bytes = {
    name: bytes.name,
    tail: (n) => bytes.tail(n),
    async read(from, to) {
      if (out++ === 0) rounds++;
      await new Promise((r) => setTimeout(r, 1));
      const got = await bytes.read(from, to);
      out--;
      return got;
    },
  };
  const r = await openTickwave(path, counted);
  rounds = 0;
  assert.deepEqual(await r.swings(0, TENTHS, 0, r.info.length, 199_999), { samples: 200_000, why: null, levels: null, ways: null, open: 0, across: 0 });
  assert.equal(rounds, 0);
  // These have the index of its blocks and its overview read.
  await r.swings(0, TENTHS, 0, 100, ANY);
  await r.overview(0, 0, r.info.length, 10);
  rounds = 0;
  assert.equal((await r.swings(0, TENTHS, 50_001, 149_999, 200_000)).samples, 99_998);
  assert.equal(rounds, 1);
});

test("they are said as counts, times and what is left out, each figure with where it is, on a merge's axis too", async () => {
  const energy = await openTickwave("fixtures/energy.tickwave");
  const r = await openTickwave(SLOPES);
  const merged = new MergedSource([{ source: asSource(energy), info: energy.info, stem: "energy" }, { source: asSource(r), info: r.info, stem: "slopes" }]);
  const index = merged.mergedInfo.channels.findIndex((c) => c.name === "OUT");
  const c = merged.mergedInfo.channels[index] as AnalogChannel;
  const s = await merged.swings(index, TENTHS, 0, (starts[3] + 5) * 96, ANY);
  const { timebase } = merged.mergedInfo;
  assert.deepEqual(swingCells(s.ways![0], false, c, timebase).map((cell) => [cell.says, cell.goes]), [["8\u00a0µs", "rise-shortest"], ["8\u00a0µs", "rise-median"], ["32\u00a0µs", "rise-longest"]]);
  assert.deepEqual(swingPlace(s, "rise-longest", c), { start: (starts[0] + 4) * 96, end: (starts[0] + 36) * 96 });
  assert.deepEqual(swingPlace(s, "rise-turned", c), { start: 35 * 96, end: 35 * 96 });
  assert.deepEqual([swingPlace(s, "fall-turned", c), swingPlace({ ...s, ways: null }, "rise-median", c)], [null, null]);
  assert.deepEqual(turnedBack(s, c), [{ says: "1 rise", title: "1 rise turned back, at 600\u00a0mV the farthest", goes: "rise-turned" }]);
  assert.deepEqual([untimed(s), untimed({ ...s, across: 1200 }), untimed({ ...s, open: 0 })], ["1 under way at A or B", "1 under way at A or B, 1,200 with lost samples", ""]);
  // Still to come, and none.
  assert.deepEqual(swingCells(undefined, true, c, timebase).map((cell) => cell.says), ["\u2026", "\u2026", "\u2026"]);
  assert.deepEqual(swingCells({ count: 0, figures: null, back: 0, farthest: null }, true, c, timebase).map((cell) => cell.says), ["\u2013", "\u2013", "\u2013"]);
  const [value, count, time] = widestSwing(c, { lo: 0, hi: 1 }, 100_000, timebase);
  assert.ok(value.length >= "900\u00a0mV".length && count === "888 rises" && time.length >= "32\u00a0µs".length);
  // Two samples a rise and a fall, of the 4,000,000 that are read at most.
  const own = r.info.channels[0] as AnalogChannel;
  assert.deepEqual([300, 3000, 1e10].map((long) => widestSwing(own, null, long, r.info.timebase)[1]), ["888 rises", "8,888 rises", "8,888,888 rises"]);
});

test("a copy has them after the channels of their unit, the levels in one unit and the times in ms", async () => {
  const r = await openTickwave(SLOPES);
  const c = r.info.channels[0] as AnalogChannel;
  const s = await r.swings(0, ["200 uV", "0.9 V"], 0, r.info.length, ANY);
  const copied = (cells: readonly { says: string }[], note = "") => ({ name: "OUT", channel: c, cells, note, of: null });
  const table = copiedTable({ a: "1\u00a0µs", b: null, long: null, rate: null }, [copied([])], "rise", swingsCopied(s, c, r.info.timebase).map((cells) => copied(cells, "1 with lost samples")));
  assert.deepEqual(table.split("\n\n")[2].trimEnd().split("\n"), [
    "channel\tgoes\tlow (V)\thigh (V)\tcount\tshortest (ms)\tmedian (ms)\tlongest (ms)\tturned back\tnote",
    "OUT\trise\t0.000200\t0.9\t3\t0.009\t0.018\t0.036\t1\t1 with lost samples",
    "OUT\tfall\t0.000200\t0.9\t3\t0.005\t0.005\t0.009\t0\t1 with lost samples",
  ]);
  assert.deepEqual(swingsCopied({ ...s, ways: null, levels: null }, c, r.info.timebase), []);
});
