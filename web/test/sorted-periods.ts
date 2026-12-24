// The period figures as `periodStats` worked them out before it took edges one at a time: every
// period kept and sorted, whatever their count. The tests hold the counter to it up to
// `DISTINCT_AT_MOST` distinct periods. A period runs from a rising edge to the next with no gap
// end between them; a gap end sets the level, and the period after it starts a run.

import type { GapEnd, PeriodStats } from "../src/readouts.ts";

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
