// tickwave-load.js on e2e/pages/load.html: a view and a reference past one spacer, three charts past
// another, and the page's own rules for the charts' room.

import { test, expect, type Page } from "@playwright/test";

const PAGE = "/e2e/pages/load.html";

/** Which modules the page has fetched, and which elements are defined. */
const loaded = (page: Page) =>
  page.evaluate(() => {
    const fetched = performance.getEntriesByType("resource").map((e) => new URL(e.name).pathname);
    return {
      elements: fetched.includes("/dist/tickwave.js"),
      chart: fetched.includes("/dist/tickwave-chart.js"),
      view: customElements.get("tickwave-view") !== undefined,
      chartDefined: customElements.get("tickwave-chart") !== undefined,
    };
  });

test("the loader defines nothing and loads nothing until an element nears the view: then tickwave.js for a view or a reference, tickwave-chart.js for a chart", async ({ page }) => {
  await page.goto(PAGE);
  await page.waitForTimeout(300);
  expect(await loaded(page)).toEqual({ elements: false, chart: false, view: false, chartDefined: false });
  await page.locator("#v").scrollIntoViewIfNeeded();
  await expect.poll(() => loaded(page)).toEqual({ elements: true, chart: false, view: true, chartDefined: false });
  await page.locator("#sized").scrollIntoViewIfNeeded();
  await expect.poll(() => loaded(page)).toEqual({ elements: true, chart: true, view: true, chartDefined: true });
});

test("an element a script adds later loads its module as it nears the view", async ({ page }) => {
  await page.goto(PAGE);
  await page.waitForTimeout(300);
  expect((await loaded(page)).chart).toBe(false);
  await page.evaluate(() => {
    const figure = document.createElement("figure");
    figure.innerHTML = `<tickwave-chart src="/fixtures/figure1.chart.json"></tickwave-chart>`;
    document.getElementById("top")!.after(figure);
  });
  await expect.poll(async () => (await loaded(page)).chartDefined).toBe(true);
  expect((await loaded(page)).elements).toBe(false);
});

test("the loader's rules come first in the head and hold an undefined element's room, and the page's own rules win over them", async ({ page }) => {
  await page.goto(PAGE);
  await expect(page.locator("head > style[data-tickwave-load]")).toHaveCount(1);
  expect(await page.evaluate(() => (document.head.firstElementChild as HTMLElement).dataset.tickwaveLoad)).toBe("");
  /** Whether a chart is defined, the height its room's ::before takes, and its own. */
  const room = (id: string) =>
    page.locator(`#${id}`).evaluate((c) => [c.matches(":defined"), parseFloat(getComputedStyle(c, "::before").height), c.getBoundingClientRect().height]);
  // The plot's height from the page's property; the page's own rule of no specificity, after the
  // loader's; and the element's height from a rule of the page's with specificity.
  expect(await room("sized")).toEqual([false, 250, 250]);
  expect(await room("pinned")).toEqual([false, 120, 120]);
  expect(await room("tall")).toEqual([false, 330, 200]);
  // An undefined view lays its summary out from the page's spans, as tickwave.css does.
  expect(await page.locator("#v").evaluate((v) => [v.matches(":defined"), getComputedStyle(v).display])).toEqual([false, "grid"]);
  const sized = page.locator("#sized");
  await sized.scrollIntoViewIfNeeded();
  await sized.evaluate(async (c) => {
    await customElements.whenDefined("tickwave-chart");
    await (c as HTMLElement & { settled(): Promise<void> }).settled();
  });
  expect(await sized.locator("svg.tw-plot").evaluate((s) => s.getBoundingClientRect().height)).toBe(250);
});
