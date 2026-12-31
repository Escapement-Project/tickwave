// A zoomed-out track's band: each column where items start is filled at the opacity its rate of
// starts gives on the channels' scale, the same at every count of columns. A track's names in a
// names column narrower than they are: neither runs into the other. And a track laid out from one
// window, as an inset lays out its track: only the rows that window holds. And a view moved on from
// the windows answered: it draws what a fresh one would.

import { after, test } from "node:test";
import assert from "node:assert/strict";
import { boxAt, drawTracks, HIT_PX, laidOut, LANE_PX, PALE, stacked, stoppedAt, trackGutter, windowLayout, type Box, type DrawTracks, type TrackRow, type TrackSpec } from "../src/render/decoded.ts";
import { squeezeFor } from "../src/render/fit.ts";
import type { DensityRow, ItemAnswer, LaneAnswer } from "../src/decode/protocol.ts";
import type { Palette } from "../src/palette.ts";
import { canvases, painted, stripOf, type Strip } from "./sheet-stub.ts";

canvases({ after });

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

/** A 2D context that keeps its fills, texts and strips, its state saved and restored as a canvas's is. */
function recorder(): { ctx: CanvasRenderingContext2D; fills: Fill[]; texts: Text[]; strips: Strip[] } {
  const fills: Fill[] = [];
  const texts: Text[] = [];
  const strips: Strip[] = [];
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
      if (key === "drawImage") return (...args: unknown[]) => strips.push(stripOf(args));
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
  return { ctx, fills, texts, strips };
}

const palette = { ink: "#111", ink2: "#555", hair: "#999", rule: "#ccc", page: "#fff", wash: "#eee", attention: "#a00", fault: "#c01", faultFill: "#e02", trace: "#111", night: false } as unknown as Palette;

