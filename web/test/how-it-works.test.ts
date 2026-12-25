// The figures of site/how-it-works/, from the data they carry: what each draws agrees with itself. They
// are held to nothing in the text around them, which can change on its own.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { gunzipSync } from "node:zlib";
import { Recording } from "../../site/how-it-works/trace.ts";

const at = (path: string) => new URL(`../../${path}`, import.meta.url);
const inflated = (name: string) => gunzipSync(readFileSync(at(`site/how-it-works/data/${name}`)));
const recording = new Recording(new Uint8Array(inflated("oscan1.bin.gz")));

test("the edges at the flags are the ones the overview counts there, on every wire", () => {
  let held = 0;
  for (const { spots, levels: [{ bucket, density }] } of recording.channels) {
    for (const { from, to, ticks } of spots) {
      const edges = new Map<number, number>();
      for (const t of ticks) edges.set(Math.floor(t / bucket), (edges.get(Math.floor(t / bucket)) ?? 0) + 1);
      for (let k = Math.ceil(from / bucket); (k + 1) * bucket <= to; k++) {
        const n = edges.get(k) ?? 0;
        // The format's density: a step a quarter of a doubling (FORMAT.md, "Overview").
        assert.equal(density[k], n === 0 ? 0 : 1 + Math.floor(4 * Math.log2(n)), `bucket ${k} of ${bucket}, ${n} edges`);
        held++;
      }
    }
  }
  assert.ok(held > 1000);
  // Where the button zooms to, every wire has something to show.
  for (const t of recording.channels) assert.ok(t.spots[1].ticks.length > 1000, t.name);
});
