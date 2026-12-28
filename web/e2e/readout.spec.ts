// A view's readout, open in the shelf from the foot's entry "A to B", keeps its lines' heights as
// they fill (AGENTS.md, "Nothing moves under the reader"): from A to B, a "…" until each channel's
// edges, periods and statistics are worked out. The figures are in a font of their own, here one
// whose line is taller than the text's, so a line that held only the text's font would grow when
// they came. The worker's counts are held back, so the lines are seen waiting.

import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { test, expect, type Locator, type Page } from "@playwright/test";
import { rowMiddle } from "./rows.ts";
import { entry, openList, shelf } from "./shelf.ts";
import { fours, saleaeAnalog } from "../test/saleae.ts";
import { FONTS, addTall } from "./fonts.ts";

/** Holds each count, period and analog statistic from A to B, or those `held` names, so the readout
 * waits for them, until the function returned is called. */
async function holdCounts(page: Page, held = ["edgeCount", "periods", "statistics"]): Promise<() => Promise<void>> {
  await page.evaluate((held) => {
    const post = Worker.prototype.postMessage;
    const w = window as unknown as { counts: Promise<void>; letCounts(): void };
    w.counts = new Promise((resolve) => (w.letCounts = resolve));
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
      const msg = m as { op?: string; requests?: { op?: string }[] };
      const ops = msg?.op === "batch" ? (msg.requests ?? []).map((r) => r?.op) : [msg?.op];
      const send = () => (post as (...a: unknown[]) => void).call(this, m, ...rest);
      if (ops.some((op) => op !== undefined && held.includes(op))) void w.counts.then(send);
      else send();
    };
  }, held);
  return () => page.evaluate(() => (window as unknown as { letCounts(): void }).letCounts());
}

/** Every height the readout and each of its lines take from here on, in order, to the
 * hundredth of a pixel, as a ResizeObserver sees them. */
async function watch(view: Locator): Promise<void> {
  await view.evaluate((v) => {
    const readout = v.shadowRoot!.querySelector(".readout")!;
    const seen: { readout: number[]; lines: number[][]; waited: boolean } = { readout: [], lines: [], waited: false };
    (v as unknown as { e2eSeen: typeof seen }).e2eSeen = seen;
    const round = (x: number) => Math.round(x * 100) / 100;
    const record = () => {
      const r = round(readout.getBoundingClientRect().height);
      if (seen.readout[seen.readout.length - 1] !== r) seen.readout.push(r);
      const lines = [...readout.querySelectorAll(":scope > .line")].map((l) => round(l.getBoundingClientRect().height));
      if (JSON.stringify(seen.lines[seen.lines.length - 1]) !== JSON.stringify(lines)) seen.lines.push(lines);
      seen.waited ||= readout.textContent!.includes("…");
    };
    new MutationObserver(record).observe(readout, { childList: true, subtree: true, characterData: true });
    new ResizeObserver(record).observe(readout);
    record();
  });
}

const seen = (view: Locator) => view.evaluate((v) => (v as unknown as { e2eSeen: { readout: number[]; lines: number[][]; waited: boolean } }).e2eSeen);

/** Holds the first message to the worker from here on that asks one of `ops`, by `ms`: the
 * readout that asked it is overtaken by the next one asked. */
async function holdFirst(page: Page, ops: string[], ms: number): Promise<void> {
  await page.evaluate(
    ([ops, ms]) => {
      const post = Worker.prototype.postMessage;
      let held = false;
      Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
        const msg = m as { op?: string; requests?: { op?: string }[] };
        const asked = msg?.op === "batch" ? (msg.requests ?? []).map((r) => r?.op) : [msg?.op];
        const send = () => (post as (...a: unknown[]) => void).call(this, m, ...rest);
        if (!held && asked.some((op) => op !== undefined && ops.includes(op))) {
          held = true;
          setTimeout(send, ms);
        } else send();
      };
    },
    [ops, ms] as const,
  );
}

/** Notes what is asked of the workers from here on: how many times it was `op`. */
async function noteAsked(page: Page): Promise<(op: string) => Promise<number>> {
  await page.evaluate(() => {
    const post = Worker.prototype.postMessage;
    const w = window as unknown as { asked: (string | undefined)[] };
    w.asked = [];
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
      const msg = m as { op?: string; requests?: { op?: string }[] };
      w.asked.push(...(msg?.op === "batch" ? (msg.requests ?? []).map((r) => r?.op) : [msg?.op]));
      (post as (...a: unknown[]) => void).call(this, m, ...rest);
    };
  });
  return (op) => page.evaluate((op) => (window as unknown as { asked: (string | undefined)[] }).asked.filter((o) => o === op).length, op);
}

