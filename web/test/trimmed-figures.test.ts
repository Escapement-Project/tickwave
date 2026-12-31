// What a view that shapes a capture says of a channel it trims, held to the recording that the
// command line writes with the same moves and trims.

import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openTickwave } from "../scripts/node-wasm.ts";
import { between, cyclesOver, edgesIn, periodPlace, pulseAt, samplePlace, valueAt, type Read } from "../src/elements/measured.ts";
import { digitalCells, noteOf } from "../src/elements/measure-rows.ts";
import { MergedSource } from "../src/merged-source.ts";
import type { PairsAsk, TotalsAsk, TotalsRead } from "../src/pairs.ts";
import { ShapedSource } from "../src/shaped-source.ts";
import type { DigitalChannel, RecordingInfo, Source } from "../src/source.ts";
import { tickwaveCommand } from "./cli.ts";

const OUT = mkdtempSync(join(tmpdir(), "tickwave-kept-"));
after(() => rmSync(OUT, { recursive: true, force: true }));
const ANY = 1e9;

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

async function written(...args: string[]): Promise<Opened> {
  const path = join(OUT, `${args.length} ${args[0]}.tickwave`);
  execFileSync(...tickwaveCommand(...args, "-o", path), { stdio: ["ignore", "ignore", "pipe"] });
  return openTickwave(path);
}

async function whole(s: Pick<Source, "totals">, ask: Omit<TotalsAsk, "atMost">): Promise<TotalsRead> {
  const reading = await s.totals!({ ...ask, atMost: ANY });
  for (;;) {
    const read = await reading.on();
    if (read.done) return read;
  }
}

const named = (info: RecordingInfo, name: string) => info.channels.findIndex((c) => c.name === name);
const keeping = (info: RecordingInfo, keeps: Readonly<Record<string, readonly [number, number]>>) =>
  info.channels.map(({ name }) => (keeps[name] ? { from: keeps[name][0], to: keeps[name][1] } : null));

test("a trimmed channel's figures in a merge are the merged file's, from the first sample after the cut on, and a power's where both its channels are trimmed", async () => {
  // V, I and their power P: a sample every 10 µs, 120,000 of the merge's ticks, cut between two.
  const inputs = ["fixtures/identify-swd.tickwave", "fixtures/energy.tickwave"] as const;
  const [swd, energy] = await Promise.all(inputs.map((path) => openTickwave(path)));
  const merged = new MergedSource([{ source: asSource(swd), info: swd.info, stem: "swd" }, { source: asSource(energy), info: energy.info, stem: "energy" }]);
  const info = merged.mergedInfo;
  assert.deepEqual(info.timebase, { num: 12e9, den: 1 });
  const cut = [5003 * 12_000, 5057 * 12_000] as const;
  const page = new ShapedSource(merged, info);
  const keep = (...names: string[]) => names.flatMap((name) => ["--keep", `${name}=5003us..5057us`]);
  const file = await written("merge", ...inputs, ...keep("V", "I"));
  // Over all that is left, before the first sample left, over it and what is before it, past the cut.
  const spans = Float64Array.from([5000, 5100, 5003, 5010, 5004, 5013, 5050, 5060, 5057, 5080], (us) => us * 12_000);
  assert.equal(page.keep(keeping(info, { V: cut, I: cut })), true);
  for (const name of ["V", "I", "P"]) {
    const [shown, saved] = [named(info, name), named(file.info, name)];
    const c = file.info.channels[saved];
    assert.ok(c.kind === "analog" && c.statistics);
    for (const figure of [1, 2, 3, 4]) {
      const want = await file.figures(saved, figure, spans, ANY);
      assert.deepEqual([...want].map(Number.isNaN), [false, true, false, false, true]);
      assert.deepEqual(await page.figures(shown, figure, spans, ANY), want, `${name} ${c.statistics.figures[figure]}`);
    }
    assert.equal((await whole(page, { channel: shown, over: spans })).sum, (await whole(asSource(file), { channel: saved, over: spans })).sum);
    assert.deepEqual(await page.statistics(shown, 0, info.length, ANY), await file.statistics(saved, 0, info.length, ANY));
  }
  for (const one of ["V", "I"]) {
    page.keep(keeping(info, { [one]: cut }));
    assert.deepEqual([...(await page.figures(named(info, "P"), 4, spans, ANY))], Array(5).fill(NaN), one);
    const other = one === "V" ? "I" : "V";
    assert.equal(page.kept(named(info, other)), null);
  }
});

