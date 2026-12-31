// What the Open page's Undo says a step changed (site/changes.ts), in the words of
// testdata/view/undo.json.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileSaid, laidSaid, rowsSaid, said, setupSaid, shared, WHATS, type Filed, type SetupStand } from "../../site/changes.ts";

const table = JSON.parse(readFileSync(new URL("../../testdata/view/undo.json", import.meta.url), "utf8")) as { words: { what: string; away: string | null }[] };

test("the words are the table's", () => {
  assert.deepEqual(
    WHATS.map((what) => ({ what, away: said(what, ["{}", "{}"]).away })),
    table.words,
  );
});

const swd = { id: "swd", decoder: "swd", version: 1, label: null };
const uart = { id: "tx", decoder: "uart", version: 1, label: "Console" };
const file = (over: Partial<Filed> = {}): Filed => ({ notes: [{ id: "a", label: "First" }, { id: "b" }], tables: [swd, uart], gone: [], opens: { expected: [], expected_kinds: [] }, ...over });
const named = (t: { decoder: string; label: string | null }) => t.label ?? t.decoder.toUpperCase();
const is = (over: Partial<Filed>) => {
  const { says, away, back, forth } = fileSaid(file(), file(over), named);
  return [says, away, back, forth];
};

test("a change of the file is said by what went, came or is another, and shows that", () => {
  assert.deepEqual(is({ notes: [{ id: "b" }] }), ["note taken out", "Taken out: First", { note: "a" }, null]);
  assert.deepEqual(is({ notes: [{ id: "a", label: "First" }] }), ["note taken out", "Taken out: b", { note: "b" }, null]);
  assert.deepEqual(is({ notes: [...file().notes, { id: "c" }] }), ["note added", null, null, { note: "c" }]);
  assert.deepEqual(is({ notes: [{ id: "a", label: "Second" }, { id: "b" }] }), ["note changed", null, { note: "a" }, { note: "a" }]);
  assert.deepEqual(is({ notes: [{ id: "z", label: "First" }, { id: "b" }] }), ["note changed", null, { note: "a" }, { note: "z" }]);
  assert.deepEqual(is({ notes: [...file().notes].reverse() }), ["note moved", null, { note: "a" }, { note: "a" }]);
  assert.deepEqual(is({ gone: [{ id: "x/1", label: "Theirs" }] }), ["note taken out", "Taken out: Theirs", { note: "x/1" }, null]);
  assert.deepEqual(is({ tables: [swd] }), ["decoder taken off", "Taken off: Console", { decoder: "tx" }, null]);
  assert.deepEqual(is({ tables: [] }), ["decoder taken off", "Taken off: SWD, Console", { decoder: "swd" }, null]);
  assert.deepEqual(is({ tables: [{ ...swd, version: 2 }, uart] }), ["decoder changed", null, { decoder: "swd" }, { decoder: "swd" }]);
  assert.deepEqual(is({ opens: { expected: ["swd"], expected_kinds: [] } }), ["expected errors changed", null, null, null]);
});

test("rows joined say with which", () => {
  assert.equal(shared("I", "V1").away, "I is in one row with V1");
  assert.equal(shared("I", null).away, "I has a row of its own");
});

test("the rows are said by what is hidden, kept or moved, and nothing by an order given that they had", () => {
  const rows = { hidden: [] as string[], decoders: [] as string[], kept: [] as string[], order: null as string[] | null, shown: ["A", "B", "C"] };
  const names = { channel: (n: string) => n, decoder: (id: string) => id.toUpperCase() };
  const now = (over: Partial<typeof rows>) => {
    const s = rowsSaid(rows, { ...rows, ...over }, names);
    return s && [s.says, s.away, s.back, s.forth];
  };
  assert.equal(now({ order: ["A", "B", "C"] }), null);
  assert.deepEqual(now({ hidden: ["B"], shown: ["A", "C"] }), ["row hidden", "Hidden: B", { channel: "B" }, null]);
  assert.deepEqual(now({ decoders: ["swd"] }), ["row hidden", "Hidden: SWD", { decoder: "swd" }, null]);
  assert.deepEqual(now({ kept: ["C"] }), ["row kept at the top", null, { channel: "C" }, { channel: "C" }]);
  assert.deepEqual(now({ shown: ["C", "A", "B"] }), ["row moved", null, { channel: "C" }, { channel: "C" }]);
  assert.deepEqual(now({ shown: ["B", "C", "A"] }), ["row moved", null, { channel: "A" }, { channel: "A" }]);
  assert.deepEqual(now({ kept: ["C"], hidden: ["B"], shown: ["A", "C"] })!.slice(0, 2), ["rows changed", null]);
});

