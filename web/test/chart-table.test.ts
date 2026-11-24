// What a chart's table element names in `data-ref`, and the marks the chart gives it; and the point
// tokens `highlight` and a reference's `points` take.

import { test } from "node:test";
import assert from "node:assert/strict";
import { pointTokens } from "../src/chart/cite.ts";
import { marks, parseKey } from "../src/chart/table.ts";

test("a data-ref names a figure, a series' header or a setting's cell, and nothing else", () => {
  assert.deepEqual(parseKey("clang@50"), { series: "clang", x: "50" });
  assert.deepEqual(parseKey("clang"), { series: "clang", x: null });
  assert.deepEqual(parseKey("@37.5"), { series: null, x: "37.5" });
  assert.deepEqual(parseKey("  stock@20 "), { series: "stock", x: "20" });
  for (const bad of [undefined, "", "@", "clang@", "a b", "clang@1@2", "clang@5 0", "a b@5"]) assert.equal(parseKey(bad), null, String(bad));
});

test("the picked setting marks its cells, a picked series dims the others', and a ringed point marks its figure", () => {
  const state = { x: "20", series: "stock", rings: new Set(["clang@50", "stock@20"]) };
  const m = (ref: string) => marks(parseKey(ref)!, state);
  assert.deepEqual(m("@20"), { picked: true, dimmed: false, ringed: false });
  assert.deepEqual(m("stock@20"), { picked: true, dimmed: false, ringed: true });
  assert.deepEqual(m("clang@20"), { picked: true, dimmed: true, ringed: false });
  assert.deepEqual(m("clang@50"), { picked: false, dimmed: true, ringed: true });
  assert.deepEqual(m("@50"), { picked: false, dimmed: false, ringed: false });
  // A header names a series and no setting: never picked by a setting, never ringed.
  assert.deepEqual(m("stock"), { picked: false, dimmed: false, ringed: false });
  assert.deepEqual(m("gcc"), { picked: false, dimmed: true, ringed: false });
  // Settings compare as the data writes them: "20.0" is another setting.
  assert.deepEqual(m("stock@20.0"), { picked: false, dimmed: false, ringed: false });
  // With nothing picked or ringed, nothing is marked.
  const none = { x: null, series: null, rings: new Set<string>() };
  for (const ref of ["@20", "clang@20", "clang"]) assert.deepEqual(marks(parseKey(ref)!, none), { picked: false, dimmed: false, ringed: false });
});

test("highlight and points take their series@x tokens, and leave the rest", () => {
  assert.deepEqual(pointTokens("clang@50  stock@20 limits"), ["clang@50", "stock@20"]);
  assert.deepEqual(pointTokens(" @50 clang@ clang "), []);
  assert.deepEqual(pointTokens(null), []);
});
