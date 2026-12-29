// The list A to B, in the shelf: what each row says of its channel, that it keeps its rows' and its
// figures' places as they come and as the cursors move (AGENTS.md, "Nothing moves under the
// reader"), where a press on a figure goes, and what is copied. The figures are in a font of their
// own, taller than the text's, and the worker's counts are held back, so rows are seen waiting.

import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { test, expect, type Locator, type Page } from "@playwright/test";
import { fours, saleaeAnalog } from "../test/saleae.ts";
import { holdCounts } from "./held.ts";
import { FONTS, addTall } from "./fonts.ts";
import { filled, flag, goes, measure, openMeasure, quiet, row, said, saidOf } from "./measures.ts";
import { rowMiddle } from "./rows.ts";
import { list, shelf, tool } from "./shelf.ts";

/** Notes where every row and figure of the list lies, each time one changes from here on. */
async function watch(view: Locator): Promise<void> {
  await view.evaluate((v) => {
    const el = v.shadowRoot!.querySelector(".measure")!;
    const seen = { places: [] as string[], waited: false };
    (v as unknown as { e2eSeen: typeof seen }).e2eSeen = seen;
    const px = (x: number) => Math.round(x * 100) / 100;
    const record = () => {
      const at = [...el.querySelectorAll("tr")].map((tr) => {
        const { top, height } = tr.getBoundingClientRect();
        // Where a cell ends: words stand in the columns of several figures.
        return [px(top), px(height), ...[...tr.closest("table")!.querySelectorAll(".heads th")].map((th) => px(th.getBoundingClientRect().right))];
      });
      if (at.length === 0) return;
      const now = JSON.stringify(at);
      if (seen.places.at(-1) !== now) seen.places.push(now);
      seen.waited ||= el.textContent!.includes("\u2026");
    };
    new MutationObserver(record).observe(el, { childList: true, subtree: true, characterData: true, attributes: true });
    new ResizeObserver(record).observe(el.querySelector("table")!);
    record();
  });
}

const seen = (view: Locator) => view.evaluate((v) => (v as unknown as { e2eSeen: { places: string[]; waited: boolean } }).e2eSeen);

/** Holds the first message to the worker from here on that asks one of `ops`, by `ms`: the
 * list that asked it is overtaken by the next one asked. */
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
  await page.goto(`/e2e/pages/view.html?open&editor&style=${encodeURIComponent(FONTS)}${src ? `&src=${src}` : ""}`);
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

/** Sets A and B at ticks, as the page does. */
const set = (view: Locator, start: number, end: number) => view.evaluate((v, s) => void ((v as unknown as { selection: unknown }).selection = s), { start, end });

const cursors = (view: Locator) => view.evaluate((v) => (v as unknown as { cursors: { a: number | null; b: number | null } }).cursors);
const windowOf = (view: Locator) => view.evaluate(async (v) => {
  const e = v as unknown as { window: { start: number; end: number }; settled(): Promise<void> };
  await e.settled();
  return e.window;
});

test("the list keeps every row's and figure's place from the first it shows, while its figures are worked out and once they are", async ({ page }) => {
  const view = await ready(page, "fixtures/energy.tickwave");
  const letGo = await holdCounts(page);
  await select(page, view, 0.45, 0.8);
  await openMeasure(view);
  await watch(view);
  await expect(measure(view).locator("tr.of")).toHaveCount(6);
  await expect.poll(saidOf(view, "I")).toMatch(/ \| … \| … \| … \| …$/);
  await letGo();
  await filled(view);
  await expect.poll(saidOf(view, "I")).toMatch(/ µC$/);
  const { places, waited } = await seen(view);
  expect(waited, "rows were seen waiting").toBe(true);
  expect(places).toHaveLength(1);
});

