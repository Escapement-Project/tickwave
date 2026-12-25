// A view's decode taking a window's answer a lane at a time: the worker pushes the lanes that have
// taken the window asked for while others still derive it, and the tracks draw them at once, the
// others keeping what they drew and the window still asked for until its answer comes. Against a
// stand-in decode worker the test answers by hand, as kept.test.ts's. And what a decode waits for
// ending where a decoder broke a rule, whose pass never finishes.

import { test } from "node:test";
import assert from "node:assert/strict";
import type { Analyses, LaneAnswer } from "../src/decode/protocol.ts";

type Message = { op: string; id: number; key: string; gen?: number };
let worker: StandIn | null = null;
const posted: Message[] = [];
class StandIn {
  onmessage: ((e: { data: unknown }) => void) | null = null;
  onerror: unknown = null;
  constructor() {
    worker = this;
  }
  postMessage(m: Message): void {
    posted.push(m);
  }
}
(globalThis as { Worker?: unknown }).Worker = StandIn;
(globalThis as { location?: unknown }).location = { origin: new URL(import.meta.url).origin };
const { ViewDecode } = await import("../src/decode/tracks.ts");

const settle = () => new Promise((r) => setTimeout(r, 0));

async function reply(op: string, value: unknown): Promise<Message> {
  const at = posted.findIndex((m) => m.op === op);
  assert.ok(at >= 0, `a ${op} request waits`);
  const [m] = posted.splice(at, 1);
  worker!.onmessage!({ data: { id: m.id, ok: true, value } });
  await settle();
  return m;
}

/** SWD, and ADIv5 stacked on it. */
const analyses = {
  analyses: [
    { id: "wire", decoder: "swd", label: "SWD", lanes: 1, parts: false, rows: [], spans: [], roles: [] },
    { id: "adi", decoder: "adiv5", label: "ADIv5", lanes: 1, parts: false, rows: [], spans: [], roles: [] },
  ],
  painted: [],
  order: [0, 1],
} as unknown as Analyses;

/** Analysis `k`'s lane holding one item over `w`, deriving or not. */
const lane = (k: number, w: { start: number; end: number }, deriving = false) =>
  ({ analysis: k, settled: null, lost: [], stopped: null, provisional: false, deriving, skipped: false, waits: null, items: [{ key: { anchor: w.start, kind: 0, disc: 0 }, start: w.start, end: w.end }], paint: [] }) as unknown as LaneAnswer;

const [first, next] = [{ start: 0, end: 100 }, { start: 300, end: 400 }];
const starts = (d: InstanceType<typeof ViewDecode>) => d.answers.map((a) => (a?.lane.items as { start: number }[] | undefined)?.[0]?.start ?? null);

test("a lane pushed while the others still derive the window draws it at once, the others keeping what they drew, and the window stays asked for until its answer", async () => {
  const d = new ViewDecode({ file: new File([], "r.tickwave") }, [], [], { changed: () => {}, failed: (e) => assert.fail(String(e)), recovered: () => {} });
  await settle();
  const { key } = await reply("bind", { analyses, aliases: { markers: [], lines: [], annotations: [] }, progress: [], line: null });
  await d.ready;
  d.ask(first, 100, { x0: 0, per: 1, count: 100 }, 9);
  await reply("window", [lane(0, first), lane(1, first)]);
  d.ask(next, 100, { x0: 300, per: 1, count: 100 }, 9);
  const asked = posted.at(-1)!;
  // SWD's run is ready, ADIv5's not: SWD's lane alone comes, and ADIv5 keeps what it drew.
  worker!.onmessage!({ data: { push: "window", key, gen: asked.gen, lanes: [lane(0, next)] } });
  await settle();
  assert.deepEqual(starts(d), [next.start, first.start]);
  assert.equal(d.settled(next), false, "ADIv5 still derives it");
  // Asked again for the same window: still out, so nothing is sent.
  d.ask(next, 100, { x0: 300, per: 1, count: 100 }, 9);
  assert.equal(posted.filter((m) => m.op === "window").length, 1);
  await reply("window", [lane(0, next), lane(1, next)]);
  assert.deepEqual(starts(d), [next.start, next.start]);
  assert.equal(d.settled(next), true);
  d.close();
});

test("a window skipped ahead of the passes of two chains is asked for again once for each, as its pass comes far enough", async () => {
  const d = new ViewDecode({ file: new File([], "r.tickwave") }, [], [], { changed: () => {}, failed: (e) => assert.fail(String(e)), recovered: () => {} });
  await settle();
  const pass = (settled: number) => ({ settled, finished: null, over: false, done: 0.5, items: 3, pass: "" });
  const { key } = await reply("bind", { analyses, aliases: { markers: [], lines: [], annotations: [] }, progress: [pass(0), pass(0)], line: null });
  await d.ready;
  const progress = async (...at: number[]) => {
    worker!.onmessage!({ data: { push: "progress", key, progress: at.map(pass), line: null, listing: null } });
    await settle();
  };
  const waiting = (k: number) => ({ ...lane(k, next), skipped: true, waits: 500 });
  const out = () => posted.filter((m) => m.op === "window").length;
  d.ask(next, 100, { x0: 300, per: 1, count: 100 }, 9);
  await reply("window", [waiting(0), waiting(1)]);
  await progress(499, 499);
  assert.equal(out(), 0, "past the window's end, and not far enough");
  await progress(500, 499);
  assert.equal(out(), 1);
  // The other's pass comes far enough, its last push with it, while the first's window is out.
  await progress(520, 500);
  await reply("window", [lane(0, next), waiting(1)]);
  assert.equal(out(), 1, "the second chain's");
  assert.equal(d.settled(next), false);
  await reply("window", [lane(0, next), lane(1, next)]);
  await progress(600, 600);
  assert.equal(out(), 0);
  assert.equal(d.settled(next), true);
  d.close();
});

test("a pass whose decoder stopped is over: what waited for it goes on", async () => {
  let told = 0;
  const d = new ViewDecode({ file: new File([], "r.tickwave") }, [], [], { changed: () => {}, failed: (e) => assert.fail(String(e)), recovered: () => {}, decoders: () => told++ });
  await settle();
  const pass = (over: boolean) => ({ settled: 50, finished: null, over, done: over ? null : 0.1, items: 3, pass: "" });
  const progress = (...p: unknown[]) => ({ push: "progress", key, progress: p, line: null, listing: null });
  const { key } = await reply("bind", { analyses, aliases: { markers: [], lines: [], annotations: [] }, progress: [pass(false), pass(false)], line: null });
  await d.ready;
  // Left to the counts, as a window ahead of the pass is.
  d.ask(next, 100, { x0: 300, per: 1, count: 100 }, 9);
  await reply("window", [0, 1].map((k) => ({ ...lane(k, next), skipped: true, waits: 500 })));
  const waits = [0, 1].map((k) => d.decodedAt(k, 350));
  const out = () => posted.filter((m) => m.op === "window").length;
  assert.deepEqual([d.over, told, out()], [false, 0, 0]);
  // SWD stopped at tick 60, and ADIv5 with it.
  worker!.onmessage!({ data: progress(pass(true), pass(true)) });
  await settle();
  assert.deepEqual([d.over, told], [true, 1]);
  const stopped = (k: number) => ({ ...lane(k, next), settled: 60, stopped: { at: 60, said: "stopped" }, items: [] });
  assert.equal(out(), 1, "the window is asked for again");
  await reply("window", [stopped(0), stopped(1)]);
  await Promise.all(waits);
  assert.equal(d.settled(next), true);
  d.close();
});
