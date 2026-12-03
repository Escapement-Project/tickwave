// The notes and decoders on a capture converted on the Open page, carried into the saved
// recording's sidecar: a note on one channel moves with it, the rest keep their time, a decoder
// stays on the channels kept, and what can't be carried is counted.

import { test } from "node:test";
import assert from "node:assert/strict";
import type { Analysis } from "../src/annotations.ts";
import { carriedText, carry, rescale, type Kept, type Note, type Saved } from "../../site/carry.ts";
import { timeText } from "../../site/editor-fields.ts";

const TB = { num: 1_000_000, den: 1 };
const t = (ticks: number) => timeText(ticks, TB);

/** CLK moved 300 ticks later and kept from 1000 to 9000 of its own; DATA moved 200 earlier and
 * kept whole (0 to 10000), named SDA; NOISE left out. Save's recording starts at the capture's
 * tick -200, where DATA's data now starts, so the source's tick 0 lies at its tick 200, and it is
 * 10300 ticks long. */
function saved(): Saved {
  const channels = new Map<string, Kept>([
    ["CLK", { name: "CLK", moved: 300, from: 1000, to: 9000 }],
    ["DATA", { name: "SDA", moved: -200, from: 0, to: 10_000 }],
  ]);
  return { channels, from: { timebase: TB, origin: 0 }, to: { timebase: TB, origin: 200, length: 10_300 } };
}

const note = (id: string, start: number, end: number | null, channels: string[] | null, more: Partial<Note["fields"]> = {}): Note => ({
  fields: { id, ...more },
  start,
  end,
  channels,
});

test("a note on one channel moves with it, one on several or none keeps its time, and channels take their new names", () => {
  const c = carry(
    [
      note("clk", 2000, 2500, ["CLK"], { label: "a clock", measure: { channel: "CLK", what: "rate" } }),
      note("data", 2000, null, ["DATA"], { kind: "bit" }),
      note("both", 2000, 2500, ["CLK", "DATA"]),
      note("all", 2000, 2500, null, { text: "every channel" }),
    ],
    [],
    saved(),
  );
  assert.deepEqual(c.fields, [
    // 2000 + 300 moved + 200 for the recording's start.
    { id: "clk", start: t(2500), end: t(3000), channels: ["CLK"], label: "a clock", measure: { channel: "CLK", what: "rate" } },
    // 2000 - 200 moved + 200.
    { id: "data", start: t(2000), channels: ["SDA"], kind: "bit" },
    { id: "both", start: t(2200), end: t(2700), channels: ["CLK", "SDA"] },
    { id: "all", start: t(2200), end: t(2700), text: "every channel" },
  ]);
  assert.deepEqual([c.outside, c.past, c.unkept, c.aliases, c.decoders], [0, 0, 0, 0, 0]);
});

test("a note outside what is kept of its channels stays, counted; one past the recording, on a channel left out, or naming a decoded item is left out", () => {
  const c = carry(
    [
      // CLK's own 500..600 lies before its kept 1000: still in the recording, at 1000..1100.
      note("before-kept", 500, 600, ["CLK"]),
      // Every channel's, where only DATA's data is: inside what is kept.
      note("data-only", 9500, null, null),
      // Moved 300 later, past the recording's end at 10300.
      note("past", 10_000, null, ["CLK"]),
      // A span reaching past the end ends there: 10200 to 10500, past CLK's kept data too.
      note("reaching", 9700, 10_000, ["CLK"], { measure: { channel: "NOISE", what: "rate" } }),
      note("noise", 3000, null, ["NOISE"]),
      note("part-noise", 3000, null, ["NOISE", "DATA"]),
      note("named", 0, null, null, { ref: "wire/transfer/2000" }),
    ],
    [],
    saved(),
  );
  assert.deepEqual(
    c.fields.map((f) => [f.id, f.start, f.end, f.channels, f.measure]),
    [
      ["before-kept", t(1000), t(1100), ["CLK"], undefined],
      ["data-only", t(9700), undefined, undefined, undefined],
      ["reaching", t(10_200), t(10_300), ["CLK"], undefined],
      ["part-noise", t(3200), undefined, ["SDA"], undefined],
    ],
  );
  assert.deepEqual([c.outside, c.past, c.unkept, c.aliases], [2, 1, 1, 1]);
  assert.equal(carriedText(c), "The new sidecar holds 4 notes from the capture, 2 outside what was kept. Left out: 1 note outside the recording, 1 note on channels not kept, 1 note naming a decoded item.");
});

