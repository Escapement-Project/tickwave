// What a closed view says about its recording, and how far an open one spans: both follow the
// channels the view shows. No DOM, so the wording can be tested without a page.

import { formatBrief, formatBytes } from "./readouts.ts";
import { channelExtent, readingStep, type RecordingInfo } from "./source.ts";
import { trN } from "./tr.ts";

/**
 * The first tick a view of `shown` channels spans: the capture's start, or earlier where a channel's
 * data starts before it, as a channel moved earlier in the convert flow's preview does.
 */
export function shownStart(info: RecordingInfo, shown: readonly number[]): number {
  return Math.min(0, ...shown.map((i) => channelExtent(info.channels[i]).start));
}

/**
 * The ticks a view of `shown` channels spans: the recording's length with all of them, else as far
 * as the furthest of them ends, the samples an analog channel lost after its last included.
 */
export function shownExtent(info: RecordingInfo, shown: readonly number[]): number {
  if (new Set(shown).size === info.channels.length) return info.length;
  const end = Math.max(0, ...shown.map((i) => channelExtent(info.channels[i]).end));
  return end > 0 ? end : info.length;
}

/** The most channels whose names the facts give. */
const NAMED_MOST = 16;

/**
 * The summary's facts by part name: "524 ms", "2 channels: SWCLK, SWDIO", "4.7 KiB". A view of some
 * of the channels names those, out of the recording's, "2 of 3 channels: TCKC, TMSC", and gives the
 * length they span; the size is still the file's. A channel `named` names, by its recorded name,
 * goes under that name. More than `NAMED_MOST` are counted alone: a dump can have hundreds.
 */
export function summaryFacts(info: RecordingInfo, shown?: readonly number[], named?: ReadonlyMap<string, string>): [part: string, text: string][] {
  const all = info.channels.map((_, i) => i);
  const indices = shown && shown.length > 0 ? [...new Set(shown)] : all;
  const names = indices.map((i) => named?.get(info.channels[i].name) ?? info.channels[i].name);
  const n = info.channels.length;
  const count = indices.length === n ? trN(n, "{n} channel", "{n} channels", { n }) : trN(n, "{shown} of {n} channels", { shown: indices.length, n });
  const facts: [string, string][] = [
    ["fact-length", formatBrief(shownExtent(info, indices), info.timebase, readingStep(info))],
    ["fact-channels", names.length > NAMED_MOST ? count : `${count}: ${names.join(", ")}`],
  ];
  if (info.bytes !== undefined) facts.push(["fact-size", formatBytes(info.bytes)]);
  return facts;
}
