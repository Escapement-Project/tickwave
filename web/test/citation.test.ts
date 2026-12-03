// Which ids an element reads as a decoded item cited directly (ANNOTATIONS.md, "Decoded items"):
// three segments, the first a `[[decode]]` table's id, as a `ref`'s first names its analysis.

import { test } from "node:test";
import assert from "node:assert/strict";
import { citesItem, type Analysis } from "../src/annotations.ts";

const WIRE = [{ id: "wire", decoder: "swd", version: 1, label: null, inputs: {}, settings: {} }] satisfies Analysis[];

test("an id cites a decoded item where it has three segments, the first an analysis's id", () => {
  assert.equal(citesItem("wire/transfer/48015758", WIRE), true);
  assert.equal(citesItem("wire/request/-3.2", WIRE), true);
  // The decode, not this, says a malformed anchor names nothing.
  assert.equal(citesItem("wire/transfer/x", WIRE), true);
  assert.equal(citesItem("swd/transfer/48015758", WIRE), false);
  assert.equal(citesItem("wire/transfer", WIRE), false);
  assert.equal(citesItem("wire/transfer/1/2", WIRE), false);
  assert.equal(citesItem("late-read", WIRE), false);
  assert.equal(citesItem("wire/transfer/1", []), false);
});
