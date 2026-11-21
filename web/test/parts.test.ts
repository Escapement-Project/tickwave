// A bundled sidecar's annotations read a range at a time (FORMAT.md, "Annotations"): the bundle
// holds the hand-written file and each generator file's first line, and the parts hold the lines,
// each fetched only where its span meets the range asked for. identify-swd.bundle.tickwave holds
// two parts, ticks 376,719,436 to 387,020,485 and 387,012,484 to 389,759,129.

import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { MemoryBytes } from "../src/wasm/bytes.ts";
import { handJson } from "../src/wasm/hand.ts";
import { Opened } from "../src/wasm/opened.ts";
import type { CoreAnnotation } from "../src/annotations.ts";
import { wasm } from "../scripts/node-wasm.ts";
import { layout, partRows } from "./layout.ts";

const at = (p: string) => new URL(`../${p}`, import.meta.url);
const BUNDLE = at("fixtures/identify-swd.bundle.tickwave");
const NO_BUNDLE = !existsSync(BUNDLE) && "needs target/release/tickwave: scripts/generate.ts bundles with it";
const FILE = NO_BUNDLE ? new Uint8Array() : new Uint8Array(readFileSync(BUNDLE));

/** Whether any read of `bytes` took any byte of `[from, to)`. */
const readAny = (bytes: MemoryBytes, [from, to]: readonly [number, number]) => bytes.reads.some(([a, b]) => a < to && b > from);

test("a span reads the parts it meets and no other, each once; every part read, it is the sidecar resolved whole", { skip: NO_BUNDLE }, async () => {
  const l = layout(FILE);
  const rows = partRows(FILE, l.parts!);
  assert.deepEqual(
    rows.map((r) => [r.start, r.end]),
    [
      [376_719_436, 387_020_485],
      [387_012_484, 389_759_129],
    ],
  );
  const bytes = new MemoryBytes(FILE, "identify-swd.bundle.tickwave");
  // A first read of the footer alone, so the parts come by range.
  const r = await Opened.open(wasm(), bytes, FILE.length - l.footer);
  assert.ok(!readAny(bytes, [rows[0].from, rows[1].to]));
  const first = (await r.annotations([0, 380_000_000]))!;
  assert.equal(first.complete, false);
  assert.ok(readAny(bytes, [rows[0].from, rows[0].to]));
  assert.ok(!readAny(bytes, [rows[1].from, rows[1].to]), "the part the span misses");
  // Its generated annotations all start in the part's span, and the hand-written file's refs wait
  // for every part, as do the bundle's problems.
  const generated = first.list.filter((a) => a.source !== null);
  assert.ok(generated.length > 0);
  assert.ok(generated.every((a) => a.start >= rows[0].start && a.start <= rows[0].end));
  assert.ok(first.list.every((a) => !a.ref));
  assert.deepEqual(first.problems, []);
  // The same span again reads nothing.
  const reads = bytes.reads.length;
  assert.deepEqual(await r.annotations([0, 380_000_000]), first);
  assert.equal(bytes.reads.length, reads);
  // A span the second part meets reads it; the first comes from what was read.
  const second = (await r.annotations([388_000_000, 389_000_000]))!;
  assert.ok(readAny(bytes, [rows[1].from, rows[1].to]));
  assert.equal(second.complete, true);
  assert.equal((await r.annotations(null))!.complete, true);
  // Every part read: the list is the sidecar's files resolved whole, by the resolver a sidecar
  // beside a recording goes through, refs and all.
  const { json } = handJson(readFileSync(at("fixtures/identify-swd.annotations.toml"), "utf8"), "identify-swd.annotations.toml");
  const whole = (JSON.parse(r.resolveAnnotations(json, ["identify-swd.swd.jsonl"], [readFileSync(at("fixtures/identify-swd.swd.jsonl"), "utf8")], null)) as { annotations: CoreAnnotation[] }).annotations;
  assert.ok(whole.some((a) => a.ref));
  assert.deepEqual(second.list, whole);
  assert.deepEqual(second.problems, []);
});

test("a recording that bundles none reads nothing for its annotations", async () => {
  const one = new MemoryBytes(new Uint8Array(readFileSync(at("fixtures/identify-swd.tickwave"))), "identify-swd.tickwave");
  const r = await Opened.open(wasm(), one);
  const reads = one.reads.length;
  assert.equal(await r.annotations(null), null);
  assert.equal(one.reads.length, reads);
});

test(
  "a bundled generator's file of a later minor version keeps every line, without what this version doesn't know, and a note says what was left out",
  { skip: !existsSync(at("fixtures/later-lines.bundle.tickwave")) && "needs target/release/tickwave: scripts/generate.ts bundles with it" },
  async () => {
    const read = async (path: string) => {
      const file = new Uint8Array(readFileSync(at(path)));
      return (await (await Opened.open(wasm(), new MemoryBytes(file, path))).annotations(null))!;
    };
    const known = await read("fixtures/identify-swd.bundle.tickwave");
    const later = await read("fixtures/later-lines.bundle.tickwave");
    assert.ok(known.list.length > 600);
    assert.deepEqual(later.list, known.list);
    assert.deepEqual(later.problems, known.problems);
    assert.deepEqual(known.notes, []);
    assert.deepEqual(later.notes, ['identify-swd.swd.jsonl: "tickwave-annotations/1.2" is newer than this reader, which leaves out annotation.confidence']);
  },
);

test(
  "a bundled 1.1 sidecar gives its analyses, and each alias of a decoded item at the index it takes in the list",
  { skip: !existsSync(at("fixtures/decoding.bundle.tickwave")) && "needs target/release/tickwave: scripts/generate.ts bundles with it" },
  async () => {
    const file = new Uint8Array(readFileSync(at("fixtures/decoding.bundle.tickwave")));
    const r = await Opened.open(wasm(), new MemoryBytes(file, "decoding.bundle.tickwave"));
    const alias = { id: "first-read", ref: "wire/transfer/377094557", label: "The first read", kind: null, text: null, paint: null, values: null };
    // The bundle alone: of the eight before it, only attach and reset-clock resolve without the
    // generated annotations, so the alias's place in the file, 8, is index 2 in the list.
    const bundle = (await r.annotations([0, 0]))!;
    assert.deepEqual(
      bundle.list.map((a) => a.id),
      ["attach", "reset-clock"],
    );
    assert.deepEqual(bundle.pending, [{ place: 2, alias }]);
    assert.deepEqual(bundle.analyses, [{ id: "wire", decoder: "swd", version: 1, label: null, inputs: { SWCLK: "SWCLK", SWDIO: "SWDIO" }, settings: {} }]);
    // Every part read, every alias of a generated annotation resolves: index 8.
    const whole = (await r.annotations(null))!;
    assert.ok(whole.complete);
    assert.deepEqual(whole.pending, [{ place: 8, alias }]);
    assert.ok(!whole.list.some((a) => a.id === "first-read"));
  },
);
