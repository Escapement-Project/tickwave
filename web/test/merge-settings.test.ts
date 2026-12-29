// What a merge's Save takes from its table, from testdata/view/merge-settings.json. A ratio is
// `[num, den]` there and a kept span `[from, to]`.

import { mergeSettings, type MergingInput, type MergingRow } from "../../site/merge-settings.ts";
import { ratio, runTable } from "./tables.ts";

runTable("merge-settings", {
  merge_settings: (a) => {
    const inputs: MergingInput[] = a.inputs.map((i: any) => ({ name: i.name, timebase: ratio(i.timebase), q: ratio(i.q), align: i.align, ...(i.stretch && { stretch: ratio(i.stretch) }) }));
    const rows: MergingRow[] = a.rows.map((r: any) => ({
      key: r.key,
      input: r.input,
      own: r.own,
      unit: r.unit,
      source: r.source && { timebase: ratio(r.source.timebase), step: ratio(r.source.step) },
      take: r.take,
      name: r.name,
      typedUnit: r.typed_unit,
      offset: r.offset,
      keep: r.keep && { from: r.keep[0], to: r.keep[1] },
    }));
    return mergeSettings(inputs, ratio(a.timebase), rows);
  },
});