test("a wire that gets edges as B is dragged moves no row and no figure", async ({ page }) => {
  // crates/format/examples/gaps.rs: middle-gap's A is low to 400 µs and rises every 10 µs from
  // there.
  const view = await ready(page, "fixtures/middle-gap.tickwave");
  await set(view, 210_000, 300_000);
  await openMeasure(view);
  await expect.poll(() => said(view)).toEqual({ A: "stays low", B: "stays low" });
  await watch(view);
  const at = (await flag(view, "b").boundingBox())!;
  const [box, y] = [(await view.locator(".plot").boundingBox())!, at.y + at.height / 2];
  await page.mouse.move(at.x + 8, y);
  await page.mouse.down();
  await page.mouse.move(at.x + 8 + box.width * 0.2, y, { steps: 5 });
  await expect.poll(saidOf(view, "A")).toMatch(/^\d+ \| \d+ \| 10\.000 µs \| 10\.000 µs \| 10\.000 µs \| 100\.0+ kHz$/);
  await page.mouse.up();
  expect((await seen(view)).places).toHaveLength(1);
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

/** The open list as the cursors are moved twice, its reading after the first move waiting for one
 * of `ops`, held: once that comes, the figures of the second stay as they are. */
async function overtaken(page: Page, view: Locator, ops: string[], first: () => Promise<void>, second: () => Promise<void>): Promise<void> {
  await openMeasure(view);
  const before = await filled(view);
  await holdFirst(page, ops, 1500);
  await first();
  await second();
  // The last figures stand a moment.
  await expect.poll(() => said(view)).not.toEqual(before);
  const shown = await filled(view);
  // Past the hold: the first reading is in, and goes no further.
  await page.waitForTimeout(2000);
  expect(await said(view)).toEqual(shown);
}

/** Moves cursor A to a time typed in its flag. */
async function typeA(view: Locator, time: string): Promise<void> {
  const field = flag(view, "a").locator("input");
  await field.fill(time);
  await field.press("Enter");
  await expect(quiet(view)).toHaveText(new RegExp(`^${time.split(" ")[0]}`));
}

for (const [what, src, ops, times] of [
  // Its analog rows alone: no digital row's read after the value's would stop it.
  ["an analog channel's value at a cursor is read", "fixtures/energy.tickwave&channels=V%20I", ["samples"], ["8 ms", "22 ms"]],
  ["a digital channel's pulse at a cursor is read", undefined, ["edges"], ["380 ms", "440 ms"]],
] as const) {
  test(`a list overtaken while ${what} leaves the next one's figures`, async ({ page }) => {
    const view = await ready(page, src);
    const box = (await view.locator(".plot").boundingBox())!;
    await page.mouse.click(box.x + box.width * 0.5, box.y + (await rowMiddle(view, null)));
    await overtaken(page, view, [...ops], () => typeA(view, times[0]), () => typeA(view, times[1]));
  });
}

test("a list overtaken while the edges from A to B are counted leaves the next one's figures", async ({ page }) => {
  const view = await ready(page, "fixtures/middle-gap.tickwave");
  await set(view, 210_000, 300_000);
  await overtaken(page, view, ["edgeCount", "cycles", "edges"], () => set(view, 210_000, 420_000), () => set(view, 210_000, 500_000));
  await expect.poll(saidOf(view, "A")).toMatch(/^\d\d \| /);
});

test("a row whose channel wasn't recorded all through A to B says how many gaps it meets, and none stays at a level it may have left", async ({ page }) => {
  // crates/format/examples/gaps.rs: middle-gap's A is not known from 600 to 700 µs; B is known
  // throughout, and low from 200 µs.
  const view = await ready(page, "fixtures/middle-gap.tickwave");
  await set(view, 300_000, 950_000);
  await openMeasure(view);
  await expect.poll(saidOf(view, "A")).toMatch(/^\d+ \| \d+ \| .* \(1 gap in span\)$/);
  await expect.poll(saidOf(view, "B")).toBe("stays low");
  // A stretch short of the gap says nothing of it, and one within it nothing but that.
  await set(view, 300_000, 590_000);
  await expect.poll(saidOf(view, "A")).toMatch(/^\d+ \| \d+ \| .* kHz$/);
  await set(view, 610_000, 690_000);
  await expect.poll(saidOf(view, "A")).toBe("0 | 0 | fewer than two rising edges (1 gap in span)");
});

test("over a stretched recording, the list's periods, tickwave-select's and a pulse at a cursor count the source's ticks", async ({ page }, info) => {
  // middle-gap's A, a 10 µs clock of 10,000 of its source's ticks, each lengthened by 330 ppm:
  // every period lasts 10,003.3 of the recording's, though its edges lie 10,003 or 10,004 apart.
  const file = info.outputPath("stretched.tickwave");
  execFileSync("../target/release/tickwave", ["merge", "fixtures/middle-gap.tickwave", "fixtures/leading-gap.tickwave", "-o", file, "--stretch", "1=+330ppm"], { stdio: "ignore" });
  await page.route("**/fixtures/stretched.tickwave", (r) => r.fulfill({ body: readFileSync(file) }));
  const view = await ready(page, "fixtures/stretched.tickwave");
  const selected = view.evaluate((v) => new Promise((done) => v.addEventListener("tickwave-select", (e) => done((e as CustomEvent<{ periods: unknown }>).detail.periods), { once: true })));
  await select(page, view, 0.41, 0.58);
  await openMeasure(view);
  await expect.poll(saidOf(view, "A")).toMatch(/ \| 10\.003 µs \| 10\.003 µs \| 10\.003 µs \| /);
  expect(await selected).toMatchObject({ channel: "A", min: 10_003.3, median: 10_003.3, max: 10_003.3 });
  const box = (await view.locator(".plot").boundingBox())!;
  await page.mouse.click(box.x + box.width * 0.55, box.y + (await rowMiddle(view, "A")));
  await expect.poll(saidOf(view, "A")).toMatch(/^(high|low) \| 5\.002 µs \| 199\.93 kHz \| 10\.003 µs \| 99\.967 kHz \| 50\.00 %$/);
});

/** Places cursors at `ticks`, each by Enter at a narrow window's middle, and opens the list. */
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
  await openMeasure(view);
}

test("a period that ends on the later cursor counts between them, whichever that is, and a gap that starts on it isn't in the span", async ({ page }) => {
  // crates/format/examples/gaps.rs: middle-gap's A rises every 10 µs from 400 to 590 µs, and is not
  // known from 600 to 700 µs.
  const view = await ready(page, "fixtures/middle-gap.tickwave");
  const clock = row(view, "A").locator("td.figures").last();
  for (const [a, b, edges, rises, note] of [
    [410_000, 510_000, 20, 10, "mean of 10 periods"],
    [510_000, 410_000, 20, 10, "mean of 10 periods"],
    [500_000, 600_000, 20, 10, "mean of 9 periods"],
  ] as const) {
    await cursorsAt(page, view, a, b);
    await expect.poll(saidOf(view, "A")).toMatch(new RegExp(`^${edges} \\| ${rises} \\| 10\\.000 µs \\| 10\\.000 µs \\| 10\\.000 µs \\| 100\\.0+ kHz$`));
    await expect(clock).toHaveAttribute("title", note);
  }
});

test("each channel says its values, the change from A, its extremes, its mean and its charge or energy, to its readings' last digit", async ({ page }) => {
  // crates/format/examples/energy.rs: I's samples 50 and 100 are 1,250,950 and 1,500,900 nA, read
  // to four figures.
  const view = await ready(page, "fixtures/energy.tickwave");
  await set(view, 48_000, 96_000);
  await openMeasure(view);
  await expect(quiet(view)).toHaveText(/^500\.00\s*µs, 2\.00000\skHz$/);
  await expect.poll(saidOf(view, "I")).toMatch(/^1\.251 mA \| 1\.501 mA \| 1\.\d+ mA \| 1\.\d+ mA \| 1\.\d+ mA \| 625\.3 nC$/);
  await expect.poll(saidOf(view, "P")).toMatch(/^4\.124 mW \| 4\.939 mW \| 4\.\d+ mW \| 4\.\d+ mW \| 4\.\d+ mW \| 2\.061 µJ$/);
  // A voltage has no charge or energy of its own.
  await expect.poll(saidOf(view, "V")).toMatch(/^3\.297 V \| 3\.291 V \| 3\.\d+ V \| 3\.\d+ V \| 3\.\d+ V$/);
  const cells = (name: string) => row(view, name).locator("td.figures");
  await expect(cells("I").nth(1)).toHaveAttribute("title", /^Δ 250\sµA from A$/);
  await expect(cells("P").nth(1)).toHaveAttribute("title", /^Δ 815\sµW from A$/);
  await expect(cells("I").nth(4)).toHaveAttribute("title", "of 50 samples");
  await expect(measure(view).locator("tbody.analog .heads")).toHaveText("at Aat Bleastgreatestmeancharge, energy");
});

test("where its columns are more than fit, the table fades at its right until it is scrolled there, and never over the names", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 900 });
  const view = await ready(page, "fixtures/energy.tickwave");
  await set(view, 48_000, 96_000);
  await openMeasure(view);
  await expect.poll(saidOf(view, "I")).toContain("625.3 nC");
  /** How wide the table fades at its left and its right, px; none where it doesn't. */
  const fades = () =>
    measure(view).evaluate((m) => {
      const { maskImage } = getComputedStyle(m);
      return maskImage === "none" ? null : [...maskImage.matchAll(/rgb\(0, 0, 0\) ([\d.]+)px/g)].map(([, px]) => Number(px));
    });
  expect(await fades()).toEqual([0, 32]);
  await measure(view).evaluate((m) => m.scrollBy(80, 0));
  await expect.poll(() => measure(view).evaluate((m) => m.classList.contains("before"))).toBe(true);
  expect(await fades()).toEqual([0, 32]);
  await measure(view).evaluate((m) => m.scrollTo(m.scrollWidth, 0));
  await expect.poll(fades).toEqual([0, 0]);
  await page.setViewportSize({ width: 1280, height: 900 });
  await expect.poll(fades).toBeNull();
});

