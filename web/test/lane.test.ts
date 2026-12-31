// The empty lane's words: what the plot says, and that it walks the annotations again only when
// they or the shown channels change. And each note's text as the lane lays it out.

import { test } from "node:test";
import assert from "node:assert/strict";
import { indexAnnotations, type Annotation, type Resolved } from "../src/annotations.ts";
import { Plot, type Layout } from "../src/render/plot.ts";
import type { Track } from "../src/render/track.ts";
import { trMark } from "../src/tr.ts";
import { drawn, INK2, palette } from "./overlay-fixture.ts";
import { host } from "./plot-stub.ts";

/** Annotations whose list counts the walks over it. */
function counted(list: Partial<Annotation>[]): { annotations: Resolved; walks: () => number } {
  let walks = 0;
  const byTime = Object.assign(list as Annotation[], {
    some(this: Annotation[], f: (a: Annotation) => boolean) {
      walks++;
      return Array.prototype.some.call(this, f);
    },
  });
  return { annotations: { byTime } as unknown as Resolved, walks: () => walks };
}

/** Puts `value` in place of the tracks or the layout `plot` makes itself, from a recording. */
const give = <K extends "tracks" | "layout">(plot: Plot, key: K, value: Plot[K]) => Object.defineProperty(plot, key, { value, configurable: true });

const tracks = (...names: string[]) => names.map((name) => ({ channel: { name } })) as unknown as Track[];

test("the lane says its words only with no annotation on a shown channel, and walks the list only when that may have changed", () => {
  const plot = new Plot({ getContext: () => ({}) } as unknown as HTMLCanvasElement, {} as never, host());
  give(plot, "layout", { laneHeight: 58 } as Layout);
  const { annotations, walks } = counted([{ id: "on-swdio", channels: ["SWDIO"] }]);
  plot.annotate(annotations);
  give(plot, "tracks", tracks("SWCLK"));
  // While the annotations load: no words, and no walk.
  assert.equal(plot.laneSays(), null);
  assert.equal(walks(), 0);
  plot.emptyLane = trMark("No notes on the channels shown");
  // Redraws with nothing changed: one walk.
  for (let i = 0; i < 5; i++) assert.equal(plot.laneSays(), "No notes on the channels shown");
  assert.equal(walks(), 1);
  // Another set of channels, the same names in new tracks: no walk; SWDIO shown: one, and no words.
  give(plot, "tracks", tracks("SWCLK"));
  plot.laneSays();
  assert.equal(walks(), 1);
  give(plot, "tracks", tracks("SWCLK", "SWDIO"));
  assert.equal(plot.laneSays(), null);
  plot.laneSays();
  assert.equal(walks(), 2);
  // Another list, as a reannotate makes: walked again.
  const again = counted([{ id: "on-swdio", channels: ["SWDIO"] }]);
  plot.annotate(again.annotations);
  give(plot, "tracks", tracks("SWCLK"));
  assert.equal(plot.laneSays(), "No notes on the channels shown");
  assert.equal(again.walks(), 1);
  // Beside a note being written: no words.
  plot.draft = {} as typeof plot.draft;
  assert.equal(plot.laneSays(), null);
  plot.draft = null;
  // A recording-wide annotation falls on every channel.
  const wide = counted([{ id: "all", channels: null }]);
  plot.annotate(wide.annotations);
  assert.equal(plot.laneSays(), null);
  // No lane laid out: nothing to say.
  plot.annotate(annotations);
  give(plot, "layout", { laneHeight: 0 } as Layout);
  assert.equal(plot.laneSays(), null);
});

test("a note's text is its number, then its label, an empty label as none", () => {
  const plot = new Plot({ getContext: () => ({}) } as unknown as HTMLCanvasElement, {} as never, host());
  const note = (id: string, label: string | null, values: Record<string, string> | null) =>
    ({ id, start: 5, end: null, label, values }) as Annotation;
  const notes = plot.noteIns([note("both", "Reset", { number: "3" }), note("empty", "", { number: "4" }), note("label", "Attach", null), note("none", null, null)]);
  assert.deepEqual(
    notes.map((n) => n.label),
    ["3 Reset", "4", "Attach", null],
  );
});

test("of the brackets that lie on the same pixels of a lane, one is drawn", async (t) => {
  // Four to a tick, and a pixel or two to a tick.
  const list = Array.from({ length: 200 }, (_, i) => ({ id: `n${i}`, start: 100 + i / 4, end: 100 + i / 4, label: null, values: null, paint: null, channels: ["V5"] })) as unknown as Annotation[];
  const { plot, d } = await drawn(t, [0], (p) => {
    Object.assign(p.config, { lanes: 1 });
    p.annotate(indexAnnotations(list));
  }, []);
  const inLane = (ink = INK2) => d.strokes.filter((s) => s.style === ink && s.width === 1).length;
  const pixels = new Set(plot.notes.map((n) => Math.round(n.x0))).size;
  assert.deepEqual([plot.notes.length, pixels < 100, inLane()], [200, true, pixels]);
  // One with the focus is drawn over the others there, and stays in sight.
  const before = inLane(palette.ink);
  const { id } = plot.notes.find((n, i) => i > 0 && Math.round(plot.notes[i - 1].x0) === Math.round(n.x0))!;
  d.strokes.length = 0;
  plot.focus = id;
  plot.drawNow();
  // Its rule over the rows and its bracket.
  assert.deepEqual([inLane(), inLane(palette.ink)], [pixels, before + 2]);
});
