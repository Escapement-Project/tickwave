// What the rows of the list A to B say of what is read of their channels, the room their columns
// hold for it, and the table a copy takes.

import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { analogCells, analogHeads, copiedTable, digitalCells, digitalHeads, mayNote, noteOf, pulseCells, widestAnalog, widestDigital, widestPulse, type Cell, type Copied } from "../src/elements/measure-rows.ts";
import { between, pulseAt, valueAt } from "../src/elements/measured.ts";
import { pulseFigures } from "../src/probe.ts";
import type { AnalogChannel, DigitalChannel, Source, SpanStatistics } from "../src/source.ts";
import { openTickwave } from "../scripts/node-wasm.ts";
import { tickwaveCommand } from "./cli.ts";

const OUT = mkdtempSync(join(tmpdir(), "tickwave-measure-rows-"));
after(() => rmSync(OUT, { recursive: true, force: true }));
const MERGED = join(OUT, "merged.tickwave");
execFileSync(...tickwaveCommand("merge", "web/fixtures/identify-swd.tickwave", "web/fixtures/energy.tickwave", "-o", MERGED), { cwd: new URL("../..", import.meta.url).pathname, stdio: ["ignore", "ignore", "pipe"] });

const ANY = 1e9;
const plain = (s: string) => s.replaceAll("\u00a0", " ");
const says = (cells: readonly Cell[]) => cells.map((c) => plain(c.says)).filter((s) => s !== "").join(" | ");

/** What each row of a recording says from tick `start` to `end`, and with a cursor at `start`
 * alone. An analog row ends with how many samples its mean is of. */
async function rows(path: string, start: number, end: number): Promise<{ both: Record<string, string>; one: Record<string, string> }> {
  const r = await openTickwave(path);
  const l = { info: r.info, source: r as unknown as Source };
  const [both, one]: Record<string, string>[] = [{}, {}];
  for (const [i, c] of r.info.channels.entries()) {
    if (c.kind === "analog") {
      const at = [await valueAt(l, i, start), await valueAt(l, i, end)];
      const cells = analogCells(c, { at, statistics: await l.source.statistics!(i, start, end, ANY) }, ANY);
      both[c.name] = `${says(cells)}, ${cells[4].title}`;
      one[c.name] = says(analogCells(c, { at: at.slice(0, 1), statistics: undefined }, ANY));
    } else if (c.kind === "digital") {
      const read = await between(l, i, { start, end }, "rise");
      const [edges, , ...rest] = digitalCells(c, read, "rise", r.info.timebase);
      both[c.name] = [says([edges, ...rest]), noteOf(c, read?.gaps ?? 0)].filter((s) => s !== "").join(", ");
      one[c.name] = says(pulseCells((await pulseAt(l, i, start))?.() ?? null));
    }
  }
  return { both, one };
}

// The figures are those the readout under the plot had, which this list took the place of: taken
// from its last build over the same spans. It had no count of rises.
test("the rows say what the readout before them did, to the last digit: of a merge of two sources", async () => {
  assert.deepEqual(await rows(MERGED, 72_000_000, 312_000_000), {
    both: {
      V: "3.300 V | 3.290 V | 3.285 V | 3.302 V | 3.294 V, of 1,717 samples",
      I: "1.000 mA | 1.500 mA | 1.000 mA | 1.751 mA | 1.362 mA | 23.38 µC, of 1,717 samples",
      P: "3.301 mW | 4.936 mW | 3.300 mW | 5.756 mW | 4.485 mW | 76.99 µJ, of 1,717 samples",
      SWCLK: "stays high",
      SWDIO: "stays high",
      range: "2 | fewer than two rising edges",
      under_range: "2 | fewer than two rising edges",
      DIO0: "2 | fewer than two rising edges, 1 gap in span",
    },
    one: {
      V: "3.300 V",
      I: "1.000 mA",
      P: "3.301 mW",
      SWCLK: "high | at least 376.719436 ms",
      SWDIO: "high | at least 376.845415 ms",
      range: "high | 9.58333 ms | 104.3478 Hz | 16.87500 ms | 59.25926 Hz | 56.79012 %",
      under_range: "low | 14.57500 ms | 68.61063 Hz | 14.59500 ms | 68.51662 Hz | 0.13703 %",
      DIO0: "high | 4.16667 ms | 240.0000 Hz",
    },
  });
});

