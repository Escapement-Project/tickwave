// Overlaid rows (ANNOTATIONS.md, "Overlays") in a view and an inset of
// fixtures/overlaid.bundle.tickwave, whose sidecar overlays its three rails, V5, V3 and V1, on one
// scale, and its load's current I, of series verge, and power P each on its own; EN keeps a row of
// its own.

import { test, expect, type Locator } from "@playwright/test";

const BUNDLE = "fixtures/overlaid.bundle.tickwave";
/** The page's tokens: ink black, the second ink blue, verge's series red, and the trace's series,
 * `trace`, which the element takes as its own, green: no text draws in it. */
const STYLE = encodeURIComponent("--ink: rgb(0, 0, 0); --ink-2: rgb(0, 0, 255); --series-verge: rgb(255, 0, 0); --series-trace: rgb(0, 160, 0)");
const GREEN: Rgb = [0, 160, 0];
const BLUE: Rgb = [0, 0, 255];
const RED: Rgb = [255, 0, 0];
type Rgb = [number, number, number];

async function ready(el: Locator): Promise<void> {
  await expect.poll(() => el.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing, .frame > canvas")!.style.height), { timeout: 20_000 }).not.toBe("");
  await el.evaluate((v) => (v as HTMLElement & { settled(): Promise<void> }).settled());
}

/** How many pixels of the element's canvas near `rgb` lie in the box, in CSS pixels from the
 * canvas's top left: x from `x0` to `x1` and y from `y0` to `y1`, each a share of its width or
 * height where under 1. */
function count(el: Locator, rgb: Rgb, box: { x0: number; x1: number; y0: number; y1: number }): Promise<number> {
  return el.evaluate(
    (v, [rgb, box]) => {
      const canvas = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing, .frame > canvas")!;
      const scale = canvas.width / canvas.clientWidth;
      const at = (n: number, whole: number) => Math.round((n <= 1 ? n * whole : n) * scale);
      const [x0, x1] = [at(box.x0, canvas.clientWidth), at(box.x1, canvas.clientWidth)];
      const [y0, y1] = [at(box.y0, canvas.clientHeight), at(box.y1, canvas.clientHeight)];
      const { data } = canvas.getContext("2d")!.getImageData(x0, y0, x1 - x0, y1 - y0);
      let n = 0;
      for (let o = 0; o < data.length; o += 4) {
        if (Math.abs(data[o] - rgb[0]) < 40 && Math.abs(data[o + 1] - rgb[1]) < 40 && Math.abs(data[o + 2] - rgb[2]) < 40 && data[o + 3] > 200) n++;
      }
      return n;
    },
    [rgb, box] as const,
  );
}

/** The greatest share of the box's width that pixels near `rgb` cover along any one pixel row of
 * it, as `count` takes a box: about all of it for a solid line in that colour, its dashes' share of
 * the pattern for a dashed one. */
function cover(el: Locator, rgb: Rgb, box: { x0: number; x1: number; y0: number; y1: number }): Promise<number> {
  return el.evaluate(
    (v, [rgb, box]) => {
      const canvas = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing, .frame > canvas")!;
      const scale = canvas.width / canvas.clientWidth;
      const at = (n: number, whole: number) => Math.round((n <= 1 ? n * whole : n) * scale);
      const [x0, x1] = [at(box.x0, canvas.clientWidth), at(box.x1, canvas.clientWidth)];
      const [y0, y1] = [at(box.y0, canvas.clientHeight), at(box.y1, canvas.clientHeight)];
      const { data } = canvas.getContext("2d")!.getImageData(x0, y0, x1 - x0, y1 - y0);
      const w = x1 - x0;
      let most = 0;
      for (let y = 0; y < y1 - y0; y++) {
        let n = 0;
        for (let x = 0; x < w; x++) {
          const o = 4 * (y * w + x);
          if (Math.abs(data[o] - rgb[0]) < 40 && Math.abs(data[o + 1] - rgb[1]) < 40 && Math.abs(data[o + 2] - rgb[2]) < 40 && data[o + 3] > 200) n++;
        }
        most = Math.max(most, n / w);
      }
      return most;
    },
    [rgb, box] as const,
  );
}

/** Each row's top and bottom in the view's canvas, CSS pixels, from its handle on its lower edge. */
async function rows(view: Locator): Promise<{ top: number; bottom: number }[]> {
  const bottoms = await view.locator('[part="row-handle"]').evaluateAll((hs) => hs.map((h) => parseFloat((h as HTMLElement).style.top)));
  const heights = await view.locator('[part="row-handle"]').evaluateAll((hs) => hs.map((h) => Number(h.getAttribute("aria-valuenow"))));
  return bottoms.map((b, i) => ({ top: b - heights[i], bottom: b }));
}

test("a view lays out each overlay in one row, at the place of the earliest of its channels it shows, as tall as an analog row or as its names need, and the other channels in rows of their own", async ({ page }) => {
  await page.goto(`/e2e/pages/view.html?open&editor&src=${BUNDLE}`);
  const view = page.locator("#v");
  await ready(view);
  const handles = view.locator('[part="row-handle"]');
  await expect(handles).toHaveCount(3);
  for (const [i, [name, height]] of [
    ["Rails", "84"],
    ["I / P", "72"],
    ["EN", "28"],
  ].entries()) {
    await expect(handles.nth(i)).toHaveAttribute("aria-label", `Height of ${name}`);
    await expect(handles.nth(i)).toHaveAttribute("aria-valuenow", height);
  }
  // Shown as the page asks, P before I: one row still, at P's place, now first.
  await view.evaluate((v) => v.setAttribute("channels", "P EN I V1"));
  await expect(handles).toHaveCount(3);
  for (const [i, name] of ["Height of I / P", "Height of EN", "Height of V1"].entries()) await expect(handles.nth(i)).toHaveAttribute("aria-label", name);
});

test("each trace of an overlaid row takes its colour by its place in the overlay's list: its series', else the first the trace's and the rest the second ink", async ({ page }) => {
  await page.goto(`/e2e/pages/view.html?open&editor&src=${BUNDLE}&series=trace&style=${STYLE}`);
  const view = page.locator("#v");
  await ready(view);
  const [rails, load] = await rows(view);
  // In the plot, right of the names column: V5 in the trace's green, V3 and V1 in the second ink;
  // I in verge's red, P in the second ink.
  const plot = (r: { top: number; bottom: number }) => ({ x0: 0.45, x1: 0.97, y0: r.top + 2, y1: r.bottom - 2 });
  expect(await count(view, GREEN, plot(rails))).toBeGreaterThan(20);
  expect(await count(view, BLUE, plot(rails))).toBeGreaterThan(20);
  expect(await count(view, RED, plot(rails))).toBe(0);
  expect(await count(view, RED, plot(load))).toBeGreaterThan(20);
  expect(await count(view, BLUE, plot(load))).toBeGreaterThan(20);
  // Drawn as their columns' bands, as the whole capture draws them, V5 is solid across the plot
  // and the second ink's traces dashed: 6 2 6 6 covers half of its pattern, 6 2 2 2 2 2 five
  // eighths, a little more at their edges.
  expect(await cover(view, GREEN, plot(rails))).toBeGreaterThan(0.95);
  const dashed = await cover(view, BLUE, plot(rails));
  expect(dashed).toBeGreaterThan(0.4);
  expect(dashed).toBeLessThan(0.75);
});

test("an inset lays out the same rows, and showing only the second and third rails draws both in the second ink", async ({ page }) => {
  await page.goto(`/e2e/pages/inset.html?src=${BUNDLE}&annotation=load-on&channels=${encodeURIComponent("V3 V1")}&series=trace&style=${STYLE}`);
  const inset = page.locator("#i");
  await ready(inset);
  // One row, the rails' overlay: V3 and V1 in the second ink across the plot, and nothing in the
  // trace's green, which only V5, the first in the list, would take.
  const plot = { x0: 0.45, x1: 0.97, y0: 0, y1: 1 };
  expect(await count(inset, BLUE, plot)).toBeGreaterThan(20);
  expect(await count(inset, GREEN, { x0: 0, x1: 1, y0: 0, y1: 1 })).toBe(0);
  // Every channel: the load's row draws its red trace too.
  await inset.evaluate((i) => i.setAttribute("channels", "V5 V3 V1 I P"));
  await ready(inset);
  expect(await count(inset, RED, { x0: 0.45, x1: 0.97, y0: 0, y1: 1 })).toBeGreaterThan(20);
});

/** The scale over the row whose name starts `name`, and its words, less the keys it takes. */
const scaleOf = (view: Locator, name: string) => view.locator(`.scale[aria-label^="Scale of ${name},"]`);
const says = async (scale: Locator) =>
  ((await scale.getAttribute("aria-label")) ?? "")
    .replace(/\u00a0/g, " ")
    .replace(/\.( Up and down.*)?$/, "");

test("the probe on an overlaid row reads every trace it shows, a line each with its swatch and name, and marks each in ink; a channel's row reads as ever", async ({ page }) => {
  await page.goto(`/e2e/pages/view.html?open&editor&src=${BUNDLE}&series=trace&style=${STYLE}`);
  const view = page.locator("#v");
  await ready(view);
  const [rails] = await rows(view);
  const canvas = (await view.locator(".drawing").boundingBox())!;
  await page.mouse.move(canvas.x + canvas.width * 0.6, canvas.y + (rails.top + rails.bottom) / 2);
  const reading = view.locator(".reading");
  await expect(reading).toBeVisible();
  await expect(reading.locator(":scope > div")).toHaveCount(3);
  await expect(reading.locator(":scope > div")).toHaveText([/^V5 \S/, /^V3 \S/, /^V1 \S/]);
  await expect(reading.locator("svg.swatch")).toHaveCount(3);
  await expect(view.locator(".point:visible")).toHaveCount(3);
  // Pointer feedback is hue-free: every mark in ink, whichever trace it marks.
  expect(await view.locator(".point:visible").evaluateAll((ps) => ps.map((p) => getComputedStyle(p).backgroundColor))).toEqual(["rgb(0, 0, 0)", "rgb(0, 0, 0)", "rgb(0, 0, 0)"]);
  // EN, a channel's row: its level, and no mark of a value.
  const en = (await rows(view))[2];
  await page.mouse.move(canvas.x + canvas.width * 0.6, canvas.y + (en.top + en.bottom) / 2);
  await expect(reading.locator("svg.swatch")).toHaveCount(0);
  await expect(view.locator(".point:visible")).toHaveCount(0);
});

test("a shared scale moves its traces as one and an own scale each by the same share of its span; Home and a double click undo and fit each", async ({ page }) => {
  await page.goto(`/e2e/pages/view.html?open&editor&src=${BUNDLE}`);
  const view = page.locator("#v");
  await ready(view);
  const rails = scaleOf(view, "Rails");
  const load = scaleOf(view, "I / P");
  const [railsWhole, loadWhole] = [await says(rails), await says(load)];
  expect(railsWhole).toBe("Scale of Rails, 1 V to 6 V");
  expect(loadWhole).toMatch(/^Scale of I \/ P, I .+ to .+, P .+ to .+$/);
  // Where each rail is drawn at one place along the plot: the marks the pointer puts on its traces.
  const canvas = (await view.locator(".drawing").boundingBox())!;
  const [row] = await rows(view);
  const places = async () => {
    await page.mouse.move(0, 0);
    await expect(view.locator(".point:visible")).toHaveCount(0);
    await page.mouse.move(canvas.x + canvas.width * 0.6, canvas.y + (row.top + row.bottom) / 2);
    await expect(view.locator(".point:visible")).toHaveCount(3);
    return view.locator(".point:visible").evaluateAll((ps) => ps.map((p) => p.getBoundingClientRect().y));
  };
  const whole = await places();
  // Down an eighth of each span: Rails 1.625 V to 6.625 V, labelled at its half volts inside, to
  // the tenth.
  await rails.focus();
  await page.keyboard.press("ArrowDown");
  await expect.poll(() => says(rails)).toBe("Scale of Rails, 2.0 V to 6.5 V");
  const moved = (await places()).map((y, i) => y - whole[i]);
  expect(moved[0]).toBeGreaterThan(3);
  for (const by of moved) expect(by).toBeCloseTo(moved[0], 0);
  // Each trace of the other moves, both of its labels.
  await load.focus();
  await page.keyboard.press("ArrowDown");
  await expect.poll(() => says(load)).not.toBe(loadWhole);
  const [, i0, p0] = /^Scale of I \/ P, (I .+), (P .+)$/.exec(loadWhole)!;
  const [, i1, p1] = /^Scale of I \/ P, (I .+), (P .+)$/.exec(await says(load))!;
  expect([i1 === i0, p1 === p0]).toEqual([false, false]);
  await page.keyboard.press("Home");
  await expect.poll(() => says(load)).toBe(loadWhole);
  // A double click fits each trace to what it draws: other words than the whole's.
  await load.dblclick();
  await expect.poll(() => says(load)).not.toBe(loadWhole);
  await rails.focus();
  await page.keyboard.press("Home");
  await expect.poll(() => says(rails)).toBe(railsWhole);
});

test("a range and a height the reader sets on an overlaid row survive a view of other channels of the overlay; its handle goes no lower than its names column needs", async ({ page }) => {
  await page.goto(`/e2e/pages/view.html?open&editor&src=${BUNDLE}`);
  const view = page.locator("#v");
  await ready(view);
  const handle = view.locator('[part="row-handle"]').first();
  // The label and three names, 20 px each to be pressed, and 4 more; and two names without a label.
  await expect(handle).toHaveAttribute("aria-valuemin", "84");
  await expect(view.locator('[part="row-handle"]').nth(1)).toHaveAttribute("aria-valuemin", "44");
  await handle.focus();
  await page.keyboard.press("Shift+ArrowDown");
  await expect(handle).toHaveAttribute("aria-valuenow", "100");
  await scaleOf(view, "Rails").focus();
  await page.keyboard.press("ArrowDown");
  await expect.poll(() => says(scaleOf(view, "Rails"))).toBe("Scale of Rails, 2.0 V to 6.5 V");
  // V3 and V1 only: still Rails' row, at its height and its range.
  await view.evaluate((v) => v.setAttribute("channels", "V3 V1 EN"));
  await expect(view.locator('[part="row-handle"]')).toHaveCount(2);
  await expect(handle).toHaveAttribute("aria-label", "Height of Rails");
  await expect(handle).toHaveAttribute("aria-valuenow", "100");
  await expect.poll(() => says(scaleOf(view, "Rails"))).toBe("Scale of Rails, 2.0 V to 6.5 V");
  // Home takes it to its least: two traces need 20 px less.
  await handle.focus();
  await page.keyboard.press("Home");
  await expect(handle).toHaveAttribute("aria-valuenow", "64");
});

test("values=\"fit\" fits each trace of an overlaid row to what it draws", async ({ page }) => {
  await page.goto(`/e2e/pages/view.html?open&src=${BUNDLE}&values=fit`);
  const view = page.locator("#v");
  await ready(view);
  // The rails fitted together, about 1.8 V to 5 V, not the whole range's 1 V to 6 V.
  await expect.poll(() => says(scaleOf(view, "Rails"))).not.toBe("Scale of Rails, 1 V to 6 V");
  await expect.poll(() => says(scaleOf(view, "Rails"))).toMatch(/^Scale of Rails, [12]\.\d+ V to [45]\.\d+ V$/);
  // The load's each to its own: from 11 ms to 14 ms it draws about 120 mA and 394 mW, a small part
  // of each trace's range, 0 mA to 150 mA and 0 mW to 400 mW.
  await view.evaluate((v) => (v as unknown as { setWindow(a: string, b: string): void }).setWindow("11ms", "14ms"));
  await ready(view);
  await expect.poll(() => says(scaleOf(view, "I / P"))).toMatch(/^Scale of I \/ P, I 1[12]\d\.\d+ mA to 12\d\.\d+ mA, P 39\d\.\d+ mW to 39\d\.\d+ mW$/);
});

test("a reading of one line is written only when its words change, though placement measures its one-line form at every move", async ({ page }) => {
  // One short row, I's: the reading goes over the time axis on one line, and placement measures
  // that form at every move.
  await page.addInitScript(() => {
    const w = window as unknown as { __writes: number };
    w.__writes = 0;
    const replace = Element.prototype.replaceChildren;
    Element.prototype.replaceChildren = function (this: Element, ...a: (Node | string)[]) {
      if (this.classList.contains("reading")) w.__writes++;
      return replace.apply(this, a);
    };
  });
  await page.goto(`/e2e/pages/view.html?open&editor&src=fixtures/overlaid.tickwave&channels=I&window=${encodeURIComponent("10000 20000")}`);
  const view = page.locator("#v");
  await ready(view);
  const [row] = await rows(view);
  const canvas = (await view.locator(".drawing").boundingBox())!;
  const x = Math.round(canvas.x + canvas.width * 0.5);
  const y = canvas.y + (row.top + row.bottom) / 2;
  await page.mouse.move(x, y);
  await expect(view.locator(".reading")).toBeVisible();
  // Moves of a third of a pixel keep to one column: the same words, so no write.
  await page.evaluate(() => ((window as unknown as { __writes: number }).__writes = 0));
  for (let i = 1; i <= 12; i++) await page.mouse.move(x + (i % 3) / 3, y);
  await expect(view.locator(".reading")).toBeVisible();
  expect(await page.evaluate(() => (window as unknown as { __writes: number }).__writes)).toBe(0);
});
