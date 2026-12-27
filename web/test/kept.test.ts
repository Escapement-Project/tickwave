// A view's decode asking for its windows and keeping the answers it drew for other windows under
// the last one, against a stand-in decode worker the test answers by hand: a newer window asked at
// once, which it keeps, when it lets them go, and that none decoded before a change of the
// analyses is kept, whatever order the answers come in. An answer nothing takes any more still
// counts for the items of the next.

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
// A page of the module's own origin, so the worker starts from its own URL.
(globalThis as { location?: unknown }).location = { origin: new URL(import.meta.url).origin };
const { ViewDecode, KEPT_AT_MOST } = await import("../src/decode/tracks.ts");
const { Posted } = await import("../src/decode/posted.ts");
type Decode = InstanceType<typeof ViewDecode>;

const settle = () => new Promise((r) => setTimeout(r, 0));

/** Answers the first request of `op` still waiting with `value`; the request. */
async function reply(op: string, value: unknown): Promise<Message> {
  const at = posted.findIndex((m) => m.op === op);
  assert.ok(at >= 0, `a ${op} request waits`);
  const [m] = posted.splice(at, 1);
  worker!.onmessage!({ data: { id: m.id, ok: true, value } });
  await settle();
  return m;
}

/** Sends what the worker sends unasked. */
async function push(p: unknown): Promise<void> {
  worker!.onmessage!({ data: p });
  await settle();
}

/** One SWD analysis that paints SWDIO. */
const analyses = {
  analyses: [{ id: "wire", decoder: "swd", label: "SWD", lanes: 1, bits: [], rows: [], spans: [], roles: ["probe"] }],
  painted: [["SWDIO", 0]],
  order: [0],
} as unknown as Analyses;

/** What a window holds: an item over it, and its paint. */
const lanes = (w: { start: number; end: number }): LaneAnswer[] =>
  [{ analysis: 0, settled: null, lost: [], stopped: null, provisional: false, deriving: false, skipped: false, items: [{ key: { anchor: w.start, kind: 0, disc: 0 }, start: w.start, end: w.end }], paint: Float64Array.of(0, w.start, w.end) }] as unknown as LaneAnswer[];

/** The i-th window of a pan: 100 ticks, 10 on from the last. */
const at = (i: number) => ({ start: i * 10, end: i * 10 + 100 });

/** A view's decode, bound; and the key its requests carry. */
async function bound(): Promise<{ d: Decode; key: string }> {
  const d = new ViewDecode({ file: new File([], "r.tickwave") }, [], [], { changed: () => {}, failed: (e) => assert.fail(String(e)), recovered: () => {} });
  await settle();
  const { key } = await reply("bind", { analyses, aliases: { markers: [], lines: [], annotations: [] }, progress: [], line: null });
  await d.ready;
  return { d, key };
}

/** Asks `d` for window `w`; the request. */
function ask(d: Decode, w: { start: number; end: number }): Message {
  d.ask(w, 100, { x0: w.start, per: 1, count: 100 }, 9);
  return posted.at(-1)!;
}

/** Answers request `m` with what window `w` holds, out of turn. */
async function answerTo(m: Message, w: { start: number; end: number }): Promise<void> {
  posted.splice(posted.indexOf(m), 1);
  worker!.onmessage!({ data: { id: m.id, ok: true, value: lanes(w) } });
  await settle();
}

/** Answers request `m` as the worker posts a window's answer. */
async function answers(m: Message, lanes: unknown): Promise<void> {
  posted.splice(posted.indexOf(m), 1);
  worker!.onmessage!({ data: { id: m.id, ok: true, key: m.key, lanes } });
  await settle();
}

/** Refuses window request `m` as the worker refuses one a newer window superseded. */
async function superseded(m: Message): Promise<void> {
  posted.splice(posted.indexOf(m), 1);
  worker!.onmessage!({ data: { id: m.id, ok: false, name: "AbortError", message: `window ${m.gen} was superseded` } });
  await settle();
}

