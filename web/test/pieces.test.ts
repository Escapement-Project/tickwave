// A row whose data a great many gaps or breaks split: each span between them works through its own
// columns alone, and draws what it would over the row's whole grid, in a number of canvas calls that
// doesn't grow with them.

import { test } from "node:test";
import assert from "node:assert/strict";
import { analogFromOverview, analogFromSamples, columnsOver, digitalFromEdges, digitalFromLevels, type Grid } from "../src/render/columns.ts";
import { digitalTrace, FillPen } from "../src/render/trace.ts";
import { looks } from "../src/render/shade.ts";
import { MemorySource } from "../src/memory-source.ts";
import { knownSpans, rebased, type AnalogChannel, type Channel, type DigitalChannel, type Gap } from "../src/source.ts";
import { NOTHING_DECODED, PALE } from "../src/render/decoded.ts";
import { drawn, palette } from "./overlay-fixture.ts";
import { canvases } from "./sheet-stub.ts";

/** A generator of whole numbers below `n`, the same each run. */
function random(seed: number): (n: number) => number {
  let x = seed;
  return (n) => {
    x = (Math.imul(x, 1103515245) + 12345) & 0x7fffffff;
    return x % n;
  };
}

test("a part of a grid gives each column what the whole grid gives it", () => {
  const next = random(7);
  for (let round = 0; round < 300; round++) {
    const g: Grid = { x0: next(5000) - 1000 + next(8) / 8, per: 0.3 + next(4000) / 97, count: 1 + next(300) };
    const from = Math.floor(g.x0 + (next(1200) / 1000 - 0.1) * g.count * g.per);
    const to = from + 1 + next(Math.ceil(g.count * g.per));
    const part = columnsOver(g, from, to);
    const ticks = Float64Array.from({ length: 400 }, () => next(12_000) - 1000).sort();
    const samples = { first: 0, values: Float64Array.from({ length: 900 }, () => next(100)) };
    const runs = { first: -500, period: { num: 10, den: 1 }, count: 900 };
    const level = { bucket: 64, start: 0, density: Uint8Array.from({ length: 120 }, () => next(3) * next(20)), duty: Uint8Array.from({ length: 120 }, () => next(16)) };
    const overview = { kind: "analog" as const, bucket: 64, start: 0, min: Float64Array.from({ length: 120 }, () => next(50)), max: Float64Array.from({ length: 120 }, () => 50 + next(50)) };
    const models = [
      (g: Grid) => digitalFromEdges(g, { level: 0, ticks }, from, to),
      (g: Grid) => digitalFromLevels(g, level, from, to),
      (g: Grid) => analogFromSamples(g, samples, runs, from, to),
      (g: Grid) => analogFromOverview(g, overview, from, to),
    ];
    for (const [m, model] of models.entries()) {
      const [whole, own] = [model(g), model(part)] as unknown as Record<string, ArrayLike<number>>[];
      for (const k of Object.keys(whole)) {
        assert.deepEqual(Array.from(own[k]), Array.from(whole[k]).slice(part.skip, part.skip + part.count), `model ${m}, ${k}, round ${round}`);
        // What the part leaves out holds nothing.
        const empty = k === "min" ? Infinity : k === "max" ? -Infinity : 0;
        for (const [c, v] of Array.from(whole[k]).entries()) if (c < part.skip || c >= part.skip + part.count) assert.equal(v, empty);
      }
    }
  }
});

/** A channel of `n` gaps, none to forty ticks after the one before, and as many ticks long at most. */
function gapped(n: number, next: (n: number) => number): DigitalChannel {
  const gaps: Gap[] = [];
  let at = 10;
  for (let i = 0; i < n; i++) {
    const from = at + 1 + next(40);
    at = from + 1 + next(40);
    gaps.push({ from, to: at, level: next(2) as 0 | 1 });
  }
  return { kind: "digital", name: "D", start: 10, end: at + 25, gaps } as DigitalChannel;
}

test("the spans that meet a view are those a walk through them all finds, whole", () => {
  const next = random(11);
  for (let round = 0; round < 400; round++) {
    const digital = gapped(next(30), next);
    const breaks = Array.from({ length: next(12) }, (_, i) => ({ index: 5 * (i + 1), tick: 100 * (i + 1) + next(40), lost: next(3) }));
    const analog = { kind: "analog", name: "A", unit: "V", first: 3, period: { num: 7, den: 1 }, count: 5 * (breaks.length + 1), breaks, end: 100 * (breaks.length + 1), resolution: null } as unknown as AnalogChannel;
    for (const c of [digital, analog] as Channel[]) {
      const length = c.kind === "unavailable" ? 0 : c.end;
      const [start, end] = [next(length), next(length + 50)];
      const lo = next(length + 40) - 20;
      const hi = lo + 1 + next(200);
      const all = knownSpans(c, start, end);
      assert.deepEqual(
        knownSpans(c, start, end, lo, hi),
        all.filter(([a, b]) => b > lo && a < hi),
      );
    }
  }
});

