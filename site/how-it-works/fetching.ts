// The fetching figure: a 13.3 MB file, and the few of its bytes each view asks for. The wires are
// drawn from what has landed, coarse at first; ribbons join the time each part holds to its place in
// the file. Each wire has its colour, on its row and its ribbons, and a lane of the file's bar, tinted
// where its own bytes lie. What is asked for is reader.ts's, held to the web reader's own requests; only the link's
// speed is made up.

import { timeAxis } from "../../web/src/render/axis.ts";
import { digitalFromEdges, digitalFromLevels } from "../../web/src/render/columns.ts";
import { FIRST_READ, needs, reads, requests, serves, size, type Part, type Tile } from "./reader.ts";
import { Span } from "./span.ts";
import { count, figures, FIGURES, flags, navigate, Stage, still, type Colours } from "./stage.ts";
import type { Recording, Spot } from "./trace.ts";
import { painter, TIMEBASE } from "./wave.ts";

const FLAGS = 20;
const NAME = 20;
const WAVE = 32;
const ROW = NAME + WAVE + 6;
const AXIS = 22;
const RIBBONS = 118;
/** A wire's lane of the file's bar, and the gap between two. */
const LANE = 13;
const BETWEEN = 2;
const FILE = 3 * LANE + 2 * BETWEEN;
const FOOT = 42;
/** The narrowest window, in ticks. */
const NARROWEST = 200;
/** The narrowest away from the flags, where the page has buckets alone: narrower, they'd say nothing. */
const UNFLAGGED = 4e6;

/** A part of the file asked for: and when it lands. */
interface Fetched extends Part {
  readonly lands: number;
}

/** One view's requests, and the tiles its channels' rows draw from once they land. */
interface Batch {
  readonly tiles: ReadonlyMap<number, Tile>;
  readonly lands: number;
}

