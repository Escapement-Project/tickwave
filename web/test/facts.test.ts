// A recording's details, from testdata/view/facts.json, which the native viewer's tests read too.
// A `facts` row describes a recording as the page reads it; a `facts_of` row names a fixture this
// test opens through the browser's own reader.

import { basename } from "node:path";
import { test } from "node:test";
import assert from "node:assert/strict";
import type { Channel, RecordingInfo } from "../src/index.ts";
import type { SourceHeader } from "../src/source.ts";
import { briefFacts, recordingFacts } from "../../site/facts.ts";
import { openTickwave } from "../scripts/node-wasm.ts";
import { ratio, runTable } from "./tables.ts";

interface Described {
  name: string;
  title: string | null;
  timebase: [number, number];
  length: number;
  bytes: number | null;
  channels: (Record<string, unknown> & { map?: { origin: number; offset: number; m: [number, number] } })[];
  sources: (Partial<SourceHeader> & { timebase: [number, number] })[];
  meta: Record<string, string>;
  content_id: string | null;
}

/** The recording a row describes, as the reader gives it: its title the header's, else its file's
 * name. */
function info(a: Described): RecordingInfo {
  return {
    title: a.title ?? a.name,
    timebase: ratio(a.timebase),
    length: a.length,
    ...(a.bytes !== null && { bytes: a.bytes }),
    channels: a.channels.map((c) => ({ ...c, ...(c.map && { map: { ...c.map, m: ratio(c.map.m) } }) }) as unknown as Channel),
    sources: a.sources.map((s) => ({ origin: 0, files: [], ...s }) as SourceHeader),
    meta: a.meta,
    ...(a.content_id !== null && { contentId: a.content_id as `blake3:${string}` }),
  };
}

const opened = new Map<string, RecordingInfo>();
for (const name of ["identify-swd.tickwave", "energy.tickwave", "unavailable.tickwave", "phased.tickwave"]) {
  opened.set(name, (await openTickwave(`fixtures/${name}`)).info);
}

runTable("facts", {
  facts: (a) => recordingFacts(info(a.info as Described), a.info.name),
  facts_of: (a) => {
    const got = opened.get(a.fixture);
    if (!got) throw new Error(`${a.fixture} isn't opened: add it to the list above`);
    return recordingFacts(got, basename(a.fixture));
  },
});

/** A recording of 1.5 ms at 1 GHz, with `more` of its own. */
const brief = (more: Partial<Described>, notes = "0") =>
  briefFacts(info({ name: "a.tickwave", title: null, timebase: [1_000_000_000, 1], length: 1_500_000, bytes: null, channels: [], sources: [], meta: {}, content_id: null, ...more }), notes);

test("the facts at a glance count the channels by kind, and leave out what the recording doesn't say", () => {
  assert.deepEqual(brief({}), [["Length", "1.500000\u00a0ms"], ["Channels", "none"], ["Notes", "none"], ["Resolution", "1\u00a0ns"]]);
  const channels = [{ name: "A", kind: "digital" }, { name: "V", kind: "analog", unit: "V" }, { name: "B", kind: "digital" }, { name: "?", kind: "unavailable" }];
  assert.deepEqual(brief({ channels }, "691 so far").slice(1, 3), [["Channels", "2 digital, 1 analog, 1 unavailable"], ["Notes", "691 so far"]]);
});

test("the facts at a glance name the capture a recording came from, and count the others", () => {
  const source = (format: string, ...files: string[]) => ({ format, files, timebase: [1_000_000_000, 1] as [number, number] });
  const from = (...sources: Described["sources"]) => brief({ sources }).slice(4);
  assert.deepEqual(from({ ...source("vcd", "a.vcd"), converter: "tickwave 0.4.0" }), [["Made by", "tickwave 0.4.0"], ["Converted from", "a value change dump: a.vcd"]]);
  assert.deepEqual(from(source("saleae-binary-1", "digital_0.bin", "digital_1.bin", "digital_2.bin")), [["Converted from", "a Saleae export: digital_0.bin and 2 more"]]);
  // A format it has no name for keeps its own, and a source without files is named by it alone.
  assert.deepEqual(from(source("bench")), [["Converted from", "bench"]]);
  assert.deepEqual(from(source("sigrok-sr", "a.sr"), source("vcd", "b.vcd")), [["Converted from", "a sigrok session: a.sr, and 1 other source"]]);
  assert.deepEqual(from(source("csv", "a.csv"), source("vcd", "b.vcd"), source("vcd", "c.vcd")), [["Converted from", "a CSV table: a.csv, and 2 other sources"]]);
});
