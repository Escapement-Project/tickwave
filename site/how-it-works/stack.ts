// The decoders figure: a real passage of SWD, slid along under a playhead, and what three decoders
// stacked on it make of it: SWD's transfers from the wire, ADIv5's accesses from the transfers,
// MEM-AP's memory reads from the accesses. Each item shows from the edge that lets its decoder say
// it, and tapped, it says what it comes from.

import { timeAxis } from "../../web/src/render/axis.ts";
import { box, BOX, edgesOf, lanes, shorter, wire, type Passage, type StackItem, type State } from "./decoded.ts";
import { animate, duration, FIGURES, navigate, Stage, still, type Colours } from "./stage.ts";
import { TIMEBASE } from "./wave.ts";

const NAME = 21;
const WIRE = 26;
const PART = 20;
const GAP = 8;
const WIRES = 2 * (NAME + WIRE) + GAP;
const SWD_AT = WIRES + 22;
const ADI_AT = SWD_AT + NAME + PART + BOX + 4 + GAP;
const MEM_AT = ADI_AT + NAME + 2 * (BOX + 3) + GAP;
const HEIGHT = MEM_AT + NAME + 2 * (BOX + 3);
/** Where the playhead stands across the figure. */
const HEAD = 0.74;
/** How long the wires cover most of the way to where a key or the slider sent them, in ms. */
const SETTLE = 70;
/** Past this many ticks without an edge, the slider and Play go through what is left of the wait at
 * `HURRY` times the rate. */
const WAIT = 400;
const HURRY = 6;

