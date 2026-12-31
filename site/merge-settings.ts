// What a merge's Save takes from the Merging table and the view's shape: each recording's
// alignment and channels, and the channels' units, moves and kept spans as `tickwave merge` reads
// them; or why it can't be saved. The native viewer saves a merge by the same rule, both held to
// testdata/view/merge-settings.json.

import type { Ratio } from "../web/src/source.ts";
import { ALIKE } from "../web/src/two-clocks.ts";
import { tr } from "../web/src/tr.ts";
import { settingTime } from "./capture.ts";

/** A recording being merged. */
export interface MergingInput {
  /** As the page names it, unique among the recordings. */
  readonly name: string;
  /** Its own ticks a second. */
  readonly timebase: Ratio;
  /** The merged ticks one tick of its own spans: whole, or a fraction where the merged axis is
   * the fastest rate rather than a multiple of them all. */
  readonly q: Ratio;
  /** How far the view moves it, in merged ticks. */
  readonly align: number;
  /** How many times as long the view has its ticks, where its clock doesn't run as the others do. */
  readonly stretch?: Ratio;
}

/** A channel's row of the Merging table. */
export interface MergingRow {
  /** Its name in the merge, which keys its row. */
  readonly key: string;
  /** Its recording, by its place among them, and its name there. */
  readonly input: number;
  readonly own: string;
  /** Its unit in the merge where it is analog, empty where it states none; null where it is
   * digital. */
  readonly unit: string | null;
  /** Its source's ticks a second, and the merged ticks one of them spans; null where the merge
   * states no sources. */
  readonly source: { readonly timebase: Ratio; readonly step: Ratio } | null;
  /** The row's fields as typed: Take, Name and Unit. */
  readonly take: boolean;
  readonly name: string;
  readonly typedUnit: string;
  /** The view's move of it, and the span of it kept, in merged ticks. */
  readonly offset: number;
  readonly keep: { readonly from: number; readonly to: number } | null;
}

/** A merge's settings from its table. */
export interface MergeChoice {
  /** Each recording's, in the recordings' order: its move as a time and its stretch as a ratio, null
   * where it has none, and its channels taken, `[name in it, name in the merge]`, in the table's order. */
  readonly inputs: readonly { readonly align: string | null; readonly stretch: string | null; readonly channels: [string, string][] }[];
  /** `[name, unit]`: an analog channel's unit, where the typed one differs from its own. */
  readonly units: [string, string][];
  /** `[name, time]`: a channel's move, in its source's own ticks, the nearest one. */
  readonly offsets: [string, string][];
  /** `[name, from, to]`: the span of a channel kept, in its recording's own ticks, the nearest. */
  readonly keeps: [string, string, string][];
}

/** The settings `rows`, in the table's order, give a merge of `inputs` at `timebase`, merged ticks
 * a second; or what is wrong with them. */
export function mergeSettings(inputs: readonly MergingInput[], timebase: Ratio, rows: readonly MergingRow[]): MergeChoice | string {
  const channels: [string, string][][] = inputs.map(() => []);
  const names: string[] = [];
  const units: [string, string][] = [];
  const offsets: [string, string][] = [];
  const keeps: [string, string, string][] = [];
  for (const r of rows) {
    if (!r.take) continue;
    const to = r.name.trim();
    if (!to) return tr("Give {name} a name.", { name: r.key });
    channels[r.input].push([r.own, to]);
    names.push(to);
    const u = r.typedUnit.trim();
    if (r.unit !== null && u && u !== r.unit) units.push([to, u]);
    if (r.offset !== 0 && r.source) {
      const { timebase: own, step } = r.source;
      const { num, den } = inputs[r.input].stretch ?? ALIKE;
      offsets.push([to, settingTime(Math.round(((r.offset * step.den) / step.num) * (den / num)), own)]);
    } else if (r.offset !== 0) offsets.push([to, settingTime(r.offset, timebase)]);
    if (r.keep) {
      const { timebase: own, q } = inputs[r.input];
      const back = (t: number) => Math.round((t * q.den) / q.num);
      keeps.push([to, settingTime(back(r.keep.from), own), settingTime(back(r.keep.to), own)]);
    }
  }
  const empty = channels.findIndex((c) => c.length === 0);
  if (empty >= 0) return tr("Take at least one channel of {name}, or remove it.", { name: inputs[empty].name });
  const twice = names.find((n, i) => names.indexOf(n) !== i);
  if (twice) return tr("Two channels are named {name}: each needs its own name.", { name: twice });
  return {
    inputs: inputs.map(({ align, stretch = ALIKE }, k) => ({
      align: align !== 0 ? settingTime(align, timebase) : null,
      stretch: stretch.num !== stretch.den ? `${stretch.num}/${stretch.den}` : null,
      channels: channels[k],
    })),
    units,
    offsets,
    keeps,
  };
}