test("with one cursor, the list gives every channel's value at it and the pulse it lies in, and beside its flag stand Measure and what takes it away", async ({ page }) => {
  // DIO0 has two edges at tick 0, and is low from the second to tick 100,000.
  const view = await ready(page, "fixtures/energy.tickwave");
  await cursorsAt(page, view, 48_000);
  await expect(list(view).locator(".names")).toHaveText(/^At A\s*500\.00\sµs$/);
  await expect.poll(saidOf(view, "I")).toBe("1.251 mA");
  await expect.poll(saidOf(view, "DIO0")).toBe("low | 1.04167 ms | 960.000 Hz | 2.08333 ms | 480.000 Hz | 50.0000 %");
  // Low from the capture's start on, so its width is at least that.
  await expect.poll(saidOf(view, "range")).toBe("low | at least 5.00000 ms");
  await expect(view.locator('[part="cursor-tools"] button:visible')).toHaveCount(2);
  await expect(tool(view, "measure")).toHaveAttribute("title", "What each channel reads at A (M)");
  await expect(tool(view, "measure")).toHaveAttribute("aria-pressed", "true");
  await expect(view.locator('[part="cursor-tools"]')).toHaveAttribute("aria-label", "At the cursor");
  await tool(view, "measure").click();
  await expect(shelf(view)).toBeHidden();
  await expect(tool(view, "measure")).toHaveAttribute("aria-pressed", "false");
  await expect(tool(view, "clear")).toHaveAttribute("title", "Take A away");
  await tool(view, "measure").click();
  await expect(measure(view)).toBeVisible();
  // Taken away, nothing is left to say.
  await tool(view, "clear").click();
  await expect(shelf(view)).toBeHidden();
  expect(await cursors(view)).toEqual({ a: null, b: null });
  await expect(view.locator(".plot")).toBeFocused();
});

test("the foot has no entry for A to B, whose list its own cross shuts, the cursors staying", async ({ page }) => {
  const view = await ready(page);
  await set(view, 100_000_000, 200_000_000);
  await expect(view.locator("[data-cursor=b]")).toBeVisible();
  await openMeasure(view);
  await expect(view.locator('[part~="foot"]')).not.toContainText("A to B");
  await list(view).getByRole("button", { name: "Shut the list" }).click();
  await expect(shelf(view)).toBeHidden();
  await expect(view.locator(".plot")).toBeFocused();
  expect(await cursors(view)).toEqual({ a: 100_000_000, b: 200_000_000 });
});