export function fetching(root: HTMLElement, recording: Recording): void {
  const find = <T extends HTMLElement>(name: string) => root.querySelector<T>(`[data-part="${name}"]`)!;
  const { head, channels } = recording;
  const link = find<HTMLSelectElement>("link");

  /** When the reader opened the file, and when its end landed. */
  let [opened, first] = [0, 0];
  let fetched = new Map<number, Fetched>();
  let tiles: (Tile | null)[] = channels.map(() => null);
  let batches: Batch[] = [];
  let columns = 700;
  /** The last view's rounds, for the table. */
  let last = { open: true, pages: [] as [number, number][], data: [] as [number, number][], blocks: false };

  /** The link picked: its bits a second, and a round trip in ms. */
  const speed = () => {
    const { rate, trip } = link.selectedOptions[0].dataset;
    return { rate: Number(rate), trip: Number(trip) };
  };
  const trip = (bytes: number) => speed().trip + (8e3 * bytes) / speed().rate;

  function open(): void {
    opened = performance.now();
    first = opened + trip(FIRST_READ);
    fetched = new Map();
    tiles = channels.map(() => null);
    batches = [];
    last = { open: true, pages: [], data: [], blocks: false };
    table();
    stage.invalidate();
  }

  /** Asks for what the window lacks, as the reader's rows do: nothing where what a row holds, or
   * has on its way, serves it. */
  function ask(now: number): void {
    if (now < first) return;
    const per = span.width / columns;
    const wanted = channels.flatMap((t, c) => {
      const coming = batches.flatMap((b) => b.tiles.get(c) ?? []);
      return [tiles[c], ...coming].some((x) => x && serves(x, t, span.from, span.to, per)) ? [] : [c];
    });
    if (wanted.length === 0) return;
    const [lo, hi] = reads(span.from, span.to, head.length);
    const tile = (c: number): Tile => ({ level: channels[c].pick(per), start: lo, end: hi, asked: per });
    const wants = wanted.map((c) => needs(channels[c], c, lo, hi, per));
    const lacking = (parts: Part[]) => parts.filter((p) => !fetched.has(p.from));
    const [pages, parts] = [lacking(wants.flatMap((w) => w.pages)), lacking(wants.flatMap((w) => w.parts))];
    const [asked, data] = [requests(pages), requests(parts)];
    const opening = tiles.every((t) => t === null) && batches.length === 0;
    // A round trip for the pages, then one for what they place; parts on their way land in their time.
    let at = now;
    if (pages.length) at += trip(size(asked));
    for (const p of pages) fetched.set(p.from, { ...p, lands: at });
    if (parts.length) at += trip(size(data));
    for (const p of parts) fetched.set(p.from, { ...p, lands: at });
    const waits = wants.flatMap((w) => [...w.pages, ...w.parts]).map((p) => fetched.get(p.from)!.lands);
    batches.push({ tiles: new Map(wanted.map((c) => [c, tile(c)])), lands: Math.max(at, ...waits) });
    if (asked.length + data.length > 0 || opening) {
      last = { open: opening, pages: asked, data, blocks: parts.some((p) => p.kind === "block") };
      table();
    }
  }

  // ---- Where each wire's bytes lie ----

  /** Each wire's blocks and overview blocks, as ranges of the file. */
  const own = channels.map(({ head: { blocks, levels } }) => [
    ...blocks.map(([, at, n]) => [at, at + n] as const),
    ...levels.flatMap((l) => l.rows.map(([, , at, n]) => [at, at + n] as const)),
  ]);
  const owned = own.map(size);

  const map = document.createElement("canvas");
  let mapped = "";

  /** The bar's lanes, each a pixel as strong as the share of its bytes that are the wire's. */
  function lanes(width: number, c: Colours): HTMLCanvasElement {
    const drawn = `${width} ${c.wires.join(" ")}`;
    if (drawn === mapped) return map;
    mapped = drawn;
    [map.width, map.height] = [width, channels.length];
    const ink = map.getContext("2d")!;
    const per = head.bytes / width;
    own.forEach((ranges, k) => {
      const share = new Float64Array(width);
      for (const [a, b] of ranges) {
        for (let i = Math.floor(a / per); i < width && i * per < b; i++) share[i] += (Math.min(b, (i + 1) * per) - Math.max(a, i * per)) / per;
      }
      ink.fillStyle = c.wires[k];
      share.forEach((s, i) => {
        ink.globalAlpha = 0.42 * Math.min(1, s);
        if (s > 0) ink.fillRect(i, k, 1, 1);
      });
    });
    return map;
  }

  // ---- Drawing ----

  const stage: Stage = new Stage(find<HTMLCanvasElement>("view"), FLAGS + channels.length * ROW + AXIS + RIBBONS + FILE + FOOT, (s, c) => {
    const now = performance.now();
    columns = Math.min(1600, Math.round(s.width * s.dpr));
    ask(now);
    for (const b of batches) if (b.lands <= now) for (const [k, t] of b.tiles) tiles[k] = t;
    batches = batches.filter((b) => b.lands > now);
    wires(s, c, now);
    file(s, c, now);
    // Until everything asked for has landed, each frame may show something new; the whole file's
    // progress goes on as long as it would take.
    if (batches.length > 0 || now < first || (!still() && now < opened + trip(head.bytes))) s.invalidate();
  });

  const rowAt = (k: number) => FLAGS + k * ROW;
  const AXIS_AT = rowAt(channels.length);
  const xOf = (s: Stage, tick: number) => ((tick - span.from) / span.width) * s.width;
  const FILE_AT = AXIS_AT + AXIS + RIBBONS;

  function wires(s: Stage, c: Colours, now: number): void {
    const { ctx } = s;
    const per = span.width / columns;
    const grid = { x0: span.from, per, count: columns };
    channels.forEach((t, k) => {
      const named = rowAt(k) + NAME / 2;
      const y = rowAt(k) + NAME;
      ctx.fillStyle = c.wires[k];
      ctx.fillRect(0, named - 1.5, 12, 3);
      s.text(t.name, 18, named, c.ink);
      s.text(s.width < 460 ? kb(owned[k]) : `${kb(owned[k])} of the file`, 24 + s.measure(t.name), named, c.ink2);
      ctx.fillStyle = c.raised;
      ctx.fillRect(0, y, s.width, WAVE);
      if (now < first) {
        s.text("nothing read yet", s.width, named, c.ink2, "right");
        return;
      }
      const row = { top: Math.round(y * s.dpr), h: Math.round(WAVE * s.dpr), inset: Math.round(5 * s.dpr), lw: Math.max(1, Math.round(1.5 * s.dpr)) };
      const x = (tick: number) => Math.min(columns, Math.max(0, Math.round((tick - span.from) / per)));
      const tile = tiles[k];
      const [a, b] = tile ? [x(tile.start), x(tile.end)] : [0, 0];
      const coarsest = t.levels.length - 1;
      const layers: [number | Spot, number, number][] = [[coarsest, 0, a]];
      // Where a view takes the edges, those the page holds, at the flags, and the finest buckets beside them.
      let at = a;
      for (const spot of tile?.level === null ? t.spots : []) {
        const [s0, s1] = [Math.max(at, x(spot.from)), Math.min(b, x(spot.to))];
        if (s1 <= s0) continue;
        layers.push([0, at, s0], [spot, s0, s1]);
        at = s1;
      }
      layers.push([tile?.level ?? 0, at, b], [coarsest, b, columns]);
      ctx.save();
      // A column a device pixel, but where the figure is wider than the columns it asks for.
      ctx.setTransform(Math.round(s.width * s.dpr) / columns, 0, 0, 1, 0, 0);
      for (const [from, c0, c1] of layers) {
        if (c1 <= c0) continue;
        const cols = typeof from === "number" ? digitalFromLevels(grid, t.levels[from], 0, t.length) : digitalFromEdges(grid, from, from.from, from.to);
        painter(cols, per, row)(ctx, c.wires[k], c0, c1);
      }
      ctx.restore();
      const sharp = tile !== null && serves(tile, t, span.from, span.to, per);
      const from = !sharp ? "coarse, while more is on its way" : tile.level === null ? "from its edges" : `from ${tile.level === coarsest ? "the end of the file" : "its buckets"}`;
      s.text(from, s.width, named, c.ink2, "right");
    });
    flags(s, spots, (tick) => xOf(s, tick), FLAGS, c.ink);
    for (const t of timeAxis(span.from, span.to, s.width, TIMEBASE, (l) => s.measure(l, FIGURES), 22).ticks) {
      ctx.fillStyle = c.rule;
      ctx.fillRect(Math.round(t.x), AXIS_AT - 4, 1, 5);
      s.text(t.label, t.x, AXIS_AT + 9, c.ink2, "center", FIGURES);
    }
  }

  function file(s: Stage, c: Colours, now: number): void {
    const { ctx } = s;
    const x = (byte: number) => (byte / head.bytes) * s.width;
    const time = (tick: number) => Math.min(s.width + 40, Math.max(-40, xOf(s, tick)));
    const laneAt = (k: number) => FILE_AT + k * (LANE + BETWEEN);
    const bar = lanes(Math.round(s.width * s.dpr), c);
    ctx.imageSmoothingEnabled = false;
    channels.forEach((_, k) => {
      ctx.fillStyle = c.raised;
      ctx.fillRect(0, laneAt(k), s.width, LANE);
      ctx.drawImage(bar, 0, k, bar.width, 1, 0, laneAt(k), s.width, LANE);
    });
    const decode = head.records.find(([kind]) => kind === 192);
    if (decode) {
      // The decode record, which a view of the wires alone never asks for.
      ctx.save();
      ctx.beginPath();
      ctx.rect(x(decode[1]), FILE_AT, x(decode[2]) - x(decode[1]), FILE);
      ctx.clip();
      ctx.strokeStyle = c.rule;
      ctx.lineWidth = 1;
      ctx.beginPath();
      for (let k = x(decode[1]) - FILE; k < x(decode[2]); k += 5) {
        ctx.moveTo(k, FILE_AT + FILE);
        ctx.lineTo(k + FILE, FILE_AT);
      }
      ctx.stroke();
      ctx.restore();
    }
    // Every part the view is drawn from is joined to its time, whether this view asked for it or found it.
    const used = new Set<number>();
    if (now >= first) {
      const [lo, hi] = reads(span.from, span.to, head.length);
      channels.forEach((t, k) => needs(t, k, lo, hi, span.width / columns).parts.forEach((p) => used.add(p.from)));
    }
    const parts = [...fetched.values()].sort((a, b) => Number(used.has(a.from)) - Number(used.has(b.from)));
    // At the top every wire's ribbons cover the same time, so they come into their colour on the way down.
    // The colours are #rrggbb, as the tokens are.
    const fades = c.wires.map((colour) => {
      const fade = ctx.createLinearGradient(0, AXIS_AT + AXIS, 0, FILE_AT);
      for (const [at, alpha] of [[0, "0a"], [0.45, "1f"], [1, "8c"]] as const) fade.addColorStop(at, colour + alpha);
      return fade;
    });
    ctx.save();
    ctx.beginPath();
    ctx.rect(0, AXIS_AT + AXIS, s.width, RIBBONS + FILE);
    ctx.clip();
    for (const p of parts) {
      const landed = now >= p.lands;
      const drawn = used.has(p.from);
      const [f0, f1] = [x(p.from), Math.max(x(p.to), x(p.from) + 1.5)];
      if (drawn) {
        const [t0, t1] = [time(p.start), time(p.end)];
        const [y0, y1] = [AXIS_AT + AXIS, FILE_AT];
        const mid = (y0 + y1) / 2;
        ctx.beginPath();
        ctx.moveTo(t0, y0);
        ctx.bezierCurveTo(t0, mid, f0, mid, f0, y1);
        ctx.lineTo(f1, y1);
        ctx.bezierCurveTo(f1, mid, Math.max(t1, t0 + 1), mid, Math.max(t1, t0 + 1), y0);
        ctx.closePath();
        // Past the lanes above its own.
        ctx.rect(f0, FILE_AT, f1 - f0, laneAt(p.channel) - FILE_AT);
        [ctx.fillStyle, ctx.strokeStyle, ctx.lineWidth] = [fades[p.channel], c.wires[p.channel], 0.75];
        ctx.globalAlpha = landed ? 1 : 0.45;
        ctx.fill();
        ctx.globalAlpha = landed ? 0.7 : 0.3;
        ctx.stroke();
      }
      ctx.fillStyle = c.wires[p.channel];
      ctx.globalAlpha = landed ? (drawn ? 1 : 0.7) : 0.5;
      ctx.fillRect(f0, laneAt(p.channel), f1 - f0, LANE);
    }
    ctx.restore();
    ctx.globalAlpha = 1;
    // The end of the file, read first: thinner than it could be seen at, so three pixels at least.
    const tail = Math.min(x(head.bytes - FIRST_READ), s.width - 3);
    ctx.fillStyle = now >= first ? c.ink : c.rule;
    ctx.fillRect(tail, FILE_AT - 6, s.width - tail, FILE + 6);
    s.label("the last 32 KiB", s.width, FILE_AT - 15, c.ink, c.surface, "right");

    // How much a reader that wanted the whole file first would have by now.
    const got = Math.min(1, Math.max(0, (now - opened - speed().trip) / (trip(head.bytes) - speed().trip)));
    ctx.fillStyle = c.hair;
    ctx.fillRect(0, FILE_AT + FILE + 6, s.width, 2);
    ctx.fillStyle = c.rule;
    ctx.fillRect(0, FILE_AT + FILE + 6, s.width * got, 2);
    s.text(`the file, ${count(head.bytes)} bytes`, 0, FILE_AT + FILE + 22, c.ink2);
    const says = got >= 1 ? "a full download would be done" : `a full download: ${Math.floor(got * 100)}%`;
    s.text(says, s.width, FILE_AT + FILE + 22, c.ink2, "right");
  }

  // ---- Its figures ----

  const kb = (bytes: number) => (bytes < 1000 ? `${bytes} B` : bytes < 999_500 ? `${figures(bytes / 1e3)} KB` : `${figures(bytes / 1e6)} MB`);
  const ms = (t: number) => (t < 999.5 ? `${Math.round(t)} ms` : `${figures(t / 1e3)} s`);

  function table(): void {
    const put = (name: string, ranges: readonly (readonly [number, number])[]) => {
      find(`${name}-n`).textContent = String(ranges.length);
      find(`${name}-b`).textContent = kb(size(ranges));
    };
    put("open", last.open ? [[head.bytes - FIRST_READ, head.bytes]] : []);
    put("page", last.pages);
    put("data", last.data);
    find("data-name").textContent = last.blocks ? "Edges and buckets" : "Overview buckets";
    const total = FIRST_READ + [...fetched.values()].reduce((n, p) => n + p.to - p.from, 0);
    find("total").textContent = kb(total);
    find("share").textContent = `${((100 * total) / head.bytes).toFixed(2)}%`;
    find("first").textContent = ms(trip(FIRST_READ));
    find("all").textContent = ms(trip(head.bytes));
  }

  const { spots } = recording.spotted;
  const note = find("note");

  /** A window narrower than the page's buckets can show goes to the flag it is at, and stays there;
   * away from the flags it stops short, and the figure says why. */
  function hold(from: number, width: number): [number, number] {
    const middle = from + width / 2;
    const at = spots.reduce((a, b) => (Math.abs(b.middle - middle) < Math.abs(a.middle - middle) ? b : a));
    const near = from >= at.from - 4 * width && from + width <= at.to + 4 * width;
    const free = width >= UNFLAGGED;
    note.toggleAttribute("data-shown", !free && !near);
    if (free) return [from, width];
    if (near) return [Math.min(at.to - width, Math.max(at.from, from)), width];
    return [span.width === UNFLAGGED ? span.from : middle - UNFLAGGED / 2, UNFLAGGED];
  }

  const span: Span = new Span(head.length, NARROWEST, () => stage.invalidate(), hold);
  find("open").addEventListener("click", () => {
    span.stop();
    span.set(0, head.length);
    open();
  });
  find("whole").addEventListener("click", () => span.glide(head.length / 2, head.length, 1200));
  find("dive").addEventListener("click", () => {
    const inside = spots.map((s) => s.middle).filter((t) => t > span.from && t < span.to);
    span.glide(span.width >= head.length ? spots[1].middle : (inside[0] ?? span.from + span.width / 2), Math.max(NARROWEST, span.width / 30), 1400);
  });
  link.addEventListener("change", open);
  navigate(stage, {
    pan: (dx) => span.pan(-dx / stage.width),
    zoom: (f, x) => span.zoom(f, x / stage.width),
    tap: (x, y) => {
      const flag = spots.map((s) => ({ s, off: Math.abs(xOf(stage, s.middle) - x) })).sort((a, b) => a.off - b.off)[0];
      if (y < FLAGS + 6 && flag.off < 22) span.glide(flag.s.middle, 20_000, 2400);
    },
  });
  stage.canvas.addEventListener("keydown", (e) => span.key(e));
  open();
}
