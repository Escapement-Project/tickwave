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
  await expect.poll(() => el.evaluate((v) => v.shadowRoot!.querySelector("canvas")!.style.height), { timeout: 20_000 }).not.toBe("");
  await el.evaluate((v) => (v as HTMLElement & { settled(): Promise<void> }).settled());
}

/** How many pixels of the element's canvas near `rgb` lie in the box, in CSS pixels from the
 * canvas's top left: x from `x0` to `x1` and y from `y0` to `y1`, each a share of its width or
 * height where under 1. */
function count(el: Locator, rgb: Rgb, box: { x0: number; x1: number; y0: number; y1: number }): Promise<number> {
  return el.evaluate(
    (v, [rgb, box]) => {
      const canvas = v.shadowRoot!.querySelector("canvas")!;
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
      const canvas = v.shadowRoot!.querySelector("canvas")!;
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

test("a view lays out each overlay in one row, at the place of the earliest of its channels it shows, as tall as an analog row, and the other channels in rows of their own", async ({ page }) => {
  await page.goto(`/e2e/pages/view.html?open&src=${BUNDLE}`);
  const view = page.locator("#v");
  await ready(view);
  const handles = view.locator('[part="row-handle"]');
  await expect(handles).toHaveCount(3);
  for (const [i, [name, height]] of [
    ["Rails", "72"],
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
  await page.goto(`/e2e/pages/view.html?open&src=${BUNDLE}&series=trace&style=${STYLE}`);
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
  // Each key's swatch is in the names column, in its trace's colour.
  const names = (r: { top: number; bottom: number }) => ({ x0: 0, x1: 0.25, y0: r.top, y1: r.bottom });
  expect(await count(view, RED, names(load))).toBeGreaterThan(5);
  expect(await count(view, BLUE, names(rails))).toBeGreaterThan(5);
});

test("a dashed trace's steep edge draws whole, wherever its dash's gaps fall: P's rise at 10 ms", async ({ page }) => {
  await page.goto(`/e2e/pages/view.html?open&src=${BUNDLE}&series=trace&style=${STYLE}`);
  const view = page.locator("#v");
  await ready(view);
  const [, load] = await rows(view);
  // The window is the whole 40 ms, from the names column's edge to 10 px short of the canvas's.
  const { left, width } = await view.evaluate((v) => ({
    left: parseFloat((v.shadowRoot!.querySelector('[part="row-handle"]') as HTMLElement).style.width),
    width: v.shadowRoot!.querySelector("canvas")!.clientWidth,
  }));
  const x = left + (width - 10 - left) / 4;
  // P, in the second ink, rises across the middle of its row there, from 0 W to 0.4 W.
  const middle = { x0: x - 3, x1: x + 3, y0: load.top + 0.35 * (load.bottom - load.top), y1: load.bottom - 0.35 * (load.bottom - load.top) };
  expect(await count(view, BLUE, middle)).toBeGreaterThan(10);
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
