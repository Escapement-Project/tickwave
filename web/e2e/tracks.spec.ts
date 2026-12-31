// A decode's tracks in <tickwave-view>, on e2e/pages/view.html: the SWD capture with its sidecar's
// `[[decode]]` table bundled, with a decode record (decoding.record.tickwave, which
// scripts/generate.ts writes with the CLI) and without (decoding.bundle.tickwave). Their rows from
// the first frame, each row's density zoomed out, boxes zoomed in, the pointer's wash and hover
// text, and a selection; SWDIO painted by who drives it, on swd-long, whose sidecar paints nothing
// itself; and a view without tables, which loads nothing of decoding.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { traceMiddle, unfold, watchKeys, wireTop } from "./rows.ts";
import { details } from "./shelf.ts";

const VIEW = "/e2e/pages/view.html";
const RECORD = "fixtures/decoding.record.tickwave";
const BUNDLE = "fixtures/decoding.bundle.tickwave";
const PLAIN = "fixtures/identify-swd.bundle.tickwave";
const LONG = "fixtures/swd-long.record.tickwave";
const LONG_PLAIN = "fixtures/swd-long.tickwave";
const CLI = "../target/release/tickwave";

test.skip(![RECORD, BUNDLE, PLAIN, LONG, LONG_PLAIN, CLI].every(existsSync), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it");

/** SWD's row with its others folded away, under its wires'. */
const TRACK = 32;
/** The capture's first read, the transfer that reads DPIDR. */
const READ = { start: 377_000_000, end: 377_150_000 };
const READ_LABEL = "Read DP 0x00: OK, 0x6BA02477";

/** Opens `src` in the view and records the canvas's height at every frame from the first drawn. */
async function open(page: Page, query: string): Promise<Locator> {
  await page.addInitScript(() => {
    const seen: string[] = [];
    (window as unknown as { heights: string[] }).heights = seen;
    const watch = () => {
      const h = document.querySelector("#v")?.shadowRoot?.querySelector<HTMLCanvasElement>(".drawing")?.style.height ?? "";
      if (h !== "" && seen[seen.length - 1] !== h) seen.push(h);
      requestAnimationFrame(watch);
    };
    requestAnimationFrame(watch);
  });
  await page.goto(`${VIEW}?open&${query}`);
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");
  await settled(view);
  return view;
}

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const heights = (page: Page) => page.evaluate(() => (window as unknown as { heights: string[] }).heights);

/** Where the canvas is on the page, and its height. */
async function canvasBox(view: Locator): Promise<{ x: number; y: number; width: number; height: number }> {
  return view.evaluate((v) => {
    const r = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.getBoundingClientRect();
    return { x: r.x, y: r.y, width: r.width, height: r.height };
  });
}

/** The canvas x of tick `t`, from the view's own mapping (`tickAt`). */
async function xOf(view: Locator, t: number): Promise<number> {
  const box = await canvasBox(view);
  return view.evaluate(
    (v, [t, box]) => {
      const at = (x: number) => (v as unknown as { tickAt(x: number): number | null }).tickAt(box.x + x)!;
      const [a, b] = [box.width * 0.4, box.width * 0.6];
      const [ta, tb] = [at(a), at(b)];
      return a + ((t - ta) / (tb - ta)) * (b - a);
    },
    [t, box] as const,
  );
}

/** The top of SWD's row in the canvas. */
const trackTop = async (view: Locator) => (await traceMiddle(view, "SWD")) - TRACK / 2;

/** The canvas's pixels in CSS-pixel rect (x, y, w, h), as [r, g, b, a] each. */
function pixels(view: Locator, x: number, y: number, w: number, h: number): Promise<number[][]> {
  return view.evaluate(
    (v, [x, y, w, h]) => {
      const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!;
      const s = c.width / c.getBoundingClientRect().width;
      const d = c.getContext("2d")!.getImageData(Math.round(x * s), Math.round(y * s), Math.max(1, Math.round(w * s)), Math.max(1, Math.round(h * s))).data;
      const out: number[][] = [];
      for (let i = 0; i < d.length; i += 4) out.push([d[i], d[i + 1], d[i + 2], d[i + 3]]);
      return out;
    },
    [x, y, w, h] as const,
  );
}

const inked = (px: number[][]) => px.filter((p) => p[3] > 40).length;

test("a view asks for a part's bits at the width a digit's ink takes in the parts row's font, and a pixel, not its advance", async ({ page }) => {
  // Each window the view asks of the decode worker, as it posts it.
  await page.addInitScript(() => {
    const asked: number[] = [];
    (window as unknown as { bits: number[] }).bits = asked;
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
      const w = (m as { op?: string; window?: { bit?: number } } | null)?.window;
      if ((m as { op?: string } | null)?.op === "window" && w?.bit !== undefined) asked.push(w.bit);
      return (post as (...a: unknown[]) => void).call(this, m, ...rest);
    } as typeof Worker.prototype.postMessage;
  });
  await page.goto(`${VIEW}?open&src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const view = page.locator("#v");
  await expect.poll(() => page.evaluate(() => (window as unknown as { bits: number[] }).bits.length), { timeout: 20_000 }).toBeGreaterThan(0);
  const bit = await page.evaluate(() => (window as unknown as { bits: number[] }).bits.at(-1)!);
  // The parts row's font: 11 px figures, as the view's palette resolves them.
  const { ink, advance } = await view.evaluate((v) => {
    const probe = document.createElement("span");
    probe.style.fontFamily = "var(--font-figures, ui-monospace, monospace)";
    v.shadowRoot!.append(probe);
    const family = getComputedStyle(probe).fontFamily;
    probe.remove();
    const ctx = document.createElement("canvas").getContext("2d")!;
    ctx.font = `400 11px ${family}`;
    const m = (d: string) => ctx.measureText(d);
    const inked = (d: string) => m(d).actualBoundingBoxLeft + m(d).actualBoundingBoxRight;
    return { ink: Math.max(inked("0"), inked("1")), advance: Math.max(m("0").width, m("1").width) };
  });
  expect(ink).toBeLessThan(advance);
  expect(bit).toBeCloseTo(ink + 1, 5);
});

test("a decoded view lays its tracks out from its first frame, and its height holds to settled", async ({ page }) => {
  for (const query of [`src=${RECORD}`, `src=${BUNDLE}`, `src=${RECORD}&window=${READ.start}%20${READ.end}`]) {
    await page.goto("about:blank");
    await open(page, query);
    const seen = await heights(page);
    expect(seen, query).toHaveLength(1);
  }
  // The same capture and sidecar lane without tables: the decoder's row is what the decode adds.
  await page.goto("about:blank");
  await open(page, `src=${PLAIN}`);
  const plain = parseFloat((await heights(page))[0]);
  await page.goto("about:blank");
  await open(page, `src=${RECORD}`);
  expect(parseFloat((await heights(page))[0])).toBe(plain + TRACK);
});

test("panned by half a window at a time, each of cJTAG's frames keeps the lane it took while it stays in view", async ({ page }) => {
  // Each item's lanes, answer after answer, as the decode worker gives them to the tracks: its
  // replies to a window and the answers it pushes. One as it was in the answer before is a number
  // there, its lane among the rest.
  await page.addInitScript(() => {
    const laid: Record<string, { lanes: number[]; second: boolean }> = {};
    (window as unknown as { laid: typeof laid }).laid = laid;
    const Real = window.Worker;
    window.Worker = class extends Real {
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        if (!String(url).includes("decode")) return;
        this.addEventListener("message", (e: MessageEvent) => {
          const answer: unknown = e.data?.lanes;
          if (!Array.isArray(answer)) return;
          for (const l of answer as { analysis?: number; deriving?: boolean; items?: ({ key: unknown; lane: number | null; row: number } | number)[] }[]) {
            if (l?.deriving === undefined) continue;
            for (const i of l.items ?? []) {
              if (typeof i === "number" || i.lane === null) continue;
              const at = (laid[`${l.analysis} ${JSON.stringify(i.key)}`] ??= { lanes: [], second: false });
              if (at.lanes.at(-1) !== i.lane) at.lanes.push(i.lane);
              at.second ||= i.lane > i.row;
            }
          }
        });
      }
    };
  });
  const view = await open(page, "src=fixtures/cjtag.record.tickwave&window=12000%2014000");
  await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), readFileSync("fixtures/cjtag.recipe.toml", "utf8"));
  // The recording has no tables of its own: until the recipe's are bound, there is nothing for
  // settled() to wait for, and the steps would pass before a decode answers for any of them.
  await expect.poll(() => page.evaluate(() => Object.keys((window as unknown as { laid: object }).laid).length), { timeout: 20_000 }).toBeGreaterThan(0);
  await settled(view);
  await view.locator(".plot").focus();
  for (let k = 0; k < 6; k++) {
    await page.keyboard.press("Shift+ArrowRight");
    await settled(view);
  }
  const laid = await page.evaluate(() => (window as unknown as { laid: Record<string, { lanes: number[]; second: boolean }> }).laid);
  const seen = Object.entries(laid);
  expect(seen.filter(([, l]) => l.second).length, "items on their row's second lane").toBeGreaterThan(5);
  expect(seen.filter(([, l]) => l.lanes.length > 1).map(([k, l]) => `${k}: ${l.lanes.join(", ")}`)).toEqual([]);
});

test("zoomed out, a track draws how many items start where; zoomed in, each item's box", async ({ page }) => {
  const view = await open(page, `src=${RECORD}`);
  const top = await trackTop(view);
  // The capture's SWD traffic is all between 376 and 390 ms.
  const [x376, x390, x100, x500] = await Promise.all([376_000_000, 390_000_000, 100_000_000, 500_000_000].map((t) => xOf(view, t)));
  expect(inked(await pixels(view, x376, top, x390 - x376, 24))).toBeGreaterThan(20);
  expect(inked(await pixels(view, x100 - 20, top, 40, 24))).toBe(0);
  expect(inked(await pixels(view, x500 - 20, top, 40, 24))).toBe(0);

  await view.evaluate((v, w) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(w.start, w.end), READ);
  await settled(view);
  // The pointer on the read's box: its label and time.
  const box = await canvasBox(view);
  const x = await xOf(view, 377_120_000);
  const y = (await trackTop(view)) + 12;
  await page.mouse.move(box.x + x, box.y + y);
  const reading = view.locator(".reading");
  await expect(reading).toBeVisible();
  const lines = await reading.locator("div").allTextContents();
  expect(lines[0]).toBe(READ_LABEL);
  expect(lines[1]).toMatch(/^377\.09/);
});

test("zoomed out, a UART's row says its lines, in which the pointer and a click find the byte; a double click zooms to it, among its letters", async ({ page }) => {
  await page.setViewportSize({ width: 700, height: 600 });
  await watchKeys(page);
  const view = await open(page, "src=fixtures/uart.tickwave");
  await view.evaluate((v) => void ((v as unknown as { recipe: string }).recipe = '[[decode]]\nid = "tx"\ndecoder = "uart"\nversion = 1\ninputs = { line = "TX" }\nsettings = { data = 8 }\n'));
  const words = () => view.evaluate((v) => (window as unknown as { drawn: WeakMap<Element, { text: string }[]> }).drawn.get(v.shadowRoot!.querySelector(".drawing")!)?.map((d) => d.text));
  await expect.poll(words, { timeout: 20_000 }).toEqual(expect.arrayContaining(["hello from TX\\n", "\\tand a tab\\n"]));
  await settled(view);
  // The "f", after six bytes of ten bits each from 100 µs on.
  const bit = 1e9 / 115_200;
  const [start, end] = [100_000 + 60 * bit, 100_000 + 70 * bit];
  const box = await canvasBox(view);
  const at = [box.x + (await xOf(view, (start + end) / 2)), box.y + (await traceMiddle(view, "UART"))] as const;
  await page.mouse.move(...at);
  await expect(view.locator(".reading div").first()).toHaveText(/^0x66 'f'/);
  const wash = (await view.locator(".box-wash").boundingBox())!;
  expect(wash.width).toBeCloseTo((await xOf(view, end)) - (await xOf(view, start)), 0);
  await page.mouse.click(...at);
  const selected = () => view.evaluate((v) => (v as unknown as { selectedItem: { label: string; start: number } | null }).selectedItem);
  await expect.poll(selected).toMatchObject({ label: expect.stringMatching(/^0x66 'f'/), start: Math.round(start) });
  await page.mouse.dblclick(...at);
  await expect.poll(words).toContain("0x66 'f'");
  expect(await words()).not.toContain("hello from TX\\n");
});

test("a box's label at the plot's edge stays inside the plot", async ({ page }) => {
  const view = await open(page, `src=${RECORD}`);
  // The read's box starts just inside the window: its label, centred on the pointer, would run
  // past the plot's left edge.
  const start = 377_100_000;
  await view.evaluate((v, w) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(w.start, w.end), { start, end: start + 150_000 });
  await settled(view);
  const box = await canvasBox(view);
  await page.mouse.move(box.x + (await xOf(view, start + 4_000)), box.y + (await trackTop(view)) + 12);
  const reading = view.locator(".reading");
  await expect(reading).toBeVisible();
  await expect(reading.locator("div").first()).toHaveText(READ_LABEL);
  const left = (await reading.boundingBox())!.x;
  expect(left).toBeGreaterThanOrEqual(box.x + (await xOf(view, start)) - 1);
});

for (const [where, offset] of [
  ["under the strip, kept in sight", 0],
  ["under the strip, kept under a header of the page's", 40],
] as const) {
  test(`a box's label and a column's tip sit above what they read, and below it where its track is ${where}: on screen, off the strip`, async ({ page }) => {
    await page.setViewportSize({ width: 1000, height: 700 });
    const reading = (view: Locator) => view.locator(".reading");
    /** The reading's top and bottom on the page, and the strip's foot. */
    const at = (view: Locator) =>
      view.evaluate((v) => {
        const r = v.shadowRoot!.querySelector(".reading")!.getBoundingClientRect();
        const over = v.shadowRoot!.querySelector(".over")!.getBoundingClientRect();
        const kept = v.shadowRoot!.querySelector(".kept-axis canvas")?.getBoundingClientRect().height ?? 0;
        return { top: r.top, bottom: r.bottom, covered: Math.round(over.bottom), over: over.height, kept };
      });
    /** The pointer at tick `t` on the track's first row: the row's top on the page. */
    const point = async (view: Locator, t: number) => {
      const box = await canvasBox(view);
      const top = box.y + (await trackTop(view));
      await page.mouse.move(box.x + (await xOf(view, t)), top + 12);
      return top;
    };
    // The read's box, from 3 px down its row to 3 px short of its foot: its label, two lines, goes
    // above it, then, with the row 20 px under whatever covers the window's top, the axis and the
    // lane kept there included, below it, over the decoder's other rows. A column of counts: its
    // tip, one line, goes above the row, then under it, over the sessions' row.
    for (const [query, t, text, [from, to]] of [
      [`&window=${READ.start}%20${READ.end}`, 377_120_000, READ_LABEL, [3, TRACK - 3]],
      ["", READ.start, "Click to zoom in", [0, TRACK]],
    ] as const) {
      const view = await open(page, `src=${SESSIONS.record}${query}&style=${encodeURIComponent(`margin-bottom: 1500px; --tickwave-toolbar-top: ${offset}px`)}`);
      if (query) await unfold(view, "SWD");
      const top = await point(view, t);
      await expect(reading(view).locator("div").first()).toHaveText(text);
      const above = await at(view);
      expect(above.bottom, `${text}: above what it reads`).toBeLessThanOrEqual(top + from);
      const covered = Math.round(offset + above.over);
      const strip = await view.evaluate((v) => parseFloat(v.shadowRoot!.querySelector<HTMLElement>(".scroll")!.style.getPropertyValue("--strip")));
      await page.evaluate((y) => window.scrollBy(0, y), top - covered - strip - 20);
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      const moved = await point(view, t);
      expect(moved, "the row 20 px under the lane kept in sight").toBeCloseTo(covered + strip + 20, 0);
      await expect(reading(view).locator("div").first()).toHaveText(text);
      const below = await at(view);
      expect([below.covered, below.kept], "the strip, and the axis and the lane under it").toEqual([covered, strip]);
      expect(below.top, `${text}: below what it reads, clear of the strip`).toBeGreaterThanOrEqual(moved + to);
      expect(below.bottom, "on screen").toBeLessThanOrEqual(700);
      await page.evaluate(() => window.scrollTo(0, 0));
    }
  });
}

test("a box's label with room neither over nor under its row stands on the axis kept in sight, its top no higher than the strip's foot", async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 700 });
  const view = await open(page, `src=${SESSIONS.record}&window=${READ.start}%20${READ.end}&wheel=zoom&style=${encodeURIComponent("margin-bottom: 1500px")}`);
  await unfold(view, "SWD");
  const box = (sel: string) => view.locator(sel).evaluate((e) => e.getBoundingClientRect().toJSON() as DOMRect);
  const over = await box(".over");
  const lane = await view.evaluate((v) => parseFloat(v.shadowRoot!.querySelector<HTMLElement>(".scroll")!.style.getPropertyValue("--strip")));
  // The window ends 10 px under the row, which stands 5 px under the lane.
  await page.setViewportSize({ width: 1000, height: Math.round(over.height + lane + 5 + TRACK + 10) });
  await settled(view);
  await page.evaluate((y) => window.scrollBy(0, y), (await canvasBox(view)).y + (await trackTop(view)) - over.height - lane - 5);
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const plot = await canvasBox(view);
  await page.mouse.move(plot.x + (await xOf(view, 377_120_000)), plot.y + (await trackTop(view)) + 12);
  await expect(view.locator(".reading div").first()).toHaveText(READ_LABEL);
  const [foot, axis, label] = [(await box(".over")).bottom, await box(".kept-axis canvas"), await box(".reading")];
  expect(axis.top).toBeCloseTo(foot, 0);
  // Taller than the axis, so centred on it the label would reach up behind the strip.
  expect(label.height).toBeGreaterThan(26);
  expect(label.top).toBeCloseTo(foot, 0);
});

/** The SWD capture with SWD and its sessions, with a decode record and without. */
const SESSIONS = { record: "fixtures/sessions.record.tickwave", pass: "fixtures/sessions.bundle.tickwave" };
/** Its one session, and the window zoomed out around it. */
const SESSION = { start: 377_094_557, end: 389_759_129, citation: "sessions/session/377095057", label: "175 transfers, 159 OK, 16 WAIT" };
const AROUND = { start: 370_000_000, end: 400_000_000 };

test("zoomed out, the sessions' track draws the session's box and label, from the record and from the pass, and a click selects it with its span", async ({ page }) => {
  test.skip(!existsSync(SESSIONS.record), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it");
  await page.addInitScript(() => {
    const w = window as unknown as { texts: Set<string> };
    w.texts = new Set();
    const fill = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, ...rest: number[]) {
      w.texts.add(text);
      return (fill as (...a: unknown[]) => void).call(this, text, ...rest);
    };
  });
  const frame = () => page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  for (const [from, src] of Object.entries(SESSIONS)) {
    await page.goto("about:blank");
    const view = await open(page, `src=${src}&window=${AROUND.start}%20${AROUND.end}`);
    // From the pass, once it has handed the session over.
    const texts = () => page.evaluate(() => [...(window as unknown as { texts: Set<string> }).texts]);
    await expect.poll(texts, { message: `${from}: the session's label`, timeout: 20_000 }).toContainEqual(expect.stringMatching(new RegExp(`^${SESSION.label}`)));
    // Down the tracks at the session's middle until the pointer reads it.
    const box = await canvasBox(view);
    const x = box.x + (await xOf(view, (SESSION.start + SESSION.end) / 2));
    const reading = view.locator(".reading div").first();
    let y = box.y;
    for (; y < box.y + box.height; y += 6) {
      await page.mouse.move(x, y);
      await frame();
      if ((await reading.isVisible()) && (await reading.textContent())?.startsWith(SESSION.label)) break;
    }
    expect(y, `${from}: the pointer on the session's box`).toBeLessThan(box.y + box.height);
    await page.mouse.click(x, y);
    await expect.poll(() => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation), from).toBe(SESSION.citation);
    await expect(details(view).locator(".spans > *"), from).toHaveText([/^377\.094557\sms$/, /^12\.664572\sms$/]);
  }
});

