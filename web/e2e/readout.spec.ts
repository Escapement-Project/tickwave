// A view's readout keeps its lines' heights as they fill (AGENTS.md, "Nothing moves under the
// reader"): the selection's counts, a "…" until the edges are counted, and its periods, nothing
// until they are worked out, then a menu and figures. The figures are in a font of their own,
// here one whose line is taller than the text's, so a line that held only the text's font would
// grow when they came. The worker's counts are held back, so the lines are seen waiting.

import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { test, expect, type Locator, type Page } from "@playwright/test";
import { fours, saleaeAnalog } from "../test/saleae.ts";

const FONTS = "--font-text: 'DejaVu Sans', sans-serif; --font-figures: 'C059', serif";

/** Holds each count, period and analog statistic read back by `ms`, so the readout waits for them. */
async function holdCounts(page: Page, ms: number): Promise<void> {
  await page.evaluate((ms) => {
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
      const msg = m as { op?: string; requests?: { op?: string }[] };
      const ops = msg?.op === "batch" ? (msg.requests ?? []).map((r) => r?.op) : [msg?.op];
      const send = () => (post as (...a: unknown[]) => void).call(this, m, ...rest);
      if (ops.some((op) => op === "edgeCount" || op === "periods" || op === "edges" || op === "statistics")) setTimeout(send, ms);
      else send();
    };
  }, ms);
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

async function ready(page: Page, src?: string): Promise<Locator> {
  await page.goto(`/e2e/pages/view.html?open&style=${encodeURIComponent(FONTS)}${src ? `&src=${src}` : ""}`);
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector("canvas")!.style.height), { timeout: 20_000 }).not.toBe("");
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  await page.evaluate(() => document.fonts.ready);
  return view;
}

/** Drags along the time axis from `from` to `to`, as shares of the plot's width. */
async function select(page: Page, view: Locator, from: number, to: number): Promise<void> {
  const box = (await view.locator(".plot").boundingBox())!;
  const y = box.y + box.height - 10;
  await page.mouse.move(box.x + box.width * from, y);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * to, y, { steps: 6 });
  await page.mouse.up();
}

test("a selection's readout keeps each line's height from the first it shows, while its counts and periods are worked out and once they are", async ({ page }) => {
  const view = await ready(page);
  await holdCounts(page, 400);
  await watch(view);
  await select(page, view, 0.45, 0.8);
  await expect(view.locator(".readout select")).toHaveCount(1, { timeout: 10_000 });
  await expect(view.locator(".readout")).toContainText("median");
  const all = await seen(view);
  // From the empty readout, a cursor's line tall, to its first lines: from there, waiting lines,
  // then filled ones, three lines throughout, each as tall as it was, and the readout too.
  expect(all.lines[0]).toEqual([]);
  const [readout, lines] = [all.readout.slice(1), all.lines.slice(1)];
  expect(all.waited, "the lines were seen waiting").toBe(true);
  expect(new Set(lines.map((l) => JSON.stringify(l))).size, JSON.stringify(all.lines)).toBe(1);
  expect(lines[0].length).toBe(3);
  expect(new Set(readout).size, JSON.stringify(all.readout)).toBe(1);
});

test("a second selection's readout, its counts waiting again, keeps the heights the first one's lines took", async ({ page }) => {
  const view = await ready(page);
  await select(page, view, 0.45, 0.8);
  await expect(view.locator(".readout")).toContainText("median");
  await holdCounts(page, 400);
  await watch(view);
  await select(page, view, 0.5, 0.9);
  await expect(view.locator(".readout")).toContainText("…");
  await expect(view.locator(".readout")).toContainText("median", { timeout: 10_000 });
  const { readout, lines, waited } = await seen(view);
  expect(waited).toBe(true);
  expect(new Set(lines.map((l) => JSON.stringify(l))).size, JSON.stringify(lines)).toBe(1);
  expect(new Set(readout).size, JSON.stringify(readout)).toBe(1);
});

