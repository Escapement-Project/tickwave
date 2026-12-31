// The role a reader adds on a note's form: the name its table takes, and the looks it is offered.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { COLOURS, newLooks, roleName } from "../src/new-role.ts";
import type { Role } from "../src/roles.ts";
import { englishOf } from "../src/tr.ts";

const role = (name: string, colour: Role["colour"] = null, dash: Role["dash"] = null): Role => ({ name, label: name, colour, weight: 0, dash });

const table = JSON.parse(readFileSync(new URL("../../testdata/view/new-role.json", import.meta.url), "utf8")) as {
  colours: { called: string; day: string; night: string }[];
  looks: { name: string; roles: { name: string; colour?: string | { day: string; night: string }; dash?: number[] }[]; expect: { called: string; dash: number[] | null }[] }[];
  names: { label: string; taken: string[]; expect: string }[];
};

test("a role's name comes from its label, as a paint takes it, and is none of those there", () => {
  for (const { label, taken, expect } of table.names) assert.equal(roleName(label, new Set(taken)), expect);
});

test("the looks offered are the shared table's", () => {
  assert.deepEqual(COLOURS.map(({ called, colour }) => ({ called, ...colour })), table.colours);
  const faces = (of: string) => COLOURS.find((c) => englishOf(c.called) === of)!.colour;
  for (const { name, roles, expect } of table.looks) {
    const there = roles.map((r) => role(r.name, typeof r.colour === "string" ? faces(r.colour) : (r.colour ?? null), r.dash ?? null));
    assert.deepEqual(newLooks(there).map(({ called, dash }) => ({ called, dash })), expect, name);
  }
});

test("no two looks offered have a line pattern in common, whatever roles there are", () => {
  for (const roles of [[], [role("a"), role("b", COLOURS[0].colour, [3, 1, 1, 1, 1, 1])]]) {
    const dashes = newLooks(roles).map((l) => JSON.stringify(l.dash));
    assert.equal(dashes.length, 10);
    assert.equal(new Set(dashes).size, dashes.length);
  }
});

test("the look offered first shares neither its line pattern nor its colour with a role there, and those that do come last", () => {
  const [first] = newLooks([]);
  assert.deepEqual([first.called, first.dash], ["green", null]);
  const [second] = newLooks([role("a", first.colour, first.dash)]);
  assert.notDeepEqual(second.dash, first.dash);
  assert.notDeepEqual(second.colour, first.colour);
  const there = [role("a", first.colour, first.dash), role("b", second.colour, second.dash)];
  const [third] = newLooks(there);
  assert.ok(there.every((r) => JSON.stringify(r.dash) !== JSON.stringify(third.dash) && r.colour !== third.colour));
  assert.deepEqual(newLooks(there).slice(-2).map((l) => l.dash), there.map((r) => r.dash));
});

test("the colours are the site's data colours, by day and by night", () => {
  const css = readFileSync(new URL("../../site/tokens.css", import.meta.url), "utf8");
  for (const [i, token] of ["verge", "nxp", "context"].entries()) {
    const values = [...css.matchAll(new RegExp(`--series-${token}:\\s*(#[0-9a-f]{6})`, "gi"))].map((m) => m[1].toLowerCase());
    const { day, night } = COLOURS[i].colour;
    assert.deepEqual([...new Set(values)], [day, night], token);
  }
});
