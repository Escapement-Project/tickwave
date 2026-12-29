// Which of a row's name the names' column draws beside what the row reads.

import { test } from "node:test";
import assert from "node:assert/strict";
import { drawNames, type ListLine } from "../src/render/listed.ts";
import type { Palette } from "../src/palette.ts";
import { context } from "./plot-stub.ts";

/** The names drawn in an article's column, of an analog row whose scale takes 68 of its 176 pixels
 * and whose reading takes `reading`. */
function drawn(name: string, reading: number): string[] {
  const texts: string[] = [];
  const line = { row: { kind: "channel", channel: 0 }, id: "0", name, beside: null, depth: null, place: null, of: 0, top: 0, height: 72 } as unknown as ListLine;
  const measure = (text: string) => 7 * text.length;
  drawNames({
    ctx: context({ texts, strokes: [] }),
    palette: {} as Palette,
    list: { rows: [line], folded: [line.row], column: 176, band: 0 } as never,
    lines: [line],
    width: 860,
    measure,
    font: () => "",
    readings: new Map(reading > 0 ? [["0", reading]] : []),
    scale: () => 68,
    key: () => [],
    named: () => false,
    keyed: () => false,
  });
  return texts;
}

test("a name stands beside a reading that leaves it room, which lies over the scale's", () => {
  assert.deepEqual(drawn("3V3", 72), ["3V3"]);
  // It ends before the scale, or before a reading that takes more.
  assert.deepEqual(drawn("Supply of the board", 0), ["Supply of…"]);
  assert.deepEqual(drawn("Supply of the board", 100), ["Supp…"]);
});
