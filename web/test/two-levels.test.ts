// The levels on a row's scale: the steps they go in, how they read, and what a conversion is given.

import { test } from "node:test";
import assert from "node:assert/strict";
import { levelGiven, levelSays, levelScale, onStep, stepped } from "../src/two-levels.ts";

/** 0 to 4 V over 300 pixels: 13.3 mV a pixel, so in steps of 20 mV. */
const VOLTS = levelScale({ lo: 0, hi: 4 }, 300, "V");
const plain = (says: string) => says.replaceAll("\u00a0", " ");

test("a level goes in the steps that a pixel tells apart, and stays on the scale", () => {
  assert.equal(VOLTS.step, 0.02);
  assert.deepEqual([2.207, 2.211, -3, 9].map((v) => onStep(v, VOLTS)), [2.2, 2.22, 0, 4]);
  // Zoomed in to where the ends are on no step.
  const near = levelScale({ lo: 1.013, hi: 1.087 }, 100, "V");
  assert.deepEqual([near.step, onStep(0, near), onStep(2, near)], [0.001, 1.013, 1.087]);
  const between = levelScale({ lo: 1.0134, hi: 1.0866 }, 100, "V");
  assert.deepEqual([onStep(0, between), onStep(2, between)], [1.014, 1.086]);
});

test("the keys go from step to step, onto one from between two, and not back from past the scale", () => {
  assert.deepEqual([stepped(2.2, 1, VOLTS), stepped(2.2, -10, VOLTS)], [2.22, 2]);
  assert.deepEqual([stepped(2.2015, 1, VOLTS), stepped(2.2015, -1, VOLTS)], [2.22, 2.2]);
  assert.deepEqual([stepped(4, 1, VOLTS), stepped(3.96, 10, VOLTS)], [4, 4]);
  assert.deepEqual([stepped(5, 1, VOLTS), stepped(5, -1, VOLTS)], [5, 4]);
});

test("each reads with the steps' decimals in the scale's unit, and a finer one with its own", () => {
  assert.deepEqual([2.2, 0, 0.02, 2.2015, -1.5].map((v) => plain(levelSays(v, VOLTS))), ["2.20 V", "0.00 V", "0.02 V", "2.2015 V", "−1.50 V"]);
  const milli = levelScale({ lo: 0, hi: 0.03 }, 100, "V");
  assert.deepEqual([0.02, 0.0005].map((v) => plain(levelSays(v, milli))), ["20.0 mV", "0.5 mV"]);
  const none = levelScale({ lo: 0, hi: 200 }, 100, "");
  assert.equal(plain(levelSays(50, none)).trim(), "50");
});

test("a conversion is given a level written out", () => {
  assert.deepEqual([2.2, -0.05, 1e-7, 3e21].map(levelGiven), ["2.2", "-0.05", "0.0000001", "3000000000000000000000"]);
});
