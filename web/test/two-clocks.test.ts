// A recording of a merge held at one place and stretched from another, from testdata/view/two-clocks.json.

import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openTickwave } from "../scripts/node-wasm.ts";
import { MergedSource } from "../src/merged-source.ts";
import { ShapedSource } from "../src/shaped-source.ts";
import { channelSampleTick, channelStart, type Source } from "../src/source.ts";
import { ALIKE, alike, driftText, placeOf, stretched, tickAt, type Lie } from "../src/two-clocks.ts";
import { tickwaveCommand } from "./cli.ts";
import { ratio, runTable } from "./tables.ts";

const lie = ([align, stretch]: [number, [number, number]]): Lie => ({ align, stretch: ratio(stretch) });

runTable("two-clocks", {
  stretched: (a) => {
    const { align, stretch } = stretched(lie(a.lie), a.pin, a.at, a.to, a.term);
    return [align, [stretch.num, stretch.den]];
  },
  place: (a) => placeOf(lie(a.lie), a.tick),
  tick: (a) => tickAt(lie(a.lie), a.at),
  drift: (a) => driftText(ratio(a.stretch)),
});

test("let go, a recording's clock runs alike again, and the tick it was held at stays", () => {
  const was: Lie = { align: 187_312_300, stretch: { num: 1_000_038, den: 1_000_000 } };
  const now = alike(was, 22_687_700);
  assert.deepEqual(now.stretch, ALIKE);
  assert.equal(placeOf(now, 22_687_700), placeOf(was, 22_687_700));
});

const FIXTURES = new URL("../fixtures/", import.meta.url).pathname;

/** The two recordings on one axis as the page previews them, the second at `lie`. */
async function previewed(lie: Lie) {
  const inputs = await Promise.all(["identify-swd", "energy"].map(async (stem) => {
    const source = await openTickwave(join(FIXTURES, `${stem}.tickwave`));
    return { source: source as unknown as Source, info: source.info, stem };
  }));
  const merged = new MergedSource(inputs);
  const shaped = new ShapedSource(merged, merged.mergedInfo);
  merged.mergedInfo.channels.forEach((_, i) => merged.origin(i).input === 1 && shaped.lay(i, lie));
  return shaped;
}

test("a recording stretched is shown where tickwave merge writes it", async (t) => {
  const dir = mkdtempSync(join(tmpdir(), "tickwave-two-clocks-"));
  t.after(() => rmSync(dir, { recursive: true }));
  for (const [num, den] of [[1_000_250, 1_000_000], [9, 10], [52_562_279, 52_560_677]]) {
    const out = join(dir, `${num}.tickwave`);
    // 1 ms is 12,000,000 ticks of the two's axis.
    execFileSync(...tickwaveCommand("merge", ...["identify-swd", "energy"].map((s) => join(FIXTURES, `${s}.tickwave`)), "--align", "2=1ms", "--stretch", `2=${num}/${den}`, "-o", out), { stdio: "ignore" });
    const written = await openTickwave(out);
    const [info, shown] = [written.info, await previewed({ align: 12_000_000, stretch: { num, den } })];
    const seen = shown.shapedInfo;
    assert.deepEqual(seen.sources?.map((s) => s.stretch), info.sources?.map((s) => s.stretch));
    for (const [i, c] of seen.channels.entries()) {
      const k = info.channels.findIndex((o) => o.name === c.name);
      const as = info.channels[k];
      if (c.kind === "digital" && as.kind === "digital") {
        assert.deepEqual([channelStart(c), c.end], [channelStart(as), as.end], c.name);
        const [mine, theirs] = await Promise.all([shown.edges(i, 0, c.end), written.edges(k, 0, as.end)]);
        assert.deepEqual([...mine.ticks], [...theirs.ticks], c.name);
        const [a, b] = [Math.round(c.end / 3), Math.round(c.end / 2)];
        assert.equal(await shown.edgeCount(i, a, b), await written.edgeCount!(k, a, b), c.name);
      } else if (c.kind === "analog" && as.kind === "analog") {
        for (const s of [0, 1, 1000, c.count - 1]) assert.equal(channelSampleTick(c, s), channelSampleTick(as, s), `${c.name}, sample ${s}`);
      }
    }
  }
});
