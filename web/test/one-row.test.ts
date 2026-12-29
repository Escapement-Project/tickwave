// Rows joined into one and taken apart, held to the table that crates/present/src/one_row.rs reads too.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import type { DeclaredOverlay } from "../src/annotations.ts";
import { join, split, type OneRow, type OverlayEdit } from "../src/one-row.ts";

interface Case {
  readonly name: string;
  readonly units: Readonly<Record<string, string | null>>;
  readonly overlays: readonly { readonly scale: "shared" | "own"; readonly traces: readonly (string | Partial<DeclaredOverlay["traces"][number]>)[] }[];
  readonly join?: readonly [string, string];
  readonly split?: string;
  readonly expect: readonly OverlayEdit[];
}
const { cases } = JSON.parse(readFileSync(new URL("../../testdata/view/one-row.json", import.meta.url), "utf8")) as { cases: Case[] };

for (const c of cases) {
  test(c.name, () => {
    const whole = (t: Case["overlays"][number]["traces"][number]) => ({ channel: "", series: null, colour: null, dash: null, ...(typeof t === "string" ? { channel: t } : t) });
    const rows: OneRow = { overlays: c.overlays.map((o) => ({ label: null, scale: o.scale, traces: o.traces.map(whole) })), unit: (channel) => c.units[channel] };
    const out = c.split === undefined ? null : split(rows, c.split);
    assert.deepEqual(c.join ? join(rows, ...c.join) : out ? [out] : [], c.expect);
  });
}
