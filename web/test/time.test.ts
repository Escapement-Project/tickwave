// Times to ticks from testdata/view/time.json, which the Rust view core's tests read too; the
// attributes, which only the web reads, below.

import { test } from "node:test";
import assert from "node:assert/strict";
import { parseTime, ticksAround, toTicks, typedTime } from "../src/time.ts";
import { channelsText, DEFAULT_PAD, parseChannels, parseCursors, parsePad, parseScale, parseSeries, parseSweep, parseWindow } from "../src/attributes.ts";
import { ratio, runTable } from "./tables.ts";

const GS = { num: 1_000_000_000, den: 1 };

runTable("time", {
  to_ticks: (a) => {
    const t = parseTime(a.text);
    assert.ok(t, `${a.text} parses`);
    return toTicks(t, ratio(a.timebase));
  },
  parse_time: (a) => parseTime(a.text),
  ticks_around: (a) => ticksAround(parseTime(a.text)!, ratio(a.timebase), ratio(a.m)),
  typed_time: (a) => {
    const t = typedTime(a.text, a.shown);
    return t && toTicks(t, ratio(a.timebase));
  },
});

test("attributes", () => {
  assert.deepEqual(parseChannels("  SWCLK   SWDIO "), ["SWCLK", "SWDIO"]);
  assert.equal(parseChannels(""), null);
  const w = parseWindow("317.8 ms 318.0 ms");
  assert.equal(w?.kind, "span");
  if (w?.kind === "span") {
    assert.equal(toTicks(w.start, GS), 317_800_000);
    assert.equal(toTicks(w.end, GS), 318_000_000);
  }
  assert.deepEqual(parseWindow("dpidr-read"), { kind: "annotation", id: "dpidr-read" });
  assert.equal(parseWindow("a b"), null);
  assert.deepEqual(parseCursors("317.8 ms 1200"), [parseTime("317.8 ms"), { ticks: 1200 }]);
  assert.deepEqual(parseCursors(" 317.8 ms "), [parseTime("317.8 ms"), null], "A alone");
  for (const none of [null, "", "here", "5 there", "1 2 3"]) assert.equal(parseCursors(none), null, String(none));
  assert.deepEqual(parsePad("10%"), { fraction: 0.1 });
  const pad = parsePad("50 ns");
  assert.ok(pad && "time" in pad && toTicks(pad.time, GS) === 50);
  for (const none of [null, "", "  "]) assert.equal(parsePad(none), DEFAULT_PAD);
  for (const unread of ["lots", "5 parsecs", "%", "5 constructor"]) assert.equal(parsePad(unread), null, unread);
  const scale = parseScale("2 ns/px");
  assert.ok(scale);
  assert.equal(toTicks({ seconds: scale }, GS), 2);
  assert.equal(parseScale("2 ns"), null);
  assert.equal(parseSeries("verge-2"), "verge-2");
  assert.equal(parseSeries("verge_2"), "verge_2");
  for (const no of ["Verge", "2verge", "_verge", "verge 2", ""]) assert.equal(parseSeries(no), null, no);
  assert.equal(parseSweep("off"), false);
  assert.equal(parseSweep(null), true);
});

test("channel names: apart by white space, or a JSON list where one holds white space or starts with [", () => {
  const lists: [string[], string][] = [
    [["CLK", "D[0]", "run1/CLK"], "CLK D[0] run1/CLK"],
    [["CLK", "data out"], '["CLK","data out"]'],
    [["I (verge)"], '["I (verge)"]'],
    [["[0]", "CLK"], '["[0]","CLK"]'],
    [["a\u00a0b"], '["a\u00a0b"]'],
    [['say "hi"', "a\\b c"], '["say \\"hi\\"","a\\\\b c"]'],
    [["CLK", ""], '["CLK",""]'],
  ];
  for (const [names, text] of lists) {
    assert.equal(channelsText(names), text);
    assert.deepEqual(parseChannels(text), names);
  }
  assert.deepEqual(parseChannels(' [ "data out",\n  "CLK" ] '), ["data out", "CLK"]);
  assert.equal(parseChannels("[]"), null);
  // No list of names: the names it held before there were lists.
  assert.deepEqual(parseChannels("[0]"), ["[0]"]);
  assert.deepEqual(parseChannels("[0] CLK"), ["[0]", "CLK"]);
});
