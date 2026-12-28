// Times within one channel come from its source's ticks (FORMAT.md, "Sources"). Each recording here
// is merged with another and stretched, so its ticks last more or less than one of the merged
// recording's, and its figures are held to those of the recording as it was before: the same
// ticks, each `m` as long. The merge runs through the CLI, the reading through the WASM module and
// the page's own sources over it.

import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openTickwave } from "../scripts/node-wasm.ts";
import { MergedSource } from "../src/merged-source.ts";
import { MemorySource } from "../src/memory-source.ts";
import { completePulse, knownSpan, pulseFigures, pulseFromEdges, type Pulse } from "../src/probe.ts";
import { measureReading } from "../src/readouts.ts";
import { ShapedSource } from "../src/shaped-source.ts";
import { axisTick, inChannel, mapOf, sourceEdges, spanned, type DigitalChannel, type RecordingInfo, type Source } from "../src/source.ts";
import { tickwaveCommand } from "./cli.ts";
import { periodsOf } from "./sorted-periods.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const OUT = mkdtempSync(join(tmpdir(), "tickwave-source-ticks-"));
after(() => rmSync(OUT, { recursive: true, force: true }));

/** Parts in a million a source is slowed by. Shortened by the second, the fixtures' gaps and data end
 * on source ticks that share the axis's with the one before; lengthened by the first and merged by
 * the page at `FAST`, on ticks the merge's rounding moves. */
const STRETCHES = [329_703, -300_007];
/** A prime, whose multiple with the fixtures' rate passes 2^53, so the page's merge ticks at it. */
const FAST = 1_370_000_003;

/** `fixture` merged after identify-swd, `ppm` slower than it states, with `more` for the merge. */
function stretched(fixture: string, ppm: number, ...more: string[]): string {
  const out = join(OUT, `${fixture}${ppm}${more.length}.tickwave`);
  const args = ["merge", "web/fixtures/identify-swd.tickwave", `web/fixtures/${fixture}.tickwave`, "-o", out, "--stretch", `2=${ppm > 0 ? "+" : ""}${ppm}ppm`, ...more];
  execFileSync(...tickwaveCommand(...args), { cwd: REPO, stdio: ["ignore", "ignore", "pipe"] });
  return out;
}

type Opened = Awaited<ReturnType<typeof openTickwave>>;
const asSource = (r: Opened): Source => ({
  info: async () => r.info,
  edges: (c, s, e, signal) => r.edges(c, s, e, signal),
  edgeCount: (c, s, e, signal) => r.edgeCount(c, s, e, signal),
  cycles: (c, ask, signal) => r.cycles(c, ask, signal),
  overview: (c, s, e, b, signal) => r.overview(c, s, e, b, signal),
  samples: (c, s, e, signal) => r.samples(c, s, e, signal),
  prefetch: async () => {},
});

/** The pulse at axis tick `t` of channel `index`, found from no edge in hand but those at `t`, as
 * cursor A reads one, with its channel as the span there sees it. */
async function pulseAt(source: Source, info: RecordingInfo, index: number, t: number): Promise<{ c: DigitalChannel; pulse: Pulse } | null> {
  const e = await source.edges(index, t, t + 1);
  const c = spanned(info.channels[index], e.listed);
  if (c.kind !== "digital" || !inChannel(c, t)) return null;
  const known = knownSpan(c, t);
  return { c, pulse: await completePulse(source, index, c, pulseFromEdges(e, c, t, t + 1, known, t), t, known) };
}

/** A pulse's edges in their source's ticks. */
const own = (p: Pulse) => [p.level, p.start?.source ?? null, p.end?.source ?? null, p.next?.source ?? null];

