// What a view's rows are made of: the wires' names after a decoder's, what a page's cited item
// leaves out, and what a reader moves whole. rows.test.ts holds the rows themselves.

import { test } from "node:test";
import assert from "node:assert/strict";
import { listOf, type Listing } from "../src/elements/listing.ts";
import { rowId } from "../src/render/listed.ts";
import type { Name } from "../src/render/names.ts";
import type { Analyses, AnalysisInfo } from "../src/decode/protocol.ts";

/** An analysis `id` of rows named `rows`, whose first draws its parts on the wire where `wires`
 * names any. */
const analysis = (id: string, reads: number | null, wires: Record<string, string>, rows: (string | null)[]): AnalysisInfo =>
  ({
    id,
    label: id.toUpperCase(),
    decoder: id,
    reads,
    lanes: rows.length,
    listed: rows.map((name, i) => [i, 1, name, reads === null && i === 0 ? 0 : null]),
    lead: 0,
    bits: reads === null ? [["bits", [0]]] : [],
    inputs: Object.entries(wires),
  }) as unknown as AnalysisInfo;

const names = ["CLK", "LED", "OUT", "IN"];
const analyses = {
  // Its ports, unlike its table, in the order SPI names them.
  decoders: [{ name: "spi", ports: [{ name: "sck" }, { name: "mosi" }, { name: "miso" }] }, { name: "clock", ports: [{ name: "clock" }] }],
  analyses: [
    analysis("spi", null, { miso: "IN", mosi: "OUT", sck: "CLK" }, ["bytes", "notes"]),
    analysis("flash", 0, {}, [null]),
    analysis("clock", null, { clock: "CLK" }, [null, "examples"]),
  ],
  order: [0, 1, 2],
} as unknown as Analyses;

const called = (c: number): Name => ({ shown: names[c] === "LED" ? "lamp" : names[c], whole: `top.${names[c]}` });
const channels = (...of: number[]) => new Map(of.map((c) => [c, called(c)]));

const listing = (over: Partial<Listing> = {}): Listing => ({
  channels: channels(0, 1, 2, 3),
  info: { channels: names.map((name) => ({ name })) } as unknown as Listing["info"],
  called,
  groups: new Map(),
  analyses,
  given: null,
  grips: false,
  finger: false,
  order: null,
  open: new Set(),
  opened: new Set(),
  hidden: new Set(),
  kept: new Set(),
  lengths: new Set(),
  levels: null,
  shut: new Set(),
  cited: null,
  wires: false,
  width: 1000,
  ...over,
});
const said = (from: Listing) => listOf(from).list.rows.map((r) => (r.beside ? `${r.name}: ${r.beside}` : r.name));

test("a row of how long each pulse lasts stands under its channel's, and goes where that does", () => {
  const [CLK, LED] = [0, 1];
  const long = "how long each lasts";
  assert.deepEqual(said(listing({ lengths: new Set([CLK, LED]) })), ["CLK", `: ${long}`, "OUT", "IN", "SPI", "FLASH: on SPI", "CLOCK", "lamp", `: ${long}`]);
  const { rows, first } = listOf(listing({ lengths: new Set([LED]) })).list;
  const [lamp, under] = rows.slice(-2);
  assert.deepEqual([under.row, under.of], [{ kind: "lengths", of: LED }, lamp.of]);
  assert.ok(!first.some((r) => r.kind !== "channel" && r.kind !== "wire" && r.kind !== "decoder"), "the spare height isn't shared with it");
  // Folded, SPI has no rows for its wires.
  const alone = { ...analyses, analyses: analyses.analyses.slice(0, 1), order: [0] };
  assert.deepEqual(said(listing({ analyses: alone, lengths: new Set([CLK]) })), ["SPI: CLK OUT IN", "lamp"]);
});