test("and over one sample, of a current and an energy", async () => {
  const { both } = await rows(MERGED, 1_000_003, 1_000_015);
  assert.equal(both.I, "1.000 mA | 1.000 mA | 1.000 mA | 1.000 mA | 1.000 mA | 1.000 pC, of 1 sample");
  assert.equal(both.P, "3.303 mW | 3.303 mW | 3.303 mW | 3.303 mW | 3.303 mW | 3.303 pJ, of 1 sample");
});

test("and of a recording with gaps, those its info states and those in pages", async () => {
  const middle = await rows("fixtures/middle-gap.tickwave", 395_000, 700_000);
  assert.deepEqual(middle.both, { A: "40 | 10.000 µs | 10.000 µs | 10.000 µs | 100.0000 kHz, 1 gap in span", B: "stays low" });
  const inside = await rows("fixtures/middle-gap.tickwave", 600_001, 611_999);
  assert.deepEqual([inside.both.A, inside.one.A], ["0 | fewer than two rising edges, 1 gap in span", "not recorded here"], "no level is said to stay where samples were lost");
  const paged = await rows("fixtures/paged-gaps.tickwave", 0, 999_999);
  assert.deepEqual(paged.both, { A: "498 | 4.000 µs | 4.000 µs | 4.000 µs | 250.00 kHz, 100 gaps in span", B: "2 | fewer than two rising edges" });
});

test("and of a current and what its instrument put beside it, past whose end there is no value", async () => {
  assert.deepEqual((await rows("fixtures/energy.tickwave", 0, 2_879_999)).both, {
    V: "3.300 V | – | 3.285 V | 3.302 V | 3.293 V, of 2,600 samples",
    I: "1.000 mA | – | 1.000 mA | 1.751 mA | 1.375 mA | 35.76 µC, of 2,600 samples",
    P: "3.300 mW | – | 3.300 mW | 5.756 mW | 4.529 mW | 117.7 µJ, of 2,600 samples",
    range: "3 | 16.87500 ms | 16.87500 ms | 16.87500 ms | 59.25926 Hz",
    under_range: "4 | 14.58500 ms | 14.58500 ms | 14.58500 ms | 68.56359 Hz",
    DIO0: "8 | 1.04167 ms | 1.04167 ms | 4.16667 ms | 384.0000 Hz, 1 gap in span",
  });
});

// Channels made up, each with only what its cells are worked out from.
const TB = { num: 1_000_000_000, den: 1 };
const analog = (over: Partial<AnalogChannel> = {}): AnalogChannel => ({ kind: "analog", name: "I", unit: "A", end: 1_000_000, first: 0, period: { num: 1000, den: 1 }, count: 1000, resolution: null, statistics: { unit: "C", names: ["samples", "min", "mean", "max", "charge"] }, ...over }) as AnalogChannel;
const digital = (over: Partial<DigitalChannel> = {}): DigitalChannel => ({ kind: "digital", name: "D", end: 1_000_000, start: 0, initial: 0, count: 4, ...over }) as unknown as DigitalChannel;
const VOLTS = { unit: "V·s", names: ["samples", "min", "mean", "max", "integral"] } as const;
const of = (min: number, max: number, mean: number, integral: number | null, samples = 5): SpanStatistics => ({ samples, min, max, mean, integral }) as SpanStatistics;