async function ready(page: Page, src?: string): Promise<Locator> {
  await addTall(page);
  await page.goto(`/e2e/pages/view.html?open&style=${encodeURIComponent(FONTS)}${src ? `&src=${src}` : ""}`);
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  await page.evaluate(() => document.fonts.ready);
  return view;
}

/** Sets A and B by a Shift-drag along the first row from `from` to `to`, as shares of the plot's
 * width: one along the axis from a cursor's flag moves that cursor. */
async function select(page: Page, view: Locator, from: number, to: number): Promise<void> {
  const [box, times] = [(await view.locator(".plot").boundingBox())!, (await view.locator(".strip").boundingBox())!];
  const y = box.y + 60;
  await page.keyboard.down("Shift");
  await page.mouse.move(Math.max(times.x + 1, box.x + box.width * from), y);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * to, y, { steps: 6 });
  await page.mouse.up();
  await page.keyboard.up("Shift");
}

test("the readout from A to B keeps each line's height from the first it shows, while its counts and periods are worked out and once they are", async ({ page }) => {
  const view = await ready(page);
  const letGo = await holdCounts(page);
  await select(page, view, 0.45, 0.8);
  await openList(view, "marks");
  await watch(view);
  // The cursors, SWCLK's pulse and SWDIO's at A, and each from A to B.
  await expect(view.locator(".readout .line")).toHaveCount(5);
  await expect.poll(async () => (await seen(view)).lines.at(-1)?.length).toBe(5);
  await letGo();
  await expect(view.locator(".readout")).toContainText("median", { timeout: 10_000 });
  const all = await seen(view);
  // From its first lines, which wait, to filled ones, five lines throughout, each as tall as it
  // was, and the readout too.
  const lines = all.lines.filter((l) => l.length > 0);
  expect(all.waited, "the lines were seen waiting").toBe(true);
  expect(new Set(lines.map((l) => JSON.stringify(l))).size, JSON.stringify(all.lines)).toBe(1);
  expect(lines[0].length).toBe(5);
  expect(new Set(all.readout.filter((h) => h > 0)).size, JSON.stringify(all.readout)).toBe(1);
});

test("Clear, at the end of the readout's first line, removes the cursors as Escape does, and gives the focus to the plot", async ({ page }) => {
  const view = await ready(page);
  const readout = view.locator(".readout");
  const clear = readout.locator(".clear");
  await expect(clear).toHaveCount(0);
  await select(page, view, 0.45, 0.8);
  await openList(view, "marks");
  await expect(readout.locator(":scope > .line").first().locator(".clear")).toHaveCount(1);
  await expect(clear).toHaveCount(1);
  await clear.click();
  // With nothing marked its list shuts, and the foot has no entry for it.
  await expect(shelf(view)).toBeHidden();
  await expect(entry(view, "marks")).toHaveCount(0);
  const marks = await view.evaluate((v) => {
    const x = v as unknown as { cursors: unknown; selection: unknown };
    return [x.cursors, x.selection];
  });
  expect(marks).toEqual([{ a: null, b: null }, null]);
  await expect(view.locator(".plot")).toBeFocused();
});

test.describe("on touch", () => {
  test.use({ hasTouch: true, viewport: { width: 390, height: 844 } });

  test("a first tap has the plot say that the next tap places B, and a click says nothing of it", async ({ page }) => {
    const view = await ready(page);
    const said = view.locator(".hint");
    const box = (await view.locator(".plot").boundingBox())!;
    await page.touchscreen.tap(box.x + box.width * 0.5, box.y + 60);
    await expect(said).toHaveText("Tap again to place B");
    await expect(said).toHaveClass(/shown/);
    await page.touchscreen.tap(box.x + box.width * 0.6, box.y + 60);
    const placed = () => view.evaluate((v) => { const { a, b } = (v as unknown as { cursors: { a: number | null; b: number | null } }).cursors; return [a !== null, b !== null]; });
    await expect.poll(placed).toEqual([true, true]);
    await expect(said).not.toHaveClass(/shown/);
    await page.mouse.click(box.x + box.width * 0.5, box.y + 60);
    await expect.poll(placed).toEqual([true, false]);
    await expect(said).not.toHaveClass(/shown/);
  });
});

