// An analog row's scale, whose values the reader zooms and moves, on e2e/pages/view.html with
// swd50-cut.tickwave: SWCLK and SWDIO analog, NRST digital.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { fromMenu } from "./menus.ts";

const VIEW = "/e2e/pages/view.html?open&src=fixtures/swd50-cut.tickwave";

async function ready(view: Locator): Promise<void> {
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector("canvas")!.style.height), { timeout: 20_000 }).not.toBe("");
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
}

const win = (view: Locator) => view.evaluate((v) => (v as HTMLElement & { window: { start: number; end: number } }).window);

const SWDIO: [number, number] = [2.5, 4.5];

const PREFIX: Record<string, number> = { "": 1, m: 1e-3, µ: 1e-6, n: 1e-9, k: 1e3 };

/** The two values a scale's accessible name labels, bottom and top, in volts. */
function labelsOf(name: string): [number, number] {
  const m = /, (.+?) to (.+?)\.(?: |$)/.exec(name);
  if (!m) throw new Error(`no range in "${name}"`);
  const volts = (s: string) => {
    const v = /^(-?[\d.]+)([mµnk]?)V$/.exec(s.replace(/\s/g, "").replace("−", "-"));
    if (!v) throw new Error(`not a voltage: "${s}"`);
    return Number(v[1]) * PREFIX[v[2]];
  };
  return [volts(m[1]), volts(m[2])];
}

/** The two values a scale labels, bottom and top, in volts, from its accessible name. */
async function labels(scale: Locator): Promise<[number, number]> {
  return labelsOf((await scale.getAttribute("aria-label"))!);
}

/** Ctrl and three turns of the wheel by `dy`: Chromium sends a smaller step than Firefox for one. */
async function ctrlWheel(page: Page, dy: number): Promise<void> {
  await page.keyboard.down("Control");
  for (let i = 0; i < 3; i++) await page.mouse.wheel(0, dy);
  await page.keyboard.up("Control");
}

async function middle(scale: Locator): Promise<{ x: number; y: number }> {
  const b = (await scale.boundingBox())!;
  return { x: b.x + b.width / 2, y: b.y + b.height / 2 };
}

test("each analog row has a scale named by its channel and the values it labels; a digital row has none", async ({ page }) => {
  await page.goto(VIEW);
  const view = page.locator("#v");
  await ready(view);
  const scales = view.locator(".scale");
  await expect(scales).toHaveCount(2);
  await expect(scales.first()).toHaveAttribute("aria-label", /^Scale of SWCLK, −2\u00a0V to 6\u00a0V\. /);
  expect(await labels(scales.nth(1))).toEqual(SWDIO);
});

test("Ctrl or Cmd with the wheel over a scale zooms its values about the pointer, and nothing else; Fit shows them whole again", async ({ page }) => {
  await page.goto(VIEW);
  const view = page.locator("#v");
  await ready(view);
  const [swclk, swdio] = [view.locator(".scale").first(), view.locator(".scale").nth(1)];
  const window = await win(view);
  const other = await labels(swdio);
  // About a third of the way down the 8 V between its rules, on a whole pixel, as Firefox reports
  // the pointer. Zoomed about it, that value stays a third of the way down: inside the labels,
  // which sit within a quarter of the range of its edges, and nearer the top one.
  const b = (await swclk.boundingBox())!;
  const y = Math.round(b.y + 6 + (b.height - 12) / 3);
  const at = 6 - ((y - (b.y + 6)) / (b.height - 12)) * 8;
  await page.mouse.move(b.x + b.width / 2, y);
  await ctrlWheel(page, -300);
  const [bottom, top] = await labels(swclk);
  expect(top - bottom).toBeLessThan(4);
  expect(bottom).toBeLessThan(at);
  expect(top).toBeGreaterThan(at);
  expect((at - bottom) / (top - bottom)).toBeGreaterThan(0.5);
  expect(await win(view)).toEqual(window);
  expect(await labels(swdio)).toEqual(other);
  await fromMenu(view, "toolbar", /^Fit the whole capture/);
  expect(await labels(swclk)).toEqual([-2, 6]);
});