test("a saved recording at another rate: its ticks are the capture's at its rate, exactly, the nearest with halves away from zero", () => {
  const fast = { num: 2_500_000, den: 1 };
  const channels = new Map<string, Kept>([["CLK", { name: "CLK", moved: -3, from: 0, to: 10_000 }]]);
  const c = carry([note("odd", 3, null, null), note("clk", 1001, 1003, ["CLK"])], [], {
    channels,
    from: { timebase: TB, origin: 0 },
    to: { timebase: fast, origin: 0, length: 25_000 },
  });
  // 3 at 2.5 a tick is 7.5: 8. On CLK, 1001 is 2502.5 and its move -3 is -7.5: 2503 - 8.
  assert.deepEqual(
    c.fields.map((f) => [f.id, f.start, f.end]),
    [
      ["odd", timeText(8, fast), undefined],
      ["clk", timeText(2495, fast), timeText(2500, fast)],
    ],
  );
  assert.equal(rescale(-3, TB, fast), -8);
  // Past 2^53 in the product, where the float formula is a tick off.
  const [from, to, tick] = [{ num: 999_999_937, den: 1 }, { num: 999_999_929, den: 1 }, 9_007_199_254_740_881];
  assert.equal(rescale(tick, from, to), 9_007_199_182_683_282);
  assert.notEqual(Math.round((tick * to.num * from.den) / (to.den * from.num)), 9_007_199_182_683_282);
});

test("a capture whose source's tick 0 isn't its own tick 0: a note keeps its source tick", () => {
  const channels = new Map<string, Kept>([["CLK", { name: "CLK", moved: 300, from: 0, to: 10_000 }]]);
  const c = carry([note("all", 2000, null, null), note("clk", 2000, null, ["CLK"])], [], {
    channels,
    from: { timebase: TB, origin: 500 },
    to: { timebase: TB, origin: 300, length: 20_000 },
  });
  // Source tick 1500 in both: at 1800 in the saved recording, CLK's note 300 later.
  assert.deepEqual(
    c.fields.map((f) => [f.id, f.start]),
    [
      ["all", t(1800)],
      ["clk", t(2100)],
    ],
  );
});

const table = (id: string, decoder: string, inputs: Analysis["inputs"], settings: Analysis["settings"] = {}): Analysis => ({ id, decoder, version: 1, label: null, inputs, settings });

test("a decoder stays on the channels kept, reading their new names, and one reading a channel left out goes with every decoder reading it", () => {
  const c = carry(
    [],
    [
      table("wire", "swd", { SWCLK: "CLK", SWDIO: "DATA" }, { turnaround: 2 }),
      // Listed before the decoder it reads, which goes.
      table("mem", "mem-ap", { accesses: { analysis: "noisy" } }),
      table("adi", "adiv5", { transfers: { analysis: "wire" } }),
      table("noisy", "clock", { clock: "NOISE" }),
    ],
    saved(),
  );
  assert.deepEqual(c.decode, [table("wire", "swd", { SWCLK: "CLK", SWDIO: "SDA" }, { turnaround: 2 }), table("adi", "adiv5", { transfers: { analysis: "wire" } })]);
  assert.equal(c.decoders, 2);
  assert.equal(carriedText(c), "The new sidecar holds 2 decoders from the capture. Left out: 2 decoders on channels not kept.");
});

test("Save says nothing where there were neither notes nor decoders", () => {
  assert.equal(carriedText(carry([], [], saved())), null);
});