test("Clear makes the readout's first line no taller", async ({ page }) => {
  const view = await ready(page);
  await select(page, view, 0.45, 0.8);
  await openList(view, "marks");
  await expect(view.locator(".readout .clear")).toHaveCount(1);
  await expect(view.locator(".readout")).toContainText("median", { timeout: 10_000 });
  const [withClear, without] = await view.evaluate((v) => {
    const line = v.shadowRoot!.querySelector(".readout > .line")!;
    const h = line.getBoundingClientRect().height;
    line.querySelector(".clear")!.remove();
    return [h, line.getBoundingClientRect().height];
  });
  expect(withClear).toBe(without);
});

/** A readout overtaken while it waits for a cursor's reading says nothing once its reading comes:
 * cursor A's waits for one of `ops`, held, as cursor B is placed, whose readout, the last line of
 * which holds `last`, stays as it is. */
async function overtaken(page: Page, src: string | undefined, ops: string[], last: string): Promise<void> {
  const view = await ready(page, src);
  const readout = view.locator(".readout");
  const click = async (share: number) => {
    const box = (await view.locator(".plot").boundingBox())!;
    await page.mouse.click(box.x + box.width * share, box.y + (await rowMiddle(view, null)));
  };
  await holdFirst(page, ops, 2000);
  await click(0.5);
  await openList(view, "marks");
  await click(0.6);
  await expect(readout.locator(":scope > .line").last()).toContainText(last, { timeout: 10_000 });
  await expect(readout).not.toContainText("…");
  const shown = await readout.textContent();
  expect(shown).toContain("B ");
  // Past the hold: A's readout has its reading, and goes no further.
  await page.waitForTimeout(2500);
  expect(await readout.textContent()).toBe(shown);
}

test("a readout overtaken while an analog channel's value at a cursor is read leaves the next one's lines", async ({ page }) => {
  // Its analog rows alone: no digital row's read after the value's would stop it.
  await overtaken(page, "fixtures/energy.tickwave&channels=V%20I", ["samples"], "I");
});

test("a readout overtaken while a digital channel's pulse at a cursor is read leaves the next one's lines", async ({ page }) => {
  await overtaken(page, undefined, ["edges"], "from A to B");
});

test("a readout overtaken while the edges from A to B are counted leaves the next one's lines", async ({ page }) => {
  const view = await ready(page);
  const readout = view.locator(".readout");
  await holdFirst(page, ["edgeCount", "periods", "edges"], 1500);
  await select(page, view, 0.2, 0.4);
  await openList(view, "marks");
  const selected = view.evaluate((v) => new Promise<number>((done) => v.addEventListener("tickwave-select", (e) => done((e as CustomEvent<{ end: number }>).detail.end), { once: true })));
  await select(page, view, 0.5, 0.9);
  expect(await selected).toBe(await view.evaluate((v) => (v as unknown as { selection: { end: number } }).selection.end));
  await expect(readout).toContainText("median", { timeout: 10_000 });
  const shown = await readout.textContent();
  // Past the hold: the first stretch's readout has its counts, and goes no further.
  await page.waitForTimeout(2000);
  expect(await readout.textContent()).toBe(shown);
});

/** The end of each stretch that the page is told of from here on, and that of the one set. */
async function hearing(page: Page, view: Locator): Promise<{ told: () => Promise<number[]>; end: () => Promise<number> }> {
  await view.evaluate((v) => {
    const w = window as unknown as { told: number[] };
    w.told = [];
    v.addEventListener("tickwave-select", (e) => w.told.push((e as CustomEvent<{ end: number }>).detail.end));
  });
  return {
    told: () => page.evaluate(() => (window as unknown as { told: number[] }).told),
    end: () => view.evaluate((v) => (v as unknown as { selection: { end: number } }).selection.end),
  };
}