export function stack(root: HTMLElement, passage: Passage): void {
  const find = <T extends HTMLElement>(name: string) => root.querySelector<T>(`[data-part="${name}"]`)!;
  const { from, to, items, elsewhere } = passage;
  const [clock, data] = [edgesOf(passage.clock, from), edgesOf(passage.data, from)];
  /** Every tick at which a wire changes: what the arrow keys step between. */
  const ticks = [...new Set([from, ...clock.ticks, ...data.ticks])].sort((a, b) => a - b);
  const of = new Map(items.map((i) => [i.id, i]));
  const transfers = items.filter((i) => i.kind === "transfer");
  const rows = [transfers, items.filter((i) => i.a === 1), items.filter((i) => i.a === 2)];
  const lane = new Map(rows.slice(1).flatMap((r) => lanes(r.map((i) => i.states[i.states.length - 1]), 2).map((l, k) => [r[k].id, l] as const)));

  /** The slider's scale, by the tick: a long wait takes less of it. */
  const paced: [tick: number, along: number][] = [[from, 0]];
  for (const t of [...ticks, to]) {
    const [last, along] = paced[paced.length - 1];
    const wait = t - last;
    if (wait > WAIT) paced.push([last + WAIT, along + WAIT]);
    if (wait > 0) paced.push([t, along + Math.min(wait, WAIT) + Math.max(0, wait - WAIT) / HURRY]);
  }
  const length = paced[paced.length - 1][1];
  /** `v` on one side of the scale, read off the other. */
  const read = (v: number, a: 0 | 1, b: 0 | 1) => {
    const k = Math.max(1, paced.findIndex((p) => p[a] >= v));
    const [p, q] = [paced[k - 1], paced[k]];
    return p[b] + ((v - p[a]) / (q[a] - p[a])) * (q[b] - p[b]);
  };

  /** The tick under the playhead, any and not only an edge's, and the one it is on its way to. */
  let [head, goal] = [from, from];
  let [going, moved] = [false, 0];
  let chosen: StackItem | null = null;
  let camera = from;
  let stop: (() => void) | null = null;
  const now = () => head;
  const width = () => (stage.width < 520 ? 2_700 : 4_700);

  /** `i` as its decoder has it at the playhead; null before it says anything of it. */
  const state = (i: StackItem): State | null => i.states.findLast((s) => s.at <= now()) ?? null;

  /** What the figure explains: the item tapped, else the newest the highest decoder has closed. */
  function focus(): StackItem | null {
    if (chosen && state(chosen)) return chosen;
    const closed = [...rows[0], ...rows[1], ...rows[2]].filter((i) => state(i)?.end != null);
    const last = Math.max(...closed.map((i) => i.states[i.states.length - 1].at));
    return closed.findLast((i) => i.states[i.states.length - 1].at === last) ?? null;
  }

  /** Puts tick `t` under the playhead. */
  function go(t: number): void {
    head = goal = Math.min(to, Math.max(from, t));
    going = false;
    show();
  }

  /** Slides to tick `t`. */
  function glide(t: number): void {
    if (still()) return go(t);
    goal = Math.min(to, Math.max(from, t));
    if (!going) [going, moved] = [true, performance.now()];
    stage.invalidate();
  }

  function show(): void {
    chosen = null;
    if (document.activeElement !== scrub || !going) scrub.value = String((read(head, 0, 1) / length) * Number(scrub.max));
    said();
    stage.invalidate();
  }

  // ---- Drawing ----

  const xOf = (tick: number) => ((tick - camera) / width()) * stage.width;

  const stage: Stage = new Stage(find<HTMLCanvasElement>("tracks"), HEIGHT, (s, c) => {
    const { ctx } = s;
    const w = width();
    if (going) {
      const t = performance.now();
      const left = goal - head;
      going = Math.abs(left) > w / 2000;
      head = going ? head + left * (1 - Math.exp(-Math.min(50, t - moved) / SETTLE)) : goal;
      moved = t;
      show();
    }
    camera = head - w * HEAD;
    const line = s.width * HEAD;
    const lit = focus();

    const drives = transfers.flatMap((t) => t.what.fields.filter((f) => f[4] === "target").map(([, , a, b]) => [a, b] as const));
    const spans: [number, number, string, number][] = [];
    const cut = (a: number, b: number, colour: string) => {
      if (Math.min(b, now()) > a) spans.push([a, Math.min(b, now()), colour, 1]);
      if (b > now()) spans.push([Math.max(a, now()), b, colour, 0.22]);
    };
    let edge = from;
    for (const [a, b] of drives) {
      cut(edge, a, c.ink);
      cut(a, b, c.target);
      edge = b;
    }
    cut(edge, to, c.ink);

    // What the focus's value is made of, on the wire.
    const source = lit && valueOf(lit);
    s.text("SWCLK", 0, NAME / 2, c.ink);
    s.text("SWDIO", 0, NAME + WIRE + NAME / 2, c.ink);
    const probe = "from the probe";
    const target = "from the target";
    s.text(target, s.width, NAME / 2, c.ink2, "right");
    let x = s.width - s.measure(target) - 18;
    ctx.fillStyle = c.target;
    ctx.fillRect(x, NAME / 2 - 1, 12, 3);
    s.text(probe, x - 14, NAME / 2, c.ink2, "right");
    x -= 14 + s.measure(probe) + 18;
    ctx.fillStyle = c.ink;
    ctx.fillRect(x, NAME / 2 - 1, 12, 3);
    for (const y of [NAME, 2 * NAME + WIRE]) {
      const [a, b] = [Math.max(0, xOf(from)), Math.min(s.width, xOf(to))];
      ctx.fillStyle = c.raised;
      ctx.fillRect(a, y, b - a, WIRE);
    }
    if (source) {
      ctx.fillStyle = c.lume;
      ctx.fillRect(xOf(source[0]), 2 * NAME + WIRE, xOf(source[1]) - xOf(source[0]), WIRE);
    }
    wire(s, clock, [from, to], camera, w, NAME, WIRE, [[from, now(), c.ink, 1], [now(), to, c.ink, 0.22]]);
    wire(s, data, [from, to], camera, w, 2 * NAME + WIRE, WIRE, spans);
    // The passage's own times, from its start.
    for (const t of timeAxis(camera - from, camera - from + w, s.width, TIMEBASE, (l) => s.measure(l, FIGURES), 22).ticks) {
      if (t.tick >= 0 && t.tick <= to - from) s.text(t.label, t.x, WIRES + 8, c.ink2, "center", FIGURES);
    }

    links(s, c, lit);

    s.label("SWD: transfers", 0, SWD_AT + NAME / 2, c.ink, c.surface);
    s.label("ADIv5: register accesses", 0, ADI_AT + NAME / 2, c.ink, c.surface);
    s.label("MEM-AP: memory accesses", 0, MEM_AT + NAME / 2, c.ink, c.surface);
    for (const t of transfers) parts(s, c, t);
    for (const i of rows.flat()) {
      const st = state(i);
      if (!st) continue;
      const open = st.end === null;
      box(s, c, xOf(st.start), open ? line : xOf(st.end!), place(i), open ? [`${st.label}, no value yet`, st.label] : shorter(st.label), { open, lit: i === lit });
    }
    ctx.fillStyle = c.ink;
    ctx.fillRect(Math.round(line) - 0.5, NAME, 1.5, s.height - NAME);
  });

  /** The top of an item's box. */
  const place = (i: StackItem) => (i.a === 0 ? SWD_AT + NAME + PART : (i.a === 1 ? ADI_AT : MEM_AT) + NAME + (lane.get(i.id) ?? 0) * (BOX + 3));

  /** The parts of transfer `t`'s frame read so far. */
  function parts(s: Stage, c: Colours, t: StackItem): void {
    const { ctx } = s;
    for (const [name, value, a, b] of t.what.fields) {
      if (!["request", "ack", "data"].includes(name) || a >= now()) continue;
      const [x0, x1] = [xOf(a), xOf(Math.min(b, now()))];
      ctx.fillStyle = c.read;
      ctx.globalAlpha = 0.75;
      ctx.fillRect(x0 + 0.5, SWD_AT + NAME + 12, x1 - x0 - 1, 3);
      ctx.globalAlpha = 1;
      const text = b > now() ? "" : name === "ack" ? value : name;
      if (text && s.measure(text, FIGURES) < xOf(b) - xOf(a) + 14) s.label(text, (xOf(a) + xOf(b)) / 2, SWD_AT + NAME + 4, c.ink2, c.surface, "center", FIGURES);
    }
  }

  /** Where on the wire an item's value lies. */
  function valueOf(i: StackItem): [number, number] | null {
    if (state(i)?.end == null) return null;
    const f = i.what.fields.find(([n]) => n === "value" || n === "data");
    if (f) return [f[2], f[3]];
    const access = i.what.links.find(([r]) => r === "access")?.[1];
    return access ? valueOf(of.get(access)!) : null;
  }

  /** Lines from the focus to what it comes from, down to the transfers. */
  function links(s: Stage, c: Colours, lit: StackItem | null): void {
    if (!lit) return;
    const { ctx } = s;
    const seen = new Set<string>();
    [ctx.strokeStyle, ctx.lineWidth] = [c.read, 2];
    const middle = (i: StackItem) => {
      const st = state(i)!;
      const [a, b] = [xOf(st.start), xOf(st.end ?? now())];
      return (Math.max(0, a) + Math.min(s.width, b)) / 2;
    };
    const follow = (i: StackItem) => {
      for (const [role, id] of i.what.links) {
        const up = of.get(id);
        if (seen.has(i.id + id) || (role !== "access" && role !== "request" && role !== "data" && role !== "transfer" && i !== lit)) continue;
        seen.add(i.id + id);
        if (!up || up.kind === "wait-run" || !state(up)) continue;
        const [x0, y0, x1, y1] = [middle(i), place(i) + (up.a < i.a ? 0 : BOX / 2), middle(up), place(up) + (up.a < i.a ? BOX : BOX / 2)];
        ctx.beginPath();
        ctx.moveTo(x0, y0);
        ctx.bezierCurveTo(x0, (y0 + y1) / 2, x1, (y0 + y1) / 2, x1, y1);
        ctx.stroke();
        if (up.a < i.a) follow(up);
      }
    };
    follow(lit);
    // From the transfers up to the bits of the value.
    const v = valueOf(lit);
    if (!v) return;
    const holder = transfers.find((t) => t.states[0].start <= v[0] && v[1] <= t.states[0].end!)!;
    const x = (xOf(v[0]) + xOf(v[1])) / 2;
    ctx.beginPath();
    ctx.moveTo(middle(holder), place(holder));
    ctx.bezierCurveTo(middle(holder), WIRES + 30, x, WIRES + 30, x, WIRES - GAP);
    ctx.stroke();
  }

  // ---- What each decoder holds, and why an item says what it does ----

  const mind = (k: number, lines: readonly string[]) => {
    const el = find(`mind-${k}`);
    // Most moves change nothing here.
    if (el.textContent !== lines.join("")) el.replaceChildren(...lines.map((l) => Object.assign(document.createElement("span"), { textContent: l })));
  };
  /** How long before the passage's start something it leans on was. */
  const before = (role: string) => {
    const id = items.flatMap((i) => i.what.links).find(([r]) => r === role)![1];
    return elsewhere[id];
  };
  const [select, csw] = [before("context"), before("increment from")];
  const ago = (tick: number) => duration(now() - tick);

  function said(): void {
    const t = transfers.find((x) => x.states[0].start <= now() && now() < x.states[0].at);
    if (t) {
      const got = t.what.bits.filter(([, tick]) => tick <= now()).map(([v]) => v);
      const part = [...t.what.fields].findLast(([, , a]) => a <= now())?.[0] ?? "request";
      const says: Record<string, string> = { request: "the request", trn: "the turnaround", ack: "the acknowledge", trn2: "the turnaround", data: "the data", parity: "the parity", idle: "the idle bits" };
      mind(0, [`a frame, at ${says[part]}`, `${got.length} bits, ${got.slice(-8).join("")} last`]);
    } else mind(0, ["nothing", "between frames"]);
    const waiting = rows[1].findLast((i) => state(i) && state(i)!.end === null);
    mind(1, [`SELECT ${select.label.split(" ").pop()}, ${ago(select.start)} old`, waiting ? "a read waiting for its value" : "no read waiting"]);
    const written = rows[1].find((i) => i.kind === "ap-write")!;
    const accesses = rows[1].filter((i) => i.kind === "ap-read" && state(i)).length;
    const tar = state(written) ? `0x${(0x1c00 + 4 * accesses).toString(16).toUpperCase().padStart(8, "0")}` : "as it was";
    mind(2, [`TAR ${tar}, for the next access`, `CSW, to step by 4, ${ago(csw.start)} old`]);
    why();
  }

  function why(): void {
    const el = find("why");
    const i = focus();
    if (!i) {
      el.textContent = "Nothing decoded yet: the first transfer has still to end.";
      return;
    }
    const st = state(i)!;
    const link = (role: string) => {
      const id = i.what.links.find(([r]) => r === role)?.[1];
      return id ? (elsewhere[id] ?? of.get(id)?.states.at(-1) ?? null) : null;
    };
    const head = document.createElement("strong");
    head.textContent = `${st.label}.`;
    const rest: string[] = [];
    if (i.a === 0) rest.push("Read from the wire alone: SWD’s decoder needs nothing from before the frame.");
    else if (i.a === 1) {
      const data = link("data");
      if (st.end === null) rest.push("The transfer that asked for it has ended. The value that came back in it belongs to an earlier read, so this one stays open.");
      else if (data) rest.push(`Asked for by one transfer, and its value came in the next one’s data. That it is AP 0’s ${st.label.split(" ")[2]} comes from the write of SELECT, ${duration(st.start - select.start)} earlier.`);
      else if (i.kind === "ap-write") rest.push(`One transfer. That it is TAR comes from the write of SELECT, ${duration(st.start - select.start)} earlier.`);
      else rest.push("One transfer, taken again after a WAIT.");
    } else {
      const from = link("address from")!;
      rest.push(from.label.startsWith("AP write") ? `The address is from the write of TAR, ${duration(st.start - from.start)} earlier.` : `No address was on the wire: it is the read before’s, and 4 more, because the write of CSW ${duration(st.start - csw.start)} earlier said to step.`);
      rest.push("The value is the data of the transfer after the one that asked.");
    }
    const says = ` ${rest.join(" ")}`;
    if (el.textContent !== head.textContent + says) el.replaceChildren(head, says);
  }

  // ---- Moving along ----

  const scrub = find<HTMLInputElement>("scrub");
  const play = find<HTMLButtonElement>("play");
  const halt = () => {
    stop?.();
    stop = null;
    play.textContent = "Play";
  };
  scrub.addEventListener("input", () => {
    halt();
    glide(read((Number(scrub.value) / Number(scrub.max)) * length, 1, 0));
  });
  play.addEventListener("click", () => {
    if (stop) return halt();
    if (head >= to) go(from);
    const start = read(head, 0, 1);
    play.textContent = "Pause";
    const cancel = animate((1 - start / length) * 26_000, (t) => go(read(start + t * (length - start), 1, 0)), halt);
    // Under reduced motion it has ended already.
    if (play.textContent === "Pause") stop = cancel;
  });
  navigate(stage, {
    hover: () => (stage.canvas.style.cursor = "grab"),
    pan: (dx) => {
      halt();
      go(head - (dx / stage.width) * width());
    },
    zoom: () => {},
    tap: (x, y) => {
      halt();
      const hit = rows.flat().find((i) => {
        const st = state(i);
        return st && y >= place(i) && y < place(i) + BOX && x >= xOf(st.start) && x <= xOf(st.end ?? now());
      });
      if (hit) {
        chosen = hit;
        why();
        stage.invalidate();
      } else if (y < WIRES) glide(camera + (x / stage.width) * width());
    },
  });
  stage.canvas.addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    // From the edge it is already on its way to, so a held key runs on evenly.
    const next = ticks.findIndex((t) => t > goal);
    const after = next < 0 ? ticks.length : next;
    const by = { ArrowRight: after, ArrowLeft: ticks.findLastIndex((t) => t < goal), PageDown: after + 49, PageUp: after - 51 }[e.key];
    const t = { Home: from, End: to }[e.key] ?? (by === undefined ? undefined : (ticks[Math.max(0, by)] ?? to));
    if (t === undefined) return;
    e.preventDefault();
    halt();
    glide(t);
  });
  // It opens on the first memory read, whole.
  go(rows[2][0].states[0].at);
}
