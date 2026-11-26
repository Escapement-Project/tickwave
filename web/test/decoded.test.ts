// A zoomed-out track's band: each column where items start is filled at the opacity its rate of
// starts gives on the channels' scale, the same at every count of columns. A track's names in a
// names column narrower than they are: neither runs into the other. And a track laid out from one
// window, as an inset lays out its track: only the rows that window holds.

import { test } from "node:test";
import assert from "node:assert/strict";
import { drawTracks, laidOut, LANE_PX, PALE, windowLayout, type DrawTracks, type TrackRow, type TrackSpec } from "../src/render/decoded.ts";
import type { DensityRow, ItemAnswer, LaneAnswer } from "../src/decode/protocol.ts";
import type { Palette } from "../src/palette.ts";

/** Each `fillRect` a draw made, with the fill and the opacity it was made at. */
interface Fill {
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
  readonly style: string;
  readonly alpha: number;
}

/** Each `fillText` a draw made: where, aligned how, and squeezed to how wide. */
interface Text {
  readonly text: string;
  readonly x: number;
  readonly align: string;
  readonly maxWidth: number | undefined;
}

/** A 2D context that keeps its fills and texts, its state saved and restored as a canvas's is. */
function recorder(): { ctx: CanvasRenderingContext2D; fills: Fill[]; texts: Text[] } {
  const fills: Fill[] = [];
  const texts: Text[] = [];
  const state = { fillStyle: "", strokeStyle: "", globalAlpha: 1, font: "", textAlign: "left", lineWidth: 1 };
  const saved: (typeof state)[] = [];
  const ctx = new Proxy(state, {
    get(target, key) {
      if (key in target) return target[key as keyof typeof state];
      if (key === "save") return () => saved.push({ ...target });
      if (key === "restore") return () => Object.assign(target, saved.pop());
      if (key === "fillRect") {
        return (x: number, y: number, w: number, h: number) => fills.push({ x, y, w, h, style: target.fillStyle, alpha: target.globalAlpha });
      }
      if (key === "fillText") {
        return (text: string, x: number, _y: number, maxWidth?: number) => texts.push({ text, x, align: target.textAlign, maxWidth });
      }
      return () => {};
    },
    set(target, key, value) {
      (target as Record<string, unknown>)[key as string] = value;
      return true;
    },
  }) as unknown as CanvasRenderingContext2D;
  return { ctx, fills, texts };
}

const palette = { ink: "#111", ink2: "#555", hair: "#999", rule: "#ccc", page: "#fff", wash: "#eee", attention: "#a00", trace: "#111", night: false } as unknown as Palette;

/** One track of one lane drawn zoomed out, its columns `per` ticks wide from tick 0 holding
 * `counts`, on a 1 GHz axis; the band's fills, by column. */
function bands(counts: number[], per: number, provisional = false): Fill[] {
  return drawn([{ lane: 0, lanes: 1, counts, marked: counts.map(() => 0) }], 1, false, per, provisional);
}

/** A track of `lanes` lanes, and a parts row under them where `parts`, drawn zoomed out from
 * `rows`, its columns `per` ticks wide from tick 0, on a 1 GHz axis; the bands' fills. */
function drawn(rows: DensityRow[], lanes: number, parts: boolean, per: number, provisional = false): Fill[] {
  const { ctx, fills } = recorder();
  const count = rows[0].counts.length;
  const row: TrackRow = { spec: { label: "SWD", lanes, parts, rows: [], roles: [] }, top: 0, height: (lanes + Number(parts)) * LANE_PX };
  const lane: LaneAnswer = {
    analysis: 0,
    settled: null,
    lost: [],
    provisional,
    deriving: false,
    skipped: false,
    density: { rows },
  };
  const d: DrawTracks = {
    ctx,
    palette,
    rows: [row],
    answers: [{ lane, columns: { x0: 0, per, count } }],
    plotLeft: 0,
    plotRight: count,
    view: { start: 0, end: count * per },
    timebase: { num: 1_000_000_000, den: 1 },
    xAt: (t) => t / per,
    measure: () => 0,
    font: () => "",
    labelPx: 12,
    roleColour: () => null,
    hover: null,
    selected: null,
  };
  drawTracks(d);
  return fills.filter((f) => f.style === palette.ink);
}

test("a zoomed-out column's band takes the opacity its rate of starts gives", () => {
  // Columns of a millisecond: 1, 10 and 100,000 starts are 1e3, 1e4 and 1e8 a second, which the
  // channels' scale (0.2 at 1 a second, 0.6 from 1e8, linear in the logarithm) puts at 0.35, 0.4
  // and 0.6. A column with none draws nothing.
  const fills = bands([1, 0, 10, 100_000], 1_000_000);
  assert.deepEqual(
    fills.map((f) => [f.x, Number(f.alpha.toFixed(6))]),
    [
      [0, 0.35],
      [2, 0.4],
      [3, 0.6],
    ],
  );
  for (const f of fills) assert.deepEqual([f.y, f.h], [3, LANE_PX - 6], "the lane's height");
});

