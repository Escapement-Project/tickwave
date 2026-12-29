// The Open page on a phone, upright and turned sideways: the recording has the window, and one sheet
// at a time comes over its rows or stands beside them.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync } from "node:fs";
import { drag, finger, middle, slide } from "./finger.ts";
import { details, entry, list, openList, rows, shelf } from "./shelf.ts";

/** An SWD session of 175 transfers, with a decode record and notes. */
const RECORDING = "fixtures/decoding.bundle.tickwave";
test.skip(!existsSync(RECORDING), "scripts/generate.ts writes the recording with a release build of the CLI");
test.use({ hasTouch: true, viewport: { width: 390, height: 844 } });

async function open(page: Page): Promise<Locator> {
  await page.goto(`/dist/site/open.html?src=../../${RECORDING}`);
  const view = page.locator("tickwave-view");
  await expect(entry(view, "wire")).toBeVisible({ timeout: 20_000 });
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  return view;
}

/** Where something is on screen, in whole pixels. */
const box = (of: Locator) => of.evaluate((e) => {
  const r = e.getBoundingClientRect();
  return { left: Math.round(r.left), top: Math.round(r.top), right: Math.round(r.right), bottom: Math.round(r.bottom) };
});
const top = (of: Locator) => box(of).then((b) => b.top);
const scroll = (view: Locator) => view.locator(".scroll");
const foot = (view: Locator) => view.locator('[part~="foot"]');
const pull = (view: Locator) => view.getByRole("separator", { name: "Height of the shelf" });

for (const [width, height] of [[390, 844], [320, 640], [844, 390]]) {
  test(`at ${width} by ${height} the recording fills the window under one line, and the page has nothing to scroll`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    const view = await open(page);
    expect(await page.evaluate(() => [document.documentElement.scrollHeight - innerHeight, document.documentElement.scrollWidth - innerWidth])).toEqual([0, 0]);
    const header = await box(page.locator("header").first());
    expect(header.bottom - header.top).toBeLessThan(56);
    expect(Math.abs((await box(foot(view))).bottom - height)).toBeLessThanOrEqual(1);
    await expect(page.locator("footer")).toBeHidden();
    const acts = await box(view.locator(".corner"));
    for (const b of await page.locator("#name, #send").all()) {
      const { left, right } = await box(b);
      expect(left).toBeGreaterThanOrEqual(acts.left);
      expect(right).toBeLessThanOrEqual(acts.right);
    }
    // Nothing to save: the name goes as far as it needs, or all the way.
    const [cut, left] = await page.locator("#corner-name").evaluate((n) => {
      const [says, name] = [n.querySelector("#shown-name")!, n.querySelector("#name")!];
      return [says.scrollWidth > says.clientWidth, n.getBoundingClientRect().right - name.getBoundingClientRect().right];
    });
    expect(cut ? left : 0).toBeLessThan(16);
  });
}

test("a sheet comes to rest at half the view, over all of it, or away, by its handle and by its head", async ({ page }) => {
  const view = await open(page);
  const f = await finger(page);
  const rowsHave = await box(scroll(view));
  await openList(view, "wire");
  const [half, below] = [await top(shelf(view)), await box(scroll(view))];
  expect(below.bottom).toBe(half);
  // Some way up, and it goes on to cover the rows, which don't move for it.
  await drag(f, await middle(pull(view)), 0, -60);
  const whole = await top(view.locator(".over"));
  await expect.poll(() => top(shelf(view)).then((y) => y - whole)).toBe(4);
  expect(await box(scroll(view))).toEqual(below);
  // Not far enough down to leave it, then far enough.
  await drag(f, await middle(pull(view)), 0, 50);
  await expect.poll(() => top(shelf(view)).then((y) => y - whole)).toBe(4);
  await drag(f, await middle(pull(view)), 0, 160);
  await expect.poll(() => top(shelf(view))).toBe(half);
  // By what stands at its head, which is no button.
  const head = await box(list(view).locator(".l1"));
  await drag(f, [head.left + 4, head.top + 8], 0, -60);
  await expect.poll(() => top(shelf(view)).then((y) => y - whole)).toBe(4);
  // A press on the handle goes between the two.
  await pull(view).click();
  await expect.poll(() => top(shelf(view))).toBe(half);
  // It goes along with the finger, and where that lets it go too early, back.
  const at = await middle(pull(view));
  await f.down(at);
  await slide(f, at, 0, 50);
  await expect.poll(() => top(shelf(view)).then((y) => Math.abs(y - half - 50))).toBeLessThanOrEqual(1);
  await f.up();
  await expect.poll(() => top(shelf(view))).toBe(half);
  await drag(f, await middle(pull(view)), 0, 90);
  await expect(shelf(view)).toBeHidden();
  expect(await box(scroll(view))).toEqual(rowsHave);
});

test("a card shows its traces over a whole list, which comes back as tall as it was", async ({ page }) => {
  const view = await open(page);
  await openList(view, "wire");
  const half = await top(shelf(view));
  const whole = (await top(view.locator(".over"))) + 4;
  await pull(view).click();
  await expect.poll(() => top(shelf(view))).toBe(whole);
  await rows(view).nth(3).click();
  await expect(details(view)).toBeVisible();
  await expect.poll(() => top(shelf(view))).toBe(half);
  await details(view).getByRole("button", { name: /^Back to/ }).click();
  await expect(list(view)).toBeVisible();
  await expect.poll(() => top(shelf(view))).toBe(whole);
});

test("what the name drops down covers the sheet that was open", async ({ page }) => {
  const view = await open(page);
  await openList(view, "wire");
  const half = await top(shelf(view));
  await page.locator("#send").click();
  const sent = await box(page.locator("#sending"));
  expect(sent.top).toBeLessThanOrEqual(half);
  expect(sent.bottom).toBe(844);
});

test("turned sideways the sheet stands beside the rows, which keep their height, and one at a time", async ({ page }) => {
  await page.setViewportSize({ width: 844, height: 390 });
  const view = await open(page);
  const alone = await box(scroll(view));
  await openList(view, "wire");
  await expect.poll(async () => (await box(scroll(view))).right).toBe(await box(shelf(view)).then((s) => s.left));
  const [beside, sheet, line] = [await box(scroll(view)), await box(shelf(view)), await box(foot(view))];
  expect([beside.top, beside.bottom]).toEqual([alone.top, alone.bottom]);
  expect([sheet.right, sheet.bottom]).toEqual([844, line.top]);
  expect([line.left, line.right]).toEqual([0, 844]);
  await rows(view).nth(1).click();
  await expect(details(view)).toBeVisible();
  await expect(list(view)).toBeHidden();
  expect(await box(shelf(view))).toEqual(sheet);
  await details(view).getByRole("button", { name: "Shut" }).click();
  await entry(view, "wire").click();
  await expect(shelf(view)).toBeHidden();
  await expect.poll(() => box(scroll(view))).toEqual(alone);
});

test("turned sideways under the browser's bars, the rows end at the foot and the last of them scrolls into sight", async ({ page }) => {
  await page.setViewportSize({ width: 844, height: 281 });
  const view = await open(page);
  const line = await box(foot(view));
  expect(line.bottom).toBe(281);
  expect((await box(scroll(view))).bottom).toBe(line.top);
  const add = view.locator('[part~="add-row"]');
  await add.evaluate((e) => e.scrollIntoView({ block: "end" }));
  expect((await box(add)).bottom).toBeLessThanOrEqual(line.top);
});