/** Asks `d` for window `w` and answers it; the request. */
async function answered(d: Decode, w: { start: number; end: number }): Promise<Message> {
  ask(d, w);
  return reply("window", lanes(w));
}

/** A change of a setting, answered. */
async function changed(d: Decode): Promise<void> {
  void d.change({ settings: { analysis: "wire", values: { turnaround: 2 } } });
  await settle();
  await reply("change", analyses);
}

const windows = (d: Decode) => d.kept?.layers.map((l) => l.window) ?? [];

test("the answers drawn for other windows are kept newest first, four at most, each until the window drawn lies inside a newer one's", async () => {
  const { d } = await bound();
  await answered(d, at(0));
  assert.equal(d.kept, null);
  for (let i = 1; i <= 5; i++) await answered(d, at(i));
  assert.equal(KEPT_AT_MOST, 4);
  assert.deepEqual(windows(d), [at(4), at(3), at(2), at(1)]);
  assert.deepEqual(d.kept!.under, at(5));
  // Inside the fourth window's, not the fifth's or the last's: the two before the fourth show
  // nothing.
  assert.equal(d.prune({ start: 35, end: 105 }), true);
  assert.deepEqual(windows(d), [at(4), at(3)]);
  assert.equal(d.prune({ start: 35, end: 105 }), false);
  // Inside the last's: nothing kept shows.
  assert.equal(d.prune({ start: 55, end: 145 }), true);
  assert.equal(d.kept, null);
  d.close();
});

test("what an answer kept painted shows outside the windows of those newer than it, under them", async () => {
  const { d } = await bound();
  for (const i of [0, 1, 2]) await answered(d, at(i));
  assert.deepEqual(d.paint.get("SWDIO")![0].spans.map((s) => Array.from(s)), [
    [0, 0, 10],
    [0, 10, 20],
    [0, 20, 120],
  ]);
  d.close();
});

test("a change of a setting, or the worker's word that the analyses changed, lets go of every answer kept", async () => {
  const { d, key } = await bound();
  for (const i of [0, 1, 2]) await answered(d, at(i));
  assert.equal(windows(d).length, 2);
  await changed(d);
  assert.equal(d.kept, null);
  // The first answer after the change finds the last as it was before it: only the second keeps.
  for (const i of [3, 4]) await answered(d, at(i));
  assert.deepEqual(windows(d), [at(3)]);
  await push({ push: "decoders", key, analyses });
  assert.equal(d.kept, null);
  d.close();
});

test("an answer asked for before a change is never kept, whether it comes before the change's answer or after it", async () => {
  for (const order of ["change first", "window first"] as const) {
    const { d } = await bound();
    await answered(d, at(0));
    ask(d, at(1));
    void d.change({ settings: { analysis: "wire", values: { turnaround: 2 } } });
    await settle();
    if (order === "change first") {
      await reply("change", analyses);
      await reply("window", lanes(at(1)));
    } else {
      await reply("window", lanes(at(1)));
      await reply("change", analyses);
    }
    assert.equal(d.kept, null, order);
    // The next window's answer finds the last answered as it was before the change: not kept.
    await answered(d, at(2));
    assert.equal(d.kept, null, order);
    // Decoded since the change, it is.
    await answered(d, at(3));
    assert.deepEqual(windows(d), [at(2)], order);
    d.close();
  }
});

test("a window the worker pushes again after a change is decoded as the analyses now are, and is kept", async () => {
  const { d, key } = await bound();
  const { gen } = await answered(d, at(0));
  await changed(d);
  assert.equal(d.settled(at(0)), false);
  await push({ push: "window", key, gen, lanes: lanes(at(0)) });
  await answered(d, at(1));
  assert.deepEqual(windows(d), [at(0)]);
  d.close();
});

