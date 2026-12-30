// A finger on the Open page: where one that rests reads, one that moves pans, and what it can press.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync } from "node:fs";
import { drag, finger, middle, slide, small, type Finger, type Spot } from "./finger.ts";
import { readingOf, rowMiddle, traceMiddle } from "./rows.ts";
import { details, entry, list, rows, shelf } from "./shelf.ts";

/** An SWD session of 175 transfers, with a decode record and notes. */
const DECODED = "decoding.bundle";
/** Three rails on one scale, a current and a power on one each, and a wire. */
const SHARED = "overlaid.bundle";
/** The same, with a persistence view of the rails and the wire. */
const PERSISTENT = "persistence-analog.bundle";
test.skip(!existsSync(`fixtures/${DECODED}.tickwave`), "scripts/generate.ts writes the recordings with a release build of the CLI");
test.use({ hasTouch: true, viewport: { width: 390, height: 844 } });
/** What no mouse does. */
const touches = (name: string) => test.skip(name !== "chromium", "only Chromium takes a finger's own events here");

type View = HTMLElement & { settled(): Promise<void>; window: { start: number; end: number } };
const settled = (view: Locator) => view.evaluate((v) => (v as View).settled());
const span = (view: Locator) => view.evaluate((v) => [(v as View).window.start, (v as View).window.end]);

async function open(page: Page, recording: string): Promise<Locator> {
  await page.goto(`/dist/site/open.html?src=../../fixtures/${recording}.tickwave`);
  const view = page.locator("tickwave-view");
  await expect(entry(view, "find")).toBeVisible({ timeout: 20_000 });
  await settled(view);
  return view;
}

const plot = async (view: Locator) => (await view.locator(".plot").boundingBox())!;
const menu = (view: Locator) => view.locator(".menu-list:visible");
/** In the trace of the row `name`, a third of the way along. */
async function onRow(view: Locator, name: string): Promise<Spot> {
  const b = await plot(view);
  return [b.x + b.width / 3, b.y + (await traceMiddle(view, name))];
}
const nameOf = (view: Locator, name: string) => view.getByRole("button", { name, exact: true });
const scaleOf = (view: Locator, name: string) => view.locator(`.scale[aria-label^="Scale of ${name}"]`);
const range = (view: Locator, name: string) => scaleOf(view, name).getAttribute("aria-label").then((s) => s!.split(". ")[0]);

test.describe("a finger that rests", () => {
  let f: Finger;
  test.beforeEach(async ({ page, browserName }) => {
    touches(browserName);
    f = await finger(page);
  });

  test("reads the rows after a quarter of a second, and wherever it goes from there, with no pan and no menu", async ({ page }) => {
    const view = await open(page, SHARED);
    // 30 of the 40 ms, so that it could pan.
    await view.evaluate((v) => {
      const { window: { end } } = v as View;
      (v as View).window = { start: end / 5, end: (end * 19) / 20 };
    });
    await settled(view);
    const [was, at] = [await span(view), await onRow(view, "EN")];
    await f.down(at);
    // Looked at often: a quarter of a second later the menu opens.
    await expect.poll(() => readingOf(view, "EN"), { intervals: [20] }).toBe("high");
    // Past the edge at 25 ms, and off the row.
    await slide(f, at, 150, -40);
    await expect.poll(() => readingOf(view, "EN")).toBe("low");
    await page.waitForTimeout(700);
    await expect(menu(view)).toHaveCount(0);
    expect(await span(view)).toEqual(was);
    await f.up();
    await expect.poll(() => readingOf(view, "EN")).toBe("");
    await settled(view);
    expect(await span(view)).toEqual(was);
    await expect(shelf(view)).toBeHidden();
    await expect(view.locator(".flag:visible")).toHaveCount(0);
  });

  test("and doesn't move has the menu half a second after it came down, over a reading that stays until the menu shuts", async ({ page }) => {
    const view = await open(page, SHARED);
    const at = await onRow(view, "EN");
    await f.down(at);
    await expect(menu(view)).toBeVisible();
    expect(await readingOf(view, "EN")).toBe("high");
    await f.up();
    await expect(menu(view)).toBeVisible();
    expect(await readingOf(view, "EN")).toBe("high");
    await page.keyboard.press("Escape");
    await expect(menu(view)).toHaveCount(0);
    expect(await readingOf(view, "EN")).toBe("");
  });

  test("moved sooner it pans, and reads nothing", async ({ page }) => {
    const view = await open(page, DECODED);
    await view.evaluate((v) => ((v as View).window = { start: 100_000_000, end: 200_000_000 }));
    await settled(view);
    const [start] = await span(view);
    const b = await plot(view);
    const at: Spot = [b.x + 200, b.y + (await traceMiddle(view, null))];
    await f.down(at);
    await slide(f, at, -100, 0);
    await page.waitForTimeout(400);
    expect(await view.locator(".row-reading").allTextContents()).toEqual((await view.locator(".row-reading").all()).map(() => ""));
    await f.up();
    await settled(view);
    expect((await span(view))[0]).toBeGreaterThan(start + 20_000_000);
  });

  test("on a row's name reads too, and lifts without a press; a short press opens what the name does", async ({ page }) => {
    const view = await open(page, SHARED);
    const at = await middle(nameOf(view, "EN"));
    await f.down(at);
    await expect.poll(() => readingOf(view, "EN")).not.toBe("");
    await slide(f, at, 60, 0);
    await f.up();
    await page.waitForTimeout(100);
    await expect(view.locator(".pop:visible")).toHaveCount(0);
    await f.down(at);
    await f.up();
    await expect(view.locator(".pop:visible")).toHaveCount(1);
  });
});