for (const fixture of ["identify-swd.4k", "middle-gap", "leading-gap", "paged-gaps"]) {
  for (const ppm of STRETCHES) {
    test(`${fixture}, stretched ${ppm} ppm, reads its pulses, periods and measures as it did before, each tick m as long`, async () => {
      const alone = await openTickwave(`fixtures/${fixture}.tickwave`);
      const merged = await openTickwave(stretched(fixture, ppm));
      const before = asSource(alone);
      const inner = asSource(merged);
      const moved = new ShapedSource(inner, merged.info);
      const fast = new MemorySource({ title: "", timebase: { num: FAST, den: 1 }, length: 10, channels: [{ kind: "digital", name: "F", end: 10, initial: 0, ticks: Float64Array.from([1]) }] });
      const page = new MergedSource([
        { source: inner, info: merged.info, stem: "a" },
        { source: fast, info: await fast.info(), stem: "b" },
      ]);
      assert.deepEqual(page.ratios[0], { num: FAST, den: 1e9 });
      let read = 0;
      for (const [c, channel] of alone.info.channels.entries()) {
        if (channel.kind !== "digital") continue;
        const index = merged.info.channels.findIndex((x) => x.source === 1 && x.sourceName === channel.sourceName);
        moved.setOffset(index, 12_345);
        const from = channel.start ?? 0;
        const mapped = merged.info.channels[index];
        assert.ok(mapped.kind === "digital");
        const m = mapOf(mapped).m;
        assert.deepEqual(m, { num: 1e6 + ppm, den: 1e6 });
        const at = (k: number) => axisTick(mapOf(mapped), k);
        const scaled = (t: number) => Number((BigInt(t) * BigInt(page.ratios[0].num)) / BigInt(page.ratios[0].den));
        // Each source, its info, and where source tick `k` lies on its axis.
        const three: [Source, RecordingInfo, (k: number) => number][] = [
          [inner, merged.info, at],
          [moved, moved.shapedInfo, (k) => at(k) + 12_345],
          [page, page.mergedInfo, (k) => scaled(at(k))],
        ];
        // Ticks spread over the data, and over its first thousandth.
        for (const k of [1, 1000].flatMap((n) => Array.from({ length: 12 }, (_, i) => from + Math.floor(((channel.end - from) * (2 * i + 1)) / 24 / n)))) {
          const want = await pulseAt(before, alone.info, c, k);
          const to = Math.min(channel.end, k + 40_000_000);
          const edges = await sourceEdges(before, c, channel, k, to);
          for (const [source, info, on] of three) {
            const got = await pulseAt(source, info, index, on(k));
            const where = `channel ${c}, tick ${k}`;
            assert.deepEqual(got && own(got.pulse), want && own(want.pulse), where);
            if (got && want) {
              const [now, then] = [knownSpan(got.c, on(k)), knownSpan(want.c, k)];
              // A gap ends the span at the first source tick that shares the axis tick it starts at,
              // or at the one before, where a merge rounds that axis tick again.
              let end = then.end.source;
              while (then.end.axis < channel.end && on(end - 1) === on(then.end.source)) end--;
              if (source === page && now.end.source < end) end--;
              assert.deepEqual([now.start.source, now.end.source], [then.start.source, end], where);
              const figures = pulseFigures(got.pulse, info.timebase, now, mapOf(got.c).m);
              const known = { ...then, end: { axis: end, source: end } };
              assert.deepEqual(figures, pulseFigures(want.pulse, merged.info.timebase, known, m), where);
              read++;
            }
            const now = await sourceEdges(source, index, info.channels[index], on(k), on(to));
            assert.deepEqual([now.level, Array.from(now.ticks), now.gapEnds], [edges.level, Array.from(edges.ticks), edges.gapEnds], where);
            assert.deepEqual(await periodsOf(source, index, on(k), on(to)), await periodsOf(before, c, k, to), where);
            for (const what of ["rate", "period", "duration"] as const) assert.deepEqual(measureReading(what, now, info.timebase), measureReading(what, { ...edges, m }, merged.info.timebase), where);
          }
        }
      }
      assert.ok(read > 30, `${read} pulses`);
    });
  }
}

test("a channel cut to start in a gap, its gaps in pages, has where its level is first known in its source's ticks", async () => {
  // A isn't known from its tick 4,500 to 5,500; cut to start at 5,000, it is known from 5,500,
  // which lies at 3,849 as 5,499 does.
  const r = await openTickwave(stretched("paged-gaps", STRETCHES[1], "--keep", "A=5us..1ms"));
  const index = r.info.channels.findIndex((c) => c.name === "A");
  const a = r.info.channels[index];
  assert.ok(a.kind === "digital" && a.paged);
  const at = (k: number) => axisTick(mapOf(a), k);
  assert.deepEqual([at(5_499), at(5_500)], [3_849, 3_849]);
  const c = spanned(a, (await r.edges(index, at(5_000), at(7_000))).listed);
  assert.ok(c.kind === "digital");
  assert.deepEqual(knownSpan(c, at(6_000)).start, { axis: 3_849, source: 5_500 });
});
