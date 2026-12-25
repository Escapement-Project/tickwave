// The drawing figure: a clock of two hundred million edges, drawn at any zoom from a few buckets a
// pixel column, by the viewer's own drawing code. Below the trace, twelve of its columns enlarged
// over every level of the overview, the one it is drawn from picked out; below those, how many
// edges the window holds against how many numbers it is drawn from.

import { timeAxis } from "../../web/src/render/axis.ts";
import { digitalFromEdges, digitalFromLevels } from "../../web/src/render/columns.ts";
import { band, countOf, rate } from "../../web/src/render/shade.ts";
import { animate, count, duration, ease, FIGURES, flags, navigate, Stage, type Colours } from "./stage.ts";
import type { Level, Spot, Trace } from "./trace.ts";
import { painter, TIMEBASE } from "./wave.ts";

/** The most columns the trace is drawn in: past it a column is wider than a pixel of the screen. */
const COLUMNS = 1600;
/** The narrowest window, in ticks. */
const NARROWEST = 100;
/** How many columns are enlarged. */
const LOUPE = 12;

const FLAGS = 20;
const WAVE = 56;
const AXIS = 24;
const FAN = 30;
const PIXELS = 34;
const LABEL = 22;
const BAR = 20;
const ROW = LABEL + BAR + 6;
const TRACE_END = FLAGS + WAVE + AXIS;
const LOUPE_AT = TRACE_END + FAN;
const ROWS_AT = LOUPE_AT + PIXELS + 8;
const CHART = 236;

const PLOT = { left: 46, right: 14, top: 26, bottom: 26 };