test("a cell still to come has its place, and one there is none of says so; a total stands only where its unit has a name", () => {
  const I = analog();
  const waits = analogCells(I, { at: [undefined, undefined], statistics: undefined }, ANY);
  assert.deepEqual(waits.map((c) => c.says), ["…", "…", "…", "…", "…", "…"]);
  const now = analogCells(I, { at: [0.001, null], statistics: of(NaN, 0.002, 0.0015, 3e-9) }, ANY);
  assert.deepEqual(now.map((c) => plain(c.says)), ["1.000 mA", "–", "–", "2.000 mA", "1.500 mA", "3.000 nC"]);
  assert.deepEqual(now.map((c) => c.goes ?? ""), ["", "", "", "greatest", "", ""], "there is no going to a least there is none of");
  const V = analog({ name: "V", unit: "V", statistics: VOLTS as never });
  assert.equal(analogCells(V, { at: [1, 1], statistics: of(1, 1, 1, 3) }, ANY)[5].says, "");
  assert.deepEqual(analogHeads([V], true), ["at A", "at B", "least", "greatest", "mean", ""]);
  assert.deepEqual(analogHeads([V, I], true).at(-1), "charge");
  assert.equal(analogCells(I, { at: [0.001, 0.0035], statistics: undefined }, ANY)[1].title, "Δ 2.500\u00a0mA from A");
});

test("too many samples are said in the room of what would be worked out of them, with how many there are", () => {
  const cells = analogCells(analog(), { at: [1, 1], statistics: of(0, 0, 0, null, 5_000_000) }, 4_000_000);
  assert.deepEqual(cells.slice(2), [{ says: "too many to read: select at most 4,000,000", title: "5,000,000 samples", wide: 4 }]);
});

test("a stretch with no sample has no total, and periods that take no time no clock: each says so in its place", () => {
  const none = analogCells(analog(), { at: [null, null], statistics: of(NaN, NaN, NaN, 0, 0) }, ANY);
  assert.deepEqual(none.map((c) => c.says), ["–", "–", "–", "–", "–", "–"]);
  // Two rises at one tick of the source.
  const periods = { count: 1, used: 1, runs: 1, sourceMin: 0, sourceMedian: 0, sourceMax: 0, sourceSpan: 0 };
  const read = { edges: 4, gaps: 0, stays: null, cycles: { starts: 2, periods, shortestAt: 5, longestAt: 5 } } as never;
  assert.deepEqual(digitalCells(digital(), read, "rise", TB).map((c) => plain(c.says)), ["4", "2", "0 ns", "0 ns", "0 ns", "–"]);
});

test("periods from fall to fall are named so, in their head and where there are too few", () => {
  const read = { edges: 3, gaps: 0, stays: null, cycles: { starts: 1, periods: null, shortestAt: null, longestAt: null } } as never;
  const last = (from: "rise" | "fall") => digitalCells(digital(), read, from, TB).at(-1)!.says;
  assert.deepEqual([digitalHeads("rise")[1], last("rise"), digitalHeads("fall")[1], last("fall")], ["rises", "fewer than two rising edges", "falls", "fewer than two falling edges"]);
});

test("a line beneath a name has room only where the channel may come to have one", () => {
  assert.deepEqual([noteOf(analog({ unit: "" }), 0), noteOf(digital(), 0), noteOf(digital(), 1), noteOf(digital(), 1200)], ["no unit", "", "1 gap in span", "1,200 gaps in span"]);
  const gappy = digital({ gaps: [{ start: 1, end: 2 }] as never });
  assert.deepEqual([mayNote(gappy, true), mayNote(gappy, false), mayNote(digital({ paged: true }), true), mayNote(digital(), true), mayNote(analog(), true), mayNote(analog({ unit: "" }), false)], [true, false, true, false, false, true]);
});