test("a drag on a scale moves its values with the pointer, places no cursor and moves along nothing", async ({ page }) => {
  await page.goto(VIEW);
  const view = page.locator("#v");
  await ready(view);
  const swclk = view.locator(".scale").first();
  const window = await win(view);
  const p = await middle(swclk);
  await page.mouse.move(p.x, p.y);
  await ctrlWheel(page, -300);
  const [bottom, top] = await labels(swclk);
  // Down by a quarter of the row's height: the trace follows, so higher values come into the row.
  const b = (await swclk.boundingBox())!;
  await page.mouse.down();
  await page.mouse.move(p.x, p.y + (b.height - 12) / 4, { steps: 4 });
  await page.mouse.up();
  const [bottom2, top2] = await labels(swclk);
  // A quarter of the range is two steps of its labels or more: both move up.
  expect(bottom2).toBeGreaterThan(bottom);
  expect(top2).toBeGreaterThan(top);
  expect(await win(view)).toEqual(window);
  await expect(view.locator(".readout")).toHaveText("");
});

test("a double click on a scale fits its values to what the view shows", async ({ page }) => {
  await page.goto(VIEW);
  const view = page.locator("#v");
  await ready(view);
  const swclk = view.locator(".scale").first();
  // Before the first clock: SWCLK idles high, within a few tenths of a volt.
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(0, 1500));
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  await swclk.dblclick();
  const [bottom, top] = await labels(swclk);
  expect(top - bottom).toBeLessThan(1);
  expect(bottom).toBeGreaterThan(2);
  await expect(view.locator(".readout")).toHaveText("");
});

test("a drag after a double click on a scale moves its values for as long as the button is held", async ({ page }) => {
  await page.goto(VIEW);
  const view = page.locator("#v");
  await ready(view);
  const swclk = view.locator(".scale").first();
  const p = await middle(swclk);
  await page.mouse.dblclick(p.x, p.y);
  const fitted = await labels(swclk);
  // Down by a quarter of the row's height, then another: a double click that selected something
  // would have the press carry it off as the browser's own drag, which cancels the gesture after
  // its first moves, so the second quarter would move nothing.
  const quarter = ((await swclk.boundingBox())!.height - 12) / 4;
  await page.mouse.down();
  await page.mouse.move(p.x, p.y + quarter, { steps: 4 });
  const first = await labels(swclk);
  await page.mouse.move(p.x, p.y + 2 * quarter, { steps: 4 });
  const second = await labels(swclk);
  await page.mouse.up();
  expect(first[0], "the first quarter").toBeGreaterThan(fitted[0]);
  expect(second[0], "the second quarter").toBeGreaterThan(first[0]);
  expect(second[1], "the second quarter").toBeGreaterThan(first[1]);
});

test("with a scale focused, up and down move its values, plus and minus zoom them, Enter fits them and Home shows them whole", async ({ page }) => {
  await page.goto(VIEW);
  const view = page.locator("#v");
  await ready(view);
  const swclk = view.locator(".scale").first();
  const window = await win(view);
  await swclk.focus();
  // Each key is the scale's alone: on the plot, plus and up zoom along the capture, Home fits it
  // and Enter places a cursor.
  await page.keyboard.press("+");
  const [bottom, top] = await labels(swclk);
  expect(top - bottom).toBeLessThan(8);
  // Both marks in the top's unit: alone, the bottom would read −500 mV.
  await expect(swclk).toHaveAttribute("aria-label", /^Scale of SWCLK, −0\.5\u00a0V to 4\.5\u00a0V\. /);
  expect(await win(view)).toEqual(window);
  // Up moves the trace up: the values in the row move down.
  await page.keyboard.press("ArrowUp");
  const [bottom2] = await labels(swclk);
  expect(bottom2).toBeLessThan(bottom);
  expect(await win(view)).toEqual(window);
  await page.keyboard.press("-");
  await page.keyboard.press("Home");
  expect(await labels(swclk)).toEqual([-2, 6]);
  await page.keyboard.press("Enter");
  const fitted = await labels(swclk);
  expect(fitted).not.toEqual([-2, 6]);
  expect(fitted[0]).toBeGreaterThanOrEqual(-2);
  expect(fitted[1]).toBeLessThanOrEqual(6);
  expect(await win(view)).toEqual(window);
  await expect(view.locator(".readout")).toHaveText("");
});

