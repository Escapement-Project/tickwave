// What the Open page says a recording is, at a glance and under "All details": a label and a value
// a row. The native viewer gives all details in the same rows, both held to
// testdata/view/facts.json.

import type { Channel, RecordingInfo } from "tickwave";
import { formatBytes, formatInterval, formatSourceInterval, formatTick } from "../web/src/readouts.ts";
import { axisTick, firstAt, IDENTITY, mOf, readingStep, type Ratio } from "../web/src/source.ts";

/** A channel as the details list it: its name, an analog one's unit, and how it was moved, and
 * where it holds the source's data, where it states them. Its header states both in its source's
 * ticks, `m` of the recording's each: the move as a time, the span where it lies in the view. */
export function channelFacts(c: Channel, tb: Ratio, m: Ratio): string {
  const notes = c.kind === "analog" ? ["analog", c.unit] : c.kind === "unavailable" ? ["unavailable to this version"] : [];
  if (c.offset) {
    const why = c.offset.kind === "delay" ? "for a known delay" : `(${c.offset.kind})`;
    notes.push(`moved ${formatSourceInterval(Math.abs(c.offset.ticks), tb, m)} ${c.offset.ticks > 0 ? "later" : "earlier"} ${why}`);
  }
  // A recording with a channel moved or cut states each channel's span of source data.
  const at = (k: number) => formatInterval(axisTick((c.kind !== "unavailable" && c.map) || IDENTITY, k), tb, m);
  if (c.kept) notes.push(`source data from ${at(c.kept.from)} to ${at(c.kept.to)}`);
  return notes.length > 0 ? `${c.name} (${notes.join(", ")})` : c.name;
}

/** A source's format by the names its captures go by; another keeps its own. */
const FORMATS: Readonly<Record<string, string>> = {
  "saleae-binary-0": "a Saleae export",
  "saleae-binary-1": "a Saleae export",
  "sigrok-sr": "a sigrok session",
  vcd: "a value change dump",
  csv: "a CSV table",
};

/** What a recording is, at a glance: `notes` is how many its sidecar has, in words. */
export function briefFacts(info: RecordingInfo, notes: string): [string, string][] {
  const kinds = (["digital", "analog", "unavailable"] as const).flatMap((kind) => {
    const n = info.channels.filter((c) => c.kind === kind).length;
    return n > 0 ? [`${n} ${kind}`] : [];
  });
  const rows: [string, string][] = [
    ["Length", formatInterval(info.length, info.timebase, readingStep(info))],
    ["Channels", kinds.join(", ") || "none"],
    ["Notes", notes === "0" ? "none" : notes],
    ["Resolution", formatTick(info.timebase, readingStep(info))],
  ];
  const [first, ...others] = info.sources ?? [];
  if (first?.converter) rows.push(["Made by", first.converter]);
  if (first) {
    const [file, ...more] = first.files;
    const from = [FORMATS[first.format] ?? first.format, file && `${file}${more.length > 0 ? ` and ${more.length} more` : ""}`].filter(Boolean).join(": ");
    rows.push(["Converted from", others.length > 0 ? `${from}, and ${others.length} other ${others.length === 1 ? "source" : "sources"}` : from]);
  }
  if (info.contentId) rows.push(["Content id", info.contentId]);
  return rows;
}

/** A recording's details, `name` naming it where it has no title. */
export function recordingFacts(info: RecordingInfo, name: string): [string, string][] {
  const rows: [string, string][] = [
    ["Recording", info.title || name],
    ["Length", formatInterval(info.length, info.timebase, readingStep(info))],
    // A merged recording's sources tick at their own rates: the finest one's tick.
    ["One tick", formatTick(info.timebase, readingStep(info))],
    ["Channels", info.channels.map((c, i) => channelFacts(c, info.timebase, readingStep(info, [i]))).join(", ")],
  ];
  if (info.bytes !== undefined) rows.push(["Size", formatBytes(info.bytes)]);
  for (const source of info.sources ?? []) {
    rows.push(["From", [source.title, source.format, ...source.files].filter(Boolean).join(", ")]);
    // A capture trimmed at its start: its own time where the recording's 0 is, by its own clock.
    if (source.origin < 0) {
      const into = firstAt({ origin: source.origin, offset: 0, m: mOf(info.timebase, source) }, 0);
      const [num, den] = source.timebase;
      rows.push(["Starts", `${formatInterval(into, { num, den })} into the capture`]);
    }
    // A merged recording's source keeps the metadata of the recording it came from.
    for (const [k, v] of Object.entries(source.meta ?? {})) rows.push([k, v]);
    if (source.rate === "inferred") rows.push(["Sample rate", "inferred from the edges"]);
    else if (source.rate === "given") rows.push(["Sample rate", "given when it was converted"]);
    if (source.converter) rows.push(["Converted by", source.converter]);
  }
  for (const [k, v] of Object.entries(info.meta ?? {})) rows.push([k, v]);
  if (info.contentId) rows.push(["Content id", info.contentId]);
  return rows;
}
