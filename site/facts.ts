// A recording's details as the Open page lists them under "Recording details": a label and a value
// a row. The native viewer gives the same rows, both held to testdata/view/facts.json.

import type { Channel, RecordingInfo } from "tickwave";
import { formatBytes, formatInterval, formatSourceInterval, formatTick } from "../web/src/readouts.ts";
import { axisTick, IDENTITY, readingStep, type Ratio } from "../web/src/source.ts";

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
    // A capture trimmed at its start: its own time where the recording's 0 is.
    if (source.origin < 0) rows.push(["Starts", `${formatInterval(-source.origin, info.timebase, readingStep(info))} into the capture`]);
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