/** The one analysis's track, its rows under each other as an inset has them. */
const tracked = (spec: TrackSpec): TrackRow => ({ analysis: 0, spec, places: stacked(spec, 0), listed: false });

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
  const row = tracked({ id: "swd", label: "SWD", lanes, bits: parts ? [["bits", rows.map((r) => r.lane)]] : [], rows: [], spans: rows.flatMap((r) => (r.lanes > 1 ? [[r.lane, r.lanes] as const] : [])), roles: [] });
  const lane: LaneAnswer = {
    analysis: 0,
    settled: null,
    lost: [],
    stopped: null,
    provisional,
    deriving: false,
    skipped: false,
    waits: null,
    density: { rows },
  };
  const d: DrawTracks = {
    ctx,
    palette,
    rows: [row],
    answers: [{ lane, columns: { x0: 0, per, count } }],
    plotLeft: 0,
    plotRight: count,
    dpr: 1,
    view: { start: 0, end: count * per },
    timebase: { num: 1_000_000_000, den: 1 },
    xAt: (t) => t / per,
    measure: () => 0,
    font: () => "",
    labelPx: 12,
    openMark: true,
    roleColour: () => null,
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

/** A name as it is drawn: its text, whole or cut, its left and right, and the share of its width
 * fillText squeezed it to. */
interface Drawn {
  readonly text: string;
  readonly at: readonly [number, number];
  readonly squeeze: number;
}

/** How each name of a track called `label`, its first lane's row `row` and another's `second`, is
 * drawn in a names column ending at `plotLeft`, by the name; a name left off is missing. */
function names(label: string, row: string, second: string, plotLeft: number): Map<string, Drawn> {
  const { ctx, texts } = recorder();
  const spec = { id: "a", label, lanes: 2, bits: [], rows: [[0, row], [1, second]] as const, spans: [], roles: [] };
  const d: DrawTracks = {
    ctx,
    palette,
    rows: [tracked(spec)],
    answers: [null],
    plotLeft,
    plotRight: plotLeft + 200,
    dpr: 1,
    view: { start: 0, end: 1000 },
    timebase: { num: 1_000_000_000, den: 1 },
    xAt: (t) => plotLeft + t / 5,
    measure,
    font: () => "",
    labelPx: 12,
    openMark: true,
    roleColour: () => null,
    selected: null,
  };
  drawTracks(d);
  const out = new Map<string, Drawn>();
  for (const t of texts) {
    const w = Math.min(measure(t.text), t.maxWidth ?? Infinity);
    // The track's name is drawn on the left, its rows' names on the right.
    const of = [label, row, second].find(
      (n) => (t.align === "right") === (n !== label) && (t.text === n || (t.text.endsWith("…") && n.startsWith(t.text.slice(0, -1)))),
    );
    if (of !== undefined) out.set(of, { text: t.text, at: t.align === "right" ? [t.x - w, t.x] : [t.x, t.x + w], squeeze: w / measure(t.text) });
  }
  return out;
}

test("a wire analysis's bits row is named in the names column, in a lane of its own", () => {
  const { ctx, texts } = recorder();
  const spec: TrackSpec = { id: "swd", label: "SWD", lanes: 1, bits: [["bits", [0]]], rows: [[0, "t"]], spans: [], roles: [] };
  drawTracks({
    ctx,
    palette,
    rows: [tracked(spec)],
    answers: [null],
    plotLeft: 200,
    plotRight: 400,
    dpr: 1,
    view: { start: 0, end: 1000 },
    timebase: { num: 1_000_000_000, den: 1 },
    xAt: (t) => 200 + t / 5,
    measure,
    font: () => "",
    labelPx: 12,
    openMark: true,
    roleColour: () => null,
    selected: null,
  });
  assert.deepEqual(texts.filter((t) => t.align === "right").map((t) => t.text), ["t", "bits"]);
  // Under the track's name, so the names column needs no room for it beside the name.
  assert.equal(trackGutter(spec, measure), measure("SWD") + measure("t") + 12);
});

test("two lines' words at once draw their bits a row each, and a track cut to one line's rows keeps that line's bits row", () => {
  const spec: TrackSpec = { id: "spi", label: "SPI", lanes: 3, bits: [["MOSI bits", [1]], ["MISO bits", [2]]], rows: [[0, "transactions"], [1, "MOSI"], [2, "MISO"]], spans: [], roles: [] };
  const word = (row: number, value: string): ItemAnswer => ({ ...item(row, row, 0, 100), parts: [{ start: 0, end: 100, role: null, texts: ["", "", ""], elements: [[0, 100, value]] }] });
  const at = (lane: LaneAnswer, xAt: (t: number) => number) => {
    const { ctx, fills } = recorder();
    const said: [string, number][] = [];
    ctx.fillText = (text, _x, y) => { said.push([text, Math.floor(y / LANE_PX)]); };
    drawTracks({
      ctx, palette, rows: [tracked(spec)],
      answers: [{ lane, columns: { x0: 0, per: 1, count: 2 } }],
      plotLeft: 200, plotRight: 300, dpr: 1, view: { start: 0, end: 100 },
      timebase: { num: 1_000_000_000, den: 1 }, xAt: (t) => 200 + xAt(t), measure,
      font: () => "", labelPx: 12, openMark: true, roleColour: () => null, selected: null,
    });
    return { said, bands: fills.filter((f) => f.style === palette.ink).map((f) => [f.x - 200, Math.floor(f.y / LANE_PX)]) };
  };
  const { said } = at(answer([item(0, 0, 0, 100), word(1, "5A"), word(2, "C")]), (t) => t);
  for (const each of [["MOSI bits", 3], ["MISO bits", 4], ["5A", 3], ["C", 4]] as const) assert.ok(said.some((s) => s[0] === each[0] && s[1] === each[1]), `${each}: ${JSON.stringify(said)}`);
  // Zoomed out, a bits row counts the items of its own rows alone, so none of the transactions.
  const rows = [[1, 0], [1, 0], [0, 1]].map((counts, lane) => ({ lane, lanes: 1, counts, marked: [0, 0] }));
  assert.deepEqual(at(answer(null, rows), (t) => t * 50).bands, [[0, 0], [0, 1], [50, 2], [0, 3], [50, 4]]);
  const cut = (items: ItemAnswer[]) => windowLayout(spec, answer(items)).spec.bits;
  assert.deepEqual(cut([item(0, 0), item(2, 2)]), [["MISO bits", [1]]]);
  assert.deepEqual(cut([item(0, 0)]), [["MOSI bits", []]], "no word: a row for the bits all the same");
});

test("an item's bits are outlined as its box is, as zoomed out both rows are filled in the same ink", () => {
  const spec: TrackSpec = { id: "swd", label: "", lanes: 1, bits: [["bits", [0]]], rows: [], spans: [], roles: [] };
  const word: ItemAnswer = { ...item(0, 0, 10, 90), parts: [{ start: 10, end: 90, role: null, texts: ["", "", ""], elements: null }] };
  const { ctx, strips } = recorder();
  drawTracks({
    ctx, palette, rows: [tracked(spec)],
    answers: [{ lane: answer([word]), columns: { x0: 0, per: 1, count: 100 } }],
    plotLeft: 0, plotRight: 100, dpr: 1, view: { start: 0, end: 100 },
    timebase: { num: 1_000_000_000, den: 1 }, xAt: (t) => t, measure,
    font: () => "", labelPx: 12, openMark: true, roleColour: () => null, selected: null,
  });
  const picture = painted(strips, 2 * LANE_PX);
  assert.ok(picture.slice(0, LANE_PX).some((line) => line !== ""), "the box is drawn");
  assert.deepEqual(picture.slice(LANE_PX), picture.slice(0, LANE_PX));
});

/** The boxes and the words of `items`, all of one row `height` px high, drawn as a view's row draws
 * them, or an inset's: a tick a pixel, every character 7 px. */
function inRow(items: ItemAnswer[], listed: boolean, height = 40): { boxes: Box[]; texts: [string, number][] } {
  const { ctx, texts } = recorder();
  const spec: TrackSpec = { id: "swd", label: "", lanes: 2, bits: [], rows: [], spans: [[0, 2]], roles: [] };
  const boxes = drawTracks({
    ctx, palette, rows: [{ analysis: 0, spec, places: listed ? [{ lane: 0, lanes: 2, bits: null, top: 100, height }] : stacked(spec, 100), listed }],
    answers: [{ lane: answer(items), columns: { x0: 0, per: 1, count: 400 } }],
    plotLeft: 0, plotRight: 400, dpr: 1, view: { start: 0, end: 400 },
    timebase: { num: 1_000_000_000, den: 1 }, xAt: (t) => t, measure,
    font: () => "", labelPx: 12, openMark: true, roleColour: () => null, selected: null,
  });
  return { boxes, texts: texts.map((t) => [t.text, t.x]) };
}

test("a view's row gives its whole height to an item alone, and shares it between those that overlap", () => {
  const { boxes } = inRow([item(0, 0, 0, 50), item(0, 1, 40, 90), item(0, 0, 80, 120), item(0, 0, 200, 250)], true);
  const spans = boxes.map((b) => [b.y0, b.y1]);
  // The third overlaps the second alone, and still keeps to its lane: the three share one height.
  assert.deepEqual([spans[0], spans[2]], [spans[0], spans[0]]);
  assert.ok(spans[0][1] <= spans[1][0] && spans[0][0] >= 100 && spans[1][1] <= 140, `the first two apart, inside the row: ${JSON.stringify(spans)}`);
  assert.deepEqual([spans[3][0] + spans[3][1], spans[3][1] - spans[3][0]], [240, 22], "the last alone, in the row's middle");
});

test("items that overlap each keep their words in a row high enough for both, and in a lower one neither's run into its outline", () => {
  const items = [{ ...item(0, 0, 0, 90), labels: ["one"] }, { ...item(0, 1, 60, 190), labels: ["two"] }];
  assert.deepEqual(inRow(items, true).texts.map(([text]) => text), ["one", "two"]);
  assert.deepEqual(inRow(items, true, 32).texts, []);
  assert.deepEqual(inRow(items.slice(0, 1), true, 32).texts.map(([text]) => text), ["one"]);
});

test("a box too narrow for its words has them beside it where nothing begins before they end, and an inset's has none there", () => {
  const says = (start: number, end: number, ...labels: string[]): ItemAnswer => ({ ...item(0, 0, start, end), labels });
  // "Read 0x48" takes 63 px, "0x48" 28.
  const items = [says(10, 14, "Read 0x48", "0x48"), says(60, 64, "Read 0x48", "0x48"), says(80, 84, "Read 0x48", "0x48"), says(200, 280, "Read 0x48")];
  assert.deepEqual(inRow(items, true).texts, [["0x48", 17], ["Read 0x48", 87], ["Read 0x48", 203]]);
  assert.deepEqual(inRow(items, false).texts, [["Read 0x48", 203]]);
  // At the plot's right edge they would run past it.
  assert.deepEqual(inRow([says(380, 384, "Read 0x48")], true).texts, []);
});

test("a track's name and its first row's keep apart in a names column narrower than they are, the track's name shown wherever the column holds it", () => {
  const rounded = (d: Drawn | undefined) => d && { text: d.text, at: d.at.map((x) => Number(x.toFixed(2))), squeeze: Number(d.squeeze.toFixed(2)) };
  // "SWD sessions" is 84 px and "sessions" 56: with the 12 px between them and 14 of margin, they
  // want a column ending at 166. A plot that caps it at 126, as a 420 px inset's 30 % does: the
  // column runs from 6 to 120, so the name has 114 − 56 − 12 = 46 px. Whole it would squeeze to
  // 46/84, under SQUEEZE: cut to the eleven characters 46 px holds at that squeeze.
  const at = names("SWD sessions", "sessions", "groups", 126);
  assert.deepEqual([at.get("SWD sessions")?.text, at.get("SWD sessions")?.at], ["SWD sessio…", [6, 52]]);
  assert.deepEqual(at.get("sessions")?.at, [64, 120]);
  // Escapement's landing at a 288 px figure, and a view at 320: the 6 px "sessions" leaves can't
  // show the track's name, so the name takes the least room that does, six characters and the
  // ellipsis at SQUEEZE, 49 × 0.55 px, and "sessions" what is left, squeezed whole into it.
  const landing = names("SWD sessions", "sessions", "groups", 86);
  assert.deepEqual(rounded(landing.get("SWD sessions")), { text: "SWD se…", at: [6, 32.95], squeeze: 0.55 });
  assert.deepEqual(rounded(landing.get("sessions")), { text: "sessions", at: [44.95, 80], squeeze: 0.63 });
  // A row's name alone wider than the column squeezes to it; in the first lane it gives way to the
  // track's name, here to nothing, as a cut to fit it would show fewer than six characters.
  const narrow = names("SWD", "transfers", "groups", 50);
  assert.deepEqual(rounded(narrow.get("SWD")), { text: "SWD", at: [6, 15.45], squeeze: 0.45 });
  assert.equal(narrow.has("transfers"), false, "the first row's name gives way");
  assert.deepEqual(rounded(names("SWD", "groups", "transfers", 50).get("transfers")), { text: "transfers", at: [6, 44], squeeze: 0.6 });
  // Past SQUEEZE a row's name is cut too.
  assert.equal(names("SWD", "groups", "transfers", 44).get("transfers")?.text, "transfe…");
  // Every column from 40 px to past what the names want: the track's name drawn, each name drawn
  // squeezed no further than its share, whole or cut to six characters or more, inside the column;
  // the track's name ends NAME_GAP short of its first row's.
  for (const [label, row] of [["SWD sessions", "sessions"], ["SWD", "transfers"]]) {
    for (let plotLeft = 40; plotLeft <= 200; plotLeft++) {
      const at = names(label, row, "groups", plotLeft);
      assert.ok(at.has(label), `${label} drawn at ${plotLeft}`);
      for (const [n, drawn] of at) {
        assert.ok(drawn.squeeze >= squeezeFor(n) - 1e-9, `${n} squeezed to ${drawn.squeeze} at ${plotLeft}`);
        assert.ok(drawn.text === n || drawn.text.length >= 7, `${n} cut to ${drawn.text} at ${plotLeft}`);
        assert.ok(drawn.at[0] >= 6 && drawn.at[1] <= plotLeft - 6 + 1e-9, `${n} in the column at ${plotLeft}`);
      }
      const name = at.get(label);
      const first = at.get(row);
      if (name && first) assert.ok(name.at[1] + 12 <= first.at[0] + 1e-9, `${label} clear of ${row} at ${plotLeft}: ${name.at}, ${first.at}`);
    }
  }
  // Where the column holds them, the name is drawn whole.
  assert.deepEqual(names("SWD sessions", "sessions", "groups", 166).get("SWD sessions"), { text: "SWD sessions", at: [6, 90], squeeze: 1 });
});

/** SWD's track: one lane a row, and its bits row. */
const SWD: TrackSpec = { id: "swd", label: "SWD", lanes: 4, bits: [["bits", [0, 1, 2, 3]]], rows: [[0, "transfers"], [1, "parts"], [2, "after ack"], [3, "errors"]], spans: [], roles: [] };
/** SWD's sessions: groups and data three lanes each. */
const SESSIONS: TrackSpec = { id: "sessions", label: "SWD sessions", lanes: 8, bits: [], rows: [[0, "sessions"], [1, "groups"], [4, "transfers"], [5, "data"]], spans: [[1, 3], [5, 3]], roles: [] };

/** An item of row `row` (its first lane) on lane `lane`, from `start` to `end`. */
const item = (row: number, lane: number | null, start = 0, end = 10): ItemAnswer => ({
  key: { anchor: start, kind: row, disc: 0 },
  start,
  end,
  open: false,
  cut: null,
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
  stopped: null,
  provisional: false,
  deriving: false,
  skipped: false,
  waits: null,
  ...(items && { items }),
  ...(rows && { density: { rows } }),
});

test("an unknown end breaks the visible right border and marks it only where there is room", () => {
  for (const [open, provisional, start, cut, end, openMark] of [
    [true, false, 0, null, 150, true],
    [true, false, 98, null, 150, true],
    [false, false, 0, null, 150, true],
    [true, true, 0, null, 150, true],
    [false, false, 0, "gap", 100, true],
    [false, false, 0, "recording-end", 150, true],
    // An inset's: the break alone, and a slash where the recording doesn't show the end.
    [true, false, 0, null, 150, false],
    [false, false, 0, "gap", 100, false],
  ] as const) {
    const { ctx, texts } = recorder();
    const lines: number[][] = [];
    ctx.lineTo = (x, y) => { lines.push([x, y]); };
    const lane = { ...answer([{ ...item(0, 0, start, end), open, cut, labels: ["state"] }]), provisional };
    const boxes = drawTracks({
      ctx, palette, rows: [tracked(SESSIONS)],
      answers: [{ lane, columns: { x0: 0, per: 1, count: 100 } }],
      plotLeft: 0, plotRight: 100, dpr: 1, view: { start: 0, end: 100 },
      timebase: { num: 1_000_000_000, den: 1 }, xAt: (t) => t, measure,
      font: () => "", labelPx: 12, openMark, roleColour: () => null, selected: null,
    });
    assert.equal(boxes.length, 1);
    const mark = texts.find((t) => t.text === "?");
    assert.equal(!!mark, openMark && open && !provisional && start === 0);
    if (mark) assert.ok(mark.x > 85 && mark.x < 100);
    if (!start) assert.equal(texts.find((t) => t.text === "state")?.x, 3);
    const slash = cut !== null && end <= 100;
    assert.equal(texts.some((t) => t.text === "/"), slash);
    assert.equal(lines.some(([x]) => x === 99.5), slash || (open && !provisional));
  }
});

/** An I2C decoder's rows in a view: its transfers in one 28 px high, and its errors in one under it
 * where `open`. */
const I2C: TrackSpec = { id: "bus", label: "I2C", lanes: 3, bits: [], rows: [[0, "transfers"], [1, "bytes"], [2, "errors"]], spans: [], roles: [] };
function viewed(items: ItemAnswer[], { open = false, listed = true, count = 100 } = {}) {
  const { ctx, strips } = recorder();
  const places = [[0, 0], [2, 28]].slice(0, open ? 2 : 1).map(([lane, top]) => ({ lane, lanes: 1, bits: null, top, height: 28 }));
  const colours: string[] = [];
  const fillText = ctx.fillText;
  ctx.fillText = (...a) => (colours.push(`${a[0]}: ${ctx.fillStyle}`), fillText(...a));
  const boxes = drawTracks({
    ctx, palette, rows: [{ analysis: 0, spec: I2C, places, listed }],
    answers: [{ lane: answer(items), columns: { x0: 0, per: 1, count } }],
    plotLeft: 0, plotRight: count, dpr: 1, view: { start: 0, end: count },
    timebase: { num: 1_000_000_000, den: 1 }, xAt: (t) => t, measure,
    font: () => "", labelPx: 12, openMark: true, roleColour: () => null, selected: null,
  });
  /** The rows of the plot in which column `x` is in the fault colour. */
  const faulty = (x: number) =>
    painted(strips, 56).flatMap((row, y) => {
      const runs = row.split(", ").flatMap((r) => r.match(/^(\d+) (\d+): 238 0 34$/)?.slice(1).map(Number) ?? []);
      return runs.some((from, i) => i % 2 === 0 && from <= x && x < runs[i + 1]) ? [y] : [];
    });
  return { boxes, texts: colours, faulty };
}
const NO_ANSWER = { both: "Write 0x48: No answer", error: ["No answer", "NACK"], apart: false };
const ERROR = (apart: boolean) => ({ both: null, error: [], apart });

test("an item something went wrong with has the fault colour along its foot and in its words, the fullest of both's that fit", () => {
  const transfer = (end: number) => ({ ...item(0, 0, 0, end), labels: ["Write 0x48", "W 48"], wrong: NO_ANSWER });
  // A character takes 7 px, and a box keeps 3 at each side.
  for (const [end, said] of [[160, "Write 0x48: No answer"], [152, "No answer"], [50, "NACK"]] as const) {
    const { texts, faulty } = viewed([transfer(end), item(0, 0, end, 200)], { count: 200 });
    assert.deepEqual(texts, [`${said}: #c01`]);
    assert.deepEqual(faulty(10), [21, 22, 23], "the box is 22 px high and lies 3 px down");
    assert.deepEqual(faulty(180), [], "nothing went wrong with the next");
  }
  // Its words go where its own do, beside a box too narrow, which is all in the fault colour.
  const thin = viewed([transfer(3), item(0, 0, 90, 100)]);
  assert.deepEqual(thin.texts, ["No answer: #c01"]);
  assert.equal(thin.faulty(1).length, 22);
  // An inset draws it as it does any other.
  const inset = viewed([transfer(140)], { listed: false, count: 140 });
  assert.deepEqual([inset.texts, inset.faulty(10)], [["Write 0x48: #111"], []]);
});

test("an error that happened to nothing in the decoder's row is an item there, or marks its foot under what is there", () => {
  const held = { ...item(2, 2, 10, 40), labels: ["Held"], wrong: ERROR(true) };
  const alone = viewed([held]);
  assert.deepEqual(alone.texts, ["Held: #c01"]);
  assert.deepEqual(alone.boxes.map((b) => [b.key, b.x0, b.x1, b.y0]), [[held.key, 10, 40, 3]]);
  // With the errors' row open it is in both.
  assert.deepEqual(viewed([held], { open: true }).boxes.map((b) => b.y0), [31, 3]);
  const transfer = { ...item(0, 0, 0, 35), labels: ["R 48"] };
  const over = viewed([transfer, held]);
  assert.deepEqual(over.texts, ["R 48: #111"]);
  assert.deepEqual([over.faulty(5), over.faulty(15), over.faulty(38)], [[], [21, 22, 23], [21, 22, 23]]);
  assert.deepEqual([boxAt(over.boxes, 20, 22)?.key, boxAt(over.boxes, 20, 10)?.key], [held.key, transfer.key]);
  // One that an item of the row tells of is in its own row alone.
  assert.deepEqual(viewed([{ ...held, wrong: ERROR(false) }]).boxes, []);
});

test("a decoder's row that only counts its items has a mark at its foot at each error the capture's search found", () => {
  const counts = (lanes: number[]) => answer(null, lanes.map((lane) => ({ lane, lanes: 1, counts: [1, 0], marked: [0, 0] })));
  const marks = (lane: LaneAnswer, listed = true): number[][] => {
    const { ctx, fills } = recorder();
    drawTracks({
      ctx, palette, rows: [{ analysis: 0, spec: I2C, places: [{ lane: 0, lanes: 1, bits: null, top: 0, height: 28 }], listed }],
      answers: [{ lane, columns: { x0: 0, per: 50, count: 2 } }], errors: [[-40, 10, 10.2, 60, 400]],
      plotLeft: 0, plotRight: 100, dpr: 1, view: { start: 0, end: 100 }, timebase: { num: 1_000_000_000, den: 1 },
      xAt: (t) => t, measure, font: () => "", labelPx: 12, openMark: true, roleColour: () => null, selected: null,
    });
    return fills.filter((f) => f.style === palette.faultFill).map((f) => [f.x, f.y, f.w, f.h]);
  };
  assert.deepEqual(marks(counts([0])), [[9, 24, 3, 4], [59, 24, 3, 4]]);
  // Where it draws its items, they say so themselves, and an inset has no such row.
  assert.deepEqual(marks(counts([2])), []);
  assert.deepEqual(marks(counts([0]), false), []);
});

test("a track laid out from a window keeps only the rows it holds an item in, each as many lanes high as its items take", () => {
  // An SWD request's window: its transfer and the request, none after the acknowledge, no error.
  const swd = windowLayout(SWD, answer([item(0, 0), item(1, 1)]));
  assert.deepEqual(swd.spec, { ...SWD, lanes: 2, bits: [["bits", [0, 1]]], rows: [[0, "transfers"], [1, "parts"]] });
  // A session's transfer: the session, two of the groups' three lanes, the transfer; no data.
  const sessions = windowLayout(SESSIONS, answer([item(0, 0), item(1, 1), item(1, 2, 5, 20), item(4, 4)]));
  assert.deepEqual(sessions.spec, { ...SESSIONS, lanes: 4, rows: [[0, "sessions"], [1, "groups"], [3, "transfers"]], spans: [[1, 2]] });
  assert.deepEqual(sessions.rows, [[0, 0, 1], [1, 1, 2], [4, 3, 1]]);
  // Crowded: a row the answer counts in keeps its every lane.
  const crowded = windowLayout(SESSIONS, answer(null, [{ lane: 5, lanes: 3, counts: [1], marked: [0] }]));
  assert.deepEqual(crowded.spec, { ...SESSIONS, lanes: 3, rows: [[0, "data"]], spans: [[0, 3]] });
  // Nothing in the window: the first row, one lane, where a note says why.
  assert.deepEqual(windowLayout(SESSIONS, answer([])).spec, { ...SESSIONS, lanes: 1, rows: [[0, "sessions"]], spans: [] });
  // An answer comes in order of start, not of row: a span that opens on an earlier transfer's
  // acknowledge check, then the transfer and its request. The rows keep their order.
  const late = windowLayout(SWD, answer([item(2, 2, 0, 5), item(0, 0, 10, 60), item(1, 1, 10, 20)]));
  assert.deepEqual(late.spec, { ...SWD, lanes: 3, bits: [["bits", [0, 1, 2]]], rows: [[0, "transfers"], [1, "parts"], [2, "after ack"]] });
  assert.deepEqual(late.rows, [[0, 0, 1], [1, 1, 1], [2, 2, 1]]);
});

test("a row of more than one lane is bracketed beside the plot down its lanes, named or not; a row of one lane is not", () => {
  const bracket = (spec: TrackSpec) => {
    const { ctx, fills } = recorder();
    drawTracks({
      ctx,
      palette,
      rows: [tracked(spec)],
      answers: [null],
      plotLeft: 200,
      plotRight: 400,
      dpr: 1,
      view: { start: 0, end: 1000 },
      timebase: { num: 1_000_000_000, den: 1 },
      xAt: (t) => 200 + t / 5,
      measure,
      font: () => "",
      labelPx: 12,
      openMark: true,
      roleColour: () => null,
      selected: null,
    });
    return fills.filter((f) => f.x === 196).map((f) => [f.y, f.w, f.h, f.style]);
  };
  // The groups on lanes 1 to 3, 24 to 96 px, and the data on 5 to 7, 120 to 192: each a rule 3 px
  // in from its lanes' ends, and a 3 px foot toward the plot at each end.
  assert.deepEqual(bracket(SESSIONS), [
    [27, 1, 66, palette.ink2],
    [27, 3, 1, palette.ink2],
    [92, 3, 1, palette.ink2],
    [123, 1, 66, palette.ink2],
    [123, 3, 1, palette.ink2],
    [188, 3, 1, palette.ink2],
  ]);
  // ADIv5's one row, unnamed, on two lanes.
  assert.deepEqual(bracket({ id: "adiv5", label: "ADIv5", lanes: 2, bits: [], rows: [], spans: [[0, 2]], roles: [] }), [
    [3, 1, 42, palette.ink2],
    [3, 3, 1, palette.ink2],
    [44, 3, 1, palette.ink2],
  ]);
  assert.deepEqual(bracket(SWD), []);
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

test("a crowded track draws its summary rows' items as boxes beside its other rows' counts, and ticks the selection only where it draws no box for it", () => {
  // The sessions' track over 0..100 in four columns of 25: the session and two groups as items,
  // the transfers' row counted in the middle two columns.
  const lane = answer([item(0, 0, 10, 60), item(1, 1, 10, 30), item(1, 1, 35, 60)], [{ lane: 4, lanes: 1, counts: [0, 3, 3, 0], marked: [0, 0, 0, 0] }]);
  const draw = (selected: DrawTracks["selected"]) => {
    const { ctx, fills } = recorder();
    const d: DrawTracks = {
      ctx,
      palette,
      rows: [tracked(SESSIONS)],
      answers: [{ lane, columns: { x0: 0, per: 25, count: 4 } }],
      plotLeft: 0,
      plotRight: 100,
      dpr: 1,
      view: { start: 0, end: 100 },
      timebase: { num: 1_000_000_000, den: 1 },
      xAt: (t) => t,
      measure: () => 0,
      font: () => "",
      labelPx: 12,
      openMark: true,
      roleColour: () => null,
      selected,
    };
    const boxes = drawTracks(d);
    const inked = fills.filter((f) => f.style === palette.ink);
    return {
      boxes: boxes.map((b) => [b.key.kind, b.x0, b.x1]),
      bands: inked.filter((f) => f.y === 4 * LANE_PX + 3).map((f) => f.x),
      ticks: inked.filter((f) => f.w === 2 && f.h === LANE_PX).map((f) => f.x),
    };
  };
  const session = draw({ analysis: 0, key: lane.items![0].key, start: 10 });
  assert.deepEqual(session.boxes, [
    [0, 10, 60],
    [1, 10, 30],
    [1, 35, 60],
  ]);
  assert.deepEqual(session.bands, [25, 50]);
  assert.deepEqual(session.ticks, [], "the session outlined, not ticked");
  // A transfer selected, which the track counts: ticked at its start.
  assert.deepEqual(draw({ analysis: 0, key: { anchor: 40, kind: 4, disc: 0 }, start: 40 }).ticks, [39]);
});

test("a box a pixel wide is found a few pixels beside it; a box under the pointer wins over a nearer one beside it; nothing past HIT_PX", () => {
  const box = (x0: number, x1: number, y0 = 0, y1 = 24) => ({ x0, x1, y0, y1 }) as unknown as Box;
  const thin = box(100, 101);
  const wide = box(110, 200);
  assert.equal(boxAt([thin, wide], 102.5, 10), thin);
  assert.equal(boxAt([thin, wide], 98, 10), thin);
  assert.equal(boxAt([thin, wide], 101 + HIT_PX + 0.5, 10), null);
  assert.equal(boxAt([thin, wide], 109, 10), wide);
  // Over the wide box, the thin one 2 px away is not taken.
  assert.equal(boxAt([box(110, 111), wide], 112, 10), wide);
  // Another row's box is not found from this one.
  assert.equal(boxAt([box(100, 101, 30, 54)], 102, 10), null);
});

/** The fills over every row of a track, by x and width: the hatch's own wash and the lost wash. */
function washes(lane: Partial<LaneAnswer>): { hatched: number[][]; lost: number[][] } {
  const { ctx, fills } = recorder();
  const height = SESSIONS.lanes * LANE_PX;
  drawTracks({
    ctx, palette, rows: [tracked(SESSIONS)],
    answers: [{ lane: { ...answer([item(0, 0, 0, 20)]), ...lane }, columns: { x0: 0, per: 1, count: 100 } }],
    plotLeft: 0, plotRight: 100, dpr: 1, view: { start: 0, end: 100 }, timebase: { num: 1_000_000_000, den: 1 },
    xAt: (t) => t, measure: () => 0, font: () => "", labelPx: 12, openMark: true, roleColour: () => null, selected: null,
  });
  const over = (style: string) => {
    const heights = new Map<string, number>();
    for (const f of fills) if (f.style === style) heights.set(`${f.x} ${f.w}`, (heights.get(`${f.x} ${f.w}`) ?? 0) + f.h);
    return [...heights].flatMap(([at, h]) => (h === height ? [at.split(" ").map(Number)] : []));
  };
  return { hatched: over(palette.ink2), lost: over(palette.wash) };
}

test("a track is shaded as over lost input from where its decoder stopped, and hatched no further", () => {
  const stopped = (at: number) => ({ at, said: "SWD stopped" });
  assert.deepEqual(washes({}), { hatched: [], lost: [] });
  assert.deepEqual(washes({ settled: 60 }), { hatched: [[60, 40]], lost: [] }, "still to come");
  assert.deepEqual(washes({ settled: 60, stopped: stopped(60) }), { hatched: [], lost: [[60, 40]] });
  // An answer that reaches less far than the stop, as where a pan shows more than it.
  assert.deepEqual(washes({ settled: 30, stopped: stopped(60) }), { hatched: [[30, 30]], lost: [[60, 40]] });
  assert.deepEqual(washes({ stopped: stopped(-50), settled: -50 }), { hatched: [], lost: [[0, 100]] }, "before the window");
  assert.deepEqual(washes({ stopped: stopped(150) }), { hatched: [], lost: [] }, "past it");
});

test("a tip says why past where a decoder stopped, and nowhere else", () => {
  const at = (lane: Partial<LaneAnswer>, x: number) => stoppedAt({ lane: { ...answer([]), ...lane }, columns: { x0: 0, per: 2, count: 50 } }, x, (t) => t / 2);
  const lane = { stopped: { at: 60, said: "SWD stopped at 60 ns\nan end before its start" } };
  assert.deepEqual([29, 30, 45].map((x) => at(lane, x)), [null, lane.stopped.said, lane.stopped.said]);
  assert.equal(at({}, 45), null);
  assert.equal(stoppedAt(null, 45, (t) => t), null);
});

/** A UART's rows in a view: its bytes in one 28 px high. */
const UART: TrackSpec = { id: "tx", label: "UART", lanes: 3, bits: [], rows: [[0, "rate"], [1, "bytes"], [2, "errors"]], spans: [], roles: [], lead: 1 };
/** The bytes of `lines` from tick 0, `long` ticks each and one after the other, but for `silences`,
 * ticks before the byte of that place, with the lines as the decode answers them; `more` of a byte. */
function said(lines: string[], long: number, silences: Record<number, number> = {}, more: Record<number, Partial<ItemAnswer>> = {}): LaneAnswer {
  let [at, n] = [0, 0];
  const items: ItemAnswer[] = [];
  const stretches = lines.map((text) => {
    const of = [...text].map((c) => {
      const start = at + (silences[n] ?? 0);
      at = start + long;
      const byte = { ...item(1, 1, start, at), labels: [`0x${c.charCodeAt(0).toString(16)} '${c}'`, c], ...more[n++] };
      items.push(byte);
      return byte;
    });
    return { first: of[0].key, last: of.at(-1)!.key, text, ends: of.map((b) => b.end) };
  });
  return { ...answer(items), said: [{ row: 1, widest: long, stretches }] };
}
/** What a draw of `lane` over `view` says, where it draws a box and which bytes the pointer finds, and
 * where the boxes it draws with no right side end; a tick a pixel; a W takes 12 px, any other
 * character 5. */
function saidIn(lane: LaneAnswer, view = { start: 0, end: 400 }, selected: number | null = null, kept: DrawTracks["kept"] = null) {
  const { ctx, texts, strips } = recorder();
  const open = new Set<number>();
  ctx.moveTo = (x) => void open.add(x);
  const wide = (text: string) => [...text].reduce((w, c) => w + (c === "W" ? 12 : 5), 0);
  const boxes = drawTracks({
    ctx, palette, rows: [{ analysis: 0, spec: UART, places: [{ lane: 1, lanes: 1, bits: null, top: 0, height: 28 }], listed: true }],
    answers: [{ lane, columns: { x0: view.start, per: 1, count: view.end - view.start } }], kept,
    plotLeft: 0, plotRight: view.end - view.start, dpr: 1, view, timebase: { num: 1_000_000_000, den: 1 },
    xAt: (t) => t - view.start, measure: wide, font: () => "", labelPx: 12, openMark: true, roleColour: () => null,
    selected: selected === null ? null : { analysis: 0, key: lane.items![selected].key, start: 0 },
  });
  /** The runs of one colour along row `y` of the picture. */
  const along = (y: number) => painted(strips, 28)[y].split(", ").map((run) => run.replace(/^(\d+) (\d+): .*$/, (_, from, to) => `${from} ${to}`) + run.slice(run.indexOf(":")));
  return { texts: texts.map((t) => [t.text, t.x] as const), boxes, along, open: [...open] };
}
const [INK2, FAULT] = ["85 85 85", "238 0 34"];

test("a row of bytes says its lines where a W has no room in a byte, whatever the bytes in sight hold", () => {
  // Between 3 px of padding at each side: 12 px in 18.
  const wide = said(["hi", "yo"], 18);
  assert.deepEqual(saidIn(wide).texts, [["h", 3], ["i", 21], ["y", 39], ["o", 57]]);
  const lines = saidIn(said(["hi", "yo"], 17));
  assert.deepEqual(lines.texts, [["hi", 3], ["yo", 37]]);
  // A box each, their sides 1 px of ink, with nothing between the bytes of one.
  assert.deepEqual(lines.along(14), [`0 1: ${INK2}`, `33 35: ${INK2}`, `67 68: ${INK2}`]);
  // Panned past a W, and back over letters that would fit.
  const mixed = said(["WiWilliam"], 17);
  for (const start of [0, 20, 40, 60]) assert.equal(saidIn(mixed, { start, end: start + 60 }).texts.length, 1, `from ${start}`);
});

test("a line begins with the first byte in sight and ends with the last, whatever window it was answered for", () => {
  const lane = said(["hello", "you"], 10);
  assert.deepEqual(saidIn(lane, { start: 10, end: 90 }).texts, [["ello", 3], ["you", 43]]);
  assert.deepEqual(saidIn(lane, { start: 19.5, end: 90 }).texts[0], ["ello", 3], "a byte that shows in part");
  assert.deepEqual(saidIn(lane, { start: 20, end: 70 }).texts, [["llo", 3], ["yo", 33]]);
});

test("a line longer than its box stands beside it where that has room for all of it, and is cut in it where not", () => {
  // Eleven characters take 55 px; the box is 33 px long, with 27 for words.
  assert.deepEqual(saidIn(said(["hello world"], 3)).texts, [["hello world", 36]]);
  assert.deepEqual(saidIn(said(["hello world", "x"], 3, { 11: 60 })).texts[0], ["hell\u2026", 3], "60 px are 1 too few");
  assert.deepEqual(saidIn(said(["hello world", "x"], 3, { 11: 61 })).texts[0], ["hello world", 36]);
  // At the plot's end there is nothing beside it, and in 15 px, 9 for words, no letter and an ellipsis.
  assert.deepEqual(saidIn(said(["hello"], 3), { start: 0, end: 15 }).texts, []);
});

test("in a line, each byte is found at its own place, and only what is said of it alone marks it", () => {
  const parity = { both: "0x6C 'l': Parity wrong", error: ["Parity wrong", "Parity"], apart: false };
  const lane = said(["hello"], 10, {}, { 1: { condition: true }, 2: { wrong: parity }, 3: { condition: true }, 4: { condition: true } });
  const { texts, boxes, along } = saidIn(lane);
  assert.deepEqual(texts, [["hello", 3]]);
  for (const [i, byte] of lane.items!.entries()) assert.equal(boxAt(boxes, 10 * i + 5, 14)?.key, byte.key);
  // The red foot over the third. In the attention ink the box's own top and foot over the second and
  // over the last two, as one, and no side of theirs through the words.
  assert.deepEqual(along(14), [`0 1: ${INK2}`, `49 50: ${INK2}`]);
  assert.deepEqual(along(22), [`0 1: ${INK2}`, `20 30: ${FAULT}`, `49 50: ${INK2}`]);
  const [top, foot] = [along(3), along(24)];
  assert.deepEqual([top, foot], Array(2).fill([`0 10: ${INK2}`, "10 20: 170 0 0", `20 30: ${INK2}`, "30 50: 170 0 0"]));
  // The selected one 2 px wide in ink.
  assert.deepEqual(saidIn(lane, undefined, 1).along(14).slice(0, 3), [`0 1: ${INK2}`, "10 12: 17 17 17", "18 20: 17 17 17"]);
});

test("a line has no end where its last byte has none, and says why", () => {
  const ends = (more: Partial<ItemAnswer>, view?: { start: number; end: number }, selected: number | null = null, long = 10) =>
    saidIn(said(["hello"], long, {}, { 4: more }), view, selected);
  const cut = ends({ condition: true, cut: "gap" });
  assert.deepEqual([cut.texts, cut.open], [[["/", 47], ["hello", 3]], [49.5]]);
  assert.deepEqual(cut.along(14), [""], "no side in the way of the gap in it");
  // With no end yet, in what the pass has decoded, and the selected one's outline over it alike.
  const open = ends({ open: true }, undefined, 4);
  assert.deepEqual([open.texts, open.open], [[["?", 47], ["hello", 3]], [49.5, 49]]);
  // The words have what the mark leaves of the box.
  assert.deepEqual(ends({ open: true }, { start: 0, end: 35 }, null, 7).texts, [["?", 32], ["hel\u2026", 3]]);
  // One cut short past the plot shows no end there.
  assert.deepEqual(ends({ cut: "gap" }, { start: 0, end: 45 }).open, []);
});

test("a line decoded ahead of the pass is one box, pale and dashed", () => {
  const { ctx, texts, strips } = recorder();
  const dashed: number[][] = [];
  const provisional = { ...said(["hello"], 10), provisional: true };
  ctx.rect = (...box) => void (ctx.globalAlpha === PALE && dashed.push(box));
  drawTracks({
    ctx, palette, rows: [tracked({ ...UART, lead: 1 })], answers: [{ lane: provisional, columns: { x0: 0, per: 1, count: 100 } }],
    plotLeft: 0, plotRight: 100, dpr: 1, view: { start: 0, end: 100 }, timebase: { num: 1_000_000_000, den: 1 }, xAt: (t) => t,
    measure: (text) => 5 * text.length, font: () => "", labelPx: 12, openMark: true, roleColour: () => null, selected: null,
  });
  assert.deepEqual(dashed, [[0.5, LANE_PX + 3.5, 49, LANE_PX - 7]]);
  assert.deepEqual([texts.filter((t) => t.text === "hello").length, strips.length], [1, 0]);
});

test("a line that runs on from one answer's window into another's is one, as a fresh answer's is", () => {
  const whole = said(["hi", "hello world", "yo"], 10, {}, { 4: { condition: true }, 8: { condition: true } });
  /** `whole` as it is answered for a window. */
  const over = (start: number, end: number): LaneAnswer => {
    const items = whole.items!.filter((i) => i.end > start && i.start < end);
    const stretches = whole.said![0].stretches.flatMap((s) => {
      const of = items.filter((i) => s.ends.includes(i.end));
      const text = [...s.text].filter((_, i) => of.some((b) => b.end === s.ends[i])).join("");
      return of.length > 0 ? [{ first: of[0].key, last: of.at(-1)!.key, text, ends: of.map((i) => i.end) }] : [];
    });
    return { ...whole, items, said: [{ ...whole.said![0], stretches }] };
  };
  const view = { start: 0, end: 160 };
  const fresh = saidIn(over(0, 160), view);
  const layers = [{ window: { start: 0, end: 75 }, answers: [{ lane: over(0, 75), columns: { x0: 0, per: 1, count: 75 } }] }];
  const both = saidIn(over(55, 200), view, null, { layers, under: { start: 55, end: 200 } });
  assert.deepEqual(both.texts, [["hi", 3], ["hello world", 23], ["yo", 133]]);
  for (const y of [3, 14]) assert.deepEqual(both.along(y), fresh.along(y));
});

test("an inset's track draws the lines on the row it keeps for them", () => {
  const lane = said(["hello"], 10);
  assert.deepEqual(laidOut(lane, windowLayout(UART, lane)).said, [{ ...lane.said![0], row: 0 }]);
});

/** Items of 8 ticks, one every 10, each with a part, that meet `[start, end)`, as the decode answers
 * a window. */
const meeting = (start: number, end: number): ItemAnswer[] =>
  Array.from({ length: 40 }, (_, i) => i * 10)
    .filter((at) => at < Math.ceil(end) && at + 8 >= Math.floor(start))
    .map((at) => ({
      cut: null, key: { anchor: at, kind: 0, disc: 0 }, start: at, end: at + 8, open: false, lane: at % 70 === 0 ? null : 0, row: 0, condition: false,
      labels: [`Read ${at}`], hover: "", parts: [{ start: at, end: at + 6, role: null, texts: [`${at}`, "", ""], elements: null }],
    }));

type Window = { start: number; end: number };

/** What a track draws over `view` from the answers for `windows`, the last first: its items' boxes,
 * everything it fills and writes, in no order, and the picture of its items' shapes. Those of `crowded` count their items instead. */
function pictured(view: Window, windows: Window[], crowded: Window[] = []): { boxes: string[]; shapes: string[]; picture: string[] } {
  const { ctx, fills, texts, strips } = recorder();
  const count = 100;
  const answered = windows.map((window) => {
    const lane: LaneAnswer = { analysis: 0, settled: null, lost: [], stopped: null, provisional: false, deriving: false, skipped: false, waits: null };
    return { window, answers: [{ lane: crowded.includes(window) ? { ...lane, density: { rows: [] } } : { ...lane, items: meeting(window.start, window.end) }, columns: { x0: window.start, per: (window.end - window.start) / count, count } }] };
  });
  const [last, ...layers] = answered;
  const spec: TrackSpec = { id: "swd", label: "", lanes: 1, bits: [["bits", [0]]], rows: [], spans: [], roles: [] };
  const boxes = drawTracks({
    ctx, palette, rows: [tracked(spec)],
    answers: last.answers, kept: layers.length > 0 ? { layers, under: last.window } : null,
    plotLeft: 0, plotRight: (view.end - view.start) * 4, dpr: 1, view, timebase: { num: 1_000_000_000, den: 1 },
    xAt: (t) => (t - view.start) * 4, measure: () => 1, font: () => "", labelPx: 12, openMark: true, roleColour: () => null, selected: null,
  });
  return {
    boxes: boxes.map((b) => `${b.key.anchor}: ${b.x0} to ${b.x1}`).sort(),
    shapes: [...fills.map((f) => JSON.stringify(f)), ...texts.map((t) => JSON.stringify(t))].sort(),
    picture: painted(strips, 2 * LANE_PX),
  };
}

test("a view between the windows answered draws what a fresh view of its own window does, each item once, and nothing of those off it", () => {
  const windows = [150, 130, 115, 100].map((start) => ({ start, end: start + 100 }));
  // Back over the windows a pan passed, a whole tick and a part of one at a time.
  for (const start of [150, 149.5, 141, 125.25, 112, 105, 100]) {
    const view = { start, end: start + 100 };
    assert.deepEqual(pictured(view, windows), pictured(view, [view]), `from ${start}`);
  }
  // Zoomed in between them.
  assert.deepEqual(pictured({ start: 120, end: 160 }, windows), pictured({ start: 120, end: 160 }, [{ start: 120, end: 160 }]));
});

test("a view ahead of the last window answered draws that one's items where they are, and none it has left", () => {
  const windows = [150, 143, 136].map((start) => ({ start, end: start + 100 }));
  const view = { start: 171, end: 271 };
  const fresh = pictured(view, [view]);
  const ahead = pictured(view, windows);
  assert.deepEqual(ahead.boxes, fresh.boxes.filter((b) => Number(b.split(":")[0]) < 250));
});

test("beside a window that crowds, an older answer draws the items it has there and no others", () => {
  const [last, older] = [{ start: 150, end: 250 }, { start: 100, end: 200 }];
  const { boxes } = pictured({ start: 120, end: 220 }, [last, older], [last]);
  assert.deepEqual(boxes, pictured({ start: 120, end: 150 }, [{ start: 120, end: 150 }]).boxes);
});