test("Ctrl or Cmd with the wheel over the traces still zooms along the capture, and the plain wheel over a scale says how to zoom it", async ({ page }) => {
  await page.goto(VIEW);
  const view = page.locator("#v");
  await ready(view);
  const swclk = view.locator(".scale").first();
  const window = await win(view);
  const b = (await view.locator(".plot").boundingBox())!;
  const p = await middle(swclk);
  await page.mouse.move(b.x + b.width / 2, p.y);
  await ctrlWheel(page, -300);
  expect((await win(view)).end - (await win(view)).start).toBeLessThan(window.end - window.start);
  expect(await labels(swclk)).toEqual([-2, 6]);
  await page.mouse.move(p.x, p.y);
  await page.mouse.wheel(0, 100);
  await expect(view.locator(".hint")).toHaveText(/^Click the plot and scroll to zoom the scale, or (Ctrl|Cmd) \+ scroll$/);
});

test("after a press in the plot, the plain wheel over a scale zooms its values", async ({ page }) => {
  await page.goto(VIEW);
  const view = page.locator("#v");
  await ready(view);
  const swclk = view.locator(".scale").first();
  const before = await labels(swclk);
  const p = await middle(swclk);
  await page.mouse.move(p.x, p.y);
  await page.mouse.down();
  await page.mouse.up();
  await page.mouse.wheel(0, -300);
  await expect.poll(() => labels(swclk)).not.toEqual(before);
});

test("on a touch screen, two fingers on a scale zoom its values and one moves them", async ({ browser, browserName }) => {
  test.skip(browserName !== "chromium", "two touch points at once need Chromium's DevTools protocol");
  const context = await browser.newContext({ hasTouch: true });
  const page = await context.newPage();
  await page.goto(VIEW);
  const view = page.locator("#v");
  await ready(view);
  const swclk = view.locator(".scale").first();
  const window = await win(view);
  const { x, y } = await middle(swclk);
  const cdp = await context.newCDPSession(page);
  const fingers = (type: "touchStart" | "touchMove" | "touchEnd", d: number | null) =>
    cdp.send("Input.dispatchTouchEvent", {
      type,
      touchPoints: d === null ? [] : [{ x, y: y - d, id: 0 }, { x, y: y + d, id: 1 }],
    });
  await fingers("touchStart", 10);
  for (let d = 15; d <= 40; d += 5) await fingers("touchMove", d);
  await fingers("touchEnd", null);
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(r)));
  const [bottom, top] = await labels(swclk);
  expect(top - bottom).toBeLessThan(4);
  // One finger down the scale moves the trace down with it. (Whether the page would scroll instead
  // without the scale's touch-action, these synthetic touches don't show: they never scroll it.)
  const finger = (type: "touchStart" | "touchMove" | "touchEnd", dy: number | null) =>
    cdp.send("Input.dispatchTouchEvent", { type, touchPoints: dy === null ? [] : [{ x, y: y + dy, id: 0 }] });
  await finger("touchStart", 0);
  for (let dy = 5; dy <= 30; dy += 5) await finger("touchMove", dy);
  await finger("touchEnd", null);
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(r)));
  const [bottom2, top2] = await labels(swclk);
  expect(bottom2).toBeGreaterThan(bottom);
  expect(top2).toBeGreaterThan(top);
  expect(await win(view)).toEqual(window);
  await context.close();
});

/** A press in SWCLK's row, over the traces, moved by `dx` and `dy` with the mouse. */
async function dragRow(page: Page, view: Locator, dx: number, dy: number): Promise<void> {
  const plot = (await view.locator(".plot").boundingBox())!;
  const row = (await view.locator(".scale").first().boundingBox())!;
  const [x, y] = [plot.x + plot.width / 2, row.y + row.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx, y + dy, { steps: 5 });
  await page.mouse.up();
}