/** SWD's row in `view`: how many pixels are inked, and a hash of them all. */
async function trackPixels(view: Locator): Promise<{ inked: number; hash: number }> {
  const top = await trackTop(view);
  return view.evaluate(
    (v, [top, height]) => {
      const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!;
      const s = c.width / c.getBoundingClientRect().width;
      const d = c.getContext("2d")!.getImageData(0, Math.round(top * s), c.width, Math.round(height * s)).data;
      let [inked, hash] = [0, 2166136261];
      for (let i = 0; i < d.length; i++) {
        if (i % 4 === 3 && d[i] > 40) inked++;
        hash = Math.imul(hash ^ d[i], 16777619) >>> 0;
      }
      return { inked, hash };
    },
    [top, TRACK] as const,
  );
}

const windowOf = (view: Locator) => view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
const setWindow = (view: Locator, w: { start: number; end: number }) =>
  view.evaluate((v, w) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(w.start, w.end), w);

test("a click on a column a crowded track counts zooms in until the track draws its items as boxes; a click where it counts none does nothing", async ({ page }) => {
  for (const src of [RECORD, BUNDLE]) {
    await page.goto("about:blank");
    const view = await open(page, `src=${src}`);
    const whole = await windowOf(view);
    const box = await canvasBox(view);
    const plot = view.locator(".plot");
    const y = box.y + (await trackTop(view)) + 12;
    // Nothing at 100 ms: no zoom-in, and a click leaves the window.
    await page.mouse.move(box.x + (await xOf(view, 100_000_000)), y);
    await expect(plot).not.toHaveCSS("cursor", "zoom-in");
    await page.mouse.down();
    await page.mouse.up();
    await settled(view);
    expect(await windowOf(view), src).toEqual(whole);
    // The column the first read starts in.
    await page.mouse.move(box.x + (await xOf(view, READ.start)), y);
    await expect(plot).toHaveCSS("cursor", "zoom-in");
    await page.mouse.down();
    await page.mouse.up();
    // Zoomed in until the read's box shows its label under the pointer.
    await expect
      .poll(
        async () => {
          await settled(view);
          await page.mouse.move(box.x + (await xOf(view, 377_120_000)), y);
          return view.locator(".reading div").first().textContent({ timeout: 500 }).catch(() => null);
        },
        { timeout: 20_000 },
      )
      .toBe(READ_LABEL);
    const w = await windowOf(view);
    expect(w.end - w.start, src).toBeLessThan(whole.end - whole.start);
    expect(w.start <= READ.start && READ.start < w.end, src).toBe(true);
  }
});