test("a stretch that a drag sets is told once, whatever reads its figures again before they are in, and not once a cursor has moved", async ({ page }) => {
  const view = await ready(page);
  const { told, end } = await hearing(page, view);
  await select(page, view, 0.3, 0.5);
  const all = [await end()];
  await expect.poll(told).toEqual(all);
  // With the list open, the drag's last moves come while the figures of its first are read.
  await openList(view, "marks");
  let letGo = await holdCounts(page);
  await select(page, view, 0.2, 0.4);
  all.push(await end());
  await letGo();
  await expect.poll(told).toEqual(all);
  // Shut and opened before they are in.
  letGo = await holdCounts(page);
  await select(page, view, 0.3, 0.6);
  all.push(await end());
  await view.locator(".plot").press("m");
  await view.locator(".plot").press("m");
  await letGo();
  await expect.poll(told).toEqual(all);
  // B moved on is another stretch, which nobody set as one.
  letGo = await holdCounts(page);
  await select(page, view, 0.2, 0.5);
  await view.locator(".plot").press(">");
  await letGo();
  await select(page, view, 0.3, 0.7);
  all.push(await end());
  await expect.poll(told).toEqual(all);
});

test("a stretch is told once where the list is shut and opened while its statistics alone are still to come", async ({ page }) => {
  const view = await ready(page, "fixtures/energy.tickwave");
  const { told, end } = await hearing(page, view);
  const letGo = await holdCounts(page, ["statistics"]);
  await select(page, view, 0.3, 0.5);
  // Its last line but the statistics' own is in.
  const rest = view.locator(".readout .clear");
  for (let i = 0; i < 2; i++) {
    await view.locator(".plot").press("m");
    await expect(rest).toBeVisible();
    await view.locator(".plot").press("m");
  }
  const all = [await end()];
  await letGo();
  await expect.poll(told).toEqual(all);
  await select(page, view, 0.2, 0.7);
  all.push(await end());
  await expect.poll(told).toEqual(all);
});

test("over a gap, the readout says so beside the channel's edges and periods from A to B", async ({ page }) => {
  // crates/format/examples/gaps.rs: middle-gap's A is not known from 600 to 700 µs; B is known
  // throughout.
  const view = await ready(page, "fixtures/middle-gap.tickwave");
  const readout = view.locator(".readout");
  const [a, b] = ["A", "B"].map((name) => readout.locator(".line", { hasText: new RegExp(`^${name} from A to B`) }));
  await select(page, view, 0.3, 0.95);
  await openList(view, "marks");
  await expect(readout.locator(".line").first()).toContainText(/ B 9\d\d\.\d+\sµs /);
  await expect(a).toHaveText(/^A from A to B [\d,]+\sedges count .* 1 gap in span$/);
  await expect(b).toHaveText(/^B from A to B [\d,]+\sedges? /);
  await expect(b).not.toContainText("gap in span");
  // A stretch short of the gap says nothing of it.
  await select(page, view, 0.3, 0.62);
  await expect(readout.locator(".line").first()).toContainText(/ B [1-5]\d\d\.\d+\sµs /);
  await expect(a).toHaveText(/^A from A to B [\d,]+\sedges count /);
  await expect(readout).not.toContainText("gap in span");
});

test("over a stretched recording, the periods from A to B, tickwave-select's and a pulse at a cursor count the source's ticks", async ({ page }, info) => {
  // middle-gap's A, a 10 µs clock of 10,000 of its source's ticks, each lengthened by 330 ppm:
  // every period lasts 10,003.3 of the recording's, though its edges lie 10,003 or 10,004 apart.
  const file = info.outputPath("stretched.tickwave");
  execFileSync("../target/release/tickwave", ["merge", "fixtures/middle-gap.tickwave", "fixtures/leading-gap.tickwave", "-o", file, "--stretch", "1=+330ppm"], { stdio: "ignore" });
  await page.route("**/fixtures/stretched.tickwave", (r) => r.fulfill({ body: readFileSync(file) }));
  const view = await ready(page, "fixtures/stretched.tickwave");
  const selected = view.evaluate((v) => new Promise((done) => v.addEventListener("tickwave-select", (e) => done((e as CustomEvent<{ periods: unknown }>).detail.periods), { once: true })));
  await select(page, view, 0.41, 0.58);
  await openList(view, "marks");
  const readout = view.locator(".readout");
  await expect(readout.locator(".line", { hasText: /^A from A to B/ })).toContainText(/min 10\.003\sµs median 10\.003\sµs max 10\.003\sµs/);
  expect(await selected).toMatchObject({ channel: "A", min: 10_003.3, median: 10_003.3, max: 10_003.3 });
  const box = (await view.locator(".plot").boundingBox())!;
  await page.mouse.click(box.x + box.width * 0.55, box.y + (await rowMiddle(view, "A")));
  await expect(readout.locator(".line", { hasText: "1/width" }).first()).toHaveText(/^A (high|low) 5\.002\sµs 1\/width 199\.93\skHz period 10\.003\sµs 99\.967\skHz duty 50\.00\s%$/);
});

