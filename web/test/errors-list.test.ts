// The chips of the errors' list as a reader says what to expect: the search then starts over, and
// its first answers have found nothing yet.

import { test } from "node:test";
import assert from "node:assert/strict";
import type { FoundPage, GroupKey } from "../src/decode/protocol.ts";
import type { ListsHost } from "../src/elements/lists.ts";

// The lists' module defines the shelf's elements, which node has no class for.
Object.assign(globalThis, { HTMLElement: class {} });
const { ErrorsList } = await import("../src/elements/lists.ts");

type Errors = { n: number; found: number; expected: number; full: boolean; at: number; over: boolean };
type Group = readonly [words: string, count: number, expected?: boolean];

/** An errors' list, and what the decode says from here on: where the search is, and its groups. */
function errors() {
  let at: Errors | null = null;
  let groups: FoundPage["groups"] = [];
  const asked: (GroupKey | null)[] = [];
  const found = async (_: boolean, { group }: { group: GroupKey | null }) => (asked.push(group), { groups, over: at!.over, says: "", rows: [], row: null });
  const decode = { get errors() { return at; }, spans: async () => new Float64Array(0), found };
  const list = new ErrorsList({ decode: () => decode } as unknown as ListsHost);
  return {
    list,
    async says(n: number, to: number, over: boolean, found: readonly Group[]) {
      at = { n, found: 0, expected: 0, full: false, at: to, over };
      groups = found.map(([words, count, expected = false]) => ({ of: { words }, count, expected }));
      await list.read();
    },
    chips: () => list.chips.map((c) => `${c.says} ${c.count}${c.expects?.on ? " expected" : ""}${c.on ? " chosen" : ""}`),
    /** The group whose rows it last asked for. */
    asked: () => asked.at(-1),
  };
}

test("errors expected no more keep every chip, in the place it comes to, until the search is over", async () => {
  const { list, says, chips } = errors();
  await says(1, 900, true, [["framing", 17], ["parity", 3], ["noise", 40, true]]);
  list.expected({ words: "noise" }, false);
  const stand = ["noise 40", "framing 17", "parity 3"];
  assert.deepEqual(chips(), stand, "before the search has started over");
  await says(1, 900, true, [["framing", 17], ["parity", 3], ["noise", 40, true]]);
  assert.deepEqual(chips(), stand, "read before the decode heard of it");
  await says(2, 0, false, []);
  assert.deepEqual(chips(), stand);
  await says(2, 899, false, [["parity", 2], ["framing", 1]]);
  assert.deepEqual(chips(), stand);
  await says(2, 900, true, [["noise", 41], ["framing", 17], ["parity", 3]]);
  assert.deepEqual(chips(), ["noise 41", "framing 17", "parity 3"]);
});

test("errors expected, and more of them before the search is back, wait for it to come as far as it had", async () => {
  const { list, says, chips } = errors();
  await says(4, 500, false, [["framing", 17], ["parity", 3], ["noise", 2]]);
  list.expected({ words: "framing" }, true);
  assert.deepEqual(chips(), ["parity 3", "noise 2", "framing 17 expected"]);
  await says(5, 100, false, [["noise", 1]]);
  list.expected({ words: "parity" }, true);
  await says(6, 499, false, [["noise", 1]]);
  assert.deepEqual(chips(), ["noise 2", "framing 17 expected", "parity 3 expected"]);
  await says(6, 500, false, [["noise", 2], ["framing", 18, true], ["parity", 3, true]]);
  assert.deepEqual(chips(), ["noise 2", "framing 18 expected", "parity 3 expected"]);
});

test("the chips are the new search's own once the decoders are others", async () => {
  const { list, says, chips } = errors();
  await says(1, 900, true, [["framing", 17]]);
  list.expected({ words: "framing" }, true);
  list.stale();
  await says(2, 0, false, []);
  assert.deepEqual(chips(), []);
});

test("a group chosen that a search finds none of keeps its chip until the search is over, and is chosen again as some is found", async () => {
  const { list, says, chips, asked } = errors();
  await says(1, 900, true, [["framing", 17], ["parity", 3]]);
  list.chips[1].press();
  await says(2, 100, false, [["framing", 2]]);
  assert.deepEqual([chips(), asked()], [["framing 2", "parity 0 chosen"], { words: "parity" }]);
  await says(2, 900, true, [["framing", 17]]);
  assert.deepEqual([chips(), asked()], [["framing 17"], null]);
  await says(3, 900, true, [["framing", 17], ["parity", 1]]);
  assert.deepEqual([chips(), asked()], [["framing 17", "parity 1 chosen"], { words: "parity" }]);
});