/** The crowded column under the pointer washed across its track, the plot and the tip drawn no
 * more as the pointer crosses columns, and the tip on whole device pixels. */
async function crossColumns(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const w = window as unknown as { clears: number; fills: number };
    w.clears = 0;
    const clear = CanvasRenderingContext2D.prototype.clearRect;
    CanvasRenderingContext2D.prototype.clearRect = function (...a) {
      w.clears++;
      return clear.apply(this, a);
    };
    // The label's lines written again: the tip over each column is the same.
    w.fills = 0;
    const replace = Element.prototype.replaceChildren;
    Element.prototype.replaceChildren = function (...a) {
      if (this.classList.contains("reading")) w.fills++;
      return replace.apply(this, a);
    };
  });
  const view = await open(page, `src=${RECORD}`);
  const box = await canvasBox(view);
  const wash = view.locator(".column-wash");
  const top = box.y + (await trackTop(view));
  const x = box.x + (await xOf(view, READ.start));
  await page.mouse.move(x, top + 12);
  await expect(wash).toBeVisible();
  const at = (await wash.boundingBox())!;
  // Over the column under the pointer, down the track's row.
  expect(at.x <= x && x <= at.x + at.width, JSON.stringify(at)).toBe(true);
  expect(at.y).toBeCloseTo(top, 0);
  expect(at.height).toBeCloseTo(TRACK, 0);
  // Across the columns once before, as a reading wider than those before it takes its room from the
  // row's name.
  for (let dx = 1; dx <= 26; dx++) await page.mouse.move(x + dx, top + 12);
  await page.mouse.move(x, top + 12);
  await settled(view);
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const before = await page.evaluate(() => (window as unknown as { clears: number }).clears);
  const fills = () => page.evaluate(() => (window as unknown as { fills: number }).fills);
  const filled = await fills();
  // Chromium counts the layouts: the tip that follows the pointer is moved without one.
  const cdp = test.info().project.name === "chromium" ? await page.context().newCDPSession(page) : null;
  await cdp?.send("Performance.enable");
  const layouts = async () => (cdp ? (await cdp.send("Performance.getMetrics")).metrics.find((m) => m.name === "LayoutCount")!.value : 0);
  const laidOut = await layouts();
  // A row's reading that changes is laid out, in its own box.
  await view.evaluate((v) => {
    const w = window as unknown as { read: number };
    w.read = 0;
    new MutationObserver((all) => void (w.read += Number(all.some((m) => m.target.parentElement?.classList.contains("row-reading"))))).observe(v.shadowRoot!, { subtree: true, characterData: true });
  });
  const xs = new Set<number>();
  // Where the tip's transform puts it off whole device pixels, in device pixels.
  const offGrid: number[] = [];
  for (let dx = 1; dx <= 26; dx++) {
    await page.mouse.move(x + dx, top + 12);
    const b = await wash.boundingBox();
    if (b) xs.add(Math.round(b.x));
    offGrid.push(
      ...(await view.locator(".reading").evaluate((r) => {
        const m = new DOMMatrix(getComputedStyle(r).transform);
        return [m.e, m.f].map((v) => v * devicePixelRatio).filter((v) => !Number.isInteger(v));
      })),
    );
  }
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  expect(xs.size, "the wash moves from column to column").toBeGreaterThan(1);
  expect(await page.evaluate(() => (window as unknown as { clears: number }).clears)).toBe(before);
  expect(await fills(), "the tip's line written again").toBe(filled);
  const read = await page.evaluate(() => (window as unknown as { read: number }).read);
  expect(read, "most columns read as the one before").toBeLessThan(15);
  expect((await layouts()) - laidOut, "layouts as the tip follows the pointer").toBeLessThanOrEqual(read);
  expect(offGrid, "the tip off whole device pixels, where its text rasterises off the grid").toEqual([]);
  // Off the plot, it goes.
  await page.mouse.move(box.x + box.width / 2, box.y - 40);
  await expect(wash).toBeHidden();
}

