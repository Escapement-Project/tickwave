// A provisional window's look, as testdata/present/provisional.json gives it for both views: egui's
// tests read the same file.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DASH, PALE } from "../src/render/decoded.ts";

const shared = JSON.parse(readFileSync(new URL("../../testdata/present/provisional.json", import.meta.url), "utf8")) as { pale: number; dash: number[] };

test("a provisional window draws as the shared file says", () => {
  assert.equal(PALE, shared.pale);
  assert.deepEqual([...DASH], shared.dash);
});
