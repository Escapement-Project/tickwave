// Analog channels in one row (ANNOTATIONS.md, "Overlays") as a reader joins them and takes them apart: what
// that makes of the sidecar's `[[overlay]]` tables. The native viewer's (crates/present/src/one_row.rs) is
// held to the same table, testdata/view/one-row.json.

import type { DeclaredOverlay } from "./annotations.ts";
import { NEUTRAL } from "./render/overlay.ts";

/** The dashes of a fifth trace and those after it, in line widths: each unlike the others, and unlike
 * those that a view gives the second to the fourth. */
export const FURTHER: readonly (readonly number[])[] = [[1, 3], [6, 3], [8, 2, 1, 2], [2, 2], [5, 1, 1, 1], [10, 5]];

/** A trace as its table writes it. */
interface Trace {
  readonly channel: string;
  readonly series?: string;
  readonly colour?: string | readonly [day: string, night: string];
  readonly dash?: readonly number[];
}

/** A change to an `[[overlay]]` table, as the sidecar's editor takes it. */
export interface OverlayEdit {
  /** The channels of the table's traces, in order; null for a new table. */
  readonly of: readonly string[] | null;
  readonly fields: { readonly label?: string; readonly scale?: "shared" | "own"; readonly traces: readonly Trace[] };
}

/** The tables as they are, and each channel's unit, null where it isn't known. */
export interface OneRow {
  readonly overlays: readonly DeclaredOverlay[];
  unit(channel: string): string | null;
}

/** A trace of a table as the sidecar's editor takes it. */
export const traceOf = ({ channel, series, colour, dash }: DeclaredOverlay["traces"][number]): Trace => ({
  channel,
  ...(series !== null && { series }),
  ...(colour && { colour: colour.day === colour.night ? colour.day : ([colour.day, colour.night] as const) }),
  ...(dash && { dash }),
});
const holding = (rows: OneRow, channel: string) => rows.overlays.find((o) => o.traces.some((t) => t.channel === channel));
const channels = (o: DeclaredOverlay) => o.traces.map((t) => t.channel);
const same = (a: readonly number[] | undefined, b: readonly number[] | undefined) => a !== undefined && a.join() === b?.join();

/** The row of channel `from` let go on that of channel `onto`: its traces go after those there. */
export function join(rows: OneRow, from: string, onto: string): OverlayEdit[] {
  const [there, moved] = [holding(rows, onto), holding(rows, from)];
  if (from === onto || (there && there === moved)) return [];
  const all: Trace[] = there?.traces.map(traceOf) ?? [{ channel: onto }];
  for (const { dash, ...trace } of moved?.traces.map(traceOf) ?? [{ channel: from } as Trace]) {
    const taken = (d: readonly number[] | undefined) => all.some((t) => same(t.dash, d));
    // Two of one dash would look alike.
    const own = taken(dash) ? undefined : dash;
    const given = own ?? (all.length > NEUTRAL.length ? (FURTHER.find((d) => !taken(d)) ?? FURTHER[all.length % FURTHER.length]) : undefined);
    all.push({ ...trace, ...(given && { dash: given }) });
  }
  return [...(moved ? [{ of: channels(moved), fields: { traces: [] } }] : []), changed(rows, there, all)];
}

/** `channel` taken out of the row it shares; null where it shares none. */
export function split(rows: OneRow, channel: string): OverlayEdit | null {
  const there = holding(rows, channel);
  if (!there) return null;
  const others = there.traces.filter((t) => t.channel !== channel).map(traceOf);
  return others.length < 2 ? { of: channels(there), fields: { traces: [] } } : changed(rows, there, others);
}

/** The table `was`, or a new one, with `traces`. One unit is on one scale, and several have one each, but a
 * row that had a scale for each trace of one unit keeps that. */
function changed(rows: OneRow, was: DeclaredOverlay | undefined, traces: readonly Trace[]): OverlayEdit {
  const oneUnit = (of: readonly string[]) => {
    const units = of.map((c) => rows.unit(c));
    return units.every((u) => u !== null && u === units[0]);
  };
  const kept = was?.scale === "own" && oneUnit(channels(was));
  const scale = oneUnit(traces.map((t) => t.channel)) && !kept ? "shared" : "own";
  return { of: was ? channels(was) : null, fields: { scale, traces } };
}