for (const width of [1280, 390]) {
  test(`at ${width}, the readout keeps a cursor's line from the view's first layout, which a cursor's own line moves nothing past; the first selection grows it once, and after that a selection, Clear and a cursor move nothing under the view`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    const view = await ready(page);
    const readout = view.locator(".readout");
    const foot = () => view.evaluate((v) => Math.round(v.getBoundingClientRect().bottom));
    const box = (await view.locator(".plot").boundingBox())!;
    const cursor = async () => {
      await page.mouse.click(box.x + box.width * 0.5, box.y + 60);
      await expect(readout).toContainText("A ");
    };
    const clear = async () => {
      await readout.locator(".clear").click();
      await expect(readout).toBeEmpty();
    };
    // A cursor: its own line takes the room laid out for it; each channel's line under it, which
    // the room doesn't hold, grows the readout by its height alone.
    const laid = await foot();
    await cursor();
    const under = await readout.evaluate((r) => {
      const lines = [...r.querySelectorAll(":scope > .line")].slice(1);
      const gap = parseFloat(getComputedStyle(r).rowGap);
      return lines.reduce((h, l) => h + l.getBoundingClientRect().height + gap, 0);
    });
    expect(Math.abs((await foot()) - laid - under), `${await foot()} from ${laid}, its channels' lines ${under}`).toBeLessThanOrEqual(1);
    // From a fresh layout: the first selection grows it once, and nothing after moves it.
    await page.reload();
    const again = await ready(page);
    const start = await again.evaluate((v) => Math.round(v.getBoundingClientRect().bottom));
    await select(page, again, 0.45, 0.8);
    await expect(readout).toContainText("median");
    const grown = await foot();
    expect(grown, "the first selection").toBeGreaterThan(start);
    await select(page, again, 0.5, 0.9);
    await expect(readout).toContainText("median");
    expect(await foot(), "a second selection").toBe(grown);
    await clear();
    expect(await foot(), "Clear").toBe(grown);
    await cursor();
    expect(await foot(), "a cursor").toBe(grown);
  });
}

for (const width of [1280, 390]) {
  test(`at ${width}, an open view's readout has a cursor's line of room in the update that shows it, before the footer, and keeps that room once the footer is in`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await ready(page);
    // A second view, made here: the update its attributes queue runs before this task ends, so
    // nothing has been painted, and nothing fetched, when the readout is measured.
    const early = await page.evaluate((style) => {
      const v = document.createElement("tickwave-view");
      v.id = "w";
      v.setAttribute("src", "../../fixtures/identify-swd.tickwave");
      v.setAttribute("open", "");
      v.setAttribute("style", style);
      document.body.append(v);
      return Promise.resolve().then(() => {
        const r = v.shadowRoot!.querySelector(".readout")!;
        const pad = parseFloat(getComputedStyle(r).paddingTop);
        return { height: r.getBoundingClientRect().height, pad };
      });
    }, FONTS);
    expect(early.height, "a line's room before any frame").toBeGreaterThan(early.pad + 10);
    const view = page.locator("#w");
    await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector("canvas")!.style.height), { timeout: 20_000 }).not.toBe("");
    await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
    const after = await view.evaluate((v) => v.shadowRoot!.querySelector(".readout")!.getBoundingClientRect().height);
    expect(after, "the room once the footer is in").toBe(early.height);
  });
}

test("Clear, at the end of the readout's first line, removes the cursors and the selection as Escape does, and gives the focus to the plot", async ({ page }) => {
  const view = await ready(page);
  const readout = view.locator(".readout");
  const clear = readout.locator(".clear");
  await expect(clear).toHaveCount(0);
  const box = (await view.locator(".plot").boundingBox())!;
  await page.mouse.click(box.x + box.width * 0.5, box.y + 60);
  await select(page, view, 0.45, 0.8);
  await expect(readout).toContainText("Selection");
  await expect(readout.locator(":scope > .line").first().locator(".clear")).toHaveCount(1);
  await expect(clear).toHaveCount(1);
  await clear.click();
  await expect(readout).toBeEmpty();
  const marks = await view.evaluate((v) => {
    const x = v as unknown as { cursors: unknown; selection: unknown };
    return [x.cursors, x.selection];
  });
  expect(marks).toEqual([{ a: null, b: null }, null]);
  await expect(view.locator(".plot")).toBeFocused();
});

