// The period figures as `periodStats` worked them out before it took edges one at a time: every
// period kept and sorted, whatever their count. The tests hold the counter to it up to
// `DISTINCT_AT_MOST` distinct periods. A period runs from a rising edge to the next with no gap
// end between them; a gap end sets the level, and the period after it starts a run.

import type { Cycles, CyclesAsk, GapEnd, PeriodStats } from "../src/readouts.ts";

/** The periods from rise to rise that `source` works out over [start, end). */
export async function periodsOf<Limits>(
  source: { cycles?(channel: number, ask: CyclesAsk, signal?: AbortSignal, limits?: Limits): Promise<Cycles> },
  channel: number,
  start: number,
  end: number,
  limits?: Limits,
): Promise<PeriodStats | null> {
  return (await source.cycles!(channel, { from: "rise", start, end, closing: end }, undefined, limits)).periods;
}

/** The cycles of a channel's edges, told by looking at each edge's place among the others: the
 * edges they start at in [start, end), and the periods that close before `closing`, no gap's end in
 * them. The edges are at `ticks`, in order, and the gaps' ends at `gapEnds`. */
export function countedCycles(level: 0 | 1, ticks: readonly number[], gapEnds: readonly GapEnd[], { from, end }: CyclesAsk): Pick<Cycles, "starts" | "shortestAt" | "longestAt"> {
  const levelBefore = (t: number) => {
    const gap = gapEnds.findLast(([g]) => g <= t);
    const since = ticks.filter((u) => u < t && (!gap || u >= gap[0])).length;
    return ((gap ? gap[1] : level) + since) % 2;
  };
  const at = ticks.filter((t) => levelBefore(t) === (from === "rise" ? 0 : 1));
  const periods = at.slice(1).flatMap((t, i) => (gapEnds.some(([g]) => g > at[i] && g <= t) ? [] : [{ at: at[i], lasts: t - at[i] }]));
  const first = (lasts: number) => periods.find((p) => p.lasts === lasts)?.at ?? null;
  const all = periods.map((p) => p.lasts);
  return { starts: at.filter((t) => t < end).length, shortestAt: first(Math.min(...all)), longestAt: first(Math.max(...all)) };
}

export function sortedStats(level: 0 | 1, ticks: ArrayLike<number>, gapEnds: readonly GapEnd[]): PeriodStats | null {
  // Each period, and whether a gap came since the period before.
  const periods: [number, boolean][] = [];
  let [high, rose, gapped, at] = [level === 1, NaN, false, 0];
  for (let i = 0; i < ticks.length; i++) {
    const t = ticks[i];
    for (; at < gapEnds.length && gapEnds[at][0] <= t; at++) [high, rose, gapped] = [gapEnds[at][1] === 1, NaN, true];
    if (!high) {
      if (!Number.isNaN(rose)) {
        periods.push([t - rose, gapped]);
        gapped = false;
      }
      rose = t;
    }
    high = !high;
  }
  const count = periods.length;
  if (count === 0) return null;
  const sorted = Float64Array.from(periods, ([p]) => p).sort();
  const sourceMedian = sorted[(count - 1) >> 1];
  const q1 = sorted[Math.floor((count - 1) / 4)];
  const q3 = sorted[Math.ceil((3 * (count - 1)) / 4)];
  const iqr = Math.max(q3 - q1, 1);
  const [lo, hi] = [q1 - 1.5 * iqr, q3 + 1.5 * iqr];
  let used = 0;
  let runs = 0;
  let sourceSpan = 0;
  let inRun = false;
  for (const [p, afterGap] of periods) {
    if (afterGap) inRun = false;
    if (p >= lo && p <= hi) {
      used++;
      sourceSpan += p;
      if (!inRun) runs++;
      inRun = true;
    } else inRun = false;
  }
  return { count, sourceMedian, sourceMin: sorted[0], sourceMax: sorted[count - 1], used, runs, sourceSpan };
}
