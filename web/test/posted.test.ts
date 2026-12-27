// A decode's answers packed by its worker and unpacked by the page, across a structured clone as
// between the two: a pan posts only the items it brings in, and every answer comes out as the
// session gave it, whatever changed since the one before.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Posted } from "../src/decode/posted.ts";
import { byKey, type ItemAnswer, type LaneAnswer, type PostedLane, type SessionLane } from "../src/decode/protocol.ts";

/** An item from `start`, with a part and its bits. */
const item = (start: number, more: Partial<ItemAnswer> = {}): ItemAnswer => ({
  cut: null,
  key: { anchor: start, kind: 0, disc: 0 },
  start,
  end: start + 8,
  open: false,
  lane: 0,
  row: 0,
  condition: false,
  labels: [`Read ${start}`, `R${start}`],
  hover: `Read at ${start}`,
  parts: [{ start, end: start + 4, role: 1, texts: ["0x1", "1", ""], elements: [[start, start + 1, "1"]] }],
  ...more,
});
const lane = (analysis: number, items?: ItemAnswer[]): Omit<LaneAnswer, "paint"> => ({
  analysis,
  settled: null,
  lost: [],
  stopped: null,
  provisional: false,
  deriving: false,
  skipped: false,
  waits: null,
  ...(items ? { items } : { density: { rows: [{ lane: 0, lanes: 1, counts: [1, 2], marked: [0, 0] }] } }),
});
/** The items a window holds, one every 10 ticks. */
const over = (from: number, to: number): ItemAnswer[] => Array.from({ length: (to - from) / 10 }, (_, i) => item(from + i * 10));

/** A worker and a page: what `lanes` comes out as, and what crossed. */
function wire(): (lanes: SessionLane[]) => { out: LaneAnswer[]; crossed: PostedLane[] } {
  const [worker, page] = [new Posted(), new Posted()];
  return (lanes) => {
    const crossed = structuredClone(worker.pack("a", lanes));
    return { out: page.unpack("a", crossed), crossed };
  };
}
const whole = (crossed: PostedLane[]) => crossed.flatMap((l) => (l.items ?? []).filter((i) => typeof i !== "number"));

test("a panned window posts only the items it brings in; those it keeps are the page's own objects again", () => {
  const post = wire();
  const first = post([lane(0, over(0, 100))]);
  assert.equal(whole(first.crossed).length, 10);
  const { out, crossed } = post([lane(0, over(20, 120))]);
  assert.deepEqual(whole(crossed).map((i) => (i as ItemAnswer).start), [100, 110]);
  assert.deepEqual(out, [lane(0, over(20, 120))]);
  assert.equal(out[0].items![0], first.out[0].items![2]);
  // Back the other way.
  const back = post([lane(0, over(0, 100))]);
  assert.deepEqual(whole(back.crossed).map((i) => (i as ItemAnswer).start), [0, 10]);
  assert.deepEqual(back.out, [lane(0, over(0, 100))]);
});

test("an answer's paint comes as one array of numbers, span after span, beside its items or its counts", () => {
  const post = wire();
  const paint = [[0, 5, 9], [1, 9, 40]] as const;
  for (const each of [lane(0, over(0, 100)), lane(1)]) assert.deepEqual(post([{ ...each, paint }]).out, [{ ...each, paint: Float64Array.of(0, 5, 9, 1, 9, 40) }]);
});

test("an item that changed since it was posted comes as it now is", () => {
  const changes: [string, Partial<ItemAnswer>][] = [
    ["ending later", { end: 30 }],
    ["on another lane", { lane: 1 }],
    ["on no lane", { lane: null }],
    ["relabelled", { labels: ["Read 0", "R!"] }],
    ["its bits left out", { parts: [{ ...item(0).parts[0], elements: null }] }],
    ["a bit read otherwise", { parts: [{ ...item(0).parts[0], elements: [[0, 1, "0"]] }] }],
    ["a part more", { parts: [...item(0).parts, ...item(4).parts] }],
  ];
  for (const [what, change] of changes) {
    const post = wire();
    post([lane(0, [item(0), item(10)])]);
    const { out, crossed } = post([lane(0, [item(0, change), item(10)])]);
    assert.deepEqual(out, [lane(0, [item(0, change), item(10)])], what);
    assert.equal(whole(crossed).length, 1, what);
  }
});

test("answers of some analyses alone, crowded ones, and items gone and come back come out as they went in", () => {
  const post = wire();
  // Drawn by a multiplicative congruential generator, so a failure repeats.
  let seed = 1;
  const draw = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
  for (let n = 0; n < 300; n++) {
    const lanes: SessionLane[] = [];
    for (let k = 0; k < 3; k++) {
      if (draw(4) === 0) continue;
      const from = draw(20) * 10;
      const items = over(from, from + draw(10) * 10).filter(() => draw(5) > 0);
      // Two items at one tick, told apart by their kinds and places.
      items.push(...items.filter(() => draw(6) === 0).map((i) => ({ ...i, key: { ...i.key, kind: draw(2), disc: 1 }, lane: draw(3) })));
      lanes.push(lane(k, draw(5) === 0 ? undefined : items.sort((a, b) => byKey(a.key, b.key))));
    }
    assert.deepEqual(post(lanes).out, lanes, `answer ${n}`);
  }
});
