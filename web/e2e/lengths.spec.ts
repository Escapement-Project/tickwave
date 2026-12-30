// A row of how long each pulse of a channel lasts: given from the channel's menu or its sheet, read and
// pressed for the pulse at a dot, sized by its edge, and taken away by its cross.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync } from "node:fs";
import { fromName } from "./corner.ts";
import { rowSheet } from "./menus.ts";
import { ends, form, label, noteButton, UNPLACED } from "./note.ts";
import { traceMiddle, unfold } from "./rows.ts";

const RECORDING = "fixtures/decoding.record.tickwave";
const GIVE = "A row of how long each pulse lasts";
const TAKE = "Take away the row of how long each pulse lasts";

test.skip(!existsSync(RECORDING), "needs target/release/tickwave: scripts/generate.ts writes the fixture with it");

type View = HTMLElement & { settled(): Promise<void>; cursors: { a: number | null; b: number | null } };

async function open(page: Page): Promise<Locator> {
  await page.goto(`/dist/site/open.html?src=../../${RECORDING}&window=${encodeURIComponent("377 ms 377.15 ms")}`);
  const view = page.locator("#stage tickwave-view");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot?.querySelector<HTMLCanvasElement>(".drawing")?.style.height ?? ""), { timeout: 20_000 }).not.toBe("");
  await settled(view);
  await unfold(view, "SWD");
  return view;
}

const settled = (view: Locator) => view.evaluate((v) => (v as View).settled());
const cross = (view: Locator) => view.getByRole("button", { name: "Take away the row of how long SWCLK's pulses last" });
/** What stands for the row's picture. */
const named = (view: Locator) => view.getByRole("img", { name: /^How long each pulse of SWCLK lasts/ });
const handle = (view: Locator) => view.getByRole("separator", { name: "Height of the pulse lengths of SWCLK" });
const cursors = (view: Locator) => view.evaluate((v) => (v as View).cursors);

/** Gives SWCLK its row by a right click on the trace. */
async function give(page: Page, view: Locator): Promise<void> {
  const drawing = (await view.locator(".drawing").boundingBox())!;
  await page.mouse.click(drawing.x + drawing.width * 0.7, drawing.y + (await traceMiddle(view, "SWCLK")), { button: "right" });
  await view.getByRole("menuitem", { name: GIVE, exact: true }).click();
  await expect(cross(view)).toBeVisible();
  await settled(view);
}

/** The row's dots that stand alone in their columns, on the page. */
async function dots(view: Locator): Promise<{ x: number; y: number }[]> {
  const edge = Number((await handle(view).evaluate((h) => h.style.top)).replace("px", ""));
  const tall = Number(await handle(view).getAttribute("aria-valuenow"));
  return view.locator(".drawing").evaluate((c, { edge, tall }) => {
    const canvas = c as HTMLCanvasElement;
    const box = canvas.getBoundingClientRect();
    const ratio = canvas.width / box.width;
    const [top, height] = [Math.round((edge - tall + 3) * ratio), Math.round((tall - 6) * ratio)];
    const { data, width } = canvas.getContext("2d")!.getImageData(0, top, canvas.width, height);
    const dark = (x: number, y: number) => data[4 * (y * width + x) + 3] > 200 && data[4 * (y * width + x)] < 90;
    const left = Math.round(240 * ratio);
    const found: { x: number; y: number }[] = [];
    for (let x = left; x < width; x++) {
      const lines = Array.from({ length: height }, (_, y) => y).filter((y) => dark(x, y));
      const last = found.at(-1);
      if (lines.length === 0 || lines.length > 6 * ratio || (last && x - last.x < 8 * ratio)) continue;
      found.push({ x: x + ratio, y: lines[lines.length >> 1] });
    }
    return found.map((d) => ({ x: box.x + d.x / ratio, y: box.y + (top + d.y) / ratio }));
  }, { edge, tall });
}

