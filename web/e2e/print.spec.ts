// What a print of the Open page has: the recording's name, the stretch of it and the plot, in the day's
// colours on white and as wide as the paper. A browser says `beforeprint` and `afterprint` round a print,
// which only Chromium does from a test, so these are sent as it would.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync } from "node:fs";
import { fromName } from "./corner.ts";

const RECORDING = "fixtures/decoding.record.tickwave";
const A4 = { width: 794, height: 1123 };

test.skip(!existsSync(RECORDING), "needs target/release/tickwave: scripts/generate.ts writes the fixture with it");

async function open(page: Page, query = ""): Promise<Locator> {
  await page.goto(`/dist/site/open.html?src=../../${RECORDING}${query}`);
  const view = page.locator("#stage tickwave-view");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot?.querySelector<HTMLCanvasElement>(".drawing")?.style.height ?? ""), { timeout: 20_000 }).not.toBe("");
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  return view;
}

/** The page as the browser lays it out for the paper; back on the screen, `size` px, with `off`. */
async function onPaper(page: Page): Promise<void> {
  await page.evaluate(() => dispatchEvent(new Event("beforeprint")));
  await page.setViewportSize(A4);
  await page.emulateMedia({ media: "print" });
}

async function off(page: Page, size: { width: number; height: number }): Promise<void> {
  await page.emulateMedia({ media: "screen" });
  await page.setViewportSize(size);
  await page.evaluate(() => dispatchEvent(new Event("afterprint")));
}

/** The sheet: how light its ground and its darkest ink are, 0 to 255, and at what share of its width the
 * plot begins, as it was `laid` out so many px wide. */
const sheet = (view: Locator, laid: number) =>
  view.evaluate((v, laid) => {
    const paper = v.shadowRoot!.querySelector<HTMLCanvasElement>(".paper")!;
    const { width, height } = paper;
    const { data } = paper.getContext("2d")!.getImageData(0, 0, width, height);
    // The time axis with the rule under it.
    const axis = (28 * width) / laid;
    let [ink, from] = [255, width];
    for (let i = 0; i < data.length; i += 4) {
      ink = Math.min(ink, data[i]);
      if (data[i] < 250 && i < 4 * width * axis) from = Math.min(from, (i / 4) % width);
    }
    return { ground: data[0], ink, plot: from / width };
  }, laid);

for (const [scheme, width] of [["light", 1440], ["dark", 2560], ["dark", 390]] as const) {
  test(`a print from a ${scheme} page ${width} px wide is the name, the stretch and the plot, dark on white, and leaves the page as it was`, async ({ page }) => {
    const size = { width, height: 900 };
    await page.setViewportSize(size);
    await page.emulateMedia({ colorScheme: scheme });
    const view = await open(page, `&window=${encodeURIComponent("377 ms 377.15 ms")}`);
    const drawn = () => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.toDataURL());
    const attributes = () => view.evaluate((v) => [...v.attributes].map((a) => `${a.name}=${a.value}`).filter((a) => a !== "style=").sort());
    await page.mouse.move(0, 0);
    const before = [await drawn(), await attributes()];

    await onPaper(page);
    await expect(page.locator("#paper-name")).toHaveText("decoding.record");
    await expect(page.locator("#paper-stretch")).toHaveText("377.0000 ms to 377.1500 ms, of 523.6 ms");
    for (const gone of ["header", "footer", "#corner-name", "#about"]) await expect(page.locator(gone).first(), gone).toBeHidden();
    for (const gone of [".strip", ".foot", ".add-row", ".drawing"]) await expect(view.locator(gone).first(), gone).toBeHidden();
    // With the browser's backgrounds on, too.
    expect(await page.evaluate(() => getComputedStyle(document.body).backgroundColor)).toBe("rgb(255, 255, 255)");
    const paper = view.locator(".paper");
    const box = (await paper.boundingBox())!;
    expect([Math.round(box.x), Math.round(box.width)]).toEqual([0, A4.width]);
    expect(await page.evaluate(() => document.documentElement.scrollHeight)).toBeLessThanOrEqual(A4.height);
    const { ground, ink, plot } = await sheet(view, Math.min(1000, width));
    expect(ground).toBe(255);
    expect(ink).toBeLessThan(60);
    // Laid out as for a screen 1,000 px wide, whose names take 232 of them; a phone's stand over their rows.
    if (width > 1000) expect(Math.abs(plot - 0.232)).toBeLessThan(0.02);
    else expect(plot).toBeLessThan(0.1);

    await off(page, size);
    await expect(paper).toHaveCount(0);
    await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
    expect(await attributes()).toEqual(before[1]);
    await expect.poll(async () => (await drawn()) === before[0]).toBe(true);
  });
}

test("Print in the recording's sheet prints one page, the plot as it is by then", async ({ page, browserName }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const view = await open(page);
  await page.evaluate(() => void Object.assign(window, { print: () => Object.assign(window, { printed: document.querySelector("#about")!.checkVisibility() }) }));
  await fromName(page, "Print");
  expect(await page.evaluate(() => (window as unknown as { printed: boolean }).printed)).toBe(false);
  await onPaper(page);
  await expect(page.locator("#paper-stretch")).toHaveText("All of it, 523.6 ms");
  // The reader made the window smaller while the browser's dialog was open.
  await off(page, { width: 1100, height: 900 });
  const past = () => view.evaluate((v) => v.shadowRoot!.querySelector(".drawing")!.getBoundingClientRect().right - v.getBoundingClientRect().right);
  await expect.poll(past).toBeLessThanOrEqual(0);
  test.skip(browserName !== "chromium", "only Chromium prints from a test");
  const pages = async (landscape: boolean) => (await page.pdf({ format: "A4", landscape })).toString("latin1").match(/\/Type\s*\/Page\b/g)?.length;
  expect(await pages(false)).toBe(1);
  expect(await pages(true)).toBe(1);
});