test("edges past a gap start from the gap's end and its level, wherever among a list of them", () => {
  const next = random(13);
  for (let round = 0; round < 400; round++) {
    const c = gapped(next(30), next);
    const ticks = Float64Array.from(new Set(Array.from({ length: 80 }, () => next(c.end)))).sort();
    const [start, from] = [next(c.end), next(c.end)];
    const past = (c.gaps ?? []).filter((g) => g.to > start && g.to <= from).at(-1);
    const got = rebased(c, start, { level: 1, ticks }, from);
    assert.equal(got.start, past?.to ?? start);
    assert.equal(got.edges.level, past?.level ?? 1);
    assert.deepEqual(Array.from(got.edges.ticks), Array.from(ticks).filter((t) => !past || t >= past.to));
  }
});

test("a pen that fills covers what a stroke of its width would, and no column but those it is over", () => {
  const pen = new FillPen(12, 100, { yH: 10.5, yL: 30.5, lw: 2 });
  pen.over(102, 109);
  // Low from before its columns to 105.25, up, and high past them.
  pen.moveTo(100, 30.5);
  pen.lineTo(105.25, 30.5);
  pen.lineTo(105.25, 10.5);
  pen.lineTo(111, 10.5);
  const of = (a: Uint8ClampedArray) => Array.from(a, (v) => Math.round((100 * v) / 255));
  // The edge covers 104.25 to 106.25.
  assert.deepEqual(of(pen.fills.band), [0, 0, 0, 0, 75, 100, 25, 0, 0, 0, 0, 0]);
  assert.deepEqual(of(pen.fills.low), [0, 0, 100, 100, 100, 100, 25, 0, 0, 0, 0, 0]);
  assert.deepEqual(of(pen.fills.high), [0, 0, 0, 0, 75, 100, 100, 100, 100, 0, 0, 0]);
});

test("a span's fills land on its own columns of the row's", () => {
  const g: Grid = { x0: 0, per: 10, count: 60 };
  const ticks = Float64Array.from({ length: 300 }, (_, i) => 2 * i + 1);
  const pen = new FillPen(g.count, 0, { yH: 6, yL: 22, lw: 2 });
  for (const [from, to] of [[53, 204], [246, 555]]) {
    const part = columnsOver(g, from, to);
    const cols = digitalFromEdges(part, { level: 0, ticks }, from, to);
    const [px0, px1] = [Math.round(from / 10), Math.round(to / 10)];
    pen.over(px0, px1);
    const got = digitalTrace(cols, looks(cols, 0, part.count, 2, g.per, { num: 1e9, den: 1 }), part.count, { left: part.skip, yH: 6, yL: 22, lw: 2 }, pen)!;
    pen.take(got, part.skip, px0, px1);
  }
  const inked = Array.from(pen.fills.band, (v, c) => (v > 0 ? c : -1)).filter((c) => c >= 0);
  assert.deepEqual([inked[0], inked.find((c) => c > 19), inked.at(-1)], [5, 25, 55]);
  assert.ok(!inked.some((c) => c > 19 && c < 25));
});

const LENGTH = 1_000_000;

/** What a frame of a recording takes whose one channel's data `n` gaps or breaks split: its strokes,
 * its clips, the shades of its losses, and how many columns its models and pens hold. */
async function frameWith(t: { after: (f: () => void) => void }, kind: "digital" | "analog", n: number) {
  const g = globalThis as unknown as { Float64Array: Float64ArrayConstructor };
  canvases(t);
  const step = LENGTH / (n + 1);
  const at = Array.from({ length: n }, (_, i) => Math.round((i + 1) * step));
  const channel =
    kind === "digital"
      ? { kind, name: "X", end: LENGTH, initial: 0 as const, ticks: Float64Array.from({ length: 400 }, (_, i) => 2500 * i + 1234) }
      : { kind, name: "X", end: LENGTH, unit: "V", first: 0, period: { num: 100, den: 1 }, resolution: null, values: Float64Array.from({ length: 10_000 }, (_, i) => Math.sin(i / 9)) };
  const s = new MemorySource({ title: "x", timebase: { num: 1e9, den: 1 }, length: LENGTH, channels: [channel] }, { levels: [LENGTH / 2] });
  const info = await s.info();
  const split = kind === "digital" ? { gaps: at.map((from) => ({ from, to: from + 60, level: 0 })) } : { breaks: at.map((tick) => ({ index: Math.floor(tick / 100), tick: 100 * Math.floor(tick / 100) + 50, lost: 0 })) };
  s.info = async () => ({ ...info, channels: [{ ...info.channels[0], ...split } as Channel] });
  const { plot, d } = await drawn(t, [0], undefined, [], s);
  assert.ok(plot.settled);
  for (const list of [d.strokes, d.clips!, d.rects!]) list.length = 0;
  let columns = 0;
  const Real = g.Float64Array;
  g.Float64Array = new Proxy(Real, {
    construct: (C, args) => {
      if (typeof args[0] === "number") columns += args[0];
      return Reflect.construct(C, args) as object;
    },
  });
  try {
    plot.drawNow();
  } finally {
    g.Float64Array = Real;
  }
  return { strokes: d.strokes.length, clips: d.clips!.length, shades: d.rects!.length, columns };
}

