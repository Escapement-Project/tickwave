import { test } from "node:test";
import assert from "node:assert/strict";
import { grown } from "../src/render/heights.ts";

test("spare height goes to each row alike, and what a full one can't take to the others", () => {
  assert.deepEqual(grown([28, 28], [56, 56], 20), [38, 38]);
  // The digital row is full at 56, so the analog one has the other 172.
  assert.deepEqual(grown([28, 72], [56, 320], 200), [56, 244]);
  // More than all of them take is left over.
  assert.deepEqual(grown([28, 72], [56, 320], 2000), [56, 320]);
  // A row at its most, as one the reader has set is, stays.
  assert.deepEqual(grown([100, 28], [100, 56], 10), [100, 38]);
  assert.deepEqual(grown([28, 72], [0, 0], 500), [28, 72]);
  assert.deepEqual(grown([], [], 500), []);
});