test("the crowded column under the pointer is washed across its track, and neither the plot nor the tip is drawn again as the pointer crosses columns", ({ page }) => crossColumns(page));

test("over a column of counts the tip says a click zooms in; once the window moves under a still pointer, the wash covers only a column of counts under it", async ({ page }) => {
  const view = await open(page, `src=${RECORD}`);
  const box = await canvasBox(view);
  const wash = view.locator(".column-wash");
  const tip = view.locator(".reading");
  const y = box.y + (await trackTop(view)) + 12;
  const x = box.x + (await xOf(view, READ.start));
  await page.mouse.move(x, y);
  await expect(wash).toBeVisible();
  await expect(tip).toHaveText("Click to zoom in");
  /** The wash where it shows: a column wide, over the nearest column of counts within a click's
   * reach of the pointer (COLUMN_PX), or gone. */
  const fits = async () => {
    const b = await wash.boundingBox();
    return b === null || (b.x <= x + 4 && x - 4 <= b.x + b.width && b.width < 12) ? "fits" : `${x} not in ${JSON.stringify(b)}`;
  };
  // Ctrl+wheel, the pointer still: the counts under it are counted again, the wash with them.
  await page.keyboard.down("Control");
  await page.mouse.wheel(0, -240);
  await page.keyboard.up("Control");
  await settled(view);
  await expect.poll(fits).toBe("fits");
  // Moved until nothing is counted under the pointer, the wash goes; moved back, it comes back.
  const { start, end } = await windowOf(view);
  const move = (by: number) => view.evaluate((v, [a, b]) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(a, b), [start + by, end + by] as const);
  await move(-200_000_000);
  await settled(view);
  await expect(wash).toBeHidden();
  await move(0);
  await settled(view);
  await expect(wash).toBeVisible();
  expect(await fits()).toBe("fits");
  // A click zooms in on the column until the track draws its items as boxes: the wash goes.
  const before = await windowOf(view);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.up();
  await expect.poll(async () => (await windowOf(view)).end - (await windowOf(view)).start, { timeout: 20_000 }).toBeLessThan(before.end - before.start);
  await settled(view);
  await expect(wash).toBeHidden();
});