test("pairs come to what they do in the file, moved and trimmed", async () => {
  // A current of its own each microsecond, and a wire high for 3 of every 7.
  const rows = Array.from({ length: 7000 }, (_, i) => `${(i / 1e6).toFixed(6)},${Number(i % 7 > 0 && i % 7 < 4)},${((i * 48271) % 30_011) / 1e6}`);
  const csv = join(OUT, "wakes.csv");
  writeFileSync(csv, `Time [s],WAKE,I [A]\n${rows.join("\n")}\n`);
  const [r, file] = [await written("convert", "csv", csv), await written("convert", "csv", csv, "--offset", "I=100us", "--keep", "I=1002us..5005us")];
  const [WAKE, I] = [named(r.info, "WAKE"), named(r.info, "I")];
  assert.equal(r.info.timebase.num / r.info.timebase.den, 1e6);
  const page = new ShapedSource(asSource(r), r.info);
  page.setOffset(I, 100);
  page.keep(keeping(r.info, { I: [1002, 5005] }));
  const ask: PairsAsk = { ends: [{ channel: WAKE, kind: "rise" }, { channel: WAKE, kind: "fall" }], start: Number.MIN_SAFE_INTEGER, end: Number.MAX_SAFE_INTEGER, shape: [] };
  const shape = [{ channel: I, by: 100, keep: [1002, 5005] as const }];
  const want = await whole(asSource(file), { channel: I, over: ask });
  assert.ok(want.sum! > 0);
  assert.deepEqual(await whole(page, { channel: I, over: { ...ask, shape } }), want);
  // A cursor reads the samples at 1,002 and 5,004, moved, and none around them.
  const l = { info: page.shapedInfo, source: page };
  for (const tick of [1101, 1102, 5104, 5105]) assert.equal(await valueAt(l, I, tick), await valueAt({ info: file.info, source: asSource(file) }, I, tick), `${tick}`);
  assert.deepEqual([await valueAt(l, I, 1101), await valueAt(l, I, 5105)], [null, null]);
});

/** What the list A to B says of wire `name` over each of `spans`, from either edge, and where it takes
 * the view for its shortest period and its longest. */
async function does({ info, source }: Read, name: string, spans: readonly (readonly [number, number])[]) {
  const i = named(info, name);
  const c = info.channels[i] as DigitalChannel;
  const over = async ([start, end]: readonly [number, number], from: "rise" | "fall") => {
    const read = await between({ info, source }, i, { start, end }, from);
    // Those a selection's event has are counted by themselves.
    assert.equal(await edgesIn({ info, source }, i, { start, end }), read?.edges ?? 0);
    assert.equal((await cyclesOver({ info, source }, i, { start, end }, from)).starts, read?.cycles.starts ?? 0);
    const says = digitalCells(c, read, from, info.timebase).map((cell) => cell.says.replaceAll("\u00a0", " "));
    const places = read && [periodPlace(c, read.cycles, "shortest"), periodPlace(c, read.cycles, "longest")];
    return { says: [...says, noteOf(c, read?.gaps ?? 0)].join(" | "), places };
  };
  return Promise.all(spans.flatMap((s) => [over(s, "rise"), over(s, "fall")]));
}
const NOTHING = "– | – | – | – | – | – | ";