test("the form for a digital channel stands under its trace, or in the place of the one it changes", () => {
  const LED = 1;
  const made = (levels: Listing["levels"]) => listOf(listing({ levels })).list.rows.map((r) => (r.row.kind === "levels" ? `form of ${r.row.of}` : r.name));
  const rows = ["CLK", "OUT", "IN", "SPI", "FLASH", "CLOCK", "lamp"];
  assert.deepEqual(made({ of: LED, under: LED, instead: null }), [...rows, "form of 1"]);
  assert.equal(listOf(listing({ levels: { of: LED, under: LED, instead: null } })).list.rows.at(-1)!.whole, undefined, "its name is its field's to say");
  // OUT is a wire of SPI's here, whose own row the form takes.
  assert.deepEqual(made({ of: LED, under: LED, instead: 2 }), ["CLK", "form of 1", ...rows.slice(2)]);
  const without = listing({ channels: channels(0, 1, 3), analyses: null, levels: { of: LED, under: LED, instead: 2 } });
  assert.deepEqual(listOf(without).list.rows.map((r) => r.row.kind), ["channel", "channel", "levels", "channel"], "one with no row has the form under the trace");
});

test("a row says its channels' whole names beside those it draws", () => {
  const whole = (from: Listing) => listOf(from).list.rows.map((r) => r.whole ?? null);
  const alone = { ...analyses, analyses: analyses.analyses.slice(0, 1), order: [0] };
  assert.deepEqual(whole(listing({ analyses: null })), ["CLK", "LED", "OUT", "IN"].map((n) => ({ name: `top.${n}` })));
  assert.deepEqual(whole(listing({ analyses: alone }))[0], { beside: "top.CLK top.OUT top.IN" });
  assert.deepEqual(whole(listing({ analyses: alone, open: new Set(["spi"]) }))[0], null);
});

test("decoders that share a wire stand under one set of wires, each with what it reads", () => {
  assert.deepEqual(said(listing()), ["CLK", "OUT", "IN", "SPI", "FLASH: on SPI", "CLOCK", "lamp"]);
});

test("a hidden decoder has no row: its wires stand as plain channels, and what reads it stands on them", () => {
  const hiding = (ids: string[], over: Partial<Listing> = {}) => said(listing({ hidden: new Set(ids), ...over }));
  // FLASH where SPI was, as far in, and the wires over it.
  const flash = listOf(listing({ hidden: new Set(["spi"]) })).list.rows;
  assert.deepEqual(flash.map((r) => [r.name, r.beside, r.depth]), [["CLK", "", 0], ["OUT", "", 0], ["IN", "", 0], ["FLASH", "on SPI", 0], ["CLOCK", "", 0], ["lamp", "", null]]);
  // One left alone on its wires doesn't take them away, and has no arrow for them.
  const pair = { ...analyses, analyses: analyses.analyses.slice(0, 2), order: [0, 1] };
  const left = listOf(listing({ analyses: pair, hidden: new Set(["spi"]) })).list.rows;
  assert.deepEqual(left.map((r) => [r.name, r.folds]), [["CLK", false], ["OUT", false], ["IN", false], ["FLASH", false], ["lamp", false]]);
  const bare = hiding(["spi", "flash", "clock"]);
  assert.deepEqual(bare, said(listing({ analyses: null })));
  // Its wires hold no place for it where they have no row.
  assert.deepEqual(hiding(["spi", "flash", "clock"], { channels: channels(0, 1) }), ["CLK", "lamp"]);
  // The page cites an item of it: it has its row.
  assert.ok(hiding(["spi"], { wires: true, cited: { analysis: "spi", lane: 0, all: false } }).some((r) => r.startsWith("SPI")));
});

test("a decoder alone on its wires is one row, its wires after its name in its ports' order", () => {
  const alone = { ...analyses, analyses: analyses.analyses.slice(0, 1), order: [0] };
  assert.deepEqual(said(listing({ analyses: alone })), ["SPI: CLK OUT IN", "lamp"]);
  assert.deepEqual(said(listing({ analyses: alone, open: new Set(["spi"]) })), ["SPI: bytes", "CLK", "OUT", "IN", "notes", "bits", "lamp"]);
  // An overlaid row's label names the row, and not the wire.
  const overlaid = channels(0, 1, 2, 3).set(0, { shown: "Rails", whole: "Rails" });
  assert.deepEqual(said(listing({ analyses: alone, channels: overlaid })), ["SPI: CLK OUT IN", "lamp"]);
  assert.deepEqual(said(listing({ analyses: null, channels: overlaid })), ["Rails", "lamp", "OUT", "IN"]);
  // An article shows the wires at rest, so there is nothing to say after the name.
  assert.deepEqual(said(listing({ analyses: alone, wires: true })), ["CLK", "OUT", "IN", "SPI", "lamp"]);
});