test("a window asked while another is out is asked for at once; the one it supersedes, refused, leaves the newer one out, and draws nothing", async () => {
  const { d } = await bound();
  await answered(d, at(0));
  const first = ask(d, at(1));
  const second = ask(d, at(2));
  assert.notEqual(second, first, "asked at once, not once the first is answered");
  assert.ok(second.gen! > first.gen!);
  await superseded(first);
  // The newer one still out: the same window asked again asks nothing more.
  assert.equal(ask(d, at(2)), second);
  assert.equal(d.settled(at(2)), false);
  await answerTo(second, at(2));
  assert.equal(d.settled(at(2)), true);
  assert.deepEqual(windows(d), [at(0)]);
  d.close();
});

test("an older window's answer that comes while a newer one is out is drawn until the newer one's comes; one that comes after the newer one's is not taken", async () => {
  const { d } = await bound();
  await answered(d, at(0));
  const first = ask(d, at(1));
  const second = ask(d, at(2));
  await answerTo(first, at(1));
  assert.equal(d.answers[0]!.lane.items![0].start, at(1).start, "the older answer drawn");
  assert.equal(d.settled(at(1)), false, "the newer one still out");
  await answerTo(second, at(2));
  assert.equal(d.settled(at(2)), true);
  assert.deepEqual(windows(d), [at(1), at(0)]);
  const third = ask(d, at(3));
  const fourth = ask(d, at(4));
  await answerTo(fourth, at(4));
  await answerTo(third, at(3));
  assert.equal(d.answers[0]!.lane.items![0].start, at(4).start, "the newer answer stays");
  assert.equal(d.settled(at(4)), true);
  d.close();
});

test("nested zooms keep the widest answer until a newer one covers the drawn window", async () => {
  const { d } = await bound();
  const zoom = (i: number) => ({ start: i, end: 100 - i });
  for (let i = 0; i <= 6; i++) await answered(d, zoom(i));
  assert.equal(windows(d).length, KEPT_AT_MOST);
  assert.deepEqual(windows(d).at(-1), zoom(0));
  d.prune(zoom(6));
  assert.equal(d.kept, null);
  d.close();
});

test("decodedAt waits for the analysis's pass to settle past the tick, as an analysis of summaries alone answers a window before its pass has handed over the items there", async () => {
  const { d, key } = await bound();
  const w = at(0);
  const { gen } = await answered(d, w);
  let decoded = false;
  void d.decodedAt(0, 50).then(() => (decoded = true));
  /** The window answered again with the pass settled to `settled`, null once it has finished. */
  const settledTo = (settled: number | null) => push({ push: "window", key, gen, lanes: lanes(w).map((l) => ({ ...l, settled, items: [] })) });
  await settledTo(0);
  assert.equal(decoded, false);
  await settledTo(50);
  assert.equal(decoded, false, "an item starting there is still open");
  await settledTo(51);
  assert.equal(decoded, true);
  decoded = false;
  void d.decodedAt(0, 50).then(() => (decoded = true));
  await settledTo(null);
  assert.equal(decoded, true, "finished");
  d.close();
});

test("an answer posted for a window left behind, which nothing takes, still gives the next one its items", async () => {
  const { d, key } = await bound();
  const packer = new Posted();
  /** The answers for windows `at(i)`, an item every 10 ticks, as the worker posts them. */
  const packed = (i: number) => structuredClone(packer.pack(key, [{ ...lanes(at(i))[0], paint: [], items: Array.from({ length: 10 }, (_, k) => lanes(at(i + k))[0].items![0]) }]));
  const first = ask(d, at(0));
  await answers(first, packed(0));
  const second = ask(d, at(1));
  // Pushed for the first window as the second was asked for.
  await push({ push: "window", key, gen: first.gen, lanes: packed(5) });
  assert.equal(d.answers[0]!.lane.items![0].start, at(0).start, "not taken");
  await answers(second, packed(6));
  assert.deepEqual(d.answers[0]!.lane.items!.map((i) => i?.start), Array.from({ length: 10 }, (_, k) => at(6 + k).start));
  d.close();
});