export function drawing(root: HTMLElement, trace: Trace): void {
  const find = <T extends HTMLElement>(name: string) => root.querySelector<T>(`[data-part="${name}"]`)!;
  const [window_, edges, read, ratio] = ["window", "edges", "read", "ratio"].map((n) => find(n));
  const [dive, whole, note] = [find<HTMLButtonElement>("dive"), find<HTMLButtonElement>("whole"), find("note")];

  const { length, levels, spots } = trace;
  const finest = levels[0].bucket;
  let from = 0;
  let width = length;
  let focus = spots[3].middle;
  /** The pointer's place over the trace, 0 to 1; null while it is elsewhere. */
  let hover: number | null = null;
  let stop = () => {};

  let columns = 700;
  /** Narrower windows than this are drawn from edges, which the page holds in the spots alone. */
  const floor = () => columns * finest;

  // Where the focus sits across a window `w` wide on the way down to it: at its own place in the
  // whole recording, and coming to the middle by the time the window is 100 ms.
  const along = (w: number) => {
    const t = Math.min(1, Math.max(0, Math.log(length / w) / Math.log(length / 1e8)));
    return focus / length + (0.5 - focus / length) * t;
  };

  function show(f: number, w: number): void {
    width = Math.min(length, Math.max(NARROWEST, w));
    from = Math.min(length - width, Math.max(0, f));
    if (width < floor()) {
      const s = nearest(from + width / 2);
      from = Math.min(s.to - width, Math.max(s.from, from));
    }
    top.invalidate();
    chart.invalidate();
    readouts();
  }

  const nearest = (tick: number): Spot => spots.reduce((a, b) => (Math.abs(b.middle - tick) < Math.abs(a.middle - tick) ? b : a));

  /** The spot a window narrower than the finest level draws would move into, a little off it at most. */
  function reach(f: number, w: number): Spot | null {
    const s = nearest(f + w / 2);
    const slack = 4 * w;
    return f >= s.from - slack && f + w <= s.to + slack ? s : null;
  }

  function zoomTo(w: number, f: (w: number) => number): void {
    w = Math.min(length, Math.max(NARROWEST, w));
    const held = w >= floor() || width < floor() || reach(f(w), w) !== null;
    if (!held) w = floor();
    note.toggleAttribute("data-shown", !held);
    show(f(w), w);
  }

  /** Zooms about `x`, 0 to 1 across the trace. */
  function zoom(factor: number, x: number): void {
    stop();
    // Zooming in with a flag in view goes to its middle edge only where the pointer is on it.
    const tick = from + x * width;
    zoomTo(width / factor, (w) => tick - x * w);
    refocus();
  }

  function pan(by: number): void {
    stop();
    note.removeAttribute("data-shown");
    show(from + by, width);
    refocus();
  }

  /** What a zoom from the chart or the buttons goes to: the flag in view nearest the middle, else the middle. */
  function refocus(): void {
    const middle = from + width / 2;
    const inView = spots.filter((s) => s.middle >= from && s.middle <= from + width);
    if (width >= length) return;
    focus = width < floor() ? middle : inView.length ? inView.reduce((a, b) => (Math.abs(b.middle - middle) < Math.abs(a.middle - middle) ? b : a)).middle : middle;
  }

  /** A window `w` wide on the way to the focus, `off` from where the way has it. */
  const onWay = (off: number) => (w: number) => focus - Math.min(1, Math.max(0, along(w) + off)) * w;
  const offWay = () => Math.min(1, Math.max(0, (focus - from) / width)) - along(width);

  /** Zooms smoothly to a window `w` wide about the focus. */
  function glide(w: number, ms: number): void {
    stop();
    const [w0, off] = [width, offWay()];
    let over = false;
    const halt = animate(ms, (t) => {
      const e = ease(t);
      zoomTo(w0 * (w / w0) ** e, onWay(off * (1 - e)));
    }, () => {
      over = true;
      stop();
    });
    // Under reduced motion it's there already.
    if (over) return;
    dive.textContent = "Stop";
    stop = () => {
      halt();
      stop = () => {};
      dive.textContent = "Zoom in";
    };
  }

  dive.addEventListener("click", () => {
    if (dive.textContent === "Stop") return stop();
    if (width >= length) focus = spots[3].middle;
    // Again from the bottom starts over from the top.
    if (width < 1000) show(0, length);
    glide(400, Math.max(1500, 1100 * Math.log10(width / 400)));
  });
  whole.addEventListener("click", () => glide(length, 1200));

  // ---- The trace and what it is drawn from ----

  const strip = document.createElement("canvas");
  strip.height = WAVE * 3;
  const pen = strip.getContext("2d")!;

  /** Draws the window's columns on `strip`, a pixel a column, as the viewer draws them. */
  function wave(c: Colours, w: number, scale: number): void {
    const h = Math.round(WAVE * scale);
    if (strip.width !== w || strip.height !== h) [strip.width, strip.height] = [w, h];
    pen.clearRect(0, 0, w, h);
    const per = width / w;
    const grid = { x0: from, per, count: w };
    const i = trace.pick(per);
    const spot = i === null ? trace.spot(from, from + width) : null;
    const cols = spot ? digitalFromEdges(grid, { level: spot.level, ticks: spot.ticks }, spot.from, spot.to) : digitalFromLevels(grid, levels[i ?? 0], 0, length);
    painter(cols, per, { top: 0, h, inset: Math.round(8 * scale), lw: Math.max(1, Math.round(1.5 * scale)) })(pen, c.ink);
  }

  const xOf = (s: Stage, tick: number) => ((tick - from) / width) * s.width;

  const top = new Stage(find<HTMLCanvasElement>("trace"), ROWS_AT + (levels.length + 1) * ROW, (s, c) => {
    const { ctx } = s;
    columns = Math.min(COLUMNS, Math.round(s.width * s.dpr));
    if (width < floor() && !trace.spot(from, from + width)) return show(from, width);
    const per = width / columns;
    const chosen = trace.pick(per);
    wave(c, columns, Math.min(3, s.dpr));
    ctx.fillStyle = c.raised;
    ctx.fillRect(0, FLAGS, s.width, WAVE);
    ctx.imageSmoothingEnabled = columns !== Math.round(s.width * s.dpr);
    ctx.drawImage(strip, 0, FLAGS, s.width, WAVE);

    // The spots the page holds edges at.
    flags(s, spots, (tick) => xOf(s, tick), FLAGS, c.read);

    // The columns enlarged: about the pointer, else about the focus.
    const middle = hover ?? Math.min(1, Math.max(0, (focus - from) / width));
    const c0 = Math.min(columns - LOUPE, Math.max(0, Math.round(middle * columns - LOUPE / 2)));
    const [t0, t1] = [from + c0 * per, from + (c0 + LOUPE) * per];
    const [x0, x1] = [(c0 / columns) * s.width, ((c0 + LOUPE) / columns) * s.width];
    ctx.fillStyle = c.ink;
    ctx.globalAlpha = 0.1;
    ctx.beginPath();
    ctx.moveTo(x0, FLAGS + WAVE);
    ctx.lineTo(x1, FLAGS + WAVE);
    ctx.lineTo(s.width, LOUPE_AT);
    ctx.lineTo(0, LOUPE_AT);
    ctx.fill();
    ctx.globalAlpha = 1;

    const axis = timeAxis(from, from + width, s.width, TIMEBASE, (t) => s.measure(t, FIGURES), 22);
    for (const t of axis.ticks) {
      ctx.fillStyle = c.rule;
      ctx.fillRect(Math.round(t.x), FLAGS + WAVE, 1, 5);
      s.text(t.label, t.x, FLAGS + WAVE + 13, c.ink2, "center", FIGURES);
    }

    ctx.strokeStyle = c.ink;
    ctx.lineWidth = 1;
    ctx.strokeRect(x0 - 0.5, FLAGS + 0.5, x1 - x0 + 1, WAVE - 1);

    const cell = s.width / LOUPE;
    ctx.fillStyle = c.raised;
    ctx.fillRect(0, LOUPE_AT, s.width, PIXELS);
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(strip, c0, 0, LOUPE, strip.height, 0, LOUPE_AT, s.width, PIXELS);
    // One column carried down through the levels, to hold their buckets against.
    const mark = Math.floor(LOUPE / 2);
    ctx.fillStyle = c.lume;
    ctx.globalAlpha = 0.45;
    ctx.fillRect(mark * cell, LOUPE_AT, cell, s.height - LOUPE_AT);
    ctx.globalAlpha = 1;
    ctx.fillStyle = c.surface;
    for (let k = 1; k < LOUPE; k++) ctx.fillRect(Math.round(k * cell) - 0.5, LOUPE_AT, 1, PIXELS);

    const px = (tick: number) => ((tick - t0) / (t1 - t0)) * s.width;
    for (let row = 0; row <= levels.length; row++) {
      const i = levels.length - 1 - row;
      const y = ROWS_AT + row * ROW;
      const bar = y + LABEL;
      const own = i < 0 ? chosen === null : chosen === i;
      const name = i < 0 ? "Every edge" : `${duration(levels[i].bucket)} a bucket`;
      s.text(name, 0, y + LABEL / 2, own ? c.ink : c.ink2);
      const says = own ? "drawn from these" : i >= 0 && levels[i].bucket > per ? "wider than a pixel" : i < 0 ? "too many to read" : "more than it needs";
      const left = s.measure(name);
      if (own) {
        const w = s.measure(says) + 16;
        ctx.fillStyle = c.ink;
        ctx.beginPath();
        ctx.roundRect(s.width - w, y + 1, w, LABEL - 3, 4);
        ctx.fill();
        s.text(says, s.width - 8, y + LABEL / 2, c.surface, "right");
      } else if (left + s.measure(says) + 20 < s.width) s.text(says, s.width, y + LABEL / 2, c.ink2, "right");
      ctx.save();
      ctx.beginPath();
      ctx.rect(0, bar, s.width, BAR);
      ctx.clip();
      ctx.globalAlpha = own ? 1 : 0.5;
      if (i >= 0) buckets(s, levels[i], own ? c.read : c.ink, t0, t1, px, bar);
      else every(s, own ? c.read : c.ink, t0, t1, px, bar);
      ctx.restore();
    }
  });

  /** A level's buckets over [t0, t1): each a band as dark as its edges are fast, with a line at the
   * share of its time spent high. */
  function buckets(s: Stage, l: Level, colour: string, t0: number, t1: number, px: (t: number) => number, y: number): void {
    const { ctx } = s;
    const alpha = ctx.globalAlpha;
    ctx.fillStyle = colour;
    const [k0, k1] = [Math.max(0, Math.floor(t0 / l.bucket)), Math.min(l.density.length, Math.ceil(t1 / l.bucket))];
    const wide = px(l.bucket) - px(0);
    // Buckets narrower than a pixel here are painted a pixel at a time, by one of those it covers.
    const step = Math.max(1, Math.floor(1 / wide));
    const gap = wide > 4 ? 1 : 0;
    for (let k = k0; k < k1; k += step) {
      const [a, b] = [Math.max(-2, px(k * l.bucket)), Math.min(s.width + 2, px((k + step) * l.bucket))];
      const q = band(rate(countOf(l.density[k]), l.bucket, TIMEBASE));
      ctx.globalAlpha = alpha * q;
      ctx.fillRect(a, y, b - a - gap, BAR);
      const duty = l.duty[k];
      if (duty > 14) continue;
      ctx.globalAlpha = alpha;
      ctx.fillRect(a, y + (BAR - 2) * (1 - duty / 14), b - a - gap, 2);
    }
  }

  /** The edges over [t0, t1) as the wire they are, where the page holds them. */
  function every(s: Stage, colour: string, t0: number, t1: number, px: (t: number) => number, y: number): void {
    const { ctx } = s;
    const spot = trace.spot(t0, t1);
    const n = spot ? trace.edgesIn(t0, t1) : Infinity;
    [ctx.fillStyle, ctx.strokeStyle, ctx.lineWidth] = [colour, colour, 1.5];
    if (!spot || n > s.width / 2) {
      // Closer than the screen can part them: as solid as they would paint.
      ctx.globalAlpha *= 0.6;
      const busy = trace.edgesIn(t0, t1) > 0;
      if (busy) ctx.fillRect(0, y, s.width, BAR);
      else ctx.fillRect(0, y + BAR - 2, s.width, 2);
      return;
    }
    const [hi, lo] = [y + 1.5, y + BAR - 1.5];
    let k = spot.ticks.findIndex((t) => t >= t0);
    if (k < 0) k = spot.ticks.length;
    let level = spot.level ^ (k & 1);
    ctx.beginPath();
    ctx.moveTo(0, level ? hi : lo);
    for (; k < spot.ticks.length && spot.ticks[k] < t1; k++) {
      const x = px(spot.ticks[k]);
      ctx.lineTo(x, level ? hi : lo);
      level ^= 1;
      ctx.lineTo(x, level ? hi : lo);
    }
    ctx.lineTo(s.width, level ? hi : lo);
    ctx.stroke();
  }

  navigate(top, {
    pan: (dx) => pan((-dx / top.width) * width),
    zoom: (f, x) => zoom(f, x / top.width),
    hover: (x) => {
      hover = x === null ? null : Math.min(1, Math.max(0, x / top.width));
      top.invalidate();
    },
    tap: (x, y) => {
      const flag = spots.map((s) => ({ s, d: Math.abs(xOf(top, s.middle) - x) })).sort((a, b) => a.d - b.d)[0];
      if (y < FLAGS + 6 && flag.d < 22) {
        focus = flag.s.middle;
        glide(floor() * 0.6, 1800);
      }
    },
  });
  top.canvas.addEventListener("dblclick", (e) => {
    const x = e.offsetX / top.width;
    if (e.offsetY > TRACE_END) return;
    const [w0, tick] = [width, from + x * width];
    stop();
    stop = animate(260, (t) => zoomTo(w0 * 0.25 ** ease(t), (w) => tick - x * w), refocus);
  });
  const keys = (e: KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const about = Math.min(1, Math.max(0, (focus - from) / width));
    if (e.key === "ArrowLeft") pan(-width / 8);
    else if (e.key === "ArrowRight") pan(width / 8);
    else if (e.key === "+" || e.key === "=" || e.key === "ArrowUp") zoom(1.5, about);
    else if (e.key === "-" || e.key === "ArrowDown") zoom(1 / 1.5, about);
    else if (e.key === "Home" || e.key === "0") glide(length, 800);
    else return;
    e.preventDefault();
  };
  top.canvas.addEventListener("keydown", keys);

  // ---- What it holds against what it reads ----

  const [wideLog, narrowLog] = [Math.log10(length), Math.log10(NARROWEST)];
  const TOP = 9;
  const plot = (s: Stage) => ({ x: PLOT.left, y: PLOT.top, w: s.width - PLOT.left - PLOT.right, h: s.height - PLOT.top - PLOT.bottom });
  const chartX = (s: Stage, w: number) => plot(s).x + ((wideLog - Math.log10(w)) / (wideLog - narrowLog)) * plot(s).w;
  const chartY = (s: Stage, n: number) => plot(s).y + (1 - Math.min(TOP, Math.log10(Math.max(1, n))) / TOP) * plot(s).h;

  /** The edges a window `w` wide about the focus holds, and the numbers it is drawn from. */
  function cost(w: number): [number, number] {
    const f = Math.min(length - w, Math.max(0, onWay(offWay())(w)));
    const i = trace.pick(w / columns);
    const held = trace.edgesIn(f, f + w);
    return [held, i === null ? held : trace.reads(i, f, f + w)];
  }

  const chart = new Stage(find<HTMLCanvasElement>("chart"), CHART, (s, c) => {
    const { ctx } = s;
    const p = plot(s);
    for (let e = 0; e <= TOP; e += 3) {
      const y = chartY(s, 10 ** e);
      ctx.fillStyle = c.hair;
      ctx.fillRect(p.x, Math.round(y), p.w, 1);
      s.text(["1", "1 k", "1 M", "1 G"][e / 3], p.x - 13, y, c.ink2, "right", FIGURES);
    }
    for (const [w, label] of [[1e9, "1 s"], [1e6, "1 ms"], [1e3, "1 µs"]] as const) {
      const x = chartX(s, w);
      ctx.fillStyle = c.hair;
      ctx.fillRect(Math.round(x), p.y, 1, p.h);
      s.text(label, x, p.y + p.h + 13, c.ink2, "center", FIGURES);
    }
    const points: [number, number, number][] = [];
    for (let x = 0; x <= p.w; x += 1.5) {
      const w = 10 ** (wideLog - (x / p.w) * (wideLog - narrowLog));
      points.push([p.x + x, ...cost(w)]);
    }
    const line = (k: 1 | 2, colour: string, lw: number) => {
      ctx.beginPath();
      points.forEach((q, j) => (j ? ctx.lineTo(q[0], chartY(s, q[k])) : ctx.moveTo(q[0], chartY(s, q[k]))));
      [ctx.strokeStyle, ctx.lineWidth, ctx.lineJoin] = [colour, lw, "round"];
      ctx.stroke();
    };
    // What it never has to look at.
    ctx.beginPath();
    points.forEach((q, j) => (j ? ctx.lineTo(q[0], chartY(s, q[1])) : ctx.moveTo(q[0], chartY(s, q[1]))));
    for (let j = points.length - 1; j >= 0; j--) ctx.lineTo(points[j][0], chartY(s, Math.min(points[j][1], points[j][2])));
    [ctx.fillStyle, ctx.globalAlpha] = [c.ink, 0.07];
    ctx.fill();
    ctx.globalAlpha = 1;
    line(1, c.ink, 1.5);
    line(2, c.read, 2.5);

    const [held, reads] = cost(width);
    const x = chartX(s, width);
    ctx.fillStyle = c.ink;
    ctx.fillRect(x - 0.5, p.y - 6, 1, p.h + 6);
    const dot = (y: number, r: number, fill: string) => {
      ctx.beginPath();
      ctx.arc(x, y, r + 2, 0, 7);
      ctx.fillStyle = c.surface;
      ctx.fill();
      ctx.beginPath();
      ctx.arc(x, y, r, 0, 7);
      ctx.fillStyle = fill;
      ctx.fill();
    };
    dot(chartY(s, held), 4, c.ink);
    dot(chartY(s, reads), 8, c.read);
    s.label("edges in the window", chartX(s, 1e8), chartY(s, cost(1e8)[0]) - 14, c.ink, c.surface);
    s.label("what it is drawn from", p.x + 26, chartY(s, 40), c.ink, c.surface);
    ctx.fillStyle = c.read;
    ctx.fillRect(p.x + 8, chartY(s, 40) - 1.5, 12, 3);
  });

  const drag = (x: number) => {
    const p = plot(chart);
    const w = 10 ** (wideLog - Math.min(1, Math.max(0, (x - p.x) / p.w)) * (wideLog - narrowLog));
    zoomTo(w, onWay(offWay()));
  };
  let dragging = false;
  chart.canvas.style.touchAction = "pan-y";
  chart.canvas.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    stop();
    dragging = true;
    chart.canvas.setPointerCapture(e.pointerId);
    drag(e.offsetX);
  });
  chart.canvas.addEventListener("pointermove", (e) => dragging && drag(e.offsetX));
  for (const type of ["pointerup", "pointercancel"]) chart.canvas.addEventListener(type, () => (dragging = false));
  chart.canvas.addEventListener("keydown", (e) => {
    const by = { ArrowRight: 1.25, ArrowUp: 1.25, ArrowLeft: 0.8, ArrowDown: 0.8, PageUp: 10, PageDown: 0.1, End: 1e12, Home: 1e-12 }[e.key];
    if (by === undefined) return;
    e.preventDefault();
    stop();
    zoomTo(width / by, onWay(offWay()));
  });

  function readouts(): void {
    const per = width / columns;
    const i = trace.pick(per);
    const held = trace.edgesIn(from, from + width);
    const n = trace.reads(i, from, from + width);
    const exact = width >= length || trace.spot(from, from + width) !== null;
    window_.textContent = duration(width);
    edges.textContent = exact ? count(held) : `about ${count(Number(held.toPrecision(3)))}`;
    read.textContent = i === null ? `${count(n)} ${n === 1 ? "edge" : "edges"}` : `${count(n)} buckets`;
    const times = held / Math.max(1, n);
    ratio.textContent = count(Number(Math.max(1, times).toPrecision(3)));
    const el = chart.canvas;
    el.setAttribute("aria-valuemin", "0");
    el.setAttribute("aria-valuemax", "100");
    el.setAttribute("aria-valuenow", String(Math.round((100 * (wideLog - Math.log10(width))) / (wideLog - narrowLog))));
    el.setAttribute("aria-valuetext", `a window of ${window_.textContent}, ${edges.textContent} edges, drawn from ${read.textContent}`);
  }

  readouts();
}