/** Places cursors at `ticks`, each by Enter at the middle of a narrow window, and opens what stands
 * from one to the other. */
async function cursorsAt(page: Page, view: Locator, ...ticks: number[]): Promise<void> {
  await view.locator(".plot").focus();
  await page.keyboard.press("Escape");
  for (const t of ticks) {
    await view.evaluate((v, t) => {
      const e = v as unknown as { setWindow(a: number, b: number): void; settled(): Promise<void> };
      e.setWindow(t - 50, t + 50);
      return e.settled();
    }, t);
    await page.keyboard.press("Enter");
  }
  await openList(view, "marks");
}

test("a period that ends on the later cursor counts between them, and a gap that starts on it isn't in the span", async ({ page }) => {
  // crates/format/examples/gaps.rs: middle-gap's A rises every 10 µs from 400 to 590 µs, and is not
  // known from 600 to 700 µs.
  const view = await ready(page, "fixtures/middle-gap.tickwave");
  const between = view.locator(".readout .line", { hasText: "A from A to B" });
  await cursorsAt(page, view, 410_000, 510_000);
  await expect(between).toHaveText(/^A from A to B 20\sedges count 10 .* mean of 10 periods$/);
  await cursorsAt(page, view, 510_000, 410_000);
  await expect(between).toHaveText(/^A from A to B 20\sedges count 10 .* mean of 10 periods$/);
  await cursorsAt(page, view, 500_000, 600_000);
  await expect(between).toHaveText(/^A from A to B 20\sedges count 9 .* mean of 9 periods$/);
});

test("cursors give a value's difference to its readings' last digit, and the first pulse of a channel that starts on an edge its edges", async ({ page }) => {
  // crates/format/examples/energy.rs: I's samples 50 and 100 are 1,250,950 and 1,500,900 nA, read
  // to four figures. DIO0 has two edges at tick 0, and is low from the second to tick 100,000.
  const view = await ready(page, "fixtures/energy.tickwave");
  await cursorsAt(page, view, 48_000, 96_000);
  const line = (name: string) => view.locator(".readout .line", { hasText: new RegExp(`^${name} (A|low|high) `) });
  await expect.poll(() => words(line("I"))).toBe("I A 1.251 mA B 1.501 mA Δ 250 µA");
  await expect.poll(() => words(line("P"))).toBe("P A 4.124 mW B 4.939 mW Δ 815 µW");
  const total = (name: string) => view.locator(".readout .line", { hasText: new RegExp(`^${name} samples`) });
  await expect.poll(() => words(total("I"))).toMatch(/ charge 625\.3 nC$/);
  await expect.poll(() => words(total("P"))).toMatch(/ energy 2\.061 µJ$/);
  await expect(line("DIO0")).toHaveText(/^DIO0 low 1\.04167\sms 1\/width 960\.000\sHz period 2\.08333\sms 480\.000\sHz duty 50\.0000\s%$/);
});

/** A line's words as they show, without the widest forms its figures keep room for. */
const words = (line: Locator) => line.evaluate((l) => (l as HTMLElement).innerText.replace(/\s+/g, " "));

/** Where each figure of the lines naming an analog channel's statistics starts, from its line's left
 * edge, and each such line's height. */
const places = (view: Locator) =>
  view.locator(".readout .line", { hasText: "samples" }).evaluateAll((lines) =>
    lines.map((l) => {
      const px = (x: number) => Math.round(x * 100) / 100;
      const { left, height } = l.getBoundingClientRect();
      return { height: px(height), at: [...l.querySelectorAll(".held")].map((h) => px(h.getBoundingClientRect().left - left)) };
    }),
  );

