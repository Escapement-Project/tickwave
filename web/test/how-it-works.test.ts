// The figures of site/how-it-works/, from the data they carry: the fetching figure asks for the bytes
// the web reader asked for (fixtures/how-it-works-requests.json, which scripts/how-it-works.ts writes
// from the recording itself), and what each draws agrees with itself. They are held to nothing in
// the text around them, which can change on its own.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { gunzipSync } from "node:zlib";
import type { Checkpoints, Passage } from "../../site/how-it-works/decoded.ts";
import { needs, reads, requests, type Part } from "../../site/how-it-works/reader.ts";
import { Reel } from "../../site/how-it-works/reel.ts";
import { Recording } from "../../site/how-it-works/trace.ts";

const at = (path: string) => new URL(`../../${path}`, import.meta.url);
const inflated = (name: string) => gunzipSync(readFileSync(at(`site/how-it-works/data/${name}`)));
const recording = new Recording(new Uint8Array(inflated("oscan1.bin.gz")));
const stack = JSON.parse(inflated("stack.json.gz").toString()) as Passage;
const jump = JSON.parse(inflated("jump.json.gz").toString()) as Checkpoints;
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

test("a window starts from the last checkpoint before it, and takes fewer edges than lie between two", () => {
  assert.ok(jump.windows.length > 70);
  assert.match(readFileSync(at("site/how-it-works/jump.html"), "utf8"), new RegExp(`carries ${jump.windows.length} short stretches`));
  let end = 0;
  for (const w of jump.windows) {
    // They share the whole recording out between them.
    assert.equal(w.over[0], end);
    end = w.over[1];
    assert.ok(w.over[0] <= w.start && w.end <= end);
    const before = jump.checkpoints.filter((t) => t <= w.start);
    assert.equal(w.exact.restored ?? 0, before.at(-1) ?? 0);
    assert.ok(w.again <= jump.every, `${w.again} edges again`);
    assert.ok(w.again <= w.edges);
  }
  assert.equal(end, jump.length);
});

test("ahead of the pass, SWD's transfers are the same, and MEM-AP gives no access", () => {
  type Items = Checkpoints["windows"][number]["exact"]["items"];
  // Its one item ahead of the pass says that what came before isn't known.
  const accesses = (items: Items) => items.filter((i) => i.a === 2 && i.kind !== "context");
  const transfers = (items: Items, from: number) => items.filter((i) => i.a === 0 && i.kind === "transfer" && i.start >= from).map((i) => i.label);
  const busy = jump.windows.filter((w) => w.clock.steps.length > 0);
  assert.ok(busy.length > 60 && busy.length < jump.windows.length);
  for (const w of busy) {
    const cold = transfers(w.ahead.items, w.start);
    assert.ok(cold.length > 0);
    assert.deepEqual(cold, transfers(w.exact.items, w.start));
    assert.deepEqual(accesses(w.ahead.items), []);
    assert.ok(accesses(w.exact.items).length > 0);
  }
});

test("each item's links and parents are in the passage, or said to lie before it", () => {
  const ids = new Set([...stack.items.map((i) => i.id), ...Object.keys(stack.elsewhere)]);
  for (const i of stack.items) {
    if (i.parent) assert.ok(ids.has(i.parent), `${i.id}'s parent ${i.parent}`);
    for (const [, id] of i.what.links) assert.ok(ids.has(id), `${i.id} links to ${id}`);
  }
});

test("a reel slides by what it's asked to, whatever it brings up on the way", () => {
  const reel = new Reel([100, 80, 120, 90, 100], 10, 50, 1);
  /** Where a tick of stretch `i` shows, for each in view. */
  const shown = () => new Map(reel.pieces.map((p) => [p.i, p.at - reel.at]));
  for (const by of [7, 7, 40, 40, 40, 40, -13, -60, 33, 45, 45]) {
    const before = shown();
    reel.slide(by);
    const after = shown();
    const both = [...before.keys()].filter((i) => after.has(i));
    assert.ok(both.length > 0);
    for (const i of both) assert.equal(after.get(i), before.get(i)! - by);
    // No part of the view is without a stretch, but for a break.
    for (const [k, p] of reel.pieces.entries()) if (k) assert.ok(p.at - reel.pieces[k - 1].at > 0);
  }
  reel.slide(-9_999);
  assert.deepEqual(reel.where(), [0, 0]);
  for (let k = 0; k < 40; k++) reel.slide(50);
  assert.deepEqual(reel.where(), [4, 1]);
});

test("a reel sent far away gets there evenly, and may be turned back on the way", () => {
  const reel = new Reel(Array.from({ length: 40 }, () => 100), 10, 50, 3);
  const go = (i: number, share: number, most = 1_000) => {
    let steps = 0;
    for (; steps < most; steps++) {
      const left = reel.away(i, share);
      if (Math.abs(left) < 1e-9) break;
      reel.slide(Math.max(-20, Math.min(20, left)));
    }
    return steps;
  };
  // Beside what is in view, so it is as near as the next one.
  assert.ok(go(30, 0.5) < 12);
  assert.deepEqual(reel.where(), [30, 0.5]);
  go(2, 0.5, 3);
  go(20, 0.25, 3);
  go(33, 1, 2);
  assert.ok(go(12, 0.25) < 30);
  const [i, share] = reel.where();
  assert.equal(i, 12);
  assert.ok(Math.abs(share - 0.25) < 1e-9);
});
