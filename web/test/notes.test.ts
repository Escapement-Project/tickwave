// The annotation lane, from testdata/view/notes.json, which the Rust view core's tests read too:
// where its notes lie, labels cut to their room, which annotations it takes, their order and
// text, and the ticks a view shows an annotation over.

import { test } from "node:test";
import assert from "node:assert/strict";
import { around, byTime, insetWindow, laneTakes, noteText, type Annotation } from "../src/annotations.ts";
import { elide } from "../src/render/fit.ts";
import { layoutNotes, type NoteIn } from "../src/render/notes.ts";
import { runTable } from "./tables.ts";

/** An annotation as a row gives it: the fields it names, the rest none. */
const annotation = (a: Record<string, any>): Annotation => ({
  id: a.id,
  source: null,
  start: a.start ?? 0,
  end: a.end ?? null,
  channels: a.channels?.length ? a.channels : null,
  label: a.label ?? null,
  kind: null,
  text: null,
  measure: null,
  paint: a.paint ?? null,
  values: a.values ?? null,
  ref: null,
});

runTable("notes", {
  layout: (a) => {
    const notes: NoteIn[] = a.notes.map((n: Record<string, any>, i: number) => ({
      id: String(i),
      start: n.start,
      end: n.end ?? null,
      label: n.text || null,
      ...(n.at === undefined ? {} : { at: n.at }),
    }));
    const measure = (s: string) => s.length * a.measure_per_char;
    const perTick = a.per_tick ?? 1;
    return layoutNotes(notes, (t) => t * perTick, a.left, a.right, a.lanes, measure, a.gap).map((o) => ({
      note: Number(o.id),
      lane: o.lane,
      x0: o.x0,
      x1: o.x1,
      point: o.point,
      label: o.label,
      label_x: o.labelX,
      left: o.left,
      right: o.right,
    }));
  },
  elide: (a) => elide(a.text, a.room, (s) => s.length * a.measure_per_char),
  takes: (a) => laneTakes(annotation(a.annotation), new Set(a.channels), new Set(a.named)),
  by_time: (a) => a.annotations.map(annotation).sort(byTime).map((x: Annotation) => x.id),
  text: (a) => noteText(annotation(a.annotation)),
  // The web's window is in fractional ticks; the Rust core's, out to whole ones.
  around: (a) => {
    const r = around(a.start, a.end ?? null, a.length, a.closest);
    return [Math.floor(r.start), Math.ceil(r.end)];
  },
  inset_window: (a) => {
    const pad = a.pad_share !== undefined ? { share: a.pad_share } : a.pad_ticks !== undefined ? { ticks: a.pad_ticks } : { share: 0.06 };
    const r = insetWindow(a.start, a.end ?? null, a.length, pad);
    return [Math.floor(r.start), Math.ceil(r.end)];
  },
});

test("a note being written has the first lane to itself where it lies, whatever starts before it", () => {
  const layout = (first: boolean) =>
    Object.fromEntries(
      layoutNotes(
        [
          { id: "long", start: 0, end: 500, label: null },
          { id: "early", start: 0, end: 90, label: null },
          { id: "draft", start: 200, end: 300, label: "new", first },
        ],
        (t) => t,
        0,
        1000,
        3,
        (s) => s.length * 7,
      ).map((n) => [n.id, n.lane]),
    );
  assert.equal(layout(false).long, 0);
  assert.deepEqual(layout(true), { long: 1, early: 0, draft: 0 });
});