test("zoomed in, a drag in an analog row moves along the capture and moves its values with the pointer", async ({ page }) => {
  await page.goto(VIEW);
  const view = page.locator("#v");
  await ready(view);
  const swclk = view.locator(".scale").first();
  // In along the capture first: the whole of it has nowhere to move.
  await fromMenu(view, "toolbar", /^Zoom in/);
  await swclk.focus();
  await page.keyboard.press("+");
  await page.keyboard.press("+");
  const [bottom, top] = await labels(swclk);
  const window = await win(view);
  // 24 px down is about a volt here, two steps of the labels: the trace follows, so both rise.
  await dragRow(page, view, -100, 24);
  const [bottom2, top2] = await labels(swclk);
  expect(bottom2).toBeGreaterThan(bottom);
  expect(top2).toBeGreaterThan(top);
  expect((await win(view)).start).toBeGreaterThan(window.start);
  await expect(view.locator(".readout")).toHaveText("");
});

test("showing its whole range, an analog row's drag moves along the capture alone", async ({ page }) => {
  await page.goto(VIEW);
  const view = page.locator("#v");
  await ready(view);
  const swclk = view.locator(".scale").first();
  await fromMenu(view, "toolbar", /^Zoom in/);
  const window = await win(view);
  await dragRow(page, view, -100, 24);
  expect(await labels(swclk)).toEqual([-2, 6]);
  expect((await win(view)).start).toBeGreaterThan(window.start);
});

test("on a touch screen, a finger's drag over a zoomed-in analog row moves along the capture alone", async ({ browser, browserName }) => {
  test.skip(browserName !== "chromium", "touch drags need Chromium's DevTools protocol");
  const context = await browser.newContext({ hasTouch: true });
  const page = await context.newPage();
  await page.goto(VIEW);
  const view = page.locator("#v");
  await ready(view);
  const swclk = view.locator(".scale").first();
  // In along the capture first: the whole of it has nowhere to move.
  await fromMenu(view, "toolbar", /^Zoom in/);
  await swclk.focus();
  await page.keyboard.press("+");
  await page.keyboard.press("+");
  const zoomed = await labels(swclk);
  const window = await win(view);
  const plot = (await view.locator(".plot").boundingBox())!;
  const row = (await swclk.boundingBox())!;
  const [x, y] = [plot.x + plot.width / 2, row.y + row.height / 2];
  const cdp = await context.newCDPSession(page);
  const finger = (type: "touchStart" | "touchMove" | "touchEnd", d: number | null) =>
    cdp.send("Input.dispatchTouchEvent", { type, touchPoints: d === null ? [] : [{ x: x - 4 * d, y: y + d, id: 0 }] });
  await finger("touchStart", 0);
  for (let d = 4; d <= 24; d += 4) await finger("touchMove", d);
  await finger("touchEnd", null);
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(r)));
  expect(await labels(swclk)).toEqual(zoomed);
  expect((await win(view)).start).toBeGreaterThan(window.start);
  await context.close();
});

// Under `values="fit"`, on energy.tickwave, whose V is worked by hand from the example that wrote it
// (crates/format/examples/energy.rs): sample i every 10 µs, 3300 − 5 step + i mod 3 mV, step the
// fifties from i = 0 counted mod 4. V's whole range is 3.285 V to 3.302 V, out to 3.285 to 3.305 V,
// and its scale zooms in no further than 4 mV (four of its 1 mV steps).
const ENERGY = "/e2e/pages/view.html?open&src=fixtures/energy.tickwave";
/** From 50 µs to 450 µs, samples 5 to 44: 3.300 to 3.302 V, held to 4 mV about their middle. */
const EARLY: [number, number] = [3.299, 3.303];
/** From 550 µs to 950 µs, samples 55 to 94: 3.295 to 3.297 V, held to 4 mV about their middle. */
const LATER: [number, number] = [3.294, 3.298];

const setWindow = (view: Locator, a: string, b: string) => view.evaluate((v, [a, b]) => (v as unknown as { setWindow(a: string, b: string): void }).setWindow(a, b), [a, b] as const);

const settle = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());

