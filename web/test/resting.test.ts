// When a finger on the plot reads, and what it does otherwise: by a clock that the test moves.

import { afterEach, beforeEach, mock, test } from "node:test";
import assert from "node:assert/strict";

const g = globalThis as unknown as { window?: unknown; HTMLElement?: unknown };
g.window ??= globalThis;
// The modules it comes with declare elements.
g.HTMLElement ??= class {};
const { Resting } = await import("../src/elements/resting.ts");

let log: (string | number)[] = [];
let finger: InstanceType<typeof Resting>;
const at = (clientX: number, clientY = 100) => ({ pointerId: 7, clientX, clientY }) as PointerEvent;

beforeEach(() => {
  mock.timers.enable({ apis: ["setTimeout"] });
  log = [];
  finger = new Resting({ read: ({ clientX }) => void log.push(clientX), left: () => void log.push("left") });
});
afterEach(() => mock.timers.reset());

test("it reads a quarter of a second after it came down, not before", () => {
  finger.down(at(50));
  mock.timers.tick(249);
  assert.deepEqual(log, []);
  mock.timers.tick(1);
  assert.deepEqual(log, [50]);
});

test("one that moves by as much as a drag before that never reads, and one that trembles does", () => {
  finger.down(at(50));
  mock.timers.tick(240);
  assert.equal(finger.move(at(54)), false);
  mock.timers.tick(1000);
  assert.deepEqual(log, []);
  finger.down(at(50));
  assert.equal(finger.move(at(53)), false);
  mock.timers.tick(250);
  assert.deepEqual(log, [50]);
});

test("reading, it goes on wherever the finger goes, and only a finger that stayed presses", () => {
  finger.down(at(50));
  mock.timers.tick(250);
  assert.equal(finger.move(at(52)), true);
  assert.equal(finger.up(at(52)), false);
  finger.down(at(50));
  mock.timers.tick(250);
  assert.equal(finger.move(at(300)), true);
  assert.equal(finger.up(at(300)), true);
  assert.deepEqual(log, [50, 52, "left", 50, 300, "left"]);
});

test("under a menu the reading stands still, past the finger's lift, until the menu shuts", () => {
  finger.down(at(50));
  mock.timers.tick(250);
  finger.menu(true);
  finger.move(at(300));
  finger.up(at(300));
  assert.deepEqual(log, [50]);
  finger.menu(false);
  assert.deepEqual(log, [50, "left"]);
});