test("a column's room holds every figure over a span as long, or shorter", () => {
  // Figures are tabular, so the most characters are the widest: each figure is held by them.
  const D = digital();
  // Ticks of 1 ns, of 100 µs and of 100 ms, where a shorter time may have the more digits.
  for (const [long, hz] of [[12, 1e9], [999, 1e9], [1000, 1e9], [54_321, 1e9], [1_000_000, 1e9], [999_999_999, 1e9], [12, 1e4], [120, 1e4], [12, 10], [500, 10]]) {
    const TB = { num: hz, den: 1 };
    const [, , period, , , clock] = widestDigital(D, long, TB);
    const there = widestPulse(D, long, TB);
    for (let n = 2; n <= long; n = n * 7 + 3) {
      const periods = { count: 1, sourceMin: n, sourceMax: n, sourceMedian: n, used: 1, runs: 1, sourceSpan: n };
      const cells = digitalCells(D, { edges: 4, gaps: 0, stays: null, cycles: { starts: 2, periods, shortestAt: 0, longestAt: 0 } } as never, "rise", TB);
      assert.ok(cells[2].says.length <= period.length, `${cells[2].says} in ${period}`);
      assert.ok(cells[5].says.length <= clock.length, `${cells[5].says} in ${clock}`);
      const tick = (t: number) => ({ source: t, axis: t });
      const pulse = pulseFigures({ level: 1, start: tick(0), end: tick(n - Math.ceil(n / 4)), next: tick(n) }, TB, { start: tick(0), end: tick(long + 1) }, { num: 1, den: 1 });
      pulseCells(pulse).forEach((c, i) => assert.ok(c.says.length <= there[i].length, `${c.says} in ${there[i]}, column ${i}`));
    }
  }
  const I = analog({ resolution: 1e-9 });
  const range = { lo: -0.0125, hi: 0.0999 };
  const widest = widestAnalog(I, range, true);
  for (const v of [-0.0125, 0.0999, 0.000_001, -0.000_999_999, 0]) {
    const cells = analogCells(I, { at: [v, v], statistics: of(v, v, v, v / 1000) }, ANY);
    cells.forEach((c, i) => assert.ok(c.says.length <= widest[i].length, `${c.says} in ${widest[i]}, column ${i}`));
  }
  assert.equal(widestAnalog(I, range, false).length, 1);
});

/** A row to copy. */
const copied = (channel: AnalogChannel | DigitalChannel, cells: readonly Cell[], note = "", n: number | null = null): Copied => ({ name: channel.name, channel, cells, note, of: n });
const ENDS = { a: "1.500\u00a0µs", b: "2.25\u00a0ms", long: "2.2485\u00a0ms", rate: "444.7\u00a0Hz" };

test("a copy has the units in its heads and plain figures beneath them, each to the digits shown, a block for each unit", () => {
  const I = analog();
  const small = analog({ name: "I2" });
  const V = analog({ name: "V", unit: "V", statistics: VOLTS as never });
  const table = copiedTable(ENDS, [
    copied(I, analogCells(I, { at: [0.0315, -0.0002], statistics: of(-0.0002, 1.25, 0.03, 4.5e-6) }, ANY), "", 5),
    copied(V, analogCells(V, { at: [3.3, null], statistics: of(3, 3.5, 3.25, 1) }, ANY), "", 5),
    copied(small, analogCells(small, { at: [0.000_001, 0.000_001], statistics: of(0, 0, 0, null, 9) }, 4), "", 9),
  ], "rise");
  assert.equal(table, [
    "A (ms)\tB (ms)\tlength (ms)\trate (Hz)",
    "0.001500\t2.25\t2.2485\t444.7",
    "",
    "channel\tat A (A)\tat B (A)\tleast (A)\tgreatest (A)\tmean (A)\tcharge (µC)\tsamples\tnote",
    "I\t0.03150\t-0.0002000\t-0.0002000\t1.250\t0.03000\t4.500\t5\t",
    "I2\t0.000001000\t0.000001000\t\t\t\t\t9\ttoo many to read: select at most 4",
    "",
    "channel\tat A (V)\tat B (V)\tleast (V)\tgreatest (V)\tmean (V)\tsamples\tnote",
    "V\t3.300\t\t3.000\t3.500\t3.250\t5\t",
    "",
  ].join("\n"));
});