test("the figures of a scale stand on the line of the row's name; a press there fits them to the window, and again goes back", async ({ page }) => {
  const view = await open(page, SHARED);
  const b = await plot(view);
  const scale = (await scaleOf(view, "Rails").boundingBox())!;
  // On that line, at the plot's right end, off the trace under it.
  expect(Math.abs(scale.y + scale.height / 2 - b.y - (await rowMiddle(view, "Rails")))).toBeLessThan(4);
  expect(Math.round(scale.x + scale.width)).toBe(Math.round(b.x + b.width));
  const whole = await range(view, "Rails");
  await scaleOf(view, "Rails").click();
  await expect.poll(() => range(view, "Rails")).not.toBe(whole);
  await scaleOf(view, "Rails").click();
  await expect.poll(() => range(view, "Rails")).toBe(whole);
});

test("two fingers one over the other on a row zoom its values, and side by side the time", async ({ page, browserName }) => {
  touches(browserName);
  const view = await open(page, SHARED);
  const f = await finger(page);
  const [[x, y], was, whole] = [await onRow(view, "Rails"), await span(view), await range(view, "Rails")];
  const apart = async (dx: number, dy: number) => {
    const at = (n: number): [Spot, Spot] => [[x - dx * n, y - dy * n], [x + dx * n, y + dy * n]];
    await f.down(...at(1));
    for (let n = 1; n <= 2; n += 0.25) await f.move(...at(n));
    await f.up();
    await settled(view);
  };
  await apart(0, 15);
  expect(await range(view, "Rails")).not.toBe(whole);
  expect(await span(view)).toEqual(was);
  const values = await range(view, "Rails");
  await apart(30, 0);
  const now = await span(view);
  expect(now[1] - now[0]).toBeLessThan((was[1] - was[0]) * 0.7);
  expect(await range(view, "Rails")).toBe(values);
});

test("by finger a row has no grip and no edge to drag: its sheet makes it taller, and shorter again", async ({ page }) => {
  const view = await open(page, SHARED);
  await expect(view.locator(".row-grip:visible")).toHaveCount(0);
  const [row, next] = [0, 1].map((n) => view.locator('[part~="row-name"]').nth(n));
  // Nor the room for one.
  expect((await row.locator("button.name").boundingBox())!.x).toBeLessThan(16);
  const top = () => next.evaluate((e) => parseFloat((e as HTMLElement).style.top));
  const was = await top();
  await row.locator("button.name").click();
  const sheet = view.locator(".pop:visible");
  await sheet.getByRole("button", { name: "Taller" }).click();
  await expect.poll(top).toBeGreaterThan(was + 10);
  await sheet.getByRole("button", { name: "Shorter" }).click();
  await expect.poll(top).toBe(was);
});

test("the menu stands under the finger, at the right end of a row too", async ({ page, browserName }) => {
  touches(browserName);
  const view = await open(page, SHARED);
  const f = await finger(page);
  const [, y] = await onRow(view, "Rails");
  await f.down([375, y]);
  await expect(menu(view)).toBeVisible();
  await f.up();
  const m = (await menu(view).boundingBox())!;
  expect(m.y).toBeGreaterThan(y);
  expect(m.x + m.width).toBeLessThanOrEqual(390);
});