test("a zoomed-out column's rate is of its own width: the same starts over twice the width shade paler", () => {
  // Ten starts over a millisecond and over two: 1e4 and 5e3 a second.
  const [one] = bands([10], 1_000_000);
  const [two] = bands([10], 2_000_000);
  assert.equal(Number(one.alpha.toFixed(6)), 0.4);
  // 0.2 + 0.4 × log10(5e3) / 8.
  assert.equal(Number(two.alpha.toFixed(6)), 0.384949);
  assert.ok(two.alpha < one.alpha);
});

test("a provisional window's band is pale over the band's own opacity", () => {
  const [f] = bands([10], 1_000_000, true);
  assert.equal(Number(f.alpha.toFixed(6)), Number((PALE * 0.4).toFixed(6)));
});

test("a zoomed-out row of two lanes fills both lanes' height", () => {
  // A row of one lane, then one of two under it: its band from the second lane's top to the
  // third's bottom, less the room at each.
  const rows: DensityRow[] = [
    { lane: 0, lanes: 1, counts: [10], marked: [0] },
    { lane: 1, lanes: 2, counts: [10], marked: [0] },
  ];
  const fills = drawn(rows, 3, false, 1_000_000);
  assert.deepEqual(
    fills.map((f) => [f.y, f.h]),
    [
      [3, LANE_PX - 6],
      [LANE_PX + 3, 2 * LANE_PX - 6],
    ],
  );
});

test("a zoomed-out parts row's band takes the opacity of every row's starts in its column together", () => {
  // 90 starts in one row and 10 in the other over a millisecond: the parts row's column counts
  // 100, 1e5 a second, which the scale puts at 0.2 + 0.4 × 5 / 8 = 0.45; the rows' at 0.448 and
  // 0.4.
  const rows: DensityRow[] = [
    { lane: 0, lanes: 1, counts: [90], marked: [0] },
    { lane: 1, lanes: 1, counts: [10], marked: [0] },
  ];
  const fills = drawn(rows, 2, true, 1_000_000);
  const parts = fills.filter((f) => f.y === 2 * LANE_PX + 3);
  assert.deepEqual(
    parts.map((f) => [f.h, Number(f.alpha.toFixed(6))]),
    [[LANE_PX - 6, 0.45]],
  );
});

/** Every text 7 px a character, as a test's font measures. */
const measure = (text: string) => 7 * text.length;

/** Where each name of a track called `label`, its first lane's row `row` and another's `second`,
 * is drawn in a names column ending at `plotLeft`: its left and right, squeezed to its maxWidth. */
function names(label: string, row: string, second: string, plotLeft: number): Map<string, [number, number]> {
  const { ctx, texts } = recorder();
  const spec = { label, lanes: 2, parts: false, rows: [[0, row], [1, second]] as const, roles: [] };
  const d: DrawTracks = {
    ctx,
    palette,
    rows: [{ spec, top: 0, height: 2 * LANE_PX }],
    answers: [null],
    plotLeft,
    plotRight: plotLeft + 200,
    view: { start: 0, end: 1000 },
    timebase: { num: 1_000_000_000, den: 1 },
    xAt: (t) => plotLeft + t / 5,
    measure,
    font: () => "",
    labelPx: 12,
    roleColour: () => null,
    hover: null,
    selected: null,
  };
  drawTracks(d);
  const out = new Map<string, [number, number]>();
  for (const t of texts) {
    const w = Math.min(measure(t.text), t.maxWidth ?? Infinity);
    out.set(t.text, t.align === "right" ? [t.x - w, t.x] : [t.x, t.x + w]);
  }
  return out;
}

test("a track's name and its first row's keep apart in a names column narrower than they are", () => {
  // "SWD sessions" is 84 px and "sessions" 56: with the 12 px between them and 14 of margin, they
  // want a column ending at 166. A plot that caps it at 126, as a 420 px inset's 30 % does: the
  // column runs from 6 to 120, so the name has 114 − 56 − 12 = 46 px.
  const at = names("SWD sessions", "sessions", "groups", 126);
  assert.deepEqual(at.get("SWD sessions"), [6, 52]);
  assert.deepEqual(at.get("sessions"), [64, 120]);
  // A row's name alone wider than the column squeezes to it, and leaves the track's name no room.
  const narrow = names("SWD", "transfers", "parts", 50);
  assert.deepEqual(narrow.get("transfers"), [6, 44]);
  assert.equal(narrow.has("SWD"), false, "no room for the track's name");
  // Every column from 40 px to past what the names want: the track's name ends NAME_GAP short of
  // its first row's, both in the column, and the row under it in the column.
  for (const [label, row] of [["SWD sessions", "sessions"], ["SWD", "transfers"]]) {
    for (let plotLeft = 40; plotLeft <= 200; plotLeft++) {
      const at = names(label, row, "groups", plotLeft);
      const [left, right] = at.get(row)!;
      assert.ok(left >= 6 && right <= plotLeft - 6, `${row} in the column at ${plotLeft}`);
      const name = at.get(label);
      if (name) assert.ok(name[0] >= 6 && name[1] + 12 <= left, `${label} clear of ${row} at ${plotLeft}: ${name}, ${left}`);
      const [l2, r2] = at.get("groups")!;
      assert.ok(l2 >= 6 && r2 <= plotLeft - 6, `groups in the column at ${plotLeft}`);
    }
  }
  // Where the column holds them, the name is drawn whole.
  assert.deepEqual(names("SWD sessions", "sessions", "groups", 166).get("SWD sessions"), [6, 90]);
});