test.describe("at 390 on a touch screen", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  test("a tap on a column a crowded track counts zooms in until the track draws its items as boxes, and a tap there then selects one", async ({ page }) => {
    const view = await open(page, `src=${RECORD}`);
    const whole = await windowOf(view);
    const box = await canvasBox(view);
    const y = box.y + (await trackTop(view)) + 12;
    await page.touchscreen.tap(box.x + (await xOf(view, READ.start)), y);
    // Zoomed in, the window still once each answer is in.
    let last = whole;
    await expect
      .poll(
        async () => {
          await settled(view);
          const w = await windowOf(view);
          const still = w.start === last.start && w.end === last.end && w.end - w.start < whole.end - whole.start;
          last = w;
          return still;
        },
        { timeout: 20_000, intervals: [500] },
      )
      .toBe(true);
    await page.touchscreen.tap(box.x + (await xOf(view, 377_120_000)), y);
    await expect.poll(() => view.evaluate((v) => (v as unknown as { selectedItem: { label: string } | null }).selectedItem?.label ?? null)).toBe(READ_LABEL);
  });
});

// swd-long's traffic runs its whole 48 ms. Zoomed in near its start, a chain derives the few
// transfers there; zoomed out, the window is crowded and derives nothing, and the record's overview
// draws it.
const DEEP = { start: 963_345, end: 963_374 };

