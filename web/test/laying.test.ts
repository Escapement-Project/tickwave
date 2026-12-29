// What a persistence view is taken at, as the page's module gives it: in words, and for a wire's
// edges, each where there are few enough to list, a part of the recording at a time where there
// aren't, some of them for a small picture, and the edge a right click is nearest.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import type { Loaded } from "../src/elements/base.ts";
import { edgeNear } from "../src/elements/lay-offer.ts";
import { edgesOf, someOf, USUAL_OF } from "../src/elements/lays-edges.ts";
import type { PairsAsk } from "../src/pairs.ts";
import { MemoryBytes } from "../src/wasm/bytes.ts";
import { handJson } from "../src/wasm/hand.ts";
import { Opened } from "../src/wasm/opened.ts";
import { wasm } from "../scripts/node-wasm.ts";

/** A fixture as a view has it loaded, its pairs read as the view's worker reads them. */
async function loaded(name: string): Promise<Loaded> {
  const r = await Opened.open(wasm(), new MemoryBytes(readFileSync(new URL(`../fixtures/${name}`, import.meta.url)), name));
  const source = Object.assign(Object.create(r), {
    info: r.info,
    edges: r.edges.bind(r),
    overview: r.overview.bind(r),
    async pairs(ask: PairsAsk) {
      const n = await r.pairs(ask);
      return { on: () => r.pairsOn(n), close: () => {} };
    },
  });
  return { info: r.info, source } as unknown as Loaded;
}

/** The rises, falls or both of channel `c`, from every edge it has. */
async function every({ info, source }: Loaded, c: number, edge: "rise" | "fall" | "either"): Promise<number[]> {
  const { level, ticks } = await source.edges(c, 0, info.length);
  return [...ticks].filter((_, i) => edge === "either" || (edge === "rise") === ((level + i) % 2 === 0));
}

test("few enough edges to list are each found, the first of them told on the way", async () => {
  const l = await loaded("i2c.tickwave");
  for (const edge of ["rise", "fall", "either"] as const) {
    const all = await every(l, 0, edge);
    assert.ok(all.length > 20 && all.length < 1000, `${all.length} edges`);
    const told: (readonly number[])[] = [];
    const found = await edgesOf(l, { by: "edge", channel: l.info.channels[0].name, edge }, (first) => told.push(first));
    assert.deepEqual(found, { starts: all, part: 0 }, edge);
    assert.deepEqual(told, [all.slice(0, USUAL_OF)], edge);
    const within = [all[5], all[15]] as const;
    assert.deepEqual(await someOf(l, { by: "edge", channel: l.info.channels[0].name, edge }, found, within, 100), all.slice(5, 15), edge);
  }
});

test("the first edges are told while the rest are still read, and one beside a gap or by itself is found too", async () => {
  const lone = (first: number[]) => ({ count: first.length, first: Float64Array.from(first) });
  const pairs = (n: number) => Float64Array.from({ length: 3 * n }, (_, i) => 10 * (Math.floor(i / 3) + (i % 3)));
  const read = (n: number, done: boolean) => ({ done, count: n, first: pairs(n), alone: [lone([3]), lone([])], unsure: lone([7]) });
  const reads = [read(2, false), read(USUAL_OF, false), read(USUAL_OF + 5, true)];
  const heard: string[] = [];
  const source = { pairs: async () => ({ on: async () => (heard.push("read"), reads.shift()), close: () => heard.push("closed") }) };
  const l = { info: { channels: [{ name: "A" }], length: 1e6 }, source } as unknown as Loaded;
  const { starts } = await edgesOf(l, { by: "edge", channel: "A", edge: "rise" }, (first) => heard.push(`told ${first.length}`));
  assert.deepEqual(heard, ["read", "read", `told ${USUAL_OF + 1}`, "read", "closed"]);
  assert.deepEqual(Array.from(starts).slice(0, 5), [0, 3, 7, 10, 20]);
  assert.equal(starts.length, USUAL_OF + 5 + 1 + 2);
});

test("more than can be listed are a part of the recording each, and a picture's few come from all along it", async () => {
  const l = await loaded("swd-longer.record.tickwave");
  const at = { by: "edge", channel: l.info.channels[0].name, edge: "rise" } as const;
  const all = await every(l, 0, "rise");
  const told: (readonly number[])[] = [];
  const found = await edgesOf(l, at, (first) => told.push(first));
  assert.deepEqual(told, [all.slice(0, told[0]?.length)]);
  assert.ok(told[0].length >= USUAL_OF, `told ${told[0].length}`);
  assert.ok(found.part > 0 && found.starts.length > 100 && found.starts.length <= 2 * 2048, `${found.starts.length} parts of ${found.part}`);
  const parts = new Set(all.map((t) => Math.floor(t / found.part)));
  for (const t of Array.from(found.starts)) assert.ok(parts.has(Math.floor(t / found.part)), `no rise about ${t}`);
  const within = [l.info.length * 0.25, l.info.length * 0.75] as const;
  const some = await someOf(l, at, found, within, 64);
  const [rises, inside] = [new Set(all), all.filter((t) => t >= within[0] && t < within[1])];
  assert.ok(some.length >= 32 && some.length <= 80, `${some.length} of them`);
  assert.ok(some.every((t) => rises.has(t) && t >= within[0] && t < within[1]));
  const quarter = (t: number) => Math.floor((4 * inside.findIndex((e) => e === t)) / inside.length);
  assert.deepEqual([...new Set(some.map(quarter))].sort(), [0, 1, 2, 3]);
});

test("the edge nearest a right click says which way, however far off it is", async () => {
  const l = await loaded("i2c.tickwave");
  const { level, ticks } = await l.source.edges(0, 0, l.info.length);
  const way = (i: number) => ((level + i) % 2 === 0 ? "rise" : "fall");
  const [a, b] = [ticks[4], ticks[5]];
  const near = (tick: number, about: number) => edgeNear(l.source, 0, tick, l.info.length, about);
  assert.notEqual(way(4), way(5));
  for (const about of [1, b - a, l.info.length]) {
    assert.equal(await near(a + (b - a) * 0.4, about), way(4));
    assert.equal(await near(a + (b - a) * 0.6, about), way(5));
  }
  assert.equal(await near(l.info.length - 1, 1), way(ticks.length - 1));
});

test("each view of a sidecar is said in words, the wire's name left for the view to put in", async () => {
  const r = await Opened.open(wasm(), new MemoryBytes(readFileSync(new URL("../fixtures/identify-swd.tickwave", import.meta.url)), "identify-swd.tickwave"));
  const { json } = handJson(readFileSync(new URL("../fixtures/persistence.annotations.toml", import.meta.url), "utf8"), "persistence.annotations.toml");
  const { persistences, called } = JSON.parse(r.resolveAnnotations(json, [], [], null)) as { persistences: { id: string }[]; called: string[][] };
  const of = (id: string) => called[persistences.findIndex((t) => t.id === id)];
  assert.equal(called.length, persistences.length);
  assert.deepEqual(of("times"), ["every rise of \ufffc", "\ufffc rise", "\ufffc rises"]);
  assert.deepEqual(of("alias"), ["every swd transfer", "swd transfer", "swd transfers"]);
});