/** Every width the scale takes and every name it has from here on, in order, as they change. */
async function watchScale(view: Locator): Promise<() => Promise<{ widths: string[]; names: string[] }>> {
  await view.evaluate((v) => {
    const s = v.shadowRoot!.querySelector<HTMLElement>(".scale")!;
    const seen = { widths: [s.style.width], names: [s.getAttribute("aria-label")!] };
    (v as unknown as { e2eScale: typeof seen }).e2eScale = seen;
    new MutationObserver(() => {
      if (seen.widths.at(-1) !== s.style.width) seen.widths.push(s.style.width);
      const name = s.getAttribute("aria-label")!;
      if (seen.names.at(-1) !== name) seen.names.push(name);
    }).observe(s, { attributes: true, attributeFilter: ["style", "aria-label"] });
  });
  return () => view.evaluate((v) => (v as unknown as { e2eScale: { widths: string[]; names: string[] } }).e2eScale);
}

test('under values="fit", each analog row\'s scale fits the values in view and follows a pan, and the names column keeps its width as the attribute is set and after', async ({ page }) => {
  // V alone, so its scale's labels set the names column's width.
  await page.goto(`${ENERGY}&channels=V&window=${encodeURIComponent("50 us 450 us")}`);
  const view = page.locator("#v");
  await ready(view);
  const v = view.locator(".scale").first();
  await expect(v).toHaveAttribute("aria-label", /^Scale of V, /);
  const whole = await labels(v);
  const before = await v.evaluate((s) => (s as HTMLElement).style.width);
  const seen = await watchScale(view);
  // The width as the view takes the attribute, before any fit is drawn.
  const set = await view.evaluate(async (el) => {
    el.setAttribute("values", "fit");
    for (let i = 0; i < 3; i++) await Promise.resolve();
    return el.shadowRoot!.querySelector<HTMLElement>(".scale")!.style.width;
  });
  expect(await view.evaluate((el) => (el as unknown as { values: string | null }).values)).toBe("fit");
  await expect.poll(() => labels(v)).toEqual(EARLY);
  // Its name says its range and no keys.
  expect(await v.getAttribute("aria-label")).toMatch(/^Scale of V, .+ to .+V\.$/);
  expect(await v.getAttribute("aria-label")).not.toContain("Up and down");
  await setWindow(view, "550 us", "950 us");
  await expect.poll(() => labels(v)).toEqual(LATER);
  const { widths, names } = await seen();
  // The whole range's labels, the early fit's and the later one's, under one width: the column
  // keeps room for the widest label V's unit can take, with the attribute or without it.
  expect(new Set(names.map((n) => JSON.stringify(labelsOf(n)))).size, JSON.stringify(names)).toBeGreaterThanOrEqual(3);
  expect(set).toBe(before);
  expect(widths, JSON.stringify(widths)).toEqual([before]);
  expect(whole).not.toEqual(EARLY);
});