for (const width of [1280, 390]) {
  test(`at ${width}, each analog channel's statistics from A to B are on a line of their own, which keeps its height and its figures' places as they come and as the cursors move`, async ({ page }) => {
    await page.setViewportSize({ width, height: 1200 });
    const view = await ready(page, "fixtures/energy.tickwave");
    const letGo = await holdCounts(page);
    await select(page, view, 0.45, 0.55);
    await openList(view, "marks");
    await watch(view);
    const lines = view.locator(".readout .line", { hasText: "samples" });
    await expect(lines).toHaveCount(3);
    await expect.poll(() => words(lines.nth(1)), { timeout: 10_000 }).toContain("charge …");
    const waiting = await places(view);
    await letGo();
    const figures = /samples [\d,]+ min [^…]* mean [^…]* max [^…]* (integral|charge|energy) [^…]*$/;
    for (const l of await lines.all()) await expect.poll(() => words(l), { timeout: 10_000 }).toMatch(figures);
    await expect.poll(() => words(lines.nth(1)), { timeout: 10_000 }).toMatch(/^I samples \d+ min 1\.\d+ mA mean 1\.\d+ mA max 1\.\d+ mA charge \d\.\d+ µC$/);
    expect(await places(view), "filled").toEqual(waiting);
    await select(page, view, 0.45, 0.99);
    await expect.poll(() => words(lines.nth(1)), { timeout: 10_000 }).toMatch(/ charge \d\d\.\d+ µC$/);
    expect(await places(view), "another stretch").toEqual(waiting);
    const all = await seen(view);
    const filled = all.lines.filter((l) => l.length > 0).map((l) => l.slice(-3));
    expect(new Set(filled.map((l) => JSON.stringify(l))).size, JSON.stringify(all.lines)).toBe(1);
  });
}

test("statistics from A to B wait while a cursor is dragged, its value following, and are read once it's let go", async ({ page }) => {
  const view = await ready(page, "fixtures/energy.tickwave");
  await select(page, view, 0.45, 0.6);
  await openList(view, "marks");
  const charge = view.locator(".readout .line", { hasText: "charge" });
  await expect.poll(() => words(charge), { timeout: 10_000 }).toMatch(/ charge \d+\.\d+ µC$/);
  const was = await words(charge);
  const asked = await noteAsked(page);
  const flag = (await view.locator("[data-cursor=b]").boundingBox())!;
  const [x, y] = [flag.x + 8, flag.y + flag.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  // The first line gives B's time, and follows it.
  const first = view.locator(".readout .line").first();
  for (const dx of [40, 80, 120]) {
    const time = await words(first);
    await page.mouse.move(x + dx, y, { steps: 3 });
    await expect.poll(() => words(first)).not.toBe(time);
    await expect.poll(() => words(charge)).toContain("charge …");
  }
  expect(await asked("statistics")).toBe(0);
  await page.mouse.up();
  await expect.poll(() => words(charge), { timeout: 10_000 }).toMatch(/ charge \d+\.\d+ µC$/);
  expect(await words(charge)).not.toBe(was);
  expect(await asked("statistics")).toBeGreaterThan(0);
});

test("a stretch set with no list open reads the periods of the one channel the page hears of, and the list every channel's", async ({ page }) => {
  const view = await ready(page);
  const asked = await noteAsked(page);
  const heard = view.evaluate((v) => new Promise<{ periods: { channel: string } | null; edges: Record<string, number> }>((done) => v.addEventListener("tickwave-select", (e) => done((e as CustomEvent).detail), { once: true })));
  await select(page, view, 0.3, 0.8);
  const { periods, edges } = await heard;
  expect([periods?.channel, Object.keys(edges)]).toEqual(["SWCLK", ["SWCLK", "SWDIO"]]);
  expect(await asked("periods")).toBe(1);
  await openList(view, "marks");
  await expect(view.locator(".readout .line", { hasText: "from A to B" })).toContainText(["SWCLK", "SWDIO"]);
  await expect.poll(() => asked("periods")).toBeGreaterThan(1);
});

test("a stretch overtaken while its statistics are read leaves the next one's figures, and tickwave-select gives those alone", async ({ page }) => {
  // Its analog rows alone: the first readout has nothing else to wait for.
  const view = await ready(page, "fixtures/energy.tickwave&channels=V%20I%20P");
  await view.evaluate((v) => {
    const w = window as unknown as { selects: unknown[] };
    w.selects = [];
    v.addEventListener("tickwave-select", (e) => w.selects.push((e as CustomEvent).detail));
  });
  const readout = view.locator(".readout");
  await holdFirst(page, ["statistics"], 1500);
  await select(page, view, 0.05, 0.2);
  await openList(view, "marks");
  await select(page, view, 0.05, 0.9);
  const charge = readout.locator(".line", { hasText: "charge" });
  await expect.poll(() => words(charge), { timeout: 10_000 }).toMatch(/ charge \d\d\.\d+ µC$/);
  const shown = await readout.textContent();
  await page.waitForTimeout(2000);
  expect(await readout.textContent()).toBe(shown);
  const selects = await page.evaluate(() => (window as unknown as { selects: { statistics: Record<string, { samples: number; integral: number }> }[] }).selects);
  expect(selects.length).toBe(1);
  expect(Object.keys(selects[0].statistics)).toEqual(["V", "I", "P"]);
  const { samples, integral } = selects[0].statistics.I;
  await expect.poll(() => words(charge), { timeout: 10_000 }).toContain(`samples ${samples.toLocaleString("en-US")} `);
  await expect.poll(() => words(charge), { timeout: 10_000 }).toContain(`charge ${(integral * 1e6).toPrecision(4)}`);
  // A stretch whose recording gives way to another while its statistics are read says nothing.
  await holdFirst(page, ["statistics"], 1500);
  await select(page, view, 0.05, 0.2);
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/identify-swd.tickwave"));
  await page.waitForTimeout(2500);
  await expect(entry(view, "marks")).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as { selects: unknown[] }).selects.length)).toBe(1);
});