test("a press on a figure goes to where it is and lights it, and pressed again gives the window back", async ({ page }) => {
  // crates/format/examples/gaps.rs: middle-gap's A has a gap from 600 to 700 µs, and its periods
  // are 10 µs either side of it.
  const view = await ready(page, "fixtures/energy.tickwave");
  await set(view, 48_000, 960_000);
  await openMeasure(view);
  const wash = view.locator(".figure-wash");
  const was = await windowOf(view);
  const least = goes(view, "I", "least");
  await expect(least).toBeVisible();
  await expect(wash).toBeHidden();
  await least.click();
  await expect(least).toHaveAttribute("aria-pressed", "true");
  await expect(wash).toBeVisible();
  const there = await windowOf(view);
  expect(there).not.toEqual(was);
  // I has that value where the wash stands.
  const at = Math.round((there.start + there.end) / 2);
  const value = await least.textContent();
  const [w, times] = [(await wash.boundingBox())!, (await view.locator(".strip").boundingBox())!];
  expect(Math.abs(w.x + w.width / 2 - (times.x + (times.width * (at - there.start)) / (there.end - there.start)))).toBeLessThan(6);
  await least.click();
  await expect(least).toHaveAttribute("aria-pressed", "false");
  await expect(wash).toBeHidden();
  expect(await windowOf(view)).toEqual(was);
  await cursorsAt(page, view, at);
  await expect.poll(saidOf(view, "I")).toBe(value!.replace(/\s/g, " "));
});

test("a pressed figure's row scrolls into sight over the shelf, and pressed again the rows stand where they stood", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await addTall(page);
  await page.goto(`/e2e/pages/view.html?open&editor&style=${encodeURIComponent(`${FONTS};height: 420px`)}&src=fixtures/spi.tickwave`);
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  const { start, end } = await windowOf(view);
  await set(view, start, end);
  await openMeasure(view);
  await filled(view);
  const box = view.locator(".stage > .scroll");
  const at = () => box.evaluate((b) => b.scrollTop);
  await box.evaluate((b) => (b.scrollTop = 0));
  // The lowest row whose shortest period can be pressed.
  const last = measure(view).locator("[data-goes=shortest]").last();
  const name = await last.evaluate((b) => b.closest("tr")!.querySelector("th > span")!.textContent!);
  const inSight = async () => {
    const middle = await rowMiddle(view, name);
    return box.evaluate((b, middle) => middle > b.scrollTop && middle < b.scrollTop + b.clientHeight, middle);
  };
  expect(await inSight(), "its row starts out of sight").toBe(false);
  await last.click();
  await expect(last).toHaveAttribute("aria-pressed", "true");
  await expect.poll(inSight).toBe(true);
  await last.click();
  await expect(last).toHaveAttribute("aria-pressed", "false");
  await expect.poll(at).toBe(0);
});

test("pressed again before its place is found, a figure goes nowhere", async ({ page }) => {
  const view = await ready(page, "fixtures/energy.tickwave");
  await set(view, 48_000, 960_000);
  await openMeasure(view);
  await filled(view);
  const was = await windowOf(view);
  const [least, greatest] = [goes(view, "I", "least"), goes(view, "I", "greatest")];
  const letGo = await holdCounts(page, ["samples", "overview"]);
  await least.click();
  await least.click();
  await letGo();
  expect(await windowOf(view)).toEqual(was);
  await expect(least).toHaveAttribute("aria-pressed", "false");
  await greatest.click();
  await expect(greatest).toHaveAttribute("aria-pressed", "true");
  await greatest.click();
  expect(await windowOf(view)).toEqual(was);
});

test("a figure goes to a period whole, in turn with another, and doesn't take back a window the reader has moved", async ({ page }) => {
  const view = await ready(page, "fixtures/middle-gap.tickwave");
  await set(view, 405_000, 560_000);
  await openMeasure(view);
  const [shortest, longest] = [goes(view, "A", "shortest"), goes(view, "A", "longest")];
  await expect(shortest).toBeVisible();
  const was = await windowOf(view);
  await shortest.click();
  await expect(shortest).toHaveAttribute("aria-pressed", "true");
  const one = await windowOf(view);
  // The whole period, and a little either side.
  expect(one.end - one.start).toBeGreaterThan(10_000);
  expect(one.end - one.start).toBeLessThan(100_000);
  await longest.click();
  await expect(longest).toHaveAttribute("aria-pressed", "true");
  await expect(shortest).toHaveAttribute("aria-pressed", "false");
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(0, 500_000));
  await longest.click();
  await expect(longest).toHaveAttribute("aria-pressed", "false");
  const now = await windowOf(view);
  expect(now).not.toEqual(was);
  expect(now.end).toBe(500_000);
});

