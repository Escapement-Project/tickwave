import assert from "node:assert/strict";
import { test } from "node:test";
import { handJson } from "../src/wasm/hand.ts";

test("a text over several lines reads the same from a file of either line end", () => {
  const file = '[[annotation]]\nid = "n"\ntext = """\none\ntwo"""\n';
  const read = (text: string) => JSON.parse(handJson(text, "the TOML file").json) as { annotation: { text: string }[] };
  assert.equal(read(file).annotation[0]!.text, "one\ntwo");
  assert.deepEqual(read(file.replaceAll("\n", "\r\n")), read(file));
});