test('under values="fit", the wheel, a drag, a double click and the keys on a scale, a drag on a trace and Fit leave each scale fitting the values in view', async ({ page }) => {
  await page.goto(`${ENERGY}&values=fit&window=${encodeURIComponent("50 us 450 us")}`);
  const view = page.locator("#v");
  await ready(view);
  const v = view.locator(".scale").first();
  await expect.poll(() => labels(v)).toEqual(EARLY);
  const window = await win(view);
  const p = await middle(v);
  // Every range the scale shows from here to Fit: a gesture that moved the values for a moment,
  // until the fit took them back, would show in it.
  const during = await watchScale(view);
  // The wheel, a drag up and down and a double click there, as in the names column beside it:
  // before a press in the plot the wheel moves nothing, and a drag with no move sideways none.
  await page.mouse.move(p.x, p.y);
  for (let i = 0; i < 3; i++) await page.mouse.wheel(0, -300);
  await page.mouse.down();
  await page.mouse.move(p.x, p.y + 30, { steps: 4 });
  await page.mouse.up();
  await page.mouse.dblclick(p.x, p.y);
  await settle(view);
  expect(await labels(v)).toEqual(EARLY);
  expect(await win(view)).toEqual(window);
  // No Tab stop; given the focus by a script, it takes no key.
  expect(await v.getAttribute("tabindex")).toBe("-1");
  await v.focus();
  for (const key of ["ArrowUp", "+", "-", "Enter", "Home"]) await page.keyboard.press(key);
  await settle(view);
  expect(await labels(v)).toEqual(EARLY);
  expect(await win(view)).toEqual(window);
  // A drag on V's trace, its fit narrower than its whole range: along the capture, still among
  // the samples of the first fifty, and its values stay its fit.
  const plot = (await view.locator(".plot").boundingBox())!;
  const row = (await v.boundingBox())!;
  const at = { x: plot.x + plot.width / 2, y: row.y + row.height / 2 };
  await page.mouse.move(at.x, at.y);
  await page.mouse.down();
  await page.mouse.move(at.x - 40, at.y + 40, { steps: 6 });
  await page.mouse.up();
  const moved = await win(view);
  expect(moved.start).toBeGreaterThan(window.start);
  // Before sample 50, at 500 µs: 48,000 ticks at 96 MHz.
  expect(moved.end).toBeLessThan(48_000);
  await expect.poll(() => labels(v)).toEqual(EARLY);
  const { names: shown } = await during();
  expect(new Set(shown.map((n) => JSON.stringify(labelsOf(n)))), JSON.stringify(shown)).toEqual(new Set([JSON.stringify(EARLY)]));
  // Fit shows the whole capture and its values, 3.285 V to 3.302 V, labelled 3.286 V to 3.302 V
  // on 2 mV steps, straight from the fit before; and again, with the whole capture shown. Never
  // the whole range's labels, 3.285 V to 3.305 V, between.
  const seen = await watchScale(view);
  await fromMenu(view, "toolbar", /^Fit the whole capture/);
  await expect.poll(() => labels(v)).toEqual([3.286, 3.302]);
  await settle(view);
  await fromMenu(view, "toolbar", /^Fit the whole capture/);
  await settle(view);
  expect(await labels(v)).toEqual([3.286, 3.302]);
  const { names } = await seen();
  expect(names.map((n) => labelsOf(n)), JSON.stringify(names)).not.toContainEqual([3.285, 3.305]);
});

test('removing values="fit" keeps each scale where it is, and its gestures and Tab stop come back', async ({ page }) => {
  await page.goto(`${ENERGY}&values=fit&window=${encodeURIComponent("50 us 450 us")}`);
  const view = page.locator("#v");
  await ready(view);
  const v = view.locator(".scale").first();
  await expect.poll(() => labels(v)).toEqual(EARLY);
  await view.evaluate((el) => ((el as unknown as { values: string | null }).values = null));
  expect(await view.evaluate((el) => el.hasAttribute("values"))).toBe(false);
  await settle(view);
  expect(await labels(v)).toEqual(EARLY);
  expect(await v.getAttribute("tabindex")).toBe("0");
  await expect(v).toHaveAttribute("aria-label", /Up and down move it/);
  const window = await win(view);
  const p = await middle(v);
  await page.mouse.move(p.x, p.y);
  await ctrlWheel(page, 300);
  const [bottom, top] = await labels(v);
  expect(top - bottom).toBeGreaterThan(EARLY[1] - EARLY[0]);
  expect(await win(view)).toEqual(window);
});

for (const [what, query, nth] of [
  ["a channel's row", `${ENERGY}&channels=P`, 0],
  ["an overlaid row's own scales", "/e2e/pages/view.html?open&src=fixtures/overlaid.bundle.tickwave", 1],
] as const) {
  test(`zooming and moving ${what} leaves the plot where it is, its marks wider than its whole range's among them`, async ({ page }) => {
    await page.goto(query);
    const view = page.locator("#v");
    await ready(view);
    // Each scale is as wide as the names column: the plot starts where it ends.
    const plotLeft = () => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLElement>(".scale")!.style.width);
    const marks = async () => (await view.locator(".scale").nth(nth).getAttribute("aria-label"))!.replace(/\. .*$/, "");
    const left = await plotLeft();
    const whole = await marks();
    let wider = false;
    await view.locator(".scale").nth(nth).focus();
    for (const keys of [["+", "+"], ["+", "+"], Array(6).fill("ArrowDown"), ["Home", ...Array(6).fill("-")], Array(6).fill("ArrowUp")]) {
      for (const k of keys) await page.keyboard.press(k);
      await settle(view);
      wider ||= (await marks()).length > whole.length;
      expect(await plotLeft(), `${await marks()}, from ${whole}`).toBe(left);
    }
    expect(wider, "some marks wider than the whole range's").toBe(true);
  });
}