test("set far in and then to the whole capture, a track draws the record's overview of it again", async ({ page }) => {
  const view = await open(page, `src=${LONG}`);
  const whole = await windowOf(view);
  const opened = await trackPixels(view);
  await setWindow(view, DEEP);
  await settled(view);
  await setWindow(view, whole);
  await settled(view);
  expect(await trackPixels(view)).toEqual(opened);
});

/** The pixels across the canvas of the row of the wire `name`. */
async function rowPixels(view: Locator, name: string, keyed: boolean): Promise<number[][]> {
  return view.evaluate((v, top) => {
    const root = v.shadowRoot!;
    const c = root.querySelector<HTMLCanvasElement>(".drawing")!;
    const s = c.width / c.getBoundingClientRect().width;
    const d = c.getContext("2d")!.getImageData(0, Math.round(top * s), c.width, Math.round(28 * s)).data;
    const out: number[][] = [];
    for (let i = 0; i < d.length; i += 4) out.push([d[i], d[i + 1], d[i + 2], d[i + 3]]);
    return out;
  }, await wireTop(view, name, keyed));
}

test("the decode paints SWDIO in the look of who drives each part of its transfers, and SWCLK in none", async ({ page }) => {
  // The writes' requests and data, then a read's request, are the probe's; their acks and the
  // read's data the target's. Nothing in either sidecar paints. The bundled one decodes SWD alone;
  // the other a clock on SWCLK first, which paints nothing, so SWD's paint is the second
  // analysis's.
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(CLI, ["info", LONG_PLAIN], { encoding: "utf8" }))![0];
  const sidecar = [
    'format = "tickwave-annotations/1.1"',
    `recording_id = "${id}"`,
    "",
    "[[decode]]",
    'id = "clock"',
    'decoder = "clock"',
    "version = 1",
    'inputs = { clock = "SWCLK" }',
    "",
    "[[decode]]",
    'id = "wire"',
    'decoder = "swd"',
    "version = 1",
    'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }',
  ].join("\n");
  await page.route("**/fixtures/clock-first.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: sidecar }));
  const style = encodeURIComponent("--tickwave-role-probe: rgb(0, 0, 230); --tickwave-role-target: rgb(230, 0, 0)");
  const count = (px: number[][], [r, g, b]: number[]) => px.filter((p) => p[3] > 200 && Math.abs(p[0] - r) < 30 && Math.abs(p[1] - g) < 30 && Math.abs(p[2] - b) < 30).length;
  for (const query of [`src=${LONG}`, `src=${LONG_PLAIN}&annotations=fixtures/clock-first.annotations.toml`]) {
    await page.goto("about:blank");
    const view = await open(page, `${query}&window=0%2060000&style=${style}`);
    const [swclk, swdio] = [await rowPixels(view, "SWCLK", false), await rowPixels(view, "SWDIO", true)];
    expect([count(swdio, [0, 0, 230]) > 50, count(swdio, [230, 0, 0]) > 50], query).toEqual([true, true]);
    expect([count(swclk, [0, 0, 230]), count(swclk, [230, 0, 0])], query).toEqual([0, 0]);
  }
});

test("of two analyses painting SWDIO, the later's paint shows where it paints, and the earlier's where only it does", async ({ page }) => {
  // Two SWD analyses on one wire, the later with a turnaround of 2, which this capture doesn't
  // have: its transfers end at their acks (`tickwave decode` of swd-long), so it paints no
  // write's data, the probe's from 5,028 to 13,531, and no read's, the target's from 39,994 to
  // 48,976. From 5,028 to 5,150 the later paints its ack, the target's, over the earlier's data.
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(CLI, ["info", LONG_PLAIN], { encoding: "utf8" }))![0];
  const table = (name: string, settings: string) => ["", "[[decode]]", `id = "${name}"`, 'decoder = "swd"', "version = 1", 'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }', settings];
  const sidecar = ['format = "tickwave-annotations/1.1"', `recording_id = "${id}"`, ...table("wire", ""), ...table("late", "settings = { turnaround = 2 }")].join("\n");
  await page.route("**/fixtures/two-swd.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: sidecar }));
  const style = encodeURIComponent("--tickwave-role-probe: rgb(0, 0, 230); --tickwave-role-target: rgb(230, 0, 0)");
  const view = await open(page, `src=${LONG_PLAIN}&annotations=fixtures/two-swd.annotations.toml&window=0%2060000&style=${style}`);
  expect(await view.evaluate((v) => (v as unknown as { decoders: { id: string }[] }).decoders.map((d) => d.id))).toEqual(["wire", "late"]);
  const top = await wireTop(view, "SWDIO", true);
  const count = (px: number[][], [r, g, b]: number[]) => px.filter((p) => p[3] > 200 && Math.abs(p[0] - r) < 30 && Math.abs(p[1] - g) < 30 && Math.abs(p[2] - b) < 30).length;
  const between = async (t: number, u: number) => {
    const [x0, x1] = [await xOf(view, t), await xOf(view, u)];
    const px = await pixels(view, x0, top, x1 - x0, 28);
    return { probe: count(px, [0, 0, 230]), target: count(px, [230, 0, 0]) };
  };
  // Each analysis's paint is pale until its pass reaches the window, and then in its role's colour.
  await expect.poll(async () => (await between(6_000, 13_400)).probe, { message: "the earlier's write data", timeout: 20_000 }).toBeGreaterThan(50);
  await expect.poll(async () => (await between(42_000, 48_900)).target, { message: "the earlier's read data", timeout: 20_000 }).toBeGreaterThan(50);
  await expect.poll(() => between(5_060, 5_130), { message: "the later's ack over the earlier's data", timeout: 20_000 }).toEqual({ probe: 0, target: expect.any(Number) });
  expect((await between(5_060, 5_130)).target).toBeGreaterThan(0);
});

