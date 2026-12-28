// The skill on embedding names elements and attributes that are there (skills/tickwave-embed).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { INSET_ATTRIBUTES, REF_ATTRIBUTES, VIEW_ATTRIBUTES } from "../src/attributes.ts";

const SKILL = new URL("../../skills/tickwave-embed/SKILL.md", import.meta.url);

const TAKES: Record<string, readonly string[]> = {
  "tickwave-view": VIEW_ATTRIBUTES,
  "tickwave-inset": INSET_ATTRIBUTES,
  "tickwave-ref": REF_ATTRIBUTES,
};

test("every element and attribute it writes is one a page can use", () => {
  const text = readFileSync(SKILL, "utf8");
  const seen = new Set<string>();
  for (const [, name = "", rest = ""] of text.matchAll(/<(tickwave-[a-z]+)([^>]*)>/gu)) {
    if (name === "tickwave-chart") continue;
    const takes = TAKES[name];
    assert.ok(takes, `<${name}> isn't an element`);
    seen.add(name);
    for (const [, attribute = ""] of rest.matchAll(/\s([a-z-]+)=/gu)) {
      assert.ok(attribute === "id" || takes.includes(attribute), `<${name}> has no ${attribute}`);
    }
  }
  assert.deepEqual([...seen].toSorted(), Object.keys(TAKES).toSorted());
});

test("its table has every attribute of each of them", () => {
  const rows = new Map<string, string[]>();
  for (const [, name = "", cell = ""] of readFileSync(SKILL, "utf8").matchAll(/^\| `<(tickwave-[a-z]+)>` \| (`.*`) \|$/gmu)) {
    rows.set(name, [...cell.matchAll(/`([a-z]+)`/gu)].map((m) => m[1] ?? ""));
  }
  assert.deepEqual([...rows.keys()].toSorted(), Object.keys(TAKES).toSorted());
  for (const [name, attributes] of rows) assert.deepEqual(attributes.toSorted(), (TAKES[name] ?? []).toSorted(), name);
});
