// What a view calls its channels: the names the module gives a recording's (crates/look's, whose table
// testdata/view/names.json is), and those that a page gives over them.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { Names } from "../src/render/names.ts";
import { workedOut, type Channel } from "../src/source.ts";
import { summaryFacts } from "../src/summary.ts";
import { wasm } from "../scripts/node-wasm.ts";

interface Shown {
  readonly channels: readonly string[];
  readonly worked_out?: readonly string[];
  readonly as: readonly string[];
}
const table = JSON.parse(readFileSync(new URL("../../testdata/view/names.json", import.meta.url), "utf8")) as { shown: Shown[] };

/** What a view knows of a recording of the wires `names`, those of `worked` worked out from others. */
function recording(names: readonly string[], worked: readonly string[] = []) {
  const channels = names.map((name) => (worked.includes(name) ? { name, kind: "analog", derived: {} } : { name, kind: "digital" })) as unknown as Channel[];
  return { channels, shown: wasm()().shownNames([...names], Uint32Array.from(workedOut(channels))) };
}

test("a view calls the channels of a recording as the table has them, and each whole beside that", () => {
  for (const { channels, worked_out, as } of table.shown) {
    const names = new Names(recording(channels, worked_out));
    assert.deepEqual(channels.map((c) => names.of(c)), channels.map((whole, i) => ({ shown: as[i], whole })));
  }
});

test("a name that a page gave stays, and a channel whose short name it is goes by its whole one", () => {
  const names = new Names(recording(["top.scl", "top.sda", "top.led"]));
  names.given = new Map([["top.led", "sda"]]);
  const all = () => ["top.scl", "top.sda", "top.led"].map((c) => names.of(c));
  assert.deepEqual(all(), [{ shown: "scl", whole: "top.scl" }, { shown: "top.sda", whole: "top.sda" }, { shown: "sda", whole: "sda" }]);
  // The decode is told only those that show under another.
  assert.deepEqual([...names.shown], [["top.scl", "scl"], ["top.led", "sda"]]);
  names.given = new Map();
  assert.deepEqual(all().map((n) => n.shown), ["scl", "sda", "led"]);
  names.info = recording(["top.scl", "SDA"]);
  assert.equal(names.of("top.scl").shown, "top.scl");
});

test("the facts name the channels as they show", () => {
  const { channels, shown } = recording(["top.scl", "top.sda"]);
  const info = { timebase: { num: 1, den: 1e6 }, length: 1000, channels: channels.map((c) => ({ ...c, end: 1000 })), shown } as unknown as Parameters<typeof summaryFacts>[0];
  assert.equal(summaryFacts(info, [], new Names(info).shown)[1][1], "2 channels: scl, sda");
});

test("a digital channel made from one of the wires leaves them short", () => {
  const wires = ["top.scl", "top.sda"].map((name) => ({ name, kind: "digital" }));
  const channels = [...wires, { name: "scl digital", kind: "digital", levels: { of: "top.scl", low: "1", high: "2" } }] as unknown as Channel[];
  const shown = wasm()().shownNames(channels.map((c) => c.name), Uint32Array.from(workedOut(channels)));
  assert.deepEqual(shown, ["scl", "sda", "scl digital"]);
});
