// Paint roles (roles.ts): each field of a look from the page's tokens, then the recording's
// declaration, then the built-in look of the role's place among the declared ones; which role draws
// each stretch of a row; and where a dash's phase starts. The cases are in testdata/view/roles.json,
// which the Rust view core's tests read too.

import { test } from "node:test";
import assert from "node:assert/strict";
import type { Palette, RoleTokens } from "../src/palette.ts";
import { dashFits, lengthAt, paintStretches, parseDash, parseWeight, roleLook, type Role } from "../src/roles.ts";
import { runTable } from "./tables.ts";

/** A palette whose page gives `host` for role `name`, with the trace and ink named as such. */
function palette(name: string, host: Partial<RoleTokens>, night: boolean): Palette {
  return {
    ink: "ink",
    ink2: "",
    hair: "",
    rule: "",
    page: "",
  surface: "",
    wash: "",
    attention: "",
    fault: "",
    faultFill: "",
    attentionFill: "",
    trace: "trace",
    night,
    fontText: "",
    fontFigures: "",
    lineWeight: 1.5,
    roleTokens: (n) => ({ colour: null, weight: null, dash: null, ...(n === name ? host : {}) }),
    seriesColour: () => null,
    dashToken: () => null,
  };
}

runTable("roles", {
  look: (args) => roleLook(palette(args.name, args.host, args.night), args.roles as Role[], args.name),
  stretches: (args) =>
    paintStretches(
      (args.spans as [number, number, string][]).map(([from, to, role]) => ({ from, to, role })),
      (args.roles as string[]).map((name) => ({ name, label: name, colour: null, weight: 0, dash: null })),
      args.px0,
      args.px1,
    ).map((s) => [s.px0, s.px1, s.role]),
  length_at: (args) => lengthAt((args.paths as number[][]).map((points) => ({ points })), args.x),
  dash_fits: (args) => dashFits(args.numbers as number[]),
});

test("a page's dash and weight tokens read as numbers, the bounds left to roleLook and the shared rows", () => {
  assert.deepEqual(parseDash("2 1"), [2, 1]);
  assert.deepEqual(parseDash(" 4, 1.5 1 1.5 "), [4, 1.5, 1, 1.5]);
  // Numbers, whatever their count or size: roleLook holds them to a dash's bounds.
  assert.deepEqual(parseDash("1 65"), [1, 65]);
  assert.deepEqual(parseDash("-1 1"), [-1, 1]);
  for (const bad of ["", "a b", "2 px", "1,,"]) assert.equal(parseDash(bad), null, bad);
  assert.equal(parseWeight("1"), 1);
  assert.equal(parseWeight(" 2.5px "), 2.5);
  assert.equal(parseWeight("5"), 5);
  for (const bad of ["", "-1", "thick", "1em"]) assert.equal(parseWeight(bad), null, bad);
});

test("a row under more paints than a call takes arguments is cut as one under few", () => {
  const roles = ["a", "b"].map((name) => ({ name, label: name, colour: null, weight: 0, dash: null }));
  // Each inside the one before it, the last from column 300 to 1,500.
  const spans = Array.from({ length: 150_000 }, (_, i) => ({ from: Math.floor(i / 500), to: 1800 - Math.floor(i / 500), role: i % 1000 < 500 ? "a" : "b" }));
  const cut = paintStretches(spans, roles, 0, 1800);
  assert.equal(cut.length, 2 * 299 + 1);
  assert.deepEqual([cut[0], cut[1], cut[299], cut.at(-1)], [
    { px0: 0, px1: 1, role: "a" },
    { px0: 1, px1: 2, role: "b" },
    { px0: 299, px1: 1501, role: "b" },
    { px0: 1799, px1: 1800, role: "a" },
  ]);
});
