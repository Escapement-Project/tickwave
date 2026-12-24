// What `tickwave chart` writes is what the chart reads: the charts testdata/charts/clock.chart.toml
// writes, which the CLI's tests hold its output to, parsed by the chart's own parser; and the series
// keys the parser reads, which testdata/charts/keys.json holds to the CLI's list.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { parseChart, SERIES_KEYS, type SeriesKey } from "../src/chart/data.ts";

const testdata = (name: string) => JSON.parse(readFileSync(new URL(`../../testdata/charts/${name}`, import.meta.url), "utf8"));

test("the charts the fixture's recipe writes parse, with their figures, judgements and evidence", () => {
  const rate = parseChart(testdata("clock-rate.chart.json"));
  const period = parseChart(testdata("clock-period.chart.json"));
  for (const chart of [rate, period]) {
    assert.deepEqual(chart.x.values, ["10", "20", "25", "50"]);
    assert.deepEqual(
      chart.series.map((s) => [s.id, s.markFailures, s.capture]),
      [
        ["first", false, false],
        ["second", true, true],
      ],
    );
    assert.deepEqual(chart.limits, [{ x: "20", series: "first", label: "The first sidecar asks up to 20 MHz" }]);
  }
  const values = (s: number, chart = rate) => chart.series[s].points.map((p) => p && (p.failed ? "failed" : p.value));
  assert.deepEqual(values(0), ["10.000", "20.000", null, "50.00"]);
  assert.deepEqual(values(1), ["10.000", null, "failed", null]);
  assert.deepEqual(values(0, period), ["0.100", "0.050", null, "0.020"]);
  const first = rate.series[0].points;
  assert.equal(first[1]!.note, "a note from the recipe");
  assert.equal(first[3]!.ring, true);
  assert.deepEqual(rate.series[1].points[2]!.evidence, { recording: "clock.tickwave", annotations: "clock-b.annotations.toml", annotation: "fast" });
});

/** Sets what the JSON pointer `at` names in `chart`, or takes it out where `value` is null. */
function set(chart: unknown, at: string, value: unknown): void {
  const keys = at.split("/").slice(1);
  const last = keys.pop()!;
  const parent = keys.reduce((o, k) => (o as Record<string, unknown>)[k], chart) as Record<string, unknown>;
  if (value === null) delete parent[last];
  else parent[last] = value;
}

test("what the parser refuses, refused.json holds the CLI to before it writes a chart", () => {
  const { chart, cases } = testdata("refused.json") as { chart: unknown; cases: { set: Record<string, unknown>; problems: string[] }[] };
  const refused = (c: unknown) => {
    try {
      parseChart(c);
      return [];
    } catch (e) {
      return (e as Error).message.split("\n");
    }
  };
  assert.deepEqual(refused(chart), []);
  assert.ok(cases.length > 0);
  for (const c of cases) {
    const it = structuredClone(chart);
    for (const [at, value] of Object.entries(c.set)) set(it, at, value);
    assert.deepEqual(refused(it), c.problems, JSON.stringify(c.set));
  }
});

test("the parser's series keys are the list keys.json holds the CLI's to", () => {
  assert.deepEqual([...SERIES_KEYS], testdata("keys.json").series);
});

test("the parser reads every series key it lists", () => {
  const chart = (series: Record<string, unknown>) => ({ format: "tickwave-chart/1", x: { values: ["1"] }, y: {}, series: [series] });
  const base = { id: "a", name: "A", colour: "verge", points: [{ value: "1" }] };
  // Another value of each key, which a parser that reads the key parses differently.
  const other: Record<SeriesKey, unknown> = {
    id: "b",
    name: "B",
    short: "S",
    colour: "nxp",
    pattern: "reference",
    marker: "square",
    capture: true,
    hidden: true,
    fails: "mark",
    points: [{ value: "2" }],
  };
  const read = parseChart(chart(base)).series[0];
  for (const key of SERIES_KEYS) {
    assert.notDeepEqual(parseChart(chart({ ...base, [key]: other[key] })).series[0], read, key);
  }
});