for (const kind of ["digital", "analog"] as const) {
  test(`a frame of ${kind} data in thousands of spans takes no more of the canvas than one in a few, and works each column a few times`, async (t) => {
    const few = await frameWith(t, kind, 10);
    const many = await frameWith(t, kind, 4000);
    assert.ok(many.strokes + many.clips <= few.strokes + few.clips, JSON.stringify({ few, many }));
    // 760 columns of plot, each in a span or two, in a handful of arrays.
    assert.ok(many.columns < 40 * 800, JSON.stringify(many));
    assert.ok(few.columns < 40 * 800, JSON.stringify(few));
  });
}

test("gaps less than a pixel apart shade as one, so no shade lies over another", async (t) => {
  const { shades } = await frameWith(t, "digital", 4000);
  assert.equal(shades, 1);
  assert.equal((await frameWith(t, "digital", 10)).shades, 10);
});

test("a decoded wire's fills are one image, each column in the look of the role painting it, pale where that is provisional", async (t) => {
  canvases(t);
  // An edge every 500 ticks, far more than a column's, painted from 200,000 to 500,000 by the probe
  // and on to 700,000 by the target, which draws a thicker line.
  const ticks = Float64Array.from({ length: 2000 }, (_, i) => 500 * i + 100);
  const s = new MemorySource({ title: "x", timebase: { num: 1e9, den: 1 }, length: LENGTH, channels: [{ kind: "digital", name: "X", end: LENGTH, initial: 0, ticks }] }, { levels: [] });
  const looks = { probe: { colour: "#ff0000", weight: null, dash: null }, target: { colour: "#0000ff", weight: 1.5, dash: null } };
  const { plot, d } = await drawn(t, [0], (p) => {
    p.palette = { ...palette, roleTokens: (name: string) => looks[name as keyof typeof looks] };
  }, [], s);
  const spec = { id: "swd", label: "", lanes: 1, bits: [], rows: [], spans: [], roles: ["probe", "target"] };
  const paint = (provisional: boolean) => {
    plot.decoded = { ...NOTHING_DECODED, specs: [spec], paint: new Map([["X", [{ roles: spec.roles, spans: [[0, 200_000, 500_000], [1, 500_000, 700_000]], provisional }]]]) };
    for (const list of [d.strips!, d.clips!]) list.length = 0;
    plot.drawNow();
    return d.strips!;
  };
  const strips = paint(false);
  const { plotLeft, plotRight } = plot.layout!;
  const at = (tick: number) => Math.round(((plotRight - plotLeft) * tick) / LENGTH);
  /** Each run of columns of the bands drawn, as its colour and where it lies. */
  const runs = (alpha: number) =>
    strips.filter((b) => b.height > 5).map(({ pixels }) => {
      const out: [string, number, number][] = [];
      pixels.forEach(([r, g, b, a], c) => {
        if (a === 0) return;
        assert.ok(Math.abs(a - alpha) <= 2, `column ${c} at ${a}`);
        const colour = `${r} ${g} ${b}`;
        const last = out.at(-1);
        if (last?.[0] === colour && last[2] === c) last[2]++;
        else out.push([colour, c, c + 1]);
      });
      return out;
    });
  const trace = "17 17 17";
  const [red, blue] = ["255 0 0", "0 0 255"];
  const full = strips[0].pixels[10][3];
  assert.deepEqual(runs(full), [
    [[trace, 0, at(200_000)], [red, at(200_000), at(500_000)], [trace, at(700_000), at(LENGTH)]],
    [[blue, at(500_000), at(700_000)]],
  ]);
  assert.equal(d.clips!.length, 0, "a fill takes no clip");
  const [pale] = paint(true).filter((b) => b.height > 5);
  assert.ok(Math.abs(pale.pixels[at(300_000)][3] - PALE * full) <= 1);
  assert.equal(pale.pixels[at(800_000)][3], full, "off what the decode paints");
});