test("the head of the rises counts the periods from fall to fall, and pressed again from rise to rise", async ({ page }) => {
  // B is high from 100 to 200 µs alone; A, from 400 µs, high for the first half of each 10 µs.
  const view = await ready(page, "fixtures/middle-gap.tickwave");
  await set(view, 400_000, 416_000);
  await openMeasure(view);
  // Rises at 400 and 410 µs, falls at 405 and 415.
  await expect.poll(saidOf(view, "A")).toMatch(/^4 \| 2 \| 10\.000 µs \| /);
  await set(view, 401_000, 411_000);
  await expect.poll(saidOf(view, "A")).toBe("2 | 1 | fewer than two rising edges");
  const turn = measure(view).locator("[data-key=turn]");
  await expect(turn).toHaveText("rises");
  await turn.click();
  await expect(turn).toHaveText("falls");
  await expect(turn).toBeFocused();
  await expect(turn).toHaveAttribute("title", "Periods from fall to fall. Press to count them from rise to rise");
  await expect.poll(saidOf(view, "A")).toBe("2 | 1 | fewer than two falling edges");
  await set(view, 404_000, 419_000);
  await expect.poll(saidOf(view, "A")).toMatch(/^3 \| 2 \| 10\.000 µs \| /);
  await turn.click();
  await expect.poll(saidOf(view, "A")).toBe("3 | 1 | fewer than two rising edges");
});

test("Copy gives the table as text with its units in its heads, and Download the same in a file", async ({ page, browserName }) => {
  const view = await ready(page, "fixtures/energy.tickwave");
  if (browserName === "chromium") await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await set(view, 48_000, 96_000);
  await openMeasure(view);
  await page.evaluate(() => {
    const w = window as unknown as { copied: string };
    navigator.clipboard.writeText = (text: string) => ((w.copied = text), Promise.resolve());
  });
  await list(view).getByRole("button", { name: "Copy" }).click();
  await expect(list(view)).toContainText("Copied 6 rows");
  const text = await page.evaluate(() => (window as unknown as { copied: string }).copied);
  const blocks = text.trimEnd().split("\n\n").map((b) => b.split("\n").map((r) => r.split("\t")));
  const amps = blocks.find((b) => b.some((r) => r[0] === "I"))!;
  expect(amps[0]).toContain("at A (mA)");
  const head = (name: string) => amps[0].indexOf(name);
  const i = amps.find((r) => r[0] === "I")!;
  expect([i[head("at A (mA)")], i[head("at B (mA)")]]).toEqual(["1.251", "1.501"]);
  expect(text).toContain("625.3");
  const [download] = await Promise.all([page.waitForEvent("download"), list(view).getByRole("button", { name: "Download" }).click()]);
  expect(download.suggestedFilename()).toBe("a-to-b.tsv");
  expect(readFileSync((await download.path())!, "utf8").trimEnd()).toBe(text.trimEnd());
});

test("a wire folded away under its decoder has its row in the list, whose figures bring the decoder's into sight", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  // Outside an article, whose wires have rows with their decoder shut.
  await page.goto(`/e2e/pages/view.html?open&editor&wheel=zoom&style=${encodeURIComponent(`${FONTS};height: 430px`)}&src=fixtures/spi.tickwave`);
  const view = page.locator("#v");
  await view.evaluate(async (v) => {
    const e = v as unknown as { recipe: string; settled(): Promise<void> };
    await e.settled();
    e.recipe = '[[decode]]\nid = "spi"\ndecoder = "spi"\nversion = 1\ninputs = { SCK = "SCK", CS = "CS", MOSI = "IO0", MISO = "IO1" }\n';
    await e.settled();
  });
  const { start, end } = await windowOf(view);
  await set(view, start, end);
  await openMeasure(view);
  await filled(view);
  const fold = view.getByRole("button", { name: "The rows of SPI", exact: true });
  await expect(fold).toHaveAttribute("aria-expanded", "false");
  const all = await said(view);
  expect(Object.keys(all)).toEqual(["SCK", "CS", "IO0", "IO1", "IO2", "IO3"]);
  expect(all.SCK).toMatch(/^[1-9]/);

  const box = view.locator(".stage > .scroll");
  const inSight = async () => {
    const middle = await rowMiddle(view, "SPI");
    return box.evaluate((b, middle) => middle > b.scrollTop && middle < b.scrollTop + b.clientHeight, middle);
  };
  await box.evaluate((b) => (b.scrollTop = b.scrollHeight));
  expect(await inSight(), "its decoder's row starts out of sight").toBe(false);
  const shortest = goes(view, "SCK", "shortest");
  await shortest.click();
  await expect(shortest).toHaveAttribute("aria-pressed", "true");
  await expect.poll(inSight).toBe(true);
  await shortest.click();
  await expect.poll(inSight).toBe(false);

  // Opened, it says the same.
  await fold.click();
  await expect(fold).toHaveAttribute("aria-expanded", "true");
  await filled(view);
  expect(await said(view)).toEqual(all);
});

test("each channel of an overlaid row has a row of its own", async ({ page }) => {
  const view = await ready(page, "fixtures/overlaid.bundle.tickwave");
  const { drawn, end } = await view.evaluate((v) => ({ drawn: v.shadowRoot!.querySelectorAll('[part~="row-name"]').length, end: (v as unknown as { window: { end: number } }).window.end }));
  await set(view, Math.round(end * 0.2), Math.round(end * 0.8));
  await openMeasure(view);
  await expect.poll(async () => Object.keys(await said(view)).length).toBeGreaterThan(drawn);
});

