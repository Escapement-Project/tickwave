// The figures of site/how-it-works/, from the data they carry: the fetching figure asks for the bytes
// the web reader asked for (fixtures/how-it-works-requests.json, which scripts/how-it-works.ts writes
// from the recording itself), and what each draws agrees with itself. They are held to nothing in
// the text around them, which can change on its own.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { gunzipSync } from "node:zlib";
import type { Passage } from "../../site/how-it-works/decoded.ts";
import { needs, reads, requests, type Part } from "../../site/how-it-works/reader.ts";
import { Recording } from "../../site/how-it-works/trace.ts";

const at = (path: string) => new URL(`../../${path}`, import.meta.url);
const inflated = (name: string) => gunzipSync(readFileSync(at(`site/how-it-works/data/${name}`)));
const recording = new Recording(new Uint8Array(inflated("oscan1.bin.gz")));
const stack = JSON.parse(inflated("stack.json.gz").toString()) as Passage;
const recorded = JSON.parse(readFileSync(at("web/fixtures/how-it-works-requests.json"), "utf8")) as { view: [number, number, number]; asked: [number, number][] }[];

test("the figure asks for what the web reader asked for, view after view", () => {
  const { length } = recording.head;
  const held = new Set<number>();
  for (const { view: [from, width, columns], asked } of recorded) {
    const wants = recording.channels.map((trace, c) => needs(trace, c, ...reads(from, from + width, length), width / columns));
    const lacking = (parts: Part[]) => parts.filter((p) => !held.has(p.from));
    const rounds = [lacking(wants.flatMap((w) => w.pages)), lacking(wants.flatMap((w) => w.parts))];
    for (const p of rounds.flat()) held.add(p.from);
    assert.deepEqual(rounds.flatMap(requests).sort((a, b) => a[0] - b[0]), asked, `the view from ${from}, ${width} wide`);
  }
  assert.equal(recorded.length, 11);
});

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

test("each item's links and parents are in the passage, or said to lie before it", () => {
  const ids = new Set([...stack.items.map((i) => i.id), ...Object.keys(stack.elsewhere)]);
  for (const i of stack.items) {
    if (i.parent) assert.ok(ids.has(i.parent), `${i.id}'s parent ${i.parent}`);
    for (const [, id] of i.what.links) assert.ok(ids.has(id), `${i.id} links to ${id}`);
  }
});