test("the menu of a row that has no room under the finger stands inside the window all the same", async ({ page, browserName }) => {
  touches(browserName);
  await page.setViewportSize({ width: 844, height: 390 });
  const view = await open(page, DECODED);
  const f = await finger(page);
  const b = await plot(view);
  await f.down([b.x + b.width / 2, b.y + (await traceMiddle(view, null))]);
  await expect(menu(view)).toBeVisible();
  await f.up();
  const m = (await menu(view).boundingBox())!;
  expect(m.y).toBeGreaterThanOrEqual(0);
  expect(m.y + m.height).toBeLessThanOrEqual(390);
  const last = menu(view).getByRole("menuitem").last();
  await last.scrollIntoViewIfNeeded();
  await expect(last).toBeInViewport({ ratio: 1 });
});

for (const [width, height] of [[390, 844], [320, 640], [844, 390], [768, 1024]]) {
  test(`at ${width} by ${height} a finger has 40 px of each control, whatever is open`, async ({ page }) => {
    test.slow();
    await page.setViewportSize({ width, height });
    const view = await open(page, DECODED);
    const shut = () => page.keyboard.press("Escape");
    const holds = (state: string) => expect.poll(() => small(page), { message: state }).toEqual([]);
    await holds("the rows");
    await view.locator('[part~="row-name"] button.name').first().click();
    await expect(view.locator(".pop:visible")).toHaveCount(1);
    await holds("the decoder's sheet");
    await shut();
    const lists = async (key: string) => {
      await entry(view, key).click();
      await expect(entry(view, key)).toHaveAttribute("aria-expanded", "true");
      await expect(list(view)).toBeVisible();
    };
    for (const key of ["find", "notes", "pairs", "wire"]) {
      await lists(key);
      await holds(`the list of ${key}`);
    }
    await rows(view).nth(2).click();
    await expect(details(view)).toBeVisible();
    await holds("a card");
    await lists("notes");
    await rows(view).first().click();
    await expect(details(view)).toBeVisible();
    await holds("a note");
    await details(view).getByRole("button", { name: "Shut" }).click();
    await entry(view, "persistence").click();
    await settled(view);
    await holds("a persistence view");
    await entry(view, "persistence").click();
    await page.locator("#name").click();
    await holds("the file");
    await shut();
    await page.locator("#send").click();
    await holds("what sends it");
    await shut();
    const b = await plot(view);
    await view.evaluate((v) => v.scrollIntoView());
    await drag(await finger(page), [b.x + b.width * 0.7, b.y + 10], 60, 0);
    await expect(view.locator("[data-cursor=b]")).toBeVisible();
    await holds("A and B");
  });

  test(`at ${width} by ${height} a finger has 40 px of what sets rows of several traces up`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    const view = await open(page, PERSISTENT);
    await expect.poll(() => small(page)).toEqual([]);
    await nameOf(view, "EN").click();
    await expect(view.locator(".pop:visible")).toHaveCount(1);
    await expect.poll(() => small(page)).toEqual([]);
    await page.keyboard.press("Escape");
    await entry(view, "persistence").click();
    await settled(view);
    await expect.poll(() => small(page)).toEqual([]);
    if (width >= 640) return;
    // The rails' names on one line, each with its ×, and the list of views whole on the second line.
    const crosses = await view.getByRole("button", { name: /^Take the row of V/ }).evaluateAll((all) => all.map((e) => Math.round(e.getBoundingClientRect().top)));
    expect(new Set(crosses).size).toBe(1);
    expect(crosses.length).toBe(3);
    const [which, edge] = await Promise.all(["which", "edge"].map((p) => view.locator(`[part~="persistence-${p}"]`).evaluate((e) => [e.getBoundingClientRect().top, e.scrollWidth - e.clientWidth])));
    expect(which[0]).toBeGreaterThanOrEqual(edge[0] + 40);
    expect([which[1], edge[1]]).toEqual([0, 0]);
  });
}

test("the start page and the channels of a capture have 40 px for a finger, and stand on their rows", async ({ page }) => {
  await page.goto("/dist/site/open.html");
  await expect(page.locator("main .start")).toBeVisible();
  await expect.poll(() => small(page)).toEqual([]);
  await page.locator("#folder").setInputFiles("../testdata/saleae/identify-swd");
  await expect(page.locator(".take-row").first()).toBeVisible({ timeout: 20_000 });
  await expect.poll(() => small(page)).toEqual([]);
  const middle = (e: Element) => { const b = e.getBoundingClientRect(); return (b.top + b.bottom) / 2; };
  const row = await page.locator("tickwave-view .row-name").first().evaluate(middle);
  for (const field of [".tick-box", ".own", ".name"]) expect(Math.abs(await page.locator(`.take-row ${field}`).first().evaluate(middle) - row), field).toBeLessThanOrEqual(1);
});
