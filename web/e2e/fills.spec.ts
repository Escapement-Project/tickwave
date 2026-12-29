// A crowded digital row's fills on the canvas: fixtures/identify-jtag.tickwave whole, where TCK's
// edges crowd closer than a pixel and its row shades. Each layer is drawn a column at a time from
// an image (plot.ts `#drawFills`), so each column's layers are read here row by row of pixels. Then
// identify-swd with its sidecar, whose notes split the crowded rows into stretches.

import { test, expect } from "@playwright/test";
import { rowMiddle } from "./rows.ts";

const VIEW = "/e2e/pages/view.html?open&editor&src=fixtures/identify-jtag.tickwave";

/** A row's pixel columns right of its words, each as its alphas from under the rule at the row's top
 * to its bottom. */
async function columns(page: import("@playwright/test").Page, row = 0): Promise<number[][]> {
  return page.locator("#v").evaluate((v, row) => {
    const root = v.shadowRoot!;
    const canvas = root.querySelector<HTMLCanvasElement>(".drawing")!;
    const handles = [...root.querySelectorAll<HTMLElement>('[part="row-handle"]')];
    const dpr = canvas.width / canvas.getBoundingClientRect().width;
    const top = Math.round((handles[row].offsetTop - Number(handles[row].ariaValueNow) + 2) * dpr);
    const bottom = Math.round(handles[row].offsetTop * dpr);
    const left = Math.round((handles[row].offsetWidth + 200) * dpr);
    const width = canvas.width - left - Math.round(20 * dpr);
    const d = canvas.getContext("2d")!.getImageData(left, top, width, bottom - top).data;
    return Array.from({ length: width }, (_, x) => Array.from({ length: bottom - top }, (_, y) => d[4 * (y * width + x) + 3]));
  }, row);
}

/** A column's alphas as runs of one value: [alpha, how many rows]. */
const runsOf = (col: number[]) =>
  col.reduce<[number, number][]>((out, a) => {
    const last = out.at(-1);
    if (last && last[0] === a) last[1]++;
    else out.push([a, 1]);
    return out;
  }, []);

/** The first row a column paints, and the row past its last. */
const painted = (c: number[]) => [c.findIndex((a) => a > 0), c.length - [...c].reverse().findIndex((a) => a > 0)];

test("a crowded row's band and rails each draw at one opacity down the column, the rails as deep as the line, the larger at the band's", async ({ page }) => {
  await page.goto(VIEW);
  await page.locator("#v").evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  const cols = await columns(page);
  // A column the line draws at full ink: a level, its depth the line's width.
  const flat = cols.map(runsOf).find((r) => r.length === 3 && r[0][0] === 0 && r[1][0] === 255 && r[2][0] === 0);
  expect(flat).toBeDefined();
  const lw = flat![1][1];
  // A shaded column: part ink, part clear down its middle, painted from the high rail's top to the
  // low rail's bottom.
  const shaded = cols.filter((c) => {
    const mid = c[Math.floor(c.length / 2)];
    return mid > 0 && mid < 255;
  });
  // Not vacuous: TCK's whole row is mostly such columns.
  expect(shaded.length).toBeGreaterThan(100);
  const [top0, bottom0] = painted(shaded[0]);
  let unlike = 0;
  for (const c of shaded) {
    const [top, bottom] = painted(c);
    // Each rail a line's width deep, the band between them, at one depth in every column.
    expect(bottom - top).toBe(bottom0 - top0);
    const [high, band, low] = [c.slice(top, top + lw), c.slice(top + lw, bottom - lw), c.slice(bottom - lw, bottom)];
    for (const part of [high, band, low]) expect(new Set(part).size).toBe(1);
    // The level with the larger share of the time takes the band's opacity; the other a part of
    // it, at least a fifth, within their steps' rounding.
    const [b, h, l] = [band[0], high[0], low[0]];
    expect(Math.abs(Math.max(h, l) - b)).toBeLessThanOrEqual(2);
    expect(Math.min(h, l)).toBeGreaterThanOrEqual(Math.round(0.2 * b) - 2);
    if (Math.abs(h - l) > 4) unlike++;
  }
  // Not vacuous: some columns' levels take unlike shares.
  expect(unlike).toBeGreaterThan(10);
});

test("a crowded row its notes split into stretches puts and draws each line width's fills once a draw, however many stretches take turns at them", async ({ page }) => {
  // 40 ms of identify-swd: SWCLK and SWDIO crowd, and the sidecar paints the probe's and the
  // target's turns, the target's heavier, so each row's stretches take turns at a line width's
  // fills and another's.
  await page.goto(`/e2e/pages/view.html?open&editor&src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml&window=${encodeURIComponent("357ms 397ms")}`);
  const view = page.locator("#v");
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  const frames = () => page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  // A resize as the page settles draws in the next frame, which isn't the pointer's.
  await frames();
  // Each draw's puts into a strip and draws from one onto the plot, which it clears first.
  await page.evaluate(() => {
    const draws: { puts: number; images: number }[] = ((window as unknown as { e2eDraws: object }).e2eDraws = []);
    const P = CanvasRenderingContext2D.prototype as unknown as Record<string, (this: CanvasRenderingContext2D, ...a: unknown[]) => unknown>;
    const plots = (c: CanvasRenderingContext2D) => c.canvas.className === "drawing";
    for (const [name, count] of [
      ["clearRect", (c: CanvasRenderingContext2D) => void (plots(c) && draws.push({ puts: 0, images: 0 }))],
      ["putImageData", () => void (draws.length > 0 && draws.at(-1)!.puts++)],
      ["drawImage", (c: CanvasRenderingContext2D) => void (plots(c) && draws.length > 0 && draws.at(-1)!.images++)],
    ] as const) {
      const f = P[name];
      P[name] = function (...a) {
        count(this);
        return f.apply(this, a);
      };
    }
  });
  // A pointer onto a row draws it.
  const box = (await view.locator(".plot").boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + (await rowMiddle(view, null)));
  await frames();
  const draws = await page.evaluate(() => (window as unknown as { e2eDraws: { puts: number; images: number }[] }).e2eDraws);
  expect(draws).not.toEqual([]);
  // Two rows, each at two line widths at most: four sets of fills, put once each, and each drawn
  // as its band and its two rails.
  for (const { puts, images } of draws) {
    expect(puts).toBeGreaterThan(0);
    expect(puts).toBeLessThanOrEqual(4);
    expect(images).toBe(3 * puts);
  }
  // Not vacuous: dozens of stretches take turns along SWDIO, the target's painted taller.
  const spans = (await columns(page, 1)).map((c) => painted(c).join());
  expect(spans.filter((span, x) => x > 0 && span !== spans[x - 1]).length).toBeGreaterThan(24);
});