test("a copy of values with no unit has a hyphen for the minus, which a spreadsheet reads as a number's", () => {
  const X = analog({ name: "X", unit: "", statistics: undefined });
  const lines = copiedTable(ENDS, [copied(X, analogCells(X, { at: [-3.3, 2], statistics: null }, ANY))], "rise").split("\n").slice(3, 5);
  assert.deepEqual(lines, ["channel\tat A\tat B\tleast\tgreatest\tmean\tsamples\tnote", "X\t-3.300\t2.000\t\t\t\t\t"]);
});

test("a copy of values with no unit gives all of a column in the unit its head names, those shown without a prefix too", () => {
  const X = analog({ name: "X", unit: "", statistics: undefined });
  const row = (a: number, b: number) => copied(X, analogCells(X, { at: [a, b], statistics: null }, ANY));
  const at = (...of: Copied[]) => copiedTable(ENDS, of, "rise").split("\n").slice(3, -1).map((l) => l.split("\t").slice(1, 3).join(" "));
  assert.equal(plain(analogCells(X, { at: [0.0015], statistics: null }, ANY)[0].says), "1.500 m");
  assert.deepEqual(at(row(3.3, 0.0015)), ["at A at B", "3.300 0.001500"]);
  assert.deepEqual(at(row(0.0033, 0.0015)), ["at A (m) at B (m)", "3.300 1.500"]);
  assert.deepEqual(at(row(3300, 2.5)), ["at A (k) at B (k)", "3.300 0.002500"]);
});

test("a copy of the wires has counts without separators, periods in ms and clocks in Hz, and words in the note", () => {
  const D = digital();
  const periods = { count: 1499, sourceMin: 1000, sourceMax: 2500, sourceMedian: 1000, used: 1499, runs: 1, sourceSpan: 1_499_000 };
  const cells = digitalCells(D, { edges: 3000, gaps: 2, stays: null, cycles: { starts: 1500, periods, shortestAt: 0, longestAt: 0 } } as never, "fall", TB);
  const still = digitalCells(D, { edges: 0, gaps: 0, stays: 1, cycles: { starts: 0, periods: null } } as never, "fall", TB);
  const lines = copiedTable(ENDS, [copied({ ...D, name: "a\tb" } as DigitalChannel, cells, "2 gaps in span", 1499), copied(D, still)], "fall").split("\n").slice(3);
  assert.deepEqual(lines, [
    "channel\tedges\tfalls\tshortest (ms)\tmedian (ms)\tlongest (ms)\tclock (Hz)\tperiods\tnote",
    "a b\t3000\t1500\t0.001000\t0.001000\t0.002500\t1000000.0\t1499\t2 gaps in span",
    "D\t\t\t\t\t\t\t\tstays high",
    "",
  ]);
});

test("a copy at one cursor has its time, each channel's value and the pulse there, the level a word", () => {
  const D = digital();
  const I = analog();
  const pulse = pulseCells({ level: "low", width: "at least 1.2\u00a0ms", inverseWidth: null, period: null, frequency: null, duty: null } as never);
  const whole = pulseCells({ level: "high", width: "4.00\u00a0µs", inverseWidth: "250\u00a0kHz", period: "8.00\u00a0µs", frequency: "125\u00a0kHz", duty: "50.0\u00a0%" } as never);
  const table = copiedTable({ a: ENDS.a, b: null, long: null, rate: null }, [copied(I, analogCells(I, { at: [0.0315], statistics: undefined }, ANY)), copied(D, whole), copied(D, pulse), copied(D, pulseCells(null))], "rise");
  assert.equal(table, [
    "A (ms)",
    "0.001500",
    "",
    "channel\tat A (mA)\tnote",
    "I\t31.50\t",
    "",
    "channel\tlevel\twidth (ms)\t1/width (Hz)\tperiod (ms)\tfrequency (Hz)\tduty (%)\tnote",
    "D\thigh\t0.00400\t250000\t0.00800\t125000\t50.0\t",
    "D\tlow\t1.2\t\t\t\t\tat least",
    "D\t\t\t\t\t\t\tnot recorded here",
    "",
  ].join("\n"));
});
