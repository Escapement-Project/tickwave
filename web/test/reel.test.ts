import assert from "node:assert/strict";
import { test } from "node:test";
import { Reel, type Part } from "../src/elements/reel.ts";

const ROW = 27;
const VIEW = 270;

/** A list of `total` rows whose rows `from..to` are there, `per` counted for each. */
const part = (total: number, from: number, to: number, exact = true, per = 1): Part => ({
  length: to - from, before: from * per, counted: (to - from) * per, after: (total - to) * per, exact,
});

function reel(p: Part, row = ROW): Reel {
  const r = new Reel();
  r.size(row, VIEW);
  r.take(p, null);
  return r;
}

test("a list that fits its room has each row at its own place, whatever part is there", () => {
  const r = reel(part(10_000, 0, 2048));
  assert.equal(r.room, 10_000 * ROW);
  for (const at of [0, 270, 13_500, 200_000, 270_000 - VIEW]) {
    r.scrolled(at);
    assert.ok(Math.abs(r.top - at / ROW) < 1e-6, `${at}: ${r.top}`);
    assert.ok(Math.abs(r.y(500) - 500 * ROW) < 1e-6);
    assert.equal(r.settles(), null);
  }
  assert.ok(r.take(part(10_000, 5000, 9100), 5000));
  assert.deepEqual([r.base, r.end], [5000, 9100]);
  assert.ok(Math.abs(r.y(500) - 500 * ROW) < 1e-6);
});

test("it asks for more as what shows nears an end of what is there, but not at the list's own ends", () => {
  const r = reel(part(10_000, 0, 2048));
  assert.equal(r.wants, false);
  r.scrolled(1000 * ROW);
  assert.equal(r.wants, false);
  r.scrolled(1600 * ROW);
  assert.equal(r.wants, true);
  r.take(part(10_000, 0, 3700), 0);
  assert.equal(r.wants, false);
  r.take(part(10_000, 5904, 10_000), 5904);
  assert.equal(r.wants, true, "what shows isn't there");
  r.scrolled(r.to(9990));
  assert.equal(r.wants, false);
});

test("in a list longer than any room a small move goes by rows, and a jump to its share", () => {
  const total = 33_000_000;
  const r = reel(part(total, 0, 2048));
  assert.equal(r.room, 15_000_000);
  r.scrolled(270);
  assert.ok(Math.abs(r.top - 10) < 1e-6);
  r.scrolled(7_500_000);
  assert.ok(Math.abs(r.top - total / 2) < 300, String(r.top));
  const [top, y] = [r.top, r.y(16_500_000)];
  r.scrolled(7_500_000 + 540);
  assert.ok(Math.abs(r.top - top - 20) < 1e-6);
  assert.equal(r.y(16_500_000), y, "nothing on screen moves but by the scroll");
  // At rest the bar says where it is: 20 rows are 9 pixels of it.
  const to = r.settles()!;
  assert.ok(Math.abs(to - 7_500_009) < 1, String(to));
  assert.ok(Math.abs(r.top - top - 20) < 1e-6, "and the rows stay");
  r.scrolled(15_000_000 - VIEW);
  assert.ok(Math.abs(r.top + r.shown - total) < 1e-3, String(r.top));
});

test("scrolled up from where a jump went, it comes to the first row, not to the room's end", () => {
  const r = reel(part(33_000_000, 0, 2048));
  r.scrolled(2700);
  const top = r.top;
  assert.ok(top > 5000, String(top));
  for (let at = 2700; at > 0; at -= 270) r.scrolled(at - 270);
  assert.ok(Math.abs(r.top - (top - 100)) < 1e-6);
  const to = r.settles()!;
  assert.ok(to > 2000, "there is room above again");
  assert.ok(Math.abs(r.top - (top - 100)) < 1e-6);
});

test("where the counts have more than its rows, those in sight stay as another part comes", () => {
  // Three counted for each row there turns out to be.
  const r = reel(part(20_000, 4000, 5000, false, 3));
  assert.equal(r.base, 4000);
  r.scrolled(r.to(4300));
  const [top, y] = [r.top, r.y(4300)];
  assert.ok(r.take(part(20_000, 4250, 6000, false, 3), 250));
  assert.deepEqual([r.base, r.top, r.y(4300)], [4250, top, y]);
  assert.ok(Math.abs(r.before(r.base) - 4250 * 3) < 1e-6);
  assert.ok(Math.abs(r.at(r.before(4700)) - 4700) < 1e-6 && Math.abs(r.at(r.before(9000)) - 9000) < 1e-6);
});

test("the list ends where its rows do, whatever was counted", () => {
  // 3000 were counted after the 500 there; the last part has only 40 of them.
  const r = reel({ length: 500, before: 0, counted: 500, after: 3000, exact: false });
  r.scrolled(r.to(480));
  r.take({ length: 60, before: 480, counted: 3020, after: 0, exact: false }, 480);
  const at = r.to(480);
  for (const by of [3, 6, 9]) r.scrolled(at + by * VIEW);
  assert.equal(r.top + r.shown, r.end);
  assert.equal(r.wants, false);
  // And begins at its first, though more were counted before what is now all there is.
  r.take({ length: 540, before: 0, counted: 3500, after: 0, exact: false }, -70);
  r.scrolled(0);
  r.scrolled(r.to(-1e9));
  assert.equal(r.top, r.base);
});

test("rows that count exactly once all are counted take their numbers, and stay in sight", () => {
  const r = reel(part(5000, 1000, 3000, false));
  r.scrolled(r.to(1500));
  const at = r.top - r.base;
  assert.equal(r.take(part(9000, 1000, 3000), 0), false);
  assert.equal(r.base, 1000);
  assert.ok(Math.abs(r.top - r.base - at) < 1e-6);
  // One with none in common stands where the counts have what is in sight.
  const s = reel(part(5000, 0, 100, false));
  s.scrolled(s.to(3200));
  assert.equal(s.take(part(5000, 3000, 3500, false), null), false);
  assert.ok(Math.abs(s.top - s.base - 200) < 1e-6);
});