test("beside each row stands its trace from A to B and a little either side, drawn anew as they move", async ({ page }) => {
  const view = await ready(page, "fixtures/middle-gap.tickwave");
  await set(view, 210_000, 390_000);
  await openMeasure(view);
  const trace = row(view, "A").locator("canvas");
  /** How many of the trace's columns have ink at more than one height: its edges. */
  const upright = () => trace.evaluate((c: HTMLCanvasElement) => {
    const { data } = c.getContext("2d")!.getImageData(0, 0, c.width, c.height);
    const dark = (i: number) => (data[i + 3] / 255) * (765 - data[i] - data[i + 1] - data[i + 2]);
    let n = 0;
    for (let x = 0; x < c.width; x++) {
      let ink = 0;
      for (let y = 0; y < c.height; y++) if (dark(4 * (y * c.width + x)) > 300) ink++;
      if (ink > c.height / 2) n++;
    }
    return n;
  });
  // Flat but for the edges in the 12 % past B: it rises at 400 and 410 µs.
  await expect.poll(upright).toBeGreaterThan(0);
  const few = await upright();
  await set(view, 210_000, 590_000);
  await expect.poll(upright).toBeGreaterThan(few + 10);
  const many = await upright();
  // As long, elsewhere.
  await set(view, 0, 380_000);
  await expect.poll(upright).toBeLessThan(many / 3);
  await set(view, 210_000, 300_000);
  await expect.poll(upright).toBe(0);
});

for (const width of [1280, 390]) {
  test(`at ${width}, the figures of each analog channel keep their places as they come and as the cursors move`, async ({ page }) => {
    await page.setViewportSize({ width, height: 1200 });
    const view = await ready(page, "fixtures/energy.tickwave");
    const letGo = await holdCounts(page);
    await set(view, 1_296_000, 1_584_000);
    await openMeasure(view);
    await watch(view);
    await expect.poll(saidOf(view, "I")).toMatch(/ \| …$/);
    await letGo();
    await expect.poll(saidOf(view, "I")).toMatch(/^1\.\d+ mA \| 1\.\d+ mA \| 1\.\d+ mA \| 1\.\d+ mA \| 1\.\d+ mA \| \d\.\d+ µC$/);
    await set(view, 1_296_000, 2_851_000);
    await expect.poll(saidOf(view, "I")).toMatch(/ \| \d\d\.\d+ µC$/);
    // From a stretch of six digits to one of seven.
    await set(view, 1_296_000, 1_300_000);
    await expect.poll(saidOf(view, "I")).toMatch(/ \| \d+\.\d+ nC$/);
    expect((await seen(view)).places).toHaveLength(1);
  });
}

