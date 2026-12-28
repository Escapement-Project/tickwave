// What a view's timeline and its persistence view share (elements/value-scale.ts, render/marks.ts,
// render/plot.ts's leastSpan), held on both: Home on a value scale, a cursor's rule, and the closest
// zoom. The timeline on e2e/pages/view.html with swd50-cut.tickwave, SWCLK and SWDIO analog at 1 ns
// a tick; the persistence views fixtures/persistence-analog.bundle.tickwave's `rails` and
// fixtures/persistence.bundle.tickwave's `data`, SWCLK about each SWDIO edge, at 1 ns a tick.

import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test, type Locator, type Page } from "@playwright/test";

test.skip(!existsSync(resolve(import.meta.dirname, "..", "fixtures/persistence.bundle.tickwave")), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it");

type View = HTMLElement & {
  settled(): Promise<void>;
  setWindow(start: number, end: number): void;
  tickAt(clientX: number): number | null;
  readonly persistences: { id: string; label: string }[];
  readonly window: { start: number; end: number };
};

const settled = (view: Locator) => view.evaluate((v) => (v as View).settled());

/** view.html over `query`, drawn and settled. */
async function open(page: Page, query: string): Promise<Locator> {
  await page.goto(`/e2e/pages/view.html?open&${query}`);
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");
  await settled(view);
  return view;
}

/** The view showing persistence table `id`, folded. */
async function persisting(page: Page, src: string, id: string): Promise<Locator> {
  const view = await open(page, `src=${src}`);
  await expect.poll(() => view.evaluate((v) => (v as View).persistences.length), { timeout: 20_000 }).toBeGreaterThan(0);
  await view.evaluate((v, id) => v.setAttribute("persistence", id), id);
  await settled(view);
  return view;
}

/** A hash of what `selector`'s canvas draws. */
function drawn(view: Locator, selector: string): Promise<number> {
  return view.evaluate((v, selector) => {
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(selector)!;
    const { data } = c.getContext("2d")!.getImageData(0, 0, c.width, c.height);
    let h = 0;
    for (let i = 0; i < data.length; i++) h = (Math.imul(h, 31) + data[i]) | 0;
    return h;
  }, selector);
}

/** Keeps what `selector`'s canvas draws now, for `changedColumn`. */
function keep(view: Locator, selector: string): Promise<void> {
  return view.evaluate((v, selector) => {
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(selector)!;
    (window as unknown as { kept: Uint8ClampedArray }).kept = c.getContext("2d")!.getImageData(0, 0, c.width, c.height).data.slice();
  }, selector);
}

/** The most pixels any one column of `selector`'s canvas has changed since `keep`, as a share of the
 * canvas's height. */
function changedColumn(view: Locator, selector: string): Promise<number> {
  return view.evaluate((v, selector) => {
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(selector)!;
    const { data, width, height } = c.getContext("2d")!.getImageData(0, 0, c.width, c.height);
    const kept = (window as unknown as { kept: Uint8ClampedArray }).kept;
    let most = 0;
    for (let x = 0; x < width; x++) {
      let n = 0;
      for (let y = 0; y < height; y++) {
        const o = 4 * (y * width + x);
        if (data[o] !== kept[o] || data[o + 1] !== kept[o + 1] || data[o + 2] !== kept[o + 2] || data[o + 3] !== kept[o + 3]) n++;
      }
      most = Math.max(most, n);
    }
    return most / height;
  }, selector);
}

const TIMELINE = ".drawing";
const PERSISTENCE = ".persistence canvas";

test("Home on a value scale shows its traces' whole range and leaves the window as it was, on the timeline and on a persistence view", async ({ page }) => {
  // The timeline zoomed in to a span inside the capture, SWCLK's values zoomed in.
  const view = await open(page, "src=fixtures/swd50-cut.tickwave");
  const [swclk, swdio] = [view.locator(".scale").first(), view.locator(".scale").nth(1)];
  const label = (s: Locator) => s.getAttribute("aria-label");
  const [whole, other] = [await label(swclk), await label(swdio)];
  const all = await view.evaluate((v) => (v as View).window);
  await view.evaluate((v, w) => (v as View).setWindow(w.start + (w.end - w.start) / 4, w.end - (w.end - w.start) / 4), all);
  await settled(view);
  const zoomed = await view.evaluate((v) => (v as View).window);
  expect(zoomed).not.toEqual(all);
  await swclk.focus();
  await page.keyboard.press("+");
  await expect.poll(() => label(swclk)).not.toBe(whole);
  await page.keyboard.press("Home");
  await settled(view);
  expect(await label(swclk)).toBe(whole);
  expect(await label(swdio)).toBe(other);
  expect(await view.evaluate((v) => (v as View).window)).toEqual(zoomed);

  // A persistence view zoomed in from its whole window, its analog row's values zoomed in.
  const p = await persisting(page, "fixtures/persistence-analog.bundle.tickwave", "rails");
  const scale = p.locator(".persistence .scale");
  const values = await label(scale);
  await p.locator('[part="plot"]').focus();
  await page.keyboard.press("ArrowUp");
  await settled(p);
  const near = await drawn(p, PERSISTENCE);
  await scale.focus();
  await page.keyboard.press("+");
  await settled(p);
  expect(await label(scale)).not.toBe(values);
  expect(await drawn(p, PERSISTENCE)).not.toBe(near);
  await page.keyboard.press("Home");
  await settled(p);
  expect(await label(scale)).toBe(values);
  // The fold over the zoomed window again, as it drew before the values moved.
  expect(await drawn(p, PERSISTENCE)).toBe(near);
});

test("a cursor draws its rule across the rows, on the timeline and on a persistence view", async ({ page }) => {
  // Enter places cursor A in the middle of each: a column changes over most of the canvas's height,
  // where a cursor's flag alone changes its 16 px.
  const view = await open(page, "src=fixtures/swd50-cut.tickwave");
  await keep(view, TIMELINE);
  await view.locator('[part="plot"]').focus();
  await page.keyboard.press("Enter");
  await expect.poll(() => view.evaluate((v) => (v as unknown as { cursors: { a: number | null } }).cursors.a)).not.toBeNull();
  await settled(view);
  expect(await changedColumn(view, TIMELINE)).toBeGreaterThan(0.5);

  const p = await persisting(page, "fixtures/persistence.bundle.tickwave", "data");
  await keep(p, PERSISTENCE);
  await p.locator('[part="plot"]').focus();
  await page.keyboard.press("Enter");
  await expect(p.locator(".readout.persist")).toContainText(/^A /);
  await settled(p);
  expect(await changedColumn(p, PERSISTENCE)).toBeGreaterThan(0.5);
});

test("a zoom stops at 40 CSS px a tick, on the timeline and on a persistence view", async ({ page }) => {
  // The timeline from a 2,000-tick window: in by the keys until a step changes nothing.
  const view = await open(page, "src=fixtures/swd50-cut.tickwave");
  await view.evaluate((v) => (v as View).setWindow(1_000_000, 1_002_000));
  await settled(view);
  await view.locator('[part="plot"]').focus();
  for (let i = 0; i < 16; i++) await page.keyboard.press("ArrowUp");
  await settled(view);
  const closest = await view.evaluate((v) => (v as View).window);
  await page.keyboard.press("ArrowUp");
  await settled(view);
  expect(await view.evaluate((v) => (v as View).window)).toEqual(closest);
  const box = (await view.locator('[part="plot"]').boundingBox())!;
  const ticks = await view.evaluate((v, x) => (v as View).tickAt(x + 400)! - (v as View).tickAt(x)!, box.x + box.width / 2 - 200);
  expect(ticks).toBeCloseTo(10, 6);

  // A persistence view from its 600 ns window: two cursors 400 px apart read 10 ns, 1 ns for every
  // 40 px between them.
  const p = await persisting(page, "fixtures/persistence.bundle.tickwave", "data");
  await p.locator('[part="plot"]').focus();
  for (let i = 0; i < 16; i++) await page.keyboard.press("ArrowUp");
  await settled(p);
  const image = await drawn(p, PERSISTENCE);
  await page.keyboard.press("ArrowUp");
  await settled(p);
  expect(await drawn(p, PERSISTENCE)).toBe(image);
  const canvas = (await p.locator(PERSISTENCE).boundingBox())!;
  const left = canvas.x + canvas.width * 0.35;
  const [xa, xb] = [left + 100, left + 500];
  const y = canvas.y + canvas.height * 0.25;
  await page.mouse.click(xa, y);
  await page.mouse.click(xb, y);
  const readout = p.locator(".readout.persist");
  await expect(readout).toContainText("B − A");
  const m = /B − A ([\d.]+)\sns/.exec((await readout.textContent())!);
  expect(m, (await readout.textContent())!).not.toBeNull();
  expect(Math.abs(Number(m![1]) - 10)).toBeLessThanOrEqual(1);
});
