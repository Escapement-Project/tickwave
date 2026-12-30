// A view's rows, as testdata/view/rows.json gives them for the native viewer too.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { opensFirst, rowsOf, topsOf, without, type RowAnalysis, type ViewRow } from "../src/rows.ts";

interface Shown {
  readonly name: string;
  readonly view: string;
  readonly open?: number[];
  readonly hidden?: number[];
  readonly hidden_decoders?: number[];
  readonly wires?: boolean;
  readonly cited?: [number, number];
}
type Given = Omit<RowAnalysis, "lead" | "wires"> & { readonly lead?: number; readonly wires: number[] };

const table = JSON.parse(readFileSync(new URL("../../testdata/view/rows.json", import.meta.url), "utf8")) as {
  views: Record<string, { channels: number; analyses: Given[] }>;
  cases: (Shown & { readonly rows: unknown[] })[];
  first: (Shown & { readonly opens: number | null })[];
};

const said = (row: ViewRow): unknown[] => {
  if (row.kind === "decoder") return [row.kind, row.analysis, row.row, row.depth];
  if (row.kind === "track") return [row.kind, row.analysis, row.row];
  if (row.kind === "bits") return [row.kind, row.analysis, row.bits];
  if (row.kind === "more") return [row.kind, row.analyses, row.wires];
  return [row.kind, row.channel];
};

function rowsIn(c: Shown): ViewRow[] {
  const view = table.views[c.view];
  const analyses = without(view.analyses.map((a) => ({ ...a, lead: a.lead ?? 0 })), new Set(c.hidden_decoders));
  const open = {
    analyses: new Set(c.open),
    hidden: new Set(c.hidden),
    wires: c.wires ?? false,
    cited: c.cited ? { analysis: c.cited[0], row: c.cited[1] } : null,
  };
  return topsOf(view.channels, analyses).flatMap((top) => rowsOf(top, analyses, open));
}

for (const c of table.cases) test(c.name, () => assert.deepEqual(rowsIn(c).map(said), c.rows));
for (const c of table.first) test(c.name, () => assert.equal(opensFirst(rowsIn(c)), c.opens));
