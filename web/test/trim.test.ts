import { test } from "node:test";
import assert from "node:assert/strict";
import { cameAlong } from "../src/elements/trim.ts";

test("what came along with a stretch is counted in words, one as one", () => {
  const said = (kept: number, outside: number) => cameAlong({ kept, outside, notes: [] });
  assert.equal(said(1, 1), "1 note came along, 1 lies outside");
  assert.equal(said(3, 12), "3 notes came along, 12 lie outside");
  assert.equal(said(1204, 0), "1,204 notes came along");
  assert.equal(said(0, 5), "No note came along, 5 lie outside");
  assert.equal(said(0, 0), null);
});