test.describe("on touch", () => {
  test.use({ hasTouch: true, viewport: { width: 390, height: 844 } });

  test("a first tap's line under the plot says the next tap places B; a click's says nothing of it, and once B is placed, neither does a tap's", async ({ page }) => {
    const view = await ready(page);
    const first = view.locator(".readout > .line").first();
    const box = (await view.locator(".plot").boundingBox())!;
    await page.touchscreen.tap(box.x + box.width * 0.5, box.y + 60);
    await expect(first).toContainText("A ");
    await expect(first).toContainText("Tap again to place B");
    await page.touchscreen.tap(box.x + box.width * 0.6, box.y + 60);
    await expect(first).toContainText("Δt");
    await expect(first).not.toContainText("Tap again");
    // A click places A with no word of a tap.
    await view.locator(".readout .clear").click();
    await page.mouse.click(box.x + box.width * 0.5, box.y + 60);
    await expect(first).toContainText("A ");
    await expect(first).not.toContainText("Tap again");
  });
});

test("Clear makes the readout's first line no taller", async ({ page }) => {
  const view = await ready(page);
  await select(page, view, 0.45, 0.8);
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
 * a selection's readout waits, cursor A is placed, then B with the reading B's line waits for
 * held, then A again, which clears B. The readout stays A's alone. */
async function overtaken(page: Page, src: string | undefined, ops: string[]): Promise<void> {
  const view = await ready(page, src);
  const readout = view.locator(".readout");
  await select(page, view, 0.45, 0.8);
  await expect(readout).toContainText("Selection", { timeout: 10_000 });
  const box = (await view.locator(".plot").boundingBox())!;
  // The first row's middle, from the handle at its lower edge.
  const handle = (await view.locator('[part="row-handle"]').first().boundingBox())!;
  const y = (box.y + handle.y + handle.height / 2) / 2;
  const click = (share: number) => page.mouse.click(box.x + box.width * share, y);
  await click(0.5);
  await expect(readout).toContainText("A ");
  await holdFirst(page, ops, 1500);
  await click(0.6);
  await click(0.55);
  await expect.poll(() => readout.textContent(), { timeout: 10_000 }).not.toContain("B ");
  await page.waitForTimeout(300);
  const shown = await readout.textContent();
  // Past the hold: B's readout has its reading, and goes no further.
  await page.waitForTimeout(2000);
  expect(await readout.textContent()).toBe(shown);
}

test("a readout overtaken while an analog channel's value at a cursor is read leaves the next one's lines", async ({ page }) => {
  // Its analog rows alone: no digital row's read after the value's would stop it.
  await overtaken(page, "fixtures/energy.tickwave&channels=V%20I", ["samples"]);
});

test("a readout overtaken while a digital channel's pulse at a cursor is read leaves the next one's lines", async ({ page }) => {
  await overtaken(page, undefined, ["edges"]);
});

test("a readout overtaken while a selection's edges are counted leaves the next one's lines", async ({ page }) => {
  const view = await ready(page);
  const readout = view.locator(".readout");
  await holdFirst(page, ["edgeCount", "periods", "edges"], 1500);
  await select(page, view, 0.2, 0.4);
  await select(page, view, 0.5, 0.9);
  await expect(readout).toContainText("median", { timeout: 10_000 });
  const shown = await readout.textContent();
  // Past the hold: the first selection's readout has its counts, and goes no further.
  await page.waitForTimeout(2000);
  expect(await readout.textContent()).toBe(shown);
});

test("the channel chosen for periods stays chosen as the readout shows its periods", async ({ page }) => {
  const view = await ready(page);
  const readout = view.locator(".readout");
  await select(page, view, 0.45, 0.8);
  await expect(readout).toContainText("median", { timeout: 10_000 });
  const menu = readout.locator("select");
  const first = await readout.textContent();
  await menu.selectOption({ label: "SWDIO" });
  await expect.poll(() => readout.textContent(), { timeout: 10_000 }).not.toBe(first);
  await expect(readout).toContainText("median");
  await expect(readout.locator("select")).toHaveValue(await menu.locator("option", { hasText: "SWDIO" }).getAttribute("value") ?? "");
});

test("over a span holding a gap, the readout says so beside the channel's edges, its periods and its periods from A to B", async ({ page }) => {
  // crates/format/examples/gaps.rs: middle-gap's A is not known from 600 to 700 µs; B is known
  // throughout.
  const view = await ready(page, "fixtures/middle-gap.tickwave");
  const readout = view.locator(".readout");
  await select(page, view, 0.1, 0.95);
  await expect(readout.locator(".line", { hasText: "Selection" })).toContainText(/Selection \d+\.\d+\sµs to 9\d\d\.\d+\sµs/);
  const counts = readout.locator(".line", { hasText: "edges" });
  await expect(counts).toHaveText(/^A [\d,]+\sedges, 1 gap in span B [\d,]+\sedges?$/);
  await expect(readout.locator(".line", { hasText: "Periods of" })).toHaveText(/ 1 gap in span$/);
  // A span short of the gap says nothing of it.
  await select(page, view, 0.1, 0.5);
  await expect(readout.locator(".line", { hasText: "Selection" })).toContainText(/ to [1-5]\d\d\.\d+\sµs/);
  await expect(counts).toHaveText(/^A [\d,]+\sedges? B [\d,]+\sedges?$/);
  await expect(readout).not.toContainText("gap in span");
  // Cursors either side of the gap: A's periods from A to B say so, B's don't.
  const box = (await view.locator(".plot").boundingBox())!;
  const row = box.y + box.height * 0.25;
  await page.mouse.click(box.x + box.width * 0.1, row);
  await page.mouse.click(box.x + box.width * 0.95, row);
  await expect(readout.locator(".line", { hasText: "A from A to B" })).toHaveText(/ 1 gap in span$/);
  await expect(readout.locator(".line", { hasText: "B from A to B" })).not.toContainText("gap in span");
});

test("over a stretched recording, a selection's periods, its event's and a pulse at a cursor count the source's ticks", async ({ page }, info) => {
  // middle-gap's A, a 10 µs clock of 10,000 of its source's ticks, each lengthened by 330 ppm:
  // every period lasts 10,003.3 of the recording's, though its edges lie 10,003 or 10,004 apart.
  const file = info.outputPath("stretched.tickwave");
  execFileSync("../target/release/tickwave", ["merge", "fixtures/middle-gap.tickwave", "fixtures/leading-gap.tickwave", "-o", file, "--stretch", "1=+330ppm"], { stdio: "ignore" });
  await page.route("**/fixtures/stretched.tickwave", (r) => r.fulfill({ body: readFileSync(file) }));
  const view = await ready(page, "fixtures/stretched.tickwave");
  const selected = view.evaluate((v) => new Promise((done) => v.addEventListener("tickwave-select", (e) => done((e as CustomEvent<{ periods: unknown }>).detail.periods), { once: true })));
  await select(page, view, 0.41, 0.58);
  const readout = view.locator(".readout");
  await expect(readout.locator(".line", { hasText: "Periods of" })).toContainText(/min 10\.003\sµs median 10\.003\sµs max 10\.003\sµs/);
  expect(await selected).toMatchObject({ channel: "A", min: 10_003.3, median: 10_003.3, max: 10_003.3 });
  const box = (await view.locator(".plot").boundingBox())!;
  await page.mouse.click(box.x + box.width * 0.45, box.y + box.height * 0.1);
  await expect(readout.locator(".line", { hasText: "1/width" }).first()).toHaveText(/^A (high|low) 5\.002\sµs 1\/width 199\.93\skHz period 10\.003\sµs 99\.967\skHz duty 50\.00\s%$/);
});

/** Places cursors at `ticks`, each by Enter at the middle of a narrow window. */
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
}

test("a period that ends on the later cursor counts between them, and a gap that starts on it isn't in the span", async ({ page }) => {
  // crates/format/examples/gaps.rs: middle-gap's A rises every 10 µs from 400 to 590 µs, and is not
  // known from 600 to 700 µs.
  const view = await ready(page, "fixtures/middle-gap.tickwave");
  const between = view.locator(".readout .line", { hasText: "A from A to B" });
  await cursorsAt(page, view, 410_000, 510_000);
  await expect(between).toHaveText(/^A from A to B count 10 .* mean of 10 periods$/);
  await cursorsAt(page, view, 510_000, 410_000);
  await expect(between).toHaveText(/^A from A to B count 10 .* mean of 10 periods$/);
  await cursorsAt(page, view, 500_000, 600_000);
  await expect(between).toHaveText(/^A from A to B count 9 .* mean of 9 periods$/);
});

test("cursors give a value's difference to its readings' last digit, and the first pulse of a channel that starts on an edge its edges", async ({ page }) => {
  // crates/format/examples/energy.rs: I's samples 50 and 100 are 1,250,950 and 1,500,900 nA, read
  // to four figures. DIO0 has two edges at tick 0, and is low from the second to tick 100,000.
  const view = await ready(page, "fixtures/energy.tickwave");
  await cursorsAt(page, view, 48_000, 96_000);
  const line = (name: string) => view.locator(".readout .line", { hasText: new RegExp(`^${name} (A|low|high) `) });
  await expect.poll(() => words(line("I"))).toBe("I A 1.251 mA B 1.501 mA Δ 250 µA charge 625.3 nC");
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
  test(`at ${width}, a selection reads each analog channel's statistics on a line of its own, which keeps its height and its figures' places as they come and as the selection changes`, async ({ page }) => {
    await page.setViewportSize({ width, height: 1200 });
    const view = await ready(page, "fixtures/energy.tickwave");
    await holdCounts(page, 400);
    await watch(view);
    await select(page, view, 0.45, 0.55);
    const lines = view.locator(".readout .line", { hasText: "samples" });
    await expect(lines).toHaveCount(3);
    await expect.poll(() => words(lines.nth(1)), { timeout: 10_000 }).toContain("charge …");
    const waiting = await places(view);
    const figures = /samples [\d,]+ min [^…]* mean [^…]* max [^…]* (integral|charge|energy) [^…]*$/;
    for (const l of await lines.all()) await expect.poll(() => words(l), { timeout: 10_000 }).toMatch(figures);
    await expect.poll(() => words(lines.nth(1)), { timeout: 10_000 }).toMatch(/^I samples \d+ min 1\.\d+ mA mean 1\.\d+ mA max 1\.\d+ mA charge \d\.\d+ µC$/);
    expect(await places(view), "filled").toEqual(waiting);
    await select(page, view, 0.45, 0.99);
    await expect.poll(() => words(lines.nth(1)), { timeout: 10_000 }).toMatch(/ charge \d\d\.\d+ µC$/);
    expect(await places(view), "another selection").toEqual(waiting);
    const all = await seen(view);
    const filled = all.lines.filter((l) => l.length > 0).map((l) => l.slice(-3));
    expect(new Set(filled.map((l) => JSON.stringify(l))).size, JSON.stringify(all.lines)).toBe(1);
  });
}

test("the cursors' line gives the charge and the energy between them, as a span from one to the other does, and waits in place", async ({ page }) => {
  const view = await ready(page, "fixtures/energy.tickwave&channels=V%20I%20P");
  const plot = view.locator(".plot");
  const box = (await plot.boundingBox())!;
  const line = (name: string) => view.locator(".readout .line", { hasText: new RegExp(`^${name} A `) });
  await holdFirst(page, ["statistics"], 1500);
  for (const f of [0.8, 0.3]) await plot.click({ position: { x: box.width * f, y: 60 } });
  await expect.poll(() => words(line("I"))).toContain("charge …");
  const waiting = (await line("I").locator(".held").boundingBox())!;
  await expect.poll(() => words(line("I")), { timeout: 10_000 }).toMatch(/ charge \d+\.\d+ µC$/);
  expect(await line("I").locator(".held").boundingBox()).toEqual(waiting);
  await expect.poll(() => words(line("P")), { timeout: 10_000 }).toMatch(/ energy \d+\.\d+ µJ$/);
  // Volts make no such figure.
  expect(await words(line("V"))).not.toContain("integral");
  const [charge, energy] = [(await words(line("I"))).match(/charge .*/)![0], (await words(line("P"))).match(/energy .*/)![0]];
  // The span dragged from one to the other, a few pixels off each. Shift, as a drag by itself takes a
  // cursor along.
  const { x, y, width } = (await plot.boundingBox())!;
  await page.keyboard.down("Shift");
  await page.mouse.move(x + width * 0.3 + 3, y + 60);
  await page.mouse.down();
  await page.mouse.move(x + width * 0.8 - 3, y + 60, { steps: 6 });
  await page.mouse.up();
  await page.keyboard.up("Shift");
  const spans = view.locator(".readout .line", { hasText: "samples" });
  await expect.poll(() => words(spans.nth(1)), { timeout: 10_000 }).toContain(charge);
  await expect.poll(() => words(spans.nth(2)), { timeout: 10_000 }).toContain(energy);
});

test("a selection overtaken while its statistics are read leaves the next one's figures, and tickwave-select gives those alone", async ({ page }) => {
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
  // A selection whose recording gives way to another while its statistics are read says nothing.
  await holdFirst(page, ["statistics"], 1500);
  await select(page, view, 0.05, 0.2);
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/identify-swd.tickwave"));
  await page.waitForTimeout(2500);
  await expect(readout).toBeEmpty();
  expect(await page.evaluate(() => (window as unknown as { selects: unknown[] }).selects.length)).toBe(1);
});

for (const width of [1280, 320]) {
  test(`at ${width}, a span of too many samples to read says so in the room its figures had, with nothing fetched; a shorter one is read, once for as long as it is selected`, async ({ page }, info) => {
    // 4,200,000 floats, whose overview keeps no sums, past the 4,000,000 a selection reads.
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
    await watch(view);
    fetched.length = 0;
    const line = view.locator(".readout .line", { hasText: "samples" });
    await select(page, view, 0.001, 0.999);
    await expect.poll(() => words(line), { timeout: 10_000 }).toMatch(/^load samples 4,[12]\d\d,\d\d\d too many to read: select at most 4,000,000$/);
    expect(fetched).toEqual([]);
    const all = await seen(view);
    const filled = all.lines.filter((l) => l.length > 0).map((l) => l.slice(-1));
    expect(new Set(filled.map((l) => JSON.stringify(l))).size, JSON.stringify(all.lines)).toBe(1);
    await select(page, view, 0.3, 0.5);
    await expect.poll(() => words(line), { timeout: 10_000 }).toMatch(/ mean 875\.0 mA max 2\.500 A charge \d+\.\d+ m?C$/);
    expect(fetched.length).toBeGreaterThan(0);
    const box = (await view.locator(".plot").boundingBox())!;
    await page.evaluate(() => {
      const post = Worker.prototype.postMessage;
      const w = window as unknown as { asked: string[] };
      w.asked = [];
      Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
        w.asked.push(JSON.stringify(m));
        (post as (...a: unknown[]) => void).call(this, m, ...rest);
      };
    });
    await page.mouse.click(box.x + box.width * 0.4, box.y + 40);
    await expect.poll(() => words(view.locator(".readout")), { timeout: 10_000 }).toContain("A ");
    await expect.poll(() => words(line), { timeout: 10_000 }).toContain("mean 875.0");
    expect((await page.evaluate(() => (window as unknown as { asked: string[] }).asked)).filter((m) => m.includes('"statistics"'))).toEqual([]);
  });
}
