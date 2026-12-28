// What a card works out itself: how an item's cells share its width, what an analog channel's row
// says, when a right click or a long press asks for a menu, and what the menu writes for a page.

import { test } from "node:test";
import assert from "node:assert/strict";
import { timesOf } from "../src/elements/card.ts";
import { layCells, shared, type CellNeed } from "../src/elements/cells.ts";
import { forPage } from "../src/elements/item-menu.ts";
import { asksForMenu } from "../src/elements/menu.ts";
import { valueOver } from "../src/elements/moment.ts";

const sum = (all: readonly number[]) => all.reduce((n, v) => n + v, 0);

test("stretches share the room by their times, and one too short for its words takes them from the others by time", () => {
  assert.deepEqual(shared([1, 3], [0, 0], 400), [100, 300]);
  // 1 of 10 is 40 of 400, too narrow for 90: the other two share the 310 left as 3 to 6.
  const out = shared([1, 3, 6], [90, 20, 20], 400);
  assert.equal(out[0], 90);
  assert.ok(Math.abs(out[1] - 310 / 3) < 1e-9 && Math.abs(out[2] - 620 / 3) < 1e-9, String(out));
  // Holding the first at its least can leave the second too little of the rest.
  assert.deepEqual(shared([1, 10, 100], [100, 40, 0], 200), [100, 40, 60]);
});

test("stretches that need more than the room each take what they need, and ones without time share alike", () => {
  assert.deepEqual(shared([5, 1, 1], [100, 100, 100], 200), [100, 100, 100]);
  assert.deepEqual(shared([0, 0], [10, 10], 100), [50, 50]);
});

const cell = (start: number, end: number, needs: readonly number[], line = 0): CellNeed => ({ line, start, end, needs });

test("a line's cells stand end to end over their item's time, its pauses keeping theirs", () => {
  const places = layCells([cell(100, 200, [10]), cell(300, 500, [10])], [100, 500], 400);
  assert.deepEqual(places.map((p) => [p.x, p.width]), [[0, 100], [200, 200]]);
});

test("cells say their fullest words where all of them fit side by side, else the next shorter, each more where its own room holds it", () => {
  const cells = [cell(0, 10, [120, 40]), cell(10, 90, [120, 40]), cell(90, 100, [120, 40])];
  assert.deepEqual(layCells(cells, [0, 100], 360).map((p) => p.text), [0, 0, 0]);
  const places = layCells(cells, [0, 100], 300);
  assert.deepEqual(places.map((p) => p.text), [1, 0, 1]);
  assert.equal(sum(places.map((p) => p.width)), 300);
  assert.ok(places[0].width >= 40);
});

test("cells whose shortest words don't fit side by side run past the room, none cut", () => {
  const places = layCells([cell(0, 1, [80]), cell(1, 2, [80]), cell(2, 3, [80])], [0, 3], 200);
  assert.deepEqual(places.map((p) => [p.x, p.width]), [[0, 80], [80, 80], [160, 80]]);
});

test("a cell of a second line stands under its own stretch of the first, also where the first isn't to scale", () => {
  // The first line's first cell takes 100 for its words, not the 40 of its time.
  const places = layCells([cell(0, 10, [100]), cell(10, 100, [10]), cell(10, 55, [10], 1), cell(95, 100, [60], 1)], [0, 100], 400);
  assert.deepEqual([places[0].width, places[1].x], [100, 100]);
  assert.deepEqual([places[2].x, places[2].width], [100, 150]);
  // Too narrow for its words at the line's end, it takes room to its left.
  assert.deepEqual([places[3].x, places[3].width], [340, 60]);
});

test("an analog row says its value where it hardly changes over its scale, else from where to where", () => {
  const c = { kind: "analog", name: "VDD", unit: "V", resolution: 0.001, significant: 4 } as unknown as Parameters<typeof valueOver>[0];
  const s = (min: number | null, max: number | null, mean: number | null) => ({ min, max, mean }) as unknown as Parameters<typeof valueOver>[1];
  assert.equal(valueOver(c, s(3.29, 3.31, 3.3), 4), "3.300\u00a0V");
  assert.equal(valueOver(c, s(1.2, 3.31, 3), 4), "1.200 to 3.310\u00a0V");
  // The same change is all of a scale that small, and nothing to a wire without samples.
  assert.equal(valueOver(c, s(3.29, 3.31, 3.3), 0.02), "3.290 to 3.310\u00a0V");
  assert.equal(valueOver(c, s(null, null, null), 4), "\u2013");
});

test("an item's time is said in two: its start, and how long it lasts where that is known", () => {
  assert.deepEqual(timesOf("377.094557\u00a0ms for 46.003\u00a0µs"), ["377.094557\u00a0ms", "46.003\u00a0µs"]);
  assert.deepEqual(timesOf("377.094557\u00a0ms"), ["377.094557\u00a0ms", null]);
});

test("the phrase for a page names the recording, its sidecar where it has one and the item, with nothing of theirs read as markup", () => {
  const src = "https://example.org/a.tickwave";
  assert.equal(forPage({ src, annotations: null }, "wire/transfer/12", "Read OK"), `<tickwave-ref src="${src}" annotation="wire/transfer/12">Read OK</tickwave-ref>`);
  const odd = forPage({ src: `x"y&z.tickwave`, annotations: "n.toml" }, "wire/transfer/12", `'<b>' & "c"`);
  assert.equal(odd, `<tickwave-ref src="x&#34;y&#38;z.tickwave" annotations="n.toml" annotation="wire/transfer/12">&#39;&#60;b&#62;&#39; &#38; &#34;c&#34;</tickwave-ref>`);
});

test("a right click asks for the menu from a page's first moment on, but not the one a browser adds after a long press", (t) => {
  let now = 100;
  t.mock.method(performance, "now", () => now);
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const on = new EventTarget();
  const asked: unknown[] = [];
  asksForMenu(on as HTMLElement, (at) => asked.push(at) > 0);
  const send = (type: string, init: object) => {
    const e = Object.assign(new Event(type, { cancelable: true }), init);
    on.dispatchEvent(e);
    return e.defaultPrevented;
  };
  const rightClick = () => send("contextmenu", { button: 2, clientX: 5, clientY: 6 });
  assert.equal(rightClick(), true);
  assert.deepEqual(asked, [{ x: 5, y: 6 }]);
  now = 5_000;
  send("pointerdown", { pointerId: 1, pointerType: "touch", isPrimary: true, clientX: 7, clientY: 8 });
  t.mock.timers.tick(500);
  assert.equal(asked.length, 2);
  now = 5_100;
  assert.equal(rightClick(), true, "and the browser's own stays shut");
  assert.equal(asked.length, 2);
  now = 6_000;
  rightClick();
  assert.equal(asked.length, 3);
});
