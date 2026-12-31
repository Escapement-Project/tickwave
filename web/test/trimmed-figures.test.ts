// What a view that shapes a capture says of a channel it trims, held to the recording that the
// command line writes with the same moves and trims.

import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openTickwave } from "../scripts/node-wasm.ts";
import { samplePlace, valueAt } from "../src/elements/measured.ts";
import { MergedSource } from "../src/merged-source.ts";
import type { PairsAsk, TotalsAsk, TotalsRead } from "../src/pairs.ts";
import { ShapedSource } from "../src/shaped-source.ts";
import type { RecordingInfo, Source } from "../src/source.ts";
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
    for (const word of c.statistics.figures.slice(1)) {
      const want = await file.figures(saved, word, spans, ANY);
      assert.deepEqual([...want].map(Number.isNaN), [false, true, false, false, true]);
      assert.deepEqual(await page.figures(shown, word, spans, ANY), want, `${name} ${word}`);
    }
    assert.equal((await whole(page, { channel: shown, over: spans })).sum, (await whole(asSource(file), { channel: saved, over: spans })).sum);
    assert.deepEqual(await page.statistics(shown, 0, info.length, ANY), await file.statistics(saved, 0, info.length, ANY));
  }
  for (const one of ["V", "I"]) {
    page.keep(keeping(info, { [one]: cut }));
    assert.deepEqual([...(await page.figures(named(info, "P"), "energy", spans, ANY))], Array(5).fill(NaN), one);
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
