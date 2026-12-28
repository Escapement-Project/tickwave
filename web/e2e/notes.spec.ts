// What a reader sees of a note without the editor: at the pointer, and in the shelf.

import { expect, test, type Locator, type Page } from "@playwright/test";
import { notesBeside } from "./lists.ts";
import { details, noted } from "./shelf.ts";

const SITE = "/dist/site/";
const TEXT = "A DP read of DPIDR. The probe drives the request; the target drives the acknowledge and the data, 0x6BA02477.";
const LABEL = "Reading the debug port's ID register";

/** The Open page at identify-swd's note `dpidr-read`, the card its address opens shut again, and the point in the
 * lane where it says `label`. */
async function atNote(page: Page, label = LABEL): Promise<{ view: Locator; x: number; y: number }> {
  await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml&annotation=dpidr-read`);
  const view = page.locator("tickwave-view");
  await expect(noted(view)).toBeVisible();
  await expect(details(view).locator(".heading")).toHaveText(LABEL);
  await details(view).getByRole("button", { name: "Shut" }).click();
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  const box = (await view.locator(".plot").boundingBox())!;
  for (let y = box.y + 6; y < box.y + 90; y += 8) {
    for (const f of [0.5, 0.4, 0.3, 0.6]) {
      const x = box.x + box.width * f;
      await page.mouse.move(x, y);
      if ((await view.locator(".reading").textContent())?.includes(label)) return { view, x, y };
    }
  }
  throw new Error(`no note says ${label}`);
}

test("a note says its time, its label and its text at the pointer, and in the shelf once clicked", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const { view, x, y } = await atNote(page);
  const lines = view.locator(".reading > div");
  await expect(lines).toHaveCount(2);
  await expect(lines.first()).toHaveText(/^377\.094557\sms to 377\.\d{6}\sms · Reading the debug port's ID register$/);
  await expect(lines.last()).toHaveText(TEXT);
  const shown = details(view);
  await expect(shown).toBeHidden();
  await page.mouse.click(x, y);
  await expect(shown.locator(".heading")).toHaveText(LABEL);
  await expect(shown.locator(".prose .text")).toHaveText(TEXT);
  await expect(shown.locator(".figures dd").first()).toHaveText("dpidr-read");
  // Nor is it said twice: the pointer still lies on the note.
  await expect(view.locator(".reading")).toBeHidden();
  // Another shown takes its place, and gives it back.
  await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("swd/read/377094557"));
  await expect(shown.locator(".figures dd").first()).toHaveText("swd/read/377094557");
  await expect(shown.locator(".prose .text")).toHaveCount(0);
  await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("dpidr-read"));
  await expect(shown.locator(".prose .text")).toHaveText(TEXT);
});

test("on a phone a note pressed while the page lists the notes opens on the card, and the page stays where it is", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const { view, x, y } = await atNote(page);
  await notesBeside(page);
  await expect(page.locator("#notes .pick").first()).toBeVisible();
  const before = await page.evaluate(() => scrollY);
  await page.mouse.click(x, y);
  await expect(details(view).locator(".prose .text")).toHaveText(TEXT);
  expect(await page.evaluate(() => scrollY)).toBe(before);
});

test("a note with no text opens its card too, which can change it", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const { view, x, y } = await atNote(page, "request 0xA5");
  await expect(view.locator(".reading > div")).toHaveCount(1);
  await page.mouse.click(x, y);
  await expect(details(view).locator(".heading")).toHaveText("request 0xA5");
  await expect(details(view).getByRole("button", { name: "Change the note" })).toBeVisible();
});