test("a wire does from A to B what it does in the file, moved and cut on an edge at either end", async () => {
  // It rises at 100 µs and every 200 from there, for 100. The file starts with E.
  const csv = join(OUT, "clock.csv");
  writeFileSync(csv, `Time [s],D,E\n${Array.from({ length: 1200 }, (_, i) => `${(i / 1e6).toFixed(6)},${Math.floor(i / 100) % 2},${Number(i > 5)}`).join("\n")}\n`);
  const [r, saved] = [await written("convert", "csv", csv), await written("convert", "csv", csv, "--offset", "D=30us", "--keep", "D=300us..900us")];
  const page = new ShapedSource(asSource(r), r.info);
  page.setOffset(0, 30);
  page.keep(keeping(r.info, { D: [300, 900] }));
  const [shown, file] = [{ info: page.shapedInfo, source: page }, { info: saved.info, source: asSource(saved) }];
  // Over it all, to the cut's end, from inside to past it, inside, over its end, before it and after.
  const spans = [[0, 1200], [100, 930], [500, 1000], [440, 480], [929, 931], [0, 330], [930, 1100]] as const;
  const says = await does(shown, "D", spans);
  assert.deepEqual(says, await does(file, "D", spans));
  assert.equal(says[0].says, "6 | 3 | 200 µs | 200 µs | 200 µs | 5.00 kHz | ");
  assert.equal(says[6].says, "stays low | ");
  assert.deepEqual(says.slice(10).map((s) => s.says), Array(4).fill(NOTHING));
  for (const tick of [329, 330, 929, 930]) assert.equal((await pulseAt(shown, 0, tick)) === null, (await pulseAt(file, 0, tick)) === null, `${tick}`);
  assert.deepEqual([await pulseAt(shown, 0, 329), await pulseAt(shown, 0, 930)], [null, null]);
});

for (const { path, name, keeps, gaps } of [
  { path: "fixtures/energy.tickwave", name: "DIO0", keeps: [["2ms", "10200us"], ["10200us", "20ms"], ["10100us", "10400us"]], gaps: [[10_000, 10_500]] },
  // Its gaps are in pages.
  { path: "fixtures/paged-gaps.tickwave", name: "A", keeps: [["13us", "101us"], ["101us", "300us"], ["12600ns", "13400ns"]], gaps: [[12.5, 13.5], [100.5, 101.5]] },
]) {
  test(`${name} cut in a gap does what it does in the merged file, which doesn't have that gap`, async () => {
    const inputs = ["fixtures/identify-swd.tickwave", path] as const;
    const [swd, r] = await Promise.all(inputs.map((p) => openTickwave(p)));
    const merged = new MergedSource([{ source: asSource(swd), info: swd.info, stem: "swd" }, { source: asSource(r), info: r.info, stem: "other" }]);
    const info = merged.mergedInfo;
    const us = info.timebase.num / info.timebase.den / 1e6;
    const page = new ShapedSource(merged, info);
    // Up to each gap, in it, from it on, over it, and over everything.
    const spans = [...gaps.flatMap(([a, b]) => [[a - 9, a], [a + 0.1, a + 0.3], [b, b + 9], [a - 9, b + 9]]), [0, 1e6]].map(([a, b]) => [Math.round(a * us), Math.round(b * us)] as const);
    const nothing: number[] = [];
    for (const [from, to] of keeps) {
      const ticks = [from, to].map((s) => Number.parseFloat(s) * us * (s.endsWith("ms") ? 1000 : s.endsWith("ns") ? 0.001 : 1)) as [number, number];
      page.keep(keeping(info, { [name]: ticks }));
      const says = await does({ info: page.shapedInfo, source: page }, name, spans);
      const saved = await written("merge", ...inputs, "--keep", `${name}=${from}..${to}`);
      if (named(saved.info, name) >= 0) assert.deepEqual(says, await does({ info: saved.info, source: asSource(saved) }, name, spans), `${from}..${to}`);
      nothing.push(says.filter((s) => s.says === NOTHING).length);
    }
    assert.ok(nothing[0] > 0 && nothing[0] < 2 * spans.length && nothing[1] > 0 && nothing[1] < 2 * spans.length);
    assert.equal(nothing[2], 2 * spans.length, "a gap is all that is left");
  });
}

test("the place of a figure is among the samples kept", async () => {
  const csv = join(OUT, "twice.csv");
  writeFileSync(csv, `Time [s],I [A]\n${Array.from({ length: 100 }, (_, i) => `${(i / 1e6).toFixed(6)},${i % 20 === 5 ? 3 : 1}`).join("\n")}\n`);
  const r = await written("convert", "csv", csv);
  const page = new ShapedSource(asSource(r), r.info);
  const at = () => samplePlace({ info: page.shapedInfo, source: page }, 0, { start: 0, end: 100 }, 3);
  assert.equal(await at(), 5);
  const was = page.shapedInfo;
  assert.equal(page.keep([{ from: 30, to: 90 }]), true);
  assert.equal(page.keep([{ from: 30, to: 90 }]), false);
  assert.notEqual(page.shapedInfo, was);
  assert.equal(await at(), 45);
});