/** SWD's track: one lane a row, and its parts row. */
const SWD: TrackSpec = { label: "SWD", lanes: 4, parts: true, rows: [[0, "transfers"], [1, "parts"], [2, "after ack"], [3, "errors"]], roles: [] };
/** SWD's sessions: groups and data three lanes each. */
const SESSIONS: TrackSpec = { label: "SWD sessions", lanes: 8, parts: false, rows: [[0, "sessions"], [1, "groups"], [4, "transfers"], [5, "data"]], roles: [] };

/** An item of row `row` (its first lane) on lane `lane`, from `start` to `end`. */
const item = (row: number, lane: number | null, start = 0, end = 10): ItemAnswer => ({
  key: { anchor: start, kind: row, disc: 0 },
  start,
  end,
  open: false,
  lane,
  row,
  condition: false,
  labels: [],
  hover: "",
  parts: [],
});
const answer = (items: ItemAnswer[] | null, rows: DensityRow[] | null = null): LaneAnswer => ({
  analysis: 0,
  settled: null,
  lost: [],
  provisional: false,
  deriving: false,
  skipped: false,
  ...(items && { items }),
  ...(rows && { density: { rows } }),
});

test("a track laid out from a window keeps only the rows it holds an item in, each as many lanes high as its items take", () => {
  // An SWD request's window: its transfer and the request, none after the acknowledge, no error.
  const swd = windowLayout(SWD, answer([item(0, 0), item(1, 1)]));
  assert.deepEqual(swd.spec, { ...SWD, lanes: 2, rows: [[0, "transfers"], [1, "parts"]] });
  // A session's transfer: the session, two of the groups' three lanes, the transfer; no data.
  const sessions = windowLayout(SESSIONS, answer([item(0, 0), item(1, 1), item(1, 2, 5, 20), item(4, 4)]));
  assert.deepEqual(sessions.spec, { ...SESSIONS, lanes: 4, rows: [[0, "sessions"], [1, "groups"], [3, "transfers"]] });
  assert.deepEqual(sessions.rows, [[0, 0, 1], [1, 1, 2], [4, 3, 1]]);
  // Crowded: a row the answer counts in keeps its every lane.
  const crowded = windowLayout(SESSIONS, answer(null, [{ lane: 5, lanes: 3, counts: [1], marked: [0] }]));
  assert.deepEqual(crowded.spec, { ...SESSIONS, lanes: 3, rows: [[0, "data"]] });
  // Nothing in the window: the first row, one lane, where a note says why.
  assert.deepEqual(windowLayout(SESSIONS, answer([])).spec, { ...SESSIONS, lanes: 1, rows: [[0, "sessions"]] });
  // An answer comes in order of start, not of row: a span that opens on an earlier transfer's
  // acknowledge check, then the transfer and its request. The rows keep their order.
  const late = windowLayout(SWD, answer([item(2, 2, 0, 5), item(0, 0, 10, 60), item(1, 1, 10, 20)]));
  assert.deepEqual(late.spec, { ...SWD, lanes: 3, rows: [[0, "transfers"], [1, "parts"], [2, "after ack"]] });
  assert.deepEqual(late.rows, [[0, 0, 1], [1, 1, 1], [2, 2, 1]]);
});

test("a window's answer drawn on another window's layout: its items on the rows kept, past them as overflow, the rest left out", () => {
  const layout = windowLayout(SESSIONS, answer([item(0, 0), item(1, 1), item(1, 2, 5, 20), item(4, 4)]));
  // A zoom's answer: the transfer, the group on the groups' second lane, one on a third lane the
  // layout doesn't have, and a data item.
  const zoomed = laidOut(answer([item(4, 4), item(1, 2), item(1, 3), item(5, 5)]), layout);
  assert.deepEqual(
    zoomed.items!.map((i) => [i.row, i.lane]),
    [
      [3, 3],
      [1, 2],
      [1, null],
    ],
  );
  const counted = laidOut(answer(null, [{ lane: 1, lanes: 3, counts: [1], marked: [0] }, { lane: 5, lanes: 3, counts: [1], marked: [0] }]), layout);
  assert.deepEqual(
    counted.density!.rows.map((r) => [r.lane, r.lanes]),
    [[1, 2]],
  );
});
