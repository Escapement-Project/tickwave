// The id a new note is offered: one that a page can cite.

import { test } from "node:test";
import assert from "node:assert/strict";
import { idFrom } from "../src/note-id.ts";

test("an id comes from the label, in lower case with dashes, and unlike the ids taken", () => {
  assert.equal(idFrom("The 12-cycle period before read data", new Set()), "the-12-cycle-period-before-read-data");
  assert.equal(idFrom("Café: ACK/NAK", new Set()), "cafe-ack-nak");
  assert.equal(idFrom("misread", new Set(["misread", "misread-2"])), "misread-3");
  assert.equal(idFrom("  ", new Set()), "annotation");
  assert.ok(idFrom("x".repeat(60), new Set()).length <= 40);
  assert.doesNotMatch(idFrom("a / b c", new Set()), /[\s/]/);
});
