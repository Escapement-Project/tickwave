// The figure over each row of a list: as a column of a file that is read in parts and turns, and what
// all rows come to, as one read takes the place of another.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Column, Totals, type Figured } from "../src/elements/figured.ts";
import type { TotalsRead } from "../src/pairs.ts";
import type { AnalogChannel, RecordingInfo, Source } from "../src/source.ts";

const channel = { kind: "analog", name: "I", unit: "A", resolution: 1e-6, significant: 4, statistics: { unit: "C" } } as unknown as AnalogChannel;
const figured = (source: Partial<Source>, total = true): Figured => ({ source: source as Source, info: {} as RecordingInfo, index: 0, channel, name: "I", figure: total ? 4 : 2, word: total ? "charge" : "most", orders: total ? ["most charge", "least charge"] : null });
const signal = new AbortController().signal;

/** Each stretch's figure is a millionth of its length, two of them a turn. */
const byTwo = { figures: async (_: number, __: number, spans: Float64Array) => Float64Array.from({ length: Math.min(2, spans.length / 2) }, (_, i) => (spans[2 * i + 1] - spans[2 * i]) / 1e6) };
const spans = (...lengths: number[]) => lengths.flatMap((n, i) => [1e6 * i, 1e6 * i + n]);

test("a column has a figure for each row, whatever a turn takes, all in the first part's unit, which the heading names", async () => {
  const column = new Column(figured(byTwo));
  const parts: number[] = [];
  const text = [
    await column.onto("time\twhat\n1\ta\n2\tb\n3\tc\n", spans(1500, 20, 300), signal, (part) => parts.push(part)),
    await column.onto("4\td\n5\te\n", spans(2, 4_000_000), signal, () => {}),
  ];
  assert.deepEqual(parts, [2 / 3]);
  assert.equal(column.headed(text[0]) + text[1], "time\twhat\tI charge (mC)\n1\ta\t1.500\n2\tb\t0.02000\n3\tc\t0.3000\n4\td\t0.002000\n5\te\t4000\n");
});

test("a column is of the channel's own unit where it isn't its total, and empty for a row with none", async () => {
  const none = { figures: async () => Float64Array.of(0.25, NaN, Infinity) };
  const column = new Column(figured(none, false));
  assert.equal(column.headed(await column.onto("time\n1\n2\n3\n", spans(1, 0, 9), signal, () => {})), "time\tI most (mA)\n1\t250.0\n2\t\n3\t\n");
});

test("a column stops where it is told to", async () => {
  const stop = new AbortController();
  const figures = async (...ask: Parameters<typeof byTwo.figures>) => (stop.signal.throwIfAborted(), byTwo.figures(...ask));
  const read = new Column(figured({ figures })).onto("t\n1\n2\n3\n", spans(1, 2, 3), stop.signal, () => stop.abort());
  await assert.rejects(read, { name: "AbortError" });
});

/** A source whose totals answer as the test says, and what it was asked. */
function stepped() {
  const asked: { over: unknown; answer: (r: Partial<TotalsRead>) => void; fail: (e: Error) => void; closed: boolean }[] = [];
  const totals: Source["totals"] = async ({ over }) => {
    const ask = { over, answer: (_: Partial<TotalsRead>) => {}, fail: (_: Error) => {}, closed: false };
    asked.push(ask);
    const on = () => new Promise<TotalsRead>((resolve, reject) => {
      ask.answer = (r) => resolve({ done: true, part: 1, sum: null, most: new Float64Array(), least: new Float64Array(), ...r });
      ask.fail = reject;
    });
    return { on, close: () => void (ask.closed = true) };
  };
  return { asked, of: figured({ totals }) };
}
/** Lets every promise that can go on do so. */
const turn = () => new Promise((r) => setImmediate(r));

test("what is added up is asked for once while the rows are the same, and other rows take its place", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { asked, of } = stepped();
  let changes = 0;
  const totals = new Totals(() => changes++, (e) => assert.fail(String(e)));
  totals.take(of, Float64Array.of(0, 10));
  totals.take(of, Float64Array.of(0, 10));
  await turn();
  const whole = totals.whole();
  totals.take(of, Float64Array.of(0, 20));
  await turn();
  assert.deepEqual(asked.map((a) => [a.over, a.closed]), [[Float64Array.of(0, 10), true], [Float64Array.of(0, 20), false]]);
  // Late, and of rows no longer listed.
  asked[0].answer({ sum: 1 });
  await turn();
  assert.deepEqual([totals.sum, changes], [undefined, 0]);
  asked[1].answer({ sum: 0.002 });
  assert.equal((await whole)?.sum, 0.002);
  await turn();
  assert.deepEqual([totals.sum, changes], [{ says: "2.000\u00a0mC", why: null }, 1]);
  totals.letGo();
  assert.equal(totals.sum, undefined);
  assert.equal(asked[1].closed, true);
});

test("a sum of none says so, and one that can't be read or is let go answers whoever waits for it", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { asked, of } = stepped();
  const failed: unknown[] = [];
  const totals = new Totals(() => {}, (e) => failed.push(e));
  const take = async (to: number) => (totals.take(of, Float64Array.of(0, to)), await turn(), asked.at(-1)!);
  (await take(1)).answer({ sum: null });
  await turn();
  assert.deepEqual(totals.sum, { says: "\u2013", why: "None of them holds a sample" });
  (await take(2)).answer({ sum: Infinity });
  await turn();
  assert.deepEqual(totals.sum, { says: "\u2013", why: "One of them holds too many samples to read" });
  const third = await take(3);
  const waited = totals.whole();
  third.fail(new Error("gone"));
  assert.equal(await waited, null);
  assert.deepEqual([totals.sum, failed.map(String)], [{ says: "\u2013", why: "It can't be read" }, ["Error: gone"]]);
  await take(4);
  const again = totals.whole();
  totals.letGo();
  assert.equal(await again, null);
});

test("how far it is, and what stops it, come once it takes long, whether or not anything has come", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { asked, of } = stepped();
  let changes = 0;
  const totals = new Totals(() => changes++, (e) => assert.fail(String(e)));
  totals.take(of, Float64Array.of(0, 10));
  await turn();
  assert.deepEqual([totals.part, totals.halt], [null, null]);
  t.mock.timers.tick(5000);
  assert.deepEqual([totals.part, totals.halt?.stopped, changes], [0, false, 1]);
  totals.halt!.press();
  assert.equal(totals.halt?.stopped, true);
  // The turn it was stopped in counts for nothing: it is gone through again.
  asked[0].answer({ sum: 1 });
  await turn();
  assert.deepEqual([totals.sum, totals.halt!.stopped], [undefined, true]);
  totals.halt!.press();
  await turn();
  asked[0].answer({ sum: 2 });
  await turn();
  assert.deepEqual([totals.sum?.says, totals.part, totals.halt], ["2.000\u00a0C", null, null]);
});