test("a right click gives a channel its row, whose dots read their pulses and set A and B on their edges", async ({ page }) => {
  const view = await open(page);
  await give(page, view);
  await expect(named(view)).toBeVisible();
  const label = view.locator(".reading");
  let looked = 0;
  for (const at of (await dots(view)).slice(0, 4)) {
    await page.mouse.move(at.x, at.y);
    await expect(label).toHaveText(/^(high|low) for \d+(\.\d+)?\u00a0(ns|µs), from 377\.\d+\u00a0ms$/);
    // The pulse it says: its length is what A to B comes to, and A stands where it begins.
    const [, long, from] = /for (.*), from (.*)$/.exec((await label.textContent())!)!;
    await page.mouse.down();
    await page.mouse.up();
    await expect(view.getByLabel("Time of cursor A")).toHaveValue(from);
    const { a, b } = await cursors(view);
    expect(b! - a!, long).toBeCloseTo(parseFloat(long) * (long.includes("µs") ? 1000 : 1), 0);
    looked++;
  }
  expect(looked).toBeGreaterThan(1);
  // Beside the dots there is nothing to read, and a press leaves A and B.
  const was = await cursors(view);
  const box = (await view.locator(".drawing").boundingBox())!;
  const edge = parseFloat(await handle(view).evaluate((h) => h.style.top));
  await page.mouse.move(box.x + box.width - 40, box.y + edge - 38);
  await expect(label).toBeHidden();
  await page.mouse.click(box.x + box.width - 40, box.y + edge - 38);
  await settled(view);
  expect(await cursors(view)).toEqual(was);
});

test("a press on it places a note that has no place: on a dot over its pulse, beside them at A alone", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 1300 });
  const view = await open(page);
  await give(page, view);
  await noteButton(view).click();
  await label(view).fill("Unfinished");
  await expect(ends(view)).toHaveText(UNPLACED);
  const box = (await view.locator(".drawing").boundingBox())!;
  const edge = parseFloat(await handle(view).evaluate((h) => h.style.top));
  const beside = box.x + box.width - 40;
  await page.mouse.click(beside, box.y + edge - 38);
  await expect.poll(() => cursors(view)).toEqual({ a: await view.evaluate((v, x) => Math.round((v as View & { tickAt(x: number): number }).tickAt(x)), beside), b: null });
  await view.locator(".plot").press("Escape");
  await expect(ends(view)).toHaveText(UNPLACED);
  await settled(view);
  const [at] = await dots(view);
  await page.mouse.click(at.x, at.y);
  await expect(ends(view)).toHaveText(/ to /);
  await expect(form(view)).toBeVisible();
});

test("its edge gives it a height, and its cross takes it away, as the channel's sheet does", async ({ page }) => {
  const view = await open(page);
  await give(page, view);
  const own = view.getByRole("separator", { name: "Height of SWCLK", exact: true });
  const channel = await own.getAttribute("aria-valuenow");
  await expect(handle(view)).toHaveAttribute("aria-valuenow", "76");
  const at = (await handle(view).boundingBox())!;
  await page.mouse.move(at.x + 40, at.y + 4);
  await page.mouse.down();
  await page.mouse.move(at.x + 40, at.y + 44, { steps: 4 });
  await page.mouse.up();
  await expect(handle(view)).toHaveAttribute("aria-valuenow", "116");
  await handle(view).press("Home");
  await expect(handle(view)).toHaveAttribute("aria-valuenow", "48");
  await handle(view).press("Enter");
  await expect(handle(view)).toHaveAttribute("aria-valuenow", "76");
  await expect(own).toHaveAttribute("aria-valuenow", channel!);

  await cross(view).click();
  await expect(cross(view)).toHaveCount(0);
  await expect(handle(view)).toHaveCount(0);
  await expect(view.locator(".plot")).toBeFocused();
  // The sheet gives it back, and has it taken away in the same place.
  const sheet = await rowSheet(view, "SWCLK");
  await sheet.getByRole("button", { name: GIVE, exact: true }).click();
  await expect(cross(view)).toBeVisible();
  await sheet.getByRole("button", { name: TAKE, exact: true }).click();
  await expect(cross(view)).toHaveCount(0);
});

test("the row goes with the view as the reader had it, its height too", async ({ page }) => {
  const view = await open(page);
  await give(page, view);
  await handle(view).press("ArrowDown");
  await expect(handle(view)).toHaveAttribute("aria-valuenow", "80");
  await fromName(page, "Reset the view to how it was saved");
  await expect(cross(view)).toHaveCount(0);
  await fromName(page, "Go back to how I had the view");
  await expect(cross(view)).toBeVisible();
  await expect(handle(view)).toHaveAttribute("aria-valuenow", "80");
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  test("the sheet gives a channel its row, and a tap on a dot sets A and B", async ({ page }) => {
    const view = await open(page);
    await (await rowSheet(view, "SWCLK")).getByRole("button", { name: GIVE, exact: true }).click();
    await page.keyboard.press("Escape");
    await settled(view);
    const [at] = await dots(view);
    await page.touchscreen.tap(at.x, at.y);
    await expect.poll(async () => (await cursors(view)).b).not.toBeNull();
    const { a, b } = await cursors(view);
    expect(b! - a!).toBeGreaterThan(0);
  });
});
