// The Open page's steps, as its Undo goes back by them (site/steps.ts): what each changes of the
// sidecar's text and of the page's other parts, and nothing that came after it.

import { test } from "node:test";
import assert from "node:assert/strict";
import { cut, Steps, without, withIt, type Said } from "../../site/steps.ts";

const said = (says: string): Said => ({ says, away: null, back: null, forth: null });

test("a cut takes a text back and makes it again, wherever they differ, and refuses a text that is neither", () => {
  for (const [was, is] of [["", "ab"], ["ab", ""], ["aab", "ab"], ["one\ntwo\n", "one\nand\ntwo\n"], ["same", "same"], ["\u{1f600}x", "\u{1f601}x"]]) {
    const c = cut(was, is);
    assert.equal(without(c, is), was);
    assert.equal(withIt(c, was), is);
  }
  const c = cut("a = 1\n", "a = 2\n");
  assert.deepEqual(c, { at: 4, was: "1", is: "2" });
  assert.throws(() => without(c, "a = 3\n"), /the sidecar has changed since/);
});

test("steps go back and forth in turn, and a new one leaves nothing to make again", () => {
  const s = new Steps();
  s.note(1, said("one"), { file: ["", "1"] });
  s.note(2, said("two"), { file: ["1", "12"] });
  assert.deepEqual([s.back!.said.says, s.forth], ["two", null]);
  s.turn();
  s.turn();
  assert.deepEqual([s.back, s.forth!.said.says], [null, "one"]);
  s.turn(true);
  assert.deepEqual([s.back!.said.says, s.forth!.said.says], ["one", "two"]);
  s.note(3, said("three"), { file: ["1", "13"] });
  assert.deepEqual([s.back!.said.says, s.forth], ["three", null]);
});

test("what one press changes is one step, by its first words, and none where it comes to nothing", () => {
  const s = new Steps();
  s.note(1, said("first"), { file: ["ab", "aXb"] });
  s.note(1, said("then"), { file: ["aXb", "aXYb"], parts: { rows: ["1", "2"] } });
  s.note(1, said("then"), { parts: { rows: ["2", "3"] } });
  assert.deepEqual(s.back, { press: 1, said: said("first"), file: { at: 1, was: "", is: "XY" }, parts: { rows: ["1", "3"] } });
  s.note(1, said("then"), { file: ["aXYb", "ab"], parts: { rows: ["3", "1"] } });
  assert.equal(s.back, null);
});

test("a step holds only the parts it changed, so what it's taken back over stays", () => {
  const s = new Steps();
  s.note(1, said("rows"), { parts: { rows: ["1", "2"] } });
  s.note(2, said("note"), { file: ["", "note"] });
  assert.deepEqual([s.back!.parts, s.back!.file], [{}, { at: 0, was: "", is: "note" }]);
});

test("a Save that writes more into the file leaves the steps on both sides of it", () => {
  const s = new Steps();
  s.note(1, said("one"), { file: ["", "1"] });
  s.note(2, said("two"), { file: ["1", "12"] });
  s.note(3, said("rows"), { parts: { rows: ["1", "2"] } });
  s.note(4, said("three"), { file: ["12", "123"] });
  s.turn();
  s.rewritten("12", "[view]12");
  s.turn();
  // Redo leads from the text as Save left it, and undo to the one before the change.
  assert.equal(without(s.back!.file!, "[view]12"), "1");
  s.turn();
  assert.equal(withIt(s.forth!.file!, "1"), "[view]12");
  s.turn(true);
  s.turn(true);
  assert.equal(withIt(s.forth!.file!, "[view]12"), "123");
});
