// The rows of how long each pulse lasts as the page's module reads them: a part at a time, from bytes
// fetched ahead. Held to the pulses of the channel's own edges; testdata/look/lasts.json holds which of
// them are unlike the rest, and where in the grid each is.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { wasm } from "../scripts/node-wasm.ts";
import { lengthsLine, type DotsAsk, type DotsDrawn, type LengthRow } from "../src/render/lengths.ts";
import { ShapedSource } from "../src/shaped-source.ts";
import type { Source } from "../src/source.ts";
import { MemoryBytes } from "../src/wasm/bytes.ts";
import { Opened } from "../src/wasm/opened.ts";

const NINE = readFileSync(new URL("../fixtures/identify-swd.4k.tickwave", import.meta.url));
const open = () => Opened.open(wasm(), new MemoryBytes(NINE, "identify-swd.4k.tickwave"));
const [SWCLK, SWDIO] = [0, 1];
const LENGTH = 523583100;

const asked = (start: number, end: number, over: Partial<DotsAsk> = {}): DotsAsk => ({
  start, end, wide: 600, tall: 76, ratio: 1, high: 13, letters: "0123456789", widths: new Float64Array(10).fill(6.5), ...over,
});

/** The pulses of `channel` that begin in [start, end), by its edges. */
async function pulses(r: Opened, channel: number, start: number, end: number) {
  const { level, ticks } = await r.edges(channel, 0, LENGTH);
  return Array.from(ticks.slice(0, -1), (from, i) => ({ from, to: ticks[i + 1], high: (level + i) % 2 === 0 })).filter((p) => p.from >= start && p.from < end);
}

test("the marks of a row's scale in one line go from the shortest to the longest, whichever comes first", () => {
  const row = (...says: string[]) => ({ dots: { marks: says.map((s, i) => ({ says: s, y: 10 + 20 * i })) } }) as unknown as LengthRow;
  assert.equal(lengthsLine(row("1 ms", "100 µs", "10 µs")), "10 µs to 1 ms");
  assert.equal(lengthsLine(row("1 ms")), "1 ms");
  assert.equal(lengthsLine(row()), "");
  assert.equal(lengthsLine(undefined), "");
});

test("every pulse of the window has its dot, which the place it's at finds again", async () => {
  const r = await open();
  let looked = 0;
  for (const [channel, start, end] of [[SWCLK, 377_100_000, 377_200_000], [SWDIO, 377_000_000, 377_600_000]] as const) {
    const ask = asked(start, end);
    const { covers, wide, tall } = (await r.lengthDots(channel, ask))!;
    assert.deepEqual([wide, tall, covers.length], [600, 76, 4 * 3 * 600 * 76]);
    const alpha = (part: number, x: number, y: number) => covers[4 * ((part * tall + Math.floor(y)) * wide + Math.min(wide - 1, Math.floor(x))) + 3];
    const all = await pulses(r, channel, start, end);
    assert.ok(all.length > 10, `${all.length} pulses of channel ${channel}`);
    for (const p of all) {
      const x = ((p.from - start) * 600) / (end - start);
      const near = await r.pulseNear(channel, { ...ask, x, y: 38, reach: 60 });
      assert.ok(near);
      // The one pulse at that place across, unless another's dot is as near to the middle of the row.
      const [found] = all.filter((q) => q.from === near.from);
      assert.deepEqual([near.from, near.to, near.high], [found.from, found.to, found.high]);
      const own = await r.pulseNear(channel, { ...ask, x: ((near.from - start) * 600) / (end - start), y: near.y, reach: 0.5 });
      assert.equal(own?.from, near.from);
      assert.ok(alpha(near.high ? 1 : 0, ((near.from - start) * 600) / (end - start), near.y) > 100, `no dot for ${near.from}`);
      looked++;
    }
  }
  assert.ok(looked > 60, `${looked} pulses looked at`);
});

const numbers = ({ covers, ...rest }: DotsDrawn) => ({ ...rest, covers: Buffer.from(covers.buffer).toString("base64") });

test("what is read in many parts is what is read in one, though it was given up on the way", async () => {
  const whole = asked(0, LENGTH);
  const one = numbers((await (await open()).lengthDots(SWCLK, whole, undefined, 1e9))!);
  assert.ok(one.odd > 50, `${one.odd} are unlike the rest`);
  assert.deepEqual(numbers((await (await open()).lengthDots(SWCLK, whole, undefined, 50))!), one);
  let givenUp = 0;
  for (const turns of [1, 2, 3, 4, 5, 6, 7]) {
    const r = await open();
    const stop = new AbortController();
    const given = r.lengthDots(SWCLK, whole, stop.signal, 50);
    for (let i = 0; i < turns; i++) await new Promise((go) => setImmediate(go));
    stop.abort();
    await given.catch((e: Error) => {
      assert.equal(e.name, "AbortError");
      givenUp++;
    });
    // Two at once, as a window that moved on and the pointer ask.
    const [got, near] = await Promise.all([r.lengthDots(SWCLK, whole, undefined, 50), r.pulseNear(SWCLK, { ...whole, x: 300, y: 38, reach: 1000 })]);
    assert.deepEqual(numbers(got!), one, `given up after ${turns}`);
    assert.ok(near);
  }
  assert.ok(givenUp > 2, `${givenUp} were given up`);
});

test("a recording that slept in between is gone over again", async () => {
  const r = await open();
  const window = asked(377_000_000, 377_150_000);
  const before = numbers((await r.lengthDots(SWCLK, window))!);
  r.sleep();
  assert.deepEqual(numbers((await r.lengthDots(SWCLK, window))!), before);
});

test("a channel that is moved has its dots moved, and its pulses", async () => {
  const r = await open();
  const BY = 1_000_000;
  // The worker makes an image of the covers, which Node has none of.
  const inner = { lengthDots: async (c: number, ask: DotsAsk) => ({ ...(await r.lengthDots(c, ask)), ...ask }), pulseNear: r.pulseNear.bind(r) } as unknown as Source;
  const s = new ShapedSource(inner, r.info);
  const at = asked(377_000_000, 377_150_000);
  const [own, ownNear] = [(await s.lengthDots!(SWDIO, at))!, (await s.pulseNear(SWDIO, { ...at, x: 300, y: 38, reach: 100 }))!];
  assert.ok(own.labels.length > 0);
  s.setOffset(SWDIO, BY);
  const moved = { ...at, start: at.start + BY, end: at.end + BY };
  const [got, near] = [(await s.lengthDots!(SWDIO, moved))!, (await s.pulseNear(SWDIO, { ...moved, x: 300, y: 38, reach: 100 }))!];
  assert.deepEqual([got.start, got.end], [moved.start, moved.end]);
  assert.deepEqual(got.labels, own.labels.map((l) => ({ ...l, from: l.from + BY })));
  assert.deepEqual(near, { ...ownNear, from: ownNear.from + BY, to: ownNear.to + BY });
});
