// What the Open page says a recording is, at a glance and under "All details": a label and a value
// a row. The native viewer gives all details in the same rows, both held to
// testdata/view/facts.json.

import type { Channel, RecordingInfo } from "tickwave";
import { formatBytes, formatInterval, formatSourceInterval, formatTick } from "../web/src/readouts.ts";
import { axisTick, firstAt, IDENTITY, mOf, readingStep, type Ratio } from "../web/src/source.ts";
import { type Marked, of, tr, trMark, trN } from "../web/src/tr.ts";

/** A channel as the details list it: its name, an analog one's unit, and how it was moved, and
 * where it holds the source's data, where it states them. Its header states both in its source's
 * ticks, `m` of the recording's each: the move as a time, the span where it lies in the view. */
export function channelFacts(c: Channel, tb: Ratio, m: Ratio): string {
  const notes = c.kind === "analog" ? [tr("analog"), c.unit] : c.kind === "unavailable" ? [tr("unavailable to this version")] : [];
  if (c.offset) {
    const { ticks, kind } = c.offset;
    const by = formatSourceInterval(Math.abs(ticks), tb, m);
    if (kind === "delay") notes.push(ticks > 0 ? tr("moved {by} later for a known delay", { by }) : tr("moved {by} earlier for a known delay", { by }));
    else notes.push(ticks > 0 ? tr("moved {by} later ({kind})", { by, kind }) : tr("moved {by} earlier ({kind})", { by, kind }));
  }
  // A recording with a channel moved or cut states each channel's span of source data.
  const at = (k: number) => formatInterval(axisTick((c.kind !== "unavailable" && c.map) || IDENTITY, k), tb, m);
  if (c.kept) notes.push(tr("source data from {from} to {to}", { from: at(c.kept.from), to: at(c.kept.to) }));
  return notes.length > 0 ? `${c.name} (${notes.join(", ")})` : c.name;
}

/** A source's format by the names its captures go by; another keeps its own. */
const FORMATS: Readonly<Record<string, Marked>> = {
  "saleae-binary-0": trMark("a Saleae export"),
  "saleae-binary-1": trMark("a Saleae export"),
  "sigrok-sr": trMark("a sigrok session"),
  vcd: trMark("a value change dump"),
  csv: trMark("a CSV table"),
};

/** What a recording is, at a glance: `notes` is how many its sidecar has, in words. */
export function briefFacts(info: RecordingInfo, notes: string): [string, string][] {
  const counted = (kind: Channel["kind"], n: number) => {
    if (kind === "digital") return trN(n, "{n} digital", { n });
    return kind === "analog" ? trN(n, "{n} analog", { n }) : trN(n, "{n} unavailable", { n });
  };
  const kinds = (["digital", "analog", "unavailable"] as const).flatMap((kind) => {
    const n = info.channels.filter((c) => c.kind === kind).length;
    return n > 0 ? [counted(kind, n)] : [];
  });
  const rows: [string, string][] = [
    [tr("Length"), formatInterval(info.length, info.timebase, readingStep(info))],
    [tr("Channels"), kinds.join(", ") || tr("none")],
    [tr("Notes"), notes === "0" ? tr("none") : notes],
    [tr("Resolution"), formatTick(info.timebase, readingStep(info))],
  ];
  const [first, ...others] = info.sources ?? [];
  if (first?.converter) rows.push([tr("Made by"), first.converter]);
  if (first) {
    const [file, ...more] = first.files;
    const known = FORMATS[first.format];
    const files = file && more.length > 0 ? trN(more.length, "{file} and {n} more", { file, n: more.length }) : file;
    const from = [known ? of(known) : first.format, files].filter(Boolean).join(": ");
    rows.push([tr("Converted from"), others.length > 0 ? trN(others.length, "{from}, and {n} other source", "{from}, and {n} other sources", { from, n: others.length }) : from]);
  }
  if (info.contentId) rows.push([tr("Content id"), info.contentId]);
  return rows;
}

/** A recording's details, `name` naming it where it has no title. */
export function recordingFacts(info: RecordingInfo, name: string): [string, string][] {
  const rows: [string, string][] = [
    [tr("Recording"), info.title || name],
    [tr("Length"), formatInterval(info.length, info.timebase, readingStep(info))],
    // A merged recording's sources tick at their own rates: the finest one's tick.
    [tr("One tick"), formatTick(info.timebase, readingStep(info))],
    [tr("Channels"), info.channels.map((c, i) => channelFacts(c, info.timebase, readingStep(info, [i]))).join(", ")],
  ];
  if (info.bytes !== undefined) rows.push([tr("Size"), formatBytes(info.bytes)]);
  for (const source of info.sources ?? []) {
    rows.push([tr("From"), [source.title, source.format, ...source.files].filter(Boolean).join(", ")]);
    // A capture trimmed at its start: its own time where the recording's 0 is, by its own clock.
    if (source.origin < 0) {
      const into = firstAt({ origin: source.origin, offset: 0, m: mOf(info.timebase, source) }, 0);
      const [num, den] = source.timebase;
      rows.push([tr("Starts"), tr("{time} into the capture", { time: formatInterval(into, { num, den }) })]);
    }
    // A merged recording's source keeps the metadata of the recording it came from.
    for (const [k, v] of Object.entries(source.meta ?? {})) rows.push([k, v]);
    if (source.rate === "inferred") rows.push([tr("Sample rate"), tr("inferred from the edges")]);
    else if (source.rate === "given") rows.push([tr("Sample rate"), tr("given when it was converted")]);
    if (source.converter) rows.push([tr("Converted by"), source.converter]);
  }
  for (const [k, v] of Object.entries(info.meta ?? {})) rows.push([k, v]);
  if (info.contentId) rows.push([tr("Content id"), info.contentId]);
  return rows;
}