test("statistics from A to B wait while a cursor is dragged, its value following, and are read once it's let go", async ({ page }) => {
  const view = await ready(page, "fixtures/energy.tickwave");
  await select(page, view, 0.45, 0.6);
  await openMeasure(view);
  await expect.poll(saidOf(view, "I")).toMatch(/ \| \d+\.\d+ µC$/);
  const was = (await said(view)).I;
  const asked = await noteAsked(page);
  const at = (await flag(view, "b").boundingBox())!;
  const [x, y] = [at.x + 8, at.y + at.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  for (const dx of [40, 80, 120]) {
    // How long A to B is follows it.
    const length = await quiet(view).textContent();
    await page.mouse.move(x + dx, y, { steps: 3 });
    await expect(quiet(view)).not.toHaveText(length!);
    await expect.poll(saidOf(view, "I")).toMatch(/ \| … \| … \| … \| …$/);
  }
  expect(await asked("statistics")).toBe(0);
  await page.mouse.up();
  await expect.poll(saidOf(view, "I")).toMatch(/ \| \d+\.\d+ µC$/);
  expect((await said(view)).I).not.toBe(was);
  expect(await asked("statistics")).toBeGreaterThan(0);
});

test("a stretch set with no list open reads the periods of the one channel the page hears of, and the list every channel's", async ({ page }) => {
  const view = await ready(page);
  const asked = await noteAsked(page);
  const heard = view.evaluate((v) => new Promise<{ periods: { channel: string } | null; edges: Record<string, number> }>((done) => v.addEventListener("tickwave-select", (e) => done((e as CustomEvent).detail), { once: true })));
  await select(page, view, 0.3, 0.8);
  const { periods, edges } = await heard;
  expect([periods?.channel, Object.keys(edges)]).toEqual(["SWCLK", ["SWCLK", "SWDIO"]]);
  expect(await asked("cycles")).toBe(1);
  await openMeasure(view);
  await expect.poll(async () => Object.keys(await said(view))).toEqual(["SWCLK", "SWDIO"]);
  await expect.poll(() => asked("cycles")).toBeGreaterThan(1);
});

test("a stretch overtaken while its statistics are read leaves the next one's figures, and tickwave-select gives those alone", async ({ page }) => {
  // Its analog rows alone: the first list has nothing else to wait for.
  const view = await ready(page, "fixtures/energy.tickwave&channels=V%20I%20P");
  await view.evaluate((v) => {
    const w = window as unknown as { selects: unknown[] };
    w.selects = [];
    v.addEventListener("tickwave-select", (e) => w.selects.push((e as CustomEvent).detail));
  });
  await holdFirst(page, ["statistics"], 1500);
  await select(page, view, 0.05, 0.2);
  await openMeasure(view);
  await select(page, view, 0.05, 0.9);
  await expect.poll(saidOf(view, "I"), { timeout: 10_000 }).toMatch(/ \| \d\d\.\d+ µC$/);
  const shown = await said(view);
  await page.waitForTimeout(2000);
  expect(await said(view)).toEqual(shown);
  const selects = await page.evaluate(() => (window as unknown as { selects: { statistics: Record<string, { samples: number; integral: number }> }[] }).selects);
  expect(selects.length).toBe(1);
  expect(Object.keys(selects[0].statistics)).toEqual(["V", "I", "P"]);
  const { samples, integral } = selects[0].statistics.I;
  await expect(row(view, "I").locator("td.figures").nth(4)).toHaveAttribute("title", `of ${samples.toLocaleString("en-US")} samples`);
  expect(shown.I).toContain(` | ${(integral * 1e6).toPrecision(4)} µC`);
  // A stretch whose recording gives way to another while its statistics are read says nothing.
  await holdFirst(page, ["statistics"], 1500);
  await select(page, view, 0.05, 0.2);
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/identify-swd.tickwave"));
  await page.waitForTimeout(2500);
  await expect(shelf(view)).toBeHidden();
  expect(await page.evaluate(() => (window as unknown as { selects: unknown[] }).selects.length)).toBe(1);
});

/** Notes the later end of each stretch the page is told of from here on. */
async function noteEnds(page: Page, view: Locator): Promise<() => Promise<number[]>> {
  await view.evaluate((v) => {
    const w = window as unknown as { ends: number[] };
    w.ends = [];
    v.addEventListener("tickwave-select", (e) => w.ends.push((e as CustomEvent<{ end: number }>).detail.end));
  });
  return () => page.evaluate(() => (window as unknown as { ends: number[] }).ends);
}

test("a stretch the page is owed tickwave-select for has it once, though the reader opens the list while its counts are read", async ({ page }) => {
  const view = await ready(page);
  const ends = await noteEnds(page, view);
  const letGo = await holdCounts(page);
  await select(page, view, 0.2, 0.4);
  await openMeasure(view);
  await expect.poll(saidOf(view, "SWCLK")).toContain("…");
  expect(await ends()).toEqual([]);
  await letGo();
  await expect.poll(ends).toEqual([(await cursors(view)).b]);
  // Opened anew over the same stretch, it owes nothing.
  await page.keyboard.press("m");
  await openMeasure(view);
  await filled(view);
  expect(await ends()).toHaveLength(1);
});

test("a stretch is told once where the list is opened again while its statistics alone are still to come", async ({ page }) => {
  const view = await ready(page, "fixtures/energy.tickwave");
  const ends = await noteEnds(page, view);
  const letGo = await holdCounts(page, ["statistics"]);
  await select(page, view, 0.3, 0.5);
  for (let i = 0; i < 2; i++) {
    await openMeasure(view);
    // Its values at A and B are in.
    await expect.poll(async () => Object.values(await said(view))[0]).toMatch(/\d.* \| .*\d.* \| \u2026/);
    await page.keyboard.press("m");
  }
  const all = [Math.max(...Object.values(await cursors(view) as { a: number; b: number }))];
  await letGo();
  await expect.poll(ends).toEqual(all);
  await select(page, view, 0.2, 0.7);
  all.push(Math.max(...Object.values(await cursors(view) as { a: number; b: number })));
  await expect.poll(ends).toEqual(all);
});

test("a stretch is told by the reading that has its figures first, though the list has turned to falls since", async ({ page }) => {
  const view = await ready(page, "fixtures/middle-gap.tickwave");
  await set(view, 401_000, 411_000);
  await openMeasure(view);
  await filled(view);
  const ends = await noteEnds(page, view);
  const first = await holdCounts(page);
  await set(view, 404_000, 419_000);
  const second = await holdCounts(page);
  await measure(view).locator("[data-key=turn]").click();
  await first();
  await expect.poll(ends).toEqual([419_000]);
  await second();
  await expect.poll(saidOf(view, "A")).toMatch(/^3 \| 2 \| 10\.000 µs \| /);
  expect(await ends()).toHaveLength(1);
});

test("tickwave-select gives the periods from rise to rise, though the list has turned from falls to rises since they were asked", async ({ page }) => {
  const view = await ready(page, "fixtures/middle-gap.tickwave");
  await set(view, 401_000, 411_000);
  await openMeasure(view);
  const turn = measure(view).locator("[data-key=turn]");
  await turn.click();
  await expect.poll(saidOf(view, "A")).toBe("2 | 1 | fewer than two falling edges");
  const counts = view.evaluate((v) => new Promise((done) => v.addEventListener("tickwave-select", (e) => done((e as CustomEvent<{ periods: { count: number } | null }>).detail.periods?.count ?? 0), { once: true })));
  const letGo = await holdCounts(page);
  await set(view, 404_000, 419_000);
  await turn.click();
  await letGo();
  // From 404 to 419 µs, A falls at 405 and 415 and rises at 410 alone.
  expect(await counts).toBe(0);
});

test("a stretch dragged with the list open is told once, though the figures of the drag are still being read as it is let go", async ({ page }) => {
  const view = await ready(page);
  await set(view, 100_000_000, 200_000_000);
  await openMeasure(view);
  await filled(view);
  const ends = await noteEnds(page, view);
  // The drag's first figures are held, and its later moves have them read again.
  const letGo = await holdCounts(page);
  await select(page, view, 0.2, 0.4);
  await expect.poll(saidOf(view, "SWCLK")).toContain("\u2026");
  expect(await ends()).toEqual([]);
  await letGo();
  await filled(view);
  await expect.poll(ends).toEqual([(await cursors(view)).b]);
});

for (const [how, move] of [
  ["dragged on", async (page: Page, view: Locator) => {
    await expect(flag(view, "b")).toBeVisible();
    const b = (await flag(view, "b").boundingBox())!;
    await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
    await page.mouse.down();
    await page.mouse.move(b.x + b.width / 2 + 60, b.y + b.height / 2, { steps: 4 });
  }],
  ["taken away", async (_: Page, view: Locator) => void (await view.evaluate((v) => void ((v as unknown as { selection: null }).selection = null)))],
] as const) {
  test(`of a stretch ${how} while its counts are read, the page is told nothing`, async ({ page }) => {
    const view = await ready(page);
    const ends = await noteEnds(page, view);
    const letGo = await holdCounts(page);
    await set(view, 100_000_000, 200_000_000);
    await move(page, view);
    expect(await cursors(view)).not.toEqual({ a: 100_000_000, b: 200_000_000 });
    await letGo();
    expect(await ends()).toEqual([]);
    await page.mouse.up();
    // One set now is told, and it alone.
    await set(view, 150_000_000, 250_000_000);
    await expect.poll(ends).toEqual([250_000_000]);
  });
}

for (const [src, channel, says] of [
  ["fixtures/swd-longer.record.tickwave", "SWCLK", /^\d,\d{3},\d{3} \| /],
  ["fixtures/energy.tickwave", "I", / µC$/],
] as const) {
  for (const width of [1280, 390]) {
    test(`at ${width}, no figure from one end of ${src} to the other is cut short, nor scrolled to by the focus`, async ({ page }) => {
      await page.setViewportSize({ width, height: 900 });
      const view = await ready(page, src);
      const end = await view.evaluate((v) => (v as unknown as { window: { end: number } }).window.end);
      await set(view, 0, end);
      await openMeasure(view);
      await filled(view);
      await expect.poll(saidOf(view, channel)).toMatch(says);
      const cut = () => measure(view).locator("td:not(.trace)").evaluateAll((all) => all.filter((td) => td.scrollWidth > td.clientWidth || td.scrollLeft > 0).map((td) => `${td.textContent}: ${td.scrollWidth} of ${td.clientWidth}`));
      expect(await cut()).toEqual([]);
      const head = quiet(view).locator("xpath=..");
      expect(await head.evaluate((e) => e.scrollWidth - e.clientWidth), "how long A to B is and its rate are cut short by").toBe(0);
      const [rate, copy] = [(await quiet(view).boundingBox())!, (await list(view).getByRole("button", { name: "Copy" }).boundingBox())!];
      expect(rate.x + rate.width).toBeLessThan(copy.x);
      for (const b of await measure(view).locator(".go").all()) await b.focus();
      expect(await cut()).toEqual([]);
    });
  }
}

for (const width of [1280, 320]) {
  test(`at ${width}, a stretch of too many samples to read says so in the room its figures had, with none fetched for them; a shorter one is read, once for as long as the cursors stay`, async ({ page }, info) => {
    // 4,200,000 floats, whose overview keeps no sums, past the 4,000,000 the list reads.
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
    await select(page, view, 0.001, 0.999);
    await expect.poll(() => heard()).toBe(1);
    expect(fetched).toEqual([]);
    await openMeasure(view);
    await watch(view);
    await expect.poll(saidOf(view, "load"), { timeout: 10_000 }).toMatch(/ \| too many to read: select at most 4,000,000$/);
    await expect(row(view, "load").locator("td.words")).toHaveAttribute("title", /^4,[12]\d\d,\d\d\d samples$/);
    // Its value at each cursor and its trace, from the blocks and the overview that have them.
    const read = fetched.reduce((n, [from, to]) => n + to - from, 0);
    expect(read).toBeLessThan(bytes.length / 2);
    fetched.length = 0;
    await select(page, view, 0.2, 0.5);
    await expect.poll(saidOf(view, "load"), { timeout: 10_000 }).toMatch(/ \| 2\.500 A \| 875\.0 mA \| \d+\.\d+ m?C$/);
    expect(fetched.length).toBeGreaterThan(0);
    expect((await seen(view)).places).toHaveLength(1);
    const asked = await noteAsked(page);
    // Another name has the list made anew, over the same stretch.
    await view.evaluate((v) => ((v as unknown as { names: Record<string, string> }).names = { load: "the load" }));
    await expect.poll(saidOf(view, "the load"), { timeout: 10_000 }).toMatch(/ \| 875\.0 mA \| /);
    expect(await asked("statistics")).toBe(0);
    // How long its rises take, which needs every sample too: none past as many, and none again.
    await row(view, "the load").locator(".opens").click();
    const rises = measure(view).locator(".swings .swung").first();
    await expect(rises).toHaveText(/^\d+,\d\d\d rises$/, { timeout: 10_000 });
    await view.evaluate((v) => ((v as unknown as { names: Record<string, string> }).names = { load: "load again" }));
    await expect(row(view, "load again")).toHaveCount(1);
    await expect(rises).toHaveText(/^\d+,\d\d\d rises$/);
    expect(await asked("swings")).toBe(1);
    await select(page, view, 0.001, 0.999);
    await expect(rises).toHaveText("too many to read: select at most 4,000,000");
    await expect(rises).toHaveAttribute("title", /^4,[12]\d\d,\d\d\d samples$/);
  });
}