for (const width of [1280, 320]) {
  test(`at ${width}, a stretch of too many samples to read says so in the room its figures had, with none fetched for them; a shorter one is read, once for as long as the cursors stay`, async ({ page }, info) => {
    // 4,200,000 floats, whose overview keeps no sums, past the 4,000,000 the readout reads.
    const folder = info.outputPath("export");
    mkdirSync(folder, { recursive: true });
    writeFileSync(`${folder}/analog_0.bin`, saleaeAnalog(1_000_000, fours(4_200_000)));
    const file = info.outputPath("long.tickwave");
    execFileSync("../target/release/tickwave", ["convert", "saleae", folder, "--channel", "analog_0=load", "--unit", "load=A", "--level", "1", "-o", file], { stdio: "ignore" });
    const bytes = readFileSync(file);
    const fetched: [number, number][] = [];
    await page.route("**/fixtures/long.tickwave", (r) => {
      const [, a, b] = /^bytes=(\d*)-(\d*)$/.exec(r.request().headers().range ?? "") ?? [];
      const from = a ? Number(a) : Math.max(0, bytes.length - Number(b));
      const to = a && b ? Math.min(Number(b) + 1, bytes.length) : bytes.length;
      fetched.push([from, to]);
      return r.fulfill({ status: 206, body: bytes.subarray(from, to), headers: { "content-range": `bytes ${from}-${to - 1}/${bytes.length}`, "accept-ranges": "bytes" } });
    });
    await page.setViewportSize({ width, height: 1200 });
    const view = await ready(page, "fixtures/long.tickwave");
    fetched.length = 0;
    await view.evaluate((v) => v.addEventListener("tickwave-select", () => (window as unknown as { heard: number }).heard++));
    const heard = () => page.evaluate(() => ((window as unknown as { heard?: number }).heard ??= 0));
    await heard();
    const line = view.locator(".readout .line", { hasText: "samples" });
    await select(page, view, 0.001, 0.999);
    await expect.poll(() => heard()).toBe(1);
    expect(fetched).toEqual([]);
    await openList(view, "marks");
    await watch(view);
    await expect.poll(() => words(line), { timeout: 10_000 }).toMatch(/^load samples 4,[12]\d\d,\d\d\d too many to read: select at most 4,000,000$/);
    // Its value at each cursor, from the block that has it.
    const read = fetched.reduce((n, [from, to]) => n + to - from, 0);
    expect(read).toBeLessThan(bytes.length / 2);
    const all = await seen(view);
    const filled = all.lines.filter((l) => l.length > 0).map((l) => l.slice(-1));
    expect(new Set(filled.map((l) => JSON.stringify(l))).size, JSON.stringify(all.lines)).toBe(1);
    fetched.length = 0;
    await select(page, view, 0.2, 0.5);
    await expect.poll(() => words(line), { timeout: 10_000 }).toMatch(/ mean 875\.0 mA max 2\.500 A charge \d+\.\d+ m?C$/);
    expect(fetched.length).toBeGreaterThan(0);
    const asked = await noteAsked(page);
    // Another name has the readout written anew, over the same stretch.
    await view.evaluate((v) => ((v as unknown as { names: Record<string, string> }).names = { load: "the load" }));
    await expect.poll(() => words(line), { timeout: 10_000 }).toMatch(/^the load samples .* mean 875\.0 /);
    expect(await asked("statistics")).toBe(0);
  });
}
