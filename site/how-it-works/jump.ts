// The checkpoints figure: a window anywhere in a recording, decoded without decoding everything
// before it. Behind the forward pass it starts from the latest checkpoint and is exact; ahead of the
// pass it starts cold, and what it can't know shows. Both were decoded by the real host, in short
// stretches across the recording; the view slides from one into the next (reel.ts).

import { timeAxis } from "../../web/src/render/axis.ts";
import { band, countOf, rate } from "../../web/src/render/shade.ts";
import { box, BOX, edgesOf, lanes, shorter, wire, type Checkpoints, type Taken } from "./decoded.ts";
import { Reel } from "./reel.ts";
import { count, duration, FIGURES, navigate, Stage, still, type Colours } from "./stage.ts";
import { TIMEBASE } from "./wave.ts";

const FLAGS = 24;
const LINE = 38;
const AXIS = 20;
const FAN = 26;
const DETAIL = FLAGS + LINE + AXIS + FAN;
const NAME = 21;
const WIRE = 24;
const WIRES = DETAIL + 2 * (NAME + WIRE) + 8;
/** Where each decoder's row starts: SWD's transfers never overlap, the others' items may. */
const ROWS = [WIRES, WIRES + NAME + BOX + 8, WIRES + 2 * (NAME + BOX + 8) + BOX + 3];
const HEIGHT = ROWS[2] + NAME + 2 * (BOX + 3);
/** How long the pass takes here, in ms: the real one takes a fraction of a second. */
const PASS = 24_000;
/** The fastest the view slides to where the reader sent it, in views a second, and how long it takes
 * to cover most of what is left once near, in ms. */
const FASTEST = 4;
const SETTLE = 90;
/** The ticks a break between two stretches takes. */
const BREAK = 240;