test("the pointer washes the box it is on without a plot draw, and a click selects the item, outlined in ink, with tickwave-item", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { clears: number };
    w.clears = 0;
    const clear = CanvasRenderingContext2D.prototype.clearRect;
    CanvasRenderingContext2D.prototype.clearRect = function (...a) {
      w.clears++;
      return clear.apply(this, a);
    };
  });
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const box = await canvasBox(view);
  const x = await xOf(view, 377_120_000);
  const top = await trackTop(view);
  const wash = view.locator(".box-wash");
  // Onto the box along its lane from before the transfer, where the lane draws nothing: the wash
  // comes, and the plot draws nothing for it. Onto it once before, as the first reading of a row
  // takes its room from the row's name.
  await page.mouse.move(box.x + x, box.y + top + 12);
  await expect(wash).toBeVisible();
  await page.mouse.move(box.x + (await xOf(view, 377_010_000)), box.y + top + 12);
  await expect(wash).toBeHidden();
  await settled(view);
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const clears = () => page.evaluate(() => (window as unknown as { clears: number }).clears);
  const drawn = await clears();
  await page.mouse.move(box.x + x, box.y + top + 12);
  await expect(wash).toBeVisible();
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  expect(await clears()).toBe(drawn);
  // Over the box under the pointer, inside the lane's first row.
  const at = (await wash.boundingBox())!;
  expect(at.x <= box.x + x && box.x + x <= at.x + at.width, JSON.stringify(at)).toBe(true);
  expect(at.y >= box.y + top && at.y + at.height <= box.y + top + TRACK, JSON.stringify(at)).toBe(true);
  const outline = view.locator(".outline");
  await expect(outline).toBeHidden();
  await view.evaluate((v) => {
    const items: unknown[] = [];
    (window as unknown as { items: unknown[] }).items = items;
    v.addEventListener("tickwave-item", (e) => items.push((e as CustomEvent).detail));
  });
  await page.mouse.click(box.x + x, box.y + top + 12);
  const items = () => page.evaluate(() => (window as unknown as { items: unknown[] }).items);
  await expect.poll(async () => (await items()).length).toBe(1);
  const detail = (await items())[0] as { citation: string; analysis: string; kind: string; start: number; end: number | null; label: string };
  expect(detail).toMatchObject({ analysis: "wire", kind: "transfer", label: READ_LABEL });
  expect(detail.citation).toMatch(/^wire\/transfer\/377\d{6}$/);
  if (detail.end === null) throw new Error("expected a closed transfer");
  expect(detail.start).toBeLessThan(detail.end);
  expect(await view.evaluate((v) => (v as unknown as { selectedItem: unknown }).selectedItem)).toEqual(detail);
  // Two pixels of ink round the box the pointer was on.
  await expect(outline).toBeVisible();
  const { x: left, y: over, width, height } = (await outline.boundingBox())!;
  expect([left, over, width, height].map((v) => Math.round(v * 10) / 10)).toEqual([at.x, at.y, at.width, at.height].map((v) => Math.round(v * 10) / 10));
  expect(await outline.evaluate((o) => getComputedStyle(o).borderWidth)).toBe("2px");
});

test("a view without [[decode]] tables loads neither the decode worker nor its module", async ({ page }) => {
  const asked: string[] = [];
  page.on("request", (r) => asked.push(r.url()));
  await open(page, `src=${PLAIN}`);
  expect(asked.filter((u) => u.includes("tickwave-decode"))).toEqual([]);
  // The same page with a decoded view loads both, so the check sees a worker's requests.
  await page.goto("about:blank");
  await open(page, `src=${RECORD}`);
  expect(asked.filter((u) => /tickwave-decode(-worker\.js|\.wasm)$/.test(u)).length).toBe(2);
});

test("quick pans ask the decode worker for each pan's window at once: it drops the windows they supersede, and the tracks settle on the last", async ({ page }) => {
  // SWD and ADIv5 on swd-long, with no record: each window is decoded ahead of the pass.
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(CLI, ["info", LONG_PLAIN], { encoding: "utf8" }))![0];
  const sidecar = [
    'format = "tickwave-annotations/1.1"',
    `recording_id = "${id}"`,
    "",
    "[[decode]]",
    'id = "wire"',
    'decoder = "swd"',
    "version = 1",
    'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }',
    "",
    "[[decode]]",
    'id = "adi"',
    'decoder = "adiv5"',
    "version = 1",
    'inputs = { transfers = { analysis = "wire" } }',
  ].join("\n");
  await page.route("**/fixtures/pans.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: sidecar }));
  // Each window the view asks the decode worker for, and each reply, as they pass.
  await page.addInitScript(() => {
    type Seen = { at: number; id: number; ask?: [number, number]; reply?: string };
    const seen: Seen[] = [];
    const w = window as unknown as { traffic: Seen[]; hold: boolean; letGo: () => void };
    w.traffic = seen;
    // While `hold`, the worker's replies wait for `letGo`, so none comes between two pans.
    const held: (() => void)[] = [];
    w.letGo = () => {
      w.hold = false;
      for (const give of held.splice(0)) give();
    };
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
      const all = (m as { op?: string; requests?: unknown[] })?.op === "batch" ? (m as { requests: unknown[] }).requests : [m];
      for (const r of all as { op?: string; id: number; window?: { start: number; end: number } }[]) {
        if (r?.op === "window") seen.push({ at: performance.now(), id: r.id, ask: [r.window!.start, r.window!.end] });
      }
      return (post as (...a: unknown[]) => void).call(this, m, ...rest);
    } as typeof Worker.prototype.postMessage;
    const handler = Object.getOwnPropertyDescriptor(Worker.prototype, "onmessage")!;
    Object.defineProperty(Worker.prototype, "onmessage", {
      ...handler,
      set(this: Worker, f: ((e: MessageEvent) => void) | null) {
        handler.set!.call(this, (e: MessageEvent) => {
          const give = () => {
            const d = e.data as { id?: number; ok?: boolean; name?: string; push?: string } | null;
            if (d && d.id !== undefined && d.push === undefined) seen.push({ at: performance.now(), id: d.id, reply: d.ok ? "answered" : (d.name ?? "failed") });
            f?.(e);
          };
          if (w.hold) held.push(give);
          else give();
        });
      },
    });
  });
  const [start, span] = [24_000_000, 600_000];
  const view = await open(page, `src=${LONG_PLAIN}&annotations=fixtures/pans.annotations.toml&window=${start}%20${start + span}`);
  type Seen = { at: number; id: number; ask?: [number, number]; reply?: string };
  const traffic = () => page.evaluate(() => (window as unknown as { traffic: Seen[] }).traffic);
  await page.evaluate(() => {
    const w = window as unknown as { traffic: Seen[]; hold: boolean };
    w.traffic.length = 0;
    w.hold = true;
  });
  // Four pans of half a window each, a frame apart: the view asks once a frame, for where it is
  // going.
  await view.locator(".plot").focus();
  for (let k = 0; k < 4; k++) {
    await page.keyboard.press("Shift+ArrowRight");
    await page.evaluate(() => new Promise(requestAnimationFrame));
  }
  await page.evaluate(() => (window as unknown as { letGo(): void }).letGo());
  await settled(view);
  const seen = await traffic();
  const asks = seen.filter((e) => e.ask);
  const replyTo = (a: Seen) => seen.find((e) => e.reply !== undefined && e.id === a.id)!;
  expect(asks.length).toBeGreaterThan(1);
  expect(asks.at(-1)!.ask![0], "the last asked for is where the view went").toBe(start + 2 * span);
  // A window asked for while the one before it is out, not once it is answered.
  expect(asks.some((a, k) => k > 0 && a.at < replyTo(asks[k - 1]).at)).toBe(true);
  for (const a of asks.slice(0, -1)) expect(["answered", "AbortError"]).toContain(replyTo(a).reply);
  expect(replyTo(asks.at(-1)!).reply).toBe("answered");
});

