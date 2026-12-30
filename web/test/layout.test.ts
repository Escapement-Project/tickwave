// Names fitted to their room and the time axis, with text measured at 6 px a character. The
// annotation lane's cases, and eliding, are in notes.test.ts.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { elideName, fitName, isPath, leastRoom, unscoped } from "../src/render/fit.ts";
import { timeAxis } from "../src/render/axis.ts";
import { ratio, runTable } from "./tables.ts";

const measure = (s: string) => s.length * 6;

test("a path through a simulator's scopes keeps its end, and is known by its letters", () => {
  const { paths, names, lists } = JSON.parse(readFileSync(new URL("../../testdata/view/names.json", import.meta.url), "utf8")) as { paths: string[]; names: string[]; lists: [string[], string[]][] };
  for (const [all, listed] of lists) assert.deepEqual(unscoped(all), listed);
  assert.deepEqual([...paths, ...names].filter(isPath), paths);
  // Ten characters: nine and the ellipsis.
  assert.equal(elideName("top.board.i2c.scl", 60, measure), "…d.i2c.scl");
  assert.equal(elideName("SWD sessions", 60, measure), "SWD sessi…");
  assert.equal(elideName("top.board.i2c.scl", 102, measure), "top.board.i2c.scl");
  assert.equal(elideName("top.board.i2c.scl", 36, measure), null);
  assert.equal(leastRoom("top.board.i2c.scl", measure), 7 * 6 * 0.55);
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

test("leastRoom: the least room in which fitName shows a name", () => {
  // Six characters and the ellipsis, "SWD se…", 42 px at SQUEEZE; a name of six or fewer whole at
  // SQUEEZE_SHORT, "SWD" 18 px.
  for (const [name, least] of [["SWD sessions", 42 * 0.55], ["SWD", 18 * 0.45], ["abcdef", 36 * 0.45]] as const) {
    assert.equal(leastRoom(name, measure), least);
    assert.notEqual(fitName(name, least, measure), null, `${name} in ${least}`);
    assert.equal(fitName(name, least - 0.01, measure), null, `${name} in less than ${least}`);
  }
});

// The time axis, from testdata/view/axis.json, which the Rust view core's tests read too.
runTable("axis", {
  time_axis: (a) => timeAxis(a.start, a.end, a.width, ratio(a.timebase), (s) => s.length * a.measure_per_char, a.gap),
});