test("a persistence view only opened is no change", () => {
  const view = (id: string, changed: boolean, around = 1) => ({ name: `At ${id}`, changed, view: { table: { id, around } } });
  assert.equal(laidSaid([], [view("c", false)]), null);
  assert.equal(laidSaid([], [view("c", true)])!.says, "persistence view changed");
  assert.equal(laidSaid([view("c", false)], [view("c", true, 2)])!.says, "persistence view changed");
  assert.equal(laidSaid([view("c", true), view("d", false)], [view("d", false)])!.away, "At c: taken away");
});

test("a capture's setup is said by what was done to it", () => {
  const row = (key: string, over = {}) => ({ key, take: true, name: "", unit: "", shape: { offset: 0, keep: null }, ...over });
  const setup = (rows = [row("D0"), row("D1")], over: Partial<SetupStand> = {}): SetupStand => ({ rows, aligns: {}, clocks: {}, mets: [], as: "x", title: "", meta: "", stored: ["19"], hides: [], took: "", ...over });
  const now = (rows: SetupStand["rows"] | undefined, over: Partial<SetupStand> = {}, was = setup()) => {
    const s = setupSaid(was, { ...setup(), ...(rows && { rows }), ...over }, { channel: (key) => (key === "D1" ? "SDA" : key), movedBy: (key) => (key === "D0" ? 100 : 0) });
    return s && [s.says, s.away, s.back];
  };
  const keep = (from: number, to: number) => ({ shape: { offset: 0, keep: { from, to } } });
  assert.equal(now(undefined), null);
  assert.deepEqual(now([row("D0", { name: "SCL" }), row("D1")]), ["channel renamed", null, { channel: "D0" }]);
  assert.deepEqual(now([row("D0"), row("D1", { unit: "V" })]), ["unit changed", null, { channel: "D1" }]);
  assert.deepEqual(now([row("D0", { take: false }), row("D1")]), ["channel left out", null, { channel: "D0" }]);
  // One gone is that, whatever the others' places.
  assert.deepEqual(now([row("D0")]), ["channel removed", "Removed: SDA", { channel: "D1" }]);
  assert.deepEqual(now([row("D1"), row("D0")]), ["row moved", null, { channel: "D1" }]);
  assert.deepEqual(now([row("D0", { shape: { offset: 5, keep: null } }), row("D1")]), ["channel moved", null, { channel: "D0" }]);
  // A cut is shown where the channel lies, moved, and says what is gone; giving some back takes nothing.
  assert.deepEqual(now([row("D0", keep(10, 90)), row("D1")]), ["channel trimmed", "Trimmed: D0", { channel: "D0", stretch: [110, 110] }]);
  assert.equal(now([row("D0"), row("D1", keep(10, 90))])![1], "Trimmed: SDA");
  assert.deepEqual(now([row("D0", keep(10, 90)), row("D1")], {}, setup([row("D0", { name: "SCL", ...keep(10, 95) }), row("D1")]))![0], "channel renamed");
  assert.deepEqual(now([row("D0", keep(5, 90)), row("D1")], {}, setup([row("D0", keep(10, 90)), row("D1")])), ["channel trimmed", null, { channel: "D0" }]);
  assert.deepEqual(now([row("D0", keep(10, 90)), row("D1", keep(10, 90))]), ["channels trimmed", "Trimmed: 2 channels", { channel: "D0", stretch: [110, 110] }]);
  assert.equal(now(undefined, { aligns: { a: 5 } })![0], "recording moved");
  assert.equal(now(undefined, { clocks: { a: { stretch: { num: 1, den: 1 }, pins: [1] } } as never })![0], "recording held");
  assert.equal(now(undefined, { title: "T" })![0], "title changed");
  assert.equal(now(undefined, { as: "y" })![0], "recording renamed");
  assert.equal(now(undefined, { stored: ["3"] })![0], "way it's stored changed");
});