test("a cited item's decoder shows its wires, its row and its bits, and one line for the rest, which opens them all", () => {
  assert.deepEqual(said(listing({ wires: true, cited: { analysis: "spi", lane: 0, all: false } })), ["CLK", "OUT", "IN", "SPI: bytes", "bits", "2 more: FLASH, CLOCK", "lamp"]);
  const cited = { analysis: "clock", lane: 1, all: false };
  assert.deepEqual(said(listing({ wires: true, cited })), ["CLK", "CLOCK: examples", "4 more: OUT, IN, SPI, FLASH", "lamp"]);
  const all = said(listing({ wires: true, cited: { ...cited, all: true } }));
  assert.equal(all.at(-2), "Fewer");
  assert.ok(["OUT", "IN", "FLASH: on SPI"].every((r) => all.includes(r)), all.join(", "));
  // A row the decoder no longer has leaves the rows as they are at rest.
  assert.deepEqual(said(listing({ wires: true, cited: { analysis: "clock", lane: 7, all: false } })), said(listing({ wires: true })));
});

test("the reader moves a decoder with its wires and what stands on it, a hidden wire too", () => {
  const { blocks } = listOf(listing({ channels: channels(0, 1, 2) }));
  assert.deepEqual(blocks.map((b) => b.channels), [[0, 2, 3], [1]]);
  assert.deepEqual(said(listing({ order: ["LED", "CLK", "OUT", "IN"] }))[0], "lamp");
});

test("what is kept at the top comes before the rest, whole, and is counted apart", () => {
  const from = listOf(listing({ kept: new Set(["LED"]) }));
  assert.deepEqual([from.list.rows.map((r) => r.name).at(0), from.list.kept], ["lamp", 1]);
  assert.deepEqual(from.blocks.map((b) => [b.channels, b.kept]), [[[1], true], [[0, 2, 3], false]]);
  // A decoder's wire keeps its decoder, and what stands on it.
  const { list } = listOf(listing({ order: ["LED", "CLK", "OUT", "IN"], kept: new Set(["OUT"]) }));
  assert.deepEqual([list.rows.at(-1)?.name, list.kept], ["lamp", 1]);
  assert.equal(listOf(listing()).list.kept, 0);
});

test("a group that is put away keeps its head and loses its rows", () => {
  const groups = new Map([[0, "a"], [1, "b"], [2, "a"], [3, "a"]]);
  const from = (shut: string[]) => listOf(listing({ analyses: null, groups, order: ["CLK", "OUT", "IN", "LED"], shut: new Set(shut) })).list;
  assert.deepEqual([from([]).rows.length, [...from([]).heads.values()].map((h) => h.group)], [4, ["a", "b"]]);
  assert.deepEqual([from(["a"]).rows.map((r) => r.name), [...from(["a"]).heads.values()].map((h) => h.group)], [["lamp"], ["a", "b"]]);
});

test("the rows' heights are shared as before the reader opened or shut a decoder", () => {
  const first = (over: Partial<Listing>) => listOf(listing(over)).list.first.map(rowId);
  const [none, spi] = [new Set<string>(), new Set(["spi"])];
  const shut = first({});
  assert.deepEqual(first({ open: new Set(["spi", "clock"]) }), shut);
  assert.ok(listOf(listing({ open: spi })).list.rows.length > shut.length);
  // One that opened by itself has its rows' share, folded too.
  const rows = listOf(listing({ open: spi, opened: spi })).list.rows.map((r) => rowId(r.row));
  assert.ok(rows.length > shut.length);
  for (const open of [spi, none]) assert.deepEqual(first({ open, opened: spi }), rows);
});

test("the names' column goes by the view's width, until the names go over their rows", () => {
  const column = (width: number) => {
    const { list } = listOf(listing({ width }));
    return [list.column, list.band];
  };
  const [wide, none] = column(1000);
  const [narrower] = column(700);
  assert.ok(narrower < wide && none === 0);
  const [margin, band] = column(600);
  assert.ok(margin < narrower && band > 0);
});