export function jump(root: HTMLElement, rec: Checkpoints): void {
  const find = <T extends HTMLElement>(name: string) => root.querySelector<T>(`[data-part="${name}"]`)!;
  const { windows, checkpoints } = rec;
  const wires = windows.map((w) => [edgesOf(w.clock, w.start), edgesOf(w.data, w.start)] as const);
  const record = find<HTMLInputElement>("record");

  /** Each stretch's items, as decoded from its checkpoint and as ahead of the pass, each in its lane
   * of its decoder's row. */
  const laid = windows.map((w) => ({ exact: lay(w.exact), ahead: lay(w.ahead) }));
  const reel = new Reel(windows.map((w) => w.end - w.start), BREAK, 7_000, Math.floor(windows.length * 0.53));
  /** The stretch the figure is at, and how far through its views, 0 to 1. */
  let [k, share] = [reel.pieces[0].i, 0.5];
  /** The place in the recording they stand for. */
  const place = () => windows[k].over[0] + share * (windows[k].over[1] - windows[k].over[0]);
  /** Whether the view is still on its way there, and when it last moved. */
  let [going, moved] = [false, 0];

  /** When the pass set out, and how many edges it has taken. */
  let since = performance.now();
  let taken = 0;
  const done = () => record.checked || taken >= rec.edges;

  /** Where the pass is after `edges`: evenly by edges between checkpoints, which are `every` apart. */
  function reached(edges: number): number {
    const at = [0, ...checkpoints, rec.length];
    const i = Math.min(at.length - 2, Math.floor(edges / rec.every));
    const share = Math.min(1, (edges - i * rec.every) / (i === at.length - 2 ? Math.max(1, rec.edges - i * rec.every) : rec.every));
    return at[i] + share * (at[i + 1] - at[i]);
  }
  /** Whether window `i` has the context before it: the pass is past its start, or a record holds it. */
  const exact = (i: number) => done() || reached(taken) >= windows[i].start;

  /** Sends the view to `part` of the way through stretch `i`'s views. */
  function send(i: number, part: number): void {
    k = Math.min(windows.length - 1, Math.max(0, i));
    share = Math.min(1, Math.max(0, part));
    if (!going) [going, moved] = [true, performance.now()];
    said();
    stage.invalidate();
  }

  /** Slides the view on its way: evenly while it is far, and easing in once it is near. */
  function slide(now: number): void {
    const ms = Math.min(50, now - moved);
    moved = now;
    const left = reel.away(k, share);
    if (still()) {
      reel.jump(k, share);
      going = false;
      return;
    }
    const most = (FASTEST * reel.width * ms) / 1000;
    const step = Math.abs(left) < 2 ? left : left * (1 - Math.exp(-ms / SETTLE));
    reel.slide(Math.max(-most, Math.min(most, step)));
    if (Math.abs(left) >= 2) return stage.invalidate();
    // It may have come to the stretch it had to pass on the way.
    going = Math.abs(reel.away(k, share)) >= 2;
    if (going) stage.invalidate();
  }

  const stage: Stage = new Stage(find<HTMLCanvasElement>("jump"), HEIGHT, (s, c) => {
    // A narrow figure shows less at once.
    const width = s.width < 520 ? 3_600 : 7_000;
    if (reel.width !== width) {
      reel.width = width;
      reel.jump(k, share);
    }
    if (going) slide(performance.now());
    if (!record.checked && taken < rec.edges) {
      const was = exact(k);
      taken = still() ? rec.edges : Math.min(rec.edges, ((performance.now() - since) / PASS) * rec.edges);
      find("pass").textContent = where();
      if (exact(k) !== was) said();
      s.invalidate();
    }
    line(s, c);
    detail(s, c);
  });

  function line(s: Stage, c: Colours): void {
    const { ctx } = s;
    const x = (tick: number) => (tick / rec.length) * s.width;
    const front = record.checked ? rec.length : reached(taken);
    ctx.fillStyle = c.raised;
    ctx.fillRect(0, FLAGS, s.width, LINE);
    rec.density.forEach((d, i) => {
      const a = x(i * rec.bucket);
      ctx.globalAlpha = band(rate(countOf(d), rec.bucket, TIMEBASE)) * (i * rec.bucket < front ? 1 : 0.35);
      ctx.fillStyle = c.ink;
      ctx.fillRect(a, FLAGS + 6, x((i + 1) * rec.bucket) - a, LINE - 12);
    });
    ctx.globalAlpha = 1;
    const w = windows[k];
    const from = exact(k) ? w.exact.restored ?? 0 : null;
    // What is decoded again to draw the window.
    if (from !== null) {
      ctx.fillStyle = c.read;
      ctx.globalAlpha = 0.85;
      ctx.fillRect(x(from), FLAGS + 6, Math.max(2, x(place()) - x(from)), LINE - 12);
      ctx.globalAlpha = 1;
    }
    for (const t of checkpoints) {
      if (t > front) break;
      const own = t === from;
      ctx.fillStyle = own ? c.read : c.rule;
      const [px, h] = [Math.round(x(t)), own ? FLAGS - 6 : 7];
      ctx.fillRect(px - (own ? 1 : 0.5), FLAGS - h, own ? 2 : 1, h);
      if (own) {
        ctx.beginPath();
        ctx.moveTo(px, FLAGS - h);
        ctx.lineTo(px + 8, FLAGS - h + 4);
        ctx.lineTo(px, FLAGS - h + 8);
        ctx.fill();
      }
    }
    if (!done()) {
      ctx.fillStyle = c.ink;
      ctx.fillRect(x(front) - 1, FLAGS - 6, 2, LINE + 12);
      const right = x(front) < s.width * 0.7;
      s.label("the pass", x(front) + (right ? 6 : -6), FLAGS - 12, c.ink, c.surface, right ? "left" : "right");
    }
    for (const t of timeAxis(0, rec.length, s.width, TIMEBASE, (l) => s.measure(l, FIGURES), 22).ticks) {
      ctx.fillStyle = c.rule;
      ctx.fillRect(Math.round(t.x), FLAGS + LINE, 1, 4);
      s.text(t.label, t.x, FLAGS + LINE + 12, c.ink2, "center", FIGURES);
    }
    // The window, far narrower than it can be drawn, opened out below.
    const at = x(place());
    ctx.fillStyle = c.ink;
    ctx.globalAlpha = 0.1;
    ctx.beginPath();
    ctx.moveTo(at - 3, FLAGS + LINE);
    ctx.lineTo(at + 3, FLAGS + LINE);
    ctx.lineTo(s.width, DETAIL);
    ctx.lineTo(0, DETAIL);
    ctx.fill();
    ctx.globalAlpha = 1;
    [ctx.strokeStyle, ctx.lineWidth, ctx.fillStyle] = [c.ink, 1.5, c.lume];
    ctx.beginPath();
    ctx.roundRect(at - 5, FLAGS - 2, 10, LINE + 4, 3);
    ctx.fill();
    ctx.stroke();
  }

  function detail(s: Stage, c: Colours): void {
    const { ctx } = s;
    const x = (at: number) => ((at - reel.at) / reel.width) * s.width;
    for (const [n, { i, at }] of reel.pieces.entries()) {
      const w = windows[i];
      const ends = at + w.end - w.start;
      const within = [Math.max(0, x(at)), Math.min(s.width, x(ends))] as const;
      const next = reel.pieces[n + 1];
      if (next) skipped(s, c, (x(ends) + x(next.at)) / 2, windows[next.i].start - w.end);
      if (within[1] <= within[0]) continue;
      // The stretch's own ticks across the figure.
      const from = w.start + reel.at - at;
      const own = (tick: number) => ((tick - from) / reel.width) * s.width;
      const say = (text: string, y: number) => {
        ctx.save();
        ctx.beginPath();
        ctx.rect(within[0], y - BOX / 2, within[1] - within[0], BOX);
        ctx.clip();
        s.text(text, within[0], y, c.ink2);
        ctx.restore();
      };
      wires[i].forEach((edges, row) => {
        const y = DETAIL + row * (NAME + WIRE) + NAME;
        ctx.fillStyle = c.raised;
        ctx.fillRect(within[0], y, within[1] - within[0], WIRE);
        wire(s, edges, [w.start, w.end], from, reel.width, y, WIRE, [[w.start, w.end, c.ink, 1]]);
      });
      const known = exact(i);
      const quiet = edgeless(i);
      if (quiet) say("nothing on the wires here", ROWS[0] + NAME + BOX / 2);
      for (const { item, lane } of known ? laid[i].exact : laid[i].ahead) {
        const open = item.end === null;
        box(s, c, own(item.start), open ? within[1] + 6 : own(item.end!), ROWS[item.a] + NAME + lane * (BOX + 3), shorter(item.label), { open, provisional: !known, within });
      }
      if (!known && !quiet) say("nothing yet: it can’t tell which accesses reach memory", ROWS[2] + NAME + BOX / 2);
    }
    ["SWCLK", "SWDIO"].forEach((name, row) => s.label(name, 0, DETAIL + row * (NAME + WIRE) + NAME / 2, c.ink, c.surface));
    ["SWD", "ADIv5", "MEM-AP"].forEach((name, a) => s.label(name, 0, ROWS[a] + NAME / 2, c.ink, c.surface));
  }

  /** A break in the view, at `x`, and the time it leaves out. */
  function skipped(s: Stage, c: Colours, x: number, ticks: number): void {
    if (x < 0 || x > s.width) return;
    const { ctx } = s;
    ctx.save();
    [ctx.strokeStyle, ctx.lineWidth] = [c.rule, 1];
    ctx.setLineDash([2, 3]);
    ctx.beginPath();
    ctx.moveTo(x, DETAIL + NAME);
    ctx.lineTo(x, HEIGHT);
    ctx.stroke();
    const text = `${duration(ticks)} skipped`;
    // Clear of the wire's name and of the figure's side, it comes and goes with the room for it.
    const room = Math.min(x - 52, s.width - x) - s.measure(text) / 2;
    ctx.globalAlpha = Math.min(1, Math.max(0, room / 24));
    if (room > 0) s.text(text, x, DETAIL + NAME / 2, c.ink2, "center");
    ctx.restore();
  }

  // ---- Its figures ----

  const where = () => (record.checked ? "not needed" : taken >= rec.edges ? "the end" : `${Math.floor((100 * taken) / rec.edges)}%`);

  const edgeless = (i: number) => windows[i].clock.steps.length === 0;

  function said(): void {
    const w = windows[k];
    const known = exact(k);
    const from = w.exact.restored;
    // The edges of the stretch the view has passed.
    const left = w.start + share * (w.end - w.start - reel.width);
    const passed = wires[k].reduce((n, { ticks }) => n + ticks.filter((t) => t < left).length, 0);
    find("from").textContent = known ? (from === null ? "the start" : `${(from / 1e6).toFixed(1)} ms`) : "the window";
    find("again-n").textContent = known ? count(w.again + passed) : "0";
    find("all-n").textContent = count(w.edges + passed);
    find("pass").textContent = where();
    const head = document.createElement("strong");
    head.textContent = known ? "Exact." : "Provisional.";
    const says = known && edgeless(k)
      ? "Nothing is on the wires here, so there is nothing to decode. The checkpoint still says what the next access will mean."
      : known
      ? `The decoders start as they stood at the ${from === null ? "beginning" : "flag"}, with SELECT, CSW and TAR as they were then, and take the wire from there. ${record.checked ? "The file’s decode record brought the checkpoint, so no pass had to run first." : "The pass left the checkpoint on its way."}`
      : "The pass isn’t here yet, so the decoders start cold. SWD needs nothing from before, but ADIv5 can’t know which register an access is of. When the pass arrives, the window is decoded again.";
    find("why").replaceChildren(head, ` ${says}`);
    const el = stage.canvas;
    el.setAttribute("aria-valuemin", "0");
    el.setAttribute("aria-valuemax", String(windows.length - 1));
    el.setAttribute("aria-valuenow", String(k));
    el.setAttribute("aria-valuetext", `the window at ${duration(left)}, ${known ? "exact" : "provisional"}`);
  }

  function again(): void {
    [since, taken] = [performance.now(), 0];
    said();
    stage.invalidate();
  }
  find("again").addEventListener("click", () => {
    record.checked = false;
    again();
  });
  record.addEventListener("change", again);

  /** Sends the view to where `px` lies along the recording. */
  const point = (px: number) => {
    const t = Math.min(rec.length - 1, Math.max(0, (px / stage.width) * rec.length));
    const i = Math.max(0, windows.findIndex(({ over }) => t < over[1]));
    const [a, b] = windows[i].over;
    send(i, (t - a) / (b - a));
  };
  /** Where a drag that began on the recording has come to; null for one on the wires. */
  let held: number | null = null;
  navigate(stage, {
    grabs: (x, y) => {
      held = y <= FLAGS + LINE + AXIS ? x : null;
      if (held !== null) point(x);
      return true;
    },
    pan: (dx) => {
      if (held !== null) return point((held += dx));
      going = false;
      reel.slide((-dx / stage.width) * reel.width);
      [k, share] = reel.where();
      said();
      stage.invalidate();
    },
    zoom: () => {},
    hover: (_, y) => (stage.canvas.style.cursor = y <= FLAGS + LINE + AXIS ? "ew-resize" : "grab"),
  });
  stage.canvas.addEventListener("pointerup", () => (held = null));
  stage.canvas.addEventListener("keydown", (e) => {
    const by = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1, PageUp: 5, PageDown: -5, End: 999, Home: -999 }[e.key];
    if (by === undefined || e.ctrlKey || e.metaKey || e.altKey) return;
    e.preventDefault();
    send(k + by, 0.5);
  });
  said();
}

/** The items a view shows of `taken`, each with its lane in its decoder's row. */
function lay(taken: Taken): { item: Taken["items"][number]; lane: number }[] {
  return [0, 1, 2].flatMap((a) => {
    const items = taken.items.filter((i) => i.a === a && i.kind !== "context");
    const lane = lanes(items, a === 0 ? 1 : 2);
    return items.map((item, n) => ({ item, lane: lane[n] }));
  });
}