/** The canvas as it is drawn, as a picture's address. */
const picture = (view: Locator) => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.toDataURL());

/** Pans `view` `steps` wheel events of `dx` px, one a frame. */
const pan = (view: Locator, steps: number, dx: number) =>
  view.evaluate(
    async (v, [steps, dx]) => {
      const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!;
      const { x, y, width } = c.getBoundingClientRect();
      for (let k = 0; k < steps; k++) {
        c.dispatchEvent(new WheelEvent("wheel", { deltaX: dx, clientX: x + width / 2, clientY: y + 20, bubbles: true, cancelable: true, composed: true }));
        await new Promise(requestAnimationFrame);
      }
    },
    [steps, dx] as const,
  );

for (const [decode, src] of [
  ["held by a record", LONG],
  ["still running", "fixtures/swd-long.bundle.tickwave"],
] as const) {
  test(`where a pan stops, with a zoom in the middle of it, the tracks draw what a view opened there draws: the decode ${decode}`, async ({ page, context }) => {
    // Each worker slice ends after a turn, so a pass outlasts the pan and its windows are pushed
    // again as it goes.
    await page.route("**/tickwave-decode-worker.js", async (route) => {
      const response = await route.fetch();
      await route.fulfill({ response, body: `let elapsed = 0; performance.now = () => (elapsed += 10);\n${await response.text()}` });
    });
    await page.addInitScript(() => {
      const crossed = ((window as unknown as { crossed: { whole: number; held: number } }).crossed = { whole: 0, held: 0 });
      const handler = Object.getOwnPropertyDescriptor(Worker.prototype, "onmessage")!;
      Object.defineProperty(Worker.prototype, "onmessage", {
        ...handler,
        set(this: Worker, f: (e: MessageEvent) => void) {
          handler.set!.call(this, (e: MessageEvent<{ lanes?: { items?: unknown[] }[] }>) => {
            for (const i of e.data.lanes?.flatMap((l) => l.items ?? []) ?? []) crossed[typeof i === "number" ? "held" : "whole"]++;
            f(e);
          });
        },
      });
    });
    const failed: string[] = [];
    page.on("pageerror", (e) => failed.push(e.message));
    const view = await open(page, `src=${src}&window=24000000%2024600000`);
    const opened = await context.newPage();
    const other = await open(opened, `src=${src}`);
    const window = () => view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
    const crossed = () => page.evaluate(() => ({ ...(window as unknown as { crossed: { whole: number; held: number } }).crossed }));
    await settled(view);
    const before = await crossed();
    for (const [steps, dx, key] of [
      [20, 7, null],
      [9, -13, "+"],
      [20, 7, "-"],
      [30, -7, null],
    ] as const) {
      await pan(view, steps, dx);
      if (key) await view.locator(".plot").press(key);
      await settled(view);
      const at = await window();
      await other.evaluate((v, w) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(w.start, w.end), at);
      await settled(other);
      await expect.poll(async () => (await picture(view)) === (await picture(other)), { message: JSON.stringify(at), timeout: 20_000 }).toBe(true);
    }
    const after = await crossed();
    expect(after.held - before.held, "items the page held").toBeGreaterThan(10 * (after.whole - before.whole));
    expect(failed).toEqual([]);
  });
}

test("on paper, the boxes are drawn as shapes, which print sharp, and look as they do on the screen", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "light", reducedMotion: "reduce" });
  await page.addInitScript(() => {
    const w = window as unknown as { images: number };
    const P = CanvasRenderingContext2D.prototype as unknown as Record<string, (...a: unknown[]) => unknown>;
    const { clearRect, drawImage } = P;
    P.clearRect = function (...a) {
      w.images = 0;
      return clearRect.apply(this, a);
    };
    P.drawImage = function (...a) {
      w.images++;
      return drawImage.apply(this, a);
    };
  });
  // Close enough that the channels' rows have lines alone.
  await page.goto(`${VIEW}?open&src=${LONG}&window=25500us%2025530us`);
  /** The images the last draw took, and how dark over white it left each pixel. */
  const drawn = () =>
    page.locator("#v").evaluate(async (v) => {
      await (v as HTMLElement & { settled(): Promise<void> }).settled();
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
      const { images } = window as unknown as { images: number };
      const canvas = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!;
      const { data } = canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height);
      return { images, dark: Array.from({ length: data.length / 4 }, (_, i) => ((255 - data[4 * i]) * data[4 * i + 3]) / 255) };
    });
  const screen = await drawn();
  expect(screen.images).toBeGreaterThan(0);
  await page.emulateMedia({ media: "print" });
  const paper = await drawn();
  expect(paper.images).toBe(0);
  expect(paper.dark.length).toBe(screen.dark.length);
  // But for how finely a browser counts a pixel's share.
  expect(screen.dark.filter((d, i) => Math.abs(d - paper.dark[i]) > 8).length).toBe(0);
});
