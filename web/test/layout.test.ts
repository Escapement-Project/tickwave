// The annotation lane and the time axis, with text measured at 6 px a character.

import { test } from "node:test";
import assert from "node:assert/strict";
import { figuresFirst, layoutNotes } from "../src/render/notes.ts";
import { elide, fitName } from "../src/render/fit.ts";
import { timeAxis } from "../src/render/axis.ts";
import { ratio, runTable } from "./tables.ts";

const measure = (s: string) => s.length * 6;

test("notes: touching brackets share a lane; labels fit the room between them", () => {
  // The DPIDR read's request [0, 80), ack [90, 120), data [120, 450) at 1 px a tick.
  const out = layoutNotes(
    [
      { id: "request", start: 0, end: 80, label: "request" },
      { id: "ack", start: 90, end: 120, label: "ack OK" },
      { id: "data", start: 120, end: 450, label: "data" },
    ],
    (t) => t,
    0,
    500,
    1,
    measure,
  );
  assert.deepEqual(out.map((n) => [n.id, n.lane, n.label]), [
    ["request", 0, "request"],
    // "ack OK" is 36 px; the room between request's label and data's bracket is 120 - 8 - 90 = 22.
    ["ack", 0, null],
    ["data", 0, "data"],
  ]);
});

test("notes: a long label is cut, not allowed to push a bracket out", () => {
  const out = layoutNotes(
    [
      { id: "a", start: 0, end: 60, label: "a long label for a short span" },
      { id: "b", start: 100, end: 200, label: "b" },
    ],
    (t) => t,
    0,
    500,
    1,
    measure,
  );
  assert.equal(out.length, 2);
  // Room for a: 0 to 100 - 8 = 92 px, 15 characters; 14 and an ellipsis fit.
  assert.equal(out[0].label, "a long label f…");
  assert.equal(out[1].label, "b");
});

test("notes: a free lane with the most room is taken", () => {
  const out = layoutNotes(
    [
      { id: "p0", start: 0, end: null, label: "debug step,0" },
      { id: "p1", start: 40, end: null, label: "debug step,1" },
      { id: "p2", start: 80, end: null, label: "debug step,2" },
    ],
    (t) => t,
    0,
    500,
    2,
    measure,
  );
  assert.deepEqual(out.map((n) => [n.id, n.lane]).sort(), [["p0", 0], ["p1", 1], ["p2", 0]]);
});

test("notes: an alias takes its lane and its label at its anchor, its bracket over its item's span", () => {
  // x's bracket ends at 100; the alias's item spans [50, 300), its anchor at 120.
  const x = { id: "x", start: 0, end: 100, label: "x" };
  const alias = { id: "alias", start: 50, end: 300, label: "the alias" };
  const out = layoutNotes([x, { ...alias, at: 120 }], (t) => t, 0, 500, 1, measure);
  assert.deepEqual(
    out.map((n) => [n.id, n.lane, n.x0, n.x1, n.labelX]),
    [
      ["x", 0, 0, 100, 47],
      ["alias", 0, 50, 300, 124],
    ],
  );
  // Without its anchor it starts inside x's bracket, and the one lane has no room for it.
  const plain = layoutNotes([x, alias], (t) => t, 0, 500, 1, measure);
  assert.deepEqual(plain.map((n) => n.id), ["x"]);
});

test("notes: a label that doesn't fit is cut from its cut form, an alias's item's figures first; one that fits is whole", () => {
  const label = "30 MHz asked: 17,201 transfers, 84 WAIT";
  const cut = "17,201 transfers, 84 WAIT (30 MHz asked)";
  const note = (end: number) => ({ id: "s", start: 0, end, label, cut });
  // 228 px of room: 38 characters, one short of the whole label's 39; 37 of the cut form and an
  // ellipsis.
  assert.equal(layoutNotes([note(228)], (t) => t, 0, 228, 1, measure)[0].label, "17,201 transfers, 84 WAIT (30 MHz ask…");
  // 240 px holds the whole.
  assert.equal(layoutNotes([note(240)], (t) => t, 0, 240, 1, measure)[0].label, label);
  // At an anchor, as an alias takes its label: 116 px right of it, cut from the same form.
  assert.equal(layoutNotes([{ ...note(300), at: 100 }], (t) => t, 0, 220, 1, measure)[0].label, "17,201 transfers,…");
});

test("figuresFirst: an alias's own words after its item's figures; a label that joins none has no such form", () => {
  assert.equal(figuresFirst("30 MHz asked: 17,201 transfers, 84 WAIT", "30 MHz asked"), "17,201 transfers, 84 WAIT (30 MHz asked)");
  assert.equal(figuresFirst("17,201 transfers, 84 WAIT", null), null);
  assert.equal(figuresFirst("30 MHz asked", "30 MHz asked"), null);
  assert.equal(figuresFirst(null, "30 MHz asked"), null);
});

test("elide: at least six characters, or nothing", () => {
  // 60 px holds ten characters: nine and the ellipsis.
  assert.equal(elide("line reset, 51 clocks", 60, measure), "line rese…");
  // 40 px holds five and the ellipsis, one short of six.
  assert.equal(elide("line reset, 51 clocks", 40, measure), null);
  assert.equal(elide("ack", 18, measure), "ack");
});

test("fitName: whole down to its share of its width, then cut, and nothing below six characters", () => {
  // "SWD sessions" is 72 px at 6 a character. 48 px squeezes it to 2/3: whole.
  assert.equal(fitName("SWD sessions", 48, measure), "SWD sessions");
  // 36 px would squeeze it to half: cut to what fits 65 px whole, nine and the ellipsis.
  assert.equal(fitName("SWD sessions", 36, measure), "SWD sessi…");
  // 18 px holds four and the ellipsis at that squeeze (32 px whole), short of six; no room holds none.
  assert.equal(fitName("SWD sessions", 18, measure), null);
  assert.equal(fitName("SWD", 0, measure), null);
  // A name of six characters or fewer, which no cut can shorten, squeezes to SQUEEZE_SHORT and is
  // left off past it: "SWD" is 18 px, "abcdef" 36.
  assert.equal(fitName("SWD", 9, measure), "SWD");
  assert.equal(fitName("SWD", 8, measure), null);
  assert.equal(fitName("abcdef", 17, measure), "abcdef");
  // Seven characters can be cut, so SQUEEZE holds: "abcdefg" is 42 px, whole in 24, and in 23 it
  // would need a cut shorter than six.
  assert.equal(fitName("abcdefg", 24, measure), "abcdefg");
  assert.equal(fitName("abcdefg", 23, measure), null);
});

// The time axis, from testdata/view/axis.json, which the Rust view core's tests read too.
runTable("axis", {
  time_axis: (a) => timeAxis(a.start, a.end, a.width, ratio(a.timebase), (s) => s.length * a.measure_per_char, a.gap),
});
