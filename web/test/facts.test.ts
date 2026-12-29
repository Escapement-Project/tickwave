// What the page says a recording is, from testdata/view/facts.json, which the native viewer's tests
// read too. A `facts` or a `brief` row describes a recording as the page reads it; a `facts_of` row
// names a fixture this test opens through the browser's own reader.

import { basename } from "node:path";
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
  brief: (a) => briefFacts(info(a.info as Described), a.notes),
  facts: (a) => recordingFacts(info(a.info as Described), a.info.name),
  facts_of: (a) => {
    const got = opened.get(a.fixture);
    if (!got) throw new Error(`${a.fixture} isn't opened: add it to the list above`);
    return recordingFacts(got, basename(a.fixture));
  },
});
